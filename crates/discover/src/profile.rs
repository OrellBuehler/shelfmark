use std::collections::{HashMap, HashSet};

use shelfmark_model::{BookSummary, DiscoverItem, ReadStatus};

use crate::lang::{Language, language};
use crate::owned::{Owned, key, main_title};
use crate::tokens;

const MAX_LEADS: usize = 8;
const MAX_LIKED: usize = 3;
const MAX_AUTHORS: usize = 5;
const AUTHOR_POOL: usize = 10;
const MAX_TAGS: usize = 3;
const MAX_LANGUAGES: usize = 2;
const LIKED_FROM: u8 = 8;
const LONG_TITLE: usize = 3;
const NOBODY: &[&str] = &["unknown", "various", "various authors", "anonymous", "n/a"];
const BROAD: &[&str] = &[
    "general",
    "fiction",
    "nonfiction",
    "non-fiction",
    "book",
    "books",
    "ebook",
    "ebooks",
    "audiobook",
    "audiobooks",
    "kindle",
    "calibre",
    "read",
    "unread",
    "to read",
    "to-read",
    "owned",
    "favorites",
    "favourites",
    "misc",
    "uncategorized",
    "unknown",
];
const NUMBERED: &[&str] = &[" - ", " – ", " — "];

#[derive(Default)]
pub struct Profile {
    pub leads: Vec<BookSummary>,
    pub liked: Vec<BookSummary>,
    pub authors: Vec<String>,
    pub tags: Vec<String>,
    pub languages: Vec<Language>,
}

fn turn<T>(mut pool: Vec<T>, take: usize, day: u64) -> Vec<T> {
    if pool.len() > take {
        let by = (day % pool.len() as u64) as usize * take % pool.len();
        pool.rotate_left(by);
        pool.truncate(take);
    }
    pool
}

fn ranked<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(String, usize)> {
    let mut counts: HashMap<String, (String, usize)> = HashMap::new();
    for name in names.map(str::trim).filter(|n| !n.is_empty()) {
        let entry = counts
            .entry(name.to_lowercase())
            .or_insert_with(|| (name.to_string(), 0));
        entry.1 += 1;
    }
    let mut all: Vec<(String, (String, usize))> = counts.into_iter().collect();
    all.sort_by(|a, b| b.1.1.cmp(&a.1.1).then_with(|| a.0.cmp(&b.0)));
    all.into_iter().map(|(_, found)| found).collect()
}

fn series(book: &BookSummary) -> Option<String> {
    let name = book.series.as_deref()?.trim();
    (!name.is_empty()).then(|| name.to_lowercase())
}

fn leads(books: &[BookSummary]) -> Vec<BookSummary> {
    let mut last: HashMap<String, (&BookSummary, &str)> = HashMap::new();
    for book in books {
        let Some(name) = series(book) else {
            continue;
        };
        let entry = last.entry(name).or_insert((book, &book.timestamp));
        if book.series_index > entry.0.series_index {
            entry.0 = book;
        }
        if book.timestamp.as_str() > entry.1 {
            entry.1 = &book.timestamp;
        }
    }
    let mut all: Vec<(&BookSummary, &str)> = last.into_values().collect();
    all.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.id.cmp(&b.0.id)));
    all.into_iter()
        .take(MAX_LEADS)
        .map(|(book, _)| book.clone())
        .collect()
}

fn liked(books: &[BookSummary], day: u64) -> Vec<BookSummary> {
    let mut pool: Vec<&BookSummary> = books
        .iter()
        .filter(
            |b| match b.my_rating.or(b.rating).filter(|&stars| stars > 0) {
                Some(stars) => stars >= LIKED_FROM,
                None => b.status == Some(ReadStatus::Read),
            },
        )
        .collect();
    pool.sort_by_key(|b| b.id);
    let mut seen = HashSet::new();
    pool.retain(|b| series(b).is_none_or(|name| seen.insert(name)));
    turn(pool, MAX_LIKED, day).into_iter().cloned().collect()
}

fn languages(books: &[BookSummary]) -> Vec<Language> {
    let known = |b: &'_ BookSummary| {
        let mut found: Vec<Language> = b.languages.iter().filter_map(|l| language(l)).collect();
        found.dedup();
        found
    };
    let per_book: Vec<Vec<Language>> = books
        .iter()
        .map(known)
        .filter(|found| !found.is_empty())
        .collect();
    ranked(per_book.iter().flatten().map(|l| l.code))
        .into_iter()
        .filter(|(_, count)| count * 5 >= per_book.len())
        .take(MAX_LANGUAGES)
        .filter_map(|(code, _)| language(&code))
        .collect()
}

impl Profile {
    pub fn new(books: &[BookSummary], day: u64) -> Self {
        let writers = books
            .iter()
            .flat_map(|b| b.authors.iter().map(String::as_str))
            .filter(|a| !NOBODY.contains(&a.trim().to_lowercase().as_str()));
        let pool: Vec<String> = ranked(writers)
            .into_iter()
            .take(AUTHOR_POOL)
            .map(|(name, _)| name)
            .collect();
        let tags = books
            .iter()
            .flat_map(|b| b.tags.iter().map(String::as_str))
            .filter(|t| !BROAD.contains(&t.trim().to_lowercase().as_str()));
        Profile {
            leads: leads(books),
            liked: liked(books, day),
            authors: turn(pool, MAX_AUTHORS, day),
            tags: ranked(tags)
                .into_iter()
                .take(MAX_TAGS)
                .map(|(tag, _)| tag)
                .collect(),
            languages: languages(books),
        }
    }
}

pub fn short_title(title: &str) -> &str {
    let numbered = NUMBERED.iter().find_map(|mark| title.split_once(mark));
    let title = match numbered {
        Some((head, rest)) if head.contains(|c: char| c.is_ascii_digit()) => rest,
        _ => title,
    };
    main_title(title).unwrap_or(title).trim()
}

pub fn same_book(book: &BookSummary, item: &DiscoverItem) -> bool {
    let short = BookSummary {
        title: short_title(&book.title).to_string(),
        ..book.clone()
    };
    if Owned::new(&[book.clone(), short]).find_any(item).is_some() {
        return true;
    }
    let (ours, theirs) = (tokens(&book.title), tokens(&item.title));
    let words = ours.iter().filter(|t| t.chars().count() > 1);
    words.clone().count() >= LONG_TITLE
        && words.clone().all(|t| theirs.contains(t))
        && book.authors.first().is_some_and(|a| wrote(item, a))
}

pub fn wrote(item: &DiscoverItem, author: &str) -> bool {
    let name: Vec<String> = tokens(author)
        .into_iter()
        .filter(|t| t.chars().count() > 1)
        .collect();
    !name.is_empty()
        && item.authors.iter().any(|theirs| {
            let theirs = tokens(theirs);
            name.iter().all(|t| theirs.contains(t))
        })
}

pub fn spoken(item: &DiscoverItem, languages: &[Language]) -> bool {
    match item.language.as_deref() {
        Some(theirs) if !languages.is_empty() => {
            language(theirs).is_some_and(|l| languages.contains(&l))
        }
        _ => true,
    }
}

pub fn mix(lists: Vec<Vec<DiscoverItem>>, max: usize) -> Vec<DiscoverItem> {
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let (mut keys, mut titles) = (HashSet::new(), HashSet::new());
    let mut out = Vec::new();
    while out.len() < max && !lists.is_empty() {
        lists.retain_mut(|list| {
            for item in list.by_ref() {
                let title = key(main_title(&item.title).unwrap_or(&item.title));
                if keys.insert(item.key.clone()) && titles.insert(title) {
                    if out.len() < max {
                        out.push(item);
                    }
                    return true;
                }
            }
            false
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(id: i64, title: &str, author: &str) -> BookSummary {
        BookSummary {
            id,
            title: title.into(),
            authors: vec![author.into()],
            ..Default::default()
        }
    }

    fn volume(id: i64, series: &str, index: f64, added: &str) -> BookSummary {
        BookSummary {
            series: Some(series.into()),
            series_index: index,
            timestamp: added.into(),
            ..book(id, &format!("{series} {index}"), "A. Writer")
        }
    }

    fn item(key: &str, title: &str) -> DiscoverItem {
        DiscoverItem {
            key: key.into(),
            title: title.into(),
            ..Default::default()
        }
    }

    fn ids(books: &[BookSummary]) -> Vec<i64> {
        books.iter().map(|b| b.id).collect()
    }

    #[test]
    fn the_last_volume_of_each_series_leads_newest_series_first() {
        let books = [
            volume(1, "Old", 1.0, "2020-01-01"),
            volume(2, "Old", 2.0, "2020-02-01"),
            volume(3, "New", 3.0, "2024-01-01"),
            volume(4, "new ", 1.0, "2024-05-01"),
            volume(5, " ", 1.0, "2025-01-01"),
            book(6, "Alone", "A. Writer"),
        ];
        assert_eq!(ids(&Profile::new(&books, 0).leads), [3, 2]);

        let many: Vec<BookSummary> = (0..20)
            .map(|n| volume(n, &format!("S{n}"), 1.0, &format!("2024-01-{:02}", n + 1)))
            .collect();
        let leads = ids(&Profile::new(&many, 0).leads);
        assert_eq!(leads.len(), MAX_LEADS);
        assert_eq!(leads[0], 19);
    }

    #[test]
    fn liked_books_are_rated_high_or_finished_and_change_by_the_day() {
        let rated = |id, mine: Option<u8>, shared: Option<u8>, status| BookSummary {
            my_rating: mine,
            rating: shared,
            status,
            ..book(id, "T", "A")
        };
        let read = Some(ReadStatus::Read);
        let books = [
            rated(1, Some(10), None, None),
            rated(2, Some(4), Some(10), read),
            rated(3, None, Some(8), None),
            rated(4, None, None, read),
            rated(5, None, None, Some(ReadStatus::Reading)),
            rated(6, None, Some(0), read),
            rated(7, Some(8), None, None),
        ];
        assert_eq!(ids(&Profile::new(&books, 0).liked), [1, 3, 4]);
        assert_eq!(ids(&Profile::new(&books, 1).liked), [6, 7, 1]);
        assert_eq!(
            ids(&Profile::new(&books, 5).liked),
            ids(&Profile::new(&books, 0).liked)
        );

        let mut first = volume(1, "Saga", 1.0, "");
        let mut second = volume(2, "Saga", 2.0, "");
        (first.my_rating, second.my_rating) = (Some(10), Some(10));
        assert_eq!(ids(&Profile::new(&[second, first], 0).liked), [1]);
    }

    #[test]
    fn authors_tags_and_languages_are_the_most_common_ones() {
        let mut books = vec![
            book(1, "A", "Ursula K. Le Guin"),
            book(2, "B", "ursula k. le guin"),
            book(3, "C", "Frank Herbert"),
            book(4, "D", "Unknown"),
            book(5, "E", " "),
        ];
        books[0].tags = vec!["Fantasy".into(), "Classic".into(), "General".into()];
        books[3].tags = vec!["general".into(), " Fiction".into()];
        books[1].tags = vec!["fantasy".into(), "Islands".into(), "Award".into()];
        books[2].tags = vec!["Classic".into()];
        for (book, languages) in
            books
                .iter_mut()
                .zip([&["eng"][..], &["en"], &["deu", "ger"], &["tlh"], &[]])
        {
            book.languages = languages.iter().map(|l| l.to_string()).collect();
        }
        let profile = Profile::new(&books, 0);
        assert_eq!(profile.authors, ["Ursula K. Le Guin", "Frank Herbert"]);
        assert_eq!(profile.tags, ["Classic", "Fantasy", "Award"]);
        let codes: Vec<&str> = profile.languages.iter().map(|l| l.code).collect();
        assert_eq!(codes, ["eng", "deu"]);

        let crowd: Vec<BookSummary> = (0..12)
            .map(|n| book(n, "T", &format!("Author {n:02}")))
            .collect();
        let today = Profile::new(&crowd, 0).authors;
        let tomorrow = Profile::new(&crowd, 1).authors;
        assert_eq!(today.len(), MAX_AUTHORS);
        assert_eq!(today[0], "Author 00");
        assert_eq!(tomorrow[0], "Author 05");
        assert!(tomorrow.iter().all(|a| !today.contains(a)));
        assert!(Profile::new(&[], 3).authors.is_empty());
    }

    #[test]
    fn lists_are_dealt_in_turn_without_repeats() {
        let lists = vec![
            vec![item("a1", "One"), item("a2", "Two"), item("a3", "Three")],
            vec![
                item("b1", "Uno"),
                item("a2", "Two"),
                item("b2", "One: A Novel"),
            ],
            vec![],
            vec![item("c1", "The One"), item("c2", "Eins")],
        ];
        let keys = |max| {
            mix(lists.clone(), max)
                .into_iter()
                .map(|i| i.key)
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(10), ["a1", "b1", "c2", "a2", "a3"]);
        assert_eq!(keys(2), ["a1", "b1"]);
        assert!(mix(Vec::new(), 5).is_empty());
    }

    #[test]
    fn found_books_are_checked_against_the_book_author_and_language() {
        let mut found = item(
            "audible:B1",
            "The Way of Kings: The Stormlight Archive, Book 1",
        );
        found.authors = vec!["Brandon Sanderson".into(), "M. Translator".into()];
        found.language = Some("english".into());
        assert!(same_book(
            &book(1, "The Way of Kings", "Sanderson, Brandon"),
            &found
        ));
        assert!(!same_book(
            &book(1, "Words of Radiance", "Brandon Sanderson"),
            &found
        ));
        let mut first = item("audible:B2", "The Final Empire: Mistborn, Book 1");
        first.authors = vec!["Brandon Sanderson".into()];
        let ours = book(2, "Mistborn: The Final Empire", "Brandon Sanderson");
        assert!(same_book(&ours, &first));
        assert!(!same_book(
            &book(2, "Mistborn: The Final Empire", "Someone Else"),
            &first
        ));
        let mut sequel = item("audible:B3", "Dune Messiah");
        sequel.authors = vec!["Frank Herbert".into()];
        assert!(!same_book(&book(3, "Dune", "Frank Herbert"), &sequel));
        assert_eq!(short_title("Mistborn: The Final Empire"), "Mistborn");
        assert_eq!(short_title(" Dune "), "Dune");
        assert_eq!(short_title("001 - Stummer Schrei"), "Stummer Schrei");
        assert_eq!(short_title("PH07 – The Lost Boy: A Novel"), "The Lost Boy");
        assert_eq!(short_title("Catch-22"), "Catch-22");
        assert_eq!(short_title("Kafka - Der Prozess"), "Kafka");
        let mut boy = item("audible:B4", "The Lost Boy");
        boy.authors = vec!["Camilla Läckberg".into()];
        assert!(same_book(
            &book(4, "PH07 - The Lost Boy", "Camilla Lackberg"),
            &boy
        ));
        assert!(wrote(&found, "Sanderson, Brandon"));
        assert!(!wrote(&found, "Brandon Mull"));
        assert!(!wrote(&found, ""));

        let (english, german) = (language("eng").unwrap(), language("deu").unwrap());
        assert!(spoken(&found, &[german, english]));
        assert!(!spoken(&found, &[german]));
        assert!(spoken(&found, &[]));
        found.language = Some("klingon".into());
        assert!(!spoken(&found, &[german]));
        assert!(spoken(&found, &[]));
        found.language = None;
        assert!(spoken(&found, &[german]));
    }
}
