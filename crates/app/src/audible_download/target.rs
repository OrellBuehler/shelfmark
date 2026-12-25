use schemars::JsonSchema;
use serde::Serialize;
use shelfmark_audio::AudioStore;
use shelfmark_model::AudioRoot;

use super::{R, e};

const DOWNLOAD_ROOT: &str = "audible_download_root";

pub const NO_FOLDER: &str = "No download folder: turn on \"Shelfmark may add files here\" for an audiobook location in Settings.";

#[derive(Serialize, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DownloadFolder")]
pub struct Choice {
    pub root_id: i64,
    pub label: String,
    pub path: String,
    pub available: bool,
}

#[derive(Serialize, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTarget {
    pub root_id: Option<i64>,
    pub path: Option<String>,
    pub choices: Vec<Choice>,
}

fn eligible(store: &AudioStore) -> R<Vec<AudioRoot>> {
    Ok(store
        .roots()
        .map_err(e)?
        .into_iter()
        .filter(|r| r.enabled && r.managed)
        .collect())
}

fn choice(store: &AudioStore, root: &AudioRoot) -> Choice {
    let dir = store.root_dir(root);
    let label = root
        .label
        .clone()
        .filter(|l| !l.trim().is_empty())
        .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| dir.to_string_lossy().into_owned());
    Choice {
        root_id: root.id,
        label,
        path: dir.to_string_lossy().into_owned(),
        available: true,
    }
}

pub fn chosen_root(store: &AudioStore) -> R<Option<AudioRoot>> {
    let roots = eligible(store)?;
    let stored: Option<i64> = store
        .setting(DOWNLOAD_ROOT)
        .map_err(e)?
        .and_then(|v| v.parse().ok());
    let found = stored.and_then(|id| roots.iter().position(|r| r.id == id));
    Ok(roots.into_iter().nth(found.unwrap_or(0)))
}

pub fn target(store: &AudioStore) -> R<DownloadTarget> {
    let chosen = chosen_root(store)?.map(|r| choice(store, &r));
    Ok(DownloadTarget {
        root_id: chosen.as_ref().map(|c| c.root_id),
        path: chosen.map(|c| c.path),
        choices: eligible(store)?.iter().map(|r| choice(store, r)).collect(),
    })
}

pub fn set_target(store: &AudioStore, root_id: i64) -> R<DownloadTarget> {
    if !eligible(store)?.iter().any(|r| r.id == root_id) {
        return Err("This location does not accept downloads: turn on \"Shelfmark may add files here\" for it in Settings.".into());
    }
    store
        .set_setting(DOWNLOAD_ROOT, Some(&root_id.to_string()))
        .map_err(e)?;
    target(store)
}
