mod calibre;
mod common;

use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use calibre::{Calibre, Fields, assert_agree, diff, shelfmark_fields};
use common::{png, write_file};
use serde_json::{Value, json};
use shelfmark_library::Library;
use shelfmark_model::naming::{NameKind, Template};
use shelfmark_model::{BookPatch, BulkPatch, ListQuery, Metadata};
use tempfile::TempDir;

struct Inputs {
    epub: PathBuf,
    pdf: PathBuf,
    txt: PathBuf,
    cover: PathBuf,
}

fn epub(title: &str, author: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    zip.start_file("META-INF/container.xml", stored).unwrap();
    zip.write_all(br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
    zip.start_file("content.opf", stored).unwrap();
    zip.write_all(format!(r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf"><dc:identifier id="uid">urn:uuid:00000000-0000-4000-8000-000000000001</dc:identifier><dc:title>{title}</dc:title><dc:creator opf:role="aut">{author}</dc:creator><dc:language>en</dc:language></metadata><manifest><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c"/></spine></package>"#).as_bytes()).unwrap();
    zip.start_file("c.xhtml", stored).unwrap();
    zip.write_all(br#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>c</title></head><body><p>text</p></body></html>"#).unwrap();
    zip.finish().unwrap().into_inner()
}

fn pdf() -> Vec<u8> {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Kids[3 0 R]/Count 1>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>",
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

impl Inputs {
    fn write(dir: &Path) -> Inputs {
        Inputs {
            epub: write_file(dir, "book.epub", &epub("From the file", "File Author")),
            pdf: write_file(dir, "book.pdf", &pdf()),
            txt: write_file(dir, "book.txt", b"plain text\n"),
            cover: write_file(dir, "cover.png", &png(255)),
        }
    }
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

const CUSTOM_COLUMNS: &[(&str, &str, &str, bool)] = &[
    ("cc_text", "CC Text", "text", false),
    ("cc_int", "CC Int", "int", false),
    ("cc_multi", "CC Multi", "text", true),
];

fn seed(cal: &Calibre, dir: &Path, f: &Inputs) {
    cal.create_library(dir);
    for (label, name, datatype, multiple) in CUSTOM_COLUMNS {
        let mut a = vec!["add_custom_column"];
        if *multiple {
            a.push("--is-multiple");
        }
        a.extend([*label, *name, *datatype]);
        cal.db(dir, &a);
    }
    let long_title = format!(
        "{}{}",
        "Ein sehr langer Titel mit vielen Wörtern ".repeat(8),
        "長い題名".repeat(10)
    );

    let one = cal.add(
        dir,
        &[
            "-t",
            "Zażółć gęślą jaźń: Ünïcode — Тест",
            "-a",
            "Lastname, Firstname & Другой Автор & 山田 太郎",
            "-T",
            "Fantasy, Épique",
            "-s",
            "Sérié №1",
            "-S",
            "2.5",
            "-l",
            "eng,deu",
            "-I",
            "isbn:9783161484100",
            "-I",
            "mobi-asin:B000",
            "-c",
            s(&f.cover),
            s(&f.epub),
        ],
    );
    assert_eq!(one, 1);
    cal.db(dir, &["add_format", "1", s(&f.pdf)]);
    cal.db(dir, &["add_format", "1", s(&f.txt)]);
    cal.set(
        dir,
        1,
        &[
            ("rating", "4"),
            (
                "comments",
                "<p>Ünï <b>bold</b> &amp; more</p>\n<p>second</p>",
            ),
            ("publisher", "Pub & Sons"),
            ("pubdate", "1937-09-21"),
            ("#cc_text", "Alpha"),
            ("#cc_int", "42"),
            ("#cc_multi", "a,b"),
        ],
    );

    let two = cal.add(
        dir,
        &[
            "-t",
            &long_title,
            "-a",
            "Alexandrina von Hohenzollern-Sigmaringen-Wolkenstein-Rodenegg zu Schönbrunn und 長い名前",
            s(&f.txt),
        ],
    );
    assert_eq!(two, 2);
    cal.set(dir, 2, &[("#cc_text", "Beta"), ("#cc_int", "7")]);

    let three = cal.add(
        dir,
        &[
            "-t",
            "Der \"Hund\": Katze/Maus? <Titel> mit Punkt.",
            "-a",
            "J. R. R. Tolkien",
            "-T",
            "Fantasy, Classic",
            "-s",
            "Sérié №1",
            "-S",
            "1",
            "-l",
            "deu",
            s(&f.epub),
        ],
    );
    assert_eq!(three, 3);
    cal.set(
        dir,
        3,
        &[
            ("rating", "3"),
            ("publisher", "Pub & Sons"),
            ("#cc_text", "Alpha"),
        ],
    );

    let four = cal.add(
        dir,
        &["-t", "Con...", "-a", "CON", "-c", s(&f.cover), s(&f.pdf)],
    );
    assert_eq!(four, 4);
    cal.set(
        dir,
        4,
        &[
            ("rating", "5"),
            ("comments", "<div>\n<p>multi\nline</p>\n</div>"),
            ("#cc_int", "-1"),
        ],
    );

    let five = cal.add(dir, &["--empty", "-t", "No Author And No Files"]);
    assert_eq!(five, 5);

    let six = cal.add(
        dir,
        &[
            "-t",
            "A Tale of Two Cities",
            "-a",
            "Charles Dickens & Dr. Seuss",
            "-T",
            "Classic",
            "-l",
            "eng",
            s(&f.txt),
        ],
    );
    assert_eq!(six, 6);
    cal.db(dir, &["add_format", "6", s(&f.epub)]);
    cal.set(dir, 6, &[("pubdate", "1859-04-30"), ("#cc_multi", "b,c")]);
}

fn custom_values(listed: &BTreeMap<i64, Value>) -> BTreeMap<i64, BTreeMap<String, Value>> {
    listed
        .iter()
        .map(|(id, v)| {
            let custom = v
                .as_object()
                .unwrap()
                .iter()
                .filter(|(k, _)| k.starts_with('*'))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            (*id, custom)
        })
        .collect()
}

fn custom_column_leftovers(dir: &Path) -> Vec<String> {
    let conn = rusqlite::Connection::open_with_flags(
        dir.join("metadata.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let columns: Vec<(i64, String, bool)> = conn
        .prepare("SELECT id, label, normalized FROM custom_columns")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut out = Vec::new();
    for (id, label, normalized) in columns {
        let checks: Vec<(String, &str)> = if normalized {
            vec![
                (
                    format!(
                        "SELECT COUNT(*) FROM books_custom_column_{id}_link WHERE book NOT IN (SELECT id FROM books)"
                    ),
                    "links to deleted books",
                ),
                (
                    format!(
                        "SELECT COUNT(*) FROM custom_column_{id} WHERE id NOT IN (SELECT value FROM books_custom_column_{id}_link)"
                    ),
                    "values no book uses",
                ),
            ]
        } else {
            vec![(
                format!(
                    "SELECT COUNT(*) FROM custom_column_{id} WHERE book NOT IN (SELECT id FROM books)"
                ),
                "rows of deleted books",
            )]
        };
        for (sql, what) in checks {
            let n: i64 = conn.query_row(&sql, [], |r| r.get(0)).unwrap();
            if n > 0 {
                out.push(format!("custom column #{label}: {n} {what}"));
            }
        }
    }
    out
}

const RESTORE_FROM_TRASH: &str = r#"
import os
from calibre.db.legacy import LibraryDatabase
db = LibraryDatabase(os.environ["SM_LIB"])
for book_id in (2, 4):
    db.new_api.move_book_from_trash(book_id)
db.close()
"#;

fn assert_shown(cal: &Calibre, lib: &Library) {
    let listed = cal.list(lib.dir());
    let mut problems = Vec::new();
    for b in lib.list_books(&ListQuery::default()).unwrap() {
        let shown = cal.show(lib.dir(), b.id);
        let names = b.authors.join(" & ");
        let authors = if b.author_sort.is_empty() || b.author_sort == "Unknown" {
            names
        } else {
            format!("{names} [{}]", b.author_sort)
        };
        let mut checks = vec![
            ("Title", Some(b.title.clone())),
            ("Title sort", Some(b.sort.clone())),
            ("Author(s)", Some(authors)),
        ];
        for (label, name, _, _) in CUSTOM_COLUMNS {
            let value = match &listed[&b.id][format!("*{label}")] {
                Value::String(v) => Some(v.clone()),
                Value::Number(v) => Some(v.to_string()),
                Value::Array(v) if !v.is_empty() => Some(
                    v.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
                _ => None,
            };
            checks.push((name, value));
        }
        for (key, want) in checks {
            if shown.get(key) != want.as_ref() {
                problems.push(format!(
                    "book {} {:?}: show_metadata {key}: calibre={:?} expected={want:?}",
                    b.id,
                    b.title,
                    shown.get(key)
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn expect(cal: &Calibre, lib: &Library, id: i64, expected: Value) {
    let book = &cal.list(lib.dir())[&id];
    for (field, want) in expected.as_object().unwrap() {
        let have = book.get(field).unwrap_or(&Value::Null);
        assert_eq!(have, want, "calibre reads book {id} field {field}");
    }
}

#[test]
fn calibre_and_shelfmark_edit_the_same_library() {
    let Some(cal) = Calibre::find() else {
        return;
    };
    let tmp = TempDir::new().unwrap();
    let inputs = Inputs::write(&tmp.path().join("in"));
    let dir = tmp.path().join("library");
    seed(&cal, &dir, &inputs);
    write_file(
        &dir.join("Audiobooks/Some Author/Some Title"),
        "book.m4b",
        b"audio",
    );
    write_file(&dir, "shelfmark.db", b"");
    let custom_columns = cal.db(&dir, &["custom_columns", "--details"]);

    let lib = Library::open(&dir).unwrap();
    assert_agree("calibre created the library", &cal, &lib);
    let first = lib.get_book(1).unwrap();
    assert_eq!(first.summary.title, "Zażółć gęślą jaźń: Ünïcode — Тест");
    assert_eq!(
        first.summary.authors,
        ["Lastname, Firstname", "Другой Автор", "山田 太郎"]
    );
    assert_eq!(first.summary.series.as_deref(), Some("Sérié №1"));
    assert_eq!(first.summary.series_index, 2.5);
    assert_eq!(first.summary.tags, ["Fantasy", "Épique"]);
    assert_eq!(first.summary.languages, ["eng", "deu"]);
    assert_eq!(first.summary.rating, Some(8));
    assert_eq!(first.summary.publisher.as_deref(), Some("Pub & Sons"));
    assert_eq!(first.summary.identifiers["isbn"], "9783161484100");
    assert_eq!(first.summary.identifiers["mobi-asin"], "B000");
    assert_eq!(
        first.comments.as_deref(),
        Some("<p>Ünï <b>bold</b> &amp; more</p>\n<p>second</p>")
    );
    assert_eq!(first.summary.formats, ["EPUB", "PDF", "TXT"]);
    assert!(first.summary.has_cover);
    let before_custom = custom_values(&cal.list(&dir));

    lib.update_book(
        1,
        &BookPatch {
            title: Some("Tëst — Ünïcode 日本語: a title with “quotes” & ampersand".into()),
            authors: Some(vec!["Zoë Ünal".into(), "Lastname, Firstname".into()]),
            series: Some("New Séries".into()),
            series_index: Some(3.0),
            tags: Some(vec!["Épique".into(), "new tag".into(), "Ünï".into()]),
            publisher: Some("Éditions Ünï".into()),
            languages: Some(vec!["fra".into(), "en".into()]),
            rating: Some(6),
            comments: Some("<p>Ünï\n<b>second</b> &amp; more</p>".into()),
            pubdate: Some("2001-02-03".into()),
            identifiers: Some(
                [
                    ("isbn", "9780306406157"),
                    ("doi", "10.1000/xyz"),
                    ("goodreads", "123"),
                ]
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .into(),
            ),
            ..Default::default()
        },
    )
    .unwrap();
    expect(
        &cal,
        &lib,
        1,
        json!({
            "title": "Tëst — Ünïcode 日本語: a title with “quotes” & ampersand",
            "authors": "Zoë Ünal & Lastname, Firstname",
            "series": "New Séries",
            "series_index": 3.0,
            "tags": ["Épique", "new tag", "Ünï"],
            "publisher": "Éditions Ünï",
            "languages": ["fra", "eng"],
            "rating": 6,
            "comments": "<p>Ünï\n<b>second</b> &amp; more</p>",
            "pubdate": "2001-02-03T00:00:00+00:00",
            "identifiers": {"isbn": "9780306406157", "doi": "10.1000/xyz", "goodreads": "123"},
        }),
    );
    lib.update_book(
        3,
        &BookPatch {
            title: Some("Der Hund und die Katze".into()),
            series: Some(String::new()),
            tags: Some(vec![]),
            publisher: Some(String::new()),
            comments: Some(String::new()),
            rating: Some(0),
            pubdate: Some(String::new()),
            ..Default::default()
        },
    )
    .unwrap();
    lib.update_book(
        6,
        &BookPatch {
            title: Some("The Tale of Two Cities: Volume 1".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_agree("shelfmark edited metadata", &cal, &lib);

    let added = lib
        .add_book(
            &Metadata {
                title: Some("Æsop's Fäbles: ünïcode ß".into()),
                authors: vec!["Æsop".into(), "Jean de La Fontaine".into()],
                series: Some("New Séries".into()),
                tags: vec!["Fable".into(), "Épique".into()],
                publisher: Some("Fábulas".into()),
                languages: vec!["fra".into()],
                identifiers: [("isbn".to_string(), "9780141439501".to_string())].into(),
                rating: Some(10),
                comments: Some("<p>Fabeln</p>".into()),
                pubdate: Some("1668-03-31".into()),
                ..Default::default()
            },
            Some(&png(255)),
            &[inputs.epub.clone(), inputs.pdf.clone()],
        )
        .unwrap();
    assert_eq!(added, 7);
    lib.add_format(7, &inputs.txt).unwrap();
    lib.remove_format(1, "PDF").unwrap();
    lib.add_format(5, &inputs.epub).unwrap();
    lib.remove_format(6, "txt").unwrap();
    lib.set_cover(5, &png(255)).unwrap();
    lib.set_cover(1, &png(100)).unwrap();
    lib.remove_cover(4).unwrap();
    assert_agree("shelfmark added books, formats and covers", &cal, &lib);

    lib.bulk_update(
        &[1, 3, 6],
        &BulkPatch {
            authors: Some(vec!["Bulk Author".into(), "Ünï Äuthor".into()]),
            series: Some("Bulk Series".into()),
            series_start: Some(10.0),
            add_tags: vec!["bulk".into(), "Épique".into()],
            remove_tags: vec!["fantasy".into()],
            publisher: Some("Bulk Pub".into()),
            pubdate: Some("1999-12-31".into()),
            rating: Some(4),
            ..Default::default()
        },
    )
    .unwrap();
    lib.bulk_update(
        &[1, 6],
        &BulkPatch {
            languages: Some(vec!["eng".into(), "fra".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_agree("shelfmark bulk edited books", &cal, &lib);
    assert_shown(&cal, &lib);

    let deleted: BTreeMap<i64, _> = [2, 4]
        .into_iter()
        .map(|id| (id, shelfmark_fields(&lib, id)))
        .collect();
    lib.delete_books(&[2, 4]).unwrap();
    assert_agree("shelfmark deleted books", &cal, &lib);
    let trash = cal.inspect(&dir)["trash"].clone();
    let mut trashed: Vec<(i64, bool)> = trash
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["id"].as_i64().unwrap(),
                e["restorable"].as_bool().unwrap(),
            )
        })
        .collect();
    trashed.sort();
    assert_eq!(
        trashed,
        [(2, true), (4, true)],
        "calibre's trash after shelfmark deleted books"
    );
    assert_eq!(
        custom_column_leftovers(&dir),
        Vec::<String>::new(),
        "custom column data left behind by shelfmark's delete"
    );

    assert_eq!(
        cal.db(&dir, &["custom_columns", "--details"]),
        custom_columns,
        "custom columns after shelfmark edits"
    );
    let after_custom = custom_values(&cal.list(&dir));
    for (id, values) in &before_custom {
        if let Some(now) = after_custom.get(id) {
            assert_eq!(
                now, values,
                "custom column values of book {id} after shelfmark edits"
            );
        }
    }

    cal.debug(&dir, RESTORE_FROM_TRASH);
    for (id, before) in &deleted {
        let after = shelfmark_fields(&lib, *id);
        let mut problems = diff(
            &format!("restored book {id}"),
            ("deleted by shelfmark", before),
            ("restored by calibre", &after),
        );
        problems.retain(|p| !p.contains(": last_modified:"));
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }
    assert_agree("calibre restored shelfmark's deleted books", &cal, &lib);

    cal.set(
        &dir,
        1,
        &[
            ("title", "Calibre renamed: Ünï"),
            ("authors", "Zoë Ünal & New Calibre Author"),
            ("author_sort", "Ünal, Zoë & Author, New Calibre"),
            ("tags", "x,y"),
            ("series", "Calibre Series"),
            ("series_index", "4"),
            ("rating", "3"),
            ("comments", "<p>from calibre</p>"),
            ("sort", "Calibre renamed: Ünï"),
            ("#cc_text", "Gamma"),
            ("#cc_int", "99"),
        ],
    );
    cal.set(
        &dir,
        7,
        &[
            ("authors", "Calibre Author"),
            ("author_sort", "Author, Calibre"),
            ("publisher", "Calibre Pub"),
        ],
    );
    cal.add(
        &dir,
        &[
            "-t",
            "Added by calibre again",
            "-a",
            "Calibre Person",
            "-c",
            s(&inputs.cover),
            s(&inputs.epub),
        ],
    );
    cal.db(&dir, &["add_format", "6", s(&inputs.pdf)]);
    cal.db(&dir, &["remove_format", "5", "EPUB"]);
    cal.db(&dir, &["remove", "3"]);
    assert_agree("calibre edited the library again", &cal, &lib);

    lib.update_book(
        8,
        &BookPatch {
            title: Some("Renamed by shelfmark".into()),
            ..Default::default()
        },
    )
    .unwrap();
    lib.add_format(8, &inputs.pdf).unwrap();
    assert_agree("shelfmark edited a book calibre had added", &cal, &lib);
    assert_shown(&cal, &lib);
}

#[test]
#[ignore = "known gap: shelfmark's trash entries carry no custom column values, so calibre cannot restore them"]
fn calibre_restores_custom_column_values_of_shelfmark_deleted_books() {
    let Some(cal) = Calibre::find() else {
        return;
    };
    let tmp = TempDir::new().unwrap();
    let inputs = Inputs::write(&tmp.path().join("in"));
    let dir = tmp.path().join("library");
    seed(&cal, &dir, &inputs);
    let before = custom_values(&cal.list(&dir));
    let lib = Library::open(&dir).unwrap();
    lib.delete_books(&[2, 4]).unwrap();
    cal.debug(&dir, RESTORE_FROM_TRASH);
    let after = custom_values(&cal.list(&dir));
    for id in [2, 4] {
        assert_eq!(after[&id], before[&id], "custom column values of book {id}");
    }
}

fn metadata_fields(m: &Metadata) -> Fields {
    let mut f = Fields::new();
    f.insert("title", format!("{:?}", m.title));
    f.insert("authors", format!("{:?}", m.authors));
    f.insert("series", format!("{:?}", m.series));
    f.insert(
        "series_index",
        format!("{:?}", m.series.as_ref().and(m.series_index)),
    );
    f.insert("tags", format!("{:?}", m.tags));
    f.insert("publisher", format!("{:?}", m.publisher));
    f.insert("languages", format!("{:?}", m.languages));
    f.insert("rating", m.rating.unwrap_or(0).to_string());
    f.insert("identifiers", format!("{:?}", m.identifiers));
    f.insert("comments", format!("{:?}", m.comments));
    f.insert(
        "pubdate",
        format!(
            "{:?}",
            m.pubdate.as_deref().map(|d| d.get(..10).unwrap_or(d))
        ),
    );
    f
}

fn shown_fields(shown: &BTreeMap<String, String>) -> Fields {
    let get = |k: &str| shown.get(k).cloned();
    let list = |k: &str, sep: &str| -> Vec<String> {
        get(k)
            .map(|v| v.split(sep).map(str::to_string).collect())
            .unwrap_or_default()
    };
    let authors: Vec<String> = get("Author(s)")
        .map(|v| {
            let names = v.rsplit_once(" [").map_or(v.as_str(), |(n, _)| n);
            names.split(" & ").map(str::to_string).collect()
        })
        .unwrap_or_default();
    let (series, index) = match get("Series") {
        Some(v) => match v.rsplit_once(" #") {
            Some((n, i)) => (Some(n.to_string()), i.parse::<f64>().ok()),
            None => (Some(v), None),
        },
        None => (None, None),
    };
    let identifiers: BTreeMap<String, String> = list("Identifiers", ", ")
        .iter()
        .filter_map(|p| p.split_once(':'))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let mut f = Fields::new();
    f.insert("title", format!("{:?}", get("Title")));
    f.insert("authors", format!("{authors:?}"));
    f.insert("series", format!("{series:?}"));
    f.insert("series_index", format!("{index:?}"));
    f.insert("tags", format!("{:?}", list("Tags", ", ")));
    f.insert("publisher", format!("{:?}", get("Publisher")));
    f.insert("languages", format!("{:?}", list("Languages", ", ")));
    f.insert(
        "rating",
        (get("Rating")
            .and_then(|r| r.parse::<u8>().ok())
            .unwrap_or(0)
            * 2)
        .to_string(),
    );
    f.insert("identifiers", format!("{identifiers:?}"));
    f.insert("comments", format!("{:?}", get("Comments")));
    f.insert(
        "pubdate",
        format!("{:?}", get("Published").map(|d| d[..10].to_string())),
    );
    f
}

fn ebook_meta_args(m: &Metadata) -> Vec<String> {
    let mut a = Vec::new();
    let mut push = |flag: &str, value: String| a.extend([flag.to_string(), value]);
    push("--title", m.title.clone().unwrap());
    push("--authors", m.authors.join(" & "));
    push("--series", m.series.clone().unwrap());
    push("--index", m.series_index.unwrap().to_string());
    push("--tags", m.tags.join(","));
    push("--publisher", m.publisher.clone().unwrap());
    push("--language", m.languages[0].clone());
    push("--rating", (m.rating.unwrap() / 2).to_string());
    for (k, v) in &m.identifiers {
        push("--identifier", format!("{k}:{v}"));
    }
    push("--comments", m.comments.clone().unwrap());
    push("--date", m.pubdate.clone().unwrap());
    a
}

fn embedded() -> Metadata {
    Metadata {
        title: Some("Zażółć gęślą jaźń: Ünïcode — Œuvre".into()),
        authors: vec!["Lastname, Firstname".into(), "Другой Автор".into()],
        series: Some("Sérié №1".into()),
        series_index: Some(2.5),
        tags: vec!["Fantasy".into(), "Épique".into()],
        publisher: Some("Pub & Sons".into()),
        languages: vec!["fra".into()],
        identifiers: [("isbn", "9783161484100"), ("doi", "10.1000/xyz")]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into(),
        rating: Some(8),
        comments: Some("<p>Ünï <b>bold</b> &amp; more</p>".into()),
        pubdate: Some("2001-02-03".into()),
        ..Default::default()
    }
}

#[test]
fn embedded_epub_and_pdf_metadata_is_read_the_same_by_calibre_and_shelfmark() {
    let Some(cal) = Calibre::find() else {
        return;
    };
    let tmp = TempDir::new().unwrap();
    let inputs = Inputs::write(&tmp.path().join("in"));
    let work = tmp.path().join("work");
    let expected = embedded();
    let want = metadata_fields(&expected);

    let by_calibre = write_file(&work, "by-calibre.epub", &epub("Placeholder", "Nobody"));
    let mut args: Vec<String> = vec![s(&by_calibre).into()];
    args.extend(ebook_meta_args(&expected));
    args.extend(["--cover".into(), s(&inputs.cover).into()]);
    cal.run(
        "ebook-meta",
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    let read = shelfmark_formats::read_metadata(&by_calibre).unwrap();
    let mut problems = diff(
        "epub written by ebook-meta",
        ("shelfmark read", &metadata_fields(&read)),
        ("calibre wrote", &want),
    );
    problems.extend(diff(
        "epub written by ebook-meta",
        ("shelfmark read", &metadata_fields(&read)),
        (
            "ebook-meta read",
            &shown_fields(&cal.ebook_meta(&by_calibre)),
        ),
    ));
    let pdf_by_calibre = write_file(&work, "by-calibre.pdf", &pdf());
    let mut args: Vec<String> = vec![s(&pdf_by_calibre).into()];
    args.extend(ebook_meta_args(&expected));
    cal.run(
        "ebook-meta",
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    problems.extend(diff(
        "pdf written by ebook-meta",
        (
            "shelfmark read",
            &metadata_fields(&shelfmark_formats::read_metadata(&pdf_by_calibre).unwrap()),
        ),
        ("calibre wrote", &want),
    ));
    let cover = shelfmark_formats::read_cover(&by_calibre).unwrap();
    match cover.as_deref().map(shelfmark_library::decode_image) {
        Some(Ok(img)) => {
            if (img.width(), img.height()) != (12, 8) {
                problems.push(format!(
                    "epub written by ebook-meta: cover is {}x{}, not the 12x8 that was set",
                    img.width(),
                    img.height()
                ));
            }
        }
        _ => problems.push("epub written by ebook-meta: shelfmark finds no cover".into()),
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));

    let by_shelfmark = write_file(&work, "by-shelfmark.epub", &epub("Placeholder", "Nobody"));
    let cover_bytes = std::fs::read(&inputs.cover).unwrap();
    let written =
        shelfmark_formats::write_metadata(&by_shelfmark, &expected, Some(&cover_bytes)).unwrap();
    assert!(written, "shelfmark did not write the epub");
    let mut problems = diff(
        "epub written by shelfmark",
        (
            "ebook-meta read",
            &shown_fields(&cal.ebook_meta(&by_shelfmark)),
        ),
        ("shelfmark wrote", &want),
    );
    let cover_out = work.join("cover-out.jpg");
    cal.run(
        "ebook-meta",
        &[s(&by_shelfmark), "--get-cover", s(&cover_out)],
    );
    match std::fs::read(&cover_out).map(|b| shelfmark_library::decode_image(&b)) {
        Ok(Ok(img)) if (img.width(), img.height()) == (12, 8) => {}
        other => problems.push(format!(
            "epub written by shelfmark: ebook-meta finds no 12x8 cover ({})",
            if other.is_ok() {
                "other size"
            } else {
                "unreadable"
            }
        )),
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));

    let pdf_path = write_file(&work, "by-shelfmark.pdf", &pdf());
    assert!(shelfmark_formats::write_metadata(&pdf_path, &expected, None).unwrap());
    let problems = diff(
        "pdf written by shelfmark",
        ("ebook-meta read", &shown_fields(&cal.ebook_meta(&pdf_path))),
        ("shelfmark wrote", &want),
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let dir = tmp.path().join("library");
    cal.create_library(&dir);
    let id = cal.add(&dir, &[s(&by_shelfmark)]);
    let imported = &cal.list(&dir)[&id];
    let strings = |k: &str| -> Vec<String> {
        imported[k]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let text = |k: &str| imported[k].as_str().map(str::to_string);
    let seen = Metadata {
        title: text("title"),
        authors: text("authors")
            .map(|a| a.split(" & ").map(str::to_string).collect())
            .unwrap_or_default(),
        series: text("series"),
        series_index: imported["series_index"].as_f64(),
        tags: strings("tags"),
        publisher: text("publisher"),
        languages: strings("languages"),
        identifiers: imported["identifiers"]
            .as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
                    .collect()
            })
            .unwrap_or_default(),
        rating: imported["rating"].as_u64().map(|r| r as u8),
        comments: text("comments"),
        pubdate: text("pubdate"),
        ..Default::default()
    };
    let problems = diff(
        "calibredb add of the epub written by shelfmark",
        ("calibre imported", &metadata_fields(&seen)),
        ("shelfmark wrote", &want),
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn schema(dir: &Path) -> BTreeMap<String, String> {
    let conn = rusqlite::Connection::open_with_flags(
        dir.join("metadata.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let mut out = BTreeMap::new();
    for pragma in ["user_version", "application_id"] {
        let v: i64 = conn
            .query_row(&format!("PRAGMA {pragma}"), [], |r| r.get(0))
            .unwrap();
        out.insert(format!("PRAGMA {pragma}"), v.to_string());
    }
    let mut stmt = conn
        .prepare(
            "SELECT type, name, tbl_name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .unwrap();
    for row in rows {
        let (kind, name, table, sql) = row.unwrap();
        let sql = sql
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        out.insert(format!("{kind} {name}"), format!("on {table}: {sql}"));
    }
    out
}

fn schema_diff(
    what: &str,
    a: (&str, &BTreeMap<String, String>),
    b: (&str, &BTreeMap<String, String>),
) -> Vec<String> {
    let keys: std::collections::BTreeSet<_> = a.1.keys().chain(b.1.keys()).collect();
    keys.into_iter()
        .filter(|k| a.1.get(*k) != b.1.get(*k))
        .map(|k| {
            format!(
                "{what}: {k}: {}={} {}={}",
                a.0,
                a.1.get(k).map_or("missing", |s| s.as_str()),
                b.0,
                b.1.get(k).map_or("missing", |s| s.as_str())
            )
        })
        .collect()
}

#[test]
fn a_library_created_by_shelfmark_has_calibres_schema_and_opens_in_calibre() {
    let Some(cal) = Calibre::find() else {
        return;
    };
    let tmp = TempDir::new().unwrap();
    let inputs = Inputs::write(&tmp.path().join("in"));
    let by_calibre = tmp.path().join("by-calibre");
    cal.create_library(&by_calibre);
    let dir = tmp.path().join("by-shelfmark");
    let lib = Library::create(&dir).unwrap();
    let problems = schema_diff(
        "fresh library",
        ("calibre", &schema(&by_calibre)),
        ("shelfmark", &schema(&dir)),
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));

    lib.add_book(
        &embedded(),
        Some(&png(255)),
        &[inputs.epub.clone(), inputs.pdf.clone()],
    )
    .unwrap();
    lib.add_book(
        &common::meta("Second", &["Au Thor"]),
        None,
        &[inputs.txt.clone()],
    )
    .unwrap();
    write_file(
        &dir.join("Audiobooks/Some Author/Some Title"),
        "book.m4b",
        b"audio",
    );
    write_file(&dir, "shelfmark.db", b"");
    assert_agree("shelfmark created the library", &cal, &lib);

    let before = schema(&dir);
    cal.set(&dir, 1, &[("title", "Edited by calibre"), ("tags", "a,b")]);
    cal.add(
        &dir,
        &[
            "-t",
            "Added by calibre",
            "-a",
            "Calibre Person",
            s(&inputs.epub),
        ],
    );
    cal.db(&dir, &["add_format", "2", s(&inputs.pdf)]);
    cal.db(&dir, &["remove", "2"]);
    let problems = schema_diff(
        "after calibre edited the library",
        ("shelfmark created", &before),
        ("calibre changed", &schema(&dir)),
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));

    cal.db(&dir, &["add_custom_column", "cc_text", "CC Text", "text"]);
    cal.set(&dir, 1, &[("#cc_text", "value")]);
    lib.update_book(
        1,
        &BookPatch {
            title: Some("Edited by shelfmark".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_agree("calibre added a custom column", &cal, &lib);
    let conn = rusqlite::Connection::open(dir.join("metadata.db")).unwrap();
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
}

#[test]
#[ignore = "known gap: shelfmark transliterates some Cyrillic, Greek and Han characters differently from calibre, so their folder and file names differ"]
fn shelfmark_names_folders_and_files_like_calibre_for_other_scripts() {
    let Some(cal) = Calibre::find() else {
        return;
    };
    let tmp = TempDir::new().unwrap();
    let inputs = Inputs::write(&tmp.path().join("in"));
    let lib = Library::create(&tmp.path().join("library")).unwrap();
    for (title, author) in [
        ("Война и мир", "Лев Толстой"),
        ("Οδύσσεια", "Όμηρος"),
        ("红楼梦", "曹雪芹"),
    ] {
        lib.add_book(&common::meta(title, &[author]), None, &[inputs.txt.clone()])
            .unwrap();
    }
    assert_agree("shelfmark added books in other scripts", &cal, &lib);
}

#[test]
fn calibre_keeps_working_with_folders_and_files_named_by_a_template() {
    let Some(cal) = Calibre::find() else {
        return;
    };
    let tmp = TempDir::new().unwrap();
    let inputs = Inputs::write(&tmp.path().join("in"));
    let dir = tmp.path().join("library");
    seed(&cal, &dir, &inputs);
    let lib = Library::open(&dir).unwrap();
    let source = "{author_sort}/{series} {series_index:00} - {title} ({id})/{title} ({year})";
    lib.set_template(Some(Template::parse(source, NameKind::Ebooks).unwrap()));
    let renamed = lib
        .rename_books(false, &AtomicBool::new(false), &|_, _, _| {})
        .unwrap();
    assert!(!renamed.renames.is_empty());
    assert!(
        renamed.renames.iter().all(|r| r.problem.is_none()),
        "{renamed:?}"
    );

    let same_files = |step: &str| {
        let inspected = cal.inspect(&dir);
        for book in lib.list_books(&ListQuery::default()).unwrap() {
            for format in &book.formats {
                let theirs = inspected["books"][book.id.to_string()]["files"][format]
                    .as_str()
                    .unwrap_or_default();
                let mine = lib.format_path(book.id, format).unwrap();
                assert_eq!(Path::new(theirs), mine, "{step}: book {}", book.id);
            }
        }
        let problems: Vec<_> = cal
            .check_library(&dir)
            .into_iter()
            .filter(|row| {
                let top = row[2].split('/').next().unwrap_or_default();
                !calibre::DOCUMENTED_EXTRAS.contains(&top)
            })
            .collect();
        assert!(problems.is_empty(), "{step}: {problems:?}");
    };
    same_files("renaming by template");

    cal.set(&dir, 1, &[("title", "Renamed in calibre")]);
    same_files("calibre changed a title");
    let back = lib
        .rename_books(false, &AtomicBool::new(false), &|_, _, _| {})
        .unwrap();
    assert_eq!(back.renames.len(), 1);
    same_files("renaming that book again");

    lib.set_template(None);
    lib.rename_books(false, &AtomicBool::new(false), &|_, _, _| {})
        .unwrap();
    same_files("going back to calibre's names");
}
