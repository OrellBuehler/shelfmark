#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard, OnceLock, TryLockError};
use std::time::Duration;

use schemars::JsonSchema;
use serde::Serialize;
use shelfmark_audio::rename::{ORIGINALS, spot_for_new, template_for};
use shelfmark_audio::tags::{self, embedded_chapters};
use shelfmark_audio::transfer::free_space;
use shelfmark_audio::{
    AUDIO_EXTENSIONS, FileTags, LoftyReader, book_dir, sanitize, scan_including,
};
use shelfmark_chapters::{
    Ear, Ffmpeg, Found, Headings, MODELS, Measured, Piece, Search, Sound, Speech, Text,
};
use shelfmark_model::{
    AudioChapter, AudioRoot, AudiobookDetail, AudiobookId, AudiobookRow, BookId, LinkState,
};
use shelfmark_reflow::{absent, keep_only, runtime, supported};

use crate::audible_download::{
    self, NO_FOLDER, SPACE_MARGIN, chosen_root, full_title, human, place,
};
use crate::audio::{fill_chapters, usable};
use crate::jobs::{End, Job, Reporter};
use crate::reflow::{self, Stop, prepare};
use crate::state::{AppState, OpenLibrary};
use crate::{R, e};

const WORK_DIR: &str = ".shelfmark-uploads";
const SHORTEST_PAUSE: u64 = 350;
const INTRO: &str = "Intro";
const ONLY_SERVER: &str = "Audiobooks can only be added and converted on a Shelfmark server";
const NO_FFMPEG: &str = "FFmpeg is missing on the server. The Docker image contains it.";
const NOT_MANAGED: &str = "Turn on \"Shelfmark may add files here\" for this audiobook location in Settings first.";
const NOTHING_FOUND: &str =
    "No chapters were found. Choose the matching ebook and try again, or add the chapters by hand.";

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportStatus {
    available: bool,
    download_size: u64,
    folder: Option<String>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ChapterSource")]
pub enum Source {
    File,
    Ebook,
    Speech,
    Tracks,
    Nothing,
}

#[derive(Serialize, Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ImportedAudiobook")]
pub struct Imported {
    audiobook_id: AudiobookId,
    title: String,
    chapters: usize,
    unsure: usize,
    source: Source,
    problem: Option<String>,
}

impl From<shelfmark_chapters::Error> for Stop {
    fn from(err: shelfmark_chapters::Error) -> Self {
        match err {
            shelfmark_chapters::Error::Cancelled => Stop::Cancelled,
            err => Stop::Failed(err.to_string()),
        }
    }
}

impl From<audible_download::Stop> for Stop {
    fn from(stop: audible_download::Stop) -> Self {
        use audible_download::Stop as Other;
        match stop {
            Other::Cancelled => Stop::Cancelled,
            Other::Throttled(said) | Other::Account(said) | Other::Failed(said) => {
                Stop::Failed(said)
            }
        }
    }
}

enum Upload {
    Whole(PathBuf),
    Tracks(Vec<PathBuf>),
}

struct Track {
    start_ms: u64,
    title: Option<String>,
}

struct Chapters {
    list: Vec<AudioChapter>,
    source: Source,
    problem: Option<String>,
}

struct Listener {
    ffmpeg: Ffmpeg,
    path: PathBuf,
    speech: Speech,
}

impl Ear for Listener {
    fn hear(&mut self, from_ms: u64, to_ms: u64) -> shelfmark_chapters::Result<Vec<Piece>> {
        let clip = self.ffmpeg.clip(&self.path, from_ms, to_ms)?;
        let heard = self.speech.hear(&clip)?.into_iter();
        let moved = heard.map(|piece| Piece {
            start_ms: from_ms + piece.start_ms,
            end_ms: from_ms + piece.end_ms,
            ..piece
        });
        Ok(moved.collect())
    }
}

fn ffmpeg() -> Ffmpeg {
    let chosen = std::env::var_os("SHELFMARK_FFMPEG").filter(|path| !path.is_empty());
    Ffmpeg(chosen.map_or_else(|| "ffmpeg".into(), PathBuf::from))
}

fn can_convert() -> bool {
    static WORKS: OnceLock<bool> = OnceLock::new();
    *WORKS.get_or_init(|| ffmpeg().works())
}

fn models(state: &AppState) -> PathBuf {
    state.cache_dir.with_file_name("speech")
}

fn ready(state: &AppState) -> R<()> {
    match (&state.hosted, can_convert()) {
        (None, _) => Err(ONLY_SERVER.into()),
        (_, false) => Err(NO_FFMPEG.into()),
        _ => Ok(()),
    }
}

pub fn status(state: &AppState) -> R<ImportStatus> {
    let open = state.current()?;
    let root = chosen_root(&open.audio)?;
    let needed = runtime().filter(|file| absent(&reflow::models(state), file));
    let speech = models(state);
    let missing = MODELS.iter().filter(|file| absent(&speech, file));
    Ok(ImportStatus {
        available: ready(state).is_ok(),
        download_size: needed.into_iter().chain(missing).map(|file| file.size).sum(),
        folder: root.map(|root| open.audio.root_dir(&root).to_string_lossy().into_owned()),
    })
}

fn extension(path: &Path) -> String {
    let found = path.extension().and_then(OsStr::to_str);
    found.unwrap_or_default().to_lowercase()
}

fn stem(path: &Path) -> String {
    let found = path.file_stem().map(OsStr::to_string_lossy);
    found.unwrap_or_default().into_owned()
}

fn numbers(name: &str) -> Vec<u64> {
    let digits = name.split(|c: char| !c.is_ascii_digit());
    digits.filter_map(|digits| digits.parse().ok()).collect()
}

fn natural(name: &str) -> Vec<(u64, String)> {
    let mut out = vec![(0, String::new())];
    let mut digits = String::new();
    for c in name.to_lowercase().chars().chain(['\0']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out.push((digits.parse().unwrap_or(u64::MAX), String::new()));
            digits.clear();
        }
        if let Some((_, text)) = out.last_mut() {
            text.push(c);
        }
    }
    out
}

fn distinct<T: Eq + std::hash::Hash>(all: impl Iterator<Item = Option<T>>) -> bool {
    let mut seen = HashSet::new();
    let mut all = all;
    all.all(|one| one.is_some_and(|one| seen.insert(one)))
}

fn in_order(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    files.sort_by_key(|file| natural(&stem(file)));
    let named = distinct(files.iter().map(|file| Some(numbers(&stem(file)))));
    if !named && files.len() > 1 {
        let track = |file: &PathBuf| tags::read(file, false).ok().and_then(|tags| tags.track);
        let mut tracks: Vec<_> = files.iter().map(|file| (track(file), file.clone())).collect();
        if distinct(tracks.iter().map(|(track, _)| *track)) {
            tracks.sort_by_key(|(track, _)| *track);
            return tracks.into_iter().map(|(_, file)| file).collect();
        }
    }
    files
}

fn sorted(paths: Vec<String>) -> R<Upload> {
    let mut files: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let all = |kinds: &[&str]| files.iter().all(|file| kinds.contains(&extension(file).as_str()));
    match files.len() {
        0 => Err("No files were chosen".into()),
        1 if all(&["m4b", "m4a"]) => Ok(Upload::Whole(files.remove(0))),
        _ if all(&["mp3"]) => Ok(Upload::Tracks(files)),
        _ => Err("Add one M4B file, or the MP3 files of one audiobook".into()),
    }
}

fn tags_of(file: &Path, cover: bool) -> R<FileTags> {
    let mut found = tags::read(file, cover).map_err(e)?;
    if found.title.is_none()
        && found.album.is_none()
        && let Some(old) = tags::id3v1(file)
    {
        (found.title, found.album) = (old.title, old.album);
        if found.authors.is_empty() {
            found.authors = old.authors;
        }
    }
    Ok(found)
}

fn row_of(tags: &FileTags, file: &Path, alone: bool) -> AudiobookRow {
    let (first, second) = match alone {
        true => (&tags.title, &tags.album),
        false => (&tags.album, &None),
    };
    AudiobookRow {
        title: first.clone().or_else(|| second.clone()).unwrap_or_else(|| stem(file)),
        subtitle: tags.subtitle.clone(),
        authors: tags.authors.clone(),
        narrators: tags.narrators.clone(),
        series: tags.series.clone(),
        series_index: tags.series_index,
        publisher: tags.publisher.clone(),
        language: tags.language.clone(),
        genres: tags.genres.clone(),
        description: tags.description.clone(),
        asin: tags.asin.clone(),
        isbn: tags.isbn.clone(),
        release_date: tags.date.clone(),
        ..Default::default()
    }
}

fn target(root: &AudioRoot, row: &AudiobookRow) -> (String, String) {
    let title = full_title(row);
    let asin = row.asin.as_deref();
    let suffix = asin.map(|asin| format!(" [{asin}]")).unwrap_or_default();
    (
        book_dir(root.layout, &title, &row.authors, asin),
        format!("{}{suffix}.m4b", sanitize(&title, 60, "Untitled")),
    )
}

fn kept_rate(sounds: &[Sound]) -> Sound {
    let most = |of: fn(&Sound) -> u32| sounds.iter().map(of).max().unwrap_or(0);
    let channels = most(|sound| u32::from(sound.channels)).clamp(1, 2);
    Sound {
        rate: most(|sound| sound.rate).clamp(22_050, 48_000),
        channels: channels as u8,
        kbps: most(|sound| sound.kbps).clamp(64, 96 * channels),
    }
}

fn titled(found: Vec<Found>) -> Vec<AudioChapter> {
    let found = found.into_iter().map(|found| AudioChapter {
        title: found.title,
        start_ms: found.start_ms,
        unsure: !found.sure,
    });
    found.collect()
}

fn by_track(tracks: &[Track]) -> Vec<AudioChapter> {
    let named = distinct(tracks.iter().map(|track| track.title.as_ref()));
    let listed = tracks.iter().enumerate().map(|(n, track)| AudioChapter {
        title: match &track.title {
            Some(title) if named => title.clone(),
            _ => format!("Part {}", n + 1),
        },
        start_ms: track.start_ms,
        unsure: false,
    });
    listed.collect()
}

fn from_zero(mut list: Vec<AudioChapter>) -> Vec<AudioChapter> {
    if list.first().is_some_and(|first| first.start_ms > 0) {
        let intro = AudioChapter {
            title: INTRO.into(),
            ..Default::default()
        };
        list.insert(0, intro);
    }
    list
}

type Hearing = fn(&Work, &Path) -> Result<Box<dyn Ear>, Stop>;

struct Work<'a> {
    state: &'a AppState,
    open: &'a OpenLibrary,
    user: i64,
    root: AudioRoot,
    dir: PathBuf,
    ffmpeg: Ffmpeg,
    hearing: Hearing,
    reporter: &'a Reporter,
    cancel: &'a AtomicBool,
}

impl Work<'_> {
    fn check(&self) -> Result<(), Stop> {
        match self.cancel.load(Ordering::Relaxed) {
            true => Err(Stop::Cancelled),
            false => Ok(()),
        }
    }

    fn turn(&self) -> Result<MutexGuard<'_, ()>, Stop> {
        loop {
            match self.state.importing.try_lock() {
                Ok(turn) => return Ok(turn),
                Err(TryLockError::Poisoned(turn)) => return Ok(turn.into_inner()),
                Err(TryLockError::WouldBlock) => {}
            }
            self.check()?;
            self.reporter.progress("waiting", 0, 0, None);
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn room(&self, bytes: u64) -> Result<(), Stop> {
        let need = bytes + SPACE_MARGIN;
        match free_space(&self.dir) {
            Some(free) if free < need => Err(Stop::Failed(format!(
                "Not enough free space in {}: about {} needed, {} free.",
                self.dir.display(),
                human(need),
                human(free)
            ))),
            _ => Ok(()),
        }
    }

    fn bring(&self, from: &Path, to: &Path) -> Result<(), Stop> {
        if fs::rename(from, to).is_ok() {
            return Ok(());
        }
        let total = fs::metadata(from).map_err(e)?.len();
        self.room(total)?;
        let (mut from, mut out) = (fs::File::open(from).map_err(e)?, fs::File::create(to).map_err(e)?);
        let mut chunk = vec![0u8; 1 << 20];
        let mut done = 0;
        loop {
            self.check()?;
            self.reporter.progress("copying", done, total, None);
            match from.read(&mut chunk).map_err(e)? {
                0 => break,
                n => out.write_all(&chunk[..n]).map_err(e)?,
            }
            done += chunk.len() as u64;
        }
        Ok(out.sync_all().map_err(e)?)
    }

    fn join(&self, files: &[PathBuf], out: &Path) -> Result<Measured, Stop> {
        let unreadable = |file: &Path, why: String| {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            Stop::Failed(format!("{name} could not be read: {why}"))
        };
        let mut sounds = Vec::new();
        let mut length = 0;
        for file in files {
            let sound = tags::sound(file).map_err(|err| unreadable(file, err.to_string()))?;
            sounds.push(Sound {
                rate: sound.rate,
                channels: sound.channels,
                kbps: sound.kbps,
            });
            length += tags::read(file, false).map_or(0, |tags| tags.duration_ms);
        }
        let sound = kept_rate(&sounds);
        self.room(length / 8 * u64::from(sound.kbps) * 11 / 10)?;
        let progress = |done: u64| self.reporter.progress("converting", done, length.max(done), None);
        let made = self.ffmpeg.measure(files, &sound, Some(out), self.cancel, &progress)?;
        if made.loudness.length_ms() * 100 < length * 98 {
            return Err(Stop::Failed(
                "The converted audiobook is shorter than the MP3 files, so it was not added. One of the files may be damaged.".into(),
            ));
        }
        Ok(made)
    }

    fn measure(&self, file: &Path) -> Result<Measured, Stop> {
        let sound = Sound {
            rate: 16_000,
            channels: 1,
            kbps: 0,
        };
        let length = tags::read(file, false).map_or(0, |tags| tags.duration_ms);
        let progress = |done: u64| self.reporter.progress("reading", done, length.max(done), None);
        Ok(self.ffmpeg.measure(&[file.to_path_buf()], &sound, None, self.cancel, &progress)?)
    }

    fn listener(&self, file: &Path) -> Result<Box<dyn Ear>, Stop> {
        if !supported() {
            return Err(Stop::Failed(
                "Speech recognition is not available on this computer".into(),
            ));
        }
        let (runtimes, speech) = (reflow::models(self.state), models(self.state));
        let needed: Vec<_> = runtime().into_iter().filter(|file| absent(&runtimes, file)).collect();
        prepare(&runtimes, &needed, "speech recognition", self.reporter, self.cancel)?;
        keep_only(&speech, &MODELS.iter().collect::<Vec<_>>());
        let needed: Vec<_> = MODELS.iter().filter(|file| absent(&speech, file)).collect();
        prepare(&speech, &needed, "speech recognition", self.reporter, self.cancel)?;
        Ok(Box::new(Listener {
            ffmpeg: self.ffmpeg.clone(),
            path: file.to_path_buf(),
            speech: Speech::load(&runtimes, &speech)?,
        }))
    }

    fn listen(
        &self,
        file: &Path,
        measured: &Measured,
        book: Option<BookId>,
    ) -> Result<(Vec<Found>, Source), Stop> {
        let mut ear = (self.hearing)(self, file)?;
        let pauses = measured.loudness.pauses(SHORTEST_PAUSE);
        let length_ms = measured.loudness.length_ms();
        let progress = |done, total| self.reporter.progress("listening", done, total, None);
        let tracks: &[u64] = match measured.starts_ms.len() {
            0 | 1 => &[],
            _ => &measured.starts_ms,
        };
        let epub = book.and_then(|book| self.open.library.format_path(book, "EPUB").ok());
        if let Some(text) = epub.and_then(|epub| Text::open(&epub).ok()) {
            let search = Search::new(&text, (&pauses, tracks), length_ms, ear.as_mut(), self.cancel, &progress);
            if let Some(found) = search.run()?.filter(|found| found.len() > 1) {
                return Ok((found, Source::Ebook));
            }
        }
        let headings = Headings {
            pauses: &pauses,
            tracks,
            length_ms,
            ear: ear.as_mut(),
            cancel: self.cancel,
            progress: &progress,
        };
        Ok((headings.run()?, Source::Speech))
    }

    fn chapters(
        &self,
        file: &Path,
        known: Vec<AudioChapter>,
        measured: Option<Measured>,
        names: Vec<Option<String>>,
        book: Option<BookId>,
    ) -> Result<Chapters, Stop> {
        if known.len() > 1 {
            return Ok(Chapters {
                list: known,
                source: Source::File,
                problem: None,
            });
        }
        let measured = match measured {
            Some(measured) => measured,
            None => self.measure(file)?,
        };
        let (found, source, problem) = match self.listen(file, &measured, book) {
            Ok((found, source)) => (found, source, None),
            Err(Stop::Cancelled) => return Err(Stop::Cancelled),
            Err(Stop::Failed(why)) => (Vec::new(), Source::Speech, Some(why)),
        };
        let starts = measured.starts_ms.iter().zip(names);
        let tracks: Vec<Track> = starts.map(|(start_ms, title)| Track { start_ms: *start_ms, title }).collect();
        let few = source == Source::Speech && (found.len() < 2 || found.len() * 2 < tracks.len());
        let (list, source) = match found.len() {
            _ if few && tracks.len() > 1 => (by_track(&tracks), Source::Tracks),
            0 | 1 => (Vec::new(), Source::Nothing),
            _ => (titled(found), source),
        };
        Ok(Chapters {
            list: from_zero(list),
            source,
            problem,
        })
    }

    fn cover(&self, embedded: Option<Vec<u8>>, book: Option<BookId>) -> Option<Vec<u8>> {
        embedded.or_else(|| {
            let path = self.open.library.cover_path(book?).ok().flatten()?;
            fs::read(path).ok()
        })
    }

    fn describe(&self, row: &mut AudiobookRow, book: Option<BookId>) {
        let Some(meta) = book.and_then(|book| self.open.library.metadata(book).ok()) else {
            return;
        };
        if row.authors.is_empty() {
            row.authors = meta.authors;
        }
        if row.series.is_none() && meta.series.is_some() {
            row.series = meta.series;
            row.series_index = meta.series_index;
        }
        row.language = row.language.take().or_else(|| meta.languages.into_iter().next());
        row.description = row.description.take().or(meta.comments);
    }

    fn shelve(&self, dest: &Path, id: Option<(AudiobookId, String)>) -> Result<AudiobookId, Stop> {
        let (audio, root) = (&self.open.audio, self.root.id);
        if let Some((id, key)) = id {
            audio.rekey_book(id, &key).map_err(e)?;
        }
        let all = AtomicBool::new(false);
        let progress = |p: shelfmark_audio::ScanProgress| {
            self.reporter.progress("finishing", p.done as u64, p.total as u64, None);
        };
        scan_including(audio, root, &LoftyReader, &all, &progress, &[dest.to_path_buf()]).map_err(e)?;
        let rel = self.relative(dest);
        let files = audio.indexed_files(root).map_err(e)?;
        let found = files.get(&rel).map(|file| file.audiobook_id);
        Ok(found.ok_or_else(|| format!("{rel} was added, but it does not show up in the library"))?)
    }

    fn relative(&self, path: &Path) -> String {
        let parts = path.strip_prefix(&self.dir).unwrap_or(path).iter();
        let parts: Vec<_> = parts.map(OsStr::to_string_lossy).collect();
        parts.join("/")
    }

    fn work_dir(&self) -> R<PathBuf> {
        let work = self.dir.join(WORK_DIR);
        let _ = fs::remove_dir_all(&work);
        fs::create_dir_all(&work).map_err(|err| format!("{}: {err}", self.dir.display()))?;
        Ok(work)
    }

    fn finish(
        &self,
        id: AudiobookId,
        row: &AudiobookRow,
        chapters: Chapters,
    ) -> Result<Imported, Stop> {
        self.open.audio.set_chapters(id, &chapters.list).map_err(e)?;
        Ok(Imported {
            audiobook_id: id,
            title: row.title.clone(),
            chapters: chapters.list.len(),
            unsure: chapters.list.iter().filter(|chapter| chapter.unsure).count(),
            source: chapters.source,
            problem: chapters.problem,
        })
    }

    fn import(
        &self,
        upload: Upload,
        title: Option<String>,
        authors: Option<Vec<String>>,
        chosen: Option<BookId>,
    ) -> Result<Imported, Stop> {
        let _turn = self.turn()?;
        let (files, whole) = match upload {
            Upload::Whole(file) => (vec![file], true),
            Upload::Tracks(files) => (in_order(files), false),
        };
        let mut found = tags_of(&files[0], true)?;
        let own_cover = found.cover.take();
        let mut row = row_of(&found, &files[0], files.len() == 1);
        let given = title.map(|title| title.trim().to_string()).filter(|title| !title.is_empty());
        let authors = authors.filter(|authors| !authors.is_empty());
        let renamed = given.as_ref().is_some_and(|title| *title != row.title)
            || authors.as_ref().is_some_and(|authors| *authors != row.authors);
        row.title = given.unwrap_or(row.title);
        row.authors = authors.unwrap_or(row.authors);
        let book = match chosen {
            Some(book) => Some(book),
            None => self.open.library.audio_match(&row).map_err(e)?,
        };
        self.describe(&mut row, book);
        let template = template_for(&self.open.audio, &self.root).map_err(e)?;
        let spot = template.and_then(|template| spot_for_new(&template, &self.dir, &row));
        let (folder, name) = match spot {
            Some((folder, name)) => (folder, format!("{name}.m4b")),
            None => target(&self.root, &row),
        };
        let folder = self.dir.join(folder);
        if holds_audio(&folder) {
            return Err(Stop::Failed(format!(
                "There is already an audiobook in {}. Use another title, or remove the old one first.",
                folder.display()
            )));
        }
        let made = self.work_dir()?.join("book.m4b");
        let (known, measured, names) = match whole {
            true => {
                self.bring(&files[0], &made)?;
                (embedded_chapters(&made), None, Vec::new())
            }
            false => {
                let measured = self.join(&files, &made)?;
                let title = |file: &PathBuf| tags_of(file, false).ok().and_then(|tags| tags.title);
                (Vec::new(), Some(measured), files.iter().map(title).collect())
            }
        };
        let chapters = self.chapters(&made, known, measured, names, book)?;
        self.check()?;
        self.reporter.progress("finishing", 0, 0, None);
        if !whole || renamed || own_cover.is_none() {
            write(&made, &row, self.cover(own_cover, book))?;
        }
        if chapters.source != Source::File {
            save(&made, &chapters.list)?;
        }
        let dest = place(&made, &name, &[], &folder)?;
        let id = self.shelve(&dest, None)?;
        if let Some(book) = chosen {
            let uuid = self.open.library.book_uuid(book).map_err(e)?;
            let link = self.open.audio.set_link(id, book, Some(&uuid), LinkState::Manual);
            link.map_err(e)?;
        }
        self.finish(id, &row, chapters)
    }

    fn linked(&self, id: AudiobookId) -> R<Option<BookId>> {
        let pairs = self.open.library.audio_pairs(&self.open.audio.view(self.user));
        Ok(pairs.map_err(e)?.get(&id).map(|(book, _)| *book))
    }

    fn convert(&self, mut detail: AudiobookDetail, delete: bool) -> Result<Imported, Stop> {
        let _turn = self.turn()?;
        fill_chapters(self.state, self.open, &mut detail);
        let AudiobookDetail {
            row, files, chapters, ..
        } = detail;
        let audio: Vec<_> = files.iter().filter(|file| file.kind == "audio").collect();
        let paths: Vec<PathBuf> = audio.iter().map(|file| self.dir.join(&file.rel_path)).collect();
        let names = audio.iter().map(|file| file.title.clone()).collect();
        let first = paths.first().ok_or_else(|| "This audiobook has no files".to_string())?;
        let folder = first.with_file_name("");
        let name = match paths.len() {
            1 => format!("{}.m4b", stem(first)),
            _ => target(&self.root, &row).1,
        };
        if folder.join(&name).exists() {
            return Err(Stop::Failed(format!("{name} is already in this folder")));
        }
        let book = self.linked(row.id)?;
        let beside = files.iter().find(|file| file.kind == "cover");
        let beside = beside.and_then(|file| fs::read(self.dir.join(&file.rel_path)).ok());
        let own = beside.or_else(|| tags::read(first, true).ok()?.cover);
        let made = self.work_dir()?.join("book.m4b");
        let measured = self.join(&paths, &made)?;
        let chapters = self.chapters(&made, chapters, Some(measured), names, book)?;
        self.check()?;
        self.reporter.progress("finishing", 0, 0, None);
        write(&made, &row, self.cover(own, book))?;
        save(&made, &chapters.list)?;
        if !paths.iter().all(|path| path.exists()) {
            return Err(Stop::Failed("The MP3 files were moved in the meantime. Try again.".into()));
        }
        let dest = place(&made, &name, &[], &folder)?;
        put_away(&paths, &folder, delete)?;
        let key = self.relative(&dest.with_extension(""));
        let id = self.shelve(&dest, Some((row.id, key)))?;
        self.finish(id, &row, chapters)
    }

    fn search(&self, row: &AudiobookRow, rel: &str) -> Result<Imported, Stop> {
        let _turn = self.turn()?;
        let path = self.dir.join(rel);
        let chapters = self.chapters(&path, Vec::new(), None, Vec::new(), self.linked(row.id)?)?;
        if chapters.list.is_empty() {
            return Err(Stop::Failed(chapters.problem.unwrap_or(NOTHING_FOUND.into())));
        }
        self.check()?;
        save(&path, &chapters.list)?;
        self.open.audio.file_changed(row.id, rel).map_err(e)?;
        self.finish(row.id, row, chapters)
    }
}

fn holds_audio(folder: &Path) -> bool {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    files.into_iter().any(|file| AUDIO_EXTENSIONS.contains(&extension(&file.path()).as_str()))
}

fn put_away(files: &[PathBuf], folder: &Path, delete: bool) -> R<()> {
    let away = folder.join(ORIGINALS);
    if !delete {
        fs::create_dir_all(&away).map_err(e)?;
    }
    for file in files {
        let moved = match delete {
            true => fs::remove_file(file),
            false => fs::rename(file, away.join(file.file_name().unwrap_or_default())),
        };
        moved.map_err(|err| format!("{}: {err}", file.display()))?;
    }
    Ok(())
}

fn write(path: &Path, row: &AudiobookRow, cover: Option<Vec<u8>>) -> R<()> {
    let usable = |bytes: &Vec<u8>| bytes.starts_with(&[0xff, 0xd8, 0xff]) || bytes.starts_with(b"\x89PNG");
    let tags = shelfmark_aax::Tags {
        title: row.title.clone(),
        subtitle: row.subtitle.clone(),
        authors: row.authors.clone(),
        narrators: row.narrators.clone(),
        series: row.series.clone(),
        series_index: row.series_index,
        publisher: row.publisher.clone(),
        language: row.language.clone(),
        release_date: row.release_date.clone(),
        description: row.description.clone(),
        asin: row.asin.clone(),
        genres: row.genres.clone(),
        cover: cover.filter(usable),
    };
    shelfmark_aax::write_tags(path, &tags)
        .map_err(|err| format!("The details could not be written into the M4B file: {err}"))
}

fn save(path: &Path, chapters: &[AudioChapter]) -> R<()> {
    if chapters.is_empty() {
        return Ok(());
    }
    let length = tags::read(path, false).map_err(e)?.duration_ms;
    let ends = chapters[1..].iter().map(|next| next.start_ms).chain([length]);
    let list: Vec<shelfmark_aax::Chapter> = chapters
        .iter()
        .zip(ends)
        .map(|(chapter, end)| shelfmark_aax::Chapter {
            title: chapter.title.clone(),
            start_ms: chapter.start_ms,
            length_ms: end.saturating_sub(chapter.start_ms),
        })
        .collect();
    shelfmark_aax::write_chapters(path, &list)
        .map_err(|err| format!("The chapters could not be written into the M4B file: {err}"))
}

type Start<'a> = (&'a Arc<AppState>, i64, AudioRoot);

fn run(
    (state, user, root): Start,
    work: impl FnOnce(&Work) -> Result<Imported, Stop> + Send + 'static,
) -> R<Job<Imported>> {
    let open = state.current()?;
    let state = state.clone();
    Ok(Box::new(move |reporter, cancel| {
        let work_on = Work {
            dir: open.audio.root_dir(&root),
            state: &state,
            open: &open,
            user,
            root,
            ffmpeg: ffmpeg(),
            hearing: |work, file| work.listener(file),
            reporter,
            cancel,
        };
        let end = work(&work_on);
        if let Ok(_turn) = state.importing.try_lock() {
            let _ = fs::remove_dir_all(work_on.dir.join(WORK_DIR));
        }
        match end {
            Ok(imported) => End::Done(imported),
            Err(Stop::Cancelled) => End::Cancelled,
            Err(Stop::Failed(message)) => End::Failed(message),
        }
    }))
}

pub fn audio_import(
    state: &Arc<AppState>,
    user: i64,
    paths: Vec<String>,
    title: Option<String>,
    authors: Option<Vec<String>>,
    book: Option<BookId>,
) -> R<Job<Imported>> {
    ready(state)?;
    let open = state.current()?;
    let root = chosen_root(&open.audio)?.ok_or(NO_FOLDER)?;
    usable(state, &open.audio, &root)?;
    let upload = sorted(paths)?;
    run((state, user, root), move |work| work.import(upload, title, authors, book))
}

fn managed(state: &AppState, id: AudiobookId) -> R<(AudiobookDetail, AudioRoot)> {
    let open = state.current()?;
    let detail = open.audio.detail(id).map_err(e)?;
    let root = detail.row.root_id.ok_or("This audiobook has not been downloaded")?;
    let root = open.audio.root(root).map_err(e)?;
    usable(state, &open.audio, &root)?;
    match root.managed {
        true => Ok((detail, root)),
        false => Err(NOT_MANAGED.into()),
    }
}

fn single(detail: &AudiobookDetail) -> R<String> {
    let mut audio = detail.files.iter().filter(|file| file.kind == "audio");
    match (audio.next(), audio.next()) {
        (Some(file), None) if ["m4b", "m4a"].contains(&extension(Path::new(&file.rel_path)).as_str()) => {
            Ok(file.rel_path.clone())
        }
        _ => Err("Convert this audiobook to M4B first".into()),
    }
}

pub fn audio_convert(
    state: &Arc<AppState>,
    user: i64,
    id: AudiobookId,
    delete_originals: bool,
) -> R<Job<Imported>> {
    ready(state)?;
    let (detail, root) = managed(state, id)?;
    let mut audio = detail.files.iter().filter(|file| file.kind == "audio");
    if !audio.all(|file| extension(Path::new(&file.rel_path)) == "mp3") {
        return Err("Only MP3 audiobooks can be converted".into());
    }
    run((state, user, root), move |work| work.convert(detail, delete_originals))
}

pub fn audio_find_chapters(
    state: &Arc<AppState>,
    user: i64,
    id: AudiobookId,
) -> R<Job<Imported>> {
    ready(state)?;
    let (detail, root) = managed(state, id)?;
    let rel = single(&detail)?;
    run((state, user, root), move |work| work.search(&detail.row, &rel))
}

pub fn audio_set_chapters(
    state: &AppState,
    id: AudiobookId,
    mut chapters: Vec<AudioChapter>,
) -> R<()> {
    let (detail, root) = managed(state, id)?;
    let rel = single(&detail)?;
    let Some(first) = chapters.first_mut() else {
        return Err("An audiobook needs at least one chapter".into());
    };
    first.start_ms = 0;
    if chapters.iter().any(|chapter| chapter.title.trim().is_empty()) {
        return Err("Every chapter needs a title".into());
    }
    let rising = chapters.windows(2).all(|two| two[0].start_ms < two[1].start_ms);
    if !rising || chapters.iter().any(|chapter| chapter.start_ms >= detail.row.duration_ms.max(1)) {
        return Err("Chapters must follow each other and start before the audiobook ends".into());
    }
    let open = state.current()?;
    save(&open.audio.root_dir(&root).join(&rel), &chapters)?;
    open.audio.file_changed(id, &rel).map_err(e)?;
    open.audio.set_chapters(id, &chapters).map_err(e)
}
