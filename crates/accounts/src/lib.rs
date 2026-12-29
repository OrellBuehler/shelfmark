mod factors;

use std::path::Path;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use argon2::Argon2;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use regex::Regex;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::Serialize;
use serde_json::{Map, Value};
use shelfmark_app::{DeviceStore, DeviceSync, LinkedDevice, PrefsStore, Role};
use thiserror::Error;

pub use factors::{
    CODE_LENGTH, Entry, Factors, MAX_PASSKEYS, Passkey, Presented, RECOVERY_CODES, base32,
    totp_code,
};

pub const MIN_PASSWORD: usize = 12;
pub const MAX_PASSWORD: usize = 512;
pub const MAX_NAME: usize = 64;
pub const LIFETIME: i64 = 30 * 24 * 60 * 60 * 1000;
const TOUCH: i64 = 60 * 1000;
const MAX_VALUE: usize = 64 * 1024;
const MAX_AGENT: usize = 200;
const MAX_SESSIONS: i64 = 20;
const PREFS: [&str; 3] = ["appearance", "library", "reader"];
const SCHEMA_VERSION: i64 = 10;
pub const MAX_PROFILES: i64 = 20;
pub const MAX_WALLPAPERS: i64 = 20;
pub const MAX_ACCESS_TOKENS: i64 = 20;
pub const PLAYER: &str = "player";
pub const MAX_PLAYERS: i64 = 20;
pub const ACCESS_PREFIX: &str = "smk_";
pub const SCOPES: [&str; 7] = ["read", "edit", "send", "devices", "audio", "delete", "admin"];
pub const MAX_WALLPAPER: usize = 5 * 1024 * 1024;
pub const MAX_SCREEN: usize = 4 * 1024 * 1024;
pub const SCREEN_KINDS: [&str; 5] = ["sleep", "browser", "page", "progress", "status"];
const MAX_STATE: usize = 2048;
pub const MAX_DEVICES: i64 = 20;
pub const MAX_SYNCS: usize = 30;
const MAX_SYNC_ERROR: usize = 300;
const MAX_SYNC_DETAIL: usize = 128 * 1024;
pub const MAX_LOG: usize = 256 * 1024;
pub const MAX_CRASHES: usize = 10;
const OLDEST_SYNC: i64 = 1_577_836_800_000;
const TOKEN_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const TOKEN_LENGTH: usize = 25;
const USER: &str = "id, name, role, disabled, created, password_hash IS NOT NULL";

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
    #[error("No such user")]
    Missing,
    #[error("{0}")]
    Failed(String),
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("unsupported database schema version {0}")]
    SchemaVersion(i64),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub role: Role,
    pub disabled: bool,
    pub created: i64,
    pub has_password: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    pub user: User,
    pub session: String,
    pub touched: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub created: i64,
    pub last_seen: i64,
    pub agent: String,
    pub current: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Kindle,
    KoReader,
}

impl DeviceKind {
    pub fn name(self) -> &'static str {
        match self {
            DeviceKind::Kindle => "kindle",
            DeviceKind::KoReader => "koreader",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: i64,
    pub user: i64,
    pub name: String,
    pub kind: DeviceKind,
    pub created: i64,
    pub last_seen: Option<i64>,
    pub state: Option<String>,
    pub state_at: Option<i64>,
    pub profile: Option<i64>,
    pub profile_applied: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub settings: String,
    pub updated: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessToken {
    pub id: i64,
    pub name: String,
    pub scopes: Vec<String>,
    pub created: i64,
    pub last_used: Option<i64>,
    pub expires: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wallpaper {
    pub id: i64,
    pub name: String,
    pub mime: String,
    pub sha256: String,
    pub size: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub kind: String,
    pub mime: String,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Crash {
    pub at: i64,
    pub started: Option<i64>,
    pub step: Option<String>,
    pub log: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DeviceLog {
    pub koreader: Option<String>,
    pub plugin: Option<String>,
    pub at: Option<i64>,
    pub crashes: Vec<Crash>,
}

#[derive(Clone, Copy, Debug)]
pub struct Capture<'a> {
    pub kind: &'a str,
    pub mime: &'a str,
    pub width: u32,
    pub height: u32,
    pub data: &'a [u8],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    pub device: Device,
    pub user: User,
}

#[derive(Default)]
pub struct Patch {
    pub role: Option<Role>,
    pub disabled: Option<bool>,
    pub password: Option<String>,
}

pub struct Accounts {
    conn: Mutex<Connection>,
    dummy: String,
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{Cc}\p{Cf}\x{2028}\x{2029}\x{2060}-\x{206F}]").expect("a valid pattern")
});

pub fn clean(name: &str) -> Result<String> {
    let name = name.trim();
    let length = name.chars().count();
    if length == 0 || length > MAX_NAME || HIDDEN.is_match(name) {
        return Err(Error::Invalid(format!(
            "A name has 1 to {MAX_NAME} characters and no control, direction or invisible characters"
        )));
    }
    Ok(name.to_string())
}

fn check(password: &str) -> Result<()> {
    let length = password.chars().count();
    if length < MIN_PASSWORD {
        return Err(Error::Invalid(format!(
            "The password must be at least {MIN_PASSWORD} characters long"
        )));
    }
    if length > MAX_PASSWORD {
        return Err(Error::Invalid(format!(
            "The password must be at most {MAX_PASSWORD} characters long"
        )));
    }
    Ok(())
}

fn hash(password: &str) -> Result<String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hash| hash.to_string())
        .map_err(|err| Error::Failed(format!("could not hash the password: {err}")))
}

fn matches(password: &str, hash: &str) -> bool {
    Argon2::default()
        .verify_password(password.as_bytes(), hash)
        .is_ok()
}

fn random() -> Result<[u8; 32]> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Error::Failed("could not create a random value".into()))?;
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != N * 2 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut bytes = [0u8; N];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

fn device_token() -> Result<String> {
    let bytes = random()?;
    let mut token = String::new();
    for (i, byte) in bytes[..TOKEN_LENGTH].iter().enumerate() {
        if i > 0 && i % 5 == 0 {
            token.push('-');
        }
        token.push(TOKEN_ALPHABET[(byte & 31) as usize] as char);
    }
    Ok(token)
}

fn squeeze(token: &str) -> Option<String> {
    let plain: String = token
        .chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (plain.len() == TOKEN_LENGTH && plain.bytes().all(|b| TOKEN_ALPHABET.contains(&b)))
        .then_some(plain)
}

fn device(r: &Row, at: usize) -> rusqlite::Result<Device> {
    Ok(Device {
        id: r.get(at)?,
        user: r.get(at + 1)?,
        name: r.get(at + 2)?,
        kind: match r.get::<_, String>(at + 3)?.as_str() {
            "koreader" => DeviceKind::KoReader,
            _ => DeviceKind::Kindle,
        },
        created: r.get(at + 4)?,
        last_seen: r.get(at + 5)?,
        state: r.get(at + 6)?,
        state_at: r.get(at + 7)?,
        profile: r.get(at + 8)?,
        profile_applied: r.get(at + 9)?,
    })
}

const DEVICE: &str = "d.id, d.user_id, d.name, d.kind, d.created, d.last_seen, d.state, d.state_at,
     d.profile_id, d.profile_applied";

fn device_sync(r: &Row) -> rusqlite::Result<DeviceSync> {
    Ok(DeviceSync {
        at: r.get(0)?,
        ok: r.get(1)?,
        manual: r.get(2)?,
        received: r.get(3)?,
        removed: r.get(4)?,
        failed: r.get(5)?,
        error: r.get(6)?,
        detail: r
            .get::<_, Option<String>>(7)?
            .and_then(|detail| serde_json::from_str(&detail).ok()),
    })
}

fn sync_error(text: &str) -> Option<String> {
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text: String = text.trim().chars().take(MAX_SYNC_ERROR).collect();
    (!text.is_empty()).then_some(text)
}

fn newest_syncs(conn: &Connection, device: i64, limit: usize) -> Result<Vec<DeviceSync>> {
    let mut stmt = conn.prepare(
        "SELECT at, ok, manual, received, removed, failed, error, detail FROM device_sync
         WHERE device_id = ?1 ORDER BY at DESC, id DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![device, limit as i64], device_sync)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn add_sync(conn: &Connection, device: i64, sync: &DeviceSync, at: i64) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO device_sync
           (device_id, at, ok, manual, received, removed, failed, error, detail)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            device,
            at,
            sync.ok,
            sync.manual,
            sync.received,
            sync.removed,
            sync.failed,
            sync.error.as_deref().and_then(sync_error),
            sync.detail
                .as_ref()
                .map(Value::to_string)
                .filter(|detail| detail.len() <= MAX_SYNC_DETAIL)
        ],
    )?;
    Ok(())
}

fn owns(conn: &Connection, user: i64, device: i64) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM devices WHERE user_id = ?1 AND id = ?2",
            params![user, device],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn profile(r: &Row) -> rusqlite::Result<Profile> {
    Ok(Profile {
        id: r.get(0)?,
        name: r.get(1)?,
        settings: r.get(2)?,
        updated: r.get(3)?,
    })
}

fn wallpaper(r: &Row) -> rusqlite::Result<Wallpaper> {
    Ok(Wallpaper {
        id: r.get(0)?,
        name: r.get(1)?,
        mime: r.get(2)?,
        sha256: r.get(3)?,
        size: r.get(4)?,
    })
}

const SCREEN: &str = "s.kind, s.mime, s.sha256, s.width, s.height, s.at";

fn screen(r: &Row) -> rusqlite::Result<Screen> {
    Ok(Screen {
        kind: r.get(0)?,
        mime: r.get(1)?,
        sha256: r.get(2)?,
        width: r.get(3)?,
        height: r.get(4)?,
        at: r.get(5)?,
    })
}

fn key(token: &str) -> Vec<u8> {
    digest(&SHA256, token.as_bytes()).as_ref().to_vec()
}

fn id(key: &[u8]) -> String {
    hex(&key[..8])
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Admin => "admin",
        Role::Member => "member",
    }
}

fn user(r: &Row, at: usize) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get(at)?,
        name: r.get(at + 1)?,
        role: match r.get::<_, String>(at + 2)?.as_str() {
            "admin" => Role::Admin,
            _ => Role::Member,
        },
        disabled: r.get(at + 3)?,
        created: r.get(at + 4)?,
        has_password: r.get(at + 5)?,
    })
}

const ACCESS: &str = "t.id, t.name, t.scopes, t.created, t.last_used, t.expires";

fn access_token(r: &Row, at: usize) -> rusqlite::Result<AccessToken> {
    Ok(AccessToken {
        id: r.get(at)?,
        name: r.get(at + 1)?,
        scopes: r
            .get::<_, String>(at + 2)?
            .split(' ')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        created: r.get(at + 3)?,
        last_used: r.get(at + 4)?,
        expires: r.get(at + 5)?,
    })
}

fn touch_profiles(conn: &Connection, user: i64, now: i64) -> Result<()> {
    conn.execute(
        "UPDATE device_profile SET updated = MAX(?2, updated + 1) WHERE user_id = ?1",
        params![user, now],
    )?;
    Ok(())
}

fn find(conn: &Connection, id: i64) -> Result<Option<User>> {
    Ok(conn
        .query_row(
            &format!("SELECT {USER} FROM users WHERE id = ?1"),
            [id],
            |r| user(r, 0),
        )
        .optional()?)
}

fn named(conn: &Connection, name: &str) -> Result<Option<User>> {
    Ok(conn
        .query_row(
            &format!("SELECT {USER} FROM users WHERE name = ?1"),
            [name],
            |r| user(r, 0),
        )
        .optional()?)
}

fn count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?)
}

fn insert(conn: &Connection, name: &str, hash: Option<&str>, role: Role) -> Result<User> {
    if named(conn, name)?.is_some() {
        return Err(Error::Conflict("That name is already taken".into()));
    }
    conn.execute(
        "INSERT INTO users (name, password_hash, role, disabled, created)
         VALUES (?1, ?2, ?3, 0, ?4)",
        params![name, hash, role_name(role), now()],
    )?;
    find(conn, conn.last_insert_rowid())?.ok_or(Error::Missing)
}

fn guard(conn: &Connection) -> Result<()> {
    let admins: i64 = conn.query_row(
        "SELECT COUNT(*) FROM users WHERE role = 'admin' AND disabled = 0",
        [],
        |r| r.get(0),
    )?;
    if admins == 0 {
        return Err(Error::Conflict(
            "There must be at least one enabled admin".into(),
        ));
    }
    Ok(())
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(Error::SchemaVersion(version));
    }
    if version > 0 && version < SCHEMA_VERSION {
        shelfmark_reading::backup_before_upgrade(conn, "v", version)?;
    }
    if version < 1 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE users (
               id            INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 0),
               name          TEXT    NOT NULL UNIQUE COLLATE NOCASE,
               password_hash TEXT,
               role          TEXT    NOT NULL CHECK (role IN ('admin', 'member')),
               disabled      INTEGER NOT NULL DEFAULT 0,
               created       INTEGER NOT NULL
             );
             CREATE TABLE sessions (
               token_hash BLOB    PRIMARY KEY,
               user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
               created    INTEGER NOT NULL,
               last_seen  INTEGER NOT NULL,
               expires    INTEGER NOT NULL,
               agent      TEXT    NOT NULL DEFAULT ''
             );
             CREATE INDEX sessions_user ON sessions (user_id);
             CREATE INDEX sessions_expires ON sessions (expires);
             CREATE TABLE prefs (
               user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
               key     TEXT    NOT NULL,
               value   TEXT    NOT NULL,
               PRIMARY KEY (user_id, key)
             );
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
    }
    if version < 2 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE meta (
               key   TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );
             PRAGMA user_version = 2;
             COMMIT;",
        )?;
    }
    if version < 3 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE devices (
               id         INTEGER PRIMARY KEY AUTOINCREMENT,
               user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
               name       TEXT    NOT NULL,
               kind       TEXT    NOT NULL CHECK (kind IN ('kindle', 'koreader')),
               token_hash BLOB    NOT NULL UNIQUE,
               created    INTEGER NOT NULL,
               last_seen  INTEGER
             );
             CREATE INDEX devices_user ON devices (user_id);
             PRAGMA user_version = 3;
             COMMIT;",
        )?;
    }
    if version < 4 {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE devices ADD COLUMN state TEXT;
             ALTER TABLE devices ADD COLUMN state_at INTEGER;
             PRAGMA user_version = 4;
             COMMIT;",
        )?;
    }
    if version < 5 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE device_profile (
               id       INTEGER PRIMARY KEY AUTOINCREMENT,
               user_id  INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
               name     TEXT    NOT NULL,
               settings TEXT    NOT NULL,
               updated  INTEGER NOT NULL
             );
             CREATE INDEX device_profile_user ON device_profile (user_id);
             CREATE TABLE device_wallpaper (
               id      INTEGER PRIMARY KEY AUTOINCREMENT,
               user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
               name    TEXT    NOT NULL,
               mime    TEXT    NOT NULL,
               sha256  TEXT    NOT NULL,
               size    INTEGER NOT NULL,
               data    BLOB    NOT NULL,
               created INTEGER NOT NULL
             );
             CREATE INDEX device_wallpaper_user ON device_wallpaper (user_id);
             ALTER TABLE devices ADD COLUMN profile_id INTEGER
               REFERENCES device_profile (id) ON DELETE SET NULL;
             ALTER TABLE devices ADD COLUMN profile_applied INTEGER;
             PRAGMA user_version = 5;
             COMMIT;",
        )?;
    }
    if version < 6 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE access_token (
               id         INTEGER PRIMARY KEY AUTOINCREMENT,
               user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
               name       TEXT    NOT NULL,
               token_hash BLOB    NOT NULL UNIQUE,
               scopes     TEXT    NOT NULL,
               created    INTEGER NOT NULL,
               last_used  INTEGER,
               expires    INTEGER
             );
             CREATE INDEX access_token_user ON access_token (user_id);
             PRAGMA user_version = 6;
             COMMIT;",
        )?;
    }
    if version < 7 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE device_sync (
               id        INTEGER PRIMARY KEY AUTOINCREMENT,
               device_id INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
               at        INTEGER NOT NULL,
               ok        INTEGER NOT NULL,
               manual    INTEGER NOT NULL,
               received  INTEGER NOT NULL,
               removed   INTEGER NOT NULL,
               failed    INTEGER NOT NULL,
               error     TEXT
             );
             CREATE UNIQUE INDEX device_sync_device ON device_sync (device_id, at);
             PRAGMA user_version = 7;
             COMMIT;",
        )?;
    }
    if version < 8 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE device_look (
               device_id INTEGER PRIMARY KEY REFERENCES devices (id) ON DELETE CASCADE,
               look      TEXT    NOT NULL,
               at        INTEGER NOT NULL
             );
             CREATE TABLE device_screen (
               device_id INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
               kind      TEXT    NOT NULL,
               mime      TEXT    NOT NULL,
               sha256    TEXT    NOT NULL,
               width     INTEGER NOT NULL,
               height    INTEGER NOT NULL,
               data      BLOB    NOT NULL,
               at        INTEGER NOT NULL,
               PRIMARY KEY (device_id, kind)
             );
             CREATE TABLE device_catalogue (
               device_id INTEGER PRIMARY KEY REFERENCES devices (id) ON DELETE CASCADE,
               koreader  TEXT,
               entries   TEXT    NOT NULL,
               at        INTEGER NOT NULL
             );
             PRAGMA user_version = 8;
             COMMIT;",
        )?;
    }
    if version < 9 {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE device_sync ADD COLUMN detail TEXT;
             CREATE TABLE device_log (
               device_id INTEGER PRIMARY KEY REFERENCES devices (id) ON DELETE CASCADE,
               koreader  TEXT,
               plugin    TEXT,
               at        INTEGER NOT NULL
             );
             CREATE TABLE device_crash (
               id        INTEGER PRIMARY KEY AUTOINCREMENT,
               device_id INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
               at        INTEGER NOT NULL,
               started   INTEGER,
               step      TEXT,
               log       TEXT
             );
             CREATE UNIQUE INDEX device_crash_device ON device_crash (device_id, at);
             PRAGMA user_version = 9;
             COMMIT;",
        )?;
    }
    if version < 10 {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE users ADD COLUMN handle BLOB;
             CREATE TABLE totp (
               user_id      INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
               secret       BLOB    NOT NULL,
               enabled      INTEGER NOT NULL DEFAULT 0,
               last_step    INTEGER NOT NULL DEFAULT 0,
               failures     INTEGER NOT NULL DEFAULT 0,
               locked_until INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE recovery_code (
               user_id   INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
               code_hash BLOB    NOT NULL,
               PRIMARY KEY (user_id, code_hash)
             );
             CREATE TABLE passkey (
               id            INTEGER PRIMARY KEY AUTOINCREMENT,
               user_id       INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
               name          TEXT    NOT NULL,
               site          TEXT    NOT NULL,
               credential_id BLOB    NOT NULL UNIQUE,
               credential    TEXT    NOT NULL,
               created       INTEGER NOT NULL,
               last_used     INTEGER
             );
             CREATE INDEX passkey_user ON passkey (user_id);
             PRAGMA user_version = 10;
             COMMIT;",
        )?;
    }
    Ok(())
}

impl Accounts {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("accounts.db");
        let conn = Connection::open(&path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        migrate(&conn)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(Accounts {
            conn: Mutex::new(conn),
            dummy: hash(&hex(&random()?))?,
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn count(&self) -> Result<i64> {
        count(&self.conn())
    }

    pub fn list(&self) -> Result<Vec<User>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!("SELECT {USER} FROM users ORDER BY id"))?;
        let rows = stmt.query_map([], |r| user(r, 0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn user(&self, id: i64) -> Result<Option<User>> {
        find(&self.conn(), id)
    }

    pub fn setup(&self, name: &str, password: &str) -> Result<User> {
        let name = clean(name)?;
        check(password)?;
        let hash = hash(password)?;
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if count(&tx)? > 0 {
            return Err(Error::Conflict("Accounts already exist".into()));
        }
        let user = insert(&tx, &name, Some(&hash), Role::Admin)?;
        tx.commit()?;
        Ok(user)
    }

    pub fn create(&self, name: &str, password: Option<&str>, role: Role) -> Result<User> {
        let name = clean(name)?;
        let hash = match password {
            Some(password) => {
                check(password)?;
                Some(hash(password)?)
            }
            None => None,
        };
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let user = insert(&tx, &name, hash.as_deref(), role)?;
        tx.commit()?;
        Ok(user)
    }

    pub fn proxy_user(&self, name: &str, admin: Option<&str>) -> Result<Option<User>> {
        let Ok(name) = clean(name) else {
            return Ok(None);
        };
        let mut conn = self.conn();
        if let Some(user) = named(&conn, &name)? {
            return Ok((!user.disabled).then_some(user));
        }
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(user) = named(&tx, &name)? {
            return Ok((!user.disabled).then_some(user));
        }
        let promote = match admin {
            Some(admin) => admin.eq_ignore_ascii_case(&name),
            None => count(&tx)? == 0,
        };
        let role = if promote { Role::Admin } else { Role::Member };
        let user = insert(&tx, &name, None, role)?;
        tx.commit()?;
        Ok(Some(user))
    }

    pub fn reset(&self, name: &str, password: &str, create: bool) -> Result<User> {
        let name = clean(name)?;
        check(password)?;
        let hash = hash(password)?;
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let user = match named(&tx, &name)? {
            Some(user) => {
                tx.execute(
                    "UPDATE users SET password_hash = ?2, role = 'admin', disabled = 0 WHERE id = ?1",
                    params![user.id, hash],
                )?;
                tx.execute("DELETE FROM sessions WHERE user_id = ?1", [user.id])?;
                factors::forget(&tx, user.id)?;
                find(&tx, user.id)?.ok_or(Error::Missing)?
            }
            None if create => insert(&tx, &name, Some(&hash), Role::Admin)?,
            None => return Err(Error::Missing),
        };
        tx.commit()?;
        Ok(user)
    }

    pub fn adopted(&self) -> Result<bool> {
        Ok(self
            .conn()
            .query_row("SELECT 1 FROM meta WHERE key = 'adopted'", [], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn mark_adopted(&self) -> Result<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES ('adopted', '1')",
            [],
        )?;
        Ok(())
    }

    pub fn adopter(&self) -> Result<Option<User>> {
        Ok(self
            .conn()
            .query_row(
                &format!(
                    "SELECT {USER} FROM users WHERE role = 'admin' AND disabled = 0
                     ORDER BY id LIMIT 1"
                ),
                [],
                |r| user(r, 0),
            )
            .optional()?)
    }

    pub fn update(&self, id: i64, patch: Patch) -> Result<User> {
        let hash = match &patch.password {
            Some(password) => {
                check(password)?;
                Some(hash(password)?)
            }
            None => None,
        };
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        find(&tx, id)?.ok_or(Error::Missing)?;
        if let Some(role) = patch.role {
            tx.execute(
                "UPDATE users SET role = ?2 WHERE id = ?1",
                params![id, role_name(role)],
            )?;
        }
        if let Some(disabled) = patch.disabled {
            tx.execute(
                "UPDATE users SET disabled = ?2 WHERE id = ?1",
                params![id, disabled],
            )?;
        }
        if patch.disabled == Some(true) || hash.is_some() {
            tx.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
        }
        if let Some(hash) = hash {
            tx.execute(
                "UPDATE users SET password_hash = ?2 WHERE id = ?1",
                params![id, hash],
            )?;
        }
        guard(&tx)?;
        let user = find(&tx, id)?.ok_or(Error::Missing)?;
        tx.commit()?;
        Ok(user)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute("DELETE FROM users WHERE id = ?1", [id])? == 0 {
            return Err(Error::Missing);
        }
        guard(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn begin(&self, user: i64, agent: &str, now: i64) -> Result<String> {
        let token = hex(&random()?);
        let key = key(&token);
        let agent: String = agent
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_AGENT)
            .collect();
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM sessions WHERE user_id = ?1 AND expires <= ?2",
            params![user, now],
        )?;
        tx.execute(
            "INSERT INTO sessions (token_hash, user_id, created, last_seen, expires, agent)
             VALUES (?1, ?2, ?3, ?3, ?4, ?5)",
            params![key, user, now, now + LIFETIME, agent],
        )?;
        tx.execute(
            "DELETE FROM sessions WHERE user_id = ?1 AND token_hash != ?2
             AND token_hash NOT IN (
               SELECT token_hash FROM sessions WHERE user_id = ?1 AND token_hash != ?2
               ORDER BY last_seen DESC, created DESC LIMIT ?3)",
            params![user, key, MAX_SESSIONS - 1],
        )?;
        tx.commit()?;
        Ok(token)
    }

    pub fn resolve(&self, token: &str, now: i64) -> Result<Option<Signed>> {
        if unhex::<32>(token).is_none() {
            return Ok(None);
        }
        let key = key(token);
        let conn = self.conn();
        let found = conn
            .query_row(
                "SELECT s.last_seen, s.expires, u.id, u.name, u.role, u.disabled, u.created,
                        u.password_hash IS NOT NULL
                 FROM sessions s JOIN users u ON u.id = s.user_id
                 WHERE s.token_hash = ?1",
                [&key],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, user(r, 2)?)),
            )
            .optional()?;
        let Some((seen, expires, user)) = found else {
            return Ok(None);
        };
        if expires <= now || user.disabled {
            return Ok(None);
        }
        let touched = now - seen >= TOUCH;
        if touched {
            conn.execute(
                "UPDATE sessions SET last_seen = ?2, expires = ?3 WHERE token_hash = ?1",
                params![key, now, now + LIFETIME],
            )?;
        }
        Ok(Some(Signed {
            user,
            session: id(&key),
            touched,
        }))
    }

    pub fn end(&self, token: &str) -> Result<()> {
        self.conn()
            .execute("DELETE FROM sessions WHERE token_hash = ?1", [key(token)])?;
        Ok(())
    }

    pub fn sessions(&self, user: i64, current: &str, now: i64) -> Result<Vec<Session>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT token_hash, created, last_seen, agent FROM sessions
             WHERE user_id = ?1 AND expires > ?2 ORDER BY last_seen DESC, created DESC",
        )?;
        let rows = stmt.query_map(params![user, now], |r| {
            let hash: Vec<u8> = r.get(0)?;
            Ok(Session {
                id: id(&hash),
                created: r.get(1)?,
                last_seen: r.get(2)?,
                agent: r.get(3)?,
                current: false,
            })
        })?;
        let mut sessions = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        for session in &mut sessions {
            session.current = session.id == current;
        }
        Ok(sessions)
    }

    pub fn revoke(&self, user: i64, session: &str) -> Result<bool> {
        let Some(prefix) = unhex::<8>(session) else {
            return Ok(false);
        };
        let removed = self.conn().execute(
            "DELETE FROM sessions WHERE user_id = ?1 AND substr(token_hash, 1, 8) = ?2",
            params![user, prefix.as_slice()],
        )?;
        Ok(removed > 0)
    }

    pub fn change_password(&self, user: i64, current: &str, new: &str, keep: &str) -> Result<bool> {
        if !self.has_password(user, current)? {
            return Ok(false);
        }
        check(new)?;
        let hash = hash(new)?;
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE users SET password_hash = ?2 WHERE id = ?1",
            params![user, hash],
        )?;
        match unhex::<8>(keep) {
            Some(prefix) => tx.execute(
                "DELETE FROM sessions WHERE user_id = ?1 AND substr(token_hash, 1, 8) != ?2",
                params![user, prefix.as_slice()],
            )?,
            None => tx.execute("DELETE FROM sessions WHERE user_id = ?1", [user])?,
        };
        tx.commit()?;
        Ok(true)
    }

    pub fn purge(&self, now: i64) -> Result<usize> {
        Ok(self
            .conn()
            .execute("DELETE FROM sessions WHERE expires <= ?1", [now])?)
    }

    pub fn add_device(&self, user: i64, name: &str, kind: DeviceKind) -> Result<(Device, String)> {
        let name = clean(name)?;
        let token = device_token()?;
        let hash = key(&squeeze(&token).expect("a fresh token is well formed"));
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if find(&tx, user)?.is_none() {
            return Err(Error::Missing);
        }
        let owned: i64 = tx.query_row(
            "SELECT COUNT(*) FROM devices WHERE user_id = ?1",
            [user],
            |r| r.get(0),
        )?;
        if owned >= MAX_DEVICES {
            return Err(Error::Conflict(format!(
                "An account has at most {MAX_DEVICES} devices"
            )));
        }
        let created = now();
        tx.execute(
            "INSERT INTO devices (user_id, name, kind, token_hash, created)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![user, name, kind.name(), hash, created],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        let device = Device {
            id,
            user,
            name,
            kind,
            created,
            last_seen: None,
            state: None,
            state_at: None,
            profile: None,
            profile_applied: None,
        };
        Ok((device, token))
    }

    pub fn devices(&self, user: i64) -> Result<Vec<Device>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            &format!("SELECT {DEVICE} FROM devices d WHERE d.user_id = ?1 ORDER BY d.id"),
        )?;
        let rows = stmt.query_map([user], |r| device(r, 0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn rename_device(&self, user: i64, id: i64, name: &str) -> Result<bool> {
        let name = clean(name)?;
        let changed = self.conn().execute(
            "UPDATE devices SET name = ?3 WHERE user_id = ?1 AND id = ?2",
            params![user, id, name],
        )?;
        Ok(changed > 0)
    }

    pub fn renew_device_token(&self, user: i64, id: i64) -> Result<Option<(Device, String)>> {
        let token = device_token()?;
        let hash = key(&squeeze(&token).expect("a fresh token is well formed"));
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE devices SET token_hash = ?3 WHERE user_id = ?1 AND id = ?2",
            params![user, id, hash],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        let renewed = tx.query_row(
            &format!("SELECT {DEVICE} FROM devices d WHERE d.id = ?1"),
            [id],
            |r| device(r, 0),
        )?;
        tx.commit()?;
        Ok(Some((renewed, token)))
    }

    pub fn add_syncs(&self, user: i64, id: i64, syncs: &[DeviceSync], now: i64) -> Result<bool> {
        if syncs.len() > MAX_SYNCS {
            return Err(Error::Invalid(format!(
                "At most {MAX_SYNCS} syncs at a time"
            )));
        }
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !owns(&tx, user, id)? {
            return Ok(false);
        }
        let wrong = |sync: &DeviceSync| sync.at > now || sync.at < OLDEST_SYNC;
        for sync in syncs.iter().filter(|sync| !wrong(sync)) {
            add_sync(&tx, id, sync, sync.at)?;
        }
        let mut free = now;
        for sync in syncs.iter().rev() {
            if !wrong(sync) {
                free = free.min(sync.at - 1);
                continue;
            }
            while tx
                .query_row(
                    "SELECT 1 FROM device_sync WHERE device_id = ?1 AND at = ?2",
                    params![id, free],
                    |_| Ok(()),
                )
                .optional()?
                .is_some()
            {
                free -= 1;
            }
            add_sync(&tx, id, sync, free)?;
            free -= 1;
        }
        tx.execute(
            "DELETE FROM device_sync WHERE device_id = ?1 AND id NOT IN (
               SELECT id FROM device_sync WHERE device_id = ?1 ORDER BY at DESC, id DESC LIMIT ?2)",
            params![id, MAX_SYNCS as i64],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn syncs(&self, user: i64, id: i64) -> Result<Option<Vec<DeviceSync>>> {
        let conn = self.conn();
        if !owns(&conn, user, id)? {
            return Ok(None);
        }
        Ok(Some(newest_syncs(&conn, id, MAX_SYNCS)?))
    }

    pub fn set_device_kind(&self, user: i64, id: i64, kind: DeviceKind) -> Result<()> {
        self.conn().execute(
            "UPDATE devices SET kind = ?3 WHERE user_id = ?1 AND id = ?2",
            params![user, id, kind.name()],
        )?;
        Ok(())
    }

    pub fn remove_device(&self, user: i64, id: i64) -> Result<bool> {
        let removed = self.conn().execute(
            "DELETE FROM devices WHERE user_id = ?1 AND id = ?2",
            params![user, id],
        )?;
        Ok(removed > 0)
    }

    pub fn resolve_device(&self, token: &str, now: i64) -> Result<Option<Linked>> {
        let Some(token) = squeeze(token) else {
            return Ok(None);
        };
        let hash = key(&token);
        let conn = self.conn();
        let found = conn
            .query_row(
                &format!(
                    "SELECT {DEVICE}, u.id, u.name, u.role, u.disabled, u.created,
                            u.password_hash IS NOT NULL
                     FROM devices d JOIN users u ON u.id = d.user_id
                     WHERE d.token_hash = ?1"
                ),
                [&hash],
                |r| Ok((device(r, 0)?, user(r, 10)?)),
            )
            .optional()?;
        let Some((mut device, user)) = found else {
            return Ok(None);
        };
        if user.disabled {
            return Ok(None);
        }
        if device.last_seen.is_none_or(|seen| now - seen >= TOUCH) {
            conn.execute(
                "UPDATE devices SET last_seen = ?2 WHERE id = ?1",
                params![device.id, now],
            )?;
            device.last_seen = Some(now);
        }
        Ok(Some(Linked { device, user }))
    }

    pub fn set_device_state(&self, user: i64, id: i64, state: &Value, now: i64) -> Result<bool> {
        let state = state.to_string();
        if state.len() > MAX_STATE {
            return Err(Error::Invalid("The device state is too long".into()));
        }
        let changed = self.conn().execute(
            "UPDATE devices SET state = ?3, state_at = ?4 WHERE user_id = ?1 AND id = ?2",
            params![user, id, state, now],
        )?;
        Ok(changed > 0)
    }

    pub fn add_device_log(
        &self,
        user: i64,
        id: i64,
        koreader: Option<&str>,
        plugin: Option<&str>,
        crashes: &[Crash],
        now: i64,
    ) -> Result<bool> {
        let long = |text: Option<&str>| text.is_some_and(|text| text.len() > MAX_LOG);
        if long(koreader)
            || long(plugin)
            || crashes.iter().any(|crash| long(crash.log.as_deref()))
        {
            return Err(Error::Invalid("The log is too long".into()));
        }
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !owns(&tx, user, id)? {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO device_log (device_id, koreader, plugin, at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (device_id) DO UPDATE SET
               koreader = COALESCE(excluded.koreader, koreader),
               plugin = COALESCE(excluded.plugin, plugin), at = excluded.at",
            params![id, koreader, plugin, now],
        )?;
        for crash in crashes {
            tx.execute(
                "INSERT OR IGNORE INTO device_crash (device_id, at, started, step, log)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id,
                    crash.at.clamp(0, now),
                    crash.started,
                    crash.step,
                    crash.log
                ],
            )?;
        }
        tx.execute(
            "DELETE FROM device_crash WHERE device_id = ?1 AND id NOT IN (
               SELECT id FROM device_crash WHERE device_id = ?1 ORDER BY at DESC, id DESC LIMIT ?2)",
            params![id, MAX_CRASHES as i64],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn device_log(&self, user: i64, id: i64) -> Result<Option<DeviceLog>> {
        let conn = self.conn();
        if !owns(&conn, user, id)? {
            return Ok(None);
        }
        let mut found = conn
            .query_row(
                "SELECT koreader, plugin, at FROM device_log WHERE device_id = ?1",
                [id],
                |r| {
                    Ok(DeviceLog {
                        koreader: r.get(0)?,
                        plugin: r.get(1)?,
                        at: r.get(2)?,
                        crashes: Vec::new(),
                    })
                },
            )
            .optional()?
            .unwrap_or_default();
        let mut stmt = conn.prepare(
            "SELECT at, started, step, log FROM device_crash WHERE device_id = ?1
             ORDER BY at DESC, id DESC",
        )?;
        let rows = stmt.query_map([id], |r| {
            Ok(Crash {
                at: r.get(0)?,
                started: r.get(1)?,
                step: r.get(2)?,
                log: r.get(3)?,
            })
        })?;
        found.crashes = rows.collect::<rusqlite::Result<_>>()?;
        Ok(Some(found))
    }

    pub fn forget_device_log(&self, user: i64, id: i64) -> Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !owns(&tx, user, id)? {
            return Ok(false);
        }
        tx.execute("DELETE FROM device_log WHERE device_id = ?1", [id])?;
        tx.execute("DELETE FROM device_crash WHERE device_id = ?1", [id])?;
        tx.commit()?;
        Ok(true)
    }

    pub fn owns_device(&self, user: i64, id: i64) -> Result<bool> {
        owns(&self.conn(), user, id)
    }

    pub fn set_device_look(&self, user: i64, id: i64, look: &Value, now: i64) -> Result<bool> {
        let changed = self.conn().execute(
            "INSERT INTO device_look (device_id, look, at)
             SELECT id, ?3, ?4 FROM devices WHERE user_id = ?1 AND id = ?2
             ON CONFLICT (device_id) DO UPDATE SET look = excluded.look, at = excluded.at",
            params![user, id, look.to_string(), now],
        )?;
        Ok(changed > 0)
    }

    pub fn device_look(&self, user: i64, id: i64) -> Result<Option<(String, i64)>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT l.look, l.at FROM device_look l JOIN devices d ON d.id = l.device_id
                 WHERE d.user_id = ?1 AND d.id = ?2",
                params![user, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub fn set_device_screen(
        &self,
        user: i64,
        id: i64,
        capture: Capture,
        now: i64,
    ) -> Result<bool> {
        if !SCREEN_KINDS.contains(&capture.kind) {
            return Err(Error::Invalid("Unknown kind of screen".into()));
        }
        if capture.data.is_empty() || capture.data.len() > MAX_SCREEN {
            return Err(Error::Invalid(format!(
                "A screen may be at most {} MB",
                MAX_SCREEN / (1024 * 1024)
            )));
        }
        let sha256 = hex(digest(&SHA256, capture.data).as_ref());
        let changed = self.conn().execute(
            "INSERT INTO device_screen (device_id, kind, mime, sha256, width, height, data, at)
             SELECT id, ?3, ?4, ?5, ?6, ?7, ?8, ?9 FROM devices WHERE user_id = ?1 AND id = ?2
             ON CONFLICT (device_id, kind) DO UPDATE SET mime = excluded.mime,
               sha256 = excluded.sha256, width = excluded.width, height = excluded.height,
               data = excluded.data, at = excluded.at",
            params![
                user,
                id,
                capture.kind,
                capture.mime,
                sha256,
                capture.width,
                capture.height,
                capture.data,
                now
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn confirm_device_screen(
        &self,
        user: i64,
        id: i64,
        kind: &str,
        sha256: &str,
        now: i64,
    ) -> Result<bool> {
        let changed = self.conn().execute(
            "UPDATE device_screen SET at = ?5 WHERE kind = ?3 AND sha256 = ?4
             AND device_id IN (SELECT id FROM devices WHERE user_id = ?1 AND id = ?2)",
            params![user, id, kind, sha256, now],
        )?;
        Ok(changed > 0)
    }

    pub fn device_screens(&self, user: i64, id: i64) -> Result<Vec<Screen>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {SCREEN} FROM device_screen s JOIN devices d ON d.id = s.device_id
             WHERE d.user_id = ?1 AND d.id = ?2 ORDER BY s.kind"
        ))?;
        let rows = stmt.query_map(params![user, id], screen)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn device_screen(
        &self,
        user: i64,
        id: i64,
        kind: &str,
    ) -> Result<Option<(Screen, Vec<u8>)>> {
        Ok(self
            .conn()
            .query_row(
                &format!(
                    "SELECT {SCREEN}, s.data
                     FROM device_screen s JOIN devices d ON d.id = s.device_id
                     WHERE d.user_id = ?1 AND d.id = ?2 AND s.kind = ?3"
                ),
                params![user, id, kind],
                |r| Ok((screen(r)?, r.get(6)?)),
            )
            .optional()?)
    }

    pub fn set_device_catalogue(
        &self,
        user: i64,
        id: i64,
        koreader: Option<&str>,
        entries: &Value,
        now: i64,
    ) -> Result<bool> {
        let changed = self.conn().execute(
            "INSERT INTO device_catalogue (device_id, koreader, entries, at)
             SELECT id, ?3, ?4, ?5 FROM devices WHERE user_id = ?1 AND id = ?2
             ON CONFLICT (device_id) DO UPDATE SET
               koreader = excluded.koreader, entries = excluded.entries, at = excluded.at",
            params![user, id, koreader, entries.to_string(), now],
        )?;
        Ok(changed > 0)
    }

    pub fn device_catalogue(&self, user: i64, id: i64) -> Result<Option<(Option<String>, String)>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT c.koreader, c.entries
                 FROM device_catalogue c JOIN devices d ON d.id = c.device_id
                 WHERE d.user_id = ?1 AND d.id = ?2",
                params![user, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub fn forget_device_look(&self, user: i64, id: i64) -> Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !owns(&tx, user, id)? {
            return Ok(false);
        }
        for table in ["device_look", "device_screen", "device_catalogue"] {
            tx.execute(&format!("DELETE FROM {table} WHERE device_id = ?1"), [id])?;
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn profiles(&self, user: i64) -> Result<Vec<Profile>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, settings, updated FROM device_profile
             WHERE user_id = ?1 ORDER BY name COLLATE NOCASE, id",
        )?;
        let rows = stmt.query_map([user], profile)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_profile(
        &self,
        user: i64,
        id: Option<i64>,
        name: &str,
        settings: &Value,
        now: i64,
    ) -> Result<Profile> {
        let name = clean(name)?;
        let settings = settings.to_string();
        if settings.len() > MAX_VALUE {
            return Err(Error::Invalid("The settings are too long".into()));
        }
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (id, updated) = match id {
            Some(id) => {
                let before: Option<i64> = tx
                    .query_row(
                        "SELECT updated FROM device_profile WHERE user_id = ?1 AND id = ?2",
                        params![user, id],
                        |r| r.get(0),
                    )
                    .optional()?;
                let updated = now.max(before.ok_or(Error::Missing)? + 1);
                tx.execute(
                    "UPDATE device_profile SET name = ?3, settings = ?4, updated = ?5
                     WHERE user_id = ?1 AND id = ?2",
                    params![user, id, name, settings, updated],
                )?;
                (id, updated)
            }
            None => {
                if find(&tx, user)?.is_none() {
                    return Err(Error::Missing);
                }
                let owned: i64 = tx.query_row(
                    "SELECT COUNT(*) FROM device_profile WHERE user_id = ?1",
                    [user],
                    |r| r.get(0),
                )?;
                if owned >= MAX_PROFILES {
                    return Err(Error::Conflict(format!(
                        "An account has at most {MAX_PROFILES} sets of reader settings"
                    )));
                }
                tx.execute(
                    "INSERT INTO device_profile (user_id, name, settings, updated)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![user, name, settings, now],
                )?;
                (tx.last_insert_rowid(), now)
            }
        };
        tx.commit()?;
        Ok(Profile {
            id,
            name,
            settings,
            updated,
        })
    }

    pub fn delete_profile(&self, user: i64, id: i64) -> Result<bool> {
        let removed = self.conn().execute(
            "DELETE FROM device_profile WHERE user_id = ?1 AND id = ?2",
            params![user, id],
        )?;
        Ok(removed > 0)
    }

    pub fn assign_profile(&self, user: i64, device: i64, profile: Option<i64>) -> Result<bool> {
        let conn = self.conn();
        if let Some(profile) = profile {
            let owned: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM device_profile WHERE user_id = ?1 AND id = ?2)",
                params![user, profile],
                |r| r.get(0),
            )?;
            if !owned {
                return Ok(false);
            }
        }
        let changed = conn.execute(
            "UPDATE devices SET profile_id = ?3, profile_applied = NULL
             WHERE user_id = ?1 AND id = ?2",
            params![user, device, profile],
        )?;
        Ok(changed > 0)
    }

    pub fn device_profile(&self, user: i64, device: i64) -> Result<Option<Profile>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT p.id, p.name, p.settings, p.updated
                 FROM devices d JOIN device_profile p ON p.id = d.profile_id
                 WHERE d.user_id = ?1 AND d.id = ?2 AND p.user_id = ?1",
                params![user, device],
                profile,
            )
            .optional()?)
    }

    pub fn profile_applied(&self, user: i64, device: i64, updated: i64) -> Result<bool> {
        let changed = self.conn().execute(
            "UPDATE devices SET profile_applied = ?3 WHERE user_id = ?1 AND id = ?2",
            params![user, device, updated],
        )?;
        Ok(changed > 0)
    }

    pub fn add_access_token(
        &self,
        user: i64,
        name: &str,
        scopes: &[String],
        expires: Option<i64>,
        now: i64,
    ) -> Result<(AccessToken, String)> {
        let name = clean(name)?;
        let mut kept: Vec<String> = Vec::new();
        for scope in scopes {
            if !SCOPES.contains(&scope.as_str()) {
                return Err(Error::Invalid(format!("Unknown permission: {scope}")));
            }
            if !kept.contains(scope) {
                kept.push(scope.clone());
            }
        }
        if kept.is_empty() {
            return Err(Error::Invalid("Choose at least one permission".into()));
        }
        if expires.is_some_and(|at| at <= now) {
            return Err(Error::Invalid("The expiry lies in the past".into()));
        }
        let token = format!("{ACCESS_PREFIX}{}", hex(&random()?[..20]));
        let hash = key(&token);
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(owner) = find(&tx, user)? else {
            return Err(Error::Missing);
        };
        if owner.role != Role::Admin && kept.iter().any(|s| s == "admin") {
            return Err(Error::Invalid(
                "Only an admin can give the admin permission".into(),
            ));
        }
        let owned: i64 = tx.query_row(
            "SELECT COUNT(*) FROM access_token WHERE user_id = ?1 AND scopes <> 'player'",
            [user],
            |r| r.get(0),
        )?;
        if owned >= MAX_ACCESS_TOKENS {
            return Err(Error::Conflict(format!(
                "An account has at most {MAX_ACCESS_TOKENS} access tokens"
            )));
        }
        tx.execute(
            "INSERT INTO access_token (user_id, name, token_hash, scopes, created, expires)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![user, name, hash, kept.join(" "), now, expires],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        let made = AccessToken {
            id,
            name,
            scopes: kept,
            created: now,
            last_used: None,
            expires,
        };
        Ok((made, token))
    }

    fn recognise_player(&self, name: &str, password: &str, now: i64) -> Result<Option<User>> {
        if let Some(user) = self.recognise(name, password)? {
            return Ok((!self.factors(user.id)?.totp).then_some(user));
        }
        let Some((password, code)) = password
            .len()
            .checked_sub(CODE_LENGTH)
            .and_then(|at| password.split_at_checked(at))
            .filter(|(_, code)| code.bytes().all(|b| b.is_ascii_digit()))
        else {
            return Ok(None);
        };
        let Some(user) = self.recognise(name, password)? else {
            return Ok(None);
        };
        if !self.factors(user.id)?.totp {
            return Ok(None);
        }
        Ok(match self.second(user, Some(code), now)? {
            Entry::Open(user) => Some(user),
            _ => None,
        })
    }

    pub fn player_login(
        &self,
        name: &str,
        password: &str,
        label: &str,
        now: i64,
    ) -> Result<Option<(User, String)>> {
        let Some(user) = self.recognise_player(name, password, now)? else {
            return Ok(None);
        };
        let label = clean(label).unwrap_or_else(|_| "Audiobook app".into());
        let token = format!("{ACCESS_PREFIX}{}", hex(&random()?[..20]));
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM access_token WHERE user_id = ?1 AND scopes = ?2 AND id NOT IN (
               SELECT id FROM access_token WHERE user_id = ?1 AND scopes = ?2
               ORDER BY COALESCE(last_used, created) DESC, id DESC LIMIT ?3)",
            params![user.id, PLAYER, MAX_PLAYERS - 1],
        )?;
        tx.execute(
            "INSERT INTO access_token (user_id, name, token_hash, scopes, created)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![user.id, label, key(&token), PLAYER, now],
        )?;
        tx.commit()?;
        Ok(Some((user, token)))
    }

    pub fn delete_access_token_by_secret(&self, token: &str) -> Result<()> {
        self.conn().execute(
            "DELETE FROM access_token WHERE token_hash = ?1 AND scopes = ?2",
            params![key(token), PLAYER],
        )?;
        Ok(())
    }

    pub fn access_tokens(&self, user: i64) -> Result<Vec<AccessToken>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {ACCESS} FROM access_token t WHERE t.user_id = ?1 ORDER BY t.id"
        ))?;
        let rows = stmt.query_map([user], |r| access_token(r, 0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn delete_access_token(&self, user: i64, id: i64) -> Result<bool> {
        let removed = self.conn().execute(
            "DELETE FROM access_token WHERE user_id = ?1 AND id = ?2",
            params![user, id],
        )?;
        Ok(removed > 0)
    }

    pub fn resolve_access_token(&self, token: &str, now: i64) -> Result<Option<(User, AccessToken)>> {
        if !token.starts_with(ACCESS_PREFIX) || token.len() > 128 {
            return Ok(None);
        }
        let hash = key(token);
        let conn = self.conn();
        let found = conn
            .query_row(
                &format!(
                    "SELECT {ACCESS}, u.id, u.name, u.role, u.disabled, u.created,
                            u.password_hash IS NOT NULL
                     FROM access_token t JOIN users u ON u.id = t.user_id
                     WHERE t.token_hash = ?1"
                ),
                [&hash],
                |r| Ok((access_token(r, 0)?, user(r, 6)?)),
            )
            .optional()?;
        let Some((mut token, user)) = found else {
            return Ok(None);
        };
        if user.disabled || token.expires.is_some_and(|at| at <= now) {
            return Ok(None);
        }
        if token.last_used.is_none_or(|used| now - used >= TOUCH) {
            conn.execute(
                "UPDATE access_token SET last_used = ?2 WHERE id = ?1",
                params![token.id, now],
            )?;
            token.last_used = Some(now);
        }
        Ok(Some((user, token)))
    }

    pub fn wallpapers(&self, user: i64) -> Result<Vec<Wallpaper>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, mime, sha256, size FROM device_wallpaper
             WHERE user_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([user], wallpaper)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_wallpaper(
        &self,
        user: i64,
        name: &str,
        mime: &str,
        data: &[u8],
        now: i64,
    ) -> Result<Wallpaper> {
        let name = clean(name)?;
        if data.is_empty() || data.len() > MAX_WALLPAPER {
            return Err(Error::Invalid(format!(
                "A wallpaper may be at most {} MB",
                MAX_WALLPAPER / (1024 * 1024)
            )));
        }
        let sha256 = hex(digest(&SHA256, data).as_ref());
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if find(&tx, user)?.is_none() {
            return Err(Error::Missing);
        }
        let owned: i64 = tx.query_row(
            "SELECT COUNT(*) FROM device_wallpaper WHERE user_id = ?1",
            [user],
            |r| r.get(0),
        )?;
        if owned >= MAX_WALLPAPERS {
            return Err(Error::Conflict(format!(
                "An account has at most {MAX_WALLPAPERS} wallpapers"
            )));
        }
        tx.execute(
            "INSERT INTO device_wallpaper (user_id, name, mime, sha256, size, data, created)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![user, name, mime, sha256, data.len() as i64, data, now],
        )?;
        let id = tx.last_insert_rowid();
        touch_profiles(&tx, user, now)?;
        tx.commit()?;
        Ok(Wallpaper {
            id,
            name,
            mime: mime.to_owned(),
            sha256,
            size: data.len() as i64,
        })
    }

    pub fn wallpaper(&self, user: i64, id: i64) -> Result<Option<(Wallpaper, Vec<u8>)>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, name, mime, sha256, size, data FROM device_wallpaper
                 WHERE user_id = ?1 AND id = ?2",
                params![user, id],
                |r| Ok((wallpaper(r)?, r.get(5)?)),
            )
            .optional()?)
    }

    pub fn delete_wallpaper(&self, user: i64, id: i64, now: i64) -> Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let removed = tx.execute(
            "DELETE FROM device_wallpaper WHERE user_id = ?1 AND id = ?2",
            params![user, id],
        )?;
        touch_profiles(&tx, user, now)?;
        tx.commit()?;
        Ok(removed > 0)
    }

    fn prefs(&self, user: i64) -> Result<Value> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT key, value FROM prefs WHERE user_id = ?1")?;
        let rows = stmt.query_map([user], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut all = Map::new();
        for row in rows {
            let (key, value) = row?;
            let value = serde_json::from_str(&value)
                .map_err(|err| Error::Failed(format!("preference {key}: {err}")))?;
            all.insert(key, value);
        }
        Ok(Value::Object(all))
    }

    fn put(&self, user: i64, key: &str, value: &Value) -> Result<()> {
        if !PREFS.contains(&key) {
            return Err(Error::Invalid(format!(
                "A preference is one of {}",
                PREFS.join(", ")
            )));
        }
        let value = value.to_string();
        if value.len() > MAX_VALUE {
            return Err(Error::Invalid(format!(
                "A preference may be at most {} KiB",
                MAX_VALUE / 1024
            )));
        }
        self.conn().execute(
            "INSERT INTO prefs (user_id, key, value) VALUES (?1, ?2, ?3)
             ON CONFLICT (user_id, key) DO UPDATE SET value = excluded.value",
            params![user, key, value],
        )?;
        Ok(())
    }
}

impl PrefsStore for Accounts {
    fn get(&self, user: i64) -> std::result::Result<Value, String> {
        self.prefs(user).map_err(|err| err.to_string())
    }

    fn set(&self, user: i64, key: &str, value: Value) -> std::result::Result<(), String> {
        self.put(user, key, &value).map_err(|err| err.to_string())
    }
}

impl DeviceStore for Accounts {
    fn devices(&self, user: i64) -> std::result::Result<Vec<LinkedDevice>, String> {
        let devices = Accounts::devices(self, user).map_err(|err| err.to_string())?;
        let conn = self.conn();
        devices
            .into_iter()
            .map(|d| {
                let last = newest_syncs(&conn, d.id, 1).map_err(|err| err.to_string())?;
                let last_crash = conn
                    .query_row(
                        "SELECT MAX(at) FROM device_crash WHERE device_id = ?1",
                        [d.id],
                        |r| r.get(0),
                    )
                    .map_err(|err| err.to_string())?;
                Ok(LinkedDevice {
                    id: d.id,
                    name: d.name,
                    kindle: d.kind == DeviceKind::Kindle,
                    last_seen: d.last_seen,
                    state: d.state.and_then(|state| serde_json::from_str(&state).ok()),
                    state_at: d.state_at,
                    last_sync: last.into_iter().next().map(|sync| DeviceSync {
                        detail: None,
                        ..sync
                    }),
                    last_crash,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
