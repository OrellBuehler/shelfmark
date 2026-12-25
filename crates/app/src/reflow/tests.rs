use std::io::{BufRead, BufReader, Read};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use shelfmark_model::Metadata;
use tempfile::TempDir;

use super::*;

const LIVE: &str = "SHELFMARK_TEST_CONVERTER";

const PAGES: [&[(u32, u32, &str)]; 2] = [
    &[
        (24, 700, "The Lighthouse"),
        (
            14,
            640,
            "The keeper climbed the stairs every evening and light-",
        ),
        (14, 620, "ed the lamp before the first ship came into view."),
        (12, 60, "107"),
    ],
    &[
        (
            14,
            700,
            "On clear nights nobody needed him, and he knew it.",
        ),
        (
            14,
            640,
            "Above the door he had painted ) Tj /B 14 Tf (Never leave the lamp) Tj /F 14 Tf ( in white letters.",
        ),
        (12, 60, "108"),
    ],
];

const UNREADABLE: &str =
    "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /X def /CMapType 2 def
1 begincodespacerange <00> <FF> endcodespacerange
1 beginbfrange <41> <7A> <E000> endbfrange
endcmap end end";

fn pdf() -> Vec<u8> {
    let font = |rest: &str| format!("<</Type/Font/Subtype/Type1/BaseFont/{rest}>>");
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[8 0 R 10 0 R]/Count 2>>".to_string(),
        font("Helvetica"),
        font("Helvetica-Bold"),
        font("Helvetica/ToUnicode 7 0 R"),
        font("Helvetica-Bold/ToUnicode 7 0 R"),
        format!(
            "<</Length {}>>\nstream\n{UNREADABLE}\nendstream",
            UNREADABLE.len()
        ),
    ];
    for (page, fonts) in PAGES.iter().zip(["/F 3 0 R/B 4 0 R", "/F 5 0 R/B 6 0 R"]) {
        let mut text: String = page
            .iter()
            .map(|(size, y, text)| {
                let x = if *y < 100 { 300 } else { 90 };
                format!("BT /F {size} Tf {x} {y} Td ({text}) Tj ET\n")
            })
            .collect();
        if objects.len() > 8 {
            for at in 0..600 {
                let (x, y) = (90 + at % 30 * 10, 300 + at / 30 * 10);
                let shade = at * 37 % 19 * 5;
                text += &format!("0.{shade:02} 0.4 0.7 rg {x} {y} 10 10 re f\n");
            }
        }
        let contents = objects.len() + 2;
        objects.push(format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents {contents} 0 R/Resources<</Font<<{fonts}>>>>>>"
        ));
        objects.push(format!(
            "<</Length {}>>\nstream\n{text}endstream",
            text.len()
        ));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{object}\nendobj\n", index + 1);
    }
    let xref = out.len();
    let size = objects.len() + 1;
    out += &format!("xref\n0 {size}\n0000000000 65535 f \n");
    for offset in offsets {
        out += &format!("{offset:010} 00000 n \n");
    }
    out += &format!("trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n");
    out.into_bytes()
}

fn library(files: &[(&str, &[u8])]) -> (TempDir, Arc<AppState>, BookId) {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::load(&dir.path().join("config"), &dir.path().join("cache"));
    state.open(&dir.path().join("library"), true).unwrap();
    let paths: Vec<PathBuf> = files
        .iter()
        .map(|(name, data)| {
            let path = dir.path().join(name);
            std::fs::write(&path, data).unwrap();
            path
        })
        .collect();
    let meta = Metadata {
        title: Some("The Lighthouse".into()),
        authors: vec!["Ada Keeper".into()],
        languages: vec!["eng".into()],
        ..Metadata::default()
    };
    let id = state
        .current()
        .unwrap()
        .library
        .add_book(&meta, None, &paths)
        .unwrap();
    (dir, Arc::new(state), id)
}

fn convert(state: &Arc<AppState>, id: BookId, replace: bool, stop_at: &str) -> (Vec<Value>, Value) {
    let job = pdf_to_epub(state, id, replace).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let events = Arc::new(Mutex::new(Vec::new()));
    let (stop, seen, stop_at) = (cancel.clone(), events.clone(), stop_at.to_string());
    let reporter = Reporter::new(move |event| {
        let event = serde_json::to_value(&event).unwrap();
        if event["phase"] == stop_at.as_str() {
            stop.store(true, Ordering::Relaxed);
        }
        seen.lock().unwrap().push(event);
    });
    let end = match job(&reporter, &cancel) {
        End::Done(result) => json!({ "event": "done", "result": result }),
        End::Failed(message) => json!({ "event": "failed", "message": message }),
        End::Cancelled => json!({ "event": "cancelled" }),
    };
    (std::mem::take(&mut *events.lock().unwrap()), end)
}

fn text(epub: &Path) -> String {
    let mut zip = zip::ZipArchive::new(File::open(epub).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("OEBPS/part1.xhtml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn only_a_book_with_a_pdf_and_no_epub_is_converted_without_asking() {
    let (_dir, state, id) = library(&[("a.epub", b"x")]);
    assert_eq!(
        pdf_to_epub(&state, id, true).err(),
        Some("This book has no PDF".to_string())
    );
    let (_dir, state, id) = library(&[("a.epub", b"x"), ("a.pdf", b"x")]);
    assert_eq!(
        pdf_to_epub(&state, id, false).err(),
        Some(TWICE.to_string())
    );
    let job = pdf_to_epub(&state, id, true).unwrap();
    assert_eq!(pdf_to_epub(&state, id, true).err(), Some(BUSY.to_string()));
    drop(job);
    assert!(pdf_to_epub(&state, id, true).is_ok());
}

fn serve(
    answers: Vec<(&'static str, &'static [u8])>,
) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/model", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        answers
            .into_iter()
            .map(|(head, body)| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = String::new();
                for line in BufReader::new(&stream).lines().map(Result::unwrap) {
                    if line.is_empty() {
                        break;
                    }
                    request += &format!("{}\n", line.to_lowercase());
                }
                write!(stream, "HTTP/1.1 {head}\r\nConnection: close\r\n\r\n").unwrap();
                stream.write_all(body).unwrap();
                request
            })
            .collect()
    });
    (url, server)
}

fn fetched(answers: Vec<(&'static str, &'static [u8])>, part: &Path) -> (R<()>, Vec<String>) {
    let (url, server) = serve(answers);
    let client = Client::builder().no_proxy().build().unwrap();
    let pauses = [Some(Duration::ZERO), Some(Duration::ZERO), None];
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(fetch(&client, (&url, 10), part, &pauses, &|_| {}));
    (result, server.join().unwrap())
}

#[test]
fn a_download_waits_and_continues_where_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("part");
    let (result, requests) = fetched(
        vec![
            ("429 Too Many Requests", b""),
            ("200 OK\r\nContent-Length: 10", b"01234"),
            ("206 Partial Content\r\nContent-Length: 5", b"56789"),
        ],
        &part,
    );
    assert_eq!(result, Ok(()));
    assert_eq!(std::fs::read(&part).unwrap(), b"0123456789");
    assert!(!requests[1].contains("range:"));
    assert!(requests[2].contains("range: bytes=5-"));

    std::fs::write(&part, b"old").unwrap();
    let (result, _) = fetched(vec![("200 OK\r\nContent-Length: 10", b"abcdefghij")], &part);
    assert_eq!(result, Ok(()));
    assert_eq!(std::fs::read(&part).unwrap(), b"abcdefghij");
}

#[test]
fn a_download_that_is_gone_is_not_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("part");
    let (result, requests) = fetched(vec![("404 Not Found", b"")], &part);
    assert!(result.unwrap_err().contains("404"));
    assert_eq!(requests.len(), 1);
    assert!(!part.exists());
}

#[test]
fn a_pdf_is_downloaded_for_read_and_added_as_an_epub() {
    if std::env::var_os(LIVE).is_none() {
        eprintln!("skipped: set {LIVE} to download the text recognition and run it");
        return;
    }
    let (_dir, state, id) = library(&[("book.pdf", &pdf())]);
    assert!(status(&state).supported);
    let size = status(&state).download_size;
    assert!(size > 180_000_000, "{size}");

    let (_, end) = convert(&state, id, false, "downloading");
    assert_eq!(end, json!({"event": "cancelled"}));
    assert_eq!(status(&state).download_size, size);

    let (events, end) = convert(&state, id, false, "");
    assert_eq!(end, json!({"event": "done", "result": {"bookId": id}}));
    assert!(events.iter().any(|e| e["phase"] == "downloading"));
    assert_eq!(status(&state).download_size, 0);

    let open = state.current().unwrap();
    let book = open.library.get_book(id).unwrap();
    assert_eq!(book.summary.formats, ["PDF", "EPUB"]);
    let epub = open.library.format_path(id, "EPUB").unwrap();
    let text = text(&epub);
    for part in [
        "The Lighthouse</h1>",
        "The keeper climbed the stairs every evening and lighted the lamp before the first ship came into view.</p>",
        "On clear nights nobody needed him, and he knew it.</p>",
        "Above the door he had painted <b>Never leave the lamp</b> in white letters.</p>",
        "<figure><img src=\"images/1.jpg\" alt=\"\"",
        "id=\"p107\"",
        "id=\"p108\"",
    ] {
        assert!(text.contains(part), "{part} is missing in {text}");
    }
    assert!(!text.contains(">107<"), "{text}");
    let meta = formats::read_metadata(&epub).unwrap();
    assert_eq!(meta.title.as_deref(), Some("The Lighthouse"));
    assert_eq!(meta.authors, ["Ada Keeper"]);
    assert!(formats::read_cover(&epub).unwrap().is_some());

    let found = serde_json::to_value(review(&state, id).unwrap()).unwrap();
    let blocks = found["blocks"].as_array().unwrap();
    let title = |block: &Value| block["shape"]["heading"] == 1;
    let title = blocks.iter().position(title).unwrap();
    let mut changed = blocks[title].clone();
    changed["text"] = json!([{ "text": ["The Harbour", {}] }]);
    let mut kept: Vec<Value> = (0..blocks.len()).map(|at| json!(at)).collect();
    kept[title] = changed;
    let changes = json!({ "version": found["version"], "blocks": kept, "done": [] });
    let save = || {
        save_review(
            &state,
            0,
            id,
            serde_json::from_value(changes.clone()).unwrap(),
        )
    };
    save().unwrap();
    assert!(self::text(&epub).contains("The Harbour</h1>"));
    assert!(save().unwrap_err().contains("changed"));
    assert_eq!(review_spots(&state, id).unwrap(), Some(0));
    let page = review_image(&state, id, "page", 1).unwrap().unwrap();
    assert!(page.starts_with(&[0xff, 0xd8]));
    let picture = review_image(&state, id, "picture", 0).unwrap().unwrap();
    assert!(picture.starts_with(&[0xff, 0xd8]));
    assert!(review_image(&state, id, "page", 2).unwrap().is_none());

    let (events, end) = convert(&state, id, true, "reading");
    assert_eq!(end, json!({"event": "cancelled"}));
    assert!(events.iter().all(|e| e["phase"] != "downloading"));
    assert!(epub.exists());
    let left = std::fs::read_dir(state.cache_dir.join("convert")).unwrap();
    assert_eq!(left.count(), 0);
}
