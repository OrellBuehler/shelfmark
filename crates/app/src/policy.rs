use std::path::{Path, PathBuf};
use std::time::Duration;

use ring::rand::{SecureRandom, SystemRandom};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::{Caller, R, Role, e};

const REFUSED: &[&str] = &[
    "open_library",
    "create_library",
    "detect_devices",
    "add_folder_device",
    "device_books",
    "send_to_device",
    "import_from_device",
    "delete_device_book",
];
const MEMBER_OPS: &[&str] = &[
    "current_library",
    "recent_libraries",
    "list_books",
    "search_inside",
    "passage_cfi",
    "get_book",
    "get_categories",
    "completions",
    "saved_searches",
    "reading_progress",
    "reading_recent",
    "reading_state",
    "set_reading_state",
    "reading_position",
    "sync",
    "annotations",
    "highlights",
    "save_annotation",
    "delete_annotation",
    "book_status",
    "set_book_status",
    "audio_status",
    "audiobook",
    "audible_status",
    "audible_connect",
    "audible_disconnect",
    "audible_remove_account",
    "audible_login_start",
    "audible_login_finish",
    "audible_login_cancel",
    "audible_download_target",
    "audible_sync",
    "audible_download",
    "job_cancel",
    "discover_countries",
    "discover_shelves",
    "discover_shelf",
    "discover_search",
    "discover_description",
    "wishlist",
    "wishlist_set",
    "get_prefs",
    "set_prefs",
    "kindle_status",
    "kindle_set_auto",
    "kindle_set_rules",
    "kindle_set_email",
    "kindle_test_email",
    "kindle_send",
    "kindle_remove",
    "reading_stats",
    "set_reading_goals",
    "kindle_set_remove_finished",
    "kindle_remove_from_device",
    "kindle_device_files",
    "kindle_remove_files",
    "kindle_link_file",
];
pub const NEEDS_ADMIN: &str = "This needs an admin account";
const STALE: Duration = Duration::from_secs(24 * 60 * 60);
const NAME_LIMIT: usize = 200;

pub struct Hosted {
    pub library: PathBuf,
    pub media_roots: Vec<PathBuf>,
    pub uploads: PathBuf,
}

pub(crate) struct Policy {
    library: PathBuf,
    roots: Vec<PathBuf>,
    uploads: PathBuf,
}

#[derive(Default)]
pub(crate) struct Staged(Vec<PathBuf>);

impl Drop for Staged {
    fn drop(&mut self) {
        for dir in &self.0 {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[derive(Serialize, Debug, PartialEq, JsonSchema)]
#[schemars(rename = "Directory")]
pub struct Listing {
    path: String,
    parent: Option<String>,
    dirs: Vec<Folder>,
}

#[derive(Serialize, Debug, PartialEq, JsonSchema)]
pub struct Folder {
    name: String,
    path: String,
}

pub(crate) fn refused(op: &str) -> bool {
    REFUSED.contains(&op)
}

pub(crate) fn needs_admin(op: &str) -> bool {
    !MEMBER_OPS.contains(&op)
}

fn text(path: &Path) -> R<String> {
    path.to_str().map(str::to_string).ok_or_else(|| {
        format!(
            "{} cannot be used: its name is not valid text",
            path.display()
        )
    })
}

fn canonical(path: &Path) -> R<PathBuf> {
    std::fs::canonicalize(path).map_err(|err| format!("{}: {err}", path.display()))
}

fn is_token(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn basename(name: &str) -> R<String> {
    let base: String = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let base = base.trim();
    if base.is_empty() || base == "." || base == ".." {
        return Err(format!("Not a usable file name: {name}"));
    }
    let (stem, ext) = match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && ext.len() < 16 => (stem, &base[stem.len()..]),
        _ => (base, ""),
    };
    let mut stem = stem.to_string();
    while stem.len() + ext.len() > NAME_LIMIT {
        stem.pop();
    }
    Ok(format!("{stem}{ext}"))
}

impl Policy {
    pub fn new(hosted: &Hosted) -> R<Self> {
        std::fs::create_dir_all(&hosted.library).map_err(e)?;
        std::fs::create_dir_all(&hosted.uploads).map_err(e)?;
        let mut roots = Vec::new();
        for root in &hosted.media_roots {
            let dir = canonical(root)?;
            if !dir.is_dir() {
                return Err(format!("Not a folder: {}", root.display()));
            }
            roots.push(dir);
        }
        let policy = Policy {
            library: canonical(&hosted.library)?,
            roots,
            uploads: canonical(&hosted.uploads)?,
        };
        policy.sweep(Duration::ZERO);
        Ok(policy)
    }

    pub fn library(&self) -> &Path {
        &self.library
    }

    pub fn admit(&self, caller: &Caller, op: &str, args: &mut Map<String, Value>) -> R<Staged> {
        if refused(op) {
            return Err(format!(
                "Command {op} is not available on a Shelfmark server"
            ));
        }
        if caller.role != Role::Admin && needs_admin(op) {
            return Err(NEEDS_ADMIN.to_string());
        }
        let mut staged = Vec::new();
        match op {
            "add_books" | "audio_import" => {
                if let Some(Value::Array(paths)) = args.get_mut("paths") {
                    for path in paths {
                        self.upload_arg(path, &mut staged)?;
                    }
                }
            }
            "add_format" | "set_cover_from_file" | "audible_connect" => {
                if let Some(path) = args.get_mut("path") {
                    self.upload_arg(path, &mut staged)?;
                }
            }
            "audio_add_root" | "audio_locate_root" => {
                if let Some(path) = args.get_mut("path") {
                    self.folder_arg(path)?;
                }
            }
            "audio_update_root" => {
                if let Some(Value::Object(patch)) = args.get_mut("patch")
                    && let Some(path) = patch.get_mut("path")
                {
                    self.folder_arg(path)?;
                }
            }
            "audio_transfer_plan" | "audio_transfer" => {
                if let Some(path) = args.get_mut("destFolder") {
                    self.folder_arg(path)?;
                }
            }
            _ => {}
        }
        Ok(Staged(staged))
    }

    fn upload_arg(&self, value: &mut Value, staged: &mut Vec<PathBuf>) -> R<()> {
        let Value::String(token) = value else {
            return Ok(());
        };
        let file = self.uploaded(token)?;
        staged.push(self.uploads.join(token.as_str()));
        *token = text(&file)?;
        Ok(())
    }

    pub fn uploaded(&self, token: &str) -> R<PathBuf> {
        let missing = || format!("Not a file uploaded to this server: {token}");
        if !is_token(token) {
            return Err(missing());
        }
        let mut entries = std::fs::read_dir(self.uploads.join(token))
            .map_err(|_| missing())?
            .flatten();
        match (entries.next(), entries.next()) {
            (Some(entry), None) if entry.file_type().is_ok_and(|t| t.is_file()) => Ok(entry.path()),
            _ => Err(missing()),
        }
    }

    fn folder_arg(&self, value: &mut Value) -> R<()> {
        if let Value::String(path) = value
            && !path.trim().is_empty()
        {
            *path = text(&self.folder(path)?)?;
        }
        Ok(())
    }

    fn folder(&self, path: &str) -> R<PathBuf> {
        let refused = || format!("Not a folder this server may use: {path}");
        if !Path::new(path).is_absolute() {
            return Err(refused());
        }
        let dir = std::fs::canonicalize(path).map_err(|_| refused())?;
        if dir.is_dir() && self.inside(&dir) {
            Ok(dir)
        } else {
            Err(refused())
        }
    }

    pub fn usable(&self, dir: &Path) -> R<()> {
        match std::fs::canonicalize(dir) {
            Ok(real) if self.inside(&real) => Ok(()),
            Ok(_) => Err(format!(
                "The audiobook location {} is outside the folders this server may use. Turn it off or remove it in Settings.",
                dir.display()
            )),
            Err(err) => Err(format!(
                "The audiobook location {} cannot be reached: {err}",
                dir.display()
            )),
        }
    }

    fn inside(&self, dir: &Path) -> bool {
        self.roots
            .iter()
            .chain([&self.library])
            .any(|root| dir.starts_with(root))
    }

    pub fn browse(&self, path: Option<String>) -> R<Listing> {
        let Some(path) = path.filter(|p| !p.trim().is_empty()) else {
            let dirs = self
                .roots
                .iter()
                .map(|root| {
                    Ok(Folder {
                        name: text(root)?,
                        path: text(root)?,
                    })
                })
                .collect::<R<_>>()?;
            return Ok(Listing {
                path: String::new(),
                parent: None,
                dirs,
            });
        };
        let dir = self.folder(&path)?;
        let parent = match dir.parent() {
            Some(parent) if !self.roots.contains(&dir) && dir != self.library => text(parent)?,
            _ => String::new(),
        };
        let mut dirs = Vec::new();
        for entry in std::fs::read_dir(&dir).map_err(e)?.flatten() {
            let full = entry.path();
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let usable =
                std::fs::canonicalize(&full).is_ok_and(|real| real.is_dir() && self.inside(&real));
            if usable && !name.starts_with('.') {
                dirs.push(Folder {
                    name,
                    path: text(&full)?,
                });
            }
        }
        dirs.sort_by_key(|d| d.name.to_lowercase());
        Ok(Listing {
            path: text(&dir)?,
            parent: Some(parent),
            dirs,
        })
    }

    pub fn upload(&self, name: &str) -> R<(String, PathBuf)> {
        let name = basename(name)?;
        self.sweep(STALE);
        let mut bytes = [0u8; 16];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| "Could not create an upload token".to_string())?;
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let dir = self.uploads.join(&token);
        std::fs::create_dir(&dir).map_err(e)?;
        Ok((token, dir.join(name)))
    }

    fn sweep(&self, age: Duration) {
        let Ok(entries) = std::fs::read_dir(&self.uploads) else {
            return;
        };
        for entry in entries.flatten() {
            let stale = age.is_zero()
                || entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|d| d >= age));
            if stale && entry.file_name().to_str().is_some_and(is_token) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests;
