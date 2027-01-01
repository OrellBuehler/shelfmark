use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use schemars::JsonSchema;
use serde::Serialize;
use shelfmark_audible::Account;
use shelfmark_audio::rename::template_for;
use shelfmark_audio::{AudioStore, LoftyReader, is_settled, scan_including};
use shelfmark_model::{AudioRoot, AudioState, AudiobookId};

use super::pipeline::{Book, Stop, Target, run};
use super::source::Source;
use super::{R, e};
use crate::jobs::End;

pub(super) const SKIPPED: &str =
    "Not downloaded: Audible is limiting downloads for this account right now.";

pub struct Busy(Arc<AtomicBool>);

impl Busy {
    pub fn take(flag: &Arc<AtomicBool>) -> Option<Busy> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Busy(flag.clone()))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(Serialize, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DownloadFailure")]
pub struct Failure {
    pub audiobook_id: AudiobookId,
    pub title: String,
    pub message: String,
}

#[derive(Serialize, Default, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DownloadSummary")]
pub struct Summary {
    pub done: u32,
    pub failed: Vec<Failure>,
    pub cancelled: bool,
    pub throttled: bool,
}

impl Summary {
    fn fail(&mut self, audiobook_id: AudiobookId, title: String, message: String) {
        self.failed.push(Failure {
            audiobook_id,
            title,
            message,
        });
    }
}

pub struct Progress<'a> {
    pub item: u32,
    pub items: u32,
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
    pub title: &'a str,
}

pub(super) fn account_key(key: &str) -> Option<&str> {
    key.strip_prefix("audible:")?.split(':').next()
}

fn downloaded(store: &AudioStore, owner: i64) -> HashSet<String> {
    store.list(owner).map_or_else(
        |_| HashSet::new(),
        |rows| {
            rows.iter()
                .filter(|r| r.root_id.is_some() && r.state == AudioState::Present)
                .filter_map(|r| r.asin.clone())
                .collect()
        },
    )
}

fn title_of(store: &AudioStore, id: AudiobookId) -> String {
    store
        .detail(id)
        .map_or_else(|_| format!("Audiobook {id}"), |d| d.row.title)
}

fn current(account: &Account) -> bool {
    account.problem.is_none() && !account.obsolete_registration()
}

fn preferred<'a>(
    store: &AudioStore,
    owner: i64,
    accounts: &'a [Account],
    own_key: &str,
    asin: Option<&str>,
) -> Option<&'a Account> {
    let own = accounts.iter().find(|a| a.key == own_key);
    if own.is_some_and(current) {
        return own;
    }
    let others: Vec<&Account> = asin
        .and_then(|asin| store.remote_accounts(owner, asin).ok())
        .unwrap_or_default()
        .iter()
        .filter(|key| key.as_str() != own_key)
        .filter_map(|key| accounts.iter().find(|a| a.key == *key))
        .collect();
    others
        .iter()
        .copied()
        .find(|a| current(a))
        .or(own)
        .or_else(|| others.first().copied())
}

fn resolve<'a>(
    store: &AudioStore,
    owner: i64,
    accounts: &'a [Account],
    present: &HashSet<String>,
    id: AudiobookId,
) -> R<(Book, &'a Account)> {
    let (key, row) = store
        .remote_row(owner, id)
        .map_err(e)?
        .ok_or("This is not an Audible title from your library.")?;
    let account_key = account_key(&key).ok_or("This is not an Audible title from your library.")?;
    let account = preferred(store, owner, accounts, account_key, row.asin.as_deref())
        .ok_or("The Audible account for this title is no longer in the imported Libation sign-in. Import it again in Settings, then try again.")?;
    if row.asin.as_ref().is_some_and(|a| present.contains(a)) {
        return Err("This title is already in your audiobook library.".into());
    }
    let thumb = store.cover(id).ok().flatten();
    Ok((Book { row, thumb }, account))
}

struct Placed {
    item: u32,
    title: String,
    fresh: Vec<PathBuf>,
}

fn reindex(
    store: &AudioStore,
    root: &AudioRoot,
    cancel: &AtomicBool,
    placed: &Placed,
    items: u32,
    report: &(dyn Fn(Progress) + Sync),
) {
    let _ = scan_including(
        store,
        root.id,
        &LoftyReader,
        cancel,
        &|p| {
            report(Progress {
                item: placed.item,
                items,
                phase: "finishing",
                done: p.done as u64,
                total: p.total as u64,
                title: &placed.title,
            })
        },
        &placed.fresh,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn run_batch<S: Source>(
    store: &AudioStore,
    owner: i64,
    root: &AudioRoot,
    ids: &[AudiobookId],
    accounts: &[Account],
    open: &dyn Fn(&Account) -> S,
    cancel: &AtomicBool,
    report: &(dyn Fn(Progress) + Sync),
) -> Summary {
    let mut summary = Summary::default();
    let target = Target {
        dir: store.root_dir(root),
        layout: root.layout,
        template: template_for(store, root).unwrap_or_default(),
    };
    let present = downloaded(store, owner);
    let mut blocked: HashMap<String, String> = HashMap::new();
    let mut seen = HashSet::new();
    let ids: Vec<AudiobookId> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    let items = ids.len() as u32;
    let mut placed = Placed {
        item: 0,
        title: String::new(),
        fresh: Vec::new(),
    };
    for (index, &id) in ids.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }
        let (book, account) = match resolve(store, owner, accounts, &present, id) {
            Ok(found) => found,
            Err(message) => {
                summary.fail(id, title_of(store, id), message);
                continue;
            }
        };
        let title = book.row.title.clone();
        if let Some(message) = blocked.get(&account.key) {
            summary.fail(id, title, message.clone());
            continue;
        }
        let item = index as u32 + 1;
        let say = |phase, done, total| {
            report(Progress {
                item,
                items,
                phase,
                done,
                total,
                title: &title,
            })
        };
        match run(&open(account), &target, &book, cancel, &say) {
            Ok(path) => {
                summary.done += 1;
                placed.item = item;
                placed.title = title.clone();
                if !is_settled(&path) {
                    placed.fresh.push(path);
                }
            }
            Err(Stop::Cancelled) => {
                summary.cancelled = true;
                break;
            }
            Err(Stop::Throttled(message)) => {
                blocked.insert(account.key.clone(), SKIPPED.into());
                summary.fail(id, title, message);
                summary.throttled = true;
            }
            Err(Stop::Account(message)) => {
                blocked.insert(account.key.clone(), message.clone());
                summary.fail(id, title, message);
            }
            Err(Stop::Failed(message)) => summary.fail(id, title, message),
        }
    }
    if summary.done > 0 {
        let finished = AtomicBool::new(false);
        let stop = if summary.cancelled { &finished } else { cancel };
        reindex(store, root, stop, &placed, items, report);
    }
    summary
}

pub fn outcome(summary: Summary) -> End<Summary> {
    if summary.cancelled && summary.done == 0 {
        End::Cancelled
    } else {
        End::Done(summary)
    }
}
