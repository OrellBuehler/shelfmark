use std::cell::LazyCell;
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shelfmark_model::*;
use shelfmark_reading::OnDeviceFile;

use crate::kindle::{self, EMAIL, device_target, whole, whole_or_none};
use crate::state::{AppState, OpenLibrary};
use crate::{R, e};

const MAX_FILES: usize = 5000;
const MAX_PATH: usize = 1000;
const MAX_TITLE: usize = 500;
const MAX_AUTHORS: usize = 1000;
const GONE: &str = "That file is not on the device";

#[derive(Deserialize)]
pub struct DeviceReport {
    files: Vec<ReportedFile>,
    #[serde(default)]
    more: bool,
}

impl DeviceReport {
    pub fn oversized(&self) -> Option<String> {
        (self.files.len() > MAX_FILES).then(|| format!("At most {MAX_FILES} files at a time"))
    }
}

#[derive(Deserialize)]
struct ReportedFile {
    path: String,
    #[serde(deserialize_with = "whole")]
    size: i64,
    #[serde(deserialize_with = "whole")]
    modified: i64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    authors: Option<String>,
    #[serde(default, deserialize_with = "whole_or_none")]
    book: Option<BookId>,
    #[serde(default)]
    matched: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DeviceFiles")]
pub struct Listing {
    reported: Option<i64>,
    more: bool,
    files: Vec<ListedFile>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ListedFile {
    path: String,
    size: i64,
    modified: i64,
    title: Option<String>,
    authors: Option<String>,
    book_id: Option<BookId>,
    book_title: Option<String>,
    source: Option<&'static str>,
    unlinked: bool,
    removing: bool,
}

fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn words(name: &str) -> HashSet<String> {
    name.split(|c: char| !c.is_alphanumeric() && !('\u{300}'..='\u{36f}').contains(&c))
        .map(plain)
        .filter(|word| !word.is_empty())
        .collect()
}

fn same_author(author: &str, listed: &str) -> bool {
    let wanted = words(author);
    listed.split(['\n', ';', '&']).any(|name| {
        let named = words(name);
        !wanted.is_empty()
            && !named.is_empty()
            && (plain(name) == plain(author)
                || wanted.is_subset(&named)
                || named.is_subset(&wanted))
    })
}

pub(crate) struct Matcher<'a> {
    by_title: HashMap<String, Vec<&'a BookSummary>>,
    by_name: HashMap<String, Vec<&'a BookSummary>>,
}

impl<'a> Matcher<'a> {
    pub(crate) fn new(books: &'a [BookSummary], format: &str) -> Self {
        let mut by_title: HashMap<String, Vec<&BookSummary>> = HashMap::new();
        let mut by_name: HashMap<String, Vec<&BookSummary>> = HashMap::new();
        for book in books {
            if !book.formats.iter().any(|f| f.eq_ignore_ascii_case(format)) {
                continue;
            }
            let title = plain(&book.title);
            if title.is_empty() {
                continue;
            }
            if let Some(author) = book.authors.first().map(|a| plain(a)) {
                by_name
                    .entry(format!("{title}{author}"))
                    .or_default()
                    .push(book);
                by_name
                    .entry(format!("{author}{title}"))
                    .or_default()
                    .push(book);
            }
            by_title.entry(title).or_default().push(book);
        }
        Matcher { by_title, by_name }
    }

    pub(crate) fn find(
        &self,
        title: Option<&str>,
        authors: Option<&str>,
        name: &str,
        sure: bool,
    ) -> (Vec<&'a BookSummary>, bool) {
        let stem = name.rsplit_once('.').map_or(name, |s| s.0);
        let title = title.map(plain).filter(|t| !t.is_empty());
        let listed = authors.unwrap_or_default();
        let authors = plain(listed);
        let wrote = |book: &&BookSummary| {
            authors.is_empty()
                || book.authors.is_empty()
                || book.authors.iter().any(|author| {
                    if sure {
                        return same_author(author, listed);
                    }
                    let a = plain(author);
                    !a.is_empty() && (authors.contains(&a) || a.contains(&authors))
                })
        };
        match title.as_ref().and_then(|t| self.by_title.get(t)) {
            Some(same) => {
                let found: Vec<&BookSummary> = same.iter().copied().filter(wrote).collect();
                let alone = authors.is_empty() || found.iter().any(|book| book.authors.is_empty());
                (found, alone)
            }
            None => {
                let stem = plain(stem);
                match self.by_name.get(&stem) {
                    Some(found) => (found.clone(), false),
                    None if sure && title.is_some() => (Vec::new(), true),
                    None => (self.by_title.get(&stem).cloned().unwrap_or_default(), true),
                }
            }
        }
    }
}

fn candidates(
    books: &[BookSummary],
    files: &[OnDeviceFile],
    named: &HashSet<String>,
    claimed: &HashSet<BookId>,
    there: &HashMap<BookId, Option<String>>,
) -> HashMap<String, (BookId, bool)> {
    let epub = LazyCell::new(|| Matcher::new(books, "EPUB"));
    let pdf = LazyCell::new(|| Matcher::new(books, "PDF"));
    let titled = LazyCell::new(|| {
        let mut titled: HashMap<String, usize> = HashMap::new();
        for book in books {
            *titled.entry(plain(&book.title)).or_default() += 1;
        }
        titled
    });
    let mut found = HashMap::new();
    for file in files {
        if named.contains(&file.path) {
            continue;
        }
        let name = file.path.rsplit('/').next().unwrap_or_default();
        let (matcher, is_epub) = match name.rsplit_once('.') {
            Some((_, ext)) if ext.eq_ignore_ascii_case("epub") => (&*epub, true),
            Some((_, ext)) if ext.eq_ignore_ascii_case("pdf") => (&*pdf, false),
            _ => continue,
        };
        let (matches, alone) =
            matcher.find(file.title.as_deref(), file.authors.as_deref(), name, true);
        let [book] = matches[..] else { continue };
        let elsewhere = || {
            there
                .get(&book.id)
                .is_some_and(|own| own.as_deref() != Some(file.path.as_str()))
        };
        if claimed.contains(&book.id) || elsewhere() {
            continue;
        }
        let authorless = || file.authors.as_deref().is_none_or(|a| plain(a).is_empty());
        if alone && !(authorless() && titled.get(&plain(&book.title)) == Some(&1)) {
            continue;
        }
        found.insert(file.path.clone(), (book.id, is_epub));
    }
    found
}

fn link_one_file_per_book(
    files: &mut [OnDeviceFile],
    found: &HashMap<String, (BookId, bool)>,
    removing: &HashSet<BookId>,
) {
    let mut best: HashMap<BookId, ((bool, i64), usize)> = HashMap::new();
    for (at, file) in files.iter().enumerate() {
        let Some(&(book, epub)) = found.get(&file.path) else {
            continue;
        };
        if file.unlinked || file.remove || removing.contains(&book) {
            continue;
        }
        let rank = (epub, file.modified);
        if best.get(&book).is_none_or(|(other, _)| rank > *other) {
            best.insert(book, (rank, at));
        }
    }
    for (book, (_, at)) in best {
        files[at].book_id = Some(book);
        files[at].matched = true;
    }
}

fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_PATH
        && !path.starts_with(['/', '\\'])
        && !path.split('/').any(|part| part == "..")
        && !path.chars().any(char::is_control)
}

fn tidy(text: Option<String>, most: usize) -> Option<String> {
    let text: String = text?
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(most)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub(crate) fn report(
    state: &AppState,
    user: i64,
    device: i64,
    sent: DeviceReport,
) -> R<Option<Value>> {
    let open = state.current()?;
    let books = open.library.list_books(&ListQuery::default()).map_err(e)?;
    let known: HashSet<BookId> = books.iter().map(|book| book.id).collect();
    let mut seen = HashSet::new();
    let mut named = HashSet::new();
    let mut claimed = HashSet::new();
    let mut matched = HashSet::new();
    let mut files = Vec::new();
    for file in sent.files {
        claimed.extend(file.book);
        if !safe_path(&file.path) || !seen.insert(file.path.clone()) {
            continue;
        }
        if file.book.is_some() {
            named.insert(file.path.clone());
        }
        if file.matched {
            matched.insert(file.path.clone());
        }
        let book_id = file.book.filter(|id| known.contains(id));
        files.push(OnDeviceFile {
            path: file.path,
            size: file.size.max(0),
            modified: file.modified.max(0),
            title: tidy(file.title, MAX_TITLE),
            authors: tidy(file.authors, MAX_AUTHORS),
            book_id,
            matched: file.matched && book_id.is_some(),
            ..Default::default()
        });
    }
    let target = device_target(device);
    let mut there: HashMap<BookId, Option<String>> = open
        .reading
        .on_devices(user)
        .map_err(e)?
        .into_iter()
        .filter(|(on, _, _)| *on == target)
        .map(|(_, book, _)| (book, None))
        .collect();
    for file in open.reading.device_files(user, &target).map_err(e)? {
        if file.matched
            && let Some(own) = file.book_id.and_then(|id| there.get_mut(&id))
        {
            *own = Some(file.path);
        }
    }
    let found = candidates(&books, &files, &named, &claimed, &there);
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let stored = open
        .reading
        .report_files(user, &target, files, sent.more, at, |files, removing| {
            link_one_file_per_book(files, &found, removing)
        })
        .map_err(e)?;
    let safe: Vec<&OnDeviceFile> = stored.iter().filter(|f| safe_path(&f.path)).collect();
    let links: Vec<Value> = safe
        .iter()
        .filter(|f| !named.contains(&f.path))
        .filter_map(|f| Some(json!({ "path": f.path, "book": f.book_id? })))
        .collect();
    let unlink: Vec<&str> = safe
        .iter()
        .filter(|f| f.unlinked && matched.contains(&f.path))
        .map(|f| f.path.as_str())
        .collect();
    let remove: Vec<&str> = safe
        .iter()
        .filter(|f| f.remove)
        .map(|f| f.path.as_str())
        .collect();
    Ok(Some(
        json!({ "links": links, "unlink": unlink, "remove": remove }),
    ))
}

pub(crate) fn forget(state: &AppState, user: i64, device: i64) -> R<Option<Value>> {
    state
        .current()?
        .reading
        .forget_files(user, &device_target(device))
        .map_err(e)?;
    Ok(Some(Value::Null))
}

fn check_device(state: &AppState, open: &OpenLibrary, user: i64, target: &str) -> R<()> {
    if target == EMAIL {
        return Err("Only a device has files".into());
    }
    kindle::check_target(state, open, user, target)
}

fn source(file: &OnDeviceFile) -> Option<&'static str> {
    file.book_id
        .map(|_| if file.matched { "matched" } else { "sent" })
}

fn by_path(open: &OpenLibrary, user: i64, target: &str) -> R<Vec<OnDeviceFile>> {
    let mut files = open.reading.device_files(user, target).map_err(e)?;
    files.sort_by_cached_key(|f| (f.path.to_lowercase(), f.path.clone()));
    Ok(files)
}

pub(crate) fn shelf(state: &AppState, user: i64, device: i64) -> R<Value> {
    let open = state.current()?;
    let target = device_target(device);
    let report = open.reading.files_reported(user, &target).map_err(e)?;
    let files = by_path(&open, user, &target)?;
    let mut books = HashMap::new();
    let mut progress = HashMap::new();
    let mut statuses = HashMap::new();
    if files.iter().any(|f| f.book_id.is_some()) {
        for book in open.library.list_books(&ListQuery::default()).map_err(e)? {
            books.insert(book.id, book);
        }
        progress = open.reading.progress(user).map_err(e)?;
        statuses = open.reading.statuses(user).map_err(e)?;
    }
    let files: Vec<Value> = files
        .into_iter()
        .map(|file| {
            let book = file.book_id.and_then(|id| books.get(&id));
            let id = book.map(|b| b.id);
            let title = book.map(|b| b.title.clone()).or(file.title);
            let authors = match book {
                Some(book) => Some(book.authors.join(", ")),
                None => file.authors.map(|a| a.replace('\n', ", ")),
            };
            let series = book.and_then(|b| b.series.as_deref());
            let status = id
                .and_then(|id| statuses.get(&id))
                .and_then(|s| match s.status? {
                    ReadStatus::Reading => Some("reading"),
                    ReadStatus::Read => Some("complete"),
                    ReadStatus::Want => None,
                });
            json!({
                "path": file.path,
                "size": file.size,
                "modified": file.modified,
                "title": title,
                "authors": authors.filter(|a| !a.is_empty()),
                "series": series,
                "seriesIndex": book.filter(|_| series.is_some()).map(|b| b.series_index),
                "tags": book.map_or(&[][..], |b| &b.tags),
                "bookId": id,
                "sent": id.is_some() && !file.matched,
                "fraction": id.and_then(|id| progress.get(&id)),
                "status": status,
            })
        })
        .collect();
    Ok(json!({ "files": files, "more": report.is_some_and(|(_, more)| more) }))
}

pub(crate) fn list(state: &AppState, user: i64, target: String) -> R<Listing> {
    let open = state.current()?;
    check_device(state, &open, user, &target)?;
    let report = open.reading.files_reported(user, &target).map_err(e)?;
    let removing: HashSet<BookId> = open
        .reading
        .on_devices(user)
        .map_err(e)?
        .into_iter()
        .filter(|(on, _, remove)| *remove && *on == target)
        .map(|(_, book, _)| book)
        .collect();
    let files = by_path(&open, user, &target)?;
    let mut titles = HashMap::new();
    if files.iter().any(|f| f.book_id.is_some()) {
        for book in open.library.list_books(&ListQuery::default()).map_err(e)? {
            titles.insert(book.id, book.title);
        }
    }
    let files = files
        .into_iter()
        .map(|mut file| {
            let book_title = file.book_id.and_then(|id| titles.get(&id).cloned());
            if book_title.is_none() {
                file.book_id = None;
            }
            let source = source(&file);
            let removing = file.remove || file.book_id.is_some_and(|id| removing.contains(&id));
            ListedFile {
                book_id: file.book_id,
                book_title,
                source,
                unlinked: file.unlinked && source != Some("sent"),
                removing,
                path: file.path,
                size: file.size,
                modified: file.modified,
                title: file.title,
                authors: file.authors,
            }
        })
        .collect();
    Ok(Listing {
        reported: report.map(|(at, _)| at),
        more: report.is_some_and(|(_, more)| more),
        files,
    })
}

pub(crate) fn remove(
    state: &AppState,
    user: i64,
    target: String,
    paths: Vec<String>,
    remove: bool,
) -> R<usize> {
    let open = state.current()?;
    check_device(state, &open, user, &target)?;
    open.reading
        .ask_file_removal(user, &target, &paths, remove)
        .map_err(e)?
        .ok_or_else(|| GONE.into())
}

pub(crate) fn link(state: &AppState, user: i64, target: String, path: String, link: bool) -> R<()> {
    let open = state.current()?;
    check_device(state, &open, user, &target)?;
    let file = open
        .reading
        .device_file(user, &target, &path)
        .map_err(e)?
        .ok_or(GONE)?;
    let allowed = match source(&file) {
        Some("matched") => true,
        Some(_) => link,
        None => link || file.unlinked,
    };
    if !allowed {
        return Err("Only a matched file can be unlinked".into());
    }
    open.reading
        .set_file_unlinked(user, &target, &path, !link)
        .map_err(e)?;
    Ok(())
}

#[cfg(test)]
mod tests;
