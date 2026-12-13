use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shelfmark_discover::audible::{self, Similar};
use shelfmark_discover::lang::{self, Language};
use shelfmark_discover::openlibrary::{self, Sort};
use shelfmark_discover::{Country, Profile, profile};
use shelfmark_model::*;

use super::{SHELF_SIZE, blocking, cached, owned};
use crate::state::AppState;
use crate::{R, library};

pub(super) const GROUP: &str = "forYou";

const SIMILAR_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const NEW_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const PER_AUTHOR: usize = 12;
const PER_BOOK: usize = 30;
const NEWEST: usize = 20;
const MATCHES: usize = 10;
const AHEAD: usize = 6;
const THIN: usize = 5;

pub(super) enum Kind {
    Series,
    Liked(BookId),
    Authors,
    New,
    Tag(String),
}

pub(super) fn parse(id: &str) -> Option<Kind> {
    match id.split_once(':') {
        Some(("liked", book)) => book.parse().ok().map(Kind::Liked),
        Some(("tag", tag)) => Some(Kind::Tag(tag.to_string())),
        Some(_) => None,
        None => match id {
            "series" => Some(Kind::Series),
            "authors" => Some(Kind::Authors),
            "new-releases" => Some(Kind::New),
            _ => None,
        },
    }
}

fn today() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs() / 86_400
}

fn year_of(day: u64) -> i32 {
    1970 + (day as f64 / 365.2425) as i32
}

fn books(state: &AppState, user: i64, scope: Scope) -> R<Vec<BookSummary>> {
    let query = ListQuery {
        scope,
        ..Default::default()
    };
    library::list_books(state, user, query)
}

pub(super) fn listed(state: &AppState, user: i64, scope: Scope) -> Vec<ShelfInfo> {
    let Ok(books) = books(state, user, scope) else {
        return Vec::new();
    };
    let profile = Profile::new(&books, today());
    let ebooks = scope != Scope::Audiobooks;
    let info = |id: String, title: String, reason: &str| ShelfInfo {
        id,
        group: GROUP.into(),
        title,
        reason: Some(reason.into()),
    };
    let mut out = Vec::new();
    if !profile.leads.is_empty() {
        out.push(info(
            "series".into(),
            "Next in your series".into(),
            "The volume after the last one you have",
        ));
    }
    for book in &profile.liked {
        out.push(info(
            format!("liked:{}", book.id),
            format!("Because you liked {}", profile::short_title(&book.title)),
            "Similar titles on Audible",
        ));
    }
    if !profile.authors.is_empty() {
        if ebooks {
            out.push(info(
                "authors".into(),
                "More from authors you read".into(),
                &profile.authors.join(", "),
            ));
        }
        out.push(info(
            "new-releases".into(),
            "New from your authors".into(),
            "Released on Audible this year or last",
        ));
    }
    if ebooks {
        for tag in &profile.tags {
            out.push(info(
                format!("tag:{tag}"),
                format!("Popular in {tag}"),
                "Most read on Open Library",
            ));
        }
    }
    out
}

#[derive(Default)]
pub(super) struct Gathered {
    lists: Vec<Vec<DiscoverItem>>,
    failed: Option<String>,
}

impl Gathered {
    pub(super) fn add(&mut self, got: R<Vec<DiscoverItem>>) {
        match got {
            Ok(list) => self.lists.push(list),
            Err(err) => {
                self.failed.get_or_insert(err);
            }
        }
    }

    pub(super) fn finish(self, max: usize) -> R<Vec<DiscoverItem>> {
        let items = profile::mix(self.lists, max);
        match self.failed {
            Some(err) if items.is_empty() => Err(err),
            _ => Ok(items),
        }
    }
}

async fn asin_of(state: &AppState, book: &BookSummary, shop: &str) -> R<Option<String>> {
    let own = book.audio.as_ref().and_then(|a| a.asin.as_deref());
    if let Some(asin) = own.filter(|a| audible::asin(a)) {
        return Ok(Some(asin.to_string()));
    }
    let title = profile::short_title(&book.title);
    let author = book.authors.first().map_or("", String::as_str);
    let key = format!(
        "audible-find-{shop}-{}-{}",
        title.to_lowercase(),
        author.to_lowercase()
    );
    cached(state, &key, SIMILAR_TTL, async |c| {
        let found = audible::search(c, &audible::base(shop), title, author, MATCHES).await?;
        Ok(found
            .into_iter()
            .find(|item| profile::same_book(book, item))
            .and_then(|item| item.asin))
    })
    .await
}

async fn similar(
    state: &AppState,
    book: &BookSummary,
    kind: Similar,
    limit: usize,
    shop: &str,
) -> R<Vec<DiscoverItem>> {
    let Some(asin) = asin_of(state, book, shop).await? else {
        return Ok(Vec::new());
    };
    let name = match kind {
        Similar::NextInSeries => "next",
        Similar::Alike => "alike",
    };
    let key = format!("audible-sims-{shop}-{asin}-{name}");
    cached(state, &key, SIMILAR_TTL, async |c| {
        audible::similar(c, &audible::base(shop), &asin, kind, limit).await
    })
    .await
}

async fn works(state: &AppState, query: &str, limit: usize) -> R<Vec<DiscoverItem>> {
    let key = format!("ol-search-most-read-{query}");
    cached(state, &key, SIMILAR_TTL, async |c| {
        openlibrary::search(c, openlibrary::BASE, query, Sort::MostRead, limit).await
    })
    .await
}

async fn releases(
    state: &AppState,
    author: &str,
    languages: &[Language],
    since: i32,
    shop: &str,
) -> R<Vec<DiscoverItem>> {
    let key = format!("audible-new-{shop}-{}", author.to_lowercase());
    let mut found: Vec<DiscoverItem> = cached(state, &key, NEW_TTL, async |c| {
        audible::releases(c, &audible::base(shop), author, NEWEST).await
    })
    .await?;
    found.retain(|item| {
        item.year.is_some_and(|y| y >= since)
            && profile::wrote(item, author)
            && profile::spoken(item, languages)
    });
    Ok(found)
}

fn spoken(profile: &Profile, country: Country) -> Vec<Language> {
    match profile.languages.is_empty() {
        true => lang::of_shop(country.audible),
        false => profile.languages.clone(),
    }
}

pub(super) async fn languages(
    state: &Arc<AppState>,
    user: i64,
    country: Country,
) -> R<Vec<Language>> {
    let state = state.clone();
    let books = blocking(move || books(&state, user, Scope::All)).await?;
    Ok(spoken(&Profile::new(&books, 0), country))
}

pub(super) async fn fetch(
    state: &Arc<AppState>,
    user: i64,
    kind: Kind,
    scope: Scope,
    country: Country,
) -> R<Vec<DiscoverItem>> {
    let books = {
        let state = state.clone();
        blocking(move || books(&state, user, scope)).await?
    };
    let day = today();
    let profile = Profile::new(&books, day);
    let shop = country.audible;
    let languages = spoken(&profile, country);
    let marc: Vec<&str> = languages.iter().map(|l| l.marc).collect();
    let mut found = Gathered::default();
    match kind {
        Kind::Series => {
            let have = {
                let state = state.clone();
                blocking(move || owned(&state, user)).await?
            };
            for lead in &profile.leads {
                let ahead = similar(state, lead, Similar::NextInSeries, AHEAD, shop).await;
                found.add(ahead.map(|volumes| {
                    let mut missing = volumes.into_iter().filter(|v| have.find_any(v).is_none());
                    missing.next().into_iter().collect()
                }));
            }
        }
        Kind::Liked(id) => {
            let book = books.iter().find(|b| b.id == id);
            let book = book.ok_or_else(|| format!("Unknown list: liked:{id}"))?;
            found.add(similar(state, book, Similar::Alike, PER_BOOK, shop).await);
        }
        Kind::Authors => {
            for author in &profile.authors {
                let query = openlibrary::by_author(author, &marc);
                found.add(works(state, &query, PER_AUTHOR).await);
            }
        }
        Kind::New => {
            let since = year_of(day) - 1;
            for author in &profile.authors {
                found.add(releases(state, author, &languages, since, shop).await);
            }
        }
        Kind::Tag(tag) => {
            if !books.iter().any(|b| b.tags.contains(&tag)) {
                return Err(format!("Unknown list: tag:{tag}"));
            }
            let query = openlibrary::by_subject(&tag, &marc);
            let popular = works(state, &query, SHELF_SIZE).await?;
            if popular.len() >= THIN {
                found.add(Ok(popular));
            }
        }
    }
    found.finish(SHELF_SIZE)
}
