use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::SystemTime;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use shelfmark_audio::AudioStore;
use shelfmark_library::Library;
use shelfmark_reading::ReadingStore;

use crate::audible::{self, AudibleAccount, PendingLogin};
use crate::passages::{self, Passages};
use crate::policy::Policy;
use crate::{PrefsStore, R, e, lock};

pub(crate) type Seen = HashMap<PathBuf, ((SystemTime, u64), R<Vec<AudibleAccount>>)>;

pub struct OpenLibrary {
    pub library: Library,
    pub reading: ReadingStore,
    pub audio: AudioStore,
    pub(crate) passages: Passages,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LibraryInfo {
    pub path: String,
    pub name: String,
    pub book_count: u64,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Config {
    recent: Vec<LibraryInfo>,
    folder_devices: Vec<String>,
    audio_folders: BTreeMap<String, String>,
}

pub struct AppState {
    open: RwLock<Option<Arc<OpenLibrary>>>,
    config: Mutex<Config>,
    config_path: PathBuf,
    pub cache_dir: PathBuf,
    pub jobs: crate::jobs::Jobs,
    pub downloading: Arc<AtomicBool>,
    pub converting: Arc<AtomicBool>,
    pub importing: Mutex<()>,
    pub reviewing: Mutex<()>,
    pub pace: crate::audible_download::Pace,
    pub hosted: Option<Policy>,
    pub prefs: Option<Arc<dyn PrefsStore>>,
    pub(crate) seen: Mutex<Seen>,
    pub(crate) logins: Mutex<HashMap<String, PendingLogin>>,
    pub(crate) saving: Mutex<()>,
    pub(crate) discover_pace: crate::discover::Pace,
    pub(crate) kindle: crate::kindle::Hub,
}

impl OpenLibrary {
    pub fn forget_gone_audiobooks(&self) -> R<()> {
        let alive: HashSet<i64> = self.audio.ids().map_err(e)?;
        self.reading.forget_audiobooks_except(&alive).map_err(e)
    }
}

impl AppState {
    fn new(
        config_dir: &Path,
        cache_dir: &Path,
        hosted: Option<Policy>,
        prefs: Option<Arc<dyn PrefsStore>>,
    ) -> Self {
        let cache_dir = cache_dir.join("covers");
        let _ = std::fs::create_dir_all(config_dir);
        let config_path = config_dir.join("config.json");
        let config: Config = std::fs::read(&config_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            open: RwLock::new(None),
            config: Mutex::new(config),
            config_path,
            cache_dir,
            jobs: crate::jobs::Jobs::default(),
            downloading: Arc::new(AtomicBool::new(false)),
            converting: Arc::new(AtomicBool::new(false)),
            importing: Mutex::new(()),
            reviewing: Mutex::new(()),
            pace: crate::audible_download::Pace::default(),
            hosted,
            prefs,
            seen: Mutex::new(HashMap::new()),
            logins: Mutex::new(HashMap::new()),
            saving: Mutex::new(()),
            discover_pace: Default::default(),
            kindle: Default::default(),
        }
    }

    pub fn load(config_dir: &Path, cache_dir: &Path) -> Self {
        let state = Self::new(config_dir, cache_dir, None, None);
        let last = lock(&state.config).recent.first().cloned();
        if let Some(last) = last {
            let _ = state.open(Path::new(&last.path), false);
        }
        state
    }

    pub fn hosted(
        config_dir: &Path,
        cache_dir: &Path,
        policy: Policy,
        prefs: Option<Arc<dyn PrefsStore>>,
    ) -> Result<Self, String> {
        let library = policy.library().to_path_buf();
        let state = Self::new(config_dir, cache_dir, Some(policy), prefs);
        state.open(&library, !library.join("metadata.db").exists())?;
        Ok(state)
    }

    pub fn audible_file(&self, user: i64) -> PathBuf {
        const NAME: &str = "audible-accounts.json";
        if user == 0 {
            return self.config_path.with_file_name(NAME);
        }
        self.user_dir(user).join(NAME)
    }

    pub(crate) fn claude_file(&self) -> PathBuf {
        self.config_path.with_file_name("claude.json")
    }

    pub(crate) fn vision_file(&self) -> PathBuf {
        self.config_path.with_file_name("vision.json")
    }

    fn user_dir(&self, user: i64) -> PathBuf {
        self.config_path
            .with_file_name("users")
            .join(user.to_string())
    }

    pub fn forget_user(&self, user: i64) -> Result<(), String> {
        if user == 0 {
            return Err("The desktop user cannot be removed".into());
        }
        self.jobs.cancel_owned(user);
        let purged = match self.current() {
            Ok(open) => audible::forget(&open, user)
                .and_then(|()| open.reading.forget_user(user).map_err(e))
                .and_then(|()| open.forget_gone_audiobooks()),
            Err(_) => Ok(()),
        };
        lock(&self.seen).remove(&self.audible_file(user));
        lock(&self.logins).retain(|_, login| !login.owned_by(user));
        let dir = self.user_dir(user);
        let removed = match std::fs::remove_dir_all(&dir) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("{}: {err}", dir.display()))
            }
            _ => Ok(()),
        };
        purged.and(removed)
    }

    pub fn current(&self) -> Result<Arc<OpenLibrary>, String> {
        self.open
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or_else(|| "No library is open".to_string())
    }

    pub fn open(&self, dir: &Path, create: bool) -> Result<LibraryInfo, String> {
        let library = if create {
            Library::create(dir)
        } else {
            Library::open(dir)
        }
        .map_err(|e| e.to_string())?;
        let library = match self.hosted {
            Some(_) => library.with_windows_path_rules(),
            None => library,
        };
        let reading = ReadingStore::open(dir).map_err(|e| e.to_string())?;
        let audio = AudioStore::open(dir).map_err(|e| e.to_string())?;
        audio.set_folders(lock(&self.config).audio_folders.clone().into_iter().collect());
        crate::naming::load(&library, &audio)?;
        let info = info(&library);
        let texts = self.cache_dir.with_file_name("text");
        let passages = Passages::open(&texts, &info.path);
        self.jobs.cancel_all();
        *self.open.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(OpenLibrary {
            library,
            reading,
            audio,
            passages,
        }));
        let mut config = lock(&self.config);
        config.recent.retain(|r| r.path != info.path);
        config.recent.insert(0, info.clone());
        config.recent.truncate(10);
        let kept: Vec<_> = config.recent.iter().map(|r| r.path.clone()).collect();
        passages::sweep(&texts, &kept);
        self.save(&config);
        Ok(info)
    }

    pub fn recent(&self) -> Vec<LibraryInfo> {
        let config = lock(&self.config);
        config
            .recent
            .iter()
            .filter(|r| Path::new(&r.path).join("metadata.db").exists())
            .cloned()
            .collect()
    }

    pub fn folder_devices(&self) -> Vec<String> {
        lock(&self.config).folder_devices.clone()
    }

    pub fn add_folder_device(&self, path: &str) {
        let mut config = lock(&self.config);
        if !config.folder_devices.iter().any(|p| p == path) {
            config.folder_devices.push(path.to_string());
            self.save(&config);
        }
    }

    pub fn set_audio_folder(&self, stored: &str, here: Option<&str>) -> R<()> {
        let open = self.current()?;
        let mut config = lock(&self.config);
        let changed = match here.filter(|here| *here != stored) {
            Some(here) => config.audio_folders.insert(stored.into(), here.into()).as_deref() != Some(here),
            None => config.audio_folders.remove(stored).is_some(),
        };
        if changed {
            open.audio
                .set_folders(config.audio_folders.clone().into_iter().collect());
            self.save(&config);
        }
        Ok(())
    }

    fn save(&self, config: &Config) {
        if let Ok(json) = serde_json::to_vec_pretty(config) {
            let _ = std::fs::write(&self.config_path, json);
        }
    }
}

pub fn info(library: &Library) -> LibraryInfo {
    let dir = library.dir();
    LibraryInfo {
        path: dir.to_string_lossy().into_owned(),
        name: dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| dir.to_string_lossy().into_owned()),
        book_count: library.book_count().unwrap_or(0),
    }
}
