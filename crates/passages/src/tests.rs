use std::io::Write;
use std::path::PathBuf;

use crate::{Found, Index, Section, Source, read};

struct Shelf {
    dir: tempfile::TempDir,
    index: Index,
}

fn page(title: &str, body: &str) -> String {
    format!("<html><body><h1 id=\"top\">{title}</h1>{body}</body></html>")
}

impl Shelf {
    fn new() -> Shelf {
        let dir = tempfile::tempdir().unwrap();
        let index = Index::open(&dir.path().join("text").join("index.db")).unwrap();
        Shelf { dir, index }
    }

    fn epub(&self, name: &str, chapters: &[(&str, &str)]) -> PathBuf {
        let path = self.dir.path().join(name);
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let mut add = |name: &str, text: &str| {
            zip.start_file(name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        };
        let each = |line: &dyn Fn(usize, &str) -> String| -> String {
            let lines = chapters.iter().enumerate();
            lines.map(|(at, (title, _))| line(at, title)).collect()
        };
        add(
            "META-INF/container.xml",
            r#"<container><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        );
        let items = each(&|at, _| {
            format!(r#"<item id="c{at}" href="part {at}.xhtml" media-type="application/xhtml+xml"/>"#)
        });
        let refs = each(&|at, _| format!(r#"<itemref idref="c{at}"/>"#));
        add(
            "book.opf",
            &format!(
                r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata/><manifest>
                <item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/>{items}</manifest><spine>{refs}</spine></package>"#
            ),
        );
        let links = each(&|at, title| {
            format!("<li><a href=\"part%20{at}.xhtml#top\">{title}</a></li>")
        });
        add(
            "nav.xhtml",
            &format!(
                r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol>{links}</ol></nav></body></html>"#
            ),
        );
        for (at, (title, body)) in chapters.iter().enumerate() {
            add(&format!("part {at}.xhtml"), &page(title, body));
        }
        zip.finish().unwrap();
        path
    }

    fn put(&self, book: i64, chapters: &[(&str, &str)]) {
        let path = self.epub(&format!("{book}.epub"), chapters);
        let source = Source {
            format: "EPUB".into(),
            ..Source::default()
        };
        let sections = read(&path, "EPUB").unwrap();
        self.index.put(book, &source, &sections).unwrap();
    }

    fn find(&self, query: &str) -> Found {
        self.index.search(query, 10).unwrap()
    }

    fn books(&self, query: &str) -> Vec<i64> {
        self.find(query).hits.iter().map(|hit| hit.book).collect()
    }
}

fn filled() -> Shelf {
    let shelf = Shelf::new();
    shelf.put(
        7,
        &[
            ("The Lamp", "<p>It was late. The keeper lit the <i>old</i> lamp, and then he went to bed.</p><p>He slept.</p>"),
            ("The Storm", "<p>Rain fell on the glass all night.</p><p>“Who’s there?” asked Bühler. Nobody answered, so the keeper lit one more lamp.</p>"),
        ],
    );
    shelf.put(
        9,
        &[("Tides", "<p>A lamp on the table. The old harbour, late in the year.</p>")],
    );
    shelf
}

#[test]
fn a_sentence_is_found_with_its_book_chapter_and_place() {
    let shelf = filled();
    let found = shelf.find("lit the old lamp and");
    assert_eq!((found.hits.len(), found.closest, found.more), (1, false, false));
    let hit = &found.hits[0];
    assert_eq!((hit.book, hit.format.as_str()), (7, "EPUB"));
    assert_eq!(hit.chapter.as_deref(), Some("The Lamp"));
    assert_eq!(hit.href, "part%200.xhtml");
    assert_eq!(hit.media_type, "application/xhtml+xml");
    assert_eq!(hit.text, "lit the old lamp, and");
    assert_eq!(hit.before, "It was late. The keeper ");
    assert_eq!(hit.after, " then he went to bed. He slept.");
    assert_eq!(hit.lead, "The Lamp It was late. The keeper ");
    let ink = "TheLampItwaslate.Thekeeper".len() as f64;
    let all = "TheLampItwaslate.Thekeeperlittheoldlamp,andthenhewenttobed.Heslept.".len() as f64;
    assert_eq!(hit.progression, ink / all);
    assert!(hit.total > 0.1 && hit.total < 0.4);
}

#[test]
fn the_place_in_the_book_counts_the_size_of_the_files_like_the_readers_do() {
    let shelf = Shelf::new();
    let small = format!("<p>{}</p>", "Short words. ".repeat(20));
    let large = format!("<p class=\"{}\">The last words.</p>", "wide ".repeat(400));
    shelf.put(1, &[("One", &small), ("Two", &large)]);
    let sizes = [page("One", &small).len() as f64, page("Two", &large).len() as f64];
    let hit = &shelf.find("the last words").hits[0];
    let place = (sizes[0] + hit.progression * sizes[1]) / (sizes[0] + sizes[1]);
    assert!((hit.total - place).abs() < 1e-9);
}

#[test]
fn writing_does_not_have_to_be_the_same() {
    let shelf = filled();
    assert_eq!(shelf.find("WHO'S THERE").hits[0].text, "Who’s there");
    assert_eq!(shelf.find("asked buhler").hits[0].text, "asked Bühler");
    assert_eq!(shelf.find("old har").hits[0].text, "old harbour");
    assert_eq!(shelf.find("fell o").hits[0].text, "fell");
    assert_eq!(shelf.find("fell on").hits[0].text, "fell on");
    assert_eq!(shelf.find("…"), Found::default());
}

#[test]
fn a_passage_with_the_words_in_another_order_comes_after_the_exact_one() {
    let shelf = filled();
    let found = shelf.find("keeper lit one more");
    assert_eq!(found.hits.len(), 1);
    let found = shelf.find("lamp keeper");
    assert!(!found.closest);
    let texts: Vec<_> = found.hits.iter().map(|hit| hit.text.as_str()).collect();
    assert_eq!(texts, ["keeper lit the old lamp", "keeper lit one more lamp"]);
    assert_eq!(shelf.books("old lamp"), [7, 9]);
}

#[test]
fn a_sentence_that_is_remembered_wrong_still_leads_to_the_closest_passage() {
    let shelf = filled();
    let found = shelf.find("the keepr lit an old lamp and slept badly");
    assert!(found.closest);
    assert_eq!(found.hits[0].book, 7);
    assert_eq!(found.hits[0].chapter.as_deref(), Some("The Lamp"));
    assert_eq!(shelf.find("zeppelin"), Found::default());
}

#[test]
fn a_book_that_changed_or_left_is_found_as_it_is_now() {
    let shelf = filled();
    shelf.put(7, &[("New", "<p>The lighthouse was closed.</p>")]);
    assert_eq!(shelf.books("keeper"), [] as [i64; 0]);
    assert_eq!(shelf.books("lighthouse"), [7]);
    shelf.index.forget(9).unwrap();
    assert_eq!(shelf.books("harbour"), [] as [i64; 0]);
    let books = shelf.index.books().unwrap();
    assert_eq!(books.keys().collect::<Vec<_>>(), [&7]);
    assert_eq!(books[&7].1, 1);
    shelf.index.touch(7, "later").unwrap();
    assert_eq!(shelf.index.books().unwrap()[&7].0.modified, "later");
}

#[test]
fn there_is_no_end_of_passages_but_of_the_answer() {
    let shelf = Shelf::new();
    let chapters = vec![("Lamp", "<p>The lamp was lit.</p>"); 12];
    shelf.put(1, &chapters);
    let found = shelf.find("was lit");
    assert_eq!((found.hits.len(), found.more), (10, true));
    assert_eq!(shelf.index.search("was lit", 12).unwrap().more, false);
}

#[test]
fn an_index_that_cannot_be_read_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.db");
    std::fs::write(&path, "not a database, but long enough to look at".repeat(40)).unwrap();
    let index = Index::open(&path).unwrap();
    index.put(1, &Source::default(), &[Section::default()]).unwrap();
    drop(index);
    let index = Index::open(&path).unwrap();
    assert_eq!(index.books().unwrap().len(), 1);
    drop(index);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", 99).unwrap();
    drop(conn);
    assert_eq!(Index::open(&path).unwrap().books().unwrap().len(), 0);
}
