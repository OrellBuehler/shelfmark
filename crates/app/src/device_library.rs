use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Deserialize;
use serde_json::{Value, json};
use shelfmark_model::*;

use crate::kindle::{Choice, choose, device_target, wholes};
use crate::state::{AppState, OpenLibrary};
use crate::{R, e};

const BOOKS: usize = 50;
const GROUPS: usize = 100;
const MAX_META: usize = 5000;
const MAX_DESCRIPTION: usize = 4000;

pub enum Browse {
    All,
    New,
    Author(String),
    Series(String),
    Tag(String),
    Search(String),
}

#[derive(Clone, Copy)]
pub enum Grouping {
    Author,
    Series,
    Tag,
}

#[derive(Deserialize)]
pub struct MetaRequest {
    #[serde(deserialize_with = "wholes")]
    books: Vec<BookId>,
}

impl MetaRequest {
    pub fn oversized(&self) -> Option<String> {
        (self.books.len() > MAX_META).then(|| format!("At most {MAX_META} books at a time"))
    }
}

struct Flags {
    on_device: HashSet<BookId>,
    waiting: HashSet<BookId>,
    statuses: HashMap<BookId, BookStatus>,
    progress: HashMap<BookId, f64>,
}

impl Flags {
    fn load(open: &OpenLibrary, user: i64, device: i64) -> R<Self> {
        let target = device_target(device);
        Ok(Flags {
            on_device: open
                .reading
                .on_devices(user)
                .map_err(e)?
                .into_iter()
                .filter(|(on, _, _)| *on == target)
                .map(|(_, book, _)| book)
                .collect(),
            waiting: open
                .reading
                .send_pending(user, &target)
                .map_err(e)?
                .into_iter()
                .collect(),
            statuses: open.reading.statuses(user).map_err(e)?,
            progress: open.reading.progress(user).map_err(e)?,
        })
    }
}

fn fold(text: &str) -> String {
    text.trim().to_lowercase()
}

fn readable(formats: &[String]) -> Option<String> {
    match choose(formats, false) {
        Some(Choice::Have(format)) => Some(format),
        _ => None,
    }
}

fn page_of<T>(items: &[T], page: usize, size: usize) -> (&[T], usize, usize) {
    let pages = items.len().div_ceil(size).max(1);
    let page = page.clamp(1, pages);
    let start = (page - 1) * size;
    let end = items.len().min(start + size);
    (&items[start..end], page, pages)
}

fn entry(open: &OpenLibrary, book: &BookSummary, format: &str, flags: &Flags) -> R<Value> {
    let size = if book.formats.len() == 1 {
        book.size
    } else {
        open.library
            .get_book(book.id)
            .map_err(e)?
            .files
            .iter()
            .find(|file| file.format.eq_ignore_ascii_case(format))
            .map_or(book.size, |file| file.size)
    };
    let progress = flags.progress.get(&book.id).map(|p| p.clamp(0.0, 1.0));
    let read = flags.statuses.get(&book.id).and_then(|s| s.status) == Some(ReadStatus::Read);
    Ok(json!({
        "id": book.id,
        "title": book.title,
        "authors": book.authors,
        "series": book.series,
        "index": book.series.as_ref().map(|_| book.series_index),
        "format": format,
        "size": size,
        "onDevice": flags.on_device.contains(&book.id),
        "waiting": flags.waiting.contains(&book.id),
        "finished": read || progress.is_some_and(|p| p >= 1.0),
        "progress": progress,
    }))
}

pub(crate) fn books(
    state: &AppState,
    user: i64,
    device: i64,
    browse: Browse,
    page: usize,
) -> R<Option<Value>> {
    let open = state.current()?;
    let mut query = ListQuery {
        sort_by: SortField::Title,
        ..Default::default()
    };
    match &browse {
        Browse::New => {
            query.sort_by = SortField::Added;
            query.descending = true;
        }
        Browse::Series(_) => query.sort_by = SortField::Series,
        Browse::Search(text) => query.search = Some(text.clone()),
        _ => {}
    }
    let mut found = open.library.list_books(&query).map_err(e)?;
    let same = |name: &str, wanted: &str| fold(name) == fold(wanted);
    found.retain(|book| {
        !book.formats.is_empty()
            && match &browse {
                Browse::Author(name) => book.authors.iter().any(|a| same(a, name)),
                Browse::Series(name) => book.series.as_deref().is_some_and(|s| same(s, name)),
                Browse::Tag(name) => book.tags.iter().any(|t| same(t, name)),
                _ => true,
            }
    });
    let (shown, page, pages) = page_of(&found, page, BOOKS);
    let flags = Flags::load(&open, user, device)?;
    let mut listed = Vec::new();
    for book in shown {
        if let Some(format) = readable(&book.formats) {
            listed.push(entry(&open, book, &format, &flags)?);
        }
    }
    Ok(Some(json!({
        "books": listed,
        "page": page,
        "pages": pages,
        "total": found.len(),
    })))
}

pub(crate) fn groups(state: &AppState, by: Grouping, page: usize) -> R<Option<Value>> {
    let open = state.current()?;
    let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for book in open.library.list_books(&ListQuery::default()).map_err(e)? {
        if book.formats.is_empty() {
            continue;
        }
        let names = match by {
            Grouping::Author => book.authors,
            Grouping::Series => book.series.into_iter().collect(),
            Grouping::Tag => book.tags,
        };
        let mut counted = HashSet::new();
        for name in names {
            let key = fold(&name);
            if !key.is_empty() && counted.insert(key.clone()) {
                counts.entry(key).or_insert((name, 0)).1 += 1;
            }
        }
    }
    let all: Vec<(String, usize)> = counts.into_values().collect();
    let (shown, page, pages) = page_of(&all, page, GROUPS);
    let listed: Vec<Value> = shown
        .iter()
        .map(|(name, count)| json!({ "name": name, "count": count }))
        .collect();
    Ok(Some(json!({
        "groups": listed,
        "page": page,
        "pages": pages,
        "total": all.len(),
    })))
}

pub(crate) fn book(state: &AppState, user: i64, device: i64, id: BookId) -> R<Option<Value>> {
    let open = state.current()?;
    let Ok(book) = open.library.get_book(id) else {
        return Ok(None);
    };
    let Some(format) = readable(&book.summary.formats) else {
        return Ok(None);
    };
    let flags = Flags::load(&open, user, device)?;
    let mut found = entry(&open, &book.summary, &format, &flags)?;
    let description = book
        .comments
        .as_deref()
        .map(shelfmark_convert::plain_text)
        .map(|text| {
            let cut: String = text.chars().take(MAX_DESCRIPTION).collect();
            cut.trim_end().to_string()
        })
        .filter(|text| !text.is_empty());
    let published = book
        .summary
        .pubdate
        .as_deref()
        .and_then(|date| date.get(..10));
    found["tags"] = json!(book.summary.tags);
    found["publisher"] = json!(book.summary.publisher);
    found["published"] = json!(published);
    found["description"] = json!(description);
    Ok(Some(found))
}

pub(crate) fn want(state: &AppState, user: i64, device: i64, id: BookId) -> R<Option<Value>> {
    let open = state.current()?;
    let Ok(book) = open.library.get_book(id) else {
        return Ok(None);
    };
    if readable(&book.summary.formats).is_none() {
        return Ok(None);
    }
    open.reading
        .enqueue(user, &device_target(device), &[id])
        .map_err(e)?;
    Ok(Some(Value::Null))
}

pub(crate) fn meta(state: &AppState, request: MetaRequest) -> R<Option<Value>> {
    if let Some(message) = request.oversized() {
        return Err(message);
    }
    let open = state.current()?;
    let asked: HashSet<BookId> = request.books.into_iter().collect();
    let found: Vec<Value> = open
        .library
        .list_books(&ListQuery::default())
        .map_err(e)?
        .into_iter()
        .filter(|book| asked.contains(&book.id))
        .map(|book| {
            json!({
                "id": book.id,
                "title": book.title,
                "author": book.authors.first(),
                "series": book.series,
                "index": book.series.as_ref().map(|_| book.series_index),
                "tags": book.tags,
            })
        })
        .collect();
    Ok(Some(json!({ "books": found })))
}
