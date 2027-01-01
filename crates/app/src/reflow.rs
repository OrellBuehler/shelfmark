pub mod claude;
pub mod reread;
#[cfg(test)]
mod tests;
pub mod vision;

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use reqwest::header::RANGE;
use reqwest::{Client, Response, StatusCode};
use schemars::JsonSchema;
use serde::Serialize;
use shelfmark_audible::cancellable;
use shelfmark_formats as formats;
use shelfmark_formats::sources;
use shelfmark_library::Library;
use shelfmark_model::{Book, BookId};
use shelfmark_reflow::{
    Changes, Download, Engine, Error, Review, install, missing, supported, sweep,
};

use crate::audible_download::{Busy, block_on};
use crate::jobs::{End, Job, Reporter};
use crate::library::get_book;
use crate::net::describe;
use crate::state::{AppState, OpenLibrary};
use crate::{R, e, lock};

const CONNECT: Duration = Duration::from_secs(30);
const STALL: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(6 * 60 * 60);
const PAUSES: [Option<Duration>; 5] = [
    Some(Duration::from_secs(2)),
    Some(Duration::from_secs(5)),
    Some(Duration::from_secs(15)),
    Some(Duration::from_secs(30)),
    None,
];
const MEMORY: u64 = 2 << 30;
const BUSY: &str = "Another PDF is being converted";
const TWICE: &str = "This book already has an EPUB";
const NO_REVIEW: &str = "This EPUB was not made from the PDF, or it was edited in another program";

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConverterStatus {
    supported: bool,
    download_size: u64,
}

pub(crate) enum Stop {
    Cancelled,
    Failed(String),
}

impl From<String> for Stop {
    fn from(message: String) -> Self {
        Stop::Failed(message)
    }
}

impl From<Error> for Stop {
    fn from(err: Error) -> Self {
        match err {
            Error::Cancelled => Stop::Cancelled,
            err => Stop::Failed(err.to_string()),
        }
    }
}

pub(crate) fn models(state: &AppState) -> PathBuf {
    state.cache_dir.with_file_name("reflow")
}

pub fn status(state: &AppState) -> ConverterStatus {
    ConverterStatus {
        supported: supported(),
        download_size: missing(&models(state)).iter().map(|file| file.size).sum(),
    }
}

fn transient(err: &reqwest::Error) -> bool {
    match err.status() {
        Some(status) => status.as_u16() == 429 || status.is_server_error(),
        None => !err.is_builder(),
    }
}

async fn attempt(
    client: &Client,
    url: &str,
    part: &Path,
    progress: &dyn Fn(u64),
) -> R<Result<(), reqwest::Error>> {
    let have = std::fs::metadata(part).map_or(0, |found| found.len());
    let mut request = client.get(url);
    if have > 0 {
        request = request.header(RANGE, format!("bytes={have}-"));
    }
    let sent = request.send().await;
    let mut response = match sent.and_then(Response::error_for_status) {
        Ok(response) => response,
        Err(err) => return Ok(Err(err)),
    };
    let resumed = response.status() == StatusCode::PARTIAL_CONTENT;
    let mut out = File::options()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(part)
        .map_err(e)?;
    let mut done = if resumed { have } else { 0 };
    loop {
        progress(done);
        match response.chunk().await {
            Ok(Some(chunk)) => {
                out.write_all(&chunk).map_err(e)?;
                done += chunk.len() as u64;
            }
            Ok(None) => return Ok(Ok(())),
            Err(err) => return Ok(Err(err)),
        }
    }
}

async fn fetch(
    client: &Client,
    (url, size): (&str, u64),
    part: &Path,
    pauses: &[Option<Duration>],
    progress: &dyn Fn(u64),
) -> R<()> {
    for pause in pauses {
        if std::fs::metadata(part).is_ok_and(|found| found.len() >= size) {
            return Ok(());
        }
        match (attempt(client, url, part, progress).await?, pause) {
            (Ok(()), _) => {}
            (Err(err), Some(pause)) if transient(&err) => tokio::time::sleep(*pause).await,
            (Err(err), _) => return Err(describe(&err)),
        }
    }
    Ok(())
}

pub(crate) fn prepare(
    dir: &Path,
    files: &[&'static Download],
    what: &str,
    reporter: &Reporter,
    cancel: &AtomicBool,
) -> Result<(), Stop> {
    std::fs::create_dir_all(dir).map_err(e)?;
    let client = sources::client_builder()
        .timeout(PATIENCE)
        .connect_timeout(CONNECT)
        .read_timeout(STALL)
        .https_only(true)
        .build()
        .map_err(|err| describe(&err))?;
    let total = files.iter().map(|file| file.size).sum();
    let mut before = 0;
    for file in files {
        let part = dir.join(format!("{}.part", file.name));
        let progress = |done| reporter.progress("downloading", before + done, total, None);
        let source = (file.url, file.size);
        let fetched = fetch(&client, source, &part, &PAUSES, &progress);
        match block_on(cancellable(cancel, fetched)) {
            Ok(Ok(())) => install(dir, file, &part)?,
            Ok(Err(message)) => {
                return Err(Stop::Failed(format!(
                    "The {what} could not be downloaded. {message}"
                )));
            }
            Err(shelfmark_audible::Error::Cancelled) => {
                let _ = std::fs::remove_file(&part);
                return Err(Stop::Cancelled);
            }
            Err(err) => return Err(Stop::Failed(err.to_string())),
        }
        before += file.size;
    }
    Ok(())
}

fn free_memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?;
    let kilobytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kilobytes << 10)
}

fn add(lib: &Library, id: BookId, epub: &Path) -> R<()> {
    let cover = lib.cover_path(id).ok().flatten();
    let cover = cover.and_then(|path| std::fs::read(path).ok());
    let meta = lib.metadata(id).map_err(e)?;
    formats::write_metadata(epub, &meta, cover.as_deref()).map_err(e)?;
    lib.add_format(id, epub).map_err(e)
}

fn reviewed(open: &OpenLibrary, id: BookId) -> Option<(PathBuf, Review)> {
    open.library.format_path(id, "PDF").ok()?;
    let epub = open.library.format_path(id, "EPUB").ok()?;
    let review = shelfmark_reflow::review(&epub).ok()??;
    Some((epub, review))
}

pub fn review_spots(state: &AppState, id: BookId) -> R<Option<usize>> {
    let found = reviewed(&*state.current()?, id);
    Ok(found.map(|(_, review)| review.open_spots()))
}

pub fn review(state: &AppState, id: BookId) -> R<Review> {
    let found = reviewed(&*state.current()?, id);
    found.map(|(_, review)| review).ok_or(NO_REVIEW.into())
}

pub fn save_review(state: &AppState, user: i64, id: BookId, changes: Changes) -> R<Book> {
    let _one = lock(&state.reviewing);
    let open = state.current()?;
    let lib = &open.library;
    let epub = lib.format_path(id, "EPUB").map_err(e)?;
    let meta = lib.metadata(id).map_err(e)?;
    let out = state
        .cache_dir
        .join("convert")
        .join(format!("{id}-review.epub"));
    std::fs::create_dir_all(out.with_file_name("")).map_err(e)?;
    let made = shelfmark_reflow::revise(&epub, &out, &meta, changes).map_err(e);
    let added = made.and_then(|()| add(lib, id, &out));
    let _ = std::fs::remove_file(&out);
    added?;
    get_book(state, user, id)
}

pub fn review_image(state: &AppState, id: BookId, kind: &str, index: usize) -> R<Option<Vec<u8>>> {
    let open = state.current()?;
    let path = |format: &str| open.library.format_path(id, format).map_err(e);
    match kind {
        "page" => shelfmark_reflow::page(&path("PDF")?, index).map_err(e),
        "picture" => shelfmark_reflow::picture(&path("EPUB")?, index).map_err(e),
        _ => Ok(None),
    }
}

fn run(
    state: &AppState,
    open: &OpenLibrary,
    id: BookId,
    replace: bool,
    reporter: &Reporter,
    cancel: &AtomicBool,
) -> Result<(), Stop> {
    let lib = &open.library;
    let src = lib.format_path(id, "PDF").map_err(e)?;
    let meta = lib.metadata(id).map_err(e)?;
    let dir = models(state);
    sweep(&dir);
    prepare(&dir, &missing(&dir), "text recognition", reporter, cancel)?;
    if free_memory().is_some_and(|free| free < MEMORY) {
        return Err(Stop::Failed(
            "There is not enough free memory. Converting a PDF needs about 2 GB.".into(),
        ));
    }
    let engine = Engine::load(&dir)?;
    let out = state.cache_dir.join("convert").join(format!("{id}.epub"));
    std::fs::create_dir_all(out.with_file_name("")).map_err(e)?;
    let made = shelfmark_reflow::pdf_to_epub(&src, &out, &meta, &engine, cancel, &|done, total| {
        reporter.progress("reading", done, total, None)
    });
    let added = made.map_err(Stop::from).and_then(|()| {
        if !replace && lib.format_path(id, "EPUB").is_ok() {
            return Err(Stop::Failed(TWICE.into()));
        }
        Ok(add(lib, id, &out)?)
    });
    let _ = std::fs::remove_file(&out);
    added
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Converted {
    book_id: BookId,
}

pub fn pdf_to_epub(state: &Arc<AppState>, id: BookId, replace: bool) -> R<Job<Converted>> {
    let open = state.current()?;
    let book = open.library.get_book(id).map_err(e)?;
    let has = |format: &str| {
        let mut formats = book.summary.formats.iter();
        formats.any(|f| f.eq_ignore_ascii_case(format))
    };
    if !has("PDF") {
        return Err("This book has no PDF".into());
    }
    if has("EPUB") && !replace {
        return Err(TWICE.into());
    }
    let busy = Busy::take(&state.converting).ok_or(BUSY)?;
    let state = state.clone();
    Ok(Box::new(move |reporter, cancel| {
        let _busy = busy;
        match run(&state, &open, id, replace, reporter, cancel) {
            Ok(()) => End::Done(Converted { book_id: id }),
            Err(Stop::Cancelled) => End::Cancelled,
            Err(Stop::Failed(message)) => End::Failed(message),
        }
    }))
}
