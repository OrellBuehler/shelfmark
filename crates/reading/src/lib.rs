mod error;
mod sync;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use shelfmark_model::{
    Annotation, AnnotationKind, BookId, BookStatus, DiscoverItem, DiscoverMark, ReadStatus,
    ReadingState, RecentRead,
};

pub use error::{Error, Result};
pub use sync::{Changes, NoteChange, ReadAt, StatusChange, Word};

const SCHEMA_VERSION: i64 = 6;
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
const TABLES: [&str; 3] = ["reading_state", "annotation", "book_status"];
const DEVICE_FORMAT: &str = "KOREADER";
const MAX_AGE: i64 = 10 * 365 * 86400;
const MAX_MARKS: i64 = 5000;
const MAX_MARK_KEY: usize = 200;

pub struct ReadingStore {
    conn: Mutex<Connection>,
}

const MS: &str = "CAST(round((julianday(r.updated) - 2440587.5) * 86400000) AS INTEGER)";
const ISO: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', ?5 / 1000.0, 'unixepoch')";
const SESSION: &str = "id, audiobook_id, client, started, updated, seconds, position";

#[derive(Clone, Debug, PartialEq)]
pub struct Listening {
    pub audiobook: BookId,
    pub position_ms: f64,
    pub progress: f64,
    pub updated: i64,
    pub started: i64,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListenSession {
    pub id: String,
    pub audiobook: BookId,
    pub client: String,
    pub started: i64,
    pub updated: i64,
    pub seconds: f64,
    pub position: f64,
}

fn listen_session(r: &Row) -> rusqlite::Result<ListenSession> {
    Ok(ListenSession {
        id: r.get(0)?,
        audiobook: r.get(1)?,
        client: r.get(2)?,
        started: r.get(3)?,
        updated: r.get(4)?,
        seconds: r.get(5)?,
        position: r.get(6)?,
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DeviceState<'a> {
    pub book: BookId,
    pub progress: f64,
    pub position: Option<&'a str>,
    pub cfi: Option<&'a str>,
    pub age: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendTarget {
    pub user: i64,
    pub target: String,
    pub address: Option<String>,
    pub auto_after: Option<BookId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session {
    pub book_id: BookId,
    pub page: i64,
    pub start: i64,
    pub duration: i64,
    pub total_pages: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceRead {
    pub seconds: i64,
    pub pages: i64,
    pub recent: i64,
    pub last: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayRead {
    pub day: i64,
    pub date: String,
    pub seconds: i64,
    pub pages: i64,
    pub listened: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    pub kind: String,
    pub value: i64,
    pub since: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnDeviceFile {
    pub path: String,
    pub size: i64,
    pub modified: i64,
    pub title: Option<String>,
    pub authors: Option<String>,
    pub book_id: Option<BookId>,
    pub matched: bool,
    pub unlinked: bool,
    pub remove: bool,
}

const ON_DEVICE_FILE: &str =
    "path, size, modified, title, authors, book_id, matched, unlinked, remove";

fn on_device_file(r: &Row) -> rusqlite::Result<OnDeviceFile> {
    Ok(OnDeviceFile {
        path: r.get(0)?,
        size: r.get(1)?,
        modified: r.get(2)?,
        title: r.get(3)?,
        authors: r.get(4)?,
        book_id: r.get(5)?,
        matched: r.get(6)?,
        unlinked: r.get(7)?,
        remove: r.get(8)?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
    pub user: i64,
    pub target: String,
    pub book_id: BookId,
    pub queued: String,
    pub delivered: Option<String>,
    pub error: Option<String>,
}

fn send_target(r: &Row) -> rusqlite::Result<SendTarget> {
    Ok(SendTarget {
        user: r.get(0)?,
        target: r.get(1)?,
        address: r.get(2)?,
        auto_after: r.get(3)?,
    })
}

impl ReadingStore {
    pub fn open(library_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(library_dir)?;
        let conn = Connection::open(library_dir.join("shelfmark.db"))?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        set_journal_mode(&conn, library_dir)?;
        migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        Ok(self.conn.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn progress(&self, user: i64) -> Result<HashMap<BookId, f64>> {
        let recent = self.recent(user)?;
        Ok(recent.into_iter().map(|r| (r.id, r.progress)).collect())
    }

    pub fn recent(&self, user: i64) -> Result<Vec<RecentRead>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT book_id, progress, MAX(updated) AS latest FROM reading_state
             WHERE user_id = ?1 GROUP BY book_id ORDER BY latest DESC, book_id DESC",
        )?;
        let rows = stmt.query_map([user], |r| {
            Ok(RecentRead {
                id: r.get(0)?,
                progress: r.get(1)?,
                updated: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn state(&self, user: i64, book: BookId) -> Result<Option<ReadingState>> {
        let conn = self.conn()?;
        Ok(conn
            .query_row(
                "SELECT book_id, format, position, progress, updated FROM reading_state
                 WHERE user_id = ?1 AND book_id = ?2
                 ORDER BY updated DESC, format = 'KOREADER', rowid DESC LIMIT 1",
                params![user, book],
                |r| {
                    Ok(ReadingState {
                        book_id: r.get(0)?,
                        format: r.get(1)?,
                        position: r.get(2)?,
                        progress: r.get(3)?,
                        updated: r.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn set_state(&self, user: i64, state: &ReadingState) -> Result<()> {
        let conn = self.conn()?;
        let progress = if state.progress.is_finite() {
            state.progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let updated = (!state.updated.is_empty()).then_some(state.updated.as_str());
        conn.execute(
            &format!(
                "INSERT INTO reading_state (user_id, book_id, format, position, progress, updated)
                 VALUES (?1, ?2, ?3, ?4, ?5, COALESCE(?6, {NOW}))
                 ON CONFLICT(user_id, book_id, device, format) DO UPDATE SET
                   position = excluded.position,
                   progress = excluded.progress,
                   updated = excluded.updated"
            ),
            params![
                user,
                state.book_id,
                state.format.to_uppercase(),
                state.position,
                progress,
                updated
            ],
        )?;
        Ok(())
    }

    pub fn set_device_state(&self, user: i64, device: &str, at: &DeviceState) -> Result<String> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let updated: String = tx.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1 || ' seconds')",
            [-at.age.clamp(0, MAX_AGE)],
            |r| r.get(0),
        )?;
        tx.execute(
            "DELETE FROM reading_state WHERE user_id = ?1 AND book_id = ?2 AND device = ?3",
            params![user, at.book, device],
        )?;
        for (format, position) in [(DEVICE_FORMAT, at.position), ("EPUB", at.cfi)] {
            if format == DEVICE_FORMAT || position.is_some() {
                tx.execute(
                    "INSERT INTO reading_state
                       (user_id, book_id, device, format, position, progress, updated)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        user,
                        at.book,
                        device,
                        format,
                        position,
                        at.progress.clamp(0.0, 1.0),
                        updated
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(updated)
    }

    pub fn device_position(
        &self,
        user: i64,
        book: BookId,
        updated: &str,
    ) -> Result<Option<String>> {
        let conn = self.conn()?;
        Ok(conn
            .query_row(
                "SELECT position FROM reading_state
                 WHERE user_id = ?1 AND book_id = ?2 AND format = ?3 AND updated = ?4",
                params![user, book, DEVICE_FORMAT, updated],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    pub fn annotations(&self, user: i64, book: BookId) -> Result<Vec<Annotation>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, book_id, kind, position, text, note, color, chapter, created, updated
             FROM annotation WHERE user_id = ?1 AND book_id = ?2 ORDER BY created, rowid",
        )?;
        let rows = stmt.query_map(params![user, book], annotation_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_annotation(&self, user: i64, a: &Annotation) -> Result<()> {
        if a.id.is_empty() {
            return Err(Error::Invalid("annotation id is empty".into()));
        }
        let conn = self.conn()?;
        let created = (!a.created.is_empty()).then_some(a.created.as_str());
        let updated = (!a.updated.is_empty()).then_some(a.updated.as_str());
        let changed = conn.execute(
            &format!(
                "INSERT INTO annotation
                   (id, user_id, book_id, kind, position, text, note, color, chapter, created, updated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                         COALESCE(?10, {NOW}), COALESCE(?11, ?10, {NOW}))
                 ON CONFLICT(id) DO UPDATE SET
                   book_id = excluded.book_id,
                   kind = excluded.kind,
                   position = excluded.position,
                   text = excluded.text,
                   note = excluded.note,
                   color = excluded.color,
                   chapter = excluded.chapter,
                   created = excluded.created,
                   updated = excluded.updated
                 WHERE annotation.user_id = excluded.user_id"
            ),
            params![
                a.id,
                user,
                a.book_id,
                kind_to_str(a.kind),
                a.position,
                a.text,
                a.note,
                a.color,
                a.chapter,
                created,
                updated
            ],
        )?;
        if changed == 0 {
            return Err(Error::Invalid(
                "annotation id belongs to another reader".into(),
            ));
        }
        Ok(())
    }

    pub fn import_annotations(&self, user: i64, found: &[(Annotation, i64, i64)]) -> Result<usize> {
        const STAMP: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', ?10, 'unixepoch')";
        const CHANGED: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', ?11, 'unixepoch')";
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let mut changed = 0;
        for (a, created, updated) in found {
            if a.position.starts_with("epubcfi(") {
                tx.execute(
                    "UPDATE annotation SET position = ?3
                     WHERE id = ?1 AND user_id = ?2 AND position LIKE 'koreader:%'",
                    params![a.id, user, a.position],
                )?;
            }
            changed += tx.execute(
                &format!(
                    "INSERT INTO annotation
                       (id, user_id, book_id, kind, position, text, note, color, chapter, created, updated)
                     SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, {STAMP}, {CHANGED}
                     WHERE NOT EXISTS (SELECT 1 FROM annotation_gone
                                       WHERE id = ?1 AND updated >= {CHANGED})
                     ON CONFLICT(id) DO UPDATE SET
                       position = CASE WHEN excluded.position LIKE 'koreader:%'
                                       THEN annotation.position ELSE excluded.position END,
                       text = excluded.text,
                       note = excluded.note,
                       color = excluded.color,
                       chapter = excluded.chapter,
                       updated = excluded.updated
                     WHERE annotation.user_id = excluded.user_id
                       AND annotation.book_id = excluded.book_id
                       AND excluded.updated > annotation.updated"
                ),
                params![
                    a.id,
                    user,
                    a.book_id,
                    kind_to_str(a.kind),
                    a.position,
                    a.text,
                    a.note,
                    a.color,
                    a.chapter,
                    created,
                    (*updated).max(*created)
                ],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn random_highlight(&self, user: i64) -> Result<Option<(BookId, String)>> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT book_id, text FROM annotation
                 WHERE user_id = ?1 AND book_id > 0 AND kind = 'highlight'
                   AND length(trim(coalesce(text, ''))) > 0
                 ORDER BY random() LIMIT 1",
                [user],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub fn delete_annotation(&self, user: i64, id: &str) -> Result<()> {
        self.conn()?.execute(
            "DELETE FROM annotation WHERE id = ?1 AND user_id = ?2",
            params![id, user],
        )?;
        Ok(())
    }

    pub fn book_status(&self, user: i64, book: BookId) -> Result<BookStatus> {
        let conn = self.conn()?;
        Ok(conn
            .query_row(
                "SELECT status, rating FROM book_status WHERE user_id = ?1 AND book_id = ?2",
                params![user, book],
                status_from_row,
            )
            .optional()?
            .unwrap_or_default())
    }

    pub fn set_book_status(
        &self,
        user: i64,
        book: BookId,
        status: Option<ReadStatus>,
        rating: Option<u8>,
    ) -> Result<()> {
        if rating.is_some_and(|r| r > 10) {
            return Err(Error::Invalid("rating must be between 0 and 10".into()));
        }
        let rating = rating.filter(|&r| r > 0);
        let conn = self.conn()?;
        conn.execute(
            &format!(
                "INSERT INTO book_status (user_id, book_id, status, rating, updated, finished)
                 VALUES (?1, ?2, ?3, ?4, {NOW}, CASE WHEN ?3 = 'read' THEN date('now') END)
                 ON CONFLICT(user_id, book_id) DO UPDATE SET
                   finished = CASE WHEN excluded.status = 'read' THEN COALESCE(
                     CASE WHEN book_status.status = 'read' THEN book_status.finished END,
                     excluded.finished) END,
                   status = excluded.status,
                   rating = excluded.rating,
                   updated = excluded.updated"
            ),
            params![user, book, status.map(ReadStatus::as_str), rating],
        )?;
        Ok(())
    }

    pub fn finish(&self, user: i64, book: BookId, date: &str) -> Result<bool> {
        let changed = self.conn()?.execute(
            &format!(
                "INSERT INTO book_status (user_id, book_id, status, updated, finished)
                 VALUES (?1, ?2, 'read', {NOW}, ?3)
                 ON CONFLICT(user_id, book_id) DO UPDATE SET
                   status = 'read', updated = excluded.updated, finished = excluded.finished
                 WHERE book_status.status IS NOT 'read'"
            ),
            params![user, book, date],
        )?;
        Ok(changed > 0)
    }

    pub fn rate(&self, user: i64, book: BookId, rating: u8, initial: bool) -> Result<bool> {
        if !(1..=10).contains(&rating) {
            return Err(Error::Invalid("rating must be between 1 and 10".into()));
        }
        let changed = self.conn()?.execute(
            &format!(
                "INSERT INTO book_status (user_id, book_id, rating, updated)
                 VALUES (?1, ?2, ?3, {NOW})
                 ON CONFLICT(user_id, book_id) DO UPDATE SET
                   rating = excluded.rating, updated = excluded.updated
                 WHERE book_status.rating IS NULL
                   OR (NOT ?4 AND book_status.rating <> excluded.rating)"
            ),
            params![user, book, rating, initial],
        )?;
        Ok(changed > 0)
    }

    pub fn finished(&self, user: i64) -> Result<Vec<(BookId, String)>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT book_id, finished FROM book_status
             WHERE user_id = ?1 AND status = 'read' AND finished IS NOT NULL
             ORDER BY finished DESC, book_id DESC",
        )?;
        let rows = stmt.query_map([user], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn goals(&self, user: i64) -> Result<Vec<Goal>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT kind, value, since FROM reading_goal WHERE user_id = ?1 ORDER BY since, rowid",
        )?;
        let rows = stmt.query_map([user], |r| {
            Ok(Goal {
                kind: r.get(0)?,
                value: r.get(1)?,
                since: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_goal(&self, user: i64, kind: &str, value: i64, now: i64) -> Result<bool> {
        if value < 0 {
            return Err(Error::Invalid("a goal cannot be negative".into()));
        }
        let changed = self.conn()?.execute(
            "INSERT OR REPLACE INTO reading_goal (user_id, kind, value, since)
             SELECT ?1, ?2, ?3, ?4
             WHERE ?3 IS NOT (SELECT value FROM reading_goal
                              WHERE user_id = ?1 AND kind = ?2 ORDER BY since DESC, rowid DESC LIMIT 1)",
            params![user, kind, value, now],
        )?;
        Ok(changed > 0)
    }

    pub fn statuses(&self, user: i64) -> Result<HashMap<BookId, BookStatus>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT status, rating, book_id FROM book_status
                          WHERE user_id = ?1 AND (status IS NOT NULL OR rating IS NOT NULL)",
        )?;
        let rows = stmt.query_map([user], |r| {
            Ok((r.get::<_, BookId>(2)?, status_from_row(r)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn discover_marks(&self, user: i64) -> Result<Vec<DiscoverItem>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT state, item FROM discover_mark WHERE user_id = ?1 ORDER BY added DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([user], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (state, json) = row?;
            if let Ok(mut item) = serde_json::from_str::<DiscoverItem>(&json) {
                item.mark = DiscoverMark::parse(&state);
                out.push(item);
            }
        }
        Ok(out)
    }

    pub fn set_discover_mark(
        &self,
        user: i64,
        item: &DiscoverItem,
        mark: Option<DiscoverMark>,
    ) -> Result<()> {
        let key = item.key.as_str();
        if key.is_empty() || key.len() > MAX_MARK_KEY {
            return Err(Error::Invalid("not a book that can be saved".into()));
        }
        let conn = self.conn()?;
        let Some(mark) = mark else {
            conn.execute(
                "DELETE FROM discover_mark WHERE user_id = ?1 AND key = ?2",
                params![user, key],
            )?;
            return Ok(());
        };
        let known: i64 = conn.query_row(
            "SELECT COUNT(*) FROM discover_mark WHERE user_id = ?1 AND key <> ?2",
            params![user, key],
            |r| r.get(0),
        )?;
        if known >= MAX_MARKS {
            return Err(Error::Invalid(
                "the list is full; remove some books from it first".into(),
            ));
        }
        let stored = DiscoverItem {
            links: Vec::new(),
            owned: None,
            mark: None,
            ..item.clone()
        };
        let json = serde_json::to_string(&stored).map_err(|e| Error::Invalid(e.to_string()))?;
        conn.execute(
            &format!(
                "INSERT INTO discover_mark (user_id, key, state, item, added)
                 VALUES (?1, ?2, ?3, ?4, {NOW})
                 ON CONFLICT(user_id, key) DO UPDATE SET
                   state = excluded.state,
                   item = excluded.item,
                   added = excluded.added"
            ),
            params![user, key, mark.as_str(), json],
        )?;
        Ok(())
    }

    pub fn delete_book(&self, book: BookId) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM reading_state WHERE book_id = ?1", [book])?;
        tx.execute("DELETE FROM annotation WHERE book_id = ?1", [book])?;
        tx.execute("DELETE FROM annotation_gone WHERE book_id = ?1", [book])?;
        tx.execute("DELETE FROM book_status WHERE book_id = ?1", [book])?;
        tx.execute("DELETE FROM send_queue WHERE book_id = ?1", [book])?;
        tx.execute("DELETE FROM device_book WHERE book_id = ?1", [book])?;
        tx.execute("DELETE FROM send_seen WHERE book_id = ?1", [book])?;
        tx.execute("DELETE FROM reading_session WHERE book_id = ?1", [book])?;
        tx.execute("DELETE FROM reading_span WHERE book_id = ?1", [book])?;
        tx.execute("UPDATE word SET book_id = NULL WHERE book_id = ?1", [book])?;
        tx.execute(
            "UPDATE device_file SET book_id = NULL, matched = 0 WHERE book_id = ?1",
            [book],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn forget_user(&self, user: i64) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        for table in TABLES.into_iter().chain([
            "discover_mark",
            "send_target",
            "send_queue",
            "device_book",
            "device_file",
            "send_seen",
            "reading_session",
            "reading_goal",
            "listen_state",
            "listen_session",
            "annotation_gone",
            "reader",
            "reading_span",
            "word",
        ]) {
            tx.execute(&format!("DELETE FROM {table} WHERE user_id = ?1"), [user])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn forget_audiobooks_except(&self, alive: &HashSet<BookId>) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let mut gone = HashSet::new();
        for table in TABLES {
            let mut stmt = tx.prepare(&format!(
                "SELECT DISTINCT book_id FROM {table} WHERE book_id < 0"
            ))?;
            for id in stmt.query_map([], |r| r.get::<_, BookId>(0))? {
                let id = id?;
                if !alive.contains(&-id) {
                    gone.insert(id);
                }
            }
        }
        for id in gone {
            for table in TABLES {
                tx.execute(&format!("DELETE FROM {table} WHERE book_id = ?1"), [id])?;
            }
        }
        for table in ["listen_state", "listen_session"] {
            let mut stmt = tx.prepare(&format!("SELECT DISTINCT audiobook_id FROM {table}"))?;
            let ids = stmt
                .query_map([], |r| r.get::<_, BookId>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(stmt);
            for id in ids.into_iter().filter(|id| !alive.contains(id)) {
                tx.execute(
                    &format!("DELETE FROM {table} WHERE audiobook_id = ?1"),
                    [id],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn listening(&self, user: i64) -> Result<Vec<Listening>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT -r.book_id, CAST(r.position AS REAL), r.progress, {MS}, s.started, COALESCE(s.hidden, 0)
             FROM reading_state r
             LEFT JOIN listen_state s ON s.user_id = r.user_id AND s.audiobook_id = -r.book_id
             WHERE r.user_id = ?1 AND r.book_id < 0 AND r.format = 'AUDIO'"
        ))?;
        let rows = stmt.query_map([user], |r| {
            let updated: i64 = r.get(3)?;
            Ok(Listening {
                audiobook: r.get(0)?,
                position_ms: r.get::<_, Option<f64>>(1)?.unwrap_or(0.0),
                progress: r.get(2)?,
                updated,
                started: r.get::<_, Option<i64>>(4)?.unwrap_or(updated),
                hidden: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn listen(
        &self,
        user: i64,
        audiobook: BookId,
        position_ms: f64,
        progress: f64,
        at: i64,
        only_newer: bool,
    ) -> Result<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let progress = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let position = format!("{}", position_ms.max(0.0).round() as i64);
        let changed = tx.execute(
            &format!(
                "INSERT INTO reading_state (user_id, book_id, format, position, progress, updated)
                 VALUES (?1, ?2, 'AUDIO', ?3, ?4, {ISO})
                 ON CONFLICT(user_id, book_id, device, format) DO UPDATE SET
                   position = excluded.position,
                   progress = excluded.progress,
                   updated = excluded.updated
                 WHERE ?6 = 0 OR excluded.updated > reading_state.updated"
            ),
            params![user, -audiobook, position, progress, at, only_newer],
        )?;
        if changed > 0 {
            tx.execute(
                "INSERT INTO listen_state (user_id, audiobook_id, started) VALUES (?1, ?2, ?3)
                 ON CONFLICT(user_id, audiobook_id) DO UPDATE SET hidden = 0",
                params![user, audiobook, at],
            )?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    pub fn listen_hide(&self, user: i64, audiobook: BookId, at: i64) -> Result<()> {
        self.conn()?.execute(
            "INSERT INTO listen_state (user_id, audiobook_id, started, hidden) VALUES (?1, ?2, ?3, 1)
             ON CONFLICT(user_id, audiobook_id) DO UPDATE SET hidden = 1",
            params![user, audiobook, at],
        )?;
        Ok(())
    }

    pub fn listen_forget(&self, user: i64, audiobook: BookId) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM reading_state WHERE user_id = ?1 AND book_id = ?2 AND format = 'AUDIO'",
            params![user, -audiobook],
        )?;
        tx.execute(
            "DELETE FROM listen_state WHERE user_id = ?1 AND audiobook_id = ?2",
            params![user, audiobook],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn listen_session(&self, user: i64, id: &str) -> Result<Option<ListenSession>> {
        let conn = self.conn()?;
        Ok(conn
            .query_row(
                &format!("SELECT {SESSION} FROM listen_session WHERE user_id = ?1 AND id = ?2"),
                params![user, id],
                listen_session,
            )
            .optional()?)
    }

    pub fn listen_session_owner(&self, id: &str, since: i64) -> Result<Option<(i64, i64)>> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT user_id, audiobook_id FROM listen_session WHERE id = ?1 AND updated >= ?2",
                params![id, since],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub fn listen_session_taken(&self, user: i64, id: &str) -> Result<bool> {
        Ok(self.conn()?.query_row(
            "SELECT EXISTS (SELECT 1 FROM listen_session WHERE id = ?2 AND user_id <> ?1)",
            params![user, id],
            |r| r.get(0),
        )?)
    }

    pub fn save_listen_session(&self, user: i64, s: &ListenSession) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO listen_session (id, user_id, audiobook_id, client, started, updated, seconds, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               updated = excluded.updated, seconds = excluded.seconds, position = excluded.position
             WHERE listen_session.user_id = excluded.user_id",
            params![s.id, user, s.audiobook, s.client, s.started, s.updated, s.seconds, s.position],
        )?;
        conn.execute(
            "DELETE FROM listen_session WHERE user_id = ?1 AND seconds <= 0 AND updated < ?2",
            params![user, s.updated - 36 * 3_600_000],
        )?;
        Ok(())
    }

    pub fn listen_sessions(
        &self,
        user: i64,
        limit: i64,
        offset: i64,
    ) -> Result<(i64, Vec<ListenSession>)> {
        let conn = self.conn()?;
        let total = conn.query_row(
            "SELECT COUNT(*) FROM listen_session WHERE user_id = ?1 AND seconds > 0",
            [user],
            |r| r.get(0),
        )?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {SESSION} FROM listen_session WHERE user_id = ?1 AND seconds > 0
             ORDER BY updated DESC, id LIMIT ?2 OFFSET ?3"
        ))?;
        let rows = stmt.query_map(params![user, limit, offset], listen_session)?;
        Ok((total, rows.collect::<rusqlite::Result<_>>()?))
    }

    pub fn send_targets(&self, user: i64) -> Result<Vec<SendTarget>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT user_id, target, address, auto_after FROM send_target
             WHERE user_id = ?1 ORDER BY target",
        )?;
        let rows = stmt.query_map([user], send_target)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn send_targets_named(&self, target: &str) -> Result<Vec<SendTarget>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT user_id, target, address, auto_after FROM send_target
             WHERE target = ?1 ORDER BY user_id",
        )?;
        let rows = stmt.query_map([target], send_target)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn send_target(&self, user: i64, target: &str) -> Result<Option<SendTarget>> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT user_id, target, address, auto_after FROM send_target
                 WHERE user_id = ?1 AND target = ?2",
                params![user, target],
                send_target,
            )
            .optional()?)
    }

    pub fn put_send_target(&self, target: &SendTarget) -> Result<()> {
        self.conn()?.execute(
            "INSERT INTO send_target (user_id, target, address, auto_after)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (user_id, target) DO UPDATE SET
               address = excluded.address, auto_after = excluded.auto_after",
            params![
                target.user,
                target.target,
                target.address,
                target.auto_after
            ],
        )?;
        Ok(())
    }

    pub fn remove_send_target(&self, user: i64, target: &str) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        for table in [
            "send_target",
            "send_queue",
            "device_book",
            "device_file",
            "send_seen",
        ] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE user_id = ?1 AND target = ?2"),
                params![user, target],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn add_sessions(&self, user: i64, target: &str, sessions: &[Session]) -> Result<usize> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let added = insert_sessions(&tx, user, target, sessions)?;
        tx.commit()?;
        Ok(added)
    }

    pub fn days_read(&self, user: i64, offset: i64) -> Result<Vec<DayRead>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT day, date(day * 86400, 'unixepoch'), SUM(seconds), SUM(pages), SUM(listened)
             FROM (SELECT (start + ?2) / 86400 AS day, SUM(duration) AS seconds,
                          COUNT(DISTINCT book_id || ':' || page) AS pages, 0 AS listened
                   FROM reading_session WHERE user_id = ?1 GROUP BY day
                   UNION ALL
                   SELECT (started / 1000 + ?2) / 86400 AS day, 0, 0,
                          CAST(round(SUM(seconds)) AS INTEGER)
                   FROM listen_session WHERE user_id = ?1 AND seconds >= 1 GROUP BY day)
             GROUP BY day ORDER BY day",
        )?;
        let rows = stmt.query_map(params![user, offset], |r| {
            Ok(DayRead {
                day: r.get(0)?,
                date: r.get(1)?,
                seconds: r.get(2)?,
                pages: r.get(3)?,
                listened: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn books_heard(&self, user: i64, limit: usize) -> Result<Vec<(BookId, i64)>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT audiobook_id, CAST(round(SUM(seconds)) AS INTEGER) AS total
             FROM listen_session WHERE user_id = ?1 AND seconds >= 1
             GROUP BY audiobook_id ORDER BY total DESC, audiobook_id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![user, limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn books_read(&self, user: i64, limit: usize) -> Result<Vec<(BookId, i64, i64)>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT book_id, SUM(duration) AS seconds, COUNT(DISTINCT page)
             FROM reading_session WHERE user_id = ?1
             GROUP BY book_id ORDER BY seconds DESC, book_id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![user, limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn book_read(&self, user: i64, book: BookId) -> Result<(i64, f64)> {
        Ok(self.conn()?.query_row(
            "SELECT COALESCE(SUM(seconds), 0), COALESCE(SUM(1.0 / total_pages), 0.0)
             FROM (SELECT SUM(duration) AS seconds, total_pages
                   FROM reading_session WHERE user_id = ?1 AND book_id = ?2 AND total_pages > 0
                   GROUP BY total_pages, page)",
            params![user, book],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    pub fn reading_targets(&self, user: i64) -> Result<Vec<String>> {
        let conn = self.conn()?;
        let mut stmt =
            conn.prepare("SELECT DISTINCT target FROM reading_session WHERE user_id = ?1")?;
        let rows = stmt.query_map([user], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn device_read(
        &self,
        user: i64,
        targets: &[String],
        since: i64,
        offset: i64,
    ) -> Result<DeviceRead> {
        let marks = vec!["?"; targets.len()].join(", ");
        let values = [since, offset, user].map(Value::Integer);
        let values = values
            .into_iter()
            .chain(targets.iter().cloned().map(Value::Text));
        Ok(self.conn()?.query_row(
            &format!(
                "SELECT COALESCE(SUM(duration), 0),
                        COUNT(DISTINCT ((start + ?2) / 86400) || ':' || book_id || ':' || page),
                        COALESCE(SUM(CASE WHEN start >= ?1 THEN duration END), 0),
                        date(MAX(start) + ?2, 'unixepoch')
                 FROM reading_session WHERE user_id = ?3 AND target IN ({marks})"
            ),
            params_from_iter(values),
            |r| {
                Ok(DeviceRead {
                    seconds: r.get(0)?,
                    pages: r.get(1)?,
                    recent: r.get(2)?,
                    last: r.get(3)?,
                })
            },
        )?)
    }

    pub fn remove_finished(&self, user: i64, target: &str) -> Result<bool> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT remove_finished FROM send_target WHERE user_id = ?1 AND target = ?2",
                params![user, target],
                |r| r.get::<_, bool>(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    pub fn set_remove_finished(&self, user: i64, target: &str, on: bool) -> Result<()> {
        self.conn()?.execute(
            "INSERT INTO send_target (user_id, target, remove_finished) VALUES (?1, ?2, ?3)
             ON CONFLICT (user_id, target) DO UPDATE SET remove_finished = excluded.remove_finished",
            params![user, target, on],
        )?;
        Ok(())
    }

    pub fn set_inventory(&self, user: i64, target: &str, books: &[BookId]) -> Result<Vec<BookId>> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let there: HashSet<BookId> = books.iter().copied().collect();
        let known: Vec<(BookId, bool)> = {
            let mut stmt = tx.prepare(
                "SELECT book_id, remove FROM device_book
                 WHERE user_id = ?1 AND target = ?2 ORDER BY book_id",
            )?;
            let rows = stmt.query_map(params![user, target], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut remove = Vec::new();
        for (book, asked) in known {
            if there.contains(&book) {
                if asked {
                    remove.push(book);
                }
                continue;
            }
            tx.execute(
                "DELETE FROM device_book WHERE user_id = ?1 AND target = ?2 AND book_id = ?3",
                params![user, target, book],
            )?;
            if asked {
                tx.execute(
                    "DELETE FROM send_queue WHERE user_id = ?1 AND target = ?2 AND book_id = ?3",
                    params![user, target, book],
                )?;
            }
        }
        let unlinked: HashSet<BookId> = {
            let mut stmt = tx.prepare(
                "SELECT book_id FROM device_file
                 WHERE user_id = ?1 AND target = ?2 AND unlinked = 1 AND book_id IS NOT NULL",
            )?;
            let rows = stmt.query_map(params![user, target], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for book in &there {
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO device_book (user_id, target, book_id, seen)
                     VALUES (?1, ?2, ?3, {NOW})"
                ),
                params![user, target, book],
            )?;
            if !unlinked.contains(book) {
                see(&tx, user, target, *book)?;
            }
        }
        tx.commit()?;
        Ok(remove)
    }

    pub fn on_devices(&self, user: i64) -> Result<Vec<(String, BookId, bool)>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT target, book_id, remove FROM device_book
             WHERE user_id = ?1 ORDER BY target, book_id",
        )?;
        let rows = stmt.query_map([user], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn ask_removal(&self, user: i64, target: &str, book: BookId, remove: bool) -> Result<bool> {
        let changed = self.conn()?.execute(
            "UPDATE device_book SET remove = ?4
             WHERE user_id = ?1 AND target = ?2 AND book_id = ?3",
            params![user, target, book, remove],
        )?;
        Ok(changed > 0)
    }

    pub fn report_files(
        &self,
        user: i64,
        target: &str,
        mut files: Vec<OnDeviceFile>,
        more: bool,
        at: i64,
        link: impl FnOnce(&mut [OnDeviceFile], &HashSet<BookId>),
    ) -> Result<Vec<OnDeviceFile>> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let known: HashMap<String, OnDeviceFile> = {
            let mut stmt = tx.prepare(&format!(
                "SELECT {ON_DEVICE_FILE} FROM device_file WHERE user_id = ?1 AND target = ?2"
            ))?;
            let rows = stmt.query_map(params![user, target], on_device_file)?;
            rows.map(|row| row.map(|file| (file.path.clone(), file)))
                .collect::<rusqlite::Result<_>>()?
        };
        let mut removing: HashSet<BookId> = known
            .values()
            .filter(|old| old.remove)
            .filter_map(|old| old.book_id)
            .collect();
        for file in &mut files {
            let Some(old) = known.get(&file.path) else {
                file.unlinked = false;
                file.remove = false;
                continue;
            };
            file.unlinked = old.unlinked;
            if file.unlinked && file.matched {
                file.book_id = None;
                file.matched = false;
            }
            file.remove = old.remove && old.size == file.size && old.modified == file.modified;
            if let Some(book) = old.book_id
                && old.remove
                && !old.matched
                && !file.remove
            {
                keep_on_device(&tx, user, target, book)?;
            }
        }
        {
            let mut stmt = tx.prepare(
                "SELECT book_id FROM device_book
                 WHERE user_id = ?1 AND target = ?2 AND remove = 1",
            )?;
            for book in stmt.query_map(params![user, target], |r| r.get(0))? {
                removing.insert(book?);
            }
        }
        link(&mut files, &removing);
        tx.execute(
            "DELETE FROM device_file WHERE user_id = ?1 AND target = ?2",
            params![user, target],
        )?;
        {
            let mut stmt = tx.prepare(&format!(
                "INSERT INTO device_file (user_id, target, {ON_DEVICE_FILE})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
            ))?;
            for file in &files {
                stmt.execute(params![
                    user,
                    target,
                    file.path,
                    file.size,
                    file.modified,
                    file.title,
                    file.authors,
                    file.book_id,
                    file.matched,
                    file.unlinked,
                    file.remove
                ])?;
            }
        }
        tx.execute(
            "INSERT INTO send_target (user_id, target, files_at, files_more) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (user_id, target) DO UPDATE SET
               files_at = excluded.files_at, files_more = excluded.files_more",
            params![user, target, at, more],
        )?;
        tx.commit()?;
        Ok(files)
    }

    pub fn files_reported(&self, user: i64, target: &str) -> Result<Option<(i64, bool)>> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT files_at, files_more FROM send_target
                 WHERE user_id = ?1 AND target = ?2 AND files_at IS NOT NULL",
                params![user, target],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub fn forget_files(&self, user: i64, target: &str) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM device_file WHERE user_id = ?1 AND target = ?2",
            params![user, target],
        )?;
        tx.execute(
            "UPDATE send_target SET files_at = NULL, files_more = 0
             WHERE user_id = ?1 AND target = ?2",
            params![user, target],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn file_counts(&self, user: i64) -> Result<HashMap<String, (usize, i64)>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT t.target, COUNT(f.path), t.files_at FROM send_target t
             LEFT JOIN device_file f ON f.user_id = t.user_id AND f.target = t.target
             WHERE t.user_id = ?1 AND t.files_at IS NOT NULL
             GROUP BY t.target, t.files_at",
        )?;
        let rows = stmt.query_map([user], |r| {
            Ok((r.get(0)?, (r.get::<_, i64>(1)? as usize, r.get(2)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn device_files(&self, user: i64, target: &str) -> Result<Vec<OnDeviceFile>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {ON_DEVICE_FILE} FROM device_file WHERE user_id = ?1 AND target = ?2
             ORDER BY path"
        ))?;
        let rows = stmt.query_map(params![user, target], on_device_file)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn device_file(&self, user: i64, target: &str, path: &str) -> Result<Option<OnDeviceFile>> {
        Ok(self
            .conn()?
            .query_row(
                &format!(
                    "SELECT {ON_DEVICE_FILE} FROM device_file
                     WHERE user_id = ?1 AND target = ?2 AND path = ?3"
                ),
                params![user, target, path],
                on_device_file,
            )
            .optional()?)
    }

    pub fn ask_file_removal(
        &self,
        user: i64,
        target: &str,
        paths: &[String],
        remove: bool,
    ) -> Result<Option<usize>> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let mut asked = HashSet::new();
        let mut found = Vec::new();
        for path in paths {
            if !asked.insert(path) {
                continue;
            }
            let file = tx
                .query_row(
                    "SELECT f.remove OR COALESCE(b.remove, 0), f.book_id, f.matched
                     FROM device_file f LEFT JOIN device_book b
                       ON b.user_id = f.user_id AND b.target = f.target AND b.book_id = f.book_id
                     WHERE f.user_id = ?1 AND f.target = ?2 AND f.path = ?3",
                    params![user, target, path],
                    |r| {
                        Ok((
                            r.get::<_, bool>(0)?,
                            r.get::<_, Option<BookId>>(1)?,
                            r.get::<_, bool>(2)?,
                        ))
                    },
                )
                .optional()?;
            let Some(file) = file else {
                return Ok(None);
            };
            found.push((path, file));
        }
        let mut changed = 0;
        for (path, (removing, book, matched)) in found {
            changed += usize::from(removing != remove);
            tx.execute(
                "UPDATE device_file SET remove = ?4
                 WHERE user_id = ?1 AND target = ?2 AND path = ?3",
                params![user, target, path, remove],
            )?;
            match book {
                Some(book) if !remove => keep_on_device(&tx, user, target, book)?,
                Some(book) if !matched => {
                    tx.execute(
                        &format!(
                            "INSERT INTO device_book (user_id, target, book_id, seen, remove)
                             VALUES (?1, ?2, ?3, {NOW}, 1)
                             ON CONFLICT (user_id, target, book_id) DO UPDATE SET remove = 1"
                        ),
                        params![user, target, book],
                    )?;
                }
                _ => {}
            }
        }
        tx.commit()?;
        Ok(Some(changed))
    }

    pub fn set_file_unlinked(
        &self,
        user: i64,
        target: &str,
        path: &str,
        unlinked: bool,
    ) -> Result<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE device_file SET unlinked = ?4
             WHERE user_id = ?1 AND target = ?2 AND path = ?3",
            params![user, target, path, unlinked],
        )?;
        if unlinked {
            tx.execute(
                "DELETE FROM send_seen
                 WHERE user_id = ?1 AND target = ?2 AND queued = 0 AND book_id = (
                   SELECT book_id FROM device_file
                   WHERE user_id = ?1 AND target = ?2 AND path = ?3 AND matched = 1)",
                params![user, target, path],
            )?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    pub fn enqueue(&self, user: i64, target: &str, books: &[BookId]) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        for book in books {
            keep_on_device(&tx, user, target, *book)?;
            tx.execute(
                "UPDATE device_file SET remove = 0
                 WHERE user_id = ?1 AND target = ?2 AND book_id = ?3 AND matched = 0",
                params![user, target, book],
            )?;
            see(&tx, user, target, *book)?;
            mark_queued(&tx, user, target, *book)?;
            tx.execute(
                &format!(
                    "INSERT INTO send_queue (user_id, target, book_id, queued)
                     VALUES (?1, ?2, ?3, {NOW})
                     ON CONFLICT (user_id, target, book_id) DO UPDATE SET
                       queued = excluded.queued, delivered = NULL, error = NULL"
                ),
                params![user, target, book],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn enqueue_new(
        &self,
        user: i64,
        target: &str,
        books: &[BookId],
        upto: BookId,
    ) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        for book in books {
            if see(&tx, user, target, *book)? {
                mark_queued(&tx, user, target, *book)?;
                tx.execute(
                    &format!(
                        "INSERT OR IGNORE INTO send_queue (user_id, target, book_id, queued)
                         VALUES (?1, ?2, ?3, {NOW})"
                    ),
                    params![user, target, book],
                )?;
            }
        }
        tx.execute(
            "UPDATE send_target SET auto_after = ?3
             WHERE user_id = ?1 AND target = ?2 AND auto_after < ?3",
            params![user, target, upto],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn send_rules(&self, user: i64) -> Result<HashMap<String, String>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT target, rules FROM send_target WHERE user_id = ?1 AND rules IS NOT NULL",
        )?;
        let rows = stmt.query_map([user], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_send_rules(
        &self,
        user: i64,
        target: &str,
        rules: Option<&str>,
        newest: BookId,
    ) -> Result<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO send_target (user_id, target, rules) VALUES (?1, ?2, ?3)
             ON CONFLICT (user_id, target) DO UPDATE SET rules = excluded.rules",
            params![user, target, rules],
        )?;
        tx.execute(
            "UPDATE send_target SET auto_after = ?3
             WHERE user_id = ?1 AND target = ?2 AND auto_after < ?3",
            params![user, target, newest],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn held_books(&self, user: i64, target: &str, delivered: bool) -> Result<HashSet<BookId>> {
        let there = if delivered {
            "SELECT book_id FROM send_queue
             WHERE user_id = ?1 AND target = ?2 AND delivered IS NOT NULL"
        } else {
            "SELECT book_id FROM device_book WHERE user_id = ?1 AND target = ?2 AND remove = 0"
        };
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT book_id FROM send_queue
             WHERE user_id = ?1 AND target = ?2 AND delivered IS NULL AND error IS NULL
             UNION {there}
             UNION SELECT book_id FROM device_file
             WHERE user_id = ?1 AND target = ?2 AND book_id IS NOT NULL
               AND unlinked = 0 AND remove = 0 AND book_id NOT IN (
                 SELECT book_id FROM device_book
                 WHERE user_id = ?1 AND target = ?2 AND remove = 1)"
        ))?;
        let rows = stmt.query_map(params![user, target], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn seen_books(&self, user: i64, target: &str) -> Result<HashSet<BookId>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT book_id FROM send_seen WHERE user_id = ?1 AND target = ?2
             UNION SELECT book_id FROM device_file
             WHERE user_id = ?1 AND target = ?2 AND book_id IS NOT NULL AND unlinked = 0",
        )?;
        let rows = stmt.query_map(params![user, target], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn send_queue(&self, user: i64) -> Result<Vec<Queued>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT user_id, target, book_id, queued, delivered, error FROM send_queue
             WHERE user_id = ?1 ORDER BY queued DESC, book_id DESC",
        )?;
        let rows = stmt.query_map([user], |r| {
            Ok(Queued {
                user: r.get(0)?,
                target: r.get(1)?,
                book_id: r.get(2)?,
                queued: r.get(3)?,
                delivered: r.get(4)?,
                error: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn send_listed(&self, user: i64, target: &str) -> Result<Vec<BookId>> {
        self.queued_books(user, target, "")
    }

    pub fn send_pending(&self, user: i64, target: &str) -> Result<Vec<BookId>> {
        self.queued_books(user, target, "AND delivered IS NULL AND error IS NULL")
    }

    fn queued_books(&self, user: i64, target: &str, filter: &str) -> Result<Vec<BookId>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT book_id FROM send_queue WHERE user_id = ?1 AND target = ?2 {filter}
             ORDER BY queued, book_id"
        ))?;
        let rows = stmt.query_map(params![user, target], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark_sent(&self, user: i64, target: &str, book: BookId) -> Result<bool> {
        let changed = self.conn()?.execute(
            &format!(
                "UPDATE send_queue SET delivered = {NOW}, error = NULL
                 WHERE user_id = ?1 AND target = ?2 AND book_id = ?3"
            ),
            params![user, target, book],
        )?;
        Ok(changed > 0)
    }

    pub fn mark_failed(&self, user: i64, target: &str, book: BookId, error: &str) -> Result<()> {
        self.conn()?.execute(
            "UPDATE send_queue SET error = ?4
             WHERE user_id = ?1 AND target = ?2 AND book_id = ?3 AND delivered IS NULL",
            params![user, target, book, error],
        )?;
        Ok(())
    }

    pub fn unqueue(&self, user: i64, target: &str, book: BookId) -> Result<()> {
        self.conn()?.execute(
            "DELETE FROM send_queue WHERE user_id = ?1 AND target = ?2 AND book_id = ?3",
            params![user, target, book],
        )?;
        Ok(())
    }

    pub fn reassign(&self, from: i64, to: i64) -> Result<()> {
        if from == to {
            return Ok(());
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        for table in [
            "reading_state",
            "book_status",
            "discover_mark",
            "send_target",
            "send_queue",
            "device_book",
            "device_file",
            "send_seen",
            "reading_session",
            "reading_goal",
            "listen_state",
            "listen_session",
            "annotation_gone",
            "reader",
            "reading_span",
            "word",
        ] {
            tx.execute(
                &format!("UPDATE OR IGNORE {table} SET user_id = ?2 WHERE user_id = ?1"),
                params![from, to],
            )?;
            tx.execute(&format!("DELETE FROM {table} WHERE user_id = ?1"), [from])?;
        }
        tx.execute(
            "UPDATE annotation SET user_id = ?2 WHERE user_id = ?1",
            params![from, to],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(windows)]
pub fn is_network_path(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Prefix};
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let Some(Component::Prefix(prefix)) = full.components().next() else {
        return false;
    };
    match prefix.kind() {
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {
            let mut root: Vec<u16> = prefix.as_os_str().encode_wide().collect();
            root.extend([b'\\' as u16, 0]);
            const DRIVE_REMOTE: u32 = 4;
            unsafe {
                windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr())
                    == DRIVE_REMOTE
            }
        }
        _ => false,
    }
}

#[cfg(not(windows))]
pub fn is_network_path(_path: &Path) -> bool {
    false
}

const BACKUPS_KEPT: usize = 3;

pub fn backup_before_upgrade(conn: &Connection, label: &str, from: i64) -> std::io::Result<()> {
    let Some(db) = conn.path().filter(|p| !p.is_empty()).map(Path::new) else {
        return Ok(());
    };
    let (Some(dir), Some(file)) = (db.parent(), db.file_name().and_then(|n| n.to_str())) else {
        return Ok(());
    };
    let prefix = format!("{file}.backup-{label}");
    let to = dir.join(format!("{prefix}{from}"));
    if !to.exists() {
        let partial = dir.join(format!("{prefix}{from}.part"));
        let _ = std::fs::remove_file(&partial);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        drop(options.open(&partial)?);
        let copied = conn
            .execute("VACUUM INTO ?1", [partial.to_string_lossy()])
            .map_err(std::io::Error::other)
            .and_then(|_| std::fs::rename(&partial, &to));
        if let Err(err) = copied {
            let _ = std::fs::remove_file(&partial);
            return Err(std::io::Error::other(format!(
                "could not back up {} before upgrading it: {err}",
                db.display()
            )));
        }
    }
    let mut kept: Vec<(i64, std::path::PathBuf)> = std::fs::read_dir(dir)?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let version = path
                .file_name()?
                .to_str()?
                .strip_prefix(&prefix)?
                .parse()
                .ok()?;
            Some((version, path))
        })
        .collect();
    kept.sort();
    for (_, old) in kept.iter().rev().skip(BACKUPS_KEPT) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

pub fn set_journal_mode(conn: &Connection, library_dir: &Path) -> rusqlite::Result<()> {
    let wanted = if is_network_path(library_dir) {
        "DELETE"
    } else {
        "WAL"
    };
    let mode: String =
        conn.query_row(&format!("PRAGMA journal_mode = {wanted}"), [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case(wanted) && wanted == "WAL" {
        conn.query_row("PRAGMA journal_mode = DELETE", [], |r| {
            r.get::<_, String>(0)
        })?;
    }
    conn.pragma_update(None, "synchronous", "NORMAL")
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(Error::SchemaVersion(version));
    }
    if version > 0 && version < SCHEMA_VERSION {
        backup_before_upgrade(conn, "reading-v", version)?;
    }
    if version < 1 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE reading_state (
               book_id  INTEGER NOT NULL,
               format   TEXT    NOT NULL,
               position TEXT,
               progress REAL    NOT NULL DEFAULT 0,
               updated  TEXT    NOT NULL,
               PRIMARY KEY (book_id, format)
             );
             CREATE TABLE annotation (
               id       TEXT PRIMARY KEY,
               book_id  INTEGER NOT NULL,
               kind     TEXT NOT NULL,
               position TEXT NOT NULL,
               text     TEXT,
               note     TEXT,
               color    TEXT,
               chapter  TEXT,
               created  TEXT NOT NULL,
               updated  TEXT NOT NULL
             );
             CREATE INDEX annotation_book ON annotation (book_id, created);
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
    }
    if version < 2 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE reading_state_v2 (
               user_id  INTEGER NOT NULL DEFAULT 0,
               book_id  INTEGER NOT NULL,
               format   TEXT    NOT NULL,
               position TEXT,
               progress REAL    NOT NULL DEFAULT 0,
               updated  TEXT    NOT NULL,
               PRIMARY KEY (user_id, book_id, format)
             );
             INSERT INTO reading_state_v2 (user_id, book_id, format, position, progress, updated)
               SELECT 0, book_id, format, position, progress, updated FROM reading_state;
             DROP TABLE reading_state;
             ALTER TABLE reading_state_v2 RENAME TO reading_state;
             CREATE INDEX reading_state_book ON reading_state (book_id);
             ALTER TABLE annotation ADD COLUMN user_id INTEGER NOT NULL DEFAULT 0;
             CREATE INDEX annotation_user_book ON annotation (user_id, book_id, created);
             CREATE TABLE book_status (
               user_id INTEGER NOT NULL,
               book_id INTEGER NOT NULL,
               status  TEXT CHECK (status IN ('want', 'reading', 'read')),
               rating  INTEGER CHECK (rating BETWEEN 0 AND 10),
               updated TEXT NOT NULL,
               PRIMARY KEY (user_id, book_id)
             );
             CREATE INDEX book_status_book ON book_status (book_id);
             PRAGMA user_version = 2;
             COMMIT;",
        )?;
    }
    if version < 3 {
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE book_status ADD COLUMN finished TEXT;
             UPDATE book_status SET finished = substr(updated, 1, 10) WHERE status = 'read';
             CREATE TABLE reading_goal (
               user_id INTEGER NOT NULL,
               kind    TEXT    NOT NULL,
               value   INTEGER NOT NULL,
               since   INTEGER NOT NULL,
               PRIMARY KEY (user_id, kind, since)
             );
             PRAGMA user_version = 3;
             COMMIT;",
        )?;
    }
    if version < 4 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE listen_state (
               user_id      INTEGER NOT NULL,
               audiobook_id INTEGER NOT NULL,
               started      INTEGER NOT NULL,
               hidden       INTEGER NOT NULL DEFAULT 0,
               PRIMARY KEY (user_id, audiobook_id)
             );
             CREATE TABLE listen_session (
               id           TEXT    PRIMARY KEY,
               user_id      INTEGER NOT NULL,
               audiobook_id INTEGER NOT NULL,
               client       TEXT    NOT NULL DEFAULT '',
               started      INTEGER NOT NULL,
               updated      INTEGER NOT NULL,
               seconds      REAL    NOT NULL DEFAULT 0,
               position     REAL    NOT NULL DEFAULT 0
             );
             CREATE INDEX listen_session_user ON listen_session (user_id, updated);
             PRAGMA user_version = 4;
             COMMIT;",
        )?;
    }
    if version < 5 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE reading_state_v5 (
               user_id  INTEGER NOT NULL DEFAULT 0,
               book_id  INTEGER NOT NULL,
               device   TEXT    NOT NULL DEFAULT '',
               format   TEXT    NOT NULL,
               position TEXT,
               progress REAL    NOT NULL DEFAULT 0,
               updated  TEXT    NOT NULL,
               PRIMARY KEY (user_id, book_id, device, format)
             );
             INSERT INTO reading_state_v5 (user_id, book_id, format, position, progress, updated)
               SELECT user_id, book_id, format, position, progress, updated
               FROM reading_state ORDER BY rowid;
             DROP TABLE reading_state;
             ALTER TABLE reading_state_v5 RENAME TO reading_state;
             CREATE INDEX reading_state_book ON reading_state (book_id);
             PRAGMA user_version = 5;
             COMMIT;",
        )?;
    }
    if version < 6 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE revision (n INTEGER NOT NULL);
             ALTER TABLE reading_state ADD COLUMN rev INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE annotation ADD COLUMN rev INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE book_status ADD COLUMN rev INTEGER NOT NULL DEFAULT 0;
             UPDATE reading_state SET rev = rowid;
             UPDATE annotation SET rev = rowid;
             UPDATE book_status SET rev = rowid;
             INSERT INTO revision SELECT COALESCE(MAX(rev), 0) FROM (
               SELECT rev FROM reading_state UNION ALL
               SELECT rev FROM annotation UNION ALL
               SELECT rev FROM book_status);
             CREATE TABLE annotation_gone (
               id      TEXT    PRIMARY KEY,
               user_id INTEGER NOT NULL,
               book_id INTEGER NOT NULL,
               updated TEXT    NOT NULL,
               rev     INTEGER NOT NULL
             );
             CREATE TABLE reader (
               user_id INTEGER NOT NULL,
               id      TEXT    NOT NULL,
               name    TEXT    NOT NULL,
               seen    TEXT    NOT NULL,
               PRIMARY KEY (user_id, id)
             );
             CREATE TABLE reading_span (
               user_id INTEGER NOT NULL,
               id      TEXT    NOT NULL,
               book_id INTEGER NOT NULL,
               PRIMARY KEY (user_id, id)
             );
             CREATE TRIGGER reading_state_added AFTER INSERT ON reading_state BEGIN
               UPDATE revision SET n = n + 1;
               UPDATE reading_state SET rev = (SELECT n FROM revision) WHERE rowid = NEW.rowid;
             END;
             CREATE TRIGGER reading_state_changed
             AFTER UPDATE OF user_id, position, progress, updated ON reading_state BEGIN
               UPDATE revision SET n = n + 1;
               UPDATE reading_state SET rev = (SELECT n FROM revision) WHERE rowid = NEW.rowid;
             END;
             CREATE TRIGGER annotation_added AFTER INSERT ON annotation BEGIN
               UPDATE revision SET n = n + 1;
               UPDATE annotation SET rev = (SELECT n FROM revision) WHERE rowid = NEW.rowid;
               DELETE FROM annotation_gone WHERE id = NEW.id;
             END;
             CREATE TRIGGER annotation_changed
             AFTER UPDATE OF user_id, book_id, kind, position, text, note, color, chapter, updated
             ON annotation BEGIN
               UPDATE revision SET n = n + 1;
               UPDATE annotation SET rev = (SELECT n FROM revision) WHERE rowid = NEW.rowid;
             END;
             CREATE TRIGGER annotation_removed AFTER DELETE ON annotation BEGIN
               UPDATE revision SET n = n + 1;
               INSERT OR REPLACE INTO annotation_gone (id, user_id, book_id, updated, rev)
                 SELECT OLD.id, OLD.user_id, OLD.book_id,
                        strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), n FROM revision;
             END;
             CREATE TRIGGER book_status_added AFTER INSERT ON book_status BEGIN
               UPDATE revision SET n = n + 1;
               UPDATE book_status SET rev = (SELECT n FROM revision) WHERE rowid = NEW.rowid;
             END;
             CREATE TRIGGER book_status_changed
             AFTER UPDATE OF user_id, status, rating, updated ON book_status BEGIN
               UPDATE revision SET n = n + 1;
               UPDATE book_status SET rev = (SELECT n FROM revision) WHERE rowid = NEW.rowid;
             END;
             PRAGMA user_version = 6;
             COMMIT;",
        )?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS discover_mark (
           user_id INTEGER NOT NULL,
           key     TEXT    NOT NULL,
           state   TEXT    NOT NULL CHECK (state IN ('want', 'hidden')),
           item    TEXT    NOT NULL,
           added   TEXT    NOT NULL,
           PRIMARY KEY (user_id, key)
         );
         CREATE TABLE IF NOT EXISTS send_target (
           user_id    INTEGER NOT NULL,
           target     TEXT    NOT NULL,
           address    TEXT,
           auto_after INTEGER,
           PRIMARY KEY (user_id, target)
         );
         CREATE TABLE IF NOT EXISTS send_queue (
           user_id   INTEGER NOT NULL,
           target    TEXT    NOT NULL,
           book_id   INTEGER NOT NULL,
           queued    TEXT    NOT NULL,
           delivered TEXT,
           error     TEXT,
           PRIMARY KEY (user_id, target, book_id)
         );
         CREATE INDEX IF NOT EXISTS send_queue_book ON send_queue (book_id);
         CREATE TABLE IF NOT EXISTS device_book (
           user_id INTEGER NOT NULL,
           target  TEXT    NOT NULL,
           book_id INTEGER NOT NULL,
           seen    TEXT    NOT NULL,
           remove  INTEGER NOT NULL DEFAULT 0,
           PRIMARY KEY (user_id, target, book_id)
         );
         CREATE INDEX IF NOT EXISTS device_book_book ON device_book (book_id);
         CREATE TABLE IF NOT EXISTS device_file (
           user_id  INTEGER NOT NULL,
           target   TEXT    NOT NULL,
           path     TEXT    NOT NULL,
           size     INTEGER NOT NULL,
           modified INTEGER NOT NULL,
           title    TEXT,
           authors  TEXT,
           book_id  INTEGER,
           matched  INTEGER NOT NULL DEFAULT 0,
           unlinked INTEGER NOT NULL DEFAULT 0,
           remove   INTEGER NOT NULL DEFAULT 0,
           PRIMARY KEY (user_id, target, path)
         );
         CREATE INDEX IF NOT EXISTS device_file_book ON device_file (book_id);
         CREATE TABLE IF NOT EXISTS reading_session (
           user_id     INTEGER NOT NULL,
           target      TEXT    NOT NULL,
           book_id     INTEGER NOT NULL,
           page        INTEGER NOT NULL,
           start       INTEGER NOT NULL,
           duration    INTEGER NOT NULL,
           total_pages INTEGER NOT NULL,
           PRIMARY KEY (user_id, target, book_id, page, start)
         );
         CREATE INDEX IF NOT EXISTS reading_session_start ON reading_session (user_id, start);
         CREATE INDEX IF NOT EXISTS reading_session_book ON reading_session (book_id);
         CREATE TABLE IF NOT EXISTS word (
           user_id INTEGER NOT NULL,
           word    TEXT    NOT NULL COLLATE NOCASE,
           book_id INTEGER,
           before  TEXT    NOT NULL,
           after   TEXT    NOT NULL,
           looked  INTEGER NOT NULL,
           streak  INTEGER NOT NULL,
           due     INTEGER NOT NULL,
           updated INTEGER NOT NULL,
           gone    INTEGER NOT NULL,
           rev     INTEGER NOT NULL DEFAULT 0,
           PRIMARY KEY (user_id, word)
         );
         CREATE INDEX IF NOT EXISTS word_book ON word (book_id);
         CREATE TRIGGER IF NOT EXISTS word_added AFTER INSERT ON word BEGIN
           UPDATE revision SET n = n + 1;
           UPDATE word SET rev = (SELECT n FROM revision) WHERE rowid = NEW.rowid;
         END;
         CREATE TRIGGER IF NOT EXISTS word_changed AFTER UPDATE OF user_id, book_id, updated ON word BEGIN
           UPDATE revision SET n = n + 1;
           UPDATE word SET rev = (SELECT n FROM revision) WHERE rowid = NEW.rowid;
         END;",
    )?;
    for (name, kind) in [
        ("remove_finished", "INTEGER NOT NULL DEFAULT 0"),
        ("files_at", "INTEGER"),
        ("files_more", "INTEGER NOT NULL DEFAULT 0"),
        ("rules", "TEXT"),
    ] {
        let has_column = conn
            .prepare("SELECT 1 FROM pragma_table_info('send_target') WHERE name = ?1")?
            .exists([name])?;
        if !has_column {
            conn.execute_batch(&format!("ALTER TABLE send_target ADD COLUMN {name} {kind}"))?;
        }
    }
    let seeded = conn
        .prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'send_seen'")?
        .exists([])?;
    if !seeded {
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS send_seen (
               user_id INTEGER NOT NULL,
               target  TEXT    NOT NULL,
               book_id INTEGER NOT NULL,
               queued  INTEGER NOT NULL DEFAULT 0,
               PRIMARY KEY (user_id, target, book_id)
             );
             CREATE INDEX IF NOT EXISTS send_seen_book ON send_seen (book_id);
             INSERT OR IGNORE INTO send_seen SELECT user_id, target, book_id, 1 FROM send_queue;
             INSERT OR IGNORE INTO send_seen SELECT user_id, target, book_id, 0 FROM device_book;
             COMMIT;",
        )?;
    }
    Ok(())
}

fn insert_sessions(
    conn: &Connection,
    user: i64,
    target: &str,
    sessions: &[Session],
) -> Result<usize> {
    let mut added = 0;
    for s in sessions {
        added += conn.execute(
            "INSERT INTO reading_session
               (user_id, target, book_id, page, start, duration, total_pages)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (user_id, target, book_id, page, start) DO UPDATE SET
               duration = excluded.duration
             WHERE excluded.duration > reading_session.duration",
            params![
                user,
                target,
                s.book_id,
                s.page,
                s.start,
                s.duration,
                s.total_pages
            ],
        )?;
    }
    Ok(added)
}

fn see(conn: &Connection, user: i64, target: &str, book: BookId) -> Result<bool> {
    let fresh = conn.execute(
        "INSERT OR IGNORE INTO send_seen (user_id, target, book_id) VALUES (?1, ?2, ?3)",
        params![user, target, book],
    )?;
    Ok(fresh > 0)
}

fn mark_queued(conn: &Connection, user: i64, target: &str, book: BookId) -> Result<()> {
    conn.execute(
        "UPDATE send_seen SET queued = 1
         WHERE user_id = ?1 AND target = ?2 AND book_id = ?3",
        params![user, target, book],
    )?;
    Ok(())
}

fn keep_on_device(conn: &Connection, user: i64, target: &str, book: BookId) -> Result<()> {
    conn.execute(
        "UPDATE device_book SET remove = 0
         WHERE user_id = ?1 AND target = ?2 AND book_id = ?3",
        params![user, target, book],
    )?;
    Ok(())
}

fn kind_to_str(kind: AnnotationKind) -> &'static str {
    match kind {
        AnnotationKind::Highlight => "highlight",
        AnnotationKind::Bookmark => "bookmark",
    }
}

fn status_from_row(r: &Row) -> rusqlite::Result<BookStatus> {
    let status: Option<String> = r.get(0)?;
    Ok(BookStatus {
        status: status.as_deref().and_then(ReadStatus::parse),
        rating: r.get(1)?,
    })
}

fn annotation_from_row(r: &Row) -> rusqlite::Result<Annotation> {
    let kind: String = r.get(2)?;
    Ok(Annotation {
        id: r.get(0)?,
        book_id: r.get(1)?,
        kind: if kind == "bookmark" {
            AnnotationKind::Bookmark
        } else {
            AnnotationKind::Highlight
        },
        position: r.get(3)?,
        text: r.get(4)?,
        note: r.get(5)?,
        color: r.get(6)?,
        chapter: r.get(7)?,
        created: r.get(8)?,
        updated: r.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempdir::Dir, ReadingStore) {
        let dir = tempdir::Dir::new();
        let store = ReadingStore::open(dir.path()).unwrap();
        (dir, store)
    }

    fn without_revisions(store: &ReadingStore) {
        store
            .conn()
            .unwrap()
            .execute_batch(
                "DROP TABLE word;
                 DROP TRIGGER reading_state_added;
                 DROP TRIGGER reading_state_changed;
                 DROP TRIGGER annotation_added;
                 DROP TRIGGER annotation_changed;
                 DROP TRIGGER annotation_removed;
                 DROP TRIGGER book_status_added;
                 DROP TRIGGER book_status_changed;
                 ALTER TABLE reading_state DROP COLUMN rev;
                 ALTER TABLE annotation DROP COLUMN rev;
                 ALTER TABLE book_status DROP COLUMN rev;
                 DROP TABLE revision;
                 DROP TABLE annotation_gone;
                 DROP TABLE reader;
                 DROP TABLE reading_span;
                 PRAGMA user_version = 5;",
            )
            .unwrap();
    }

    fn on_device(progress: f64, position: &str, age: i64) -> DeviceState<'_> {
        DeviceState {
            book: 7,
            progress,
            position: Some(position),
            age,
            ..DeviceState::default()
        }
    }

    #[test]
    fn a_device_position_is_kept_next_to_the_one_the_reader_opens() {
        let (_dir, store) = store();
        let first = DeviceState {
            cfi: Some("epubcfi(/6/4!/4)"),
            ..on_device(0.4, "/body/p[3]", 0)
        };
        let at = store.set_device_state(1, "device:1", &first).unwrap();
        let state = store.state(1, 7).unwrap().unwrap();
        assert_eq!(state.format, "EPUB");
        assert_eq!(state.position.as_deref(), Some("epubcfi(/6/4!/4)"));
        assert_eq!(state.progress, 0.4);
        assert_eq!(state.updated, at);
        assert_eq!(
            store.device_position(1, 7, &at).unwrap().as_deref(),
            Some("/body/p[3]")
        );
        assert_eq!(store.progress(1).unwrap()[&7], 0.4);

        let later = store
            .set_device_state(1, "device:1", &on_device(0.5, "12", 0))
            .unwrap();
        let state = store.state(1, 7).unwrap().unwrap();
        assert!(later >= at);
        assert_eq!((state.format.as_str(), state.progress), ("KOREADER", 0.5));
        assert_eq!(
            store.device_position(1, 7, &later).unwrap().as_deref(),
            Some("12")
        );

        assert_eq!(store.state(2, 7).unwrap(), None);
        assert_eq!(store.device_position(2, 7, &later).unwrap(), None);
        store
            .set_device_state(2, "device:2", &on_device(0.9, "/x", 0))
            .unwrap();
        assert_eq!(store.state(1, 7).unwrap().unwrap().progress, 0.5);
        assert_eq!(store.state(2, 7).unwrap().unwrap().progress, 0.9);
    }

    #[test]
    fn a_late_report_of_older_reading_does_not_replace_newer_reading() {
        let (_dir, store) = store();
        let current = || {
            let state = store.state(1, 7).unwrap().unwrap();
            assert_eq!(store.progress(1).unwrap()[&7], state.progress);
            (state.progress, state.position.unwrap())
        };
        store
            .set_device_state(1, "device:1", &on_device(0.2, "/a", 7200))
            .unwrap();
        assert_eq!(current(), (0.2, "/a".into()));
        let web = ReadingState {
            position: Some("epubcfi(/6/8)".into()),
            ..state(7, "EPUB", 0.6, "")
        };
        store.set_state(1, &web).unwrap();

        let late = DeviceState {
            cfi: Some("epubcfi(/6/6)"),
            ..on_device(0.4, "/b", 3600)
        };
        let updated = store.set_device_state(1, "device:1", &late).unwrap();
        assert_eq!(current(), (0.6, "epubcfi(/6/8)".into()));
        assert_eq!(
            store.device_position(1, 7, &updated).unwrap().as_deref(),
            Some("/b")
        );

        store
            .set_device_state(1, "device:2", &on_device(0.9, "/c", 1800))
            .unwrap();
        assert_eq!(current(), (0.6, "epubcfi(/6/8)".into()));

        std::thread::sleep(std::time::Duration::from_millis(5));
        store
            .set_device_state(1, "device:1", &on_device(0.3, "/d", 0))
            .unwrap();
        assert_eq!(current(), (0.3, "/d".into()));
        store
            .set_device_state(1, "device:1", &on_device(0.35, "/e", 60))
            .unwrap();
        assert_eq!(current(), (0.6, "epubcfi(/6/8)".into()));
    }

    #[test]
    fn an_impossible_reading_time_is_bounded() {
        let (_dir, store) = store();
        for (progress, age) in [(0.1, i64::MAX), (0.2, i64::MIN), (0.3, -60)] {
            let updated = store
                .set_device_state(1, "device:1", &on_device(progress, "/a", age))
                .unwrap();
            let state = store.state(1, 7).unwrap().unwrap();
            assert_eq!((state.progress, &state.updated), (progress, &updated));
            assert!(updated.starts_with("20"), "{updated}");
        }
    }

    const DAY: i64 = 1_790_000_000_000;

    fn read_at(device: &str, progress: f64, at: i64) -> ReadAt {
        ReadAt {
            book: 7,
            device: device.into(),
            format: "EPUB".into(),
            position: Some("epubcfi(/6/4)".into()),
            progress,
            at,
        }
    }

    #[test]
    fn every_change_is_told_once() {
        let (_dir, s) = store();
        assert_eq!(s.changes(1, 0).unwrap(), Changes::default());

        assert!(s.set_read_at(1, &read_at("phone", 0.5, DAY + 5)).unwrap());
        assert!(!s.set_read_at(1, &read_at("phone", 0.4, DAY)).unwrap());
        s.save_annotation(1, &annotation("a", 7, "2026-01-01T00:00:00.000Z"))
            .unwrap();
        s.save_annotation(2, &annotation("b", 7, "2026-01-01T00:00:00.000Z"))
            .unwrap();
        s.set_book_status(1, 7, Some(ReadStatus::Reading), Some(6))
            .unwrap();
        let first = s.changes(1, 0).unwrap();
        assert_eq!(first.positions, [read_at("phone", 0.5, DAY + 5)]);
        assert_eq!(first.notes.len(), 1);
        assert_eq!(
            first.notes[0].note.as_ref().unwrap().text.as_deref(),
            Some("hello")
        );
        assert_eq!(first.statuses[0].status, Some(ReadStatus::Reading));
        assert_eq!(first.statuses[0].rating, Some(6));
        assert!(!first.more);

        let same = s.changes(1, first.cursor).unwrap();
        assert_eq!(
            (same.positions.len(), same.notes.len(), same.statuses.len()),
            (0, 0, 0)
        );
        assert_eq!(same.cursor, first.cursor);

        s.set_device_state(
            1,
            "device:1",
            &DeviceState {
                cfi: Some("epubcfi(/6/8)"),
                ..on_device(0.6, "/a", 0)
            },
        )
        .unwrap();
        s.delete_annotation(1, "a").unwrap();
        s.set_book_status(1, 7, None, None).unwrap();
        let next = s.changes(1, first.cursor).unwrap();
        assert_eq!(next.positions.len(), 1);
        assert_eq!(next.positions[0].device, "device:1");
        assert_eq!(next.positions[0].position.as_deref(), Some("epubcfi(/6/8)"));
        assert_eq!(
            (next.notes[0].id.as_str(), &next.notes[0].note),
            ("a", &None)
        );
        assert_eq!(
            (next.statuses[0].status, next.statuses[0].rating),
            (None, None)
        );
        assert!(s.statuses(1).unwrap().is_empty());
        assert_eq!(s.changes(1, next.cursor + 50).unwrap().notes.len(), 1);

        let devices: Vec<_> = s
            .read_at(1, 7)
            .unwrap()
            .into_iter()
            .map(|r| r.device)
            .collect();
        assert_eq!(devices, ["device:1", "phone"]);
        s.delete_book(7).unwrap();
        assert!(s.changes(1, 0).unwrap().notes.is_empty());
    }

    #[test]
    fn the_newest_change_to_a_word_wins() {
        let (_dir, s) = store();
        let word = |text: &str, at: i64| Word {
            word: text.into(),
            book: Some(7),
            before: "you".into(),
            after: "beast".into(),
            looked: at,
            streak: 0,
            due: at,
            updated: at,
            gone: false,
        };
        let learned = Word {
            streak: 1,
            due: DAY + 90,
            updated: DAY + 9,
            ..word("chimerical", DAY)
        };
        assert!(s.sync_word(1, &word("Chimerical", DAY)).unwrap());
        assert!(s.sync_word(1, &learned).unwrap());
        assert!(!s.sync_word(1, &word("chimerical", DAY + 5)).unwrap());
        assert!(s.sync_word(2, &word("tiffin", DAY)).unwrap());
        let first = s.changes(1, 0).unwrap();
        assert_eq!(first.words, [learned.clone()]);
        assert!(s.changes(1, first.cursor).unwrap().words.is_empty());

        s.delete_book(7).unwrap();
        let next = s.changes(1, first.cursor).unwrap();
        assert_eq!(
            next.words,
            [Word {
                book: None,
                ..learned
            }]
        );
        let gone = Word {
            gone: true,
            ..word("chimerical", DAY + 10)
        };
        assert!(s.sync_word(1, &gone).unwrap());
        assert!(s.changes(1, next.cursor).unwrap().words[0].gone);
        s.reassign(2, 3).unwrap();
        assert_eq!(s.changes(3, 0).unwrap().words[0].word, "tiffin");
        s.forget_user(3).unwrap();
        assert!(s.changes(3, 0).unwrap().words.is_empty());
    }

    #[test]
    fn many_changes_arrive_in_parts() {
        let (_dir, s) = store();
        for n in 0..501 {
            s.sync_annotation(1, &annotation(&format!("n{n}"), 7, ""), DAY + n)
                .unwrap();
        }
        s.set_read_at(1, &read_at("phone", 0.5, DAY)).unwrap();
        let (mut cursor, mut seen, mut rounds, mut positions) = (0, Vec::new(), 0, 0);
        loop {
            let part = s.changes(1, cursor).unwrap();
            cursor = part.cursor;
            rounds += 1;
            positions += part.positions.len();
            seen.extend(part.notes.into_iter().map(|n| n.id));
            if !part.more {
                break;
            }
        }
        assert_eq!((rounds, seen.len(), positions), (3, 501, 1));
        assert_eq!((seen[0].as_str(), seen[500].as_str()), ("n0", "n500"));
    }

    #[test]
    fn a_device_hears_of_the_highlights_in_its_books() {
        let (_dir, s) = store();
        let mark = Annotation {
            kind: AnnotationKind::Bookmark,
            ..annotation("mark", 7, "")
        };
        s.sync_annotation(1, &mark, DAY).unwrap();
        for n in 0..250 {
            let created = "2026-01-01T00:00:10.000Z";
            s.sync_annotation(
                1,
                &annotation(&format!("n{n}"), 7 + n % 2, created),
                DAY + n,
            )
            .unwrap();
        }
        s.sync_annotation(2, &annotation("theirs", 7, ""), DAY)
            .unwrap();
        s.sync_deletion(1, "n0", DAY + 300).unwrap();
        let ask = |books: &[(BookId, i64)]| {
            s.highlights_since(1, &books.iter().copied().collect())
                .unwrap()
        };

        let one = ask(&[(7, 0)]);
        assert_eq!((one.notes.len(), one.more), (125, false));
        assert_eq!(
            (one.notes[0].id.as_str(), one.notes[0].created),
            ("n2", 1_767_225_610)
        );
        let gone = one.notes.last().unwrap();
        assert_eq!(
            (gone.id.as_str(), gone.note.is_none(), gone.at),
            ("n0", true, DAY + 300)
        );
        assert!(ask(&[(7, one.cursor)]).notes.is_empty());
        assert!(ask(&[]).notes.is_empty());
        assert_eq!(ask(&[(7, one.cursor), (8, 0)]).notes.len(), 125);
        assert_eq!(ask(&[(7, one.cursor + 1)]).notes.len(), 125);

        let first = ask(&[(7, 0), (8, 0)]);
        assert_eq!((first.notes.len(), first.more), (200, true));
        let rest = ask(&[(7, first.cursor), (8, first.cursor)]);
        assert_eq!(
            (rest.notes.len(), rest.more, rest.cursor),
            (50, false, one.cursor)
        );
    }

    #[test]
    fn the_newest_change_of_a_note_or_status_wins() {
        let (_dir, s) = store();
        let note = |text: &str| Annotation {
            note: Some(text.into()),
            ..annotation("a", 7, "")
        };
        let kept = || {
            s.annotations(1, 7)
                .unwrap()
                .first()
                .and_then(|a| a.note.clone())
        };
        assert!(s.sync_annotation(1, &note("one"), DAY).unwrap());
        assert!(!s.sync_annotation(1, &note("again"), DAY).unwrap());
        assert!(!s.sync_deletion(1, "a", DAY - 1).unwrap());
        assert!(!s.sync_deletion(2, "a", DAY + 1).unwrap());
        assert_eq!(kept().as_deref(), Some("one"));
        assert!(s.sync_deletion(1, "a", DAY + 10).unwrap());
        assert!(!s.sync_annotation(1, &note("late"), DAY + 9).unwrap());
        assert!(!s.sync_annotation(2, &note("theirs"), DAY + 20).unwrap());
        assert_eq!(kept(), None);
        assert_eq!(s.changes(1, 0).unwrap().notes[0].at, DAY + 10);
        let stale = (note("from the Kindle"), DAY / 1000, DAY / 1000);
        assert_eq!(s.import_annotations(1, &[stale]).unwrap(), 0);
        assert!(s.sync_annotation(1, &note("back"), DAY + 11).unwrap());
        assert_eq!(kept().as_deref(), Some("back"));
        assert_eq!(s.changes(1, 0).unwrap().notes.len(), 1);

        assert!(
            s.sync_status(1, 7, Some(ReadStatus::Read), Some(4), DAY)
                .unwrap()
        );
        assert!(
            !s.sync_status(1, 7, Some(ReadStatus::Reading), Some(2), DAY - 1)
                .unwrap()
        );
        assert_eq!(s.book_status(1, 7).unwrap().status, Some(ReadStatus::Read));
        assert_eq!(s.book_status(1, 7).unwrap().rating, Some(4));
        assert_eq!(s.finished(1).unwrap(), [(7, "2026-09-21".to_string())]);
        s.set_book_status(1, 7, Some(ReadStatus::Read), Some(8))
            .unwrap();
        let later = s.changes(1, 0).unwrap().statuses[0].at + 1;
        assert!(s.sync_status(1, 7, None, None, later).unwrap());
        assert_eq!(
            s.book_status(1, 7).unwrap(),
            BookStatus {
                status: None,
                rating: Some(8)
            }
        );
        assert!(
            s.sync_status(1, 7, Some(ReadStatus::Want), Some(0), later + 1)
                .unwrap()
        );
        assert!(
            s.sync_status(1, 8, Some(ReadStatus::Want), Some(0), later)
                .unwrap()
        );
        for book in [7, 8] {
            assert_eq!(
                s.book_status(1, book).unwrap(),
                BookStatus {
                    status: Some(ReadStatus::Want),
                    rating: None
                }
            );
        }
    }

    #[test]
    fn a_span_counts_once() {
        let (_dir, s) = store();
        let page = |page, total_pages| Session {
            book_id: 7,
            page,
            start: 1000 + page,
            duration: 60,
            total_pages,
        };
        assert_eq!(s.total_pages(1, 7).unwrap(), None);
        assert!(
            s.add_span(1, "reader:x", "one", &[page(1, 40), page(2, 40)])
                .unwrap()
        );
        assert!(
            !s.add_span(1, "reader:x", "one", &[page(3, 50), page(4, 50)])
                .unwrap()
        );
        assert!(!s.add_span(1, "reader:x", "none", &[]).unwrap());
        assert_eq!(s.books_read(1, 5).unwrap(), [(7, 120, 2)]);
        assert_eq!(s.total_pages(1, 7).unwrap(), Some(40));
        assert_eq!(s.book_read(1, 7).unwrap(), (120, 0.05));
        assert_eq!(s.book_read(2, 7).unwrap(), (0, 0.0));
        s.add_sessions(1, "device:1", &[page(-900, 300)]).unwrap();
        assert_eq!(s.total_pages(1, 7).unwrap(), Some(300));
        s.name_reader(1, "x", "Phone").unwrap();
        s.name_reader(1, "x", "New phone").unwrap();
        assert_eq!(s.reader_names(1).unwrap()["x"], "New phone");
        s.forget_user(1).unwrap();
        assert!(s.reader_names(1).unwrap().is_empty());
        assert!(s.add_span(1, "reader:x", "one", &[page(1, 40)]).unwrap());
    }

    #[test]
    fn a_version_five_database_tells_all_it_has() {
        let dir = tempdir::Dir::new();
        {
            let s = ReadingStore::open(dir.path()).unwrap();
            s.set_read_at(1, &read_at("", 0.5, DAY)).unwrap();
            s.save_annotation(1, &annotation("a", 7, "2026-01-01T00:00:00.000Z"))
                .unwrap();
            s.set_book_status(1, 7, Some(ReadStatus::Reading), None)
                .unwrap();
            without_revisions(&s);
        }
        let s = ReadingStore::open(dir.path()).unwrap();
        let all = s.changes(1, 0).unwrap();
        assert_eq!(all.positions, [read_at("", 0.5, DAY)]);
        assert_eq!((all.notes.len(), all.statuses.len()), (1, 1));
        s.delete_annotation(1, "a").unwrap();
        assert!(s.changes(1, all.cursor).unwrap().notes[0].note.is_none());
    }

    #[test]
    fn a_version_four_database_keeps_its_positions() {
        let dir = tempdir::Dir::new();
        {
            let s = ReadingStore::open(dir.path()).unwrap();
            without_revisions(&s);
            s.conn()
                .unwrap()
                .execute_batch(
                    "DROP TABLE reading_state;
                     CREATE TABLE reading_state (
                       user_id  INTEGER NOT NULL DEFAULT 0,
                       book_id  INTEGER NOT NULL,
                       format   TEXT    NOT NULL,
                       position TEXT,
                       progress REAL    NOT NULL DEFAULT 0,
                       updated  TEXT    NOT NULL,
                       PRIMARY KEY (user_id, book_id, format)
                     );
                     CREATE INDEX reading_state_book ON reading_state (book_id);
                     INSERT INTO reading_state VALUES
                       (1, 7, 'KOREADER', '/a', 0.4, '2026-01-02T00:00:00.000Z'),
                       (1, 7, 'EPUB', 'epubcfi(/6/4)', 0.8, '2026-01-01T00:00:00.000Z'),
                       (1, -9, 'AUDIO', '60000', 0.5, '2026-01-01T00:00:00.000Z');
                     PRAGMA user_version = 4;",
                )
                .unwrap();
        }
        let s = ReadingStore::open(dir.path()).unwrap();
        let latest = s.state(1, 7).unwrap().unwrap();
        assert_eq!((latest.progress, latest.format.as_str()), (0.4, "KOREADER"));
        let kept = s.device_position(1, 7, &latest.updated).unwrap();
        assert_eq!(kept.as_deref(), Some("/a"));
        assert_eq!(s.listening(1).unwrap()[0].position_ms, 60_000.0);
        assert!(
            s.listen(1, 9, 90_000.0, 0.75, 1_800_000_000_000, true)
                .unwrap()
        );
        assert_eq!(s.listening(1).unwrap().len(), 1);
        s.set_device_state(1, "device:1", &on_device(0.5, "/b", 0))
            .unwrap();
        assert_eq!(s.state(1, 7).unwrap().unwrap().progress, 0.5);
        assert!(dir.path().join("shelfmark.db.backup-reading-v4").is_file());
    }

    #[test]
    fn an_inventory_is_kept_per_user_and_device_and_carries_removals() {
        let (_dir, store) = store();
        store.enqueue(1, "device:1", &[5, 6]).unwrap();
        store.mark_sent(1, "device:1", 5).unwrap();
        store.mark_sent(1, "device:1", 6).unwrap();
        assert!(
            store
                .set_inventory(1, "device:1", &[5, 6])
                .unwrap()
                .is_empty()
        );
        assert!(store.set_inventory(2, "device:2", &[5]).unwrap().is_empty());
        assert!(!store.ask_removal(2, "device:1", 5, true).unwrap());
        assert!(!store.ask_removal(1, "device:1", 9, true).unwrap());
        assert!(store.ask_removal(1, "device:1", 5, true).unwrap());
        assert_eq!(
            store.on_devices(1).unwrap(),
            [
                ("device:1".to_string(), 5, true),
                ("device:1".to_string(), 6, false)
            ]
        );
        assert_eq!(
            store.on_devices(2).unwrap(),
            [("device:2".to_string(), 5, false)]
        );

        assert_eq!(store.set_inventory(1, "device:1", &[5, 6]).unwrap(), [5]);
        assert!(store.set_inventory(1, "device:1", &[]).unwrap().is_empty());
        assert!(store.on_devices(1).unwrap().is_empty());
        assert_eq!(store.send_listed(1, "device:1").unwrap(), [6]);
        assert_eq!(store.on_devices(2).unwrap().len(), 1);

        store.set_inventory(1, "device:1", &[6]).unwrap();
        store.ask_removal(1, "device:1", 6, true).unwrap();
        store.enqueue(1, "device:1", &[6]).unwrap();
        assert!(store.set_inventory(1, "device:1", &[6]).unwrap().is_empty());

        assert!(!store.remove_finished(1, "device:1").unwrap());
        store.set_remove_finished(1, "device:1", true).unwrap();
        assert!(store.remove_finished(1, "device:1").unwrap());
        assert!(!store.remove_finished(2, "device:2").unwrap());
        store
            .put_send_target(&SendTarget {
                user: 1,
                target: "device:1".into(),
                address: None,
                auto_after: Some(3),
            })
            .unwrap();
        assert!(store.remove_finished(1, "device:1").unwrap());

        store.delete_book(6).unwrap();
        assert!(store.on_devices(1).unwrap().is_empty());
        store.forget_user(2).unwrap();
        assert!(store.on_devices(2).unwrap().is_empty());
        store.set_inventory(1, "device:1", &[8]).unwrap();
        store.reassign(1, 3).unwrap();
        assert_eq!(store.on_devices(3).unwrap().len(), 1);
        assert!(store.remove_finished(3, "device:1").unwrap());
        store.remove_send_target(3, "device:1").unwrap();
        assert!(store.on_devices(3).unwrap().is_empty());
    }

    fn listed(path: &str, size: i64, book: Option<BookId>) -> OnDeviceFile {
        OnDeviceFile {
            path: path.into(),
            size,
            modified: 100,
            book_id: book,
            ..Default::default()
        }
    }

    fn report(
        s: &ReadingStore,
        user: i64,
        target: &str,
        files: Vec<OnDeviceFile>,
    ) -> Vec<OnDeviceFile> {
        s.report_files(user, target, files, false, 1_000, |_, _| {})
            .unwrap()
    }

    fn paths(files: &[OnDeviceFile]) -> Vec<&str> {
        files.iter().map(|f| f.path.as_str()).collect()
    }

    #[test]
    fn a_new_report_replaces_the_list_and_keeps_the_flags_of_paths_still_there() {
        let (_dir, s) = store();
        assert_eq!(s.files_reported(1, "device:1").unwrap(), None);
        let first = vec![
            listed("a.epub", 1, None),
            listed("b.epub", 2, Some(7)),
            listed("c.epub", 3, None),
            listed("d.epub", 4, None),
        ];
        report(&s, 1, "device:1", first.clone());
        assert_eq!(
            s.files_reported(1, "device:1").unwrap(),
            Some((1_000, false))
        );
        let all: Vec<String> = first.iter().map(|f| f.path.clone()).collect();
        assert_eq!(
            s.ask_file_removal(1, "device:1", &all, true).unwrap(),
            Some(4)
        );
        assert_eq!(
            s.ask_file_removal(1, "device:1", &all, true).unwrap(),
            Some(0)
        );
        assert!(s.set_file_unlinked(1, "device:1", "b.epub", true).unwrap());
        assert!(!s.set_file_unlinked(1, "device:1", "x.epub", true).unwrap());

        let mut touched = listed("c.epub", 3, None);
        touched.modified = 101;
        let seen = s
            .report_files(
                1,
                "device:1",
                vec![
                    listed("a.epub", 1, None),
                    listed("b.epub", 20, Some(7)),
                    touched,
                ],
                true,
                2_000,
                |files, _| {
                    assert!(files[0].remove && !files[0].unlinked);
                    assert!(!files[1].remove && files[1].unlinked);
                    assert!(!files[2].remove);
                },
            )
            .unwrap();
        assert_eq!(seen, s.device_files(1, "device:1").unwrap());
        assert_eq!(paths(&seen), ["a.epub", "b.epub", "c.epub"]);
        assert_eq!(
            seen.iter()
                .map(|f| (f.remove, f.unlinked))
                .collect::<Vec<_>>(),
            [(true, false), (false, true), (false, false)]
        );
        assert_eq!(
            s.files_reported(1, "device:1").unwrap(),
            Some((2_000, true))
        );
        assert_eq!(s.file_counts(1).unwrap()["device:1"], (3, 2_000));

        let back = report(&s, 1, "device:1", vec![listed("d.epub", 4, None)]);
        assert!(!back[0].remove);
        report(&s, 1, "device:1", Vec::new());
        assert_eq!(s.file_counts(1).unwrap()["device:1"], (0, 1_000));
        assert!(s.device_files(1, "device:1").unwrap().is_empty());
    }

    #[test]
    fn a_removal_is_asked_for_known_paths_only_and_can_be_taken_back() {
        let (_dir, s) = store();
        report(
            &s,
            1,
            "device:1",
            vec![listed("a.epub", 1, None), listed("b.epub", 2, None)],
        );
        let ask = |paths: &[&str], remove: bool| {
            let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
            s.ask_file_removal(1, "device:1", &paths, remove).unwrap()
        };
        assert_eq!(ask(&["a.epub", "nothing.epub"], true), None);
        assert!(
            s.device_files(1, "device:1")
                .unwrap()
                .iter()
                .all(|f| !f.remove)
        );
        assert_eq!(ask(&["a.epub", "a.epub"], true), Some(1));
        assert!(
            s.device_file(1, "device:1", "a.epub")
                .unwrap()
                .unwrap()
                .remove
        );
        assert_eq!(ask(&["a.epub", "b.epub"], false), Some(1));
        assert_eq!(ask(&[], true), Some(0));
    }

    #[test]
    fn device_files_stay_with_their_user_and_target_and_follow_purges() {
        let (_dir, s) = store();
        let mut linked = listed("a.epub", 1, Some(5));
        linked.matched = true;
        report(&s, 1, "device:1", vec![linked.clone()]);
        report(&s, 1, "device:2", vec![listed("two.epub", 1, None)]);
        report(&s, 2, "device:1", vec![linked]);
        let none = vec!["a.epub".to_string()];
        assert_eq!(
            s.ask_file_removal(2, "device:2", &none, true).unwrap(),
            None
        );
        assert_eq!(
            s.ask_file_removal(1, "device:1", &none, true).unwrap(),
            Some(1)
        );
        assert!(
            !s.device_file(2, "device:1", "a.epub")
                .unwrap()
                .unwrap()
                .remove
        );
        assert_eq!(s.device_file(2, "device:2", "a.epub").unwrap(), None);
        assert!(!s.set_file_unlinked(2, "device:2", "a.epub", true).unwrap());

        s.delete_book(5).unwrap();
        for user in [1, 2] {
            let file = s.device_file(user, "device:1", "a.epub").unwrap().unwrap();
            assert_eq!((file.book_id, file.matched), (None, false));
        }
        assert!(
            s.device_file(1, "device:1", "a.epub")
                .unwrap()
                .unwrap()
                .remove
        );

        s.remove_send_target(1, "device:2").unwrap();
        assert!(s.device_files(1, "device:2").unwrap().is_empty());
        assert_eq!(s.files_reported(1, "device:2").unwrap(), None);
        s.reassign(1, 3).unwrap();
        assert!(s.device_files(1, "device:1").unwrap().is_empty());
        assert_eq!(s.device_files(3, "device:1").unwrap().len(), 1);
        assert_eq!(
            s.files_reported(3, "device:1").unwrap(),
            Some((1_000, false))
        );
        s.forget_user(2).unwrap();
        assert!(s.device_files(2, "device:1").unwrap().is_empty());
        assert!(s.file_counts(2).unwrap().is_empty());
        assert_eq!(s.device_files(3, "device:1").unwrap().len(), 1);
    }

    #[test]
    fn what_was_sent_before_is_remembered_once_the_table_appears() {
        let dir = tempdir::Dir::new();
        {
            let s = ReadingStore::open(dir.path()).unwrap();
            s.enqueue(1, "email", &[1]).unwrap();
            s.set_inventory(1, "device:2", &[3]).unwrap();
            s.enqueue(2, "email", &[4]).unwrap();
            s.conn()
                .unwrap()
                .execute_batch("DROP TABLE send_seen;")
                .unwrap();
        }
        let s = ReadingStore::open(dir.path()).unwrap();
        assert_eq!(s.seen_books(1, "email").unwrap(), HashSet::from([1]));
        assert_eq!(s.seen_books(1, "device:2").unwrap(), HashSet::from([3]));
        assert_eq!(s.seen_books(2, "email").unwrap(), HashSet::from([4]));
        s.unqueue(1, "email", 1).unwrap();
        drop(s);
        let s = ReadingStore::open(dir.path()).unwrap();
        assert_eq!(s.seen_books(1, "email").unwrap(), HashSet::from([1]));
    }

    #[test]
    fn a_book_is_queued_automatically_only_once_and_forgotten_with_its_owner() {
        let (_dir, store) = store();
        store.enqueue_new(1, "email", &[11, 12], 12).unwrap();
        store.unqueue(1, "email", 11).unwrap();
        store.enqueue_new(1, "email", &[11, 13], 13).unwrap();
        let waiting = |user, target: &str| {
            let mut books = store.send_pending(user, target).unwrap();
            books.sort_unstable();
            books
        };
        assert_eq!(waiting(1, "email"), [12, 13]);
        store.enqueue(1, "email", &[11]).unwrap();
        assert_eq!(waiting(1, "email"), [11, 12, 13]);

        store.enqueue_new(1, "device:1", &[11, 12], 12).unwrap();
        store.enqueue_new(2, "email", &[12], 12).unwrap();
        store.delete_book(12).unwrap();
        assert_eq!(
            store.seen_books(1, "email").unwrap(),
            HashSet::from([11, 13])
        );
        store.remove_send_target(1, "device:1").unwrap();
        assert!(store.seen_books(1, "device:1").unwrap().is_empty());
        store.reassign(1, 3).unwrap();
        assert_eq!(
            store.seen_books(3, "email").unwrap(),
            HashSet::from([11, 13])
        );
        store.forget_user(3).unwrap();
        assert!(store.seen_books(3, "email").unwrap().is_empty());
    }

    #[test]
    fn a_send_target_from_before_device_files_gains_the_new_columns() {
        let dir = tempdir::Dir::new();
        {
            let s = ReadingStore::open(dir.path()).unwrap();
            s.set_remove_finished(1, "device:1", true).unwrap();
            s.conn()
                .unwrap()
                .execute_batch(
                    "ALTER TABLE send_target DROP COLUMN files_at;
                     ALTER TABLE send_target DROP COLUMN files_more;
                     DROP TABLE device_file;",
                )
                .unwrap();
        }
        let s = ReadingStore::open(dir.path()).unwrap();
        assert!(s.remove_finished(1, "device:1").unwrap());
        assert_eq!(s.files_reported(1, "device:1").unwrap(), None);
        report(&s, 1, "device:1", vec![listed("a.epub", 1, None)]);
        assert!(s.remove_finished(1, "device:1").unwrap());
    }

    #[test]
    fn imported_annotations_are_idempotent_and_never_cross_users() {
        let (_dir, store) = store();
        let note = |id: &str, text: &str| Annotation {
            id: id.into(),
            book_id: 4,
            position: "epubcfi(/6/4!/4/2,/1:0,/1:5)".into(),
            text: Some(text.into()),
            ..Default::default()
        };
        let first = [(note("ko1-a", "one"), 1_800_000_000, 1_800_000_000)];
        assert_eq!(store.import_annotations(1, &first).unwrap(), 1);
        assert_eq!(store.import_annotations(1, &first).unwrap(), 0);
        let mine = store.annotations(1, 4).unwrap();
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].created, "2027-01-15T08:00:00.000Z");
        assert_eq!(mine[0].updated, mine[0].created);

        let raw = |id: &str| Annotation {
            position: "koreader:/body".into(),
            ..note(id, "raw")
        };
        let old = |position: &str| Annotation {
            position: position.into(),
            ..note("ko1-b", "raw")
        };
        let position = |id: &str| {
            let all = store.annotations(1, 4).unwrap();
            all.iter().find(|a| a.id == id).unwrap().position.clone()
        };
        store
            .import_annotations(1, &[(raw("ko1-b"), 1_700_000_000, 1_700_000_000)])
            .unwrap();
        assert_eq!(position("ko1-b"), "koreader:/body");
        store
            .import_annotations(1, &[(old("epubcfi(/6/4)"), 1_700_000_000, 1_700_000_000)])
            .unwrap();
        assert_eq!(position("ko1-b"), "epubcfi(/6/4)");
        store
            .import_annotations(1, &[(raw("ko1-b"), 1_700_000_000, 1_700_000_001)])
            .unwrap();
        assert_eq!(position("ko1-b"), "epubcfi(/6/4)");
        store.delete_annotation(1, "ko1-b").unwrap();

        let edited = [(note("ko1-a", "one, edited"), 1_800_000_000, 1_800_000_060)];
        assert_eq!(store.import_annotations(1, &edited).unwrap(), 1);
        assert_eq!(store.import_annotations(1, &first).unwrap(), 0);
        let mine = store.annotations(1, 4).unwrap();
        assert_eq!(mine[0].text.as_deref(), Some("one, edited"));
        assert_eq!(mine[0].created, "2027-01-15T08:00:00.000Z");

        let mut here = mine[0].clone();
        here.note = Some("added in the reader".into());
        here.updated = "2027-06-01T00:00:00.000Z".into();
        store.save_annotation(1, &here).unwrap();
        assert_eq!(store.import_annotations(1, &edited).unwrap(), 0);
        assert_eq!(
            store.annotations(1, 4).unwrap()[0].note.as_deref(),
            Some("added in the reader")
        );

        let theirs = [(note("ko1-a", "stolen"), 1_900_000_000, 1_900_000_000)];
        assert_eq!(store.import_annotations(2, &theirs).unwrap(), 0);
        assert!(store.annotations(2, 4).unwrap().is_empty());
        assert_eq!(
            store.annotations(1, 4).unwrap()[0].text.as_deref(),
            Some("one, edited")
        );
        assert_eq!(store.random_highlight(1).unwrap().unwrap().0, 4);
        assert_eq!(store.random_highlight(2).unwrap(), None);
    }

    #[test]
    fn reading_is_told_apart_by_device() {
        let (_dir, store) = store();
        let at = |page, start| Session {
            book_id: 4,
            page,
            start,
            duration: 30,
            total_pages: 300,
        };
        let day = 1_800_000_000 / 86400 * 86400;
        store
            .add_sessions(1, "device:1", &[at(1, day), at(2, day + 30)])
            .unwrap();
        store
            .add_sessions(1, "reader:a", &[at(2, day + 86400)])
            .unwrap();
        store.add_sessions(2, "device:2", &[at(9, day)]).unwrap();
        let mut targets = store.reading_targets(1).unwrap();
        targets.sort();
        assert_eq!(targets, ["device:1", "reader:a"]);
        let read = |targets: &[String]| store.device_read(1, targets, day + 60, 0).unwrap();
        let date = |date: &str| Some(date.to_string());
        let kindle = DeviceRead {
            seconds: 60,
            pages: 2,
            recent: 0,
            last: date("2027-01-15"),
        };
        assert_eq!(read(&targets[..1]), kindle);
        let both = DeviceRead {
            seconds: 90,
            pages: 3,
            recent: 30,
            last: date("2027-01-16"),
        };
        assert_eq!(read(&targets), both);
        assert_eq!(read(&["device:2".into()]).last, None);
    }

    #[test]
    fn reading_sessions_add_up_per_user_and_repeat_without_doubling() {
        let (_dir, store) = store();
        let at = |book_id, page, start, duration| Session {
            book_id,
            page,
            start,
            duration,
            total_pages: 300,
        };
        let day = 1_800_000_000 / 86400 * 86400;
        let first = [
            at(4, 1, day + 60, 30),
            at(4, 2, day + 90, 40),
            at(5, 1, day + 86400, 20),
        ];
        assert_eq!(store.add_sessions(1, "device:1", &first).unwrap(), 3);
        assert_eq!(store.add_sessions(1, "device:1", &first).unwrap(), 0);
        assert_eq!(
            store
                .add_sessions(1, "device:1", &[at(4, 2, day + 90, 45)])
                .unwrap(),
            1
        );
        assert_eq!(
            store
                .add_sessions(2, "device:2", &[at(4, 1, day + 60, 500)])
                .unwrap(),
            1
        );

        let days = store.days_read(1, 0).unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!((days[0].seconds, days[0].pages), (75, 2));
        assert_eq!(days[0].date, "2027-01-15");
        assert_eq!(days[1].day, days[0].day + 1);
        assert_eq!(days[1].seconds, 20);
        assert_eq!(store.days_read(1, -3600).unwrap()[0].date, "2027-01-14");
        assert_eq!(store.days_read(2, 0).unwrap()[0].seconds, 500);
        assert_eq!(store.books_read(1, 10).unwrap(), [(4, 75, 2), (5, 20, 1)]);

        for (id, audiobook, start, seconds) in [
            ("a", 7, day + 100, 30.4),
            ("b", 8, day + 200, 40.0),
            ("c", 7, day + 3 * 86400, 50.0),
            ("d", 7, day + 4 * 86400, 0.4),
        ] {
            let session = ListenSession {
                id: id.into(),
                audiobook,
                client: String::new(),
                started: start * 1000,
                updated: start * 1000,
                seconds,
                position: 0.0,
            };
            store.save_listen_session(1, &session).unwrap();
        }
        let days = store.days_read(1, 0).unwrap();
        let all: Vec<_> = days
            .iter()
            .map(|d| (d.day - days[0].day, d.seconds, d.pages, d.listened))
            .collect();
        assert_eq!(all, [(0, 75, 2, 70), (1, 20, 1, 0), (3, 0, 0, 50)]);
        assert_eq!(store.books_heard(1, 10).unwrap(), [(7, 80), (8, 40)]);
        assert!(store.books_heard(2, 10).unwrap().is_empty());
        store.forget_audiobooks_except(&HashSet::new()).unwrap();

        store.delete_book(5).unwrap();
        assert_eq!(store.days_read(1, 0).unwrap().len(), 1);
        store.remove_send_target(1, "device:1").unwrap();
        assert_eq!(store.days_read(1, 0).unwrap().len(), 1);
        store.reassign(1, 3).unwrap();
        assert!(store.days_read(1, 0).unwrap().is_empty());
        assert_eq!(store.days_read(3, 0).unwrap()[0].seconds, 75);
        store.forget_user(3).unwrap();
        assert!(store.days_read(3, 0).unwrap().is_empty());
        assert_eq!(store.days_read(2, 0).unwrap()[0].seconds, 500);
    }

    #[test]
    fn finishing_a_book_keeps_its_first_date_and_goals_keep_their_history() {
        let dir = tempdir::Dir::new();
        let s = ReadingStore::open(dir.path()).unwrap();
        s.set_book_status(1, 5, Some(ReadStatus::Reading), None)
            .unwrap();
        assert!(s.finished(1).unwrap().is_empty());
        assert!(s.finish(1, 5, "2026-03-04").unwrap());
        assert!(!s.finish(1, 5, "2026-05-06").unwrap());
        s.set_book_status(1, 5, Some(ReadStatus::Read), Some(8))
            .unwrap();
        assert_eq!(s.finished(1).unwrap(), [(5, "2026-03-04".to_string())]);
        s.set_book_status(1, 5, Some(ReadStatus::Want), Some(8))
            .unwrap();
        assert!(s.finished(1).unwrap().is_empty());
        s.set_book_status(1, 5, Some(ReadStatus::Read), Some(8))
            .unwrap();
        let again = s.finished(1).unwrap();
        assert_eq!(again.len(), 1);
        assert_ne!(again[0].1, "2026-03-04");
        assert!(s.finished(2).unwrap().is_empty());

        assert!(s.set_goal(1, "seconds_day", 1800, 100).unwrap());
        assert!(!s.set_goal(1, "seconds_day", 1800, 200).unwrap());
        assert!(s.set_goal(1, "seconds_day", 3600, 300).unwrap());
        assert!(s.set_goal(2, "seconds_day", 60, 300).unwrap());
        assert!(s.set_goal(1, "seconds_day", -1, 400).is_err());
        let history: Vec<(i64, i64)> = s
            .goals(1)
            .unwrap()
            .iter()
            .map(|g| (g.value, g.since))
            .collect();
        assert_eq!(history, [(1800, 100), (3600, 300)]);
        s.reassign(2, 3).unwrap();
        assert_eq!(s.goals(3).unwrap().len(), 1);
        s.forget_user(1).unwrap();
        assert!(s.goals(1).unwrap().is_empty());
    }

    #[test]
    fn a_rating_from_a_device_keeps_the_status_and_an_initial_one_gives_way() {
        let dir = tempdir::Dir::new();
        let s = ReadingStore::open(dir.path()).unwrap();
        assert!(s.rate(1, 5, 8, true).unwrap());
        assert_eq!(
            s.book_status(1, 5).unwrap(),
            BookStatus {
                status: None,
                rating: Some(8)
            }
        );
        assert!(!s.rate(1, 5, 4, true).unwrap());
        assert!(!s.rate(1, 5, 8, false).unwrap());
        assert!(s.finish(1, 5, "2026-03-04").unwrap());
        assert!(s.rate(1, 5, 4, false).unwrap());
        let status = s.book_status(1, 5).unwrap();
        assert_eq!(
            status,
            BookStatus {
                status: Some(ReadStatus::Read),
                rating: Some(4)
            }
        );
        assert_eq!(s.finished(1).unwrap(), [(5, "2026-03-04".to_string())]);
        assert_eq!(s.book_status(2, 5).unwrap(), BookStatus::default());
        assert!(s.rate(1, 5, 0, false).is_err());
        assert!(s.rate(1, 5, 11, false).is_err());
        s.set_book_status(1, 6, Some(ReadStatus::Reading), None)
            .unwrap();
        assert!(s.rate(1, 6, 10, true).unwrap());
        assert_eq!(
            s.book_status(1, 6).unwrap().status,
            Some(ReadStatus::Reading)
        );
    }

    #[test]
    fn a_version_two_database_is_backed_up_and_gains_finish_dates() {
        let dir = tempdir::Dir::new();
        {
            let s = ReadingStore::open(dir.path()).unwrap();
            s.set_book_status(1, 5, Some(ReadStatus::Read), None)
                .unwrap();
            s.set_book_status(1, 6, Some(ReadStatus::Reading), None)
                .unwrap();
            without_revisions(&s);
            s.conn()
                .unwrap()
                .execute_batch(
                    "UPDATE book_status SET updated = '2025-02-03T10:00:00.000Z';
                     ALTER TABLE book_status DROP COLUMN finished;
                     DROP TABLE reading_goal;
                     DROP TABLE listen_state;
                     DROP TABLE listen_session;
                     PRAGMA user_version = 2;",
                )
                .unwrap();
        }
        let s = ReadingStore::open(dir.path()).unwrap();
        assert_eq!(s.finished(1).unwrap(), [(5, "2025-02-03".to_string())]);
        assert!(s.goals(1).unwrap().is_empty());
        assert!(s.listen(1, 9, 60_000.0, 0.5, 1_000, false).unwrap());
        assert_eq!(s.listening(1).unwrap().len(), 1);
        let old = Connection::open(dir.path().join("shelfmark.db.backup-reading-v2")).unwrap();
        let version: i64 = old
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 2);
    }

    #[test]
    fn a_backup_is_a_whole_copy_made_once_and_only_the_newest_three_are_kept() {
        let dir = tempdir::Dir::new();
        let db = dir.path().join("shelfmark.db");
        let conn = Connection::open(&db).unwrap();
        set_journal_mode(&conn, dir.path()).unwrap();
        conn.execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES (1);")
            .unwrap();
        backup_before_upgrade(&conn, "reading-v", 1).unwrap();
        conn.execute_batch("INSERT INTO t VALUES (2);").unwrap();
        backup_before_upgrade(&conn, "reading-v", 1).unwrap();
        backup_before_upgrade(&conn, "audio-v", 1).unwrap();
        let count = |name: &str| -> i64 {
            Connection::open(dir.path().join(name))
                .unwrap()
                .query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count("shelfmark.db.backup-reading-v1"), 1);
        assert_eq!(count("shelfmark.db.backup-audio-v1"), 2);
        for version in 2..=5 {
            backup_before_upgrade(&conn, "reading-v", version).unwrap();
        }
        let mut names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("backup"))
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "shelfmark.db.backup-audio-v1",
                "shelfmark.db.backup-reading-v3",
                "shelfmark.db.backup-reading-v4",
                "shelfmark.db.backup-reading-v5",
            ]
        );
        backup_before_upgrade(&Connection::open_in_memory().unwrap(), "reading-v", 1).unwrap();
    }

    mod tempdir {
        use std::path::{Path, PathBuf};
        use std::sync::atomic::{AtomicU32, Ordering};

        static N: AtomicU32 = AtomicU32::new(0);

        pub struct Dir(PathBuf);

        impl Dir {
            pub fn new() -> Self {
                let p = std::env::temp_dir().join(format!(
                    "shelfmark-reading-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, Ordering::SeqCst)
                ));
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
            pub fn path(&self) -> &Path {
                &self.0
            }
        }

        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    fn state(book: BookId, format: &str, progress: f64, updated: &str) -> ReadingState {
        ReadingState {
            book_id: book,
            format: format.into(),
            position: Some(format!("epubcfi(/6/{progress})")),
            progress,
            updated: updated.into(),
        }
    }

    fn annotation(id: &str, book: BookId, created: &str) -> Annotation {
        Annotation {
            id: id.into(),
            book_id: book,
            kind: AnnotationKind::Highlight,
            position: "epubcfi(/6/4!/4,/1:0,/1:5)".into(),
            text: Some("hello".into()),
            note: None,
            color: Some("yellow".into()),
            chapter: Some("One".into()),
            created: created.into(),
            updated: created.into(),
        }
    }

    fn target(user: i64, name: &str, address: Option<&str>, auto: Option<BookId>) -> SendTarget {
        SendTarget {
            user,
            target: name.into(),
            address: address.map(str::to_string),
            auto_after: auto,
        }
    }

    #[test]
    fn a_send_target_is_kept_per_user_and_replaced_when_set_again() {
        let (_d, s) = store();
        assert!(s.send_target(1, "email").unwrap().is_none());
        s.put_send_target(&target(1, "email", Some("ann@kindle.com"), None))
            .unwrap();
        s.put_send_target(&target(2, "email", Some("bob@kindle.com"), Some(7)))
            .unwrap();
        s.put_send_target(&target(1, "device:3", None, Some(4)))
            .unwrap();
        s.put_send_target(&target(1, "email", Some("ann2@kindle.com"), Some(9)))
            .unwrap();
        let mine = s.send_targets(1).unwrap();
        assert_eq!(mine.len(), 2);
        assert_eq!(
            s.send_target(1, "email").unwrap().unwrap(),
            target(1, "email", Some("ann2@kindle.com"), Some(9))
        );
        let emails = s.send_targets_named("email").unwrap();
        assert_eq!(emails.iter().map(|t| t.user).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn a_queued_book_is_pending_until_sent_or_failed_and_queueing_again_resends_it() {
        let (_d, s) = store();
        s.enqueue(1, "email", &[5, 6, 7]).unwrap();
        s.enqueue(1, "device:3", &[5]).unwrap();
        s.enqueue(2, "email", &[9]).unwrap();
        assert_eq!(s.send_pending(1, "email").unwrap(), [5, 6, 7]);
        assert!(s.mark_sent(1, "email", 5).unwrap());
        assert!(!s.mark_sent(1, "email", 99).unwrap());
        s.mark_failed(1, "email", 6, "too large").unwrap();
        s.mark_failed(1, "email", 5, "late").unwrap();
        assert_eq!(s.send_pending(1, "email").unwrap(), [7]);
        assert_eq!(s.send_listed(1, "email").unwrap(), [5, 6, 7]);
        assert_eq!(s.send_pending(1, "device:3").unwrap(), [5]);
        let queue = s.send_queue(1).unwrap();
        assert_eq!(queue.len(), 4);
        let row = |book| {
            queue
                .iter()
                .find(|q| q.target == "email" && q.book_id == book)
                .unwrap()
        };
        assert!(row(5).delivered.is_some() && row(5).error.is_none());
        assert_eq!(row(6).error.as_deref(), Some("too large"));
        s.enqueue(1, "email", &[5, 6]).unwrap();
        assert_eq!(s.send_pending(1, "email").unwrap().len(), 3);
        s.unqueue(1, "email", 7).unwrap();
        assert_eq!(s.send_listed(1, "email").unwrap().len(), 2);
        assert_eq!(s.send_pending(2, "email").unwrap(), [9]);
    }

    #[test]
    fn new_books_are_queued_once_and_move_the_mark_forward() {
        let (_d, s) = store();
        s.put_send_target(&target(1, "email", Some("ann@kindle.com"), Some(10)))
            .unwrap();
        s.put_send_target(&target(1, "device:3", None, None))
            .unwrap();
        s.enqueue(1, "email", &[11]).unwrap();
        s.mark_sent(1, "email", 11).unwrap();
        s.enqueue_new(1, "email", &[11, 12, 14], 14).unwrap();
        assert_eq!(s.send_pending(1, "email").unwrap(), [12, 14]);
        assert_eq!(
            s.send_target(1, "email").unwrap().unwrap().auto_after,
            Some(14)
        );
        s.enqueue_new(1, "email", &[13], 13).unwrap();
        assert_eq!(
            s.send_target(1, "email").unwrap().unwrap().auto_after,
            Some(14)
        );
        s.enqueue_new(1, "email", &[], 0).unwrap();
        s.enqueue_new(1, "device:3", &[20], 20).unwrap();
        assert_eq!(
            s.send_target(1, "device:3").unwrap().unwrap().auto_after,
            None
        );
    }

    #[test]
    fn send_rows_go_with_their_target_user_and_book() {
        let (_d, s) = store();
        for user in [1, 2] {
            s.put_send_target(&target(user, "email", Some("x@kindle.com"), None))
                .unwrap();
            s.put_send_target(&target(user, "device:3", None, Some(1)))
                .unwrap();
            s.enqueue(user, "email", &[5, 6]).unwrap();
            s.enqueue(user, "device:3", &[5]).unwrap();
        }
        s.remove_send_target(1, "device:3").unwrap();
        assert_eq!(s.send_targets(1).unwrap().len(), 1);
        assert!(s.send_listed(1, "device:3").unwrap().is_empty());
        assert_eq!(s.send_listed(2, "device:3").unwrap(), [5]);
        s.delete_book(5).unwrap();
        assert_eq!(s.send_listed(1, "email").unwrap(), [6]);
        assert!(s.send_listed(2, "device:3").unwrap().is_empty());
        s.forget_user(2).unwrap();
        assert!(s.send_targets(2).unwrap().is_empty());
        assert!(s.send_queue(2).unwrap().is_empty());
        s.reassign(1, 4).unwrap();
        assert!(s.send_queue(1).unwrap().is_empty());
        assert_eq!(s.send_listed(4, "email").unwrap(), [6]);
        assert_eq!(s.send_targets(4).unwrap().len(), 1);
    }

    #[test]
    fn open_creates_db_and_reopens() {
        let (dir, store) = store();
        assert!(dir.path().join("shelfmark.db").exists());
        store.set_state(0, &state(1, "EPUB", 0.5, "")).unwrap();
        drop(store);
        let again = ReadingStore::open(dir.path()).unwrap();
        assert_eq!(again.state(0, 1).unwrap().unwrap().progress, 0.5);
    }

    #[test]
    fn rejects_newer_schema() {
        let dir = tempdir::Dir::new();
        {
            let c = Connection::open(dir.path().join("shelfmark.db")).unwrap();
            c.pragma_update(None, "user_version", 99).unwrap();
        }
        assert!(matches!(
            ReadingStore::open(dir.path()),
            Err(Error::SchemaVersion(99))
        ));
    }

    #[test]
    fn state_upsert_and_latest() {
        let (_d, s) = store();
        assert!(s.state(0, 1).unwrap().is_none());
        s.set_state(0, &state(1, "EPUB", 0.2, "2026-01-01T00:00:00Z"))
            .unwrap();
        s.set_state(0, &state(1, "PDF", 0.6, "2026-01-02T00:00:00Z"))
            .unwrap();
        assert_eq!(s.state(0, 1).unwrap().unwrap().format, "PDF");
        s.set_state(0, &state(1, "EPUB", 0.3, "2026-01-03T00:00:00Z"))
            .unwrap();
        let latest = s.state(0, 1).unwrap().unwrap();
        assert_eq!(latest.format, "EPUB");
        assert_eq!(latest.progress, 0.3);
    }

    #[test]
    fn empty_updated_is_filled() {
        let (_d, s) = store();
        s.set_state(0, &state(1, "EPUB", 0.1, "")).unwrap();
        let st = s.state(0, 1).unwrap().unwrap();
        assert!(st.updated.starts_with("20") && st.updated.ends_with('Z'));
    }

    #[test]
    fn progress_is_the_newest_per_book() {
        let (_d, s) = store();
        s.set_state(0, &state(1, "EPUB", 0.7, "2026-01-01T00:00:00Z"))
            .unwrap();
        s.set_state(0, &state(1, "PDF", 0.2, "2026-01-02T00:00:00Z"))
            .unwrap();
        s.set_state(0, &state(2, "EPUB", 1.0, "")).unwrap();
        s.listen(0, 5, 60_000.0, 0.5, 1_000, false).unwrap();
        s.set_state(3, &state(4, "EPUB", 0.4, "")).unwrap();
        let p = s.progress(0).unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!(p[&1], 0.2);
        let recent = s.recent(0).unwrap();
        let ids: Vec<_> = recent.iter().map(|r| r.id).collect();
        assert_eq!(ids, [2, 1, -5]);
        assert_eq!(
            (recent[1].progress, recent[1].updated.as_str()),
            (0.2, "2026-01-02T00:00:00Z")
        );
        assert_eq!(p[&2], 1.0);
    }

    #[test]
    fn progress_is_clamped() {
        let (_d, s) = store();
        s.set_state(0, &state(1, "EPUB", 3.0, "")).unwrap();
        s.set_state(0, &state(2, "EPUB", f64::NAN, "")).unwrap();
        let p = s.progress(0).unwrap();
        assert_eq!(p[&1], 1.0);
        assert_eq!(p[&2], 0.0);
    }

    #[test]
    fn annotations_crud_ordered_by_created() {
        let (_d, s) = store();
        s.save_annotation(0, &annotation("b", 1, "2026-01-02T00:00:00Z"))
            .unwrap();
        s.save_annotation(0, &annotation("a", 1, "2026-01-01T00:00:00Z"))
            .unwrap();
        s.save_annotation(0, &annotation("c", 2, "2026-01-01T00:00:00Z"))
            .unwrap();
        let ids: Vec<_> = s
            .annotations(0, 1)
            .unwrap()
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(ids, ["a", "b"]);

        let mut a = annotation("a", 1, "2026-01-01T00:00:00Z");
        a.note = Some("note".into());
        a.kind = AnnotationKind::Bookmark;
        s.save_annotation(0, &a).unwrap();
        let got = s.annotations(0, 1).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], a);

        s.delete_annotation(0, "a").unwrap();
        s.delete_annotation(0, "missing").unwrap();
        assert_eq!(s.annotations(0, 1).unwrap().len(), 1);
    }

    #[test]
    fn empty_timestamps_are_filled() {
        let (_d, s) = store();
        s.save_annotation(0, &annotation("a", 1, "")).unwrap();
        let got = s.annotations(0, 1).unwrap().remove(0);
        assert!(!got.created.is_empty());
        assert_eq!(got.created, got.updated);
    }

    #[test]
    fn empty_id_rejected() {
        let (_d, s) = store();
        assert!(s.save_annotation(0, &annotation("", 1, "")).is_err());
    }

    #[test]
    fn delete_book_removes_everything() {
        let (_d, s) = store();
        s.set_state(0, &state(1, "EPUB", 0.2, "")).unwrap();
        s.set_state(0, &state(2, "EPUB", 0.2, "")).unwrap();
        s.save_annotation(0, &annotation("a", 1, "")).unwrap();
        s.save_annotation(0, &annotation("b", 2, "")).unwrap();
        s.set_book_status(0, 1, Some(ReadStatus::Read), Some(8))
            .unwrap();
        s.set_book_status(0, 2, Some(ReadStatus::Want), None)
            .unwrap();
        s.delete_book(1).unwrap();
        assert!(s.state(0, 1).unwrap().is_none());
        assert!(s.annotations(0, 1).unwrap().is_empty());
        assert_eq!(s.book_status(0, 1).unwrap(), BookStatus::default());
        assert!(s.state(0, 2).unwrap().is_some());
        assert_eq!(s.annotations(0, 2).unwrap().len(), 1);
        assert_eq!(s.book_status(0, 2).unwrap().status, Some(ReadStatus::Want));
    }

    #[test]
    fn delete_book_removes_every_users_rows() {
        let (_d, s) = store();
        for user in [0, 1, 2] {
            s.set_state(user, &state(1, "EPUB", 0.2, "")).unwrap();
            s.set_state(user, &state(2, "EPUB", 0.2, "")).unwrap();
            s.save_annotation(user, &annotation(&format!("a{user}"), 1, ""))
                .unwrap();
            s.save_annotation(user, &annotation(&format!("b{user}"), 2, ""))
                .unwrap();
            s.set_book_status(user, 1, Some(ReadStatus::Reading), Some(4))
                .unwrap();
            s.set_book_status(user, 2, Some(ReadStatus::Reading), Some(4))
                .unwrap();
        }
        s.delete_book(1).unwrap();
        for user in [0, 1, 2] {
            assert!(s.state(user, 1).unwrap().is_none());
            assert!(s.annotations(user, 1).unwrap().is_empty());
            assert_eq!(s.book_status(user, 1).unwrap(), BookStatus::default());
            assert!(s.state(user, 2).unwrap().is_some());
            assert_eq!(s.annotations(user, 2).unwrap().len(), 1);
            assert_eq!(s.statuses(user).unwrap().len(), 1);
        }
    }

    #[test]
    fn users_have_their_own_state_progress_and_annotations() {
        let (_d, s) = store();
        s.set_state(1, &state(1, "EPUB", 0.2, "2026-01-01T00:00:00Z"))
            .unwrap();
        s.set_state(2, &state(1, "EPUB", 0.9, "2026-01-02T00:00:00Z"))
            .unwrap();
        s.set_state(2, &state(3, "PDF", 0.4, "")).unwrap();
        assert_eq!(s.state(1, 1).unwrap().unwrap().progress, 0.2);
        assert_eq!(s.state(2, 1).unwrap().unwrap().progress, 0.9);
        assert!(s.state(0, 1).unwrap().is_none());
        assert!(s.state(1, 3).unwrap().is_none());
        assert_eq!(s.progress(1).unwrap().len(), 1);
        assert_eq!(s.progress(2).unwrap().len(), 2);
        assert!(s.progress(0).unwrap().is_empty());

        s.save_annotation(1, &annotation("a", 1, "2026-01-01T00:00:00Z"))
            .unwrap();
        s.save_annotation(2, &annotation("b", 1, "2026-01-01T00:00:00Z"))
            .unwrap();
        assert_eq!(s.annotations(1, 1).unwrap()[0].id, "a");
        assert_eq!(s.annotations(2, 1).unwrap()[0].id, "b");
        assert!(s.annotations(0, 1).unwrap().is_empty());
    }

    #[test]
    fn one_user_cannot_delete_or_overwrite_anothers_annotation() {
        let (_d, s) = store();
        s.save_annotation(1, &annotation("a", 1, "2026-01-01T00:00:00Z"))
            .unwrap();
        s.delete_annotation(2, "a").unwrap();
        assert_eq!(s.annotations(1, 1).unwrap().len(), 1);

        let mut theirs = annotation("a", 1, "2026-01-01T00:00:00Z");
        theirs.note = Some("hijacked".into());
        assert!(matches!(
            s.save_annotation(2, &theirs),
            Err(Error::Invalid(_))
        ));
        assert!(s.annotations(2, 1).unwrap().is_empty());
        assert_eq!(s.annotations(1, 1).unwrap()[0].note, None);

        let mut mine = annotation("a", 1, "2026-01-01T00:00:00Z");
        mine.note = Some("mine".into());
        s.save_annotation(1, &mine).unwrap();
        assert_eq!(s.annotations(1, 1).unwrap()[0], mine);
        s.delete_annotation(1, "a").unwrap();
        assert!(s.annotations(1, 1).unwrap().is_empty());
    }

    #[test]
    fn book_status_is_per_user_and_either_field_may_be_empty() {
        let (_d, s) = store();
        assert_eq!(s.book_status(1, 5).unwrap(), BookStatus::default());
        s.set_book_status(1, 5, Some(ReadStatus::Reading), None)
            .unwrap();
        s.set_book_status(2, 5, None, Some(7)).unwrap();
        assert_eq!(
            s.book_status(1, 5).unwrap(),
            BookStatus {
                status: Some(ReadStatus::Reading),
                rating: None
            }
        );
        assert_eq!(
            s.book_status(2, 5).unwrap(),
            BookStatus {
                status: None,
                rating: Some(7)
            }
        );
        assert_eq!(s.book_status(0, 5).unwrap(), BookStatus::default());

        s.set_book_status(1, 5, Some(ReadStatus::Read), Some(10))
            .unwrap();
        s.set_book_status(1, 6, Some(ReadStatus::Want), None)
            .unwrap();
        let all = s.statuses(1).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[&5].status, Some(ReadStatus::Read));
        assert_eq!(all[&5].rating, Some(10));
        assert_eq!(all[&6].rating, None);
        assert_eq!(s.statuses(2).unwrap().len(), 1);
        assert!(s.statuses(0).unwrap().is_empty());
    }

    #[test]
    fn clearing_both_fields_removes_the_row() {
        let (_d, s) = store();
        s.set_book_status(1, 5, Some(ReadStatus::Read), Some(6))
            .unwrap();
        s.set_book_status(1, 5, None, None).unwrap();
        assert!(s.statuses(1).unwrap().is_empty());
        s.set_book_status(1, 5, None, Some(0)).unwrap();
        assert!(s.statuses(1).unwrap().is_empty());
        s.set_book_status(1, 6, None, Some(3)).unwrap();
        s.set_book_status(1, 6, None, None).unwrap();
        assert!(s.statuses(1).unwrap().is_empty());
    }

    #[test]
    fn a_rating_above_ten_is_refused() {
        let (_d, s) = store();
        assert!(matches!(
            s.set_book_status(1, 5, Some(ReadStatus::Read), Some(11)),
            Err(Error::Invalid(_))
        ));
        assert!(s.statuses(1).unwrap().is_empty());
        s.set_book_status(1, 5, None, Some(10)).unwrap();
    }

    #[test]
    fn reassign_moves_everything_and_keeps_the_target_on_conflict() {
        let (_d, s) = store();
        s.set_state(0, &state(1, "EPUB", 0.2, "2026-01-01T00:00:00Z"))
            .unwrap();
        s.set_state(0, &state(2, "EPUB", 0.5, "2026-01-01T00:00:00Z"))
            .unwrap();
        s.set_state(7, &state(1, "EPUB", 0.9, "2026-01-02T00:00:00Z"))
            .unwrap();
        s.save_annotation(0, &annotation("a", 1, "")).unwrap();
        s.save_annotation(7, &annotation("b", 1, "")).unwrap();
        s.set_book_status(0, 1, Some(ReadStatus::Read), Some(5))
            .unwrap();
        s.set_book_status(0, 2, Some(ReadStatus::Want), None)
            .unwrap();
        s.set_book_status(7, 1, Some(ReadStatus::Reading), None)
            .unwrap();
        s.set_book_status(3, 9, Some(ReadStatus::Want), None)
            .unwrap();

        s.reassign(0, 7).unwrap();

        assert!(s.progress(0).unwrap().is_empty());
        assert!(s.statuses(0).unwrap().is_empty());
        assert!(s.annotations(0, 1).unwrap().is_empty());
        assert_eq!(s.state(7, 1).unwrap().unwrap().progress, 0.9);
        assert_eq!(s.state(7, 2).unwrap().unwrap().progress, 0.5);
        let ids: Vec<_> = s
            .annotations(7, 1)
            .unwrap()
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(ids, ["a", "b"]);
        let statuses = s.statuses(7).unwrap();
        assert_eq!(statuses[&1].status, Some(ReadStatus::Reading));
        assert_eq!(statuses[&1].rating, None);
        assert_eq!(statuses[&2].status, Some(ReadStatus::Want));
        assert_eq!(s.statuses(3).unwrap().len(), 1);
    }

    fn found(key: &str, title: &str) -> DiscoverItem {
        DiscoverItem {
            key: key.into(),
            title: title.into(),
            authors: vec!["Someone".into()],
            links: vec![shelfmark_model::DiscoverLink {
                label: "Shop".into(),
                url: "https://example.org".into(),
            }],
            owned: Some(4),
            ..Default::default()
        }
    }

    fn marks(s: &ReadingStore, user: i64) -> Vec<(String, Option<DiscoverMark>)> {
        s.discover_marks(user)
            .unwrap()
            .into_iter()
            .map(|i| (i.key, i.mark))
            .collect()
    }

    #[test]
    fn discover_marks_are_kept_per_user_newest_first() {
        let (_d, s) = store();
        let (want, hidden) = (Some(DiscoverMark::Want), Some(DiscoverMark::Hidden));
        s.set_discover_mark(1, &found("ol:OL1W", "One"), want)
            .unwrap();
        s.set_discover_mark(1, &found("ol:OL2W", "Two"), hidden)
            .unwrap();
        s.set_discover_mark(2, &found("ol:OL1W", "One"), hidden)
            .unwrap();
        assert_eq!(
            marks(&s, 1),
            [
                ("ol:OL2W".to_string(), hidden),
                ("ol:OL1W".to_string(), want)
            ]
        );
        assert_eq!(marks(&s, 2), [("ol:OL1W".to_string(), hidden)]);

        let stored = &s.discover_marks(1).unwrap()[1];
        assert_eq!(stored.title, "One");
        assert_eq!(stored.authors, ["Someone"]);
        assert!(stored.links.is_empty());
        assert_eq!(stored.owned, None);

        s.set_discover_mark(1, &found("ol:OL1W", "One, renamed"), hidden)
            .unwrap();
        let again = s.discover_marks(1).unwrap();
        assert_eq!(again.len(), 2);
        let one = again.iter().find(|i| i.key == "ol:OL1W").unwrap();
        assert_eq!((one.title.as_str(), one.mark), ("One, renamed", hidden));

        s.set_discover_mark(1, &found("ol:OL1W", "One"), None)
            .unwrap();
        s.set_discover_mark(1, &found("ol:OL9W", "Never marked"), None)
            .unwrap();
        assert_eq!(marks(&s, 1), [("ol:OL2W".to_string(), hidden)]);
        assert_eq!(marks(&s, 2).len(), 1);
    }

    #[test]
    fn discover_marks_need_a_usable_key_and_have_a_limit() {
        let (_d, s) = store();
        let want = Some(DiscoverMark::Want);
        assert!(matches!(
            s.set_discover_mark(1, &found("", "No key"), want),
            Err(Error::Invalid(_))
        ));
        let long = "k".repeat(MAX_MARK_KEY + 1);
        assert!(s.set_discover_mark(1, &found(&long, "Long"), want).is_err());
        assert!(marks(&s, 1).is_empty());

        {
            let conn = s.conn().unwrap();
            conn.execute(
                &format!(
                    "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {MAX_MARKS})
                     INSERT INTO discover_mark (user_id, key, state, item, added)
                     SELECT 1, 'k' || i, 'want', '{{}}', '2026-01-01T00:00:00Z' FROM n"
                ),
                [],
            )
            .unwrap();
        }
        let full = s.set_discover_mark(1, &found("ol:OL1W", "One more"), want);
        assert!(full.unwrap_err().to_string().contains("full"));
        s.set_discover_mark(1, &found("k1", "Already there"), Some(DiscoverMark::Hidden))
            .unwrap();
        s.set_discover_mark(2, &found("ol:OL1W", "Someone else"), want)
            .unwrap();
    }

    #[test]
    fn discover_marks_follow_the_user() {
        let (_d, s) = store();
        let (want, hidden) = (Some(DiscoverMark::Want), Some(DiscoverMark::Hidden));
        s.set_discover_mark(0, &found("a", "A"), want).unwrap();
        s.set_discover_mark(0, &found("b", "B"), want).unwrap();
        s.set_discover_mark(7, &found("a", "A"), hidden).unwrap();
        s.set_discover_mark(3, &found("c", "C"), want).unwrap();

        s.reassign(0, 7).unwrap();
        assert!(marks(&s, 0).is_empty());
        let mut moved = marks(&s, 7);
        moved.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(moved, [("a".to_string(), hidden), ("b".to_string(), want)]);

        s.forget_user(7).unwrap();
        assert!(marks(&s, 7).is_empty());
        assert_eq!(marks(&s, 3).len(), 1);
    }

    #[test]
    fn reassigning_a_user_to_itself_changes_nothing() {
        let (_d, s) = store();
        s.set_state(4, &state(1, "EPUB", 0.2, "")).unwrap();
        s.save_annotation(4, &annotation("a", 1, "")).unwrap();
        s.set_book_status(4, 1, Some(ReadStatus::Read), None)
            .unwrap();
        s.reassign(4, 4).unwrap();
        assert!(s.state(4, 1).unwrap().is_some());
        assert_eq!(s.annotations(4, 1).unwrap().len(), 1);
        assert_eq!(s.statuses(4).unwrap().len(), 1);
    }

    const V1: &str = "BEGIN;
        CREATE TABLE reading_state (
          book_id  INTEGER NOT NULL,
          format   TEXT    NOT NULL,
          position TEXT,
          progress REAL    NOT NULL DEFAULT 0,
          updated  TEXT    NOT NULL,
          PRIMARY KEY (book_id, format)
        );
        CREATE TABLE annotation (
          id       TEXT PRIMARY KEY,
          book_id  INTEGER NOT NULL,
          kind     TEXT NOT NULL,
          position TEXT NOT NULL,
          text     TEXT,
          note     TEXT,
          color    TEXT,
          chapter  TEXT,
          created  TEXT NOT NULL,
          updated  TEXT NOT NULL
        );
        CREATE INDEX annotation_book ON annotation (book_id, created);
        INSERT INTO reading_state VALUES (1, 'EPUB', 'epubcfi(/6/2)', 0.25, '2026-01-01T00:00:00.000Z');
        INSERT INTO reading_state VALUES (1, 'PDF', NULL, 0.75, '2026-01-02T00:00:00.000Z');
        INSERT INTO reading_state VALUES (2, 'EPUB', 'epubcfi(/6/4)', 1.0, '2026-01-03T00:00:00.000Z');
        INSERT INTO annotation VALUES ('a', 1, 'highlight', 'epubcfi(/6/4!/4,/1:0,/1:5)', 'hello', NULL,
          'yellow', 'One', '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z');
        INSERT INTO annotation VALUES ('b', 2, 'bookmark', 'epubcfi(/6/8)', NULL, 'later', NULL, NULL,
          '2026-01-02T00:00:00.000Z', '2026-01-02T00:00:00.000Z');
        PRAGMA user_version = 1;
        COMMIT;";

    #[test]
    fn a_v1_database_keeps_its_data_under_user_zero() {
        let dir = tempdir::Dir::new();
        {
            let c = Connection::open(dir.path().join("shelfmark.db")).unwrap();
            c.execute_batch(V1).unwrap();
        }
        let s = ReadingStore::open(dir.path()).unwrap();
        let version: i64 = s
            .conn()
            .unwrap()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);

        let state = s.state(0, 1).unwrap().unwrap();
        assert_eq!(state.format, "PDF");
        assert_eq!(state.position, None);
        assert_eq!(state.progress, 0.75);
        assert_eq!(state.updated, "2026-01-02T00:00:00.000Z");
        let p = s.progress(0).unwrap();
        assert_eq!((p.len(), p[&1], p[&2]), (2, 0.75, 1.0));
        let kept = s.annotations(0, 1).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "a");
        assert_eq!(kept[0].text.as_deref(), Some("hello"));
        assert_eq!(
            s.annotations(0, 2).unwrap()[0].kind,
            AnnotationKind::Bookmark
        );
        assert!(s.statuses(0).unwrap().is_empty());

        assert!(s.state(1, 1).unwrap().is_none());
        assert!(s.progress(1).unwrap().is_empty());
        assert!(s.annotations(1, 1).unwrap().is_empty());

        s.set_state(1, &state_for(1, "EPUB", 0.1)).unwrap();
        s.set_state(0, &state_for(1, "EPUB", 0.3)).unwrap();
        assert_eq!(s.state(1, 1).unwrap().unwrap().progress, 0.1);
        assert_eq!(s.progress(0).unwrap()[&1], 0.3);
        drop(s);
        let again = ReadingStore::open(dir.path()).unwrap();
        assert_eq!(again.state(0, 2).unwrap().unwrap().progress, 1.0);
    }

    fn state_for(book: BookId, format: &str, progress: f64) -> ReadingState {
        state(book, format, progress, "")
    }

    #[test]
    fn store_is_send_sync() {
        fn check<T: Send + Sync>() {}
        check::<ReadingStore>();
    }
}
