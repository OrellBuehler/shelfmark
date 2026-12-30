use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{Value, json};
use shelfmark_model::{BookPatch, Metadata};
use tempfile::TempDir;

use super::*;

const ALICE: &str = "Alice's Adventures in Wonderland.epub";

fn sample(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mobile/sample");
    root.join(name)
}

fn shelf() -> (TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::load(&dir.path().join("config"), &dir.path().join("cache"));
    state.open(&dir.path().join("library"), true).unwrap();
    (dir, state)
}

fn add(state: &AppState, title: &str, file: &str) -> BookId {
    let about = Metadata {
        title: Some(title.into()),
        ..Metadata::default()
    };
    let open = state.current().unwrap();
    open.library.add_book(&about, None, &[sample(file)]).unwrap()
}

fn read_all(state: &AppState) {
    refresh(state);
    let open = state.current().unwrap();
    while open.passages.reading.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn find(state: &AppState, query: &str) -> Value {
    serde_json::to_value(search_inside(state, query.into(), None).unwrap()).unwrap()
}

#[test]
fn a_sentence_is_found_and_opened_in_the_book_it_is_in() {
    let (_dir, state) = shelf();
    let alice = add(&state, "Alice", ALICE);
    let walks = add(&state, "Walks", "Harbour Walks.pdf");
    add(&state, "Cat", "The Lighthouse Cat.cbz");
    read_all(&state);

    let found = find(&state, "oh dear I shall be late");
    assert_eq!((&found["left"], &found["unread"]), (&json!(0), &json!(1)));
    let first = &found["books"][0];
    let hit = &first["passages"][0];
    assert_eq!((&first["book"]["id"], &first["format"]), (&json!(alice), &json!("EPUB")));
    assert_eq!(hit["text"], "Oh dear! I shall be late");
    assert_eq!(hit["locator"]["type"], "application/xhtml+xml");
    let at = serde_json::from_value(hit["locator"].clone()).unwrap();
    let cfi = passage_cfi(&state, alice, "EPUB".into(), at).unwrap().unwrap();
    let path = state.current().unwrap().library.format_path(alice, "EPUB").unwrap();
    let spot = Places::open(&path).unwrap().find_cfi(&cfi).unwrap();
    assert!(spot.after.starts_with("Oh dear! I shall be late"), "{spot:?}");
    assert_eq!(spot.progression, hit["locator"]["locations"]["progression"]);

    let found = find(&state, "fish market");
    let first = &found["books"][0];
    let page = &first["passages"][0];
    assert_eq!((&first["book"]["id"], &first["format"]), (&json!(walks), &json!("PDF")));
    assert_eq!(found["books"].as_array().unwrap().len(), 1);
    assert!(first["passages"].as_array().unwrap().len() > 1);
    let number: i64 = page["locator"]["href"].as_str().unwrap().parse().unwrap();
    let at = serde_json::from_value(page["locator"].clone()).unwrap();
    let cfi = passage_cfi(&state, walks, "pdf".into(), at).unwrap();
    assert_eq!(cfi, Some(sync::page_cfi(number)));
}

#[test]
fn the_index_follows_the_library() {
    let (_dir, state) = shelf();
    let alice = add(&state, "Alice", ALICE);
    read_all(&state);
    let open = state.current().unwrap();
    let index = open.passages.index.as_ref().unwrap();
    let before = index.source(alice).unwrap().unwrap();
    index.put(alice, &before, &[]).unwrap();

    let patch = BookPatch {
        title: Some("Wonderland".into()),
        ..BookPatch::default()
    };
    std::thread::sleep(Duration::from_millis(1100));
    open.library.update_book(alice, &patch).unwrap();
    read_all(&state);
    let after = index.source(alice).unwrap().unwrap();
    assert_ne!(after.modified, before.modified);
    assert_eq!(find(&state, "white rabbit")["books"], json!([]));

    std::fs::copy(sample(ALICE), open.library.format_path(alice, "EPUB").unwrap()).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    open.library.update_book(alice, &patch_back()).unwrap();
    read_all(&state);
    assert_eq!(find(&state, "white rabbit")["books"][0]["book"]["title"], "Alice");

    open.library.delete_books(&[alice]).unwrap();
    assert_eq!(find(&state, "white rabbit")["books"], json!([]));
    read_all(&state);
    assert!(index.books().unwrap().is_empty());
}

fn patch_back() -> BookPatch {
    BookPatch {
        title: Some("Alice".into()),
        ..BookPatch::default()
    }
}

#[test]
fn a_book_that_cannot_be_read_does_not_stop_the_others() {
    let (dir, state) = shelf();
    let broken = dir.path().join("broken.epub");
    std::fs::write(&broken, "not a book").unwrap();
    let open = state.current().unwrap();
    let about = Metadata {
        title: Some("Broken".into()),
        ..Metadata::default()
    };
    add(&state, "Alice", ALICE);
    open.library.add_book(&about, None, &[broken]).unwrap();
    let gone = add(&state, "Gone", ALICE);
    std::fs::remove_file(open.library.format_path(gone, "EPUB").unwrap()).unwrap();
    read_all(&state);
    let found = find(&state, "white rabbit");
    assert_eq!(found["books"][0]["book"]["title"], "Alice");
    assert_eq!((&found["left"], &found["unread"]), (&json!(0), &json!(2)));
}

#[test]
fn each_library_has_its_own_index_until_it_is_forgotten() {
    let (dir, state) = shelf();
    add(&state, "Alice", ALICE);
    read_all(&state);
    let texts = dir.path().join("cache").join("text");
    let count = || {
        let files = std::fs::read_dir(&texts).unwrap().flatten();
        files.filter(|f| f.path().extension().is_some_and(|end| end == "db")).count()
    };
    state.open(&dir.path().join("other"), true).unwrap();
    read_all(&state);
    assert_eq!(find(&state, "white rabbit")["books"], json!([]));
    assert_eq!(count(), 2);
    sweep(&texts, &[state.recent()[0].path.clone()]);
    assert_eq!(count(), 1);
}
