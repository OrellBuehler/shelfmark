use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use shelfmark_model::*;
use shelfmark_reading::SendTarget;

use crate::state::{AppState, OpenLibrary};
use crate::{R, e, lock};

pub const EMAIL: &str = "email";
const NATIVE: [&str; 4] = ["AZW3", "AZW", "MOBI", "PDF"];
const SOURCES: [&str; 2] = ["EPUB", "KEPUB"];
const LISTED: usize = 500;
const NAME_CHARS: usize = 120;
const KEEP_CONVERTED: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const SERVER_ONLY: &str = "Kindle delivery is only available on a Shelfmark server";

#[derive(Clone, Debug)]
pub struct LinkedDevice {
    pub id: i64,
    pub name: String,
    pub kindle: bool,
    pub last_seen: Option<i64>,
}

pub trait DeviceStore: Send + Sync {
    fn devices(&self, user: i64) -> Result<Vec<LinkedDevice>, String>;
}

#[derive(Default)]
pub struct Hub {
    pub(crate) devices: OnceLock<Arc<dyn DeviceStore>>,
    converting: Mutex<()>,
    pub(crate) wake: tokio::sync::Notify,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    smtp: bool,
    email: Option<EmailTarget>,
    devices: Vec<DeviceTarget>,
    queue: Vec<QueueRow>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EmailTarget {
    address: String,
    auto: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceTarget {
    id: i64,
    target: String,
    name: String,
    kind: &'static str,
    last_seen: Option<i64>,
    auto: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueueRow {
    target: String,
    book_id: BookId,
    title: String,
    authors: Vec<String>,
    queued: String,
    delivered: Option<String>,
    error: Option<String>,
}

pub struct Pending {
    pub id: BookId,
    pub uuid: Option<String>,
    pub name: String,
}

pub fn device_target(id: i64) -> String {
    format!("device:{id}")
}

fn owned(state: &AppState, user: i64) -> R<Vec<LinkedDevice>> {
    match state.kindle.devices.get() {
        Some(store) => store.devices(user),
        None => Err(SERVER_ONLY.into()),
    }
}

fn check_target(state: &AppState, open: &OpenLibrary, user: i64, target: &str) -> R<()> {
    let devices = owned(state, user)?;
    if target == EMAIL {
        let set = open
            .reading
            .send_target(user, EMAIL)
            .map_err(e)?
            .is_some_and(|t| t.address.is_some());
        return if set {
            Ok(())
        } else {
            Err("Set your Kindle email address first".into())
        };
    }
    let known = target
        .strip_prefix("device:")
        .and_then(|id| id.parse::<i64>().ok())
        .is_some_and(|id| devices.iter().any(|d| d.id == id));
    if known {
        Ok(())
    } else {
        Err("That device is not linked to your account".into())
    }
}

pub fn convertible(formats: &[String]) -> Option<&'static str> {
    SOURCES
        .into_iter()
        .find(|s| formats.iter().any(|f| f.eq_ignore_ascii_case(s)))
}

fn native(formats: &[String]) -> Option<&'static str> {
    NATIVE
        .into_iter()
        .find(|n| formats.iter().any(|f| f.eq_ignore_ascii_case(n)))
}

fn unreadable(book: &Book) -> String {
    format!(
        "No format a Kindle can read (has {})",
        book.summary.formats.join(", ")
    )
}

pub fn file_name(book: &Book, format: &str) -> String {
    let title = book.summary.title.trim();
    let base = match book.summary.authors.first() {
        Some(author) => format!("{title} - {}", author.trim()),
        None => title.to_string(),
    };
    let clean: String = base
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .take(NAME_CHARS)
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    let clean = if clean.is_empty() { "book" } else { clean };
    format!(
        "{clean} ({}).{}",
        book.summary.id,
        format.to_ascii_lowercase()
    )
}

pub fn thumbnail_bytes(cover: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(cover).ok()?;
    let thumb = shelfmark_library::decode_image(&bytes)
        .ok()?
        .thumbnail(330, 470)
        .to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(Cursor::new(&mut out), 85)
        .encode_image(&thumb)
        .ok()?;
    Some(out)
}

fn sweep_converted(dir: &Path, book: BookId, keep: &Path) {
    let own = format!("{book}-");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| SystemTime::now().duration_since(at).ok())
            .is_some_and(|age| age > KEEP_CONVERTED);
        if stale || entry.file_name().to_string_lossy().starts_with(&own) {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn converted(state: &AppState, open: &OpenLibrary, book: &Book, source: &str) -> R<PathBuf> {
    let lib = &open.library;
    let id = book.summary.id;
    let src = lib.format_path(id, source).map_err(e)?;
    let file = std::fs::metadata(&src).map_err(e)?;
    let mut hasher = DefaultHasher::new();
    (
        file.len(),
        file.modified().ok(),
        &book.summary.last_modified,
    )
        .hash(&mut hasher);
    let dir = state.cache_dir.join("convert");
    let out = dir.join(format!("{id}-{:016x}.azw3", hasher.finish()));
    let _one = lock(&state.kindle.converting);
    if out.is_file() {
        return Ok(out);
    }
    std::fs::create_dir_all(&dir).map_err(e)?;
    sweep_converted(&dir, id, &out);
    let meta = lib.metadata(id).map_err(e)?;
    let cover = lib
        .cover_path(id)
        .ok()
        .flatten()
        .and_then(|p| std::fs::read(p).ok());
    let part = dir.join(format!("{id}.part"));
    let made = shelfmark_convert::epub_to_azw3(&src, &part, &meta, cover.as_deref())
        .map_err(|err| format!("Could not convert {source} to AZW3: {err}"))
        .and_then(|()| std::fs::rename(&part, &out).map_err(e));
    if made.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    made.map(|()| out)
}

fn auto_enqueue(open: &OpenLibrary, user: i64, target: &str) -> R<()> {
    let after = open
        .reading
        .send_target(user, target)
        .map_err(e)?
        .and_then(|t| t.auto_after);
    if let Some(after) = after {
        let new = open.library.book_ids_after(after).map_err(e)?;
        open.reading.enqueue_new(user, target, &new).map_err(e)?;
    }
    Ok(())
}

pub fn status(state: &AppState, user: i64) -> R<Status> {
    let devices = owned(state, user)?;
    let open = state.current()?;
    let targets = open.reading.send_targets(user).map_err(e)?;
    let auto = |name: &str| {
        targets
            .iter()
            .any(|t| t.target == name && t.auto_after.is_some())
    };
    let email = targets
        .iter()
        .find(|t| t.target == EMAIL)
        .and_then(|t| t.address.clone())
        .map(|address| EmailTarget {
            address,
            auto: auto(EMAIL),
        });
    let devices = devices
        .into_iter()
        .map(|d| {
            let target = device_target(d.id);
            DeviceTarget {
                id: d.id,
                auto: auto(&target),
                target,
                name: d.name,
                kind: if d.kindle { "kindle" } else { "koreader" },
                last_seen: d.last_seen,
            }
        })
        .collect();
    let mut rows = open.reading.send_queue(user).map_err(e)?;
    rows.truncate(LISTED);
    let mut books: HashMap<BookId, BookSummary> = HashMap::new();
    if !rows.is_empty() {
        for book in open.library.list_books(&ListQuery::default()).map_err(e)? {
            books.insert(book.id, book);
        }
    }
    let queue = rows
        .into_iter()
        .filter_map(|row| {
            let book = books.get(&row.book_id)?;
            Some(QueueRow {
                target: row.target,
                book_id: row.book_id,
                title: book.title.clone(),
                authors: book.authors.clone(),
                queued: row.queued,
                delivered: row.delivered,
                error: row.error,
            })
        })
        .collect();
    Ok(Status {
        smtp: false,
        email,
        devices,
        queue,
    })
}

pub fn set_auto(state: &AppState, user: i64, target: String, auto: bool) -> R<()> {
    let open = state.current()?;
    check_target(state, &open, user, &target)?;
    let current = open.reading.send_target(user, &target).map_err(e)?;
    let auto_after = match (auto, current.as_ref().and_then(|t| t.auto_after)) {
        (false, _) => None,
        (true, Some(after)) => Some(after),
        (true, None) => Some(open.library.last_book_id().map_err(e)?),
    };
    open.reading
        .put_send_target(&SendTarget {
            user,
            address: current.and_then(|t| t.address),
            target,
            auto_after,
        })
        .map_err(e)
}

pub fn send(state: &AppState, user: i64, ids: Vec<BookId>, target: String) -> R<usize> {
    let open = state.current()?;
    check_target(state, &open, user, &target)?;
    let mut known = Vec::new();
    for id in ids {
        if open.library.has_book(id).map_err(e)? {
            known.push(id);
        }
    }
    open.reading.enqueue(user, &target, &known).map_err(e)?;
    state.kindle.wake.notify_one();
    Ok(known.len())
}

pub fn remove(state: &AppState, user: i64, target: String, book: BookId) -> R<()> {
    owned(state, user)?;
    state
        .current()?
        .reading
        .unqueue(user, &target, book)
        .map_err(e)
}

pub fn device_pending(state: &AppState, user: i64, device: i64) -> R<Vec<Pending>> {
    let open = state.current()?;
    let target = device_target(device);
    auto_enqueue(&open, user, &target)?;
    let mut pending = Vec::new();
    for id in open.reading.send_pending(user, &target).map_err(e)? {
        let Ok(book) = open.library.get_book(id) else {
            continue;
        };
        let formats = &book.summary.formats;
        let (format, uuid) = match (native(formats), convertible(formats)) {
            (Some(format), _) => (format, None),
            (None, Some(_)) => ("AZW3", Some(book.uuid.clone())),
            (None, None) => {
                open.reading
                    .mark_failed(user, &target, id, &unreadable(&book))
                    .map_err(e)?;
                continue;
            }
        };
        pending.push(Pending {
            id,
            uuid,
            name: file_name(&book, format),
        });
    }
    Ok(pending)
}

pub fn device_queue(state: &AppState, user: i64, device: i64) -> R<Vec<BookId>> {
    let open = state.current()?;
    let target = device_target(device);
    auto_enqueue(&open, user, &target)?;
    open.reading.send_listed(user, &target).map_err(e)
}

pub type DeviceFile = (PathBuf, &'static str, String);

pub fn device_file(state: &AppState, id: BookId) -> R<Option<DeviceFile>> {
    let open = state.current()?;
    let Ok(book) = open.library.get_book(id) else {
        return Ok(None);
    };
    let formats = &book.summary.formats;
    let (path, format) = match (native(formats), convertible(formats)) {
        (Some(format), _) => (open.library.format_path(id, format).map_err(e)?, format),
        (None, Some(source)) => (converted(state, &open, &book, source)?, "AZW3"),
        (None, None) => return Err(unreadable(&book)),
    };
    Ok(Some((
        path,
        crate::media::mime(format),
        file_name(&book, format),
    )))
}

pub fn device_failed(state: &AppState, user: i64, device: i64, book: BookId, error: &str) -> R<()> {
    state
        .current()?
        .reading
        .mark_failed(user, &device_target(device), book, error)
        .map_err(e)
}

pub fn device_thumbnail(state: &AppState, id: BookId) -> Option<Vec<u8>> {
    let cover = state
        .current()
        .ok()?
        .library
        .cover_path(id)
        .ok()
        .flatten()?;
    thumbnail_bytes(&cover)
}

pub fn device_done(state: &AppState, user: i64, device: i64, book: BookId) -> R<bool> {
    state
        .current()?
        .reading
        .mark_sent(user, &device_target(device), book)
        .map_err(e)
}

pub fn forget_device(state: &AppState, user: i64, device: i64) -> R<()> {
    state
        .current()?
        .reading
        .remove_send_target(user, &device_target(device))
        .map_err(e)
}
