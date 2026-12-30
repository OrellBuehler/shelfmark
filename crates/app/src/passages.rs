use std::collections::{HashSet, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, UNIX_EPOCH};

use schemars::JsonSchema;
use serde::Serialize;
use shelfmark_convert::Places;
use shelfmark_model::{BookId, BookSummary, ListQuery};
use shelfmark_passages::{FORMATS, Hit, Index, Source, read, remove};

use crate::state::{AppState, OpenLibrary};
use crate::sync::{self, Locator, TextLocator};
use crate::{R, e};

const LIMIT: usize = 50;
const MOST: usize = 200;
const COUNTING: Duration = Duration::from_millis(500);

#[derive(Serialize, JsonSchema)]
pub struct InsideBooks {
    books: Vec<InsideBook>,
    closest: bool,
    more: bool,
    left: usize,
    unread: usize,
}

#[derive(Serialize, JsonSchema)]
pub struct InsideBook {
    book: BookSummary,
    format: String,
    passages: Vec<BookPassage>,
}

#[derive(Serialize, JsonSchema)]
pub struct BookPassage {
    chapter: Option<String>,
    before: String,
    text: String,
    after: String,
    locator: TextLocator,
}

pub(crate) struct Passages {
    index: R<Index>,
    reading: AtomicBool,
    left: AtomicUsize,
    unread: AtomicUsize,
}

struct Stale {
    book: BookId,
    source: Source,
}

struct Turn(Weak<OpenLibrary>);

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(open) = self.0.upgrade() {
            open.passages.left.store(0, Ordering::Relaxed);
            open.passages.reading.store(false, Ordering::Release);
        }
    }
}

fn file(folder: &Path, library: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    library.hash(&mut hasher);
    folder.join(format!("{:016x}.db", hasher.finish()))
}

pub(crate) fn sweep(folder: &Path, libraries: &[String]) {
    let kept: HashSet<PathBuf> = libraries.iter().map(|path| file(folder, path)).collect();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|end| end == "db") && !kept.contains(&path) {
            remove(&path);
        }
    }
}

impl Passages {
    pub(crate) fn open(folder: &Path, library: &str) -> Self {
        Passages {
            index: Index::open(&file(folder, library)).map_err(e),
            reading: AtomicBool::new(false),
            left: AtomicUsize::new(0),
            unread: AtomicUsize::new(0),
        }
    }

    fn counted(&self) {
        let start = Instant::now();
        while self.reading.load(Ordering::Acquire)
            && self.left.load(Ordering::Relaxed) == 0
            && start.elapsed() < COUNTING
        {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

pub(crate) fn refresh(state: &AppState) {
    let Ok(open) = state.current() else {
        return;
    };
    if open.passages.index.is_err() || open.passages.reading.swap(true, Ordering::AcqRel) {
        return;
    }
    let turn = Turn(Arc::downgrade(&open));
    std::thread::spawn(move || {
        if let Err(err) = keep_up(&turn.0) {
            eprintln!("shelfmark: could not read the books for the search: {err}");
        }
    });
}

fn keep_up(open: &Weak<OpenLibrary>) -> R<()> {
    let mut missing = HashSet::new();
    loop {
        let Some(library) = open.upgrade() else {
            return Ok(());
        };
        let stale = stale(&library, &missing)?;
        drop(library);
        if stale.is_empty() {
            return Ok(());
        }
        for (done, next) in stale.iter().enumerate() {
            let Some(library) = open.upgrade() else {
                return Ok(());
            };
            let left = stale.len() - done;
            library.passages.left.store(left, Ordering::Relaxed);
            if !update(&library, next)? {
                missing.insert(next.book);
            }
        }
    }
}

fn stale(open: &OpenLibrary, missing: &HashSet<BookId>) -> R<Vec<Stale>> {
    let index = open.passages.index.as_ref()?;
    let mut known = index.books().map_err(e)?;
    let mut stale = Vec::new();
    let mut unread = 0;
    for book in open.library.list_books(&ListQuery::default()).map_err(e)? {
        let has = |format: &&str| book.formats.iter().any(|f| f.eq_ignore_ascii_case(format));
        let Some(format) = FORMATS.iter().copied().find(has) else {
            unread += 1;
            continue;
        };
        let source = Source {
            format: format.to_string(),
            modified: book.last_modified,
            ..Source::default()
        };
        match known.remove(&book.id) {
            Some((there, passages))
                if there.format == source.format && there.modified == source.modified =>
            {
                unread += usize::from(passages == 0);
            }
            _ if missing.contains(&book.id) => unread += 1,
            _ => stale.push(Stale {
                book: book.id,
                source,
            }),
        }
    }
    for book in known.into_keys() {
        index.forget(book).map_err(e)?;
    }
    open.passages.unread.store(unread, Ordering::Relaxed);
    stale.sort_by_key(|next| std::cmp::Reverse(next.book));
    Ok(stale)
}

fn update(open: &OpenLibrary, next: &Stale) -> R<bool> {
    let index = open.passages.index.as_ref()?;
    let format = next.source.format.as_str();
    let Ok(path) = open.library.format_path(next.book, format) else {
        return Ok(false);
    };
    let Ok(about) = path.metadata() else {
        return Ok(false);
    };
    let written = about.modified().ok();
    let written = written.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    let source = Source {
        size: about.len() as i64,
        written: written.map_or(0, |at| at.as_millis() as i64),
        ..next.source.clone()
    };
    if let Some(there) = index.source(next.book).map_err(e)?
        && (Source {
            modified: source.modified.clone(),
            ..there
        }) == source
    {
        index.touch(next.book, &source.modified).map_err(e)?;
        return Ok(true);
    }
    let sections = catch_unwind(|| read(&path, format));
    let sections = sections.ok().and_then(Result::ok).unwrap_or_default();
    index.put(next.book, &source, &sections).map_err(e)?;
    Ok(true)
}

pub fn search_inside(state: &AppState, query: String, limit: Option<usize>) -> R<InsideBooks> {
    let open = state.current()?;
    let index = open.passages.index.as_ref()?;
    refresh(state);
    open.passages.counted();
    let limit = limit.unwrap_or(LIMIT).clamp(1, MOST);
    let found = index.search(&query, limit).map_err(e)?;
    let mut books: Vec<InsideBook> = Vec::new();
    let mut gone = HashSet::new();
    for hit in found.hits {
        let at = match books.iter().position(|there| there.book.id == hit.book) {
            Some(at) => at,
            None if gone.contains(&hit.book) => continue,
            None => {
                let Ok(book) = open.library.get_book(hit.book) else {
                    gone.insert(hit.book);
                    continue;
                };
                books.push(InsideBook {
                    book: book.summary,
                    format: hit.format.clone(),
                    passages: Vec::new(),
                });
                books.len() - 1
            }
        };
        books[at].passages.push(passage(hit));
    }
    Ok(InsideBooks {
        books,
        closest: found.closest,
        more: found.more,
        left: open.passages.left.load(Ordering::Relaxed),
        unread: open.passages.unread.load(Ordering::Relaxed),
    })
}

fn passage(hit: Hit) -> BookPassage {
    BookPassage {
        chapter: hit.chapter,
        before: hit.before,
        after: hit.after,
        locator: TextLocator::new(
            hit.href,
            hit.media_type,
            hit.progression,
            hit.total,
            hit.lead,
            hit.text.clone(),
        ),
        text: hit.text,
    }
}

pub fn passage_cfi(
    state: &AppState,
    book: BookId,
    format: String,
    locator: Locator,
) -> R<Option<String>> {
    if format.eq_ignore_ascii_case("PDF") {
        return Ok(locator.href.parse().ok().map(sync::page_cfi));
    }
    let path = state.current()?.library.format_path(book, &format).map_err(e)?;
    let mut places = Places::open(&path).map_err(e)?;
    Ok(sync::range_in(&mut places, &locator))
}

#[cfg(test)]
mod tests;
