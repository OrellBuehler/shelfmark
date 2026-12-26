use std::collections::HashMap;

use rusqlite::{OptionalExtension, Row, params};
use shelfmark_model::{Annotation, AnnotationKind, BookId, ReadStatus};

use crate::{NOW, ReadingStore, Result, Session, annotation_from_row, kind_to_str};

const POSITIONS: usize = 50;
const CHANGES: usize = 200;
const AT: &str = "CAST(round((julianday(updated) - 2440587.5) * 86400000) AS INTEGER)";

#[derive(Clone, Debug, PartialEq)]
pub struct ReadAt {
    pub book: BookId,
    pub device: String,
    pub format: String,
    pub position: Option<String>,
    pub progress: f64,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NoteChange {
    pub id: String,
    pub book: BookId,
    pub at: i64,
    pub created: i64,
    pub note: Option<Annotation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatusChange {
    pub book: BookId,
    pub status: Option<ReadStatus>,
    pub rating: Option<u8>,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub word: String,
    pub book: Option<BookId>,
    pub before: String,
    pub after: String,
    pub looked: i64,
    pub streak: i64,
    pub due: i64,
    pub updated: i64,
    pub gone: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    pub positions: Vec<ReadAt>,
    pub notes: Vec<NoteChange>,
    pub statuses: Vec<StatusChange>,
    pub words: Vec<Word>,
    pub cursor: i64,
    pub more: bool,
}

fn iso(n: usize) -> String {
    format!("strftime('%Y-%m-%dT%H:%M:%fZ', ?{n} / 1000.0, 'unixepoch')")
}

fn read_at(r: &Row) -> rusqlite::Result<ReadAt> {
    Ok(ReadAt {
        book: r.get(0)?,
        device: r.get(1)?,
        format: r.get(2)?,
        position: r.get(3)?,
        progress: r.get(4)?,
        at: r.get(5)?,
    })
}

fn notes() -> String {
    format!(
        "SELECT id, book_id, kind, position, text, note, color, chapter, created, updated, {AT}, rev,
                CAST(strftime('%s', created) AS INTEGER)
         FROM annotation WHERE user_id = ?1 AND rev > ?2
         UNION ALL
         SELECT id, book_id, NULL, '', NULL, NULL, NULL, NULL, '', updated, {AT}, rev, NULL
         FROM annotation_gone WHERE user_id = ?1 AND rev > ?2
         ORDER BY rev"
    )
}

fn note_change(r: &Row) -> rusqlite::Result<(i64, NoteChange)> {
    let kept = r.get::<_, Option<String>>(2)?.is_some();
    let note = NoteChange {
        id: r.get(0)?,
        book: r.get(1)?,
        at: r.get(10)?,
        created: r.get::<_, Option<i64>>(12)?.unwrap_or_default(),
        note: kept.then(|| annotation_from_row(r)).transpose()?,
    };
    Ok((r.get(11)?, note))
}

fn word(r: &Row) -> rusqlite::Result<(i64, Word)> {
    let word = Word {
        word: r.get(0)?,
        book: r.get(1)?,
        before: r.get(2)?,
        after: r.get(3)?,
        looked: r.get(4)?,
        streak: r.get(5)?,
        due: r.get(6)?,
        updated: r.get(7)?,
        gone: r.get(8)?,
    };
    Ok((r.get(9)?, word))
}

fn cut<T>(rows: &mut Vec<(i64, T)>, limit: usize) -> Option<i64> {
    if rows.len() <= limit {
        return None;
    }
    rows.truncate(limit);
    rows.last().map(|(rev, _)| *rev)
}

fn upto<T>(rows: Vec<(i64, T)>, end: i64) -> Vec<T> {
    let rows = rows.into_iter().filter(|(rev, _)| *rev <= end);
    rows.map(|(_, row)| row).collect()
}

impl ReadingStore {
    pub fn name_reader(&self, user: i64, id: &str, name: &str) -> Result<()> {
        self.conn()?.execute(
            &format!(
                "INSERT INTO reader (user_id, id, name, seen) VALUES (?1, ?2, ?3, {NOW})
                 ON CONFLICT (user_id, id) DO UPDATE SET name = excluded.name, seen = excluded.seen"
            ),
            params![user, id, name],
        )?;
        Ok(())
    }

    pub fn reader_names(&self, user: i64) -> Result<HashMap<String, String>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT id, name FROM reader WHERE user_id = ?1")?;
        let rows = stmt.query_map([user], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_read_at(&self, user: i64, read: &ReadAt) -> Result<bool> {
        let changed = self.conn()?.execute(
            &format!(
                "INSERT INTO reading_state (user_id, book_id, device, format, position, progress, updated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, {})
                 ON CONFLICT (user_id, book_id, device, format) DO UPDATE SET
                   position = excluded.position,
                   progress = excluded.progress,
                   updated = excluded.updated
                 WHERE excluded.updated > reading_state.updated",
                iso(7)
            ),
            params![
                user,
                read.book,
                read.device,
                read.format,
                read.position,
                read.progress.clamp(0.0, 1.0),
                read.at
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn read_at(&self, user: i64, book: BookId) -> Result<Vec<ReadAt>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT book_id, device, format, position, progress, {AT}, MAX(rev) FROM reading_state
             WHERE user_id = ?1 AND book_id = ?2 GROUP BY device ORDER BY updated DESC"
        ))?;
        let rows = stmt.query_map([user, book], read_at)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn total_pages(&self, user: i64, book: BookId) -> Result<Option<i64>> {
        Ok(self
            .conn()?
            .query_row(
                "SELECT total_pages FROM reading_session
                 WHERE user_id = ?1 AND book_id = ?2 AND total_pages > 0
                 ORDER BY target LIKE 'device:%' DESC, start DESC LIMIT 1",
                [user, book],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn add_span(&self, user: i64, target: &str, id: &str, pages: &[Session]) -> Result<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let Some(first) = pages.first() else {
            return Ok(false);
        };
        let new = tx.execute(
            "INSERT OR IGNORE INTO reading_span (user_id, id, book_id) VALUES (?1, ?2, ?3)",
            params![user, id, first.book_id],
        )? > 0;
        if new {
            crate::insert_sessions(&tx, user, target, pages)?;
        }
        tx.commit()?;
        Ok(new)
    }

    pub fn sync_annotation(&self, user: i64, a: &Annotation, at: i64) -> Result<bool> {
        let changed = self.conn()?.execute(
            &format!(
                "INSERT INTO annotation
                   (id, user_id, book_id, kind, position, text, note, color, chapter, created, updated)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, COALESCE(NULLIF(?10, ''), {stamp}), {stamp}
                 WHERE NOT EXISTS (SELECT 1 FROM annotation_gone WHERE id = ?1
                                   AND (user_id != ?2 OR updated >= {stamp}))
                 ON CONFLICT(id) DO UPDATE SET
                   position = COALESCE(NULLIF(excluded.position, ''), annotation.position),
                   text = excluded.text,
                   note = excluded.note,
                   color = excluded.color,
                   chapter = excluded.chapter,
                   updated = excluded.updated
                 WHERE annotation.user_id = excluded.user_id
                   AND annotation.book_id = excluded.book_id
                   AND excluded.updated > annotation.updated",
                stamp = iso(11)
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
                a.created,
                at
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn sync_deletion(&self, user: i64, id: &str, at: i64) -> Result<bool> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let gone = tx.execute(
            &format!(
                "DELETE FROM annotation WHERE id = ?1 AND user_id = ?2 AND updated <= {}",
                iso(3)
            ),
            params![id, user, at],
        )? > 0;
        if gone {
            tx.execute(
                &format!(
                    "UPDATE annotation_gone SET updated = {} WHERE id = ?1",
                    iso(2)
                ),
                params![id, at],
            )?;
        }
        tx.commit()?;
        Ok(gone)
    }

    pub fn sync_status(
        &self,
        user: i64,
        book: BookId,
        status: Option<ReadStatus>,
        rating: Option<u8>,
        at: i64,
    ) -> Result<bool> {
        let changed = self.conn()?.execute(
            &format!(
                "INSERT INTO book_status (user_id, book_id, status, rating, updated, finished)
                 VALUES (?1, ?2, ?3, NULLIF(?5, 0), {stamp}, CASE WHEN ?3 = 'read' THEN date({stamp}) END)
                 ON CONFLICT (user_id, book_id) DO UPDATE SET
                   finished = CASE WHEN excluded.status = 'read' THEN COALESCE(
                     CASE WHEN book_status.status = 'read' THEN book_status.finished END,
                     excluded.finished) END,
                   status = excluded.status,
                   rating = CASE WHEN ?5 = 0 THEN NULL ELSE COALESCE(excluded.rating, book_status.rating) END,
                   updated = excluded.updated
                 WHERE excluded.updated > book_status.updated",
                stamp = iso(4)
            ),
            params![user, book, status.map(ReadStatus::as_str), at, rating],
        )?;
        Ok(changed > 0)
    }

    pub fn sync_word(&self, user: i64, word: &Word) -> Result<bool> {
        let changed = self.conn()?.execute(
            "INSERT INTO word (user_id, word, book_id, before, after, looked, streak, due, updated, gone)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (user_id, word) DO UPDATE SET
               word = excluded.word,
               book_id = excluded.book_id,
               before = excluded.before,
               after = excluded.after,
               looked = excluded.looked,
               streak = excluded.streak,
               due = excluded.due,
               updated = excluded.updated,
               gone = excluded.gone
             WHERE excluded.updated > word.updated",
            params![
                user,
                word.word,
                word.book,
                word.before,
                word.after,
                word.looked,
                word.streak,
                word.due,
                word.updated,
                word.gone
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn sync_setting(&self, user: i64, name: &str, value: &str, at: i64) -> Result<()> {
        self.conn()?.execute(
            "INSERT INTO setting (user_id, name, value, updated) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (user_id, name) DO UPDATE SET value = excluded.value, updated = excluded.updated
             WHERE excluded.updated > setting.updated",
            params![user, name, value, at],
        )?;
        Ok(())
    }

    pub fn settings(&self, user: i64) -> Result<Vec<(String, String)>> {
        let conn = self.conn()?;
        let mut stmt =
            conn.prepare("SELECT name, value FROM setting WHERE user_id = ?1 ORDER BY name")?;
        let rows = stmt.query_map([user], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn changes(&self, user: i64, since: i64) -> Result<Changes> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let now: i64 = tx.query_row("SELECT n FROM revision", [], |r| r.get(0))?;
        let since = if since > now { 0 } else { since };

        let mut positions = tx
            .prepare(&format!(
                "SELECT book_id, device, format, position, progress, {AT}, MAX(rev) AS latest
                 FROM reading_state WHERE user_id = ?1
                 GROUP BY book_id, device HAVING latest > ?2 ORDER BY latest LIMIT ?3"
            ))?
            .query_map(params![user, since, POSITIONS as i64 + 1], |r| {
                Ok((r.get(6)?, read_at(r)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut notes = tx
            .prepare(&format!("{} LIMIT ?3", notes()))?
            .query_map(params![user, since, CHANGES as i64 + 1], note_change)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut statuses = tx
            .prepare(&format!(
                "SELECT book_id, status, rating, {AT}, rev FROM book_status
                 WHERE user_id = ?1 AND rev > ?2 ORDER BY rev LIMIT ?3"
            ))?
            .query_map(params![user, since, CHANGES as i64 + 1], |r| {
                let status = r.get::<_, Option<String>>(1)?;
                let change = StatusChange {
                    book: r.get(0)?,
                    status: status.as_deref().and_then(ReadStatus::parse),
                    rating: r.get(2)?,
                    at: r.get(3)?,
                };
                Ok((r.get(4)?, change))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut words = tx
            .prepare(
                "SELECT word, book_id, before, after, looked, streak, due, updated, gone, rev FROM word
                 WHERE user_id = ?1 AND rev > ?2 ORDER BY rev LIMIT ?3",
            )?
            .query_map(params![user, since, CHANGES as i64 + 1], word)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let ends = [
            cut(&mut positions, POSITIONS),
            cut(&mut notes, CHANGES),
            cut(&mut statuses, CHANGES),
            cut(&mut words, CHANGES),
        ];
        let end = ends.into_iter().flatten().min();
        let cursor = end.unwrap_or(now);
        Ok(Changes {
            positions: upto(positions, cursor),
            notes: upto(notes, cursor),
            statuses: upto(statuses, cursor),
            words: upto(words, cursor),
            cursor,
            more: end.is_some(),
        })
    }

    pub fn highlights_since(&self, user: i64, books: &HashMap<BookId, i64>) -> Result<Changes> {
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        let now: i64 = tx.query_row("SELECT n FROM revision", [], |r| r.get(0))?;
        let since = |at: i64| if at > now { 0 } else { at };
        let first = books.values().map(|at| since(*at)).min().unwrap_or(now);
        let mut found = Vec::new();
        let mut stmt = tx.prepare(&notes())?;
        let mut rows = stmt.query([user, first])?;
        while found.len() <= CHANGES
            && let Some(row) = rows.next()?
        {
            let (rev, change) = note_change(row)?;
            let marked = change
                .note
                .as_ref()
                .is_none_or(|a| a.kind == AnnotationKind::Highlight);
            if marked && books.get(&change.book).is_some_and(|at| rev > since(*at)) {
                found.push((rev, change));
            }
        }
        let end = cut(&mut found, CHANGES);
        let cursor = end.unwrap_or(now);
        Ok(Changes {
            notes: upto(found, cursor),
            cursor,
            more: end.is_some(),
            ..Changes::default()
        })
    }
}
