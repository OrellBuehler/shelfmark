use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use shelfmark_model::naming::{Limit, Template, Token, Values};
use shelfmark_model::{
    AudioFile, AudioRoot, AudioState, AudiobookDetail, AudiobookId, AudiobookRow,
};

use crate::error::{Error, Result};
use crate::group::stem_asin;
use crate::names::{asin_in, file_name, parent, split_ext};
use crate::scan::{fill, probe_root};
use crate::sidecar;
use crate::store::AudioStore;
use crate::tags::TagReader;
use crate::walk::{Kind, kind_of};

const LIMIT: Limit = Limit {
    chars: 100,
    bytes: 200,
};
const MAX_COPIES: usize = 99;
pub const ORIGINALS: &str = ".originals";
const QUIET: Duration = Duration::from_secs(60);

const NO_TITLE: &str = "Its tags have no title. Shelfmark reads the title from the folder name, so the name stays as it is.";
const NO_AUTHOR: &str = "Its tags have no author. Shelfmark reads the author from the folder name, so the name stays as it is.";
const OTHER_AUDIO: &str = "Its folder holds other audio files that are not in the library, such as a second copy or a file that is still being copied.";
const NO_NAME: &str = "Too many audiobooks have the same name";
const IN_USE: &str = "Another file is in the way";

#[derive(Clone, Debug, PartialEq)]
pub struct Rename {
    pub id: AudiobookId,
    pub title: String,
    pub from: String,
    pub to: String,
    pub files: usize,
    pub problem: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Renames {
    pub total: usize,
    pub renames: Vec<Rename>,
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    Check,
    Rename,
    AfterScan,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    pub dir: String,
    pub key: String,
    pub files: Vec<(String, String)>,
}

struct Book {
    detail: AudiobookDetail,
    dir: String,
    spot: Spot,
    extras: Vec<String>,
    keep_asin: bool,
}

struct Known {
    title: bool,
    author: bool,
    asin: bool,
}

fn values(row: &AudiobookRow) -> Values {
    let mut v = Values::default();
    v.text(Token::Title, Some(&row.title));
    v.text(Token::Subtitle, row.subtitle.as_deref());
    v.names(Token::Author, Token::Authors, &row.authors);
    v.names(Token::Narrator, Token::Narrators, &row.narrators);
    v.text(Token::Series, row.series.as_deref());
    if row.series.is_some() {
        v.number(Token::SeriesIndex, row.series_index);
    }
    let year = row.release_date.as_deref().and_then(|d| d.get(..4));
    v.text(
        Token::Year,
        year.filter(|y| y.bytes().all(|b| b.is_ascii_digit())),
    );
    v.text(Token::Publisher, row.publisher.as_deref());
    v.text(Token::Language, row.language.as_deref());
    v.text(Token::Isbn, row.isbn.as_deref());
    v.text(Token::Asin, row.asin.as_deref());
    v
}

fn natural(name: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut digits = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out.push((
                std::mem::take(&mut text),
                digits.parse().unwrap_or(u64::MAX),
            ));
            digits.clear();
        }
        text.push(c);
    }
    out.push((text, digits.parse().unwrap_or(0)));
    out
}

fn numbers(audio: &[&AudioFile]) -> Vec<u32> {
    if audio.len() < 2 {
        return Vec::new();
    }
    let tracks: Vec<u32> = audio.iter().filter_map(|f| f.track).collect();
    let distinct: HashSet<u32> = tracks.iter().copied().collect();
    if distinct.len() == audio.len() {
        return tracks;
    }
    let mut order: Vec<usize> = (0..audio.len()).collect();
    order.sort_by_cached_key(|&i| natural(file_name(&audio[i].rel_path)));
    let mut out = vec![0; audio.len()];
    for (n, i) in order.into_iter().enumerate() {
        out[i] = n as u32 + 1;
    }
    out
}

fn drop_final_asin(stem: &mut String) {
    if stem_asin(stem).is_some()
        && let Some(start) = stem.rfind('[')
    {
        stem.truncate(stem[..start].trim_end().len());
    }
}

fn place(template: &Template, row: &AudiobookRow, files: &[AudioFile], suffix: &str) -> Spot {
    let audio: Vec<&AudioFile> = files.iter().filter(|f| f.kind == "audio").collect();
    let (mut folders, mut stems) = template.audiobook(&values(row), &numbers(&audio), LIMIT);
    if stems.len() > 1 {
        stems.iter_mut().for_each(drop_final_asin);
    }
    if let Some(own) = folders.last_mut() {
        own.push_str(suffix);
    }
    let dir = folders.join("/");
    let stem_of = |f: &AudioFile| split_ext(file_name(&f.rel_path)).0.to_string();
    let renamed: HashMap<String, &String> = audio.iter().map(|f| stem_of(f)).zip(&stems).collect();
    let mut used = HashSet::new();
    let files = files
        .iter()
        .map(|f| {
            let name = file_name(&f.rel_path);
            let stem = stem_of(f);
            let new = renamed
                .get(&stem)
                .map(|new| format!("{new}{}", &name[stem.len()..]))
                .filter(|new| used.insert(new.to_lowercase()));
            let new = new.unwrap_or_else(|| {
                used.insert(name.to_lowercase());
                name.to_string()
            });
            (f.rel_path.clone(), format!("{dir}/{new}"))
        })
        .collect();
    Spot {
        key: match stems.as_slice() {
            [one] if audio.len() < 2 => format!("{dir}/{one}"),
            _ => dir.clone(),
        },
        dir,
        files,
    }
}

fn candidates(
    template: &Template,
    row: &AudiobookRow,
    files: &[AudioFile],
    keep_asin: bool,
) -> impl Iterator<Item = Spot> {
    let first = place(template, row, files, "");
    let named = first
        .files
        .iter()
        .any(|(_, new)| asin_in(new).is_some() && asin_in(new) == row.asin);
    let asin = row
        .asin
        .as_ref()
        .filter(|_| !named)
        .map(|a| format!(" [{a}]"));
    let plain = (!keep_asin || asin.is_none()).then(String::new);
    let counted = {
        let base = asin.clone().filter(|_| keep_asin).unwrap_or_default();
        (2..=MAX_COPIES).map(move |n| format!("{base} ({n})"))
    };
    plain
        .into_iter()
        .chain(asin)
        .chain(counted)
        .map(move |suffix| place(template, row, files, &suffix))
}

fn files_in(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| !e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn on_disk(base: &Path, dir: &str) -> String {
    let mut full = base.to_path_buf();
    let mut out: Vec<String> = Vec::new();
    for part in dir.split('/') {
        let mut name = part.to_string();
        if full.join(part).exists() {
            let names: Vec<String> = fs::read_dir(&full)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            if !names.contains(&name)
                && let Some(found) = names
                    .into_iter()
                    .find(|n| n.to_lowercase() == part.to_lowercase())
            {
                name = found;
            }
        }
        full.push(&name);
        out.push(name);
    }
    out.join("/")
}

fn known(base: &Path, detail: &AudiobookDetail, reader: &dyn TagReader) -> Result<Known> {
    let audio: Vec<&AudioFile> = detail.files.iter().filter(|f| f.kind == "audio").collect();
    let first = audio
        .iter()
        .min_by(|a, b| a.rel_path.cmp(&b.rel_path))
        .ok_or_else(|| Error::Invalid("It has no audio files".into()))?;
    let mut tags = reader.read(&base.join(&first.rel_path), false)?;
    if let Some(meta) = detail.files.iter().find(|f| f.kind == Kind::Meta.as_str())
        && let Ok(bytes) = fs::read(base.join(&meta.rel_path))
        && let Some(side) = sidecar::parse(&bytes)
    {
        fill(&mut tags, &side.tags);
    }
    Ok(Known {
        title: tags.album.is_some() || (audio.len() < 2 && tags.title.is_some()),
        author: !tags.authors.is_empty(),
        asin: tags.asin.is_some(),
    })
}

fn has_asin_in_name(detail: &AudiobookDetail) -> bool {
    detail.files.iter().filter(|f| f.kind == "audio").any(|f| {
        asin_in(file_name(&f.rel_path)).is_some()
            || asin_in(file_name(parent(&f.rel_path))).is_some()
    })
}

fn first_folder(dir: &str) -> Option<&str> {
    dir.split_once('/').map(|(first, _)| first)
}

fn check_tags(
    base: &Path,
    book: &mut Book,
    reader: &dyn TagReader,
) -> std::result::Result<(), String> {
    let known = known(base, &book.detail, reader)
        .map_err(|e| format!("Its tags could not be read: {e}"))?;
    if !known.title {
        return Err(NO_TITLE.into());
    }
    if !known.author
        && let Some(author) = book.detail.row.authors.first()
        && first_folder(&book.spot.dir) != Some(author)
    {
        return Err(NO_AUTHOR.into());
    }
    book.keep_asin = !known.asin && has_asin_in_name(&book.detail);
    Ok(())
}

fn recently_changed(dir: &Path) -> bool {
    let fresh = |path: &Path| {
        fs::metadata(path)
            .and_then(|m| m.modified())
            .is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < QUIET)
    };
    fresh(dir) || files_in(dir).iter().any(|name| fresh(&dir.join(name)))
}

fn free(base: &Path, dir: &str) -> bool {
    let dir = base.join(dir);
    !dir.is_file() && files_in(&dir).is_empty()
}

pub(crate) fn spot_for_files(
    template: &Template,
    base: &Path,
    from: &Path,
    detail: &AudiobookDetail,
    taken: &HashSet<String>,
    reader: &dyn TagReader,
) -> Option<Spot> {
    let known = known(from, detail, reader).ok()?;
    if !known.title {
        return None;
    }
    let keep_asin = !known.asin && has_asin_in_name(detail);
    candidates(template, &detail.row, &detail.files, keep_asin)
        .find(|spot| !taken.contains(&spot.dir.to_lowercase()) && free(base, &spot.dir))
}

pub fn template_for(store: &AudioStore, root: &AudioRoot) -> Result<Option<Template>> {
    if root.rename {
        store.template()
    } else {
        Ok(None)
    }
}

pub fn spot_for_new(
    template: &Template,
    base: &Path,
    row: &AudiobookRow,
) -> Option<(String, String)> {
    let file = AudioFile {
        rel_path: "new.m4b".into(),
        kind: "audio".into(),
        ..Default::default()
    };
    candidates(template, row, &[file], false)
        .find(|spot| free(base, &spot.dir))
        .map(|spot| {
            let name = file_name(&spot.key).to_string();
            (spot.dir, name)
        })
}

fn moves(book: &Book) -> Vec<(String, String)> {
    let extras = book
        .extras
        .iter()
        .map(|old| (old.clone(), join(&book.spot.dir, file_name(old))));
    let mut used: HashSet<String> = book
        .spot
        .files
        .iter()
        .map(|(_, new)| new.to_lowercase())
        .collect();
    book.spot
        .files
        .iter()
        .cloned()
        .chain(extras.filter(|(_, new)| used.insert(new.to_lowercase())))
        .filter(|(old, new)| old != new)
        .collect()
}

fn describe(book: &Book) -> Rename {
    let changed = || book.spot.files.iter().filter(|(old, new)| old != new);
    let (from, to) = changed()
        .next()
        .or(book.spot.files.first())
        .cloned()
        .unwrap_or_default();
    Rename {
        id: book.detail.row.id,
        title: book.detail.row.title.clone(),
        from,
        to,
        files: changed().count(),
        problem: None,
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub(crate) fn prune_empty(mut dir: &Path, stop: &Path) {
    while dir != stop && dir.starts_with(stop) {
        if fs::remove_dir(dir).is_err() {
            break;
        }
        match dir.parent() {
            Some(p) => dir = p,
            None => break,
        }
    }
}

fn undo(done: Vec<(PathBuf, PathBuf)>, base: &Path) {
    for (from, to) in done.into_iter().rev() {
        if fs::rename(&to, &from).is_ok()
            && let Some(dir) = to.parent()
        {
            prune_empty(dir, base);
        }
    }
}

fn move_files(
    base: &Path,
    id: AudiobookId,
    moves: &[(String, String)],
) -> Result<Vec<(PathBuf, PathBuf)>> {
    let mut pending: VecDeque<(PathBuf, PathBuf, bool)> = moves
        .iter()
        .map(|(old, new)| (base.join(old), base.join(new), false))
        .collect();
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let result = (|| -> Result<()> {
        let mut waited = 0;
        while let Some((from, to, aside)) = pending.pop_front() {
            if !exists(&to) {
                if let Some(dir) = to.parent() {
                    fs::create_dir_all(dir)?;
                }
                fs::rename(&from, &to)?;
                done.push((from, to));
                waited = 0;
                continue;
            }
            waited += 1;
            if waited <= pending.len() {
                pending.push_back((from, to, aside));
                continue;
            }
            if aside {
                return Err(Error::Invalid(format!("{IN_USE}: {}", to.display())));
            }
            let hidden = from.with_file_name(format!(".shelfmark-part-{id}-{}", done.len()));
            fs::rename(&from, &hidden)?;
            done.push((from, hidden.clone()));
            pending.push_back((hidden, to, true));
            waited = 0;
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(done),
        Err(e) => {
            undo(done, base);
            Err(e)
        }
    }
}

fn apply(store: &AudioStore, root: &AudioRoot, base: &Path, book: &Book) -> Result<()> {
    let id = book.detail.row.id;
    let done = move_files(base, id, &moves(book))?;
    let files: Vec<(String, String, i64)> = book
        .spot
        .files
        .iter()
        .map(|(old, new)| {
            (
                old.clone(),
                new.clone(),
                crate::transfer::mtime(&base.join(new)),
            )
        })
        .collect();
    if let Err(e) = store.relocate(id, root.id, &book.spot.key, &files) {
        undo(done, base);
        return Err(e);
    }
    prune_empty(&base.join(&book.dir), base);
    Ok(())
}

fn present_books(store: &AudioStore, root: &AudioRoot, template: &Template) -> Result<Vec<Book>> {
    let mut out = Vec::new();
    for indexed in store.indexed_books(root.id)? {
        if indexed.state != AudioState::Present {
            continue;
        }
        let detail = store.detail(indexed.id)?;
        let Some(dir) = detail
            .files
            .iter()
            .find(|f| f.kind == "audio")
            .map(|f| parent(&f.rel_path).to_string())
        else {
            continue;
        };
        out.push(Book {
            spot: place(template, &detail.row, &detail.files, ""),
            dir,
            detail,
            extras: Vec::new(),
            keep_asin: false,
        });
    }
    Ok(out)
}

fn in_place(book: &Book) -> bool {
    book.spot.files.iter().all(|(old, new)| old == new)
}

pub fn run(
    store: &AudioStore,
    root_id: i64,
    pass: Pass,
    reader: &dyn TagReader,
    cancel: &AtomicBool,
    progress: &dyn Fn(usize, usize, &str),
) -> Result<Renames> {
    let _files = store.change_files(cancel)?;
    let root = store.root(root_id)?;
    let Some(template) = template_for(store, &root)? else {
        return Err(Error::Invalid(
            "This location does not use the file name template".into(),
        ));
    };
    let base = store.root_dir(&root);
    probe_root(&base)?;
    let books = present_books(store, &root, &template)?;
    let mut out = Renames {
        total: books.len(),
        ..Default::default()
    };
    let indexed: HashSet<String> = store.indexed_files(root_id)?.into_keys().collect();
    let mut shared: HashMap<String, usize> = HashMap::new();
    for book in &books {
        *shared.entry(book.dir.clone()).or_default() += 1;
    }
    let mut taken: HashMap<String, AudiobookId> = HashMap::new();
    let (settled, rest): (Vec<Book>, Vec<Book>) = books.into_iter().partition(in_place);
    for book in settled.iter().chain(&rest) {
        if book.spot.dir == book.dir {
            taken
                .entry(book.dir.to_lowercase())
                .or_insert(book.detail.row.id);
        }
    }

    let mut moving = Vec::new();
    let total = rest.len();
    for (i, mut book) in rest.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            return Ok(out);
        }
        progress(i, total, &book.detail.row.title);
        let full = base.join(&book.dir);
        let quiet = pass != Pass::AfterScan || !recently_changed(&full);
        let others: Vec<String> = files_in(&full)
            .iter()
            .map(|name| join(&book.dir, name))
            .filter(|rel| !indexed.contains(rel))
            .collect();
        let is_audio = |rel: &String| kind_of(&split_ext(file_name(rel)).1) == Some(Kind::Audio);
        let problem = if !quiet {
            Some(None)
        } else if others.iter().any(is_audio) {
            Some(Some(OTHER_AUDIO.to_string()))
        } else {
            check_tags(&base, &mut book, reader).err().map(Some)
        };
        if let Some(problem) = problem {
            taken
                .entry(book.dir.to_lowercase())
                .or_insert(book.detail.row.id);
            if problem.is_some() {
                out.renames.push(Rename {
                    problem,
                    ..describe(&book)
                });
            }
            continue;
        }
        if !book.dir.is_empty() && shared.get(&book.dir) == Some(&1) {
            book.extras = others;
            if full.join(ORIGINALS).is_dir() {
                book.extras.push(join(&book.dir, ORIGINALS));
            }
        }
        moving.push(book);
    }

    let movable: HashSet<String> = moving
        .iter()
        .flat_map(|b| b.detail.files.iter().map(|f| &f.rel_path).chain(&b.extras))
        .cloned()
        .collect();
    let mut queue = VecDeque::new();
    for mut book in moving {
        let id = book.detail.row.id;
        let found = candidates(
            &template,
            &book.detail.row,
            &book.detail.files,
            book.keep_asin,
        )
        .find(|spot| {
            let owner = taken.get(&spot.dir.to_lowercase());
            owner.is_none_or(|o| *o == id)
                && files_in(&base.join(&spot.dir))
                    .iter()
                    .all(|name| movable.contains(&join(&spot.dir, name)))
        });
        let Some(spot) = found else {
            out.renames.push(Rename {
                problem: Some(NO_NAME.into()),
                ..describe(&book)
            });
            continue;
        };
        taken.insert(spot.dir.to_lowercase(), id);
        let real = on_disk(&base, &spot.dir);
        book.spot = if real == spot.dir {
            spot
        } else {
            let moved = |path: &String| format!("{real}{}", &path[spot.dir.len()..]);
            Spot {
                key: moved(&spot.key),
                files: spot
                    .files
                    .iter()
                    .map(|(old, new)| (old.clone(), moved(new)))
                    .collect(),
                dir: real,
            }
        };
        if !in_place(&book) {
            queue.push_back(book);
        }
    }

    if pass == Pass::Check {
        out.renames.extend(queue.iter().map(describe));
        return Ok(out);
    }
    let total = queue.len();
    let mut waited = 0;
    let mut done = 0;
    while let Some(book) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            break;
        }
        let own: HashSet<&String> = book
            .detail
            .files
            .iter()
            .map(|f| &f.rel_path)
            .chain(&book.extras)
            .collect();
        let blocked = files_in(&base.join(&book.spot.dir))
            .iter()
            .any(|name| !own.contains(&join(&book.spot.dir, name)));
        if blocked && waited < queue.len() {
            waited += 1;
            queue.push_back(book);
            continue;
        }
        waited = 0;
        done += 1;
        progress(done, total, &book.detail.row.title);
        let problem = if blocked {
            Some(format!("{IN_USE}: {}", book.spot.dir))
        } else {
            apply(store, &root, &base, &book)
                .err()
                .map(|e| e.to_string())
        };
        out.renames.push(Rename {
            problem,
            ..describe(&book)
        });
    }
    Ok(out)
}

pub fn samples(store: &AudioStore, template: &Template, count: usize) -> Result<Vec<Rename>> {
    let rows = store.list(0)?;
    let here = || {
        rows.iter()
            .rev()
            .filter(|r| r.root_id.is_some() && r.state == AudioState::Present)
    };
    let wanted: [&dyn Fn(&AudiobookRow) -> bool; 4] = [
        &|r| r.series.is_some(),
        &|r| r.series.is_none(),
        &|r| r.file_count > 1,
        &|_| true,
    ];
    let mut picked: Vec<&AudiobookRow> = Vec::new();
    while picked.len() < count {
        let before = picked.len();
        for wanted in wanted {
            let new = |r: &&AudiobookRow| wanted(r) && !picked.iter().any(|p| p.id == r.id);
            if let Some(row) = here().find(new) {
                picked.push(row);
            }
        }
        if picked.len() == before {
            break;
        }
    }
    picked.truncate(count);
    picked
        .into_iter()
        .map(|row| {
            let detail = store.detail(row.id)?;
            let spot = place(template, &detail.row, &detail.files, "");
            Ok(describe(&Book {
                dir: String::new(),
                spot,
                detail,
                extras: Vec::new(),
                keep_asin: false,
            }))
        })
        .collect()
}
