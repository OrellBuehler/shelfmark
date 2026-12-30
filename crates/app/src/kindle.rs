use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, Message, SmtpTransport, Transport};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shelfmark_convert::Places;
use shelfmark_model::*;
use shelfmark_reading::{DeviceState, SendTarget};

use crate::device_files::{self, DeviceReport, Matcher};
use crate::device_library::{self, Browse, Grouping, MetaRequest};
use crate::send_rules::{self, SendRules};
use crate::state::{AppState, OpenLibrary};
use crate::sync::{Books, PAGED, is_cfi, is_id, page_cfi};
use crate::{R, e, lock};

pub const EMAIL: &str = "email";
const NATIVE: [&str; 4] = ["AZW3", "AZW", "MOBI", "PDF"];
const SOURCES: [&str; 2] = ["EPUB", "KEPUB"];
const LISTED: usize = 500;
const NAME_CHARS: usize = 120;
const KEEP_CONVERTED: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const DOMAINS: [&str; 3] = ["kindle.com", "free.kindle.com", "kindle.cn"];
const MAX_EMAIL: u64 = 50 << 20;
const SMTP_TIMEOUT: Duration = Duration::from_secs(120);
const NO_SMTP: &str = "This server has no mail server set up (SHELFMARK_SMTP_HOST)";
const SERVER_ONLY: &str = "Kindle delivery is only available on a Shelfmark server";

#[derive(Clone, Debug)]
pub struct LinkedDevice {
    pub id: i64,
    pub name: String,
    pub kindle: bool,
    pub last_seen: Option<i64>,
    pub state: Option<DeviceCondition>,
    pub state_at: Option<i64>,
    pub last_sync: Option<DeviceSync>,
    pub last_crash: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeviceCondition {
    pub battery: Option<u64>,
    pub charging: Option<bool>,
    pub model: Option<String>,
    pub koreader: Option<String>,
    pub plugin: Option<u64>,
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub wifi: Option<String>,
    pub books: Option<u64>,
    pub firmware: Option<String>,
    pub memory: Option<u64>,
    pub available: Option<u64>,
    pub used: Option<u64>,
    pub started: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct DeviceSync {
    pub at: i64,
    pub ok: bool,
    pub manual: bool,
    pub received: i64,
    pub removed: i64,
    pub failed: i64,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
}

pub trait DeviceStore: Send + Sync {
    fn devices(&self, user: i64) -> Result<Vec<LinkedDevice>, String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    StartTls,
    Tls,
    None,
}

#[derive(Clone)]
pub struct Smtp {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub user: Option<String>,
    pub password: Option<String>,
    pub from: String,
}

#[derive(Default)]
pub struct Hub {
    pub(crate) devices: OnceLock<Arc<dyn DeviceStore>>,
    pub(crate) smtp: OnceLock<(Smtp, Mailbox)>,
    converting: Mutex<()>,
    pub(crate) wake: tokio::sync::Notify,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "KindleStatus")]
pub struct Status {
    smtp: bool,
    sender: Option<String>,
    email: Option<EmailTarget>,
    devices: Vec<DeviceTarget>,
    queue: Vec<QueueRow>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct EmailTarget {
    address: String,
    auto: bool,
    rules: Option<SendRules>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct DeviceTarget {
    id: i64,
    target: String,
    name: String,
    kind: &'static str,
    last_seen: Option<i64>,
    state: Option<DeviceCondition>,
    state_at: Option<i64>,
    auto: bool,
    rules: Option<SendRules>,
    remove_finished: bool,
    books: usize,
    files: Option<usize>,
    files_at: Option<i64>,
    last_sync: Option<DeviceSync>,
    last_crash: Option<i64>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct QueueRow {
    target: String,
    book_id: BookId,
    title: String,
    authors: Vec<String>,
    queued: String,
    delivered: Option<String>,
    error: Option<String>,
    on_device: bool,
    removing: bool,
}

pub struct Pending {
    pub id: BookId,
    pub uuid: Option<String>,
    pub name: String,
}

pub fn device_target(id: i64) -> String {
    format!("device:{id}")
}

pub(crate) fn owned(state: &AppState, user: i64) -> R<Vec<LinkedDevice>> {
    match state.kindle.devices.get() {
        Some(store) => store.devices(user),
        None => Err(SERVER_ONLY.into()),
    }
}

pub(crate) fn check_target(state: &AppState, open: &OpenLibrary, user: i64, target: &str) -> R<()> {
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
        "No format this device can read (has {})",
        book.summary.formats.join(", ")
    )
}

pub fn file_name(book: &Book, format: &str) -> String {
    format!(
        "{} ({}).{}",
        base_name(book),
        book.summary.id,
        format.to_ascii_lowercase()
    )
}

fn base_name(book: &Book) -> String {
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
    if clean.is_empty() { "book" } else { clean }.to_string()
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
        let older = path.extension() == keep.extension()
            && entry.file_name().to_string_lossy().starts_with(&own);
        if stale || older {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn converted_path(state: &AppState, book: &Book, src: &Path, ext: &str) -> R<PathBuf> {
    let file = std::fs::metadata(src).map_err(e)?;
    let mut hasher = DefaultHasher::new();
    (
        file.len(),
        file.modified().ok(),
        &book.summary.last_modified,
    )
        .hash(&mut hasher);
    let name = format!("{}-{:016x}.{ext}", book.summary.id, hasher.finish());
    Ok(state.cache_dir.join("convert").join(name))
}

fn convert_once(
    state: &AppState,
    open: &OpenLibrary,
    book: &Book,
    out: PathBuf,
    make: impl FnOnce(&Path, &Metadata, Option<&[u8]>) -> R<()>,
) -> R<PathBuf> {
    let lib = &open.library;
    let id = book.summary.id;
    let _one = lock(&state.kindle.converting);
    if out.is_file() {
        return Ok(out);
    }
    let dir = state.cache_dir.join("convert");
    std::fs::create_dir_all(&dir).map_err(e)?;
    sweep_converted(&dir, id, &out);
    let meta = lib.metadata(id).map_err(e)?;
    let cover = lib
        .cover_path(id)
        .ok()
        .flatten()
        .and_then(|p| std::fs::read(p).ok());
    let part = dir.join(format!("{id}.part"));
    let made =
        make(&part, &meta, cover.as_deref()).and_then(|()| std::fs::rename(&part, &out).map_err(e));
    if made.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    made.map(|()| out)
}

fn converted(state: &AppState, open: &OpenLibrary, book: &Book, source: &str) -> R<PathBuf> {
    let src = open
        .library
        .format_path(book.summary.id, source)
        .map_err(e)?;
    let out = converted_path(state, book, &src, "azw3")?;
    convert_once(state, open, book, out, |part, meta, cover| {
        shelfmark_convert::epub_to_azw3(&src, part, meta, cover)
            .map_err(|err| format!("Could not convert {source} to AZW3: {err}"))
    })
}

fn cut_pages(state: &AppState, open: &OpenLibrary, book: &Book, src: &Path) -> Option<PathBuf> {
    let out = converted_path(state, book, src, "epub").ok()?;
    if out.is_file() {
        return Some(out);
    }
    let pages = shelfmark_convert::page_pictures(src).ok()??;
    convert_once(state, open, book, out, |part, meta, cover| {
        pages.write(part, meta, cover).map_err(e)
    })
    .ok()
}

fn in_cut_pages(state: &AppState, open: &OpenLibrary, book: &Book, position: Option<&str>) -> bool {
    position.is_some_and(|p| p.contains(CUT_POSITION))
        && open
            .library
            .format_path(book.summary.id, "EPUB")
            .is_ok_and(|src| {
                converted_path(state, book, &src, "epub").is_ok_and(|out| out.is_file())
                    || shelfmark_convert::page_pictures(&src).is_ok_and(|found| found.is_some())
            })
}

pub(crate) fn file_to_send(
    state: &AppState,
    open: &OpenLibrary,
    book: &Book,
    format: &str,
) -> R<PathBuf> {
    let path = open
        .library
        .format_path(book.summary.id, format)
        .map_err(e)?;
    if !format.eq_ignore_ascii_case("EPUB") {
        return Ok(path);
    }
    Ok(cut_pages(state, open, book, &path).unwrap_or(path))
}

pub fn status(state: &AppState, user: i64) -> R<Status> {
    let devices = owned(state, user)?;
    let open = state.current()?;
    let targets = open.reading.send_targets(user).map_err(e)?;
    let mut rules = send_rules::stored(&open, user)?;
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
            rules: rules.remove(EMAIL),
        });
    let there = open.reading.on_devices(user).map_err(e)?;
    let reported = open.reading.file_counts(user).map_err(e)?;
    let mut devices_out = Vec::new();
    for d in devices {
        let target = device_target(d.id);
        let files = reported.get(&target).copied();
        devices_out.push(DeviceTarget {
            remove_finished: open.reading.remove_finished(user, &target).map_err(e)?,
            books: there.iter().filter(|(t, _, _)| *t == target).count(),
            ..DeviceTarget {
                id: d.id,
                auto: auto(&target),
                rules: rules.remove(&target),
                target: target.clone(),
                name: d.name,
                kind: if d.kindle { "kindle" } else { "koreader" },
                last_seen: d.last_seen,
                state: d.state,
                state_at: d.state_at,
                remove_finished: false,
                books: 0,
                files: files.map(|(count, _)| count),
                files_at: files.map(|(_, at)| at),
                last_sync: d.last_sync,
                last_crash: d.last_crash,
            }
        });
    }
    let devices = devices_out;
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
            let found = there
                .iter()
                .find(|(target, id, _)| *target == row.target && *id == row.book_id);
            Some(QueueRow {
                on_device: found.is_some(),
                removing: found.is_some_and(|(_, _, remove)| *remove),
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
        smtp: state.kindle.smtp.get().is_some(),
        sender: state
            .kindle
            .smtp
            .get()
            .map(|(_, from)| from.email.to_string()),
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

pub fn sender(smtp: &Smtp) -> R<Mailbox> {
    smtp.from
        .parse()
        .map_err(|err| format!("SHELFMARK_SMTP_FROM {}: {err}", smtp.from))
}

fn kindle_address(address: &str) -> R<String> {
    let address = address.trim().to_ascii_lowercase();
    let parsed: Address = address
        .parse()
        .map_err(|_| "That is not an email address".to_string())?;
    if !DOMAINS.contains(&parsed.domain()) {
        return Err(format!("A Kindle address ends in @{}", DOMAINS.join(", @")));
    }
    Ok(address)
}

pub fn set_email(state: &AppState, user: i64, address: Option<String>, auto: bool) -> R<()> {
    owned(state, user)?;
    let open = state.current()?;
    let Some(address) = address.filter(|a| !a.trim().is_empty()) else {
        return open.reading.remove_send_target(user, EMAIL).map_err(e);
    };
    if state.kindle.smtp.get().is_none() {
        return Err(NO_SMTP.into());
    }
    let address = kindle_address(&address)?;
    let current = open.reading.send_target(user, EMAIL).map_err(e)?;
    open.reading
        .put_send_target(&SendTarget {
            user,
            target: EMAIL.into(),
            address: Some(address),
            auto_after: current.and_then(|t| t.auto_after),
        })
        .map_err(e)?;
    set_auto(state, user, EMAIL.into(), auto)
}

fn transport(smtp: &Smtp) -> R<SmtpTransport> {
    let builder = match smtp.security {
        Security::Tls => SmtpTransport::relay(&smtp.host).map_err(e)?,
        Security::StartTls => SmtpTransport::starttls_relay(&smtp.host).map_err(e)?,
        Security::None => SmtpTransport::builder_dangerous(smtp.host.as_str()),
    };
    let builder = builder.port(smtp.port).timeout(Some(SMTP_TIMEOUT));
    Ok(match (&smtp.user, &smtp.password) {
        (Some(user), Some(password)) => {
            builder.credentials(Credentials::new(user.clone(), password.clone()))
        }
        _ => builder,
    }
    .build())
}

fn message(
    from: &Mailbox,
    to: &str,
    subject: &str,
    name: String,
    mime: &str,
    body: Vec<u8>,
) -> R<Message> {
    let to: Address = to.parse().map_err(e)?;
    let kind = ContentType::parse(mime).map_err(e)?;
    Message::builder()
        .from(from.clone())
        .to(Mailbox::new(None, to))
        .subject(subject)
        .multipart(
            MultiPart::mixed()
                .singlepart(SinglePart::plain("Sent by Shelfmark.\n".to_string()))
                .singlepart(Attachment::new(name).body(body, kind)),
        )
        .map_err(e)
}

fn book_message(
    state: &AppState,
    open: &OpenLibrary,
    from: &Mailbox,
    to: &str,
    id: BookId,
) -> R<Message> {
    let book = open.library.get_book(id).map_err(e)?;
    let format = ["EPUB", "PDF"]
        .into_iter()
        .find(|f| {
            book.summary
                .formats
                .iter()
                .any(|b| b.eq_ignore_ascii_case(f))
        })
        .ok_or_else(|| {
            format!(
                "Send to Kindle takes EPUB or PDF (has {})",
                book.summary.formats.join(", ")
            )
        })?;
    let size = |path: &Path| std::fs::metadata(path).map(|m| m.len()).map_err(e);
    let mut path = file_to_send(state, open, &book, format)?;
    if size(&path)? > MAX_EMAIL {
        path = open.library.format_path(id, format).map_err(e)?;
    }
    if size(&path)? > MAX_EMAIL {
        return Err(format!(
            "The file is larger than the {} MB Amazon accepts by email",
            MAX_EMAIL >> 20
        ));
    }
    let name = format!("{}.{}", base_name(&book), format.to_ascii_lowercase());
    let body = std::fs::read(&path).map_err(e)?;
    message(
        from,
        to,
        &book.summary.title,
        name,
        crate::media::mime(format),
        body,
    )
}

pub fn test_email(state: &AppState, user: i64) -> R<()> {
    let (smtp, from) = state.kindle.smtp.get().ok_or(NO_SMTP)?;
    let open = state.current()?;
    let address = open
        .reading
        .send_target(user, EMAIL)
        .map_err(e)?
        .and_then(|t| t.address)
        .ok_or("Set your Kindle email address first")?;
    let text =
        "This test document was sent by Shelfmark. Books you send will arrive the same way.\n";
    let mail = message(
        from,
        &address,
        "Shelfmark test",
        "Shelfmark test.txt".into(),
        "text/plain; charset=utf-8",
        text.as_bytes().to_vec(),
    )?;
    transport(smtp)?.send(&mail).map_err(e)?;
    Ok(())
}

pub fn sweep(state: &AppState) -> R<()> {
    let Some((smtp, from)) = state.kindle.smtp.get() else {
        return Ok(());
    };
    let open = state.current()?;
    let mut mailer = None;
    for target in open.reading.send_targets_named(EMAIL).map_err(e)? {
        let Some(address) = &target.address else {
            continue;
        };
        let user = target.user;
        send_rules::auto_enqueue(state, &open, user, EMAIL)?;
        for id in open.reading.send_pending(user, EMAIL).map_err(e)? {
            let mail = match book_message(state, &open, from, address, id) {
                Ok(mail) => mail,
                Err(err) => {
                    open.reading.mark_failed(user, EMAIL, id, &err).map_err(e)?;
                    continue;
                }
            };
            let mailer = match &mailer {
                Some(mailer) => mailer,
                None => mailer.insert(transport(smtp)?),
            };
            match mailer.send(&mail) {
                Ok(_) => {
                    open.reading.mark_sent(user, EMAIL, id).map_err(e)?;
                }
                Err(err) if err.is_permanent() => {
                    open.reading
                        .mark_failed(user, EMAIL, id, &err.to_string())
                        .map_err(e)?;
                }
                Err(err) => return Err(format!("{}:{}: {err}", smtp.host, smtp.port)),
            }
        }
    }
    Ok(())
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

pub(crate) enum Choice {
    Have(String),
    Convert(&'static str),
}

pub(crate) fn choose(formats: &[String], kindle: bool) -> Option<Choice> {
    if kindle {
        return match (native(formats), convertible(formats)) {
            (Some(format), _) => Some(Choice::Have(format.to_string())),
            (None, Some(source)) => Some(Choice::Convert(source)),
            (None, None) => None,
        };
    }
    ["EPUB", "PDF"]
        .into_iter()
        .find(|w| formats.iter().any(|f| f.eq_ignore_ascii_case(w)))
        .map(str::to_string)
        .or_else(|| formats.first().map(|f| f.to_ascii_uppercase()))
        .map(Choice::Have)
}

pub fn device_pending(state: &AppState, user: i64, device: i64, kindle: bool) -> R<Vec<Pending>> {
    let open = state.current()?;
    let target = device_target(device);
    send_rules::auto_enqueue(state, &open, user, &target)?;
    let mut pending = Vec::new();
    for id in open.reading.send_pending(user, &target).map_err(e)? {
        let Ok(book) = open.library.get_book(id) else {
            continue;
        };
        let (format, uuid) = match choose(&book.summary.formats, kindle) {
            Some(Choice::Have(format)) => (format, None),
            Some(Choice::Convert(_)) => ("AZW3".to_string(), Some(book.uuid.clone())),
            None => {
                open.reading
                    .mark_failed(user, &target, id, &unreadable(&book))
                    .map_err(e)?;
                continue;
            }
        };
        pending.push(Pending {
            id,
            uuid,
            name: file_name(&book, &format),
        });
    }
    Ok(pending)
}

pub fn device_queue(state: &AppState, user: i64, device: i64) -> R<Vec<BookId>> {
    let open = state.current()?;
    let target = device_target(device);
    send_rules::auto_enqueue(state, &open, user, &target)?;
    open.reading.send_listed(user, &target).map_err(e)
}

pub fn device_books(state: &AppState, user: i64, device: i64) -> R<Vec<BookId>> {
    let target = device_target(device);
    let there = state.current()?.reading.on_devices(user).map_err(e)?;
    Ok(there
        .into_iter()
        .filter(|(on, _, _)| *on == target)
        .map(|(_, book, _)| book)
        .collect())
}

pub fn device_name(state: &AppState, id: BookId, format: &str) -> R<String> {
    let book = state.current()?.library.get_book(id).map_err(e)?;
    Ok(file_name(&book, format))
}

pub type DeviceFile = (PathBuf, &'static str, String);

pub fn device_file(state: &AppState, id: BookId, kindle: bool) -> R<Option<DeviceFile>> {
    let open = state.current()?;
    let Ok(book) = open.library.get_book(id) else {
        return Ok(None);
    };
    let (path, format) = match choose(&book.summary.formats, kindle) {
        Some(Choice::Have(format)) => (file_to_send(state, &open, &book, &format)?, format),
        Some(Choice::Convert(source)) => {
            (converted(state, &open, &book, source)?, "AZW3".to_string())
        }
        None => return Err(unreadable(&book)),
    };
    Ok(Some((
        path,
        crate::media::mime(&format),
        file_name(&book, &format),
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

const MAX_POSITION: usize = 2000;
const CUT_POSITION: &str = "/body/main/div";

#[derive(Deserialize)]
pub struct DeviceProgress {
    fraction: f64,
    #[serde(default)]
    position: Option<String>,
    #[serde(default)]
    cfi: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    at: Option<f64>,
    #[serde(default)]
    now: Option<f64>,
}

pub fn set_remove_finished(state: &AppState, user: i64, target: String, on: bool) -> R<()> {
    let open = state.current()?;
    check_target(state, &open, user, &target)?;
    if target == EMAIL {
        return Err("Only a device can remove finished books".into());
    }
    open.reading
        .set_remove_finished(user, &target, on)
        .map_err(e)
}

pub fn remove_from_device(state: &AppState, user: i64, target: String, book: BookId) -> R<()> {
    owned(state, user)?;
    let asked = state
        .current()?
        .reading
        .ask_removal(user, &target, book, true)
        .map_err(e)?;
    if asked {
        Ok(())
    } else {
        Err("That book is not on the device".into())
    }
}

pub(crate) fn whole<'de, D: serde::Deserializer<'de>>(from: D) -> Result<i64, D::Error> {
    Ok(f64::deserialize(from)? as i64)
}

pub(crate) fn whole_or_none<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<i64>, D::Error> {
    Ok(Option::<f64>::deserialize(from)?.map(|n| n as i64))
}

pub(crate) fn wholes<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<i64>, D::Error> {
    Ok(Vec::<f64>::deserialize(from)?
        .into_iter()
        .map(|n| n as i64)
        .collect())
}

const MAX_INVENTORY: usize = 20_000;

#[derive(Deserialize)]
pub struct Inventory {
    #[serde(deserialize_with = "wholes")]
    books: Vec<BookId>,
}

fn device_inventory(state: &AppState, user: i64, device: i64, has: Inventory) -> R<Option<Value>> {
    if has.books.len() > MAX_INVENTORY {
        return Err(format!("An inventory has at most {MAX_INVENTORY} books"));
    }
    let open = state.current()?;
    let target = device_target(device);
    let mut known = Vec::new();
    for id in has.books {
        if id > 0 && open.library.has_book(id).map_err(e)? {
            known.push(id);
        }
    }
    let remove = open
        .reading
        .set_inventory(user, &target, &known)
        .map_err(e)?;
    let finished = open.reading.remove_finished(user, &target).map_err(e)?;
    Ok(Some(
        json!({ "remove": remove, "removeFinished": finished }),
    ))
}

const MAX_ANNOTATIONS: usize = 2000;
const MAX_TEXT: usize = 20_000;
const SAME_TIME: i64 = 60;
const OWN: &str = "ko-";

#[derive(Deserialize)]
pub struct DeviceAnnotations {
    annotations: Vec<DeviceAnnotation>,
    #[serde(default)]
    deleted: Vec<DeviceDeletion>,
    #[serde(default, deserialize_with = "whole_or_none")]
    now: Option<i64>,
}

#[derive(Deserialize)]
struct DeviceDeletion {
    id: String,
    #[serde(deserialize_with = "whole")]
    at: i64,
}

#[derive(Deserialize)]
struct DeviceAnnotation {
    #[serde(default)]
    id: Option<String>,
    datetime: String,
    #[serde(deserialize_with = "whole")]
    created: i64,
    #[serde(default, deserialize_with = "whole_or_none")]
    updated: Option<i64>,
    position: String,
    #[serde(default)]
    end: Option<String>,
    #[serde(default)]
    cfi: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    chapter: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

pub(crate) fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn clipped(text: Option<String>) -> Option<String> {
    let text = text?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(MAX_TEXT).collect())
}

fn device_color(color: Option<&str>) -> &'static str {
    match color.unwrap_or_default() {
        "green" | "olive" => "green",
        "blue" | "cyan" => "blue",
        "red" | "orange" => "pink",
        "purple" => "purple",
        _ => "yellow",
    }
}

fn time() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn clock_error(now: Option<i64>) -> i64 {
    now.map(|now| time() - now)
        .filter(|off| off.abs() >= SAME_TIME)
        .unwrap_or(0)
}

fn device_annotations(
    state: &AppState,
    user: i64,
    device: i64,
    id: BookId,
    sent: DeviceAnnotations,
) -> R<Option<Value>> {
    let open = state.current()?;
    if id <= 0 || !open.library.has_book(id).map_err(e)? {
        return Ok(None);
    }
    if sent.annotations.len().max(sent.deleted.len()) > MAX_ANNOTATIONS {
        return Err(format!("At most {MAX_ANNOTATIONS} annotations at a time"));
    }
    let off = clock_error(sent.now);
    let latest = sent.now.map_or(i64::MAX, |_| time());
    let on_time = |at: i64| (at + off).min(latest);
    let named = |id: String| match id.strip_prefix(OWN) {
        Some(own) => format!("ko{device}-{own}"),
        None => id,
    };
    for gone in sent.deleted {
        open.reading
            .sync_deletion(user, &named(gone.id), on_time(gone.at) * 1000)
            .map_err(e)?;
    }
    let format = match choose(
        &open.library.get_book(id).map_err(e)?.summary.formats,
        false,
    ) {
        Some(Choice::Have(format)) => format,
        _ => String::new(),
    };
    let mut places = (format == "EPUB" && !sent.annotations.is_empty())
        .then(|| places(&open, id))
        .flatten();
    let mut found = Vec::new();
    for a in sent.annotations {
        if a.position.is_empty()
            || a.position.len() > MAX_POSITION
            || a.datetime.len() > 40
            || [&a.cfi, &a.end]
                .into_iter()
                .flatten()
                .any(|at| at.len() > MAX_POSITION)
            || a.id.as_ref().is_some_and(|id| !is_id(id))
        {
            return Err("An annotation has no usable position".into());
        }
        let Some(text) = clipped(a.text) else {
            continue;
        };
        let stamp: String = a.datetime.chars().filter(char::is_ascii_digit).collect();
        let position = match (a.cfi, a.position.parse()) {
            (Some(cfi), _) if is_cfi(&cfi) => cfi,
            (_, Ok(page)) if PAGED.contains(&format.as_str()) => page_cfi(page),
            _ => places
                .as_mut()
                .and_then(|p| {
                    let end = a.end.as_deref().unwrap_or_default();
                    p.between(&a.position, end, &text)
                })
                .unwrap_or_else(|| format!("koreader:{}", a.position)),
        };
        let own = || format!("{OWN}{stamp}-{:016x}", fnv(&a.position));
        found.push((
            Annotation {
                id: named(a.id.unwrap_or_else(own)),
                book_id: id,
                kind: AnnotationKind::Highlight,
                position,
                text: Some(text),
                note: clipped(a.note),
                color: Some(device_color(a.color.as_deref()).into()),
                chapter: clipped(a.chapter),
                created: String::new(),
                updated: String::new(),
            },
            on_time(a.created),
            on_time(a.updated.unwrap_or(a.created)),
        ));
    }
    let saved = open.reading.import_annotations(user, &found).map_err(e)?;
    Ok(Some(json!({ "saved": saved })))
}

#[derive(Deserialize)]
pub struct NotesAsked {
    #[serde(deserialize_with = "whole")]
    now: i64,
    books: HashMap<BookId, f64>,
}

fn device_notes(state: &AppState, user: i64, asked: NotesAsked) -> R<Option<Value>> {
    if asked.books.len() > MAX_INVENTORY {
        return Err(format!("At most {MAX_INVENTORY} books at a time"));
    }
    let open = state.current()?;
    let books = asked.books.iter().map(|(id, at)| (*id, *at as i64));
    let found = open
        .reading
        .highlights_since(user, &books.collect())
        .map_err(e)?;
    let off = clock_error(Some(asked.now));
    let mut books = Books::new(&open);
    let mut notes = Vec::new();
    for change in found.notes {
        let mut told = json!({
            "id": change.id,
            "book": change.book,
            "updated": change.at.div_euclid(1000) - off,
        });
        let Some(a) = change.note else {
            told["deleted"] = true.into();
            notes.push(told);
            continue;
        };
        let text = a.text.unwrap_or_default();
        told["created"] = (change.created - off).into();
        for (name, value) in [("note", a.note), ("color", a.color), ("chapter", a.chapter)] {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                told[name] = value.into();
            }
        }
        if let Some(places) = books.places(change.book) {
            let cfi = match a.position.strip_prefix("koreader:") {
                Some(xpointer) => places.between(xpointer, "", &text),
                None => Some(a.position),
            };
            if let Some(cfi) = cfi
                && let Some(spot) = places.find_cfi(&cfi)
            {
                told["pos0"] = spot.xpointer.into();
                told["pos1"] = places.end(&cfi).into();
            }
        }
        told["text"] = text.into();
        notes.push(told);
    }
    Ok(Some(
        json!({ "cursor": found.cursor, "more": found.more, "notes": notes }),
    ))
}

const MAX_SESSIONS: usize = 5000;

#[derive(Deserialize)]
pub struct DeviceStats {
    sessions: Vec<DeviceSession>,
}

#[derive(Deserialize)]
struct DeviceSession {
    #[serde(deserialize_with = "whole")]
    book: BookId,
    #[serde(deserialize_with = "whole")]
    start: i64,
    #[serde(deserialize_with = "whole")]
    duration: i64,
    #[serde(deserialize_with = "whole")]
    page: i64,
    #[serde(default, deserialize_with = "whole")]
    pages: i64,
}

fn device_stats(state: &AppState, user: i64, device: i64, sent: DeviceStats) -> R<Option<Value>> {
    if sent.sessions.len() > MAX_SESSIONS {
        return Err(format!("At most {MAX_SESSIONS} sessions at a time"));
    }
    let open = state.current()?;
    let mut known: HashMap<BookId, bool> = HashMap::new();
    let mut sessions = Vec::new();
    for s in sent.sessions {
        if s.book < 0 || s.start <= 0 || !(1..=86_400).contains(&s.duration) || s.page < 0 {
            continue;
        }
        let exists = match known.get(&s.book) {
            Some(exists) => *exists,
            None if s.book == 0 => true,
            None => {
                let exists = open.library.has_book(s.book).map_err(e)?;
                known.insert(s.book, exists);
                exists
            }
        };
        if exists {
            sessions.push(shelfmark_reading::Session {
                book_id: s.book,
                page: s.page,
                start: s.start,
                duration: s.duration,
                total_pages: s.pages.max(0),
            });
        }
    }
    let saved = open
        .reading
        .add_sessions(user, &device_target(device), &sessions)
        .map_err(e)?;
    Ok(Some(json!({ "saved": saved })))
}

const MAX_MATCHED: usize = 1000;

#[derive(Deserialize)]
pub struct DeviceFiles {
    files: Vec<OldFile>,
}

#[derive(Deserialize)]
struct OldFile {
    #[serde(deserialize_with = "whole")]
    key: i64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    authors: Option<String>,
    #[serde(default)]
    name: String,
}

fn device_match(state: &AppState, sent: DeviceFiles) -> R<Option<Value>> {
    if sent.files.len() > MAX_MATCHED {
        return Err(format!("At most {MAX_MATCHED} files at a time"));
    }
    let open = state.current()?;
    let books = open.library.list_books(&ListQuery::default()).map_err(e)?;
    let matcher = Matcher::new(&books, "EPUB");
    let mut matches = Vec::new();
    for file in sent.files {
        let (found, _) = matcher.find(
            file.title.as_deref(),
            file.authors.as_deref(),
            &file.name,
            false,
        );
        if let [book] = found[..] {
            let full = open.library.get_book(book.id).map_err(e)?;
            matches.push(json!({
                "key": file.key,
                "id": book.id,
                "title": book.title,
                "name": file_name(&full, "EPUB"),
            }));
        }
    }
    Ok(Some(json!({ "matches": matches })))
}

fn device_adopted(state: &AppState, user: i64, device: i64, id: BookId) -> R<Option<Value>> {
    let open = state.current()?;
    if id <= 0 || !open.library.has_book(id).map_err(e)? {
        return Ok(None);
    }
    let target = device_target(device);
    open.reading.enqueue(user, &target, &[id]).map_err(e)?;
    open.reading.mark_sent(user, &target, id).map_err(e)?;
    Ok(Some(Value::Null))
}

fn device_highlight(state: &AppState, user: i64) -> R<Option<Value>> {
    let open = state.current()?;
    let Some((id, text)) = open.reading.random_highlight(user).map_err(e)? else {
        return Ok(Some(Value::Null));
    };
    let Ok(book) = open.library.get_book(id) else {
        return Ok(Some(Value::Null));
    };
    Ok(Some(json!({
        "text": text.trim(),
        "title": book.summary.title,
        "author": book.summary.authors.join(", "),
    })))
}

pub enum DeviceCall {
    Highlight,
    Match(DeviceFiles),
    Adopted(BookId),
    Stats(DeviceStats),
    Reading(crate::reading::DeviceReading),
    Annotations(BookId, DeviceAnnotations),
    Notes(NotesAsked),
    SetProgress(BookId, DeviceProgress),
    Progress(BookId),
    Inventory(Inventory),
    Files(DeviceReport),
    ForgetFiles,
    Books(Browse, usize),
    Groups(Grouping, usize),
    Book(BookId),
    Want(BookId),
    Meta(MetaRequest),
}

pub fn device_call(state: &AppState, user: i64, device: i64, call: DeviceCall) -> R<Option<Value>> {
    match call {
        DeviceCall::Inventory(has) => device_inventory(state, user, device, has),
        DeviceCall::Files(sent) => device_files::report(state, user, device, sent),
        DeviceCall::ForgetFiles => device_files::forget(state, user, device),
        DeviceCall::Books(browse, page) => device_library::books(state, user, device, browse, page),
        DeviceCall::Groups(by, page) => device_library::groups(state, by, page),
        DeviceCall::Book(id) => device_library::book(state, user, device, id),
        DeviceCall::Want(id) => device_library::want(state, user, device, id),
        DeviceCall::Meta(request) => device_library::meta(state, request),
        DeviceCall::Highlight => device_highlight(state, user),
        DeviceCall::Match(sent) => device_match(state, sent),
        DeviceCall::Adopted(id) => device_adopted(state, user, device, id),
        DeviceCall::Stats(sent) => device_stats(state, user, device, sent),
        DeviceCall::Reading(sent) => crate::reading::device_reading(state, user, sent),
        DeviceCall::Annotations(id, sent) => device_annotations(state, user, device, id, sent),
        DeviceCall::Notes(asked) => device_notes(state, user, asked),
        DeviceCall::SetProgress(id, at) => device_set_progress(state, user, device, id, at),
        DeviceCall::Progress(id) => device_progress(state, user, id),
    }
}

fn places(open: &OpenLibrary, id: BookId) -> Option<Places> {
    Places::open(&open.library.format_path(id, "EPUB").ok()?).ok()
}

fn device_set_progress(
    state: &AppState,
    user: i64,
    device: i64,
    id: BookId,
    at: DeviceProgress,
) -> R<Option<Value>> {
    let open = state.current()?;
    if id <= 0 || !open.library.has_book(id).map_err(e)? {
        return Ok(None);
    }
    if !at.fraction.is_finite() {
        return Err("The fraction is not a number".into());
    }
    let fits = |text: &Option<String>| text.as_ref().is_none_or(|t| t.len() <= MAX_POSITION);
    if !fits(&at.position) || !fits(&at.cfi) || !fits(&at.text) {
        return Err(format!("A position has at most {MAX_POSITION} characters"));
    }
    let book = open.library.get_book(id).map_err(e)?;
    let epub = matches!(
        choose(&book.summary.formats, false),
        Some(Choice::Have(format)) if format == "EPUB"
    ) && !in_cut_pages(state, &open, &book, at.position.as_deref());
    let cfi = at
        .cfi
        .filter(|cfi| cfi.starts_with("epubcfi(") && cfi.ends_with(')'))
        .or_else(|| {
            let text = at.text.as_deref().unwrap_or_default();
            let spot = places(&open, id)?.find_xpointer(at.position.as_deref()?, text)?;
            Some(spot.cfi)
        })
        .filter(|_| epub);
    let latest = DeviceState {
        book: id,
        progress: at.fraction,
        position: at.position.as_deref(),
        cfi: cfi.as_deref(),
        age: at.now.zip(at.at).map_or(0, |(now, at)| (now - at) as i64),
    };
    let updated = open
        .reading
        .set_device_state(user, &device_target(device), &latest)
        .map_err(e)?;
    Ok(Some(json!({ "updated": updated })))
}

fn device_progress(state: &AppState, user: i64, id: BookId) -> R<Option<Value>> {
    let open = state.current()?;
    if id <= 0 || !open.library.has_book(id).map_err(e)? {
        return Ok(None);
    }
    let Some(latest) = open.reading.state(user, id).map_err(e)? else {
        return Ok(Some(Value::Null));
    };
    let mut found = json!({ "fraction": latest.progress, "updated": latest.updated });
    let position = open
        .reading
        .device_position(user, id, &latest.updated)
        .map_err(e)?;
    let spot = match (&position, &latest.position) {
        (Some(xpointer), _) if xpointer.starts_with('/') => {
            places(&open, id).and_then(|mut p| p.find_xpointer(xpointer, ""))
        }
        (None, Some(cfi)) if latest.format == "EPUB" => {
            places(&open, id).and_then(|mut p| p.find_cfi(cfi))
        }
        _ => None,
    };
    if let Some(spot) = &spot {
        found["text"] = spot.text.as_str().into();
    }
    if let Some(position) = position.or(spot.map(|s| s.xpointer)) {
        found["position"] = position.into();
    }
    Ok(Some(found))
}
