use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Map, Value, json};
use shelfmark_model::*;
use shelfmark_reading::{ListenSession, Listening};

use crate::Service;
use crate::state::OpenLibrary;
use crate::sync::heard_at;

pub const VERSION: &str = "2.39.0";
const SECRET: &str = "abs_secret";
const NEAR_END: f64 = 10.0;
const SESSION_OPEN: i64 = 36 * 3_600_000;
const RECENT: i64 = 60 * 86_400_000;
const ITEM: u8 = 1;
const BOOK: u8 = 2;
const PROGRESS: u8 = 3;
const USER: u8 = 4;
const LIBRARY: u8 = 5;
const FOLDER: u8 = 6;
const AUTHOR: u8 = 7;
const SERIES: u8 = 8;
const DAYS: [&str; 7] = [
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
];

pub struct Listener {
    pub id: i64,
    pub name: String,
    pub created: i64,
}

#[derive(Debug)]
pub struct Fail(pub u16, pub String);

type A<T> = Result<T, Fail>;
pub type Query = HashMap<String, String>;

fn broken(err: impl std::fmt::Display) -> Fail {
    Fail(500, err.to_string())
}

fn missing() -> Fail {
    Fail(404, "Not Found".into())
}

fn bad(message: &str) -> Fail {
    Fail(400, message.into())
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn date(ms: i64) -> String {
    let (y, m, d) = civil(ms.div_euclid(86_400_000));
    format!("{y:04}-{m:02}-{d:02}")
}

fn stamp(ms: i64) -> String {
    let rest = ms.rem_euclid(86_400_000);
    format!(
        "{}T{:02}:{:02}:{:02}.{:03}Z",
        date(ms),
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    )
}

fn millis(text: &str) -> i64 {
    let digits: Vec<i64> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    let at = |n: usize| digits.get(n).copied().unwrap_or(0);
    if digits.len() < 3 {
        return 0;
    }
    let fraction = text
        .split_once('.')
        .map(|(_, f)| {
            f.chars()
                .take_while(char::is_ascii_digit)
                .take(3)
                .collect::<String>()
        })
        .filter(|f| !f.is_empty() && digits.len() > 6)
        .map_or(0, |f| format!("{f:0<3}").parse().unwrap_or(0));
    days(at(0), at(1).max(1), at(2).max(1)) * 86_400_000
        + at(3) * 3_600_000
        + at(4) * 60_000
        + at(5) * 1000
        + fraction
}

fn shaped(mut bytes: [u8; 16]) -> String {
    bytes[6] = 0x40 | (bytes[6] & 0x0f);
    bytes[8] = 0x80 | (bytes[8] & 0x3f);
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn numbered(secret: &[u8], kind: u8, n: i64) -> String {
    let n = (n as u64).to_be_bytes();
    let tag = digest(&SHA256, &[secret, &[kind], &n].concat());
    let mut bytes = [0u8; 16];
    bytes[0] = kind;
    bytes[1..9].copy_from_slice(&tag.as_ref()[..8]);
    bytes[10..].copy_from_slice(&n[2..]);
    shaped(bytes)
}

fn number(secret: &[u8], kind: u8, id: &str) -> Option<i64> {
    let hex: String = id.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    let n = i64::from_str_radix(&hex[20..], 16).ok()?;
    (numbered(secret, kind, n) == id.to_ascii_lowercase()).then_some(n)
}

fn named(secret: &[u8], kind: u8, name: &str) -> String {
    let tag = digest(
        &SHA256,
        &[secret, &[kind], name.to_lowercase().as_bytes()].concat(),
    );
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&tag.as_ref()[..16]);
    shaped(bytes)
}

fn random_id() -> String {
    let mut bytes = [0u8; 16];
    let _ = SystemRandom::new().fill(&mut bytes);
    shaped(bytes)
}

fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%' && i + 2 < bytes.len())
            .then(|| std::str::from_utf8(&bytes[i + 1..i + 3]).ok())
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn unbase64(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    String::from_utf8(out).ok()
}

fn mime(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "m4b" | "m4a" | "mp4" => "audio/mp4",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        _ => "audio/mpeg",
    }
}

fn sortable(title: &str) -> String {
    let lower = title.to_lowercase();
    ["the ", "a "]
        .iter()
        .find_map(|p| lower.strip_prefix(p).map(str::to_owned))
        .unwrap_or(lower)
}

fn at_end(title: &str) -> String {
    for prefix in ["The ", "A "] {
        if title.len() > prefix.len() && title[..prefix.len()].eq_ignore_ascii_case(prefix) {
            return format!("{}, {}", &title[prefix.len()..], prefix.trim());
        }
    }
    title.to_owned()
}

fn last_first(name: &str) -> String {
    match name.trim().rsplit_once(' ') {
        Some((first, last)) => format!("{last}, {first}"),
        None => name.to_owned(),
    }
}

fn sequence(index: Option<f64>) -> Option<String> {
    index.map(|n| {
        if n.fract() == 0.0 {
            format!("{n:.0}")
        } else {
            format!("{n}")
        }
    })
}

fn year(row: &AudiobookRow) -> Option<String> {
    row.release_date
        .as_deref()
        .and_then(|d| d.get(..4))
        .filter(|y| y.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
}

fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

struct Shelf {
    open: Arc<OpenLibrary>,
    secret: Vec<u8>,
    user: i64,
    rows: Arc<Vec<AudiobookRow>>,
    heard: HashMap<AudiobookId, Listening>,
    done: HashMap<BookId, i64>,
    pairs: HashMap<AudiobookId, (BookId, bool)>,
}

fn secret(open: &OpenLibrary) -> A<Vec<u8>> {
    if let Some(found) = open.audio.setting(SECRET).map_err(broken)? {
        return Ok(found.into_bytes());
    }
    let mut bytes = [0u8; 24];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| broken("no random numbers"))?;
    let made: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    open.audio
        .set_setting(SECRET, Some(&made))
        .map_err(broken)?;
    Ok(made.into_bytes())
}

fn shelf(service: &Service, user: i64) -> A<Shelf> {
    let open = service.state().current().map_err(broken)?;
    let secret = secret(&open)?;
    let rows = open.audio.list(user).map_err(broken)?;
    let heard = open
        .reading
        .listening(user)
        .map_err(broken)?
        .into_iter()
        .map(|l| (l.audiobook, l))
        .collect();
    let done = open
        .reading
        .finished(user)
        .map_err(broken)?
        .into_iter()
        .map(|(book, day)| (book, (millis(&day) + 43_200_000).min(now())))
        .collect();
    let pairs = open
        .library
        .audio_pairs(&open.audio.view(user))
        .map_err(broken)?;
    Ok(Shelf {
        open,
        secret,
        user,
        rows,
        heard,
        done,
        pairs,
    })
}

impl Shelf {
    fn books(&self) -> impl Iterator<Item = &AudiobookRow> {
        self.rows
            .iter()
            .filter(|r| r.state == AudioState::Present && r.root_id.is_some() && r.file_count > 0)
    }

    fn book(&self, id: AudiobookId) -> A<&AudiobookRow> {
        self.books().find(|r| r.id == id).ok_or_else(missing)
    }

    fn item(&self, id: &str) -> A<&AudiobookRow> {
        self.book(number(&self.secret, ITEM, id).ok_or_else(missing)?)
    }

    fn id(&self, kind: u8, n: i64) -> String {
        numbered(&self.secret, kind, n)
    }

    fn library(&self) -> String {
        self.id(LIBRARY, 1)
    }

    fn status(&self, id: AudiobookId) -> BookId {
        self.pairs.get(&id).map_or(-id, |p| p.0)
    }

    fn finished(&self, id: AudiobookId) -> Option<i64> {
        let done = self.done.get(&self.status(id)).copied()?;
        let again = self.heard.get(&id).is_some_and(|h| {
            let total = self
                .rows
                .iter()
                .find(|r| r.id == id)
                .map_or(0.0, |r| seconds(r.duration_ms));
            date(h.updated) > date(done)
                && h.progress < 1.0
                && h.position_ms > 0.0
                && total - h.position_ms / 1000.0 >= NEAR_END
        });
        (!again).then_some(done)
    }

    fn progress(&self, row: &AudiobookRow) -> Option<Value> {
        let heard = self.heard.get(&row.id);
        let finished = self.finished(row.id);
        if heard.is_none() && finished.is_none() {
            return None;
        }
        let updated = heard.map_or(0, |h| h.updated).max(finished.unwrap_or(0));
        Some(json!({
            "id": self.id(PROGRESS, row.id),
            "userId": self.id(USER, self.user),
            "libraryItemId": self.id(ITEM, row.id),
            "episodeId": null,
            "mediaItemId": self.id(BOOK, row.id),
            "mediaItemType": "book",
            "duration": seconds(row.duration_ms),
            "progress": if finished.is_some() { 1.0 } else { heard.map_or(0.0, |h| h.progress) },
            "currentTime": heard.map_or(0.0, |h| h.position_ms / 1000.0),
            "isFinished": finished.is_some(),
            "hideFromContinueListening": heard.is_some_and(|h| h.hidden),
            "ebookLocation": null,
            "ebookProgress": 0,
            "lastUpdate": updated,
            "startedAt": heard.map_or(updated, |h| h.started),
            "finishedAt": finished,
        }))
    }

    fn started(&self, row: &AudiobookRow) -> bool {
        self.finished(row.id).is_none()
            && self.heard.get(&row.id).is_some_and(|h| h.position_ms > 0.0)
    }

    fn series_name(&self, row: &AudiobookRow) -> String {
        match (&row.series, sequence(row.series_index)) {
            (Some(name), Some(n)) => format!("{name} #{n}"),
            (Some(name), None) => name.clone(),
            _ => String::new(),
        }
    }

    fn metadata(&self, row: &AudiobookRow, full: bool) -> Value {
        let mut meta = json!({
            "title": row.title,
            "titleIgnorePrefix": at_end(&row.title),
            "subtitle": row.subtitle,
            "authorName": row.authors.join(", "),
            "authorNameLF": row.authors.iter().map(|a| last_first(a)).collect::<Vec<_>>().join(", "),
            "narratorName": row.narrators.join(", "),
            "seriesName": self.series_name(row),
            "genres": row.genres,
            "publishedYear": year(row),
            "publishedDate": row.release_date,
            "publisher": row.publisher,
            "description": row.description,
            "isbn": row.isbn,
            "asin": row.asin,
            "language": row.language,
            "explicit": false,
            "abridged": false,
        });
        if full {
            meta["authors"] = row
                .authors
                .iter()
                .map(|a| json!({"id": named(&self.secret, AUTHOR, a), "name": a}))
                .collect();
            meta["narrators"] = json!(row.narrators);
            meta["series"] = row.series.iter().map(|s| self.series_ref(row, s)).collect();
            meta["descriptionPlain"] = json!(row.description);
        }
        meta
    }

    fn series_ref(&self, row: &AudiobookRow, name: &str) -> Value {
        json!({"id": named(&self.secret, SERIES, name), "name": name, "sequence": sequence(row.series_index)})
    }

    fn path(&self, row: &AudiobookRow) -> String {
        format!("/audiobooks/{}", row.id)
    }

    fn minified(&self, row: &AudiobookRow) -> Value {
        let added = millis(&row.added);
        let changed = millis(&row.modified).max(added);
        json!({
            "id": self.id(ITEM, row.id),
            "ino": row.id.to_string(),
            "oldLibraryItemId": null,
            "libraryId": self.library(),
            "folderId": self.id(FOLDER, 1),
            "path": self.path(row),
            "relPath": row.id.to_string(),
            "isFile": false,
            "mtimeMs": changed,
            "ctimeMs": changed,
            "birthtimeMs": added,
            "addedAt": added,
            "updatedAt": changed,
            "isMissing": false,
            "isInvalid": false,
            "mediaType": "book",
            "media": {
                "id": self.id(BOOK, row.id),
                "metadata": self.metadata(row, false),
                "coverPath": row.has_cover.then(|| format!("{}/cover.jpg", self.path(row))),
                "tags": [],
                "numTracks": row.file_count,
                "numAudioFiles": row.file_count,
                "numChapters": 0,
                "duration": seconds(row.duration_ms),
                "size": row.size,
            },
            "numFiles": row.file_count,
            "size": row.size,
        })
    }

    fn detail(&self, service: &Service, row: &AudiobookRow) -> A<AudiobookDetail> {
        let mut detail = self
            .open
            .audio
            .detail_for(self.user, row.id)
            .map_err(broken)?;
        crate::audio::fill_chapters(service.state(), &self.open, &mut detail);
        Ok(detail)
    }

    fn tracks(&self, detail: &AudiobookDetail) -> Vec<Value> {
        let row = &detail.row;
        let files: Vec<&AudioFile> = detail.files.iter().filter(|f| f.kind == "audio").collect();
        let (added, single) = (millis(&row.added), files.len() == 1);
        let mut offset = 0.0;
        files
            .iter()
            .enumerate()
            .map(|(n, file)| {
                let name = file.rel_path.rsplit(['/', '\\']).next().unwrap_or(&file.rel_path);
                let ext = name.rsplit_once('.').map_or(String::new(), |(_, e)| format!(".{e}"));
                let duration = file
                    .duration_ms
                    .map(seconds)
                    .unwrap_or(if single { seconds(row.duration_ms) } else { 0.0 });
                let ino = (n + 1).to_string();
                let track = json!({
                    "index": n + 1,
                    "ino": ino,
                    "metadata": {
                        "filename": name,
                        "ext": ext,
                        "path": format!("{}/{name}", self.path(row)),
                        "relPath": name,
                        "size": file.size,
                        "mtimeMs": added,
                        "ctimeMs": added,
                        "birthtimeMs": added,
                    },
                    "addedAt": added,
                    "updatedAt": added,
                    "trackNumFromMeta": file.track,
                    "discNumFromMeta": null,
                    "trackNumFromFilename": null,
                    "discNumFromFilename": null,
                    "manuallyVerified": false,
                    "exclude": false,
                    "error": null,
                    "format": ext.trim_start_matches('.').to_uppercase(),
                    "duration": duration,
                    "bitRate": if duration > 0.0 { (file.size as f64 * 8.0 / duration) as u64 } else { 0 },
                    "language": null,
                    "codec": if mime(name) == "audio/mp4" { "aac" } else { ext.trim_start_matches('.') },
                    "timeBase": "1/1000",
                    "channels": 2,
                    "channelLayout": "stereo",
                    "chapters": [],
                    "embeddedCoverArt": null,
                    "metaTags": {},
                    "mimeType": mime(name),
                    "title": name,
                    "startOffset": offset,
                    "contentUrl": format!("/api/items/{}/file/{ino}", self.id(ITEM, row.id)),
                });
                offset += duration;
                track
            })
            .collect()
    }

    fn chapters(&self, detail: &AudiobookDetail, tracks: &[Value]) -> Vec<Value> {
        let total = seconds(detail.row.duration_ms);
        if detail.chapters.is_empty() {
            if tracks.len() < 2 {
                return Vec::new();
            }
            return tracks
                .iter()
                .zip(detail.files.iter().filter(|f| f.kind == "audio"))
                .enumerate()
                .map(|(n, (track, file))| {
                    let start = track["startOffset"].as_f64().unwrap_or(0.0);
                    let title = file.title.clone().unwrap_or_else(|| format!("Part {}", n + 1));
                    json!({"id": n, "start": start, "end": start + track["duration"].as_f64().unwrap_or(0.0), "title": title})
                })
                .collect();
        }
        detail
            .chapters
            .iter()
            .enumerate()
            .map(|(n, chapter)| {
                let end = detail.chapters.get(n + 1).map_or(total, |next| seconds(next.start_ms));
                json!({"id": n, "start": seconds(chapter.start_ms), "end": end.max(seconds(chapter.start_ms)), "title": chapter.title})
            })
            .collect()
    }

    fn expanded(&self, service: &Service, row: &AudiobookRow) -> A<Value> {
        let detail = self.detail(service, row)?;
        let tracks = self.tracks(&detail);
        let chapters = self.chapters(&detail, &tracks);
        let mut item = self.minified(row);
        item["scanVersion"] = json!(VERSION);
        item["libraryFiles"] = tracks
            .iter()
            .map(|t| {
                json!({"ino": t["ino"], "metadata": t["metadata"], "isSupplementary": null,
                       "addedAt": t["addedAt"], "updatedAt": t["updatedAt"], "fileType": "audio"})
            })
            .collect();
        let media = &mut item["media"];
        media["libraryItemId"] = json!(self.id(ITEM, row.id));
        media["metadata"] = self.metadata(row, true);
        media["numTracks"] = json!(tracks.len());
        media["numAudioFiles"] = json!(tracks.len());
        media["numChapters"] = json!(chapters.len());
        media["audioFiles"] = tracks
            .iter()
            .map(|t| {
                let mut file = t.clone();
                for key in ["title", "startOffset", "contentUrl"] {
                    file.as_object_mut().map(|o| o.remove(key));
                }
                file
            })
            .collect();
        media["chapters"] = json!(chapters);
        media["ebookFile"] = Value::Null;
        media["tracks"] = json!(tracks);
        Ok(item)
    }

    fn author(&self, name: &str, count: usize, added: i64) -> Value {
        json!({
            "id": named(&self.secret, AUTHOR, name),
            "asin": null,
            "name": name,
            "description": null,
            "imagePath": null,
            "libraryId": self.library(),
            "addedAt": added,
            "updatedAt": added,
            "numBooks": count,
            "lastFirst": last_first(name),
        })
    }

    fn authors(&self) -> Vec<(String, usize, i64)> {
        let mut found: BTreeMap<String, (String, usize, i64)> = BTreeMap::new();
        for row in self.books() {
            for name in &row.authors {
                let entry = found
                    .entry(name.to_lowercase())
                    .or_insert_with(|| (name.clone(), 0, i64::MAX));
                entry.1 += 1;
                entry.2 = entry.2.min(millis(&row.added));
            }
        }
        found.into_values().collect()
    }

    fn series(&self) -> Vec<(String, Vec<&AudiobookRow>)> {
        let mut found: BTreeMap<String, (String, Vec<&AudiobookRow>)> = BTreeMap::new();
        for row in self.books() {
            if let Some(name) = &row.series {
                found
                    .entry(sortable(name))
                    .or_insert_with(|| (name.clone(), Vec::new()))
                    .1
                    .push(row);
            }
        }
        found
            .into_values()
            .map(|(name, mut books)| {
                books.sort_by(|a, b| {
                    let key = |r: &AudiobookRow| r.series_index.unwrap_or(f64::MAX);
                    key(a)
                        .total_cmp(&key(b))
                        .then_with(|| sortable(&a.title).cmp(&sortable(&b.title)))
                });
                (name, books)
            })
            .collect()
    }

    fn series_json(&self, name: &str, books: &[&AudiobookRow]) -> Value {
        let added = books.iter().map(|b| millis(&b.added)).min().unwrap_or(0);
        json!({
            "id": named(&self.secret, SERIES, name),
            "name": name,
            "nameIgnorePrefix": at_end(name),
            "description": null,
            "addedAt": added,
            "updatedAt": books.iter().map(|b| millis(&b.added)).max().unwrap_or(added),
            "libraryId": self.library(),
        })
    }

    fn in_series(&self, row: &AudiobookRow) -> Value {
        let mut item = self.minified(row);
        if let Some(name) = &row.series {
            item["media"]["metadata"]["series"] = self.series_ref(row, name);
        }
        item
    }

    fn library_json(&self) -> Value {
        let added = self.books().map(|b| millis(&b.added)).min().unwrap_or(0);
        json!({
            "id": self.library(),
            "name": "Audiobooks",
            "folders": [{"id": self.id(FOLDER, 1), "fullPath": "/audiobooks", "libraryId": self.library(), "addedAt": added}],
            "displayOrder": 1,
            "icon": "audiobookshelf",
            "mediaType": "book",
            "provider": "audible",
            "settings": {
                "coverAspectRatio": 1,
                "disableWatcher": true,
                "autoScanCronExpression": null,
                "skipMatchingMediaWithAsin": false,
                "skipMatchingMediaWithIsbn": false,
                "audiobooksOnly": true,
                "epubsAllowScriptedContent": false,
                "hideSingleBookSeries": false,
                "onlyShowLaterBooksInContinueSeries": false,
                "metadataPrecedence": ["folderStructure", "audioMetatags", "nfoFile", "txtFiles", "opfFile", "absMetadata"],
                "markAsFinishedPercentComplete": null,
                "markAsFinishedTimeRemaining": NEAR_END,
            },
            "lastScan": added,
            "lastScanVersion": VERSION,
            "createdAt": added,
            "lastUpdate": added,
        })
    }

    fn filterdata(&self) -> Value {
        let mut lists: [HashSet<&str>; 4] = Default::default();
        let mut decades = HashSet::new();
        for row in self.books() {
            lists[0].extend(row.genres.iter().map(String::as_str));
            lists[1].extend(row.narrators.iter().map(String::as_str));
            lists[2].extend(row.language.as_deref());
            lists[3].extend(row.publisher.as_deref());
            if let Some(y) = year(row) {
                decades.insert(format!("{}0", &y[..3]));
            }
        }
        fn sorted<'a>(set: &HashSet<&'a str>) -> Vec<&'a str> {
            let mut all: Vec<&str> = set.iter().copied().collect();
            all.sort_by_key(|s| s.to_lowercase());
            all
        }
        let mut decades: Vec<String> = decades.into_iter().collect();
        decades.sort();
        let authors = self.authors();
        let series = self.series();
        json!({
            "authors": authors.iter().map(|(name, ..)| json!({"id": named(&self.secret, AUTHOR, name), "name": name})).collect::<Vec<_>>(),
            "genres": sorted(&lists[0]),
            "tags": [],
            "series": series.iter().map(|(name, _)| json!({"id": named(&self.secret, SERIES, name), "name": name})).collect::<Vec<_>>(),
            "narrators": sorted(&lists[1]),
            "languages": sorted(&lists[2]),
            "publishers": sorted(&lists[3]),
            "publishedDecades": decades,
            "bookCount": self.books().count(),
            "authorCount": authors.len(),
            "seriesCount": series.len(),
            "podcastCount": 0,
            "numIssues": 0,
            "loadedAt": now(),
        })
    }

    fn matches(&self, row: &AudiobookRow, group: &str, value: &str) -> bool {
        let same = |a: &String| a.eq_ignore_ascii_case(value);
        match group {
            "authors" => row
                .authors
                .iter()
                .any(|a| named(&self.secret, AUTHOR, a) == value),
            "series" if value == "no-series" => row.series.is_none(),
            "series" => row
                .series
                .as_ref()
                .is_some_and(|s| named(&self.secret, SERIES, s) == value),
            "genres" => row.genres.iter().any(same),
            "narrators" => row.narrators.iter().any(same),
            "languages" => row.language.as_ref().is_some_and(same),
            "publishers" => row.publisher.as_ref().is_some_and(same),
            "publishedDecades" => {
                year(row).is_some_and(|y| value.len() >= 3 && y.starts_with(&value[..3]))
            }
            "tags" | "missing" => false,
            "tracks" => match value {
                "none" => false,
                "multi" => row.file_count > 1,
                _ => row.file_count == 1,
            },
            "ebooks" => value.starts_with("no-"),
            "progress" => match value {
                "finished" => self.finished(row.id).is_some(),
                "not-finished" => self.finished(row.id).is_none(),
                "not-started" => self.finished(row.id).is_none() && !self.started(row),
                "in-progress" | "audio-in-progress" => self.started(row),
                _ => false,
            },
            _ => true,
        }
    }

    fn filtered(&self, query: &Query) -> (Vec<&AudiobookRow>, Option<String>) {
        let Some((group, value)) = query.get("filter").and_then(|f| f.split_once('.')) else {
            let recent = query.get("filter").is_some_and(|f| f == "recent");
            let since = now() - RECENT;
            return (
                self.books()
                    .filter(|r| !recent || millis(&r.added) > since)
                    .collect(),
                None,
            );
        };
        let value = unescape(value);
        let value = unbase64(&value).unwrap_or(value);
        (
            self.books()
                .filter(|r| self.matches(r, group, &value))
                .collect(),
            Some(group.to_owned()),
        )
    }

    fn sort(&self, rows: &mut [&AudiobookRow], query: &Query) {
        let key = query.get("sort").map_or("", String::as_str);
        let heard =
            |r: &AudiobookRow, pick: fn(&Listening) -> i64| self.heard.get(&r.id).map_or(0, pick);
        match key {
            "addedAt" | "birthtimeMs" | "mtimeMs" => rows.sort_by_key(|r| millis(&r.added)),
            "size" => rows.sort_by_key(|r| r.size),
            "media.duration" => rows.sort_by_key(|r| r.duration_ms),
            "media.metadata.publishedYear" => rows.sort_by_key(|r| year(r)),
            "media.metadata.authorName" => {
                rows.sort_by_key(|r| (r.authors.join(", ").to_lowercase(), sortable(&r.title)))
            }
            "media.metadata.authorNameLF" => rows.sort_by_key(|r| {
                (
                    r.authors
                        .iter()
                        .map(|a| last_first(a))
                        .collect::<Vec<_>>()
                        .join(", ")
                        .to_lowercase(),
                    sortable(&r.title),
                )
            }),
            "sequence" => rows.sort_by(|a, b| {
                let n = |r: &AudiobookRow| r.series_index.unwrap_or(f64::MAX);
                n(a).total_cmp(&n(b))
                    .then_with(|| sortable(&a.title).cmp(&sortable(&b.title)))
            }),
            "progress" => rows.sort_by_key(|r| heard(r, |h| h.updated)),
            "progress.createdAt" => rows.sort_by_key(|r| heard(r, |h| h.started)),
            "progress.finishedAt" => rows.sort_by_key(|r| self.finished(r.id).unwrap_or(0)),
            "random" => rows.sort_by_key(|r| {
                digest(
                    &SHA256,
                    &[&r.id.to_be_bytes()[..], &now().to_be_bytes()[..5]].concat(),
                )
                .as_ref()
                .to_vec()
            }),
            _ => rows.sort_by_key(|r| sortable(&r.title)),
        }
        if query.get("desc").is_some_and(|d| d == "1") {
            rows.reverse();
        }
    }
}

fn paging(query: &Query) -> A<(usize, usize)> {
    let read = |name: &str| match query.get(name) {
        None => Ok(0),
        Some(text) => text.parse::<usize>().map_err(|_| {
            bad(&format!(
                "Invalid request. {name} must be a positive integer"
            ))
        }),
    };
    Ok((read("limit")?, read("page")?))
}

fn page<T: Clone>(all: &[T], limit: usize, page: usize) -> Vec<T> {
    if limit == 0 {
        return all.to_vec();
    }
    all.iter()
        .skip(page.saturating_mul(limit))
        .take(limit)
        .cloned()
        .collect()
}

fn listed(results: Vec<Value>, total: usize, limit: usize, page: usize, query: &Query) -> Value {
    let mut out = json!({
        "results": results,
        "total": total,
        "limit": limit,
        "page": page,
        "sortDesc": query.get("desc").is_some_and(|d| d == "1"),
        "mediaType": "book",
        "minified": query.get("minified").is_some_and(|m| m == "1"),
        "collapseseries": query.get("collapseseries").is_some_and(|c| c == "1"),
        "include": query.get("include").cloned().unwrap_or_default(),
        "offset": page.saturating_mul(limit),
    });
    if let Some(sort) = query.get("sort") {
        out["sortBy"] = json!(sort);
    }
    if let Some(filter) = query.get("filter") {
        out["filterBy"] = json!(filter);
    }
    out
}

fn user_json(shelf: &Shelf, who: &Listener, token: &str) -> A<Value> {
    let bookmarks = bookmark_list(shelf, None)?;
    Ok(json!({
        "id": shelf.id(USER, who.id),
        "username": who.name,
        "email": null,
        "type": "user",
        "token": token,
        "mediaProgress": shelf.books().filter_map(|r| shelf.progress(r)).collect::<Vec<_>>(),
        "seriesHideFromContinueListening": [],
        "bookmarks": bookmarks,
        "isActive": true,
        "isLocked": false,
        "lastSeen": now(),
        "createdAt": who.created,
        "permissions": {
            "download": true,
            "update": false,
            "delete": false,
            "upload": false,
            "createEreader": false,
            "accessAllLibraries": true,
            "accessAllTags": true,
            "accessExplicitContent": true,
            "selectedTagsNotAccessible": false,
        },
        "librariesAccessible": [],
        "itemTagsSelected": [],
        "hasOpenIDLink": false,
    }))
}

pub fn status() -> Value {
    json!({
        "app": "audiobookshelf",
        "serverVersion": VERSION,
        "isInit": true,
        "language": "en-us",
        "authMethods": ["local"],
        "authFormData": {"authLoginCustomMessage": null},
    })
}

fn settings() -> Value {
    serde_json::from_str(SETTINGS).unwrap_or_default()
}

const SETTINGS: &str = r#"{"id": "server-settings", "scannerFindCovers": false, "scannerCoverProvider": "google", "scannerParseSubtitle": false, "scannerPreferMatchedMetadata": false, "scannerDisableWatcher": true, "storeCoverWithItem": false, "storeMetadataWithItem": false, "metadataFileFormat": "json", "rateLimitLoginRequests": 10, "rateLimitLoginWindow": 600000, "allowIframe": false, "backupPath": "/metadata/backups", "backupSchedule": false, "backupsToKeep": 2, "maxBackupSize": 1, "loggerDailyLogsToKeep": 7, "loggerScannerLogsToKeep": 2, "homeBookshelfView": 1, "bookshelfView": 1, "podcastEpisodeSchedule": "0 * * * *", "sortingIgnorePrefix": true, "sortingPrefixes": ["the", "a"], "chromecastEnabled": false, "dateFormat": "MM/dd/yyyy", "timeFormat": "HH:mm", "language": "en-us", "allowedOrigins": [], "logLevel": 2, "version": "2.39.0", "buildNumber": 1, "authLoginCustomMessage": null, "authActiveAuthMethods": ["local"], "authOpenIDIssuerURL": null, "authOpenIDAuthorizationURL": null, "authOpenIDTokenURL": null, "authOpenIDUserInfoURL": null, "authOpenIDJwksURL": null, "authOpenIDLogoutURL": null, "authOpenIDTokenSigningAlgorithm": "RS256", "authOpenIDButtonText": "Login with OpenId", "authOpenIDAutoLaunch": false, "authOpenIDAutoRegister": false, "authOpenIDMatchExistingBy": null, "timeZone": "UTC"}"#;

pub fn session(
    service: &Service,
    who: &Listener,
    token: &str,
    fresh: Option<Option<&str>>,
) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let mut user = user_json(&shelf, who, token)?;
    if let Some(refresh) = fresh {
        user["accessToken"] = json!(token);
        user["refreshToken"] = json!(refresh);
    }
    Ok(json!({
        "user": user,
        "userDefaultLibraryId": shelf.library(),
        "serverSettings": settings(),
        "ereaderDevices": [],
        "Source": "docker",
    }))
}

pub fn me(service: &Service, who: &Listener, token: &str) -> A<Value> {
    user_json(&shelf(service, who.id)?, who, token)
}

pub fn libraries(service: &Service, who: &Listener) -> A<Value> {
    Ok(json!({"libraries": [shelf(service, who.id)?.library_json()]}))
}

fn owned(shelf: &Shelf, library: &str) -> A<()> {
    if library.eq_ignore_ascii_case(&shelf.library()) {
        Ok(())
    } else {
        Err(Fail(404, "Library not found".into()))
    }
}

pub fn library(service: &Service, who: &Listener, id: &str, part: &str, query: &Query) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    owned(&shelf, id)?;
    let (limit, at) = paging(query)?;
    match part {
        "" if query
            .get("include")
            .is_some_and(|i| i.contains("filterdata")) =>
        {
            Ok(json!({
                "filterdata": shelf.filterdata(),
                "issues": 0,
                "numUserPlaylists": 0,
                "library": shelf.library_json(),
            }))
        }
        "" => Ok(shelf.library_json()),
        "filterdata" => Ok(shelf.filterdata()),
        "items" => {
            let (mut rows, group) = shelf.filtered(query);
            shelf.sort(&mut rows, query);
            let in_series = group.as_deref() == Some("series");
            let collapse = !in_series && query.get("collapseseries").is_some_and(|c| c == "1");
            let mut seen = HashSet::new();
            let mut results = Vec::new();
            for row in &rows {
                let Some(name) = row.series.as_ref().filter(|_| collapse) else {
                    results.push(if in_series {
                        shelf.in_series(row)
                    } else {
                        shelf.minified(row)
                    });
                    continue;
                };
                if !seen.insert(name.to_lowercase()) {
                    continue;
                }
                let all: Vec<&&AudiobookRow> = rows
                    .iter()
                    .filter(|r| {
                        r.series
                            .as_ref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(name))
                    })
                    .collect();
                let mut item = shelf.minified(row);
                if all.len() > 1 {
                    item["collapsedSeries"] = json!({
                        "id": named(&shelf.secret, SERIES, name),
                        "name": name,
                        "nameIgnorePrefix": at_end(name),
                        "sequence": sequence(row.series_index),
                        "numBooks": all.len(),
                        "libraryItemIds": all.iter().map(|r| shelf.id(ITEM, r.id)).collect::<Vec<_>>(),
                    });
                }
                results.push(item);
            }
            Ok(listed(
                page(&results, limit, at),
                results.len(),
                limit,
                at,
                query,
            ))
        }
        "personalized" => Ok(personalized(&shelf, if limit == 0 { 10 } else { limit })),
        "series" => {
            let mut all = shelf.series();
            if query
                .get("sort")
                .is_some_and(|s| s == "addedAt" || s == "lastBookAdded")
            {
                all.sort_by_key(|(_, books)| books.iter().map(|b| millis(&b.added)).max());
            } else if query.get("sort").is_some_and(|s| s == "numBooks") {
                all.sort_by_key(|(_, books)| books.len());
            } else if query.get("sort").is_some_and(|s| s == "totalDuration") {
                all.sort_by_key(|(_, books)| books.iter().map(|b| b.duration_ms).sum::<u64>());
            }
            if query.get("desc").is_some_and(|d| d == "1") {
                all.reverse();
            }
            let results: Vec<Value> = page(&all, limit, at)
                .iter()
                .map(|(name, books)| {
                    let mut series = shelf.series_json(name, books);
                    series["books"] = books.iter().map(|b| shelf.in_series(b)).collect();
                    series["totalDuration"] =
                        json!(seconds(books.iter().map(|b| b.duration_ms).sum()));
                    series
                })
                .collect();
            Ok(listed(results, all.len(), limit, at, query))
        }
        "authors" => {
            let mut all = shelf.authors();
            match query.get("sort").map(String::as_str) {
                Some("numBooks") => all.sort_by_key(|a| a.1),
                Some("addedAt" | "updatedAt") => all.sort_by_key(|a| a.2),
                Some("lastFirst") => all.sort_by_key(|a| last_first(&a.0).to_lowercase()),
                _ => {}
            }
            if query.get("desc").is_some_and(|d| d == "1") {
                all.reverse();
            }
            let json = |a: &(String, usize, i64)| shelf.author(&a.0, a.1, a.2);
            if limit == 0 && !query.contains_key("page") {
                return Ok(json!({"authors": all.iter().map(json).collect::<Vec<_>>()}));
            }
            Ok(listed(
                page(&all, limit, at).iter().map(json).collect(),
                all.len(),
                limit,
                at,
                query,
            ))
        }
        "narrators" => {
            let mut count: BTreeMap<&str, usize> = BTreeMap::new();
            for row in shelf.books() {
                for name in &row.narrators {
                    *count.entry(name).or_default() += 1;
                }
            }
            Ok(
                json!({"narrators": count.iter().map(|(name, n)| json!({"id": name, "name": name, "numBooks": n})).collect::<Vec<_>>()}),
            )
        }
        "collections" | "playlists" => Ok(listed(Vec::new(), 0, limit, at, query)),
        "search" => {
            let q = query
                .get("q")
                .ok_or_else(|| bad("Invalid request. Query param \"q\" must be a string"))?
                .to_lowercase();
            let limit = if limit == 0 { 12 } else { limit };
            let has = |text: &str| text.to_lowercase().contains(&q);
            let books: Vec<&AudiobookRow> = shelf
                .books()
                .filter(|r| {
                    has(&r.title)
                        || r.subtitle.as_deref().is_some_and(has)
                        || r.asin.as_deref().is_some_and(has)
                        || r.isbn.as_deref().is_some_and(has)
                })
                .take(limit)
                .collect();
            let mut found = Vec::new();
            for row in books {
                found.push(json!({"libraryItem": shelf.expanded(service, row)?}));
            }
            let mut narrators: BTreeMap<&str, usize> = BTreeMap::new();
            let mut genres: BTreeMap<&str, usize> = BTreeMap::new();
            for row in shelf.books() {
                for n in row.narrators.iter().filter(|n| has(n)) {
                    *narrators.entry(n).or_default() += 1;
                }
                for g in row.genres.iter().filter(|g| has(g)) {
                    *genres.entry(g).or_default() += 1;
                }
            }
            Ok(json!({
                "book": found,
                "narrators": narrators.iter().take(limit).map(|(name, n)| json!({"name": name, "numBooks": n})).collect::<Vec<_>>(),
                "tags": [],
                "genres": genres.iter().take(limit).map(|(name, n)| json!({"name": name, "numItems": n})).collect::<Vec<_>>(),
                "series": shelf.series().iter().filter(|(name, _)| has(name)).take(limit).map(|(name, books)| {
                    json!({"series": shelf.series_json(name, books), "books": books.iter().map(|b| shelf.in_series(b)).collect::<Vec<_>>()})
                }).collect::<Vec<_>>(),
                "authors": shelf.authors().iter().filter(|a| has(&a.0)).take(limit).map(|a| shelf.author(&a.0, a.1, a.2)).collect::<Vec<_>>(),
            }))
        }
        "stats" => {
            let total: u64 = shelf.books().map(|b| b.duration_ms).sum();
            Ok(json!({
                "largestItems": [],
                "totalAuthors": shelf.authors().len(),
                "authorsWithCount": [],
                "totalGenres": 0,
                "genresWithCount": [],
                "totalItems": shelf.books().count(),
                "longestItems": [],
                "totalSize": shelf.books().map(|b| b.size).sum::<u64>(),
                "totalDuration": seconds(total),
                "numAudioTracks": shelf.books().map(|b| u64::from(b.file_count)).sum::<u64>(),
            }))
        }
        _ => Err(missing()),
    }
}

fn personalized(shelf: &Shelf, limit: usize) -> Value {
    let mut shelves = Vec::new();
    let mut add = |id: &str, label: &str, key: &str, kind: &str, all: Vec<Value>| {
        if !all.is_empty() {
            shelves.push(json!({
                "id": id, "label": label, "labelStringKey": key, "type": kind,
                "total": all.len(), "entities": all.into_iter().take(limit).collect::<Vec<_>>(),
            }));
        }
    };
    let mut going: Vec<&AudiobookRow> = shelf
        .books()
        .filter(|r| shelf.started(r) && !shelf.heard.get(&r.id).is_some_and(|h| h.hidden))
        .collect();
    going.sort_by_key(|r| std::cmp::Reverse(shelf.heard.get(&r.id).map_or(0, |h| h.updated)));
    add(
        "continue-listening",
        "Continue Listening",
        "LabelContinueListening",
        "book",
        going.iter().map(|r| shelf.minified(r)).collect(),
    );

    let mut next = Vec::new();
    for (_, books) in shelf.series() {
        let finished: Vec<i64> = books.iter().filter_map(|b| shelf.finished(b.id)).collect();
        if finished.is_empty() || books.iter().any(|b| shelf.started(b)) {
            continue;
        }
        if let Some(book) = books.iter().find(|b| shelf.finished(b.id).is_none()) {
            next.push((
                finished.into_iter().max().unwrap_or(0),
                shelf.in_series(book),
            ));
        }
    }
    next.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    add(
        "continue-series",
        "Continue Series",
        "LabelContinueSeries",
        "book",
        next.into_iter().map(|(_, item)| item).collect(),
    );

    let since = now() - RECENT;
    let mut recent: Vec<&AudiobookRow> =
        shelf.books().filter(|r| millis(&r.added) > since).collect();
    recent.sort_by_key(|r| std::cmp::Reverse(millis(&r.added)));
    add(
        "recently-added",
        "Recently Added",
        "LabelRecentlyAdded",
        "book",
        recent.iter().map(|r| shelf.minified(r)).collect(),
    );

    let mut fresh: Vec<&AudiobookRow> = shelf
        .books()
        .filter(|r| shelf.finished(r.id).is_none() && !shelf.heard.contains_key(&r.id))
        .collect();
    let salt = (now() / 3_600_000).to_be_bytes();
    fresh.sort_by_key(|r| {
        digest(&SHA256, &[&r.id.to_be_bytes()[..], &salt[..]].concat())
            .as_ref()
            .to_vec()
    });
    add(
        "discover",
        "Discover",
        "LabelDiscover",
        "book",
        fresh.iter().map(|r| shelf.minified(r)).collect(),
    );

    let mut again: Vec<&AudiobookRow> = shelf
        .books()
        .filter(|r| shelf.finished(r.id).is_some())
        .collect();
    again.sort_by_key(|r| std::cmp::Reverse(shelf.finished(r.id)));
    add(
        "listen-again",
        "Listen Again",
        "LabelListenAgain",
        "book",
        again.iter().map(|r| shelf.minified(r)).collect(),
    );
    Value::Array(shelves)
}

pub fn series(service: &Service, who: &Listener, id: &str, query: &Query) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let all = shelf.series();
    let (name, books) = all
        .iter()
        .find(|(name, _)| named(&shelf.secret, SERIES, name) == id.to_ascii_lowercase())
        .ok_or_else(missing)?;
    let mut series = shelf.series_json(name, books);
    if query.get("include").is_some_and(|i| i.contains("progress")) {
        let done: Vec<String> = books
            .iter()
            .filter(|b| shelf.finished(b.id).is_some())
            .map(|b| shelf.id(ITEM, b.id))
            .collect();
        series["progress"] = json!({
            "libraryItemIds": books.iter().map(|b| shelf.id(ITEM, b.id)).collect::<Vec<_>>(),
            "isFinished": done.len() >= books.len(),
            "libraryItemIdsFinished": done,
        });
    }
    Ok(series)
}

pub fn author(service: &Service, who: &Listener, id: &str, query: &Query) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let all = shelf.authors();
    let found = all
        .iter()
        .find(|a| named(&shelf.secret, AUTHOR, &a.0) == id.to_ascii_lowercase())
        .ok_or_else(missing)?;
    let mut author = shelf.author(&found.0, found.1, found.2);
    let include = query.get("include").map_or("", String::as_str);
    let by = |r: &AudiobookRow| r.authors.iter().any(|a| a.eq_ignore_ascii_case(&found.0));
    if include.contains("items") {
        let mut books: Vec<&AudiobookRow> = shelf.books().filter(|r| by(r)).collect();
        books.sort_by_key(|r| std::cmp::Reverse(millis(&r.added)));
        author["libraryItems"] = books.iter().map(|r| shelf.minified(r)).collect();
        if include.contains("series") {
            author["series"] = shelf
                .series()
                .iter()
                .filter_map(|(name, books)| {
                    let items: Vec<Value> = books.iter().filter(|b| by(b)).map(|b| shelf.in_series(b)).collect();
                    (!items.is_empty()).then(|| json!({"id": named(&shelf.secret, SERIES, name), "name": name, "items": items}))
                })
                .collect();
        }
    }
    Ok(author)
}

pub fn item(service: &Service, who: &Listener, id: &str, query: &Query) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let row = shelf.item(id)?;
    let mut item = shelf.expanded(service, row)?;
    if query.get("include").is_some_and(|i| i.contains("progress")) {
        item["userMediaProgress"] = shelf.progress(row).unwrap_or(Value::Null);
    }
    Ok(item)
}

pub fn batch(service: &Service, who: &Listener, body: &Value) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let ids = body["libraryItemIds"]
        .as_array()
        .filter(|ids| !ids.is_empty())
        .ok_or_else(|| Fail(403, "Invalid payload".into()))?;
    let mut items = Vec::new();
    for id in ids.iter().filter_map(Value::as_str) {
        if let Ok(row) = shelf.item(id) {
            items.push(shelf.expanded(service, row)?);
        }
    }
    Ok(json!({"libraryItems": items}))
}

pub fn cover(service: &Service, id: &str, width: Option<u32>) -> Option<(Vec<u8>, &'static str)> {
    let open = service.state().current().ok()?;
    let id = number(&secret(&open).ok()?, ITEM, id)?;
    crate::media::cover_of(&open, id, width)
}

pub fn file(service: &Service, who: &Listener, id: &str, ino: &str) -> A<PathBuf> {
    let shelf = shelf(service, who.id)?;
    let row = shelf.item(id)?;
    let n: usize = ino.parse().ok().filter(|n| *n > 0).ok_or_else(missing)?;
    crate::audio::audiobook_file(service.state(), who.id, row.id, n - 1).map_err(|_| missing())
}

pub fn session_track(service: &Service, session: &str, index: &str) -> A<(i64, PathBuf)> {
    if session.len() != 36 {
        return Err(missing());
    }
    let open = service.state().current().map_err(broken)?;
    let (user, audiobook) = open
        .reading
        .listen_session_owner(session, now() - SESSION_OPEN)
        .map_err(broken)?
        .ok_or_else(missing)?;
    let row = shelf(service, user)?.book(audiobook)?.id;
    let n: usize = index.parse().ok().filter(|n| *n > 0).ok_or_else(missing)?;
    let path =
        crate::audio::audiobook_file(service.state(), user, row, n - 1).map_err(|_| missing())?;
    Ok((user, path))
}

fn weekday(ms: i64) -> &'static str {
    DAYS[ms.div_euclid(86_400_000).rem_euclid(7) as usize]
}

fn session_json(
    shelf: &Shelf,
    service: &Service,
    row: &AudiobookRow,
    s: &ListenSession,
    open: bool,
) -> A<Value> {
    let item = shelf.expanded(service, row)?;
    let media = &item["media"];
    let mut meta = Map::new();
    for key in [
        "title",
        "subtitle",
        "authors",
        "narrators",
        "series",
        "genres",
        "publishedYear",
        "publishedDate",
        "publisher",
        "description",
        "isbn",
        "asin",
        "language",
        "explicit",
        "abridged",
    ] {
        meta.insert(key.into(), media["metadata"][key].clone());
    }
    let mut out = json!({
        "id": s.id,
        "userId": shelf.id(USER, shelf.user),
        "libraryId": shelf.library(),
        "libraryItemId": shelf.id(ITEM, row.id),
        "bookId": shelf.id(BOOK, row.id),
        "episodeId": null,
        "mediaType": "book",
        "mediaMetadata": meta,
        "chapters": if open { media["chapters"].clone() } else { json!([]) },
        "displayTitle": row.title,
        "displayAuthor": row.authors.join(", "),
        "coverPath": media["coverPath"],
        "duration": seconds(row.duration_ms),
        "playMethod": 0,
        "mediaPlayer": "unknown",
        "deviceInfo": {"clientName": s.client},
        "serverVersion": VERSION,
        "date": date(s.updated),
        "dayOfWeek": weekday(s.updated),
        "timeListening": s.seconds,
        "startTime": s.position,
        "currentTime": s.position,
        "startedAt": s.started,
        "updatedAt": s.updated,
    });
    if open {
        out["audioTracks"] = media["tracks"].clone();
        out["libraryItem"] = item;
    }
    Ok(out)
}

pub fn play(service: &Service, who: &Listener, id: &str, body: &Value) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let row = shelf.item(id)?;
    let at = now();
    let position = match (shelf.finished(row.id), shelf.heard.get(&row.id)) {
        (None, Some(heard)) => heard.position_ms / 1000.0,
        _ => 0.0,
    };
    let device = &body["deviceInfo"];
    let client = [&device["clientName"], &device["model"]]
        .iter()
        .filter_map(|v| v.as_str())
        .collect::<Vec<_>>()
        .join(", ")
        .chars()
        .take(80)
        .collect();
    let session = ListenSession {
        id: random_id(),
        audiobook: row.id,
        client,
        started: at,
        updated: at,
        seconds: 0.0,
        position,
    };
    shelf
        .open
        .reading
        .save_listen_session(who.id, &session)
        .map_err(broken)?;
    let mut out = session_json(&shelf, service, row, &session, true)?;
    if let Some(player) = body["mediaPlayer"].as_str() {
        out["mediaPlayer"] = json!(player);
    }
    Ok(out)
}

fn finish(shelf: &Shelf, row: &AudiobookRow, at: i64) -> A<()> {
    shelf
        .open
        .reading
        .finish(shelf.user, shelf.status(row.id), &date(at))
        .map(|_| ())
        .map_err(broken)
}

fn heard(
    shelf: &Shelf,
    row: &AudiobookRow,
    time: f64,
    duration: Option<f64>,
    at: i64,
    newer: bool,
) -> A<bool> {
    let total = duration
        .filter(|d| *d > 0.0)
        .unwrap_or(seconds(row.duration_ms));
    let time = time.max(0.0);
    let fraction = if total > 0.0 {
        (time / total).min(1.0)
    } else {
        0.0
    };
    let saved = shelf
        .open
        .reading
        .listen(shelf.user, row.id, time * 1000.0, fraction, at, newer)
        .map_err(broken)?;
    if saved && total > 0.0 && time > 0.0 && total - time < NEAR_END {
        finish(shelf, row, at)?;
    }
    Ok(saved)
}

fn number_in(body: &Value, key: &str) -> Option<f64> {
    body[key].as_f64().filter(|n| n.is_finite())
}

pub fn session_sync(service: &Service, who: &Listener, id: &str, body: &Value) -> A<()> {
    let shelf = shelf(service, who.id)?;
    let mut session = shelf
        .open
        .reading
        .listen_session(who.id, id)
        .map_err(broken)?
        .ok_or_else(missing)?;
    let row = shelf.book(session.audiobook)?;
    session.updated = now();
    session.seconds += number_in(body, "timeListened")
        .filter(|t| *t > 0.0 && *t < 86_400.0)
        .unwrap_or(0.0);
    if let Some(time) = number_in(body, "currentTime") {
        session.position = time;
        heard(
            &shelf,
            row,
            time,
            number_in(body, "duration"),
            session.updated,
            false,
        )?;
    }
    shelf
        .open
        .reading
        .save_listen_session(who.id, &session)
        .map_err(broken)
}

pub fn session_open(service: &Service, who: &Listener, id: &str) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let session = shelf
        .open
        .reading
        .listen_session(who.id, id)
        .map_err(broken)?
        .ok_or_else(missing)?;
    session_json(
        &shelf,
        service,
        shelf.book(session.audiobook)?,
        &session,
        true,
    )
}

fn local(shelf: &Shelf, sent: &Value) -> Result<bool, (u16, &'static str)> {
    let gone = (500, "Media item not found");
    let row = sent["libraryItemId"]
        .as_str()
        .and_then(|id| shelf.item(id).ok())
        .ok_or(gone)?;
    let id = sent["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 80)
        .ok_or(gone)?;
    let failed = |_| (500, "Internal Server Error");
    if shelf
        .open
        .reading
        .listen_session_taken(shelf.user, id)
        .map_err(failed)?
    {
        return Err((403, "Unauthorized"));
    }
    let updated = sent["updatedAt"]
        .as_i64()
        .filter(|at| *at > 0)
        .unwrap_or_else(now)
        .min(now());
    let position = number_in(sent, "currentTime").unwrap_or(0.0);
    let session = ListenSession {
        id: id.to_owned(),
        audiobook: row.id,
        client: sent["deviceInfo"]["clientName"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(80)
            .collect(),
        started: sent["startedAt"]
            .as_i64()
            .filter(|at| *at > 0)
            .unwrap_or(updated)
            .min(updated),
        updated,
        seconds: number_in(sent, "timeListening")
            .filter(|t| *t >= 0.0)
            .unwrap_or(0.0),
        position,
    };
    shelf
        .open
        .reading
        .save_listen_session(shelf.user, &session)
        .map_err(failed)?;
    heard(shelf, row, position, None, updated, true).map_err(|_| (500, "Internal Server Error"))
}

pub fn session_local(service: &Service, who: &Listener, body: &Value) -> A<()> {
    let shelf = shelf(service, who.id)?;
    local(&shelf, body)
        .map(|_| ())
        .map_err(|(status, message)| Fail(status, message.into()))
}

pub fn sessions_local(service: &Service, who: &Listener, body: &Value) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let results: Vec<Value> = body["sessions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|sent| match local(&shelf, sent) {
            Ok(synced) => json!({"id": sent["id"], "success": true, "progressSynced": synced}),
            Err((403, message)) => {
                json!({"id": sent["id"], "success": false, "statusCode": 403, "error": message})
            }
            Err((_, message)) => json!({"id": sent["id"], "success": false, "error": message}),
        })
        .collect();
    Ok(json!({"results": results}))
}

pub fn listening_sessions(
    service: &Service,
    who: &Listener,
    query: &Query,
    only: Option<&str>,
) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let read = |name: &str, default: i64| {
        query
            .get(name)
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|n| *n >= 0)
            .unwrap_or(default)
    };
    let (at, per) = (read("page", 0), read("itemsPerPage", 10).clamp(1, 200));
    let only = only.map(|id| shelf.item(id).map(|r| r.id)).transpose()?;
    let (total, sessions) = match only {
        None => shelf
            .open
            .reading
            .listen_sessions(who.id, per, at * per)
            .map_err(broken)?,
        Some(id) => {
            let (_, all) = shelf
                .open
                .reading
                .listen_sessions(who.id, 100_000, 0)
                .map_err(broken)?;
            let mine: Vec<ListenSession> = all.into_iter().filter(|s| s.audiobook == id).collect();
            (
                mine.len() as i64,
                mine.into_iter()
                    .skip((at * per) as usize)
                    .take(per as usize)
                    .collect(),
            )
        }
    };
    let mut out = Vec::new();
    for s in &sessions {
        if let Ok(row) = shelf.book(s.audiobook) {
            out.push(session_json(&shelf, service, row, s, false)?);
        }
    }
    Ok(
        json!({"total": total, "numPages": (total + per - 1) / per, "page": at, "itemsPerPage": per, "sessions": out}),
    )
}

pub fn listening_stats(service: &Service, who: &Listener) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let (_, all) = shelf
        .open
        .reading
        .listen_sessions(who.id, 100_000, 0)
        .map_err(broken)?;
    let (mut total, mut items, mut by_day, mut by_weekday) =
        (0.0, Map::new(), BTreeMap::new(), BTreeMap::new());
    for s in &all {
        total += s.seconds;
        *by_day.entry(date(s.updated)).or_insert(0.0) += s.seconds;
        *by_weekday.entry(weekday(s.updated)).or_insert(0.0) += s.seconds;
        if let Ok(row) = shelf.book(s.audiobook) {
            let id = shelf.id(ITEM, row.id);
            let entry = items.entry(id.clone()).or_insert_with(|| {
                json!({"id": id, "timeListening": 0.0, "mediaMetadata": shelf.metadata(row, true)})
            });
            entry["timeListening"] =
                json!(entry["timeListening"].as_f64().unwrap_or(0.0) + s.seconds);
        }
    }
    let mut recent = Vec::new();
    for s in all.iter().take(10) {
        if let Ok(row) = shelf.book(s.audiobook) {
            recent.push(session_json(&shelf, service, row, s, false)?);
        }
    }
    Ok(json!({
        "totalTime": total,
        "items": items,
        "days": by_day,
        "dayOfWeek": by_weekday,
        "today": by_day.get(&date(now())).copied().unwrap_or(0.0),
        "recentSessions": recent,
    }))
}

pub fn progress(service: &Service, who: &Listener, id: Option<&str>) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    match id {
        Some(id) => shelf.progress(shelf.item(id)?).ok_or_else(missing),
        None => Ok(
            json!({"mediaProgress": shelf.books().filter_map(|r| shelf.progress(r)).collect::<Vec<_>>()}),
        ),
    }
}

fn unfinish(shelf: &Shelf, row: &AudiobookRow) -> A<()> {
    let key = shelf.status(row.id);
    let reading = &shelf.open.reading;
    let rating = reading.book_status(shelf.user, key).map_err(broken)?.rating;
    reading
        .set_book_status(shelf.user, key, None, rating)
        .map_err(broken)
}

fn patch(shelf: &Shelf, row: &AudiobookRow, body: &Value) -> A<()> {
    let stamp = body["lastUpdate"]
        .as_i64()
        .filter(|at| *at > 0)
        .map(|at| at.min(now()));
    let at = stamp.unwrap_or_else(now);
    let was = shelf.finished(row.id).is_some();
    let time = number_in(body, "currentTime").or_else(|| {
        number_in(body, "progress")
            .filter(|_| body["isFinished"].is_null())
            .map(|p| p.clamp(0.0, 1.0) * seconds(row.duration_ms))
    });
    match body["isFinished"].as_bool() {
        Some(true) => {
            if let Some(time) = time {
                shelf
                    .open
                    .reading
                    .listen(shelf.user, row.id, time * 1000.0, 1.0, at, stamp.is_some())
                    .map_err(broken)?;
            }
            let day = body["finishedAt"].as_i64().filter(|d| *d > 0).unwrap_or(at);
            finish(shelf, row, day)?;
        }
        Some(false) if was => {
            unfinish(shelf, row)?;
            shelf
                .open
                .reading
                .listen(shelf.user, row.id, 0.0, 0.0, at, false)
                .map_err(broken)?;
        }
        _ => {
            if let Some(time) = time {
                heard(
                    shelf,
                    row,
                    time,
                    number_in(body, "duration"),
                    at,
                    stamp.is_some(),
                )?;
            }
        }
    }
    if body["hideFromContinueListening"].as_bool() == Some(true) {
        shelf
            .open
            .reading
            .listen_hide(shelf.user, row.id, at)
            .map_err(broken)?;
    }
    Ok(())
}

pub fn progress_patch(service: &Service, who: &Listener, id: &str, body: &Value) -> A<()> {
    let shelf = shelf(service, who.id)?;
    let row = shelf
        .item(id)
        .map_err(|_| Fail(404, "Library item not found".into()))?;
    patch(&shelf, row, body)
}

pub fn progress_batch(service: &Service, who: &Listener, body: &Value) -> A<()> {
    let all = body
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad("Missing request payload"))?;
    for one in all {
        let shelf = shelf(service, who.id)?;
        if let Some(row) = one["libraryItemId"]
            .as_str()
            .and_then(|id| shelf.item(id).ok())
        {
            patch(&shelf, row, one)?;
        }
    }
    Ok(())
}

fn by_progress<'a>(shelf: &'a Shelf, id: &str) -> A<&'a AudiobookRow> {
    let row = shelf.book(number(&shelf.secret, PROGRESS, id).ok_or_else(missing)?)?;
    shelf.progress(row).map(|_| row).ok_or_else(missing)
}

pub fn progress_delete(service: &Service, who: &Listener, id: &str) -> A<()> {
    let shelf = shelf(service, who.id)?;
    let row = by_progress(&shelf, id)?;
    if shelf.finished(row.id).is_some() {
        unfinish(&shelf, row)?;
    }
    shelf
        .open
        .reading
        .listen_forget(who.id, row.id)
        .map_err(broken)
}

pub fn progress_hide(service: &Service, who: &Listener, token: &str, id: &str) -> A<Value> {
    let found = shelf(service, who.id)?;
    let row = by_progress(&found, id)?;
    found
        .open
        .reading
        .listen_hide(who.id, row.id, now())
        .map_err(broken)?;
    me(service, who, token)
}

pub fn in_progress(service: &Service, who: &Listener, query: &Query) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let limit = query
        .get("limit")
        .and_then(|l| l.parse::<usize>().ok())
        .filter(|l| *l > 0)
        .unwrap_or(25);
    let mut going: Vec<&AudiobookRow> = shelf.books().filter(|r| shelf.started(r)).collect();
    going.sort_by_key(|r| std::cmp::Reverse(shelf.heard.get(&r.id).map_or(0, |h| h.updated)));
    let items: Vec<Value> = going
        .iter()
        .take(limit)
        .map(|r| {
            let mut item = shelf.minified(r);
            item["progressLastUpdate"] = json!(shelf.heard.get(&r.id).map_or(0, |h| h.updated));
            item
        })
        .collect();
    Ok(json!({"libraryItems": items}))
}

fn mark_at(shelf: &Shelf, audiobook: AudiobookId, at: i64) -> A<Option<Annotation>> {
    let known = shelf
        .open
        .reading
        .annotations(shelf.user, -audiobook)
        .map_err(broken)?;
    Ok(known
        .into_iter()
        .find(|mark| mark.kind == AnnotationKind::Bookmark && heard_at(mark) == Some(at)))
}

fn bookmark_list(shelf: &Shelf, only: Option<AudiobookId>) -> A<Vec<Value>> {
    let mut out = Vec::new();
    for row in shelf.books().filter(|r| only.is_none_or(|id| id == r.id)) {
        for mark in shelf
            .open
            .reading
            .annotations(shelf.user, -row.id)
            .map_err(broken)?
        {
            if mark.kind != AnnotationKind::Bookmark {
                continue;
            }
            out.push(json!({
                "libraryItemId": shelf.id(ITEM, row.id),
                "time": mark.position.parse::<f64>().unwrap_or(0.0),
                "title": mark.text.or(mark.chapter).unwrap_or_default(),
                "createdAt": millis(&mark.created),
            }));
        }
    }
    Ok(out)
}

pub fn bookmarks(service: &Service, who: &Listener, id: Option<&str>) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let only = id.map(|id| shelf.item(id).map(|r| r.id)).transpose()?;
    Ok(json!({"bookmarks": bookmark_list(&shelf, only)?}))
}

pub fn bookmark_save(
    service: &Service,
    who: &Listener,
    id: &str,
    body: &Value,
    update: bool,
) -> A<Value> {
    let shelf = shelf(service, who.id)?;
    let row = shelf.item(id)?;
    let time = number_in(body, "time")
        .filter(|t| *t >= 0.0)
        .ok_or_else(|| bad("Invalid time"))?;
    let title: String = body["title"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| bad("Invalid title"))?
        .chars()
        .take(500)
        .collect();
    let ms = (time * 1000.0).round() as i64;
    let old = mark_at(&shelf, row.id, ms)?;
    if update && old.is_none() {
        return Err(missing());
    }
    let at = stamp(now());
    let mark = Annotation {
        text: Some(title.clone()),
        updated: at.clone(),
        ..old.unwrap_or_else(|| Annotation {
            id: format!("listen-{}-{}-{ms}", who.id, row.id),
            book_id: -row.id,
            kind: AnnotationKind::Bookmark,
            position: format!("{time}"),
            created: at,
            ..Annotation::default()
        })
    };
    shelf
        .open
        .reading
        .save_annotation(who.id, &mark)
        .map_err(broken)?;
    Ok(
        json!({"libraryItemId": shelf.id(ITEM, row.id), "time": time, "title": title, "createdAt": millis(&mark.created)}),
    )
}

pub fn bookmark_delete(service: &Service, who: &Listener, id: &str, time: &str) -> A<()> {
    let shelf = shelf(service, who.id)?;
    let row = shelf.item(id)?;
    let time: f64 = time
        .parse()
        .ok()
        .filter(|t: &f64| t.is_finite())
        .ok_or_else(|| bad("Invalid time"))?;
    let mark = mark_at(&shelf, row.id, (time * 1000.0).round() as i64)?.ok_or_else(missing)?;
    shelf
        .open
        .reading
        .delete_annotation(who.id, &mark.id)
        .map_err(broken)
}
