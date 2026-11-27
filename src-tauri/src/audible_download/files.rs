use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use shelfmark_audible::{License, Product};
use shelfmark_audio::{AUDIO_EXTENSIONS, book_dir, sanitize, settle};
use shelfmark_model::{AudioLayout, AudiobookRow};

use super::pipeline::{Stop, disk};

pub(super) const WORK_DIR: &str = ".shelfmark-downloads";
const FILE_TITLE_MAX: usize = 60;
pub(super) const SPACE_MARGIN: u64 = 256 << 20;
pub(super) const MOVE_TRIES: u32 = 4;
const MOVE_PAUSE: Duration = Duration::from_millis(250);

pub(super) struct Names {
    pub(super) asin: String,
    pub(super) dir: String,
    pub(super) base: String,
}

pub(super) fn human(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
    } else if bytes >= 1 << 20 {
        format!("{} MB", bytes >> 20)
    } else {
        format!("{} KB", (bytes >> 10).max(1))
    }
}

pub(super) fn space_needed(size: Option<u64>, have: u64) -> u64 {
    let size = size.unwrap_or(0);
    size.saturating_sub(have)
        .saturating_add(size)
        .saturating_add(SPACE_MARGIN)
}

pub(super) fn image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else {
        None
    }
}

pub(super) fn valid_asin(asin: &str) -> bool {
    (1..=20).contains(&asin.len()) && asin.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub(super) fn full_title(row: &AudiobookRow) -> String {
    let title = row.title.trim();
    match row
        .subtitle
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(subtitle) if !title.contains(subtitle) => format!("{title}: {subtitle}"),
        _ => title.to_string(),
    }
}

pub(super) fn names(layout: AudioLayout, row: &AudiobookRow) -> Result<Names, Stop> {
    let asin = row
        .asin
        .clone()
        .filter(|a| valid_asin(a))
        .ok_or_else(|| Stop::Failed("This title has no valid Audible id.".into()))?;
    let full = full_title(row);
    Ok(Names {
        dir: book_dir(layout, &full, &row.authors, Some(&asin)),
        base: format!("{} [{asin}]", sanitize(&full, FILE_TITLE_MAX, "Untitled")),
        asin,
    })
}

pub(super) fn existing(dir: &Path, asin: &str) -> Option<PathBuf> {
    let tag = format!("[{asin}]").to_lowercase();
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|path| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            name.contains(&tag)
                && AUDIO_EXTENSIONS
                    .iter()
                    .any(|ext| name.ends_with(&format!(".{ext}")))
        })
}

pub(super) fn work_file(work: &Path, asin: &str, ext: &str) -> PathBuf {
    work.join(format!("{asin}.{ext}"))
}

pub(super) fn remove(path: &Path) {
    let _ = fs::remove_file(path);
}

pub(super) fn discard(download: &Path) {
    remove(download);
    remove(&download.with_extension("json"));
}

pub(super) fn tidy(work: &Path, asin: &str, keep_download: bool) {
    let prefix = format!("{asin}.");
    let hidden = format!(".{asin}.");
    let note = format!("{asin}.json");
    let mine: Vec<(String, PathBuf)> = fs::read_dir(work)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(name, _)| name.starts_with(&prefix) || name.starts_with(&hidden))
        .collect();
    let is_download = |name: &str| name.ends_with(".aaxc") || name.ends_with(".mp3");
    let kept = keep_download && mine.iter().any(|(name, _)| is_download(name));
    for (name, path) in &mine {
        if !(kept && (is_download(name) || *name == note)) {
            remove(path);
        }
    }
    let _ = fs::remove_dir(work);
}

pub(super) fn len(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

pub(super) fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    }
}

pub(super) fn sequence(index: f64) -> String {
    if index.fract() == 0.0 {
        format!("{index:.0}")
    } else {
        index.to_string()
    }
}

pub(super) fn named(list: &[String]) -> Value {
    Value::Array(list.iter().map(|name| json!({ "name": name })).collect())
}

pub(super) fn chapter_info(license: &License) -> Value {
    let kept = &license.metadata["chapter_info"];
    if kept["chapters"].as_array().is_some_and(|c| !c.is_empty()) {
        return kept.clone();
    }
    let chapters: Vec<Value> = license
        .chapters
        .iter()
        .map(|c| json!({ "title": c.title, "start_offset_ms": c.start_ms, "length_ms": c.length_ms }))
        .collect();
    json!({ "runtime_length_ms": license.runtime_ms, "chapters": chapters })
}

pub(super) fn sidecar(row: &AudiobookRow, product: Option<&Product>, license: &License) -> Value {
    let mut out = product
        .map(|p| p.json.clone())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let series = row
        .series
        .as_ref()
        .map(|title| json!([{ "title": title, "sequence": row.series_index.map(sequence) }]));
    let known = json!({
        "asin": row.asin,
        "title": row.title,
        "subtitle": row.subtitle,
        "authors": named(&row.authors),
        "narrators": named(&row.narrators),
        "series": series,
        "publisher_name": row.publisher,
        "language": row.language,
        "release_date": row.release_date,
        "runtime_length_min": row.duration_ms / 60_000,
        "publisher_summary": row.description,
    });
    if let (Some(target), Some(known)) = (out.as_object_mut(), known.as_object()) {
        for (key, value) in known {
            if target.get(key).is_none_or(blank) && !blank(value) {
                target.insert(key.clone(), value.clone());
            }
        }
        target.insert("ChapterInfo".into(), chapter_info(license));
        let reference = &license.metadata["content_reference"];
        if reference.is_object() {
            target.insert("ContentReference".into(), reference.clone());
        }
    }
    out
}

pub(super) fn starts_with_pdf(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == b"%PDF"
}

pub(super) fn retried<T>(
    pause: Duration,
    mut attempt: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let mut tries = 1;
    loop {
        match attempt() {
            Err(err) if tries < MOVE_TRIES && err.kind() != ErrorKind::NotFound => {
                tries += 1;
                std::thread::sleep(pause);
            }
            other => return other,
        }
    }
}

fn taken(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub(super) fn place(
    audio: &Path,
    audio_name: &str,
    extras: &[(PathBuf, String)],
    dir: &Path,
) -> Result<PathBuf, Stop> {
    let created = !dir.exists();
    fs::create_dir_all(dir).map_err(disk)?;
    let dest = dir.join(audio_name);
    let mut moved: Vec<PathBuf> = Vec::new();
    let result = (|| {
        if taken(&dest) {
            return Err(Stop::Failed(format!(
                "This title is already on disk: {}",
                dest.display()
            )));
        }
        for (from, name) in extras {
            let to = dir.join(name);
            if taken(&to) {
                continue;
            }
            retried(MOVE_PAUSE, || fs::rename(from, &to)).map_err(disk)?;
            moved.push(to);
        }
        let _ = retried(MOVE_PAUSE, || settle(audio));
        retried(MOVE_PAUSE, || fs::rename(audio, &dest)).map_err(disk)
    })();
    match result {
        Ok(()) => Ok(dest),
        Err(stop) => {
            moved.iter().for_each(|p| remove(p));
            if created {
                let _ = fs::remove_dir(dir);
            }
            Err(stop)
        }
    }
}
