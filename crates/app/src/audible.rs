use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use ring::rand::{SecureRandom, SystemRandom};
use schemars::JsonSchema;
use serde::Serialize;
use shelfmark_audible::{
    Account, MAX_ACCOUNTS_FILE, Pending, default_libation_path, fetch_cover, fetch_email,
    fetch_library, load_libation, merge_accounts, parse_libation, read_libation, register,
    register_at, remove_account, set_email,
};
use shelfmark_audio::{AudioStore, RemoteBook};
use shelfmark_model::AudiobookId;

use crate::audible_download::{self as download, Busy, Live, NO_FOLDER, block_on};
use crate::audio::{available, usable};
use crate::jobs::{End, Job};
use crate::state::{AppState, OpenLibrary};
use crate::{R, e, lock};

const SOURCE: &str = "audible_source";
const LAST_SYNC: &str = "audible_last_sync";
const LOGIN_LIFETIME: Duration = Duration::from_secs(15 * 60);
const MAX_LOGINS: usize = 3;
const LOGIN_EXPIRED: &str = "The sign-in expired. Start again.";

pub(crate) struct PendingLogin {
    user: i64,
    started: Instant,
    pending: Pending,
}

impl PendingLogin {
    pub(crate) fn owned_by(&self, user: i64) -> bool {
        self.user == user
    }

    fn expired(&self) -> bool {
        self.started.elapsed() >= LOGIN_LIFETIME
    }
}

#[derive(Serialize, JsonSchema)]
pub struct LoginStart {
    id: String,
    url: String,
    landing: String,
}

#[derive(Serialize, Clone, Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudibleAccount {
    key: String,
    name: String,
    email: Option<String>,
    label: String,
    locale: String,
    problem: Option<String>,
}

#[derive(Serialize, Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudibleStatus {
    source: Option<String>,
    detected: Option<String>,
    accounts: Vec<AudibleAccount>,
    error: Option<String>,
    last_sync: Option<String>,
    titles: u32,
    not_downloaded: u32,
    imported: bool,
}

#[derive(Serialize, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    accounts: u32,
    titles: u32,
    added: u32,
    removed: u32,
    failed: Vec<SyncFailure>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct SyncFailure {
    name: String,
    message: String,
}

pub(crate) fn setting(name: &str, user: i64) -> String {
    match user {
        0 => name.to_string(),
        user => format!("{name}:{user}"),
    }
}

fn libation(state: &AppState) -> Option<PathBuf> {
    match state.hosted {
        Some(_) => None,
        None => default_libation_path(),
    }
}

fn describe(a: &Account) -> AudibleAccount {
    AudibleAccount {
        key: a.key.clone(),
        name: a.name.clone(),
        email: a.email.clone(),
        label: a.label(),
        locale: a.locale.clone(),
        problem: a.problem.clone(),
    }
}

fn import(from: &Path, to: &Path) -> R<()> {
    if from == to {
        return Ok(());
    }
    let text = read_libation(from).map_err(e)?;
    if parse_libation(&text).map_err(e)?.is_empty() {
        return Err("Libation has no accounts".into());
    }
    write_private(to, text.as_bytes())
}

pub(crate) fn write_private(to: &Path, bytes: &[u8]) -> R<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(e)?;
    }
    let tmp = to.with_extension("json.tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp).map_err(e)?;
    file.write_all(bytes).map_err(e)?;
    file.sync_all().map_err(e)?;
    drop(file);
    std::fs::rename(&tmp, to).map_err(e)
}

fn described(state: &AppState, path: &Path) -> R<Vec<AudibleAccount>> {
    let stamp = std::fs::metadata(path)
        .and_then(|m| Ok((m.modified()?, m.len())))
        .ok();
    if let Some(stamp) = stamp
        && let Some((seen, list)) = lock(&state.seen).get(path)
        && *seen == stamp
    {
        return list.clone();
    }
    let list = load_libation(path)
        .map(|accounts| accounts.iter().map(describe).collect())
        .map_err(e);
    if let Some(stamp) = stamp {
        lock(&state.seen).insert(path.to_path_buf(), (stamp, list.clone()));
    }
    list
}

fn status(state: &AppState, store: &AudioStore, user: i64) -> R<AudibleStatus> {
    let own = state.audible_file(user);
    let mut source = store.setting(&setting(SOURCE, user)).map_err(e)?;
    if let Some(path) = &source
        && Path::new(path) != own
        && import(Path::new(path), &own).is_ok()
    {
        lock(&state.seen).remove(&own);
        let moved = own.to_string_lossy().into_owned();
        store
            .set_setting(&setting(SOURCE, user), Some(&moved))
            .map_err(e)?;
        source = Some(moved);
    }
    let (accounts, error) = match &source {
        Some(path) => match described(state, Path::new(path)) {
            Ok(list) => (list, None),
            Err(err) => (Vec::new(), Some(err)),
        },
        None => (Vec::new(), None),
    };
    for account in &accounts {
        store
            .label_remote(user, &account.key, &account.label)
            .map_err(e)?;
    }
    Ok(AudibleStatus {
        imported: source.as_deref().map(Path::new) == Some(own.as_path()),
        source,
        detected: libation(state)
            .or_else(|| own.is_file().then_some(own))
            .map(|p| p.to_string_lossy().into_owned()),
        accounts,
        error,
        last_sync: store.setting(&setting(LAST_SYNC, user)).map_err(e)?,
        titles: store.remote_count(user).map_err(e)?,
        not_downloaded: store.remote_missing_count(user).map_err(e)?,
    })
}

pub fn audible_status(state: &AppState, user: i64) -> R<AudibleStatus> {
    status(state, &state.current()?.audio, user)
}

pub fn audible_connect(state: &AppState, user: i64, path: Option<String>) -> R<AudibleStatus> {
    let open = state.current()?;
    let own = state.audible_file(user);
    let path = path
        .map(PathBuf::from)
        .or_else(|| libation(state))
        .or_else(|| own.is_file().then(|| own.clone()))
        .ok_or("No Libation accounts file was found")?;
    import(&path, &own)?;
    lock(&state.seen).remove(&own);
    open.audio
        .set_setting(&setting(SOURCE, user), Some(&own.to_string_lossy()))
        .map_err(e)?;
    status(state, &open.audio, user)
}

pub fn audible_login_start(state: &AppState, user: i64, locale: String) -> R<LoginStart> {
    let pending = Pending::new(&locale).map_err(e)?;
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Could not create a secure random number")?;
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let started = LoginStart {
        id: id.clone(),
        url: pending.url(),
        landing: pending.landing(),
    };
    let mut logins = lock(&state.logins);
    logins.retain(|_, login| !login.expired());
    while logins.values().filter(|l| l.user == user).count() >= MAX_LOGINS {
        let oldest = logins
            .iter()
            .filter(|(_, l)| l.user == user)
            .min_by_key(|(_, l)| l.started)
            .map(|(id, _)| id.clone());
        match oldest {
            Some(oldest) => logins.remove(&oldest),
            None => break,
        };
    }
    logins.insert(
        id,
        PendingLogin {
            user,
            started: Instant::now(),
            pending,
        },
    );
    Ok(started)
}

pub async fn audible_login_finish(
    state: &AppState,
    user: i64,
    id: String,
    redirect: String,
) -> R<AudibleStatus> {
    finish_login(state, user, &id, &redirect, None).await
}

async fn finish_login(
    state: &AppState,
    user: i64,
    id: &str,
    redirect: &str,
    base: Option<&str>,
) -> R<AudibleStatus> {
    let open = state.current()?;
    let pending = {
        let mut logins = lock(&state.logins);
        logins.retain(|_, login| !login.expired());
        logins
            .get(id)
            .filter(|login| login.user == user)
            .map(|login| login.pending.clone())
            .ok_or(LOGIN_EXPIRED)?
    };
    let code = pending.authorization_code(redirect).map_err(e)?;
    let registered = match base {
        Some(base) => register_at(base, &pending, &code).await,
        None => register(&pending, &code).await,
    };
    if !matches!(registered, Err(shelfmark_audible::Error::Unavailable(_))) {
        lock(&state.logins).remove(id);
    }
    let mut registered = registered.map_err(e)?;
    let profile = match base {
        Some(base) => base.to_string(),
        None => pending.register_url(),
    };
    registered.add_email(&profile).await;
    store_login(state, &open.audio, user, &registered.entry).map_err(|reason| {
        format!(
            "Amazon registered Shelfmark, but saving the sign-in failed: {reason}. Start again; you can remove the extra device in your Amazon account's device list."
        )
    })?;
    status(state, &open.audio, user)
}

fn store_login(
    state: &AppState,
    store: &AudioStore,
    user: i64,
    entry: &serde_json::Value,
) -> R<()> {
    let _saving = lock(&state.saving);
    let own = state.audible_file(user);
    let source = store.setting(&setting(SOURCE, user)).map_err(e)?;
    let live = source
        .as_deref()
        .map(Path::new)
        .filter(|path| *path != own)
        .and_then(|path| read_libation(path).ok());
    let existing = match live {
        Some(text) => text,
        None if own.is_file() => read_libation(&own).map_err(e)?,
        None => String::new(),
    };
    let merged = merge_accounts(&existing, entry).map_err(e)?;
    if merged.len() as u64 > MAX_ACCOUNTS_FILE {
        return Err("There are too many Audible accounts saved to add another".into());
    }
    write_private(&own, merged.as_bytes())?;
    lock(&state.seen).remove(&own);
    store
        .set_setting(&setting(SOURCE, user), Some(&own.to_string_lossy()))
        .map_err(e)
}

pub fn audible_remove_account(state: &AppState, user: i64, key: String) -> R<AudibleStatus> {
    let open = state.current()?;
    let remaining = {
        let _saving = lock(&state.saving);
        let own = state.audible_file(user);
        let source = open.audio.setting(&setting(SOURCE, user)).map_err(e)?;
        let live = source
            .as_deref()
            .map(Path::new)
            .filter(|path| *path != own)
            .and_then(|path| read_libation(path).ok());
        let existing = match live {
            Some(text) => text,
            None if own.is_file() => read_libation(&own).map_err(e)?,
            None => return Err("Audible is not connected".into()),
        };
        let kept = remove_account(&existing, &key)
            .map_err(e)?
            .ok_or("This Audible account is not saved.")?;
        write_private(&own, kept.as_bytes())?;
        lock(&state.seen).remove(&own);
        open.audio
            .set_setting(&setting(SOURCE, user), Some(&own.to_string_lossy()))
            .map_err(e)?;
        parse_libation(&kept)
            .map_err(e)?
            .into_iter()
            .map(|a| a.key)
            .collect::<Vec<_>>()
    };
    open.audio.prune_remote(user, &remaining).map_err(e)?;
    let _ = open.forget_gone_audiobooks();
    status(state, &open.audio, user)
}

pub fn audible_login_cancel(state: &AppState, user: i64, id: String) {
    let mut logins = lock(&state.logins);
    if logins.get(&id).is_some_and(|login| login.user == user) {
        logins.remove(&id);
    }
}

pub fn audible_disconnect(state: &AppState, user: i64) -> R<AudibleStatus> {
    let open = state.current()?;
    forget(&open, user)?;
    let _ = open.forget_gone_audiobooks();
    status(state, &open.audio, user)
}

pub(crate) fn forget(open: &OpenLibrary, user: i64) -> R<()> {
    open.audio
        .set_settings(&[
            (&setting(SOURCE, user), None),
            (&setting(LAST_SYNC, user), None),
        ])
        .map_err(e)?;
    open.audio.clear_remote(user).map_err(e)?;
    Ok(())
}

fn save_email(state: &AppState, user: i64, key: &str, email: &str) -> R<()> {
    let _saving = lock(&state.saving);
    let own = state.audible_file(user);
    let text = read_libation(&own).map_err(e)?;
    if let Some(updated) = set_email(&text, key, email).map_err(e)? {
        write_private(&own, updated.as_bytes())?;
        lock(&state.seen).remove(&own);
    }
    Ok(())
}

pub fn audible_sync(state: &Arc<AppState>, user: i64) -> R<Job<SyncSummary>> {
    let open: Arc<OpenLibrary> = state.current()?;
    let source = open
        .audio
        .setting(&setting(SOURCE, user))
        .map_err(e)?
        .ok_or("Audible is not connected")?;
    let accounts = load_libation(&PathBuf::from(source)).map_err(e)?;
    let state = state.clone();
    Ok(Box::new(move |reporter, cancel| {
        let mut summary = SyncSummary::default();
        let mut cancelled = false;
        let keys: Vec<String> = accounts.iter().map(|a| a.key.clone()).collect();
        match open.audio.prune_remote(user, &keys) {
            Ok(removed) => summary.removed += removed,
            Err(err) => summary.failed.push(SyncFailure {
                name: "Audible".into(),
                message: err.to_string(),
            }),
        }
        for account in &accounts {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let fetched = block_on(fetch_library(account, cancel, &|n| {
                reporter.progress("library", n as u64, 0, Some(account.name.clone()));
            }));
            let books = match fetched {
                Ok(b) => b,
                Err(shelfmark_audible::Error::Cancelled) => {
                    cancelled = true;
                    break;
                }
                Err(err) => {
                    summary.failed.push(SyncFailure {
                        name: account.name.clone(),
                        message: err.to_string(),
                    });
                    continue;
                }
            };
            if account.email.is_none()
                && let Ok(Some(email)) = block_on(async { Ok(fetch_email(account).await) })
            {
                let _ = save_email(&state, user, &account.key, &email);
            }
            let covers: HashMap<&str, &str> = books
                .iter()
                .filter_map(|b| Some((b.asin.as_str(), b.cover_url.as_deref()?)))
                .collect();
            let rows: Vec<RemoteBook> = books
                .iter()
                .map(|b| RemoteBook {
                    asin: b.asin.clone(),
                    title: b.title.clone(),
                    subtitle: b.subtitle.clone(),
                    authors: b.authors.clone(),
                    narrators: b.narrators.clone(),
                    series: b.series.clone(),
                    series_index: b.series_index,
                    publisher: b.publisher.clone(),
                    language: b.language.clone(),
                    release_date: b.release_date.clone(),
                    duration_ms: b.duration_ms,
                    description: b.description.clone(),
                    added: b.purchase_date.clone(),
                })
                .collect();
            let synced = match open.audio.sync_remote(user, &account.key, &rows) {
                Ok(s) => s,
                Err(err) => {
                    summary.failed.push(SyncFailure {
                        name: account.name.clone(),
                        message: err.to_string(),
                    });
                    continue;
                }
            };
            let _ = open
                .audio
                .label_remote(user, &account.key, &account.label());
            summary.accounts += 1;
            summary.titles += synced.total;
            summary.added += synced.added;
            summary.removed += synced.removed;
            let total = synced.without_cover.len() as u64;
            for (i, (id, asin)) in synced.without_cover.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    cancelled = true;
                    break;
                }
                reporter.progress("covers", i as u64 + 1, total, Some(account.name.clone()));
                let Some(url) = covers.get(asin.as_str()) else {
                    continue;
                };
                if let Some(bytes) = block_on(async { Ok(fetch_cover(url).await) })
                    .ok()
                    .flatten()
                    && let Some(thumb) = shelfmark_audio::scan::thumbnail(&bytes)
                {
                    let _ = open.audio.set_cover(*id, &thumb, "audible", 0);
                }
            }
        }
        if summary.removed > 0 {
            let _ = open.forget_gone_audiobooks();
        }
        if !cancelled {
            let now = shelfmark_audio::scan::iso(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs() as i64),
            );
            let _ = open
                .audio
                .set_setting(&setting(LAST_SYNC, user), Some(&now));
        }
        if cancelled {
            End::Cancelled
        } else {
            End::Done(summary)
        }
    }))
}

pub fn audible_download_target(state: &AppState) -> R<download::DownloadTarget> {
    let open = state.current()?;
    checked(state, &open.audio, download::target(&open.audio)?)
}

pub fn audible_set_download_target(state: &AppState, root_id: i64) -> R<download::DownloadTarget> {
    let open = state.current()?;
    usable(state, &open.audio, &open.audio.root(root_id).map_err(e)?)?;
    checked(
        state,
        &open.audio,
        download::set_target(&open.audio, root_id)?,
    )
}

fn checked(
    state: &AppState,
    store: &AudioStore,
    mut target: download::DownloadTarget,
) -> R<download::DownloadTarget> {
    for choice in &mut target.choices {
        choice.available = available(state, store, &store.root(choice.root_id).map_err(e)?);
    }
    Ok(target)
}

pub fn audible_download(
    state: &Arc<AppState>,
    user: i64,
    ids: Vec<AudiobookId>,
) -> R<Job<download::Summary>> {
    let open: Arc<OpenLibrary> = state.current()?;
    let root = download::chosen_root(&open.audio)?.ok_or(NO_FOLDER)?;
    usable(state, &open.audio, &root)?;
    shelfmark_audio::scan::probe_root(&open.audio.root_dir(&root)).map_err(e)?;
    let source = open
        .audio
        .setting(&setting(SOURCE, user))
        .map_err(e)?
        .ok_or("Audible is not connected")?;
    let accounts = load_libation(&PathBuf::from(source)).map_err(e)?;
    let busy = Busy::take(&state.downloading).ok_or("A download is already running")?;
    let state = state.clone();
    Ok(Box::new(move |reporter, cancel| {
        let _busy = busy;
        let summary = download::run_batch(
            &open.audio,
            user,
            &root,
            &ids,
            &accounts,
            &|account| Live::new(account, cancel, &state.pace),
            cancel,
            &|p| {
                reporter.progress_of(
                    (p.item, p.items),
                    p.phase,
                    p.done,
                    p.total,
                    Some(p.title.to_string()),
                )
            },
        );
        download::outcome(summary)
    }))
}

pub fn reassign(state: &AppState, store: &AudioStore, from: i64, to: i64) -> R<()> {
    if from == to {
        return Ok(());
    }
    store.reassign_remote(from, to).map_err(e)?;
    if store.setting(&setting(SOURCE, to)).map_err(e)?.is_some() {
        return Ok(());
    }
    let Some(source) = store.setting(&setting(SOURCE, from)).map_err(e)? else {
        return Ok(());
    };
    let (old, new) = (state.audible_file(from), state.audible_file(to));
    let source = if Path::new(&source) == old {
        if old.is_file() {
            if let Some(dir) = new.parent() {
                std::fs::create_dir_all(dir).map_err(e)?;
            }
            let _ = std::fs::remove_file(&new);
            std::fs::rename(&old, &new).map_err(e)?;
            lock(&state.seen).remove(&old);
        }
        new.to_string_lossy().into_owned()
    } else {
        source
    };
    let synced = store.setting(&setting(LAST_SYNC, from)).map_err(e)?;
    let (source_to, synced_to) = (setting(SOURCE, to), setting(LAST_SYNC, to));
    let (source_from, synced_from) = (setting(SOURCE, from), setting(LAST_SYNC, from));
    let mut changes = vec![(source_to.as_str(), Some(source.as_str()))];
    if synced.is_some() {
        changes.push((synced_to.as_str(), synced.as_deref()));
    }
    changes.push((source_from.as_str(), None));
    changes.push((synced_from.as_str(), None));
    store.set_settings(&changes).map_err(e)
}

#[cfg(test)]
mod tests;
