use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Serialize;
use shelfmark_formats as formats;
use shelfmark_model::*;

use crate::state::{AppState, LibraryInfo, OpenLibrary, info};
use crate::{R, e};

const MAX_DEPTH: usize = 64;
const MAX_FORMAT: usize = 32;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AddOutcome {
    pub path: String,
    pub book_id: Option<BookId>,
    pub error: Option<String>,
}

pub fn current_library(state: &AppState) -> Option<LibraryInfo> {
    state.current().ok().map(|o| info(&o.library))
}

pub fn recent_libraries(state: &AppState) -> Vec<LibraryInfo> {
    match state.hosted {
        Some(_) => current_library(state).into_iter().collect(),
        None => state.recent(),
    }
}

pub fn open_library(state: &AppState, path: String) -> R<LibraryInfo> {
    state.open(Path::new(&path), false)
}

pub fn create_library(state: &AppState, path: String) -> R<LibraryInfo> {
    state.open(Path::new(&path), true)
}

fn mark(summary: &mut BookSummary, status: Option<&BookStatus>) {
    summary.status = status.and_then(|s| s.status);
    summary.my_rating = status.and_then(|s| s.rating);
}

fn with_status(open: &OpenLibrary, user: i64, mut book: Book) -> R<Book> {
    let status = open.reading.book_status(user, book.summary.id).map_err(e)?;
    mark(&mut book.summary, Some(&status));
    Ok(book)
}

pub fn list_books(state: &AppState, user: i64, query: ListQuery) -> R<Vec<BookSummary>> {
    let open = state.current()?;
    let mut rows = if open.audio.list(user).map_err(e)?.is_empty() {
        match query.scope {
            Scope::Audiobooks => Vec::new(),
            _ => open.library.list_books(&query).map_err(e)?,
        }
    } else {
        open.library
            .list_entries(&query, &open.audio.view(user))
            .map_err(e)?
    };
    let statuses = open.reading.statuses(user).map_err(e)?;
    for row in &mut rows {
        mark(row, statuses.get(&row.paired_book_id.unwrap_or(row.id)));
    }
    Ok(rows)
}

pub fn get_book(state: &AppState, user: i64, id: BookId) -> R<Book> {
    let open = state.current()?;
    with_status(&open, user, open.library.get_book(id).map_err(e)?)
}

pub fn get_categories(
    state: &AppState,
    user: i64,
    search: Option<String>,
    scope: Option<Scope>,
) -> R<Vec<Category>> {
    let search = search.filter(|s| !s.trim().is_empty());
    let open = state.current()?;
    if open.audio.list(user).map_err(e)?.is_empty() {
        return open.library.categories(search.as_deref()).map_err(e);
    }
    open.library
        .categories_entries(
            scope.unwrap_or_default(),
            search.as_deref(),
            &open.audio.view(user),
        )
        .map_err(e)
}

pub fn completions(state: &AppState, field: String) -> R<Vec<String>> {
    state.current()?.library.completions(&field).map_err(e)
}

pub fn saved_searches(state: &AppState) -> R<Vec<SavedSearch>> {
    state.current()?.library.saved_searches().map_err(e)
}

pub fn set_saved_searches(state: &AppState, searches: Vec<SavedSearch>) -> R<()> {
    state
        .current()?
        .library
        .set_saved_searches(&searches)
        .map_err(e)
}

pub fn update_book(state: &AppState, user: i64, id: BookId, patch: BookPatch) -> R<Book> {
    let open = state.current()?;
    with_status(
        &open,
        user,
        open.library.update_book(id, &patch).map_err(e)?,
    )
}

pub fn bulk_update(state: &AppState, ids: Vec<BookId>, patch: BulkPatch) -> R<()> {
    state
        .current()?
        .library
        .bulk_update(&ids, &patch)
        .map_err(e)
}

pub fn set_cover_from_file(state: &AppState, id: BookId, path: String) -> R<()> {
    let bytes = std::fs::read(&path).map_err(e)?;
    state.current()?.library.set_cover(id, &bytes).map_err(e)
}

pub async fn set_cover_from_url(state: &AppState, id: BookId, url: String) -> R<()> {
    let open = state.current()?;
    let bytes = match state.hosted {
        Some(_) => crate::net::fetch_cover(&url).await?,
        None => formats::sources::fetch_cover(&url).await.map_err(e)?,
    };
    tokio::task::spawn_blocking(move || open.library.set_cover(id, &bytes).map_err(e))
        .await
        .map_err(e)?
}

pub fn remove_cover(state: &AppState, id: BookId) -> R<()> {
    state.current()?.library.remove_cover(id).map_err(e)
}

pub fn embed_metadata(state: &AppState, ids: Vec<BookId>) -> R<u32> {
    let open = state.current()?;
    let lib = &open.library;
    let mut written = 0;
    for id in ids {
        let book = lib.get_book(id).map_err(e)?;
        let meta = lib.metadata(id).map_err(e)?;
        let cover = lib
            .cover_path(id)
            .ok()
            .flatten()
            .and_then(|p| std::fs::read(p).ok());
        for file in &book.files {
            let Ok(path) = lib.format_path(id, &file.format) else {
                continue;
            };
            if formats::write_metadata(&path, &meta, cover.as_deref()).map_err(e)? {
                written += 1;
            }
        }
    }
    Ok(written)
}

fn collect_books(path: &Path, depth: usize, seen: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let key = match std::fs::canonicalize(path) {
            Ok(real) => Some(real),
            Err(_) => std::fs::symlink_metadata(path)
                .is_ok_and(|m| !m.file_type().is_symlink())
                .then(|| path.to_path_buf()),
        };
        if depth < MAX_DEPTH
            && let Some(key) = key
            && seen.insert(key)
            && let Ok(entries) = std::fs::read_dir(path)
        {
            let mut entries: Vec<_> = entries.flatten().map(|d| d.path()).collect();
            entries.sort();
            for entry in entries {
                collect_books(&entry, depth + 1, seen, out);
            }
        }
    } else if path
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| formats::BOOK_EXTENSIONS.contains(&x.to_lowercase().as_str()))
    {
        out.push(path.to_path_buf());
    }
}

pub fn import_file(open: &OpenLibrary, file: &Path) -> AddOutcome {
    let result = formats::read_metadata(file).map_err(e).and_then(|meta| {
        let cover = formats::read_cover(file).ok().flatten();
        open.library
            .add_book(&meta, cover.as_deref(), &[file.to_path_buf()])
            .map_err(e)
    });
    AddOutcome {
        path: file.to_string_lossy().into_owned(),
        book_id: result.as_ref().ok().copied(),
        error: result.err(),
    }
}

pub fn add_books(state: &AppState, paths: Vec<String>) -> R<Vec<AddOutcome>> {
    let open = state.current()?;
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    for path in &paths {
        let path = Path::new(path);
        if path.is_dir() {
            collect_books(path, 0, &mut seen, &mut files);
        } else {
            files.push(path.to_path_buf());
        }
    }
    Ok(files.iter().map(|file| import_file(&open, file)).collect())
}

pub fn add_format(state: &AppState, user: i64, id: BookId, path: String) -> R<Book> {
    let open = state.current()?;
    open.library.add_format(id, Path::new(&path)).map_err(e)?;
    with_status(&open, user, open.library.get_book(id).map_err(e)?)
}

pub fn remove_format(state: &AppState, user: i64, id: BookId, format: String) -> R<Book> {
    let open = state.current()?;
    open.library.remove_format(id, &format).map_err(e)?;
    with_status(&open, user, open.library.get_book(id).map_err(e)?)
}

pub fn delete_books(state: &AppState, ids: Vec<BookId>) -> R<()> {
    let open = state.current()?;
    open.library.delete_books(&ids).map_err(e)?;
    for id in ids {
        let _ = open.reading.delete_book(id);
        let _ = open.audio.delete_book_links(id);
    }
    Ok(())
}

pub fn book_location(state: &AppState, id: BookId) -> R<PathBuf> {
    let dir = state.current()?.library.book_dir(id).map_err(e)?;
    Ok(std::fs::read_dir(&dir)
        .ok()
        .and_then(|mut d| d.next())
        .and_then(|f| f.ok())
        .map(|f| f.path())
        .unwrap_or(dir))
}

pub fn format_path(state: &AppState, id: BookId, format: &str) -> R<PathBuf> {
    state.current()?.library.format_path(id, format).map_err(e)
}

pub async fn identify(query: IdentifyQuery) -> R<Vec<SourceResult>> {
    Ok(formats::sources::identify(&query).await)
}

pub async fn best_metadata(state: &AppState, id: BookId) -> R<Option<SourceResult>> {
    let meta = state.current()?.library.metadata(id).map_err(e)?;
    let query = IdentifyQuery {
        isbn: meta.identifiers.get("isbn").cloned(),
        title: meta.title,
        authors: meta.authors,
    };
    Ok(formats::sources::best_match(&query).await)
}

pub fn reading_progress(state: &AppState, user: i64) -> R<HashMap<BookId, f64>> {
    state.current()?.reading.progress(user).map_err(e)
}

pub fn reading_recent(state: &AppState, user: i64) -> R<Vec<RecentRead>> {
    state.current()?.reading.recent(user).map_err(e)
}

pub fn reading_state(state: &AppState, user: i64, id: BookId) -> R<Option<ReadingState>> {
    state.current()?.reading.state(user, id).map_err(e)
}

fn known(open: &OpenLibrary, user: i64, id: BookId) -> R<()> {
    let (found, what) = if id < 0 {
        (open.audio.visible(user, -id).map_err(e)?, "audiobook")
    } else {
        (open.library.has_book(id).map_err(e)?, "book")
    };
    if found {
        Ok(())
    } else {
        Err(format!("No such {what}: {}", id.abs()))
    }
}

pub(crate) fn status_id(open: &OpenLibrary, user: i64, id: BookId) -> R<BookId> {
    if id >= 0 {
        return Ok(id);
    }
    let pairs = open
        .library
        .audio_pairs(&open.audio.view(user))
        .map_err(e)?;
    Ok(pairs.get(&-id).map_or(id, |&(book, _)| book))
}

pub fn set_reading_state(app_state: &AppState, user: i64, state: ReadingState) -> R<()> {
    if state.format.len() > MAX_FORMAT {
        return Err(format!("A format has at most {MAX_FORMAT} characters"));
    }
    let open = app_state.current()?;
    known(&open, user, state.book_id)?;
    open.reading.set_state(user, &state).map_err(e)
}

pub fn annotations(state: &AppState, user: i64, id: BookId) -> R<Vec<Annotation>> {
    state.current()?.reading.annotations(user, id).map_err(e)
}

pub fn save_annotation(state: &AppState, user: i64, annotation: Annotation) -> R<()> {
    let open = state.current()?;
    known(&open, user, annotation.book_id)?;
    open.reading.save_annotation(user, &annotation).map_err(e)
}

pub fn delete_annotation(state: &AppState, user: i64, id: String) -> R<()> {
    state
        .current()?
        .reading
        .delete_annotation(user, &id)
        .map_err(e)
}

pub fn book_status(state: &AppState, user: i64, id: BookId) -> R<BookStatus> {
    let open = state.current()?;
    let id = status_id(&open, user, id)?;
    open.reading.book_status(user, id).map_err(e)
}

pub fn set_book_status(
    state: &AppState,
    user: i64,
    id: BookId,
    status: Option<ReadStatus>,
    rating: Option<u8>,
) -> R<BookStatus> {
    let open = state.current()?;
    known(&open, user, id)?;
    let id = status_id(&open, user, id)?;
    open.reading
        .set_book_status(user, id, status, rating)
        .map_err(e)?;
    open.reading.book_status(user, id).map_err(e)
}
