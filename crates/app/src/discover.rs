use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shelfmark_discover::openlibrary::Sort;
use shelfmark_discover::{
    self as sources, Country, Owned, apple, audible, gutenberg, openlibrary, wikidata,
};
use shelfmark_model::*;
use tokio::time::Instant;

use crate::net::{self, describe};
use crate::state::AppState;
use crate::{R, e, library};

const CHART_TTL: Duration = Duration::from_secs(12 * 60 * 60);
const CLASSICS_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const DETAIL_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const KEPT: Duration = Duration::from_secs(90 * 24 * 60 * 60);
const GAP: Duration = Duration::from_millis(350);
const SHELF_SIZE: usize = 40;
const MAX_TEXT: usize = 500;
const MAX_DESCRIPTION: usize = 20_000;
const MAX_LIST: usize = 12;
const MAX_QUERY: usize = 200;
const SEARCH_SIZE: usize = 30;
const MAX_EPUB: u64 = 128 << 20;
const DOWNLOAD: Duration = Duration::from_secs(180);

const LANES: [&str; 4] = ["audible-", "apple-", "gutenberg-", "wikidata-"];

pub(crate) type Pace = [tokio::sync::Mutex<Option<Instant>>; LANES.len() + 1];

fn lane(key: &str) -> usize {
    let found = LANES.iter().position(|prefix| key.starts_with(prefix));
    found.unwrap_or(LANES.len())
}

struct Shelf {
    id: &'static str,
    kind: EntryKind,
    title: String,
    reason: String,
}

fn shelves(country: Country) -> Vec<Shelf> {
    let shelf = |id, kind, title: &str, reason: String| Shelf {
        id,
        kind,
        title: title.into(),
        reason,
    };
    vec![
        shelf(
            "trending",
            EntryKind::Ebook,
            "Trending this week",
            "Most read on Open Library".into(),
        ),
        shelf(
            "apple-ebooks",
            EntryKind::Ebook,
            "Top ebooks",
            format!("Apple Books chart for {}", country.name),
        ),
        shelf(
            "awards",
            EntryKind::Ebook,
            "Award winners",
            "Booker, Pulitzer, Hugo, Nebula and other prizes since 2000".into(),
        ),
        shelf(
            "free-classics",
            EntryKind::Ebook,
            "Free classics",
            "Most downloaded on Project Gutenberg".into(),
        ),
        shelf(
            "audible-best",
            EntryKind::Audiobook,
            "Selling now on Audible",
            format!("Bestsellers on audible.{}", country.audible),
        ),
        shelf(
            "apple-audiobooks",
            EntryKind::Audiobook,
            "Top audiobooks",
            format!("Apple Books chart for {}", country.name),
        ),
    ]
}

fn place(country: Option<String>) -> Country {
    sources::country(country.as_deref().unwrap_or(sources::DEFAULT_COUNTRY))
}

pub fn discover_countries() -> Vec<DiscoverCountry> {
    sources::countries()
}

pub fn discover_shelves(
    state: &AppState,
    user: i64,
    scope: Option<Scope>,
    country: Option<String>,
) -> Vec<ShelfInfo> {
    prune(&state.cache_dir.join("discover"));
    let scope = scope.unwrap_or(Scope::All);
    let wanted = match scope {
        Scope::All => None,
        Scope::Ebooks => Some(EntryKind::Ebook),
        Scope::Audiobooks => Some(EntryKind::Audiobook),
    };
    let popular = shelves(place(country))
        .into_iter()
        .filter(|s| wanted.is_none_or(|kind| s.kind == kind))
        .map(|s| ShelfInfo {
            id: s.id.into(),
            group: "popular".into(),
            title: s.title,
            reason: Some(s.reason),
        });
    let mut all = personal::listed(state, user, scope);
    all.extend(popular);
    all
}

fn cache_file(dir: &Path, key: &str) -> PathBuf {
    let digest = ring::digest::digest(&ring::digest::SHA256, format!("v1:{key}").as_bytes());
    let name: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    dir.join(format!("{name}.json"))
}

fn load<T: serde::de::DeserializeOwned>(file: &Path, ttl: Option<Duration>) -> Option<T> {
    if let Some(ttl) = ttl {
        let written = std::fs::metadata(file).ok()?.modified().ok()?;
        let age = SystemTime::now()
            .duration_since(written)
            .unwrap_or_default();
        if age >= ttl {
            return None;
        }
    }
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

fn prune(dir: &Path) {
    let old = |file: &std::fs::DirEntry| {
        let written = file.metadata().and_then(|m| m.modified()).ok();
        written.is_some_and(|at| at.elapsed().is_ok_and(|age| age >= KEPT))
    };
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if old(&file) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

fn store<T: serde::Serialize>(file: &Path, value: &T) {
    let Some(dir) = file.parent() else {
        return;
    };
    let _ = std::fs::create_dir_all(dir);
    let tmp = file.with_extension("tmp");
    if let Ok(json) = serde_json::to_vec(value)
        && std::fs::write(&tmp, json).is_ok()
    {
        let _ = std::fs::rename(&tmp, file);
    }
}

async fn cached<T, F>(state: &AppState, key: &str, ttl: Duration, fetch: F) -> R<T>
where
    T: serde::Serialize + serde::de::DeserializeOwned,
    F: AsyncFnOnce(&reqwest::Client) -> sources::Result<T>,
{
    let file = cache_file(&state.cache_dir.join("discover"), key);
    if let Some(hit) = load(&file, Some(ttl)) {
        return Ok(hit);
    }
    let mut last = state.discover_pace[lane(key)].lock().await;
    if let Some(hit) = load(&file, Some(ttl)) {
        return Ok(hit);
    }
    if let Some(at) = *last {
        tokio::time::sleep_until(at + GAP).await;
    }
    let result = match sources::client() {
        Ok(client) => fetch(&client).await,
        Err(err) => Err(err),
    };
    *last = Some(Instant::now());
    match result {
        Ok(value) => {
            store(&file, &value);
            Ok(value)
        }
        Err(err) => load(&file, None).ok_or_else(|| describe(&err)),
    }
}

async fn fetch_shelf(
    state: &Arc<AppState>,
    user: i64,
    id: &str,
    country: Country,
) -> R<Vec<DiscoverItem>> {
    let (code, shop) = (country.code, country.audible);
    match id {
        "awards" => {
            cached(state, "wikidata-awards", DETAIL_TTL, async |c| {
                wikidata::winners(c, wikidata::BASE).await
            })
            .await
        }
        "free-classics" => {
            let mut found = personal::Gathered::default();
            for language in personal::languages(state, user, country).await? {
                let key = format!("gutenberg-popular-{}", language.short);
                found.add(
                    cached(state, &key, CLASSICS_TTL, async |c| {
                        gutenberg::popular(c, gutenberg::BASE, language).await
                    })
                    .await,
                );
            }
            found.finish(SHELF_SIZE)
        }
        "trending" => {
            cached(state, "ol-trending", CHART_TTL, async |c| {
                openlibrary::trending(c, openlibrary::BASE, SHELF_SIZE).await
            })
            .await
        }
        "apple-ebooks" => {
            cached(
                state,
                &format!("apple-ebooks-{code}"),
                CHART_TTL,
                async |c| apple::chart(c, apple::BASE, code, EntryKind::Ebook, SHELF_SIZE).await,
            )
            .await
        }
        "apple-audiobooks" => {
            cached(
                state,
                &format!("apple-audiobooks-{code}"),
                CHART_TTL,
                async |c| {
                    apple::chart(c, apple::BASE, code, EntryKind::Audiobook, SHELF_SIZE).await
                },
            )
            .await
        }
        "audible-best" => {
            cached(
                state,
                &format!("audible-best-{shop}"),
                CHART_TTL,
                async |c| audible::bestsellers(c, &audible::base(shop), SHELF_SIZE).await,
            )
            .await
        }
        _ => Err(format!("Unknown list: {id}")),
    }
}

fn marks(state: &AppState, user: i64) -> R<HashMap<String, DiscoverMark>> {
    let marked = state.current()?.reading.discover_marks(user).map_err(e)?;
    Ok(marked
        .into_iter()
        .filter_map(|i| Some((i.key, i.mark?)))
        .collect())
}

fn owned(state: &AppState, user: i64) -> R<Owned> {
    let query = ListQuery {
        scope: Scope::All,
        ..Default::default()
    };
    Ok(Owned::new(&library::list_books(state, user, query)?))
}

fn present(
    state: &AppState,
    user: i64,
    items: Vec<DiscoverItem>,
    country: Country,
    any_kind: bool,
) -> R<Vec<DiscoverItem>> {
    let (owned, marks) = (owned(state, user)?, marks(state, user)?);
    let mut seen = std::collections::HashSet::new();
    let have = |item: &DiscoverItem| match any_kind {
        true => owned.find_any(item),
        false => owned.find(item),
    };
    Ok(items
        .into_iter()
        .filter(|item| seen.insert(item.key.clone()))
        .filter(|item| have(item).is_none())
        .filter_map(|mut item| {
            item.mark = marks.get(&item.key).copied();
            item.links = sources::links(&item, country);
            (item.mark != Some(DiscoverMark::Hidden)).then_some(item)
        })
        .collect())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tokio::task::spawn_blocking(work).await.map_err(e)?
}

pub async fn discover_shelf(
    state: &Arc<AppState>,
    user: i64,
    id: String,
    scope: Option<Scope>,
    country: Option<String>,
) -> R<Vec<DiscoverItem>> {
    state.current()?;
    let country = place(country);
    let kind = personal::parse(&id);
    let mine = kind.is_some();
    let items = match kind {
        Some(kind) => {
            personal::fetch(state, user, kind, scope.unwrap_or(Scope::All), country).await?
        }
        None => fetch_shelf(state, user, &id, country).await?,
    };
    let state = state.clone();
    let mut shown = blocking(move || present(&state, user, items, country, mine)).await?;
    shown.truncate(SHELF_SIZE);
    Ok(shown)
}

fn label(
    state: &AppState,
    user: i64,
    mut items: Vec<DiscoverItem>,
    country: Country,
) -> R<Vec<DiscoverItem>> {
    let (owned, marks) = (owned(state, user)?, marks(state, user)?);
    for item in &mut items {
        item.owned = owned.find(item);
        item.mark = marks.get(&item.key).copied();
        item.links = sources::links(item, country);
    }
    Ok(items)
}

pub async fn discover_search(
    state: &Arc<AppState>,
    user: i64,
    text: String,
    scope: Option<Scope>,
    country: Option<String>,
) -> R<Vec<DiscoverItem>> {
    state.current()?;
    let country = place(country);
    let scope = scope.unwrap_or(Scope::All);
    let words: Vec<&str> = text.split_whitespace().collect();
    let text = clip(&words.join(" "), MAX_QUERY);
    if text.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let (lower, shop) = (text.to_lowercase(), country.audible);
    let books = async {
        if scope == Scope::Audiobooks {
            return Ok(Vec::new());
        }
        cached(state, &format!("ol-find-{lower}"), CHART_TTL, async |c| {
            openlibrary::search(c, openlibrary::BASE, &text, Sort::Relevance, SEARCH_SIZE).await
        })
        .await
    };
    let heard = async {
        if scope == Scope::Ebooks {
            return Ok(Vec::new());
        }
        let key = format!("audible-keywords-{shop}-{lower}");
        cached(state, &key, CHART_TTL, async |c| {
            audible::keywords(c, &audible::base(shop), &text, SEARCH_SIZE).await
        })
        .await
    };
    let free = async {
        if scope == Scope::Audiobooks {
            return Ok(Vec::new());
        }
        cached(
            state,
            &format!("gutenberg-find-{lower}"),
            CHART_TTL,
            async |c| gutenberg::search(c, gutenberg::BASE, &text).await,
        )
        .await
    };
    let mut found = personal::Gathered::default();
    let (books, heard, free) = tokio::join!(books, heard, free);
    for list in [books, heard, free] {
        found.add(list);
    }
    let items = found.finish(SEARCH_SIZE * 2)?;
    let state = state.clone();
    blocking(move || label(&state, user, items, country)).await
}

pub async fn discover_add(state: &Arc<AppState>, gutenberg_id: u32) -> R<BookId> {
    state.current()?;
    let dir = state.cache_dir.join("discover-incoming");
    std::fs::create_dir_all(&dir).map_err(e)?;
    let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let name = format!(
        "pg{gutenberg_id}-{:x}.epub",
        stamp.unwrap_or_default().as_nanos()
    );
    let file = dir.join(name);
    let url = gutenberg::epub_url(gutenberg_id);
    let fetched = net::download_from("gutenberg.org", &url, &file, MAX_EPUB, DOWNLOAD).await;
    let outcome = match fetched {
        Ok(_) => {
            let (state, file) = (state.clone(), file.clone());
            blocking(move || Ok(library::import_file(&*state.current()?, &file))).await
        }
        Err(err) => Err(err),
    };
    let _ = std::fs::remove_file(&file);
    let outcome = outcome?;
    match outcome.book_id {
        Some(id) => Ok(id),
        None => Err(outcome
            .error
            .unwrap_or_else(|| "The book could not be added".into())),
    }
}

pub async fn discover_description(state: &AppState, key: String) -> R<Option<String>> {
    let Some(id) = key
        .strip_prefix("ol:")
        .filter(|id| openlibrary::work_id(id))
    else {
        return Ok(None);
    };
    let found: Option<String> = cached(state, &format!("ol-work-{id}"), DETAIL_TTL, async |c| {
        openlibrary::description(c, openlibrary::BASE, id).await
    })
    .await?;
    Ok(found.map(|d| clip(&d, MAX_DESCRIPTION)))
}

pub fn wishlist(state: &AppState, user: i64, country: Option<String>) -> R<Vec<DiscoverItem>> {
    let country = place(country);
    let owned = owned(state, user)?;
    let mut items = state.current()?.reading.discover_marks(user).map_err(e)?;
    for item in &mut items {
        item.owned = owned.find(item);
        item.links = sources::links(item, country);
    }
    Ok(items)
}

fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(max) {
        Some((at, _)) => text[..at].to_string(),
        None => text.to_string(),
    }
}

fn web(url: Option<String>) -> Option<String> {
    url.filter(|u| u.starts_with("https://") && u.len() <= 2000)
}

fn tidy(item: DiscoverItem) -> R<DiscoverItem> {
    let short = |s: &str| clip(s, MAX_TEXT);
    let list = |v: Vec<String>| -> Vec<String> {
        v.iter()
            .map(|s| short(s))
            .filter(|s| !s.is_empty())
            .take(MAX_LIST)
            .collect()
    };
    let title = short(&item.title);
    if title.is_empty() {
        return Err("A book needs a title to be saved".into());
    }
    Ok(DiscoverItem {
        key: item.key.trim().to_string(),
        kind: item.kind,
        title,
        authors: list(item.authors),
        narrators: list(item.narrators),
        series: item.series.map(|s| short(&s)).filter(|s| !s.is_empty()),
        series_index: item.series_index.filter(|n| n.is_finite()),
        year: item.year,
        description: item
            .description
            .map(|d| clip(&d, MAX_DESCRIPTION))
            .filter(|d| !d.is_empty()),
        cover_url: web(item.cover_url),
        rating: item.rating.filter(|r| (0.0..=5.0).contains(r)),
        rating_count: item.rating_count,
        subjects: list(item.subjects),
        language: item.language.map(|l| short(&l)),
        isbn: item.isbn.map(|i| short(&i)),
        asin: item.asin.map(|a| short(&a)),
        url: web(item.url),
        gutenberg_id: item.gutenberg_id,
        ..Default::default()
    })
}

pub fn wishlist_set(
    state: &AppState,
    user: i64,
    item: DiscoverItem,
    mark: Option<DiscoverMark>,
) -> R<()> {
    let item = tidy(item)?;
    state
        .current()?
        .reading
        .set_discover_mark(user, &item, mark)
        .map_err(e)
}

#[cfg(test)]
pub(crate) fn seed<T: serde::Serialize>(state: &AppState, key: &str, value: &T, age: Duration) {
    let file = cache_file(&state.cache_dir.join("discover"), key);
    store(&file, value);
    let handle = std::fs::File::options().write(true).open(&file).unwrap();
    handle.set_modified(SystemTime::now() - age).unwrap();
}

mod personal;
#[cfg(test)]
mod tests;
