use std::collections::{HashMap, HashSet};

use shelfmark_model::{BookId, BookSummary};
use shelfmark_reading::OnDeviceFile;

use super::{Matcher, candidates, link_one_file_per_book, safe_path, tidy};

fn book(id: BookId, title: &str, authors: &[&str], formats: &[&str]) -> BookSummary {
    BookSummary {
        id,
        title: title.into(),
        authors: authors.iter().map(|a| a.to_string()).collect(),
        formats: formats.iter().map(|f| f.to_string()).collect(),
        ..Default::default()
    }
}

fn file(path: &str, title: Option<&str>, authors: Option<&str>) -> OnDeviceFile {
    OnDeviceFile {
        path: path.into(),
        title: title.map(str::to_string),
        authors: authors.map(str::to_string),
        ..Default::default()
    }
}

fn found(books: &[BookSummary], file: OnDeviceFile) -> Option<BookId> {
    candidates(
        books,
        std::slice::from_ref(&file),
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    )
    .get(&file.path)
    .map(|(book, _)| *book)
}

#[test]
fn a_title_with_its_author_links_and_two_such_books_link_nothing() {
    let books = [
        book(1, "Dune", &["Frank Herbert", "Brian Herbert"], &["EPUB"]),
        book(2, "Emma", &["Jane Austen"], &["EPUB"]),
        book(3, "Emma", &["Alexander McCall Smith"], &["EPUB"]),
        book(4, "Ulysses", &["James Joyce"], &["EPUB"]),
        book(5, "Ulysses", &["James Joyce"], &["EPUB"]),
    ];
    let meta = |title, authors| found(&books, file("x.epub", Some(title), Some(authors)));
    assert_eq!(meta("DUNE!", "Frank Herbert"), Some(1));
    assert_eq!(meta("Dune", "Brian Herbert\nSomeone"), Some(1));
    assert_eq!(meta("Dune", "Somebody Else"), None);
    assert_eq!(meta("Emma", "Jane Austen"), Some(2));
    assert_eq!(meta("Ulysses", "James Joyce"), None);
    let name = |path| found(&books, file(path, None, None));
    assert_eq!(name("Sub/Folder/Dune - Frank Herbert.epub"), Some(1));
    assert_eq!(name("Jane Austen - Emma.epub"), Some(2));
    assert_eq!(name("Ulysses - James Joyce.epub"), None);
}

#[test]
fn a_title_alone_links_only_a_file_without_an_author_to_the_only_such_book() {
    let books = [
        book(1, "Dune", &["Frank Herbert"], &["EPUB"]),
        book(2, "Emma", &["Jane Austen"], &["EPUB"]),
        book(3, "Emma", &["Alexander McCall Smith"], &["MOBI"]),
        book(4, "Beowulf", &[], &["EPUB"]),
    ];
    assert_eq!(found(&books, file("x.epub", Some("Dune"), None)), Some(1));
    assert_eq!(
        found(&books, file("x.epub", Some("Dune"), Some(" - "))),
        Some(1)
    );
    assert_eq!(found(&books, file("Dune.epub", None, None)), Some(1));
    assert_eq!(found(&books, file("x.epub", Some("Emma"), None)), None);
    assert_eq!(found(&books, file("Emma.epub", None, None)), None);
    assert_eq!(
        found(&books, file("x.epub", Some("Beowulf"), None)),
        Some(4)
    );
    assert_eq!(
        found(&books, file("x.epub", Some("Beowulf"), Some("Anon"))),
        None
    );
    assert_eq!(
        found(&books, file("Dune.epub", None, Some("Frank Herbert"))),
        None
    );
    assert_eq!(
        found(&books, file("Dune.epub", Some("Junk"), Some("Junk"))),
        None
    );
}

#[test]
fn authors_are_compared_by_whole_words_when_nobody_confirms() {
    let link = |author: &str, told: &str| {
        let books = [book(1, "Emma", &[author], &["EPUB"])];
        found(&books, file("x.epub", Some("Emma"), Some(told)))
    };
    for (author, told) in [
        ("Jane Austen", "Austen, Jane"),
        ("Austen, Jane", "Jane Austen"),
        ("J. R. R. Tolkien", "J.R.R. Tolkien"),
        ("J.R.R. Tolkien", "JRR Tolkien"),
        ("J.R.R. Tolkien", "Tolkien"),
        ("Tolkien", "J.R.R. Tolkien"),
        ("Ann Baker", "Ann"),
        ("Jane Austen", "Seth Grahame-Smith & Jane Austen"),
        ("Jane Austen", "Seth Grahame-Smith; Jane Austen"),
    ] {
        assert_eq!(link(author, told), Some(1), "{author} / {told}");
    }
    for (author, told) in [
        ("Joanna Baker", "Ann"),
        ("Ann", "Joanna Baker"),
        ("Frank Herbert", "Herbert Baker\nFrank Smith"),
        ("Jane Austen", "Jane Austin"),
    ] {
        assert_eq!(link(author, told), None, "{author} / {told}");
    }
}

#[test]
fn a_file_with_a_title_of_its_own_is_not_linked_by_its_name_alone() {
    let books = [book(1, "Dune", &["Frank Herbert"], &["EPUB"])];
    let other = Some("Something Else");
    assert_eq!(found(&books, file("Dune.epub", other, None)), None);
    assert_eq!(found(&books, file("Dune.epub", None, None)), Some(1));
    assert_eq!(
        found(&books, file("Dune - Frank Herbert.epub", other, None)),
        Some(1)
    );
    assert_eq!(
        found(&books, file("Frank Herbert - Dune.epub", other, None)),
        Some(1)
    );
}

#[test]
fn a_match_the_reader_confirms_stays_as_loose_as_before() {
    let books = [book(1, "Dune", &["Joanna Baker"], &["EPUB"])];
    let matcher = Matcher::new(&books, "EPUB");
    let asked = |title, authors, sure| matcher.find(title, authors, "Dune.epub", sure).0.len();
    assert_eq!(asked(Some("Dune"), Some("Ann"), false), 1);
    assert_eq!(asked(Some("Dune"), Some("Ann"), true), 0);
    assert_eq!(asked(Some("Something Else"), None, false), 1);
    assert_eq!(asked(Some("Something Else"), None, true), 0);
}

#[test]
fn a_book_the_device_holds_is_linked_only_to_the_file_that_was_matched_to_it() {
    let books = [book(1, "Dune", &["Frank Herbert"], &["EPUB"])];
    let files = [
        file("Own.epub", Some("Dune"), None),
        file("Dune.epub", None, None),
    ];
    let linked = |own: Option<&str>| {
        let there = HashMap::from([(1, own.map(str::to_string))]);
        let found = candidates(&books, &files, &HashSet::new(), &HashSet::new(), &there);
        let mut paths: Vec<String> = found.into_keys().collect();
        paths.sort();
        paths
    };
    assert!(linked(None).is_empty());
    assert_eq!(linked(Some("Own.epub")), ["Own.epub"]);
    assert!(linked(Some("Gone.epub")).is_empty());
}

#[test]
fn only_epub_and_pdf_files_link_and_only_to_a_book_holding_that_format() {
    let books = [
        book(1, "Dune", &["Frank Herbert"], &["EPUB"]),
        book(2, "Emma", &["Jane Austen"], &["PDF", "MOBI"]),
        book(3, "Ulysses", &["James Joyce"], &["MOBI"]),
    ];
    let link = |path| found(&books, file(path, None, None));
    assert_eq!(link("Dune.EPUB"), Some(1));
    assert_eq!(link("Dune.pdf"), None);
    assert_eq!(link("Emma.PDF"), Some(2));
    assert_eq!(link("Emma.epub"), None);
    assert_eq!(link("Emma.mobi"), None);
    assert_eq!(link("Ulysses.epub"), None);
    assert_eq!(link("Dune"), None);
}

#[test]
fn a_book_is_linked_to_one_file_epub_first_and_then_the_newest() {
    let books = [
        book(1, "Dune", &["Frank Herbert"], &["EPUB", "PDF"]),
        book(2, "Emma", &["Jane Austen"], &["EPUB"]),
    ];
    let at = |path: &str, modified| OnDeviceFile {
        modified,
        ..file(path, None, None)
    };
    let mut files = vec![
        at("new/Dune.pdf", 900),
        at("old/Dune.epub", 100),
        at("Dune.epub", 200),
        at("flagged/Dune.epub", 800),
        at("no/Dune.epub", 700),
        at("Emma.epub", 1),
    ];
    files[3].remove = true;
    files[4].unlinked = true;
    let named = HashSet::new();
    let claimed = HashSet::from([2]);
    let candidates = candidates(&books, &files, &named, &claimed, &HashMap::new());
    assert!(!candidates.contains_key("Emma.epub"));
    link_one_file_per_book(&mut files, &candidates, &HashSet::new());
    let linked: Vec<(&str, Option<BookId>, bool)> = files
        .iter()
        .filter(|f| f.book_id.is_some())
        .map(|f| (f.path.as_str(), f.book_id, f.matched))
        .collect();
    assert_eq!(linked, [("Dune.epub", Some(1), true)]);

    let mut pdfs = vec![at("a.pdf", 1), at("b.pdf", 2)];
    for pdf in &mut pdfs {
        pdf.title = Some("Dune".into());
    }
    let found = super::candidates(&books, &pdfs, &named, &claimed, &HashMap::new());
    link_one_file_per_book(&mut pdfs, &found, &HashSet::new());
    assert_eq!(pdfs[0].book_id, None);
    assert_eq!(pdfs[1].book_id, Some(1));
}

#[test]
fn a_file_the_device_already_links_is_not_matched_again() {
    let books = [book(1, "Dune", &["Frank Herbert"], &["EPUB"])];
    let files = [file("Dune.epub", None, None)];
    let named = HashSet::from(["Dune.epub".to_string()]);
    assert!(candidates(&books, &files, &named, &HashSet::new(), &HashMap::new()).is_empty());
}

#[test]
fn a_full_report_against_a_large_library_links_each_book_once() {
    let books: Vec<BookSummary> = (0..20_000)
        .map(|n| book(n + 1, &format!("Book {n}"), &["Some Author"], &["EPUB"]))
        .collect();
    let mut files: Vec<OnDeviceFile> = (0..5000)
        .map(|n| {
            file(
                &format!("f/{n}.epub"),
                Some(&format!("Book {}", n % 4000)),
                Some("Some Author"),
            )
        })
        .collect();
    let found: HashMap<String, (BookId, bool)> = candidates(
        &books,
        &files,
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    link_one_file_per_book(&mut files, &found, &HashSet::new());
    assert_eq!(found.len(), 5000);
    assert_eq!(files.iter().filter(|f| f.book_id.is_some()).count(), 4000);
}

#[test]
fn a_path_stays_inside_the_home_folder_and_is_plain_text() {
    for good in [
        "Dune.epub",
        "Sub/Dune.epub",
        "a..b/…c.pdf",
        "..hidden/x",
        "a b/ü.epub",
    ] {
        assert!(safe_path(good), "{good}");
    }
    let long = "a".repeat(1001);
    for bad in [
        "",
        "/etc/passwd",
        "\\x.epub",
        "..",
        "../x.epub",
        "a/../x.epub",
        "a/..",
        "a\nb.epub",
        "a\0b",
        "tab\there",
        &long,
    ] {
        assert!(!safe_path(bad), "{bad:?}");
    }
    assert!(safe_path(&"a".repeat(1000)));
}

#[test]
fn reported_names_are_trimmed_and_limited() {
    assert_eq!(tidy(None, 10), None);
    assert_eq!(tidy(Some(" \u{7} ".into()), 10), None);
    assert_eq!(
        tidy(Some(" A\u{7}B\nC ".into()), 10).as_deref(),
        Some("AB\nC")
    );
    assert_eq!(tidy(Some("é".repeat(20)), 5).unwrap().chars().count(), 5);
}
