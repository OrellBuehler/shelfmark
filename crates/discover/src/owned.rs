use std::collections::HashMap;

use shelfmark_model::{BookId, BookSummary, DiscoverItem, EntryKind};

use crate::tokens;

const ARTICLES: &[&str] = &[
    "the", "a", "an", "der", "die", "das", "ein", "eine", "le", "la", "les", "un", "une", "el",
    "los", "las", "il", "lo",
];
const SUBTITLE: &[&str] = &[":", " (", " - ", " – ", " — "];

struct Entry {
    id: BookId,
    kind: EntryKind,
    authors: Vec<String>,
}

#[derive(Default)]
pub struct Owned {
    isbn: HashMap<String, Vec<usize>>,
    asin: HashMap<String, Vec<usize>>,
    full: HashMap<String, Vec<usize>>,
    main: HashMap<String, Vec<usize>>,
    entries: Vec<Entry>,
}

pub(crate) fn key(title: &str) -> String {
    let mut words: Vec<String> = tokens(title)
        .into_iter()
        .filter(|t| !ARTICLES.contains(&t.as_str()))
        .collect();
    if words.is_empty() {
        words = tokens(title);
    }
    words.sort();
    words.join(" ")
}

pub(crate) fn main_title(title: &str) -> Option<&str> {
    let cut = SUBTITLE.iter().filter_map(|mark| title.find(mark)).min()?;
    let head = title[..cut].trim();
    (!head.is_empty()).then_some(head)
}

fn digits(isbn: &str) -> String {
    isbn.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_uppercase()
}

fn covers(have: EntryKind, want: EntryKind) -> bool {
    have == EntryKind::Both || want == EntryKind::Both || have == want
}

fn within(words: &[String], among: &[String]) -> bool {
    let mut words = words.iter().filter(|t| t.chars().count() > 1).peekable();
    words.peek().is_some() && words.all(|w| among.contains(w))
}

impl Owned {
    pub fn new(books: &[BookSummary]) -> Self {
        let mut owned = Owned::default();
        for book in books {
            let at = owned.entries.len();
            owned.entries.push(Entry {
                id: book.id,
                kind: book.kind,
                authors: tokens(&book.authors.join(" ")),
            });
            if let Some(isbn) = book.identifiers.get("isbn").map(|i| digits(i))
                && !isbn.is_empty()
            {
                owned.isbn.entry(isbn).or_default().push(at);
            }
            if let Some(asin) = book.audio.as_ref().and_then(|a| a.asin.as_deref()) {
                owned.asin.entry(digits(asin)).or_default().push(at);
            }
            owned.full.entry(key(&book.title)).or_default().push(at);
            if let Some(head) = main_title(&book.title) {
                owned.main.entry(key(head)).or_default().push(at);
            }
        }
        owned
    }

    pub fn find(&self, item: &DiscoverItem) -> Option<BookId> {
        self.lookup(item, false)
    }

    pub fn find_any(&self, item: &DiscoverItem) -> Option<BookId> {
        self.lookup(item, true)
    }

    fn lookup(&self, item: &DiscoverItem, any: bool) -> Option<BookId> {
        let kind = |at: &&usize| any || covers(self.entries[**at].kind, item.kind);
        let by_id = [
            item.isbn.as_deref().and_then(|i| self.isbn.get(&digits(i))),
            item.asin.as_deref().and_then(|a| self.asin.get(&digits(a))),
        ];
        if let Some(at) = by_id.into_iter().flatten().flatten().find(kind) {
            return Some(self.entries[*at].id);
        }
        let full = key(&item.title);
        let by_title = [
            self.full.get(&full),
            self.main.get(&full),
            main_title(&item.title).and_then(|head| self.full.get(&key(head))),
        ];
        let first = item.authors.first().map(|a| tokens(a)).unwrap_or_default();
        let all = tokens(&item.authors.join(" "));
        let author = |at: &&usize| {
            let theirs = &self.entries[**at].authors;
            within(&first, theirs) || within(theirs, &all)
        };
        by_title
            .into_iter()
            .flatten()
            .flatten()
            .filter(kind)
            .find(author)
            .map(|at| self.entries[*at].id)
    }
}

#[cfg(test)]
mod tests {
    use shelfmark_model::AudioBrief;

    use super::*;

    fn book(id: BookId, title: &str, authors: &[&str]) -> BookSummary {
        BookSummary {
            id,
            title: title.into(),
            authors: authors.iter().map(|a| a.to_string()).collect(),
            ..Default::default()
        }
    }

    fn item(title: &str, authors: &[&str]) -> DiscoverItem {
        DiscoverItem {
            title: title.into(),
            authors: authors.iter().map(|a| a.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn titles_match_across_subtitles_order_and_articles() {
        let owned = Owned::new(&[
            book(1, "Dune", &["Frank Herbert"]),
            book(2, "The Way of Kings", &["Sanderson, Brandon"]),
            book(3, "Mistborn: The Final Empire", &["Brandon Sanderson"]),
            book(4, "Good Omens", &["Terry Pratchett", "Neil Gaiman"]),
            book(5, "The Hobbit", &["J.R.R. Tolkien"]),
        ]);
        assert_eq!(owned.find(&item("Dune", &["Frank Herbert"])), Some(1));
        assert_eq!(
            owned.find(&item("Dune: A Novel", &["Frank Herbert"])),
            Some(1)
        );
        assert_eq!(
            owned.find(&item("DUNE (Deluxe Edition)", &["Herbert, Frank"])),
            Some(1)
        );
        assert_eq!(
            owned.find(&item("Way of Kings, The", &["Brandon Sanderson"])),
            Some(2)
        );
        assert_eq!(
            owned.find(&item("Mistborn", &["Brandon Sanderson"])),
            Some(3)
        );
        assert_eq!(owned.find(&item("Good Omens", &["Neil Gaiman"])), Some(4));
        assert_eq!(
            owned.find(&item("The Hobbit", &["J. R. R. Tolkien"])),
            Some(5)
        );

        let nordic = Owned::new(&[book(6, "Trapped", &["Camilla Lackberg"])]);
        assert_eq!(
            nordic.find(&item("Trapped", &["Camilla Läckberg", "Henrik Fexeus"])),
            Some(6)
        );
        assert_eq!(owned.find(&item("Dune Messiah", &["Frank Herbert"])), None);
        assert_eq!(owned.find(&item("Dune", &["Someone Else"])), None);
        assert_eq!(owned.find(&item("Dune", &[])), None);
        assert_eq!(
            owned.find(&item(
                "Mistborn: The Well of Ascension",
                &["Brandon Sanderson"]
            )),
            None
        );
        assert_eq!(owned.find(&item("", &["Frank Herbert"])), None);
    }

    #[test]
    fn identifiers_match_whatever_the_title_says() {
        let mut a = book(1, "Der Unfall", &["Freida McFadden"]);
        a.identifiers
            .insert("isbn".into(), "978-3-641-33243-3".into());
        let mut b = book(-7, "Words of Radiance", &["Brandon Sanderson"]);
        b.kind = EntryKind::Audiobook;
        b.audio = Some(AudioBrief {
            asin: Some("b00dcd14k8".into()),
            ..Default::default()
        });
        let owned = Owned::new(&[a, b]);

        let mut by_isbn = item("The Crash", &["F. McFadden"]);
        by_isbn.isbn = Some("9783641332433".into());
        assert_eq!(owned.find(&by_isbn), Some(1));
        let mut by_asin = item("Words of Radiance (Unabridged)", &[]);
        by_asin.kind = EntryKind::Audiobook;
        by_asin.asin = Some("B00DCD14K8".into());
        assert_eq!(owned.find(&by_asin), Some(-7));
    }

    #[test]
    fn another_format_of_an_owned_book_is_not_owned() {
        let mut audio = book(-7, "Words of Radiance", &["Brandon Sanderson"]);
        audio.kind = EntryKind::Audiobook;
        let mut both = book(3, "Elantris", &["Brandon Sanderson"]);
        both.kind = EntryKind::Both;
        let owned = Owned::new(&[book(1, "Dune", &["Frank Herbert"]), audio, both]);

        let mut dune = item("Dune", &["Frank Herbert"]);
        dune.kind = EntryKind::Audiobook;
        assert_eq!(owned.find(&dune), None);
        assert_eq!(owned.find_any(&dune), Some(1));
        assert_eq!(
            owned.find(&item("Words of Radiance", &["Brandon Sanderson"])),
            None
        );
        let mut elantris = item("Elantris", &["Brandon Sanderson"]);
        assert_eq!(owned.find(&elantris), Some(3));
        elantris.kind = EntryKind::Audiobook;
        assert_eq!(owned.find(&elantris), Some(3));
    }
}
