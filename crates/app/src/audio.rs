use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use shelfmark_audio::duplicates;
use shelfmark_audio::rename::{self, Pass};
use shelfmark_audio::transfer::{self, Dest, Mode, TransferPlan, TransferSummary, Verify};
use shelfmark_audio::{AudioStore, Issue, LoftyReader, NewRoot, RootPatch, ScanSummary, scan};
use shelfmark_model::*;

use crate::jobs::{End, Job, Reporter};
use crate::state::{AppState, OpenLibrary};
use crate::{R, e};

const LIBRARY_ROOT: &str = "Audiobooks";

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioStatus {
    roots: Vec<RootInfo>,
    audiobooks: u32,
    issues: Vec<IssueInfo>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RootInfo {
    #[serde(flatten)]
    root: AudioRoot,
    available: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IssueInfo {
    #[serde(flatten)]
    issue: Issue,
    set: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RootUpdate {
    path: Option<String>,
    managed: Option<bool>,
    layout: Option<AudioLayout>,
    label: Option<String>,
    enabled: Option<bool>,
    rename: Option<bool>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    book: BookSummary,
    manual: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    book: BookSummary,
    score: f32,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudiobookInfo {
    #[serde(flatten)]
    detail: AudiobookDetail,
    location: Option<String>,
    link: Option<LinkInfo>,
    candidates: Vec<Candidate>,
}

pub fn available(state: &AppState, store: &AudioStore, root: &AudioRoot) -> bool {
    let dir = store.root_dir(root);
    (root.in_library || dir.is_absolute()) && usable(state, store, root).is_ok()
}

fn status(state: &AppState, store: &AudioStore) -> R<AudioStatus> {
    let roots = store.roots().map_err(e)?;
    Ok(AudioStatus {
        audiobooks: roots
            .iter()
            .filter(|r| r.enabled)
            .map(|r| r.audiobooks)
            .sum(),
        roots: roots
            .into_iter()
            .map(|mut root| {
                let available = available(state, store, &root);
                if !root.in_library {
                    root.path = store.root_dir(&root).to_string_lossy().into_owned();
                }
                RootInfo { root, available }
            })
            .collect(),
        issues: store
            .issues()
            .map_err(e)?
            .into_iter()
            .map(|issue| IssueInfo {
                set: (issue.kind == "duplicate")
                    .then(|| duplicates::set_key(issue.root_id, &issue.path))
                    .flatten(),
                issue,
            })
            .collect(),
    })
}

pub fn usable(state: &AppState, store: &AudioStore, root: &AudioRoot) -> R<()> {
    match &state.hosted {
        Some(policy) => policy.usable(&store.root_dir(root)),
        None => Ok(()),
    }
}

fn usable_id(state: &AppState, store: &AudioStore, id: i64) -> R<()> {
    usable(state, store, &store.root(id).map_err(e)?)
}

fn transferable(state: &AppState, plan: &TransferPlan) -> R<()> {
    let Some(policy) = &state.hosted else {
        return Ok(());
    };
    policy.usable(&plan.dest_root)?;
    for item in plan.items.iter().filter(|i| i.skip.is_none()) {
        policy.usable(&item.src_root)?;
    }
    Ok(())
}

pub fn unavailable(state: &AppState) -> Vec<String> {
    let Ok(open) = state.current() else {
        return Vec::new();
    };
    open.audio
        .roots()
        .unwrap_or_default()
        .iter()
        .filter_map(|root| usable(state, &open.audio, root).err())
        .collect()
}

pub fn audio_status(state: &AppState) -> R<AudioStatus> {
    status(state, &state.current()?.audio)
}

pub fn audio_add_root(state: &AppState, path: Option<String>, in_library: bool) -> R<AudioRoot> {
    let open = state.current()?;
    let new = if in_library {
        let dir = open.library.dir().join(LIBRARY_ROOT);
        std::fs::create_dir_all(&dir).map_err(e)?;
        NewRoot {
            path: LIBRARY_ROOT.into(),
            in_library: true,
            managed: true,
            layout: AudioLayout::AuthorTitle,
            label: None,
        }
    } else {
        let path = path.ok_or("No folder was chosen")?;
        if !PathBuf::from(&path).is_dir() {
            return Err(format!("Not a folder: {path}"));
        }
        let taken = open.audio.roots().map_err(e)?.iter().any(|root| {
            open.audio.root_dir(root) == PathBuf::from(&path)
        });
        if taken {
            return Err(format!("location already added: {path}"));
        }
        state.set_audio_folder(&path, None)?;
        NewRoot {
            path,
            ..Default::default()
        }
    };
    open.audio.add_root(&new).map_err(e)
}

pub fn audio_locate_root(state: &AppState, id: i64, path: String) -> R<()> {
    let open = state.current()?;
    let root = open.audio.root(id).map_err(e)?;
    if root.in_library {
        return Err("This location is inside the library folder".into());
    }
    let dir = PathBuf::from(&path);
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(format!("Not a folder: {path}"));
    }
    let taken = open
        .audio
        .roots()
        .map_err(e)?
        .iter()
        .any(|other| other.id != id && open.audio.root_dir(other) == dir);
    if taken {
        return Err(format!("location already added: {path}"));
    }
    let files = open.audio.indexed_files(id).map_err(e)?;
    if !files.is_empty() && !files.keys().any(|file| dir.join(file).is_file()) {
        return Err(format!(
            "None of this location's audiobooks are in {path}. Choose the folder that holds the same files."
        ));
    }
    state.set_audio_folder(&root.path, Some(&path))
}

pub fn audio_update_root(state: &AppState, id: i64, patch: RootUpdate) -> R<AudioRoot> {
    let patch = RootPatch {
        path: patch.path,
        managed: patch.managed,
        layout: patch.layout,
        label: patch
            .label
            .map(|l| Some(l).filter(|l| !l.trim().is_empty())),
        enabled: patch.enabled,
        rename: patch.rename,
    };
    state.current()?.audio.update_root(id, &patch).map_err(e)
}

pub fn audio_remove_root(state: &AppState, id: i64) -> R<()> {
    let open = state.current()?;
    open.audio.remove_root(id).map_err(e)?;
    let _ = open.forget_gone_audiobooks();
    Ok(())
}

pub fn audio_forget_missing(state: &AppState, id: i64) -> R<u32> {
    let open = state.current()?;
    let forgotten = open.audio.forget_missing(id).map_err(e)?;
    let _ = open.forget_gone_audiobooks();
    Ok(forgotten)
}

pub fn audio_issue_copies(
    state: &AppState,
    root_id: i64,
    path: String,
) -> R<Vec<duplicates::Copy>> {
    let open = state.current()?;
    usable_id(state, &open.audio, root_id)?;
    duplicates::copies(&open.audio, root_id, &path, &LoftyReader).map_err(e)
}

pub fn audio_issue_pick(state: &AppState, root_id: i64, path: String) -> R<()> {
    let open = state.current()?;
    usable_id(state, &open.audio, root_id)?;
    let others = duplicates::siblings(&open.audio, root_id, &path).map_err(e)?;
    if !others.contains(&path) {
        return Err(format!("File is not reachable: {path}"));
    }
    open.audio.set_pick(root_id, &path, &others).map_err(e)
}

pub fn audio_issue_ignore(state: &AppState, root_id: i64, paths: Vec<String>) -> R<()> {
    let open = state.current()?;
    usable_id(state, &open.audio, root_id)?;
    open.audio.ignore_issues(root_id, &paths).map_err(e)
}

pub fn audio_issue_delete(state: &AppState, root_id: i64, path: String) -> R<()> {
    let open = state.current()?;
    usable_id(state, &open.audio, root_id)?;
    let copies = duplicates::siblings(&open.audio, root_id, &path).map_err(e)?;
    if !copies.contains(&path) {
        return Err(format!("File is not reachable: {path}"));
    }
    if copies.len() < 2 {
        return Err("This is the only copy of the audiobook, it was not deleted".into());
    }
    std::fs::remove_file(duplicates::resolve(&open.audio, root_id, &path).map_err(e)?).map_err(e)
}

pub fn audio_issue_file(state: &AppState, root_id: i64, path: &str) -> R<PathBuf> {
    let open = state.current()?;
    usable_id(state, &open.audio, root_id)?;
    let full = duplicates::resolve(&open.audio, root_id, path).map_err(e)?;
    if !full.exists() {
        return Err(format!("File is not reachable: {}", full.display()));
    }
    Ok(full)
}

fn follow_template(
    store: &AudioStore,
    root: i64,
    reporter: &Reporter,
    cancel: &AtomicBool,
) -> u32 {
    let wanted = store.root(root).and_then(|r| rename::template_for(store, &r));
    if !matches!(wanted, Ok(Some(_))) {
        return 0;
    }
    let result = rename::run(
        store,
        root,
        Pass::AfterScan,
        &LoftyReader,
        cancel,
        &|done, total, title| {
            reporter.progress("renaming", done as u64, total as u64, Some(title.to_string()));
        },
    );
    result.map_or(0, |found| {
        found.renames.iter().filter(|r| r.problem.is_none()).count() as u32
    })
}

pub fn audio_scan(state: &AppState, root_ids: Option<Vec<i64>>) -> R<Job<ScanSummary>> {
    let open: Arc<OpenLibrary> = state.current()?;
    let roots: Vec<i64> = match root_ids {
        Some(ids) => ids,
        None => open
            .audio
            .roots()
            .map_err(e)?
            .into_iter()
            .filter(|r| r.enabled)
            .map(|r| r.id)
            .collect(),
    };
    for &root in &roots {
        usable_id(state, &open.audio, root)?;
    }
    Ok(Box::new(move |reporter, cancel| {
        let mut total = ScanSummary {
            complete: true,
            ..Default::default()
        };
        for root in roots {
            let result = scan(&open.audio, root, &LoftyReader, cancel, &|p| {
                reporter.progress(p.phase, p.done as u64, p.total as u64, p.current);
            });
            match result {
                Ok(s) => {
                    total.audiobooks += s.audiobooks;
                    total.added += s.added;
                    total.updated += s.updated;
                    total.unchanged += s.unchanged;
                    total.missing += s.missing;
                    total.issues += s.issues;
                    total.complete &= s.complete;
                    total.renamed += follow_template(&open.audio, root, reporter, cancel);
                }
                Err(shelfmark_audio::Error::Cancelled) => return End::Cancelled,
                Err(err) => return End::Failed(err.to_string()),
            }
        }
        End::Done(total)
    }))
}

pub fn audiobook(state: &AppState, user: i64, id: AudiobookId) -> R<AudiobookInfo> {
    let open = state.current()?;
    let mut detail = open.audio.detail_for(user, id).map_err(e)?;
    fill_chapters(state, &open, &mut detail);
    let location = match detail.row.root_id {
        Some(root) => open.audio.root(root).ok().map(|r| {
            let base = open.audio.root_dir(&r);
            match detail.dir.as_deref() {
                Some(d) if !d.is_empty() => base.join(d),
                _ => base,
            }
            .to_string_lossy()
            .into_owned()
        }),
        None => None,
    };
    let view = open.audio.view(user);
    let pairs = open.library.audio_pairs(&view).map_err(e)?;
    let link = match pairs.get(&id) {
        Some(&(book, manual)) => open.library.get_book(book).ok().map(|b| LinkInfo {
            book: b.summary,
            manual,
        }),
        None => None,
    };
    let candidates = if link.is_some() {
        Vec::new()
    } else {
        open.library
            .audio_candidates(id, &view)
            .map_err(e)?
            .into_iter()
            .map(|(book, score)| Candidate { book, score })
            .collect()
    };
    Ok(AudiobookInfo {
        detail,
        location,
        link,
        candidates,
    })
}

pub(crate) fn fill_chapters(state: &AppState, open: &OpenLibrary, detail: &mut AudiobookDetail) {
    if !detail.chapters.is_empty() || detail.row.state != AudioState::Present {
        return;
    }
    let mut audio = detail.files.iter().filter(|f| f.kind == "audio");
    let (Some(file), None) = (audio.next(), audio.next()) else {
        return;
    };
    let Some(root) = detail.row.root_id.and_then(|r| open.audio.root(r).ok()) else {
        return;
    };
    if open.audio.has_chapters(detail.row.id).unwrap_or(true)
        || usable(state, &open.audio, &root).is_err()
    {
        return;
    }
    let path = open.audio.root_dir(&root).join(&file.rel_path);
    if !path.is_file() {
        return;
    }
    detail.chapters = shelfmark_audio::tags::embedded_chapters(&path);
    let _ = open.audio.set_chapters(detail.row.id, &detail.chapters);
}

pub fn audio_link(state: &AppState, audiobook_id: AudiobookId, book_id: BookId) -> R<()> {
    let open = state.current()?;
    let uuid = open.library.book_uuid(book_id).map_err(e)?;
    open.audio
        .clear_links_for_audiobook(audiobook_id)
        .map_err(e)?;
    open.audio
        .set_link(audiobook_id, book_id, Some(&uuid), LinkState::Manual)
        .map_err(e)
}

pub fn audio_unlink(state: &AppState, audiobook_id: AudiobookId, book_id: BookId) -> R<()> {
    let open = state.current()?;
    let uuid = open.library.book_uuid(book_id).ok();
    open.audio
        .set_link(audiobook_id, book_id, uuid.as_deref(), LinkState::Rejected)
        .map_err(e)
}

pub fn audio_reset_link(state: &AppState, audiobook_id: AudiobookId) -> R<()> {
    state
        .current()?
        .audio
        .clear_links_for_audiobook(audiobook_id)
        .map_err(e)
}

pub fn audiobook_files(state: &AppState, id: AudiobookId) -> R<Vec<PathBuf>> {
    let open = state.current()?;
    let detail = open.audio.detail(id).map_err(e)?;
    let root = detail
        .row
        .root_id
        .ok_or("This audiobook has not been downloaded")?;
    let root = open.audio.root(root).map_err(e)?;
    usable(state, &open.audio, &root)?;
    let base = open.audio.root_dir(&root);
    let paths: Vec<PathBuf> = detail
        .files
        .iter()
        .filter(|f| f.kind == "audio")
        .map(|f| base.join(&f.rel_path))
        .collect();
    let first = paths.first().ok_or("This audiobook has no files")?;
    if !first.exists() {
        return Err(format!("File is not reachable: {}", first.display()));
    }
    Ok(paths)
}

pub fn audiobook_file(state: &AppState, user: i64, id: AudiobookId, n: usize) -> R<PathBuf> {
    if !state.current()?.audio.visible(user, id).map_err(e)? {
        return Err(format!("No such audiobook: {id}"));
    }
    audiobook_files(state, id)?
        .into_iter()
        .nth(n)
        .ok_or_else(|| format!("The audiobook has no file {n}"))
}

fn destination(root_id: Option<i64>, folder: Option<String>) -> R<Dest> {
    match (root_id, folder) {
        (Some(id), _) => Ok(Dest::Root(id)),
        (None, Some(f)) if !f.trim().is_empty() => Ok(Dest::Folder(PathBuf::from(f))),
        _ => Err("No destination was chosen".into()),
    }
}

pub fn audio_transfer_plan(
    state: &AppState,
    ids: Vec<AudiobookId>,
    dest_root_id: Option<i64>,
    dest_folder: Option<String>,
) -> R<TransferPlan> {
    let open = state.current()?;
    let plan =
        transfer::plan(&open.audio, &ids, &destination(dest_root_id, dest_folder)?).map_err(e)?;
    transferable(state, &plan)?;
    Ok(plan)
}

pub fn audio_transfer(
    state: &AppState,
    ids: Vec<AudiobookId>,
    dest_root_id: Option<i64>,
    dest_folder: Option<String>,
    mode: Mode,
    verify: Verify,
) -> R<Job<TransferSummary>> {
    let open: Arc<OpenLibrary> = state.current()?;
    let plan =
        transfer::plan(&open.audio, &ids, &destination(dest_root_id, dest_folder)?).map_err(e)?;
    transferable(state, &plan)?;
    Ok(Box::new(move |reporter, cancel| {
        let result = transfer::run(&open.audio, &plan, mode, verify, cancel, &|p| {
            reporter.progress("copying", p.done_bytes, p.total_bytes, p.current);
        });
        match result {
            Ok(summary) => {
                if mode == Mode::Copy
                    && summary.done > 0
                    && let Some(root) = dest_root_id
                {
                    let _ = scan(&open.audio, root, &LoftyReader, cancel, &|p| {
                        reporter.progress(p.phase, p.done as u64, p.total as u64, p.current);
                    });
                }
                End::Done(summary)
            }
            Err(err) => End::Failed(err.to_string()),
        }
    }))
}
