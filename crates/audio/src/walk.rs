use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::error::{Error, Result};
use crate::names::split_ext;

pub const AUDIO_EXTENSIONS: &[&str] = &["m4b", "m4a", "mp3", "ogg", "opus", "flac"];
const SKIP_DIRS: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "@eadir",
    "#recycle",
    "lost+found",
];
const SETTLE_SECS: i64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Cover,
    Pdf,
    Cue,
    Meta,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Audio => "audio",
            Kind::Cover => "cover",
            Kind::Pdf => "pdf",
            Kind::Cue => "cue",
            Kind::Meta => "meta",
        }
    }
}

pub fn kind_of(ext: &str) -> Option<Kind> {
    Some(match ext {
        e if AUDIO_EXTENSIONS.contains(&e) => Kind::Audio,
        "jpg" | "jpeg" | "png" => Kind::Cover,
        "pdf" => Kind::Pdf,
        "cue" => Kind::Cue,
        "metadata.json" => Kind::Meta,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub rel: String,
    pub kind: Kind,
    pub size: u64,
    pub mtime: i64,
}

pub fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub fn is_settled(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| now_secs() - mtime_secs(&meta) >= SETTLE_SECS)
}

pub fn settle(path: &Path) -> std::io::Result<()> {
    let past = SystemTime::now() - Duration::from_secs(SETTLE_SECS as u64 * 2);
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)?
        .set_modified(past)
}

pub fn walk(
    root: &Path,
    include: &[PathBuf],
    cancelled: &dyn Fn() -> bool,
    on_found: &dyn Fn(usize),
) -> Result<Vec<Entry>> {
    let now = now_secs();
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    let mut first = true;
    while let Some((dir, rel)) = stack.pop() {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if first => return Err(e.into()),
            Err(_) => continue,
        };
        first = false;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let child = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if file_type.is_dir() {
                let lower = name.to_lowercase();
                if name.starts_with('.') || SKIP_DIRS.contains(&lower.as_str()) {
                    continue;
                }
                stack.push((entry.path(), child));
                continue;
            }
            if !file_type.is_file() || name.starts_with('.') {
                continue;
            }
            let (_, ext) = split_ext(&name);
            let Some(kind) = kind_of(&ext) else { continue };
            let Ok(meta) = entry.metadata() else { continue };
            let mtime = mtime_secs(&meta);
            let fresh = now - mtime < SETTLE_SECS && !include.contains(&entry.path());
            if kind == Kind::Audio && (meta.len() == 0 || fresh) {
                continue;
            }
            out.push(Entry {
                rel: child,
                kind,
                size: meta.len(),
                mtime,
            });
            if kind == Kind::Audio {
                on_found(out.len());
            }
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_files_are_listed_straight_away() {
        let dir = tempfile::tempdir().unwrap();
        let book = dir.path().join("Book [B000000001].m4b");
        std::fs::write(&book, b"audio").unwrap();
        let listed = || walk(dir.path(), &[], &|| false, &|_| {}).unwrap();
        assert!(listed().is_empty());
        assert!(!is_settled(&book));
        settle(&book).unwrap();
        assert!(is_settled(&book));
        assert_eq!(listed().len(), 1);
    }

    #[test]
    fn a_named_fresh_file_is_listed() {
        let dir = tempfile::tempdir().unwrap();
        let book = dir.path().join("Book [B000000001].m4b");
        let other = dir.path().join("Other [B000000002].m4b");
        std::fs::write(&book, b"audio").unwrap();
        std::fs::write(&other, b"audio").unwrap();
        let listed = |include: &[PathBuf]| walk(dir.path(), include, &|| false, &|_| {}).unwrap();
        let found = listed(std::slice::from_ref(&book));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rel, "Book [B000000001].m4b");
        assert!(listed(&[dir.path().join("missing.m4b")]).is_empty());
    }
}
