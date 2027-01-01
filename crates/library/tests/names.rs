mod common;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use common::*;
use shelfmark_library::{Library, Renames};
use shelfmark_model::naming::{NameKind, Template};
use shelfmark_model::*;
use tempfile::TempDir;

const SERIES_FIRST: &str =
    "{author}/{series} {series_index:00} - {title} ({id})/{title} ({year}) - {author}";

fn template(source: &str) -> Option<Template> {
    Some(Template::parse(source, NameKind::Ebooks).unwrap())
}

fn rename(lib: &Library, check: bool) -> Renames {
    lib.rename_books(check, &AtomicBool::new(false), &|_, _, _| {})
        .unwrap()
}

fn add(tmp: &TempDir, lib: &Library, meta: &Metadata) -> i64 {
    let file = write_file(&tmp.path().join("src"), "in.epub", b"epub");
    lib.add_book(meta, Some(&png(255)), &[file]).unwrap()
}

fn files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(d).unwrap().flatten() {
            if entry.path().is_dir() {
                stack.push(entry.path());
            } else {
                let rel = entry.path().strip_prefix(dir).unwrap().to_path_buf();
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.retain(|f| !f.starts_with("metadata.db"));
    out.sort();
    out
}

fn dune() -> Metadata {
    Metadata {
        series: Some("Dune".into()),
        series_index: Some(2.0),
        pubdate: Some("1969-10-15".into()),
        ..meta("Dune: Messiah", &["Frank Herbert"])
    }
}

#[test]
fn existing_books_are_renamed_after_a_check_and_back() {
    let (tmp, lib) = new_library();
    add(&tmp, &lib, &dune());
    add(&tmp, &lib, &meta("Emma", &["Jane Austen"]));
    let before = files(lib.dir());
    assert_eq!(before[1], "Frank Herbert/Dune_ Messiah (1)/cover.jpg");

    lib.set_template(template(SERIES_FIRST));
    let plan = rename(&lib, true);
    assert_eq!((plan.total, plan.renames.len()), (2, 1));
    assert_eq!(
        plan.renames[0].from,
        "Frank Herbert/Dune_ Messiah (1)/Dune_ Messiah - Frank Herbert.epub"
    );
    assert_eq!(
        plan.renames[0].to,
        "Frank Herbert/Dune 02 - Dune - Messiah (1)/Dune - Messiah (1969) - Frank Herbert.epub"
    );
    assert_eq!(files(lib.dir()), before, "a check does not touch the files");

    let done = rename(&lib, false);
    assert_eq!(done, plan);
    assert_eq!(
        files(lib.dir()),
        [
            "Frank Herbert/Dune 02 - Dune - Messiah (1)/Dune - Messiah (1969) - Frank Herbert.epub",
            "Frank Herbert/Dune 02 - Dune - Messiah (1)/cover.jpg",
            "Jane Austen/Emma (2)/Emma - Jane Austen.epub",
            "Jane Austen/Emma (2)/cover.jpg",
        ]
    );
    assert!(lib.format_path(1, "EPUB").unwrap().is_file());
    assert!(lib.cover_path(1).unwrap().is_some());
    assert_eq!(rename(&lib, true).renames, []);

    lib.set_template(None);
    assert_eq!(rename(&lib, false).renames.len(), 1);
    assert_eq!(files(lib.dir()), before);
}

#[test]
fn new_and_edited_books_follow_the_template_by_themselves() {
    let (tmp, lib) = new_library();
    lib.set_template(template(SERIES_FIRST));
    let id = add(&tmp, &lib, &meta("Emma", &["Jane Austen"]));
    assert_eq!(
        files(lib.dir())[0],
        "Jane Austen/Emma (1)/Emma - Jane Austen.epub"
    );

    lib.update_book(
        id,
        &BookPatch {
            series: Some("Novels".into()),
            series_index: Some(4.5),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        files(lib.dir())[0],
        "Jane Austen/Novels 04.5 - Emma (1)/Emma - Jane Austen.epub"
    );

    lib.bulk_update(
        &[id],
        &BulkPatch {
            pubdate: Some("1815-12-23".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        files(lib.dir())[0],
        "Jane Austen/Novels 04.5 - Emma (1)/Emma (1815) - Jane Austen.epub"
    );

    let pdf = write_file(&tmp.path().join("src"), "in.pdf", b"pdf");
    lib.add_format(id, &pdf).unwrap();
    assert!(
        files(lib.dir()).contains(
            &"Jane Austen/Novels 04.5 - Emma (1)/Emma (1815) - Jane Austen.pdf".to_string()
        )
    );
    assert_eq!(rename(&lib, true).renames, []);
}

#[test]
fn names_are_plain_ascii_like_calibres() {
    let (tmp, lib) = new_library();
    lib.set_template(template("{author_sort}/{title_sort} ({id})/{title}"));
    add(&tmp, &lib, &meta("The Größe ½", &["Jörg Müller Jr."]));
    assert_eq!(
        files(lib.dir())[0],
        "Muller, Jorg Jr/Grosse 1-2, The (1)/The Grosse 1-2.epub"
    );
}

#[test]
fn a_book_without_its_folder_is_reported_and_left_alone() {
    let (tmp, lib) = new_library();
    add(&tmp, &lib, &dune());
    add(&tmp, &lib, &dune());
    std::fs::remove_dir_all(lib.book_dir(1).unwrap()).unwrap();
    let path = lib.get_book(1).unwrap().path;
    lib.set_template(template(SERIES_FIRST));
    let done = rename(&lib, false);
    assert!(
        done.renames[0]
            .problem
            .as_ref()
            .unwrap()
            .contains("missing")
    );
    assert_eq!(done.renames[1].problem, None);
    assert_eq!(lib.get_book(1).unwrap().path, path);
}

#[test]
fn a_folder_that_is_in_the_way_stops_only_that_book() {
    let (tmp, lib) = new_library();
    add(&tmp, &lib, &dune());
    add(&tmp, &lib, &dune());
    lib.set_template(template(SERIES_FIRST));
    let taken = lib.dir().join("Frank Herbert/Dune 02 - Dune - Messiah (1)");
    write_file(&taken, "mine.txt", b"keep");
    let done = rename(&lib, false);
    assert!(done.renames[0].problem.is_some());
    assert_eq!(done.renames[1].problem, None);
    assert_eq!(std::fs::read(taken.join("mine.txt")).unwrap(), b"keep");
    assert!(lib.format_path(1, "EPUB").unwrap().is_file());
    assert!(lib.format_path(2, "EPUB").unwrap().is_file());
}

#[test]
fn samples_show_different_kinds_of_books() {
    let (tmp, lib) = new_library();
    let t = template(SERIES_FIRST);
    assert!(lib.name_samples(t.as_ref(), 4).unwrap().is_empty());
    for n in 0..6 {
        add(&tmp, &lib, &meta(&format!("Alone {n}"), &["Ann"]));
    }
    add(&tmp, &lib, &meta("Together", &["Ann", "Bob"]));
    add(&tmp, &lib, &dune());
    add(&tmp, &lib, &meta("Last", &["Ann"]));
    let shown: Vec<String> = lib
        .name_samples(t.as_ref(), 4)
        .unwrap()
        .into_iter()
        .map(|r| r.title)
        .collect();
    assert_eq!(shown, ["Dune: Messiah", "Last", "Together", "Alone 5"]);
}
