use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use shelfmark_model::{AudiobookId, BookId};

use crate::R;
use crate::library::format_path;
use crate::state::AppState;

const COVER_TYPE: &str = "image/jpeg";

fn clamp(width: Option<u32>) -> u32 {
    width.unwrap_or(400).clamp(32, 2000)
}

fn thumbnail(cache_dir: &Path, cover: &Path, width: u32) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(cover).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = DefaultHasher::new();
    (cover, mtime, meta.len(), width).hash(&mut hasher);
    let cached = cache_dir.join(format!("{:016x}.jpg", hasher.finish()));
    if let Ok(bytes) = std::fs::read(&cached) {
        return Some(bytes);
    }
    let original = std::fs::read(cover).ok()?;
    let Ok(img) = image::load_from_memory(&original) else {
        return Some(original);
    };
    if img.width() <= width {
        return Some(original);
    }
    let height = (img.height() as u64 * width as u64 / img.width() as u64).max(1) as u32;
    let thumb = img
        .resize_exact(width, height, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(Cursor::new(&mut out), 85)
        .encode_image(&thumb)
        .ok()?;
    let _ = std::fs::create_dir_all(cache_dir);
    let _ = std::fs::write(&cached, &out);
    Some(out)
}

fn shrink(original: Vec<u8>, width: u32) -> Vec<u8> {
    let Ok(img) = image::load_from_memory(&original) else {
        return original;
    };
    if img.width() <= width {
        return original;
    }
    let height = (img.height() as u64 * width as u64 / img.width() as u64).max(1) as u32;
    let thumb = img
        .resize_exact(width, height, image::imageops::FilterType::Triangle)
        .to_rgb8();
    let mut out = Vec::new();
    match image::codecs::jpeg::JpegEncoder::new_with_quality(Cursor::new(&mut out), 85)
        .encode_image(&thumb)
    {
        Ok(()) => out,
        Err(_) => original,
    }
}

pub fn book_cover(
    state: &AppState,
    id: BookId,
    width: Option<u32>,
) -> Option<(Vec<u8>, &'static str)> {
    let cover = state
        .current()
        .ok()?
        .library
        .cover_path(id)
        .ok()
        .flatten()?;
    let bytes = thumbnail(&state.cache_dir, &cover, clamp(width))?;
    Some((bytes, COVER_TYPE))
}

pub fn audiobook_cover(
    state: &AppState,
    id: AudiobookId,
    width: Option<u32>,
) -> Option<(Vec<u8>, &'static str)> {
    let thumb = state.current().ok()?.audio.cover(id).ok().flatten()?;
    Some((shrink(thumb, clamp(width)), COVER_TYPE))
}

fn mime(format: &str) -> &'static str {
    match format.to_ascii_uppercase().as_str() {
        "EPUB" | "KEPUB" => "application/epub+zip",
        "PDF" => "application/pdf",
        "MOBI" | "AZW" | "AZW3" => "application/x-mobipocket-ebook",
        "CBZ" => "application/vnd.comicbook+zip",
        "FB2" => "application/x-fictionbook+xml",
        _ => "application/octet-stream",
    }
}

pub fn book_file(state: &AppState, id: BookId, format: &str) -> R<(PathBuf, &'static str)> {
    Ok((format_path(state, id, format)?, mime(format)))
}
