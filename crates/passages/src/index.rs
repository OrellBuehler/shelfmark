use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::Result;
use crate::read::Section;
use crate::words::{joined, words};

const LAYOUT: i64 = 1;
const SCHEMA: &str = "
    CREATE TABLE books(
        id INTEGER PRIMARY KEY,
        format TEXT NOT NULL,
        modified TEXT NOT NULL,
        size INTEGER NOT NULL,
        written INTEGER NOT NULL,
        passages INTEGER NOT NULL
    );
    CREATE TABLE sections(
        id INTEGER PRIMARY KEY,
        book INTEGER NOT NULL,
        href TEXT NOT NULL,
        media_type TEXT NOT NULL,
        ink INTEGER NOT NULL,
        start REAL NOT NULL,
        span REAL NOT NULL,
        text BLOB NOT NULL
    );
    CREATE INDEX sections_book ON sections(book);
    CREATE TABLE passages(
        id INTEGER PRIMARY KEY,
        section INTEGER NOT NULL,
        start INTEGER NOT NULL,
        end INTEGER NOT NULL,
        ink INTEGER NOT NULL,
        chapter TEXT
    );
    CREATE INDEX passages_section ON passages(section);
    CREATE VIRTUAL TABLE words USING fts5(
        text, content='', contentless_delete=1, tokenize='ascii'
    );
    CREATE VIRTUAL TABLE terms USING fts5vocab(words, row);
";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub format: String,
    pub modified: String,
    pub size: i64,
    pub written: i64,
}

pub struct Index {
    write: Mutex<Connection>,
    pub(crate) read: Mutex<Connection>,
}

fn connect(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(conn)
}

fn prepare(path: &Path) -> Result<Option<Connection>> {
    let mut conn = connect(path)?;
    let layout: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if layout == 0 {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA)?;
        tx.pragma_update(None, "user_version", LAYOUT)?;
        tx.commit()?;
    }
    Ok((layout == 0 || layout == LAYOUT).then_some(conn))
}

pub fn remove(path: &Path) {
    for end in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(end);
        let _ = std::fs::remove_file(name);
    }
}

pub(crate) fn lock(conn: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    conn.lock().unwrap_or_else(PoisonError::into_inner)
}

fn pack(text: &str) -> Result<Vec<u8>> {
    let mut out = DeflateEncoder::new(Vec::new(), Compression::default());
    out.write_all(text.as_bytes())?;
    Ok(out.finish()?)
}

pub(crate) fn unpack(bytes: &[u8]) -> Result<String> {
    let mut text = String::new();
    DeflateDecoder::new(bytes).read_to_string(&mut text)?;
    Ok(text)
}

fn source(row: &Row) -> rusqlite::Result<Source> {
    Ok(Source {
        format: row.get(0)?,
        modified: row.get(1)?,
        size: row.get(2)?,
        written: row.get(3)?,
    })
}

fn forget(conn: &Connection, book: i64) -> Result<()> {
    let sections = "SELECT id FROM sections WHERE book = ?1";
    let passages = format!("SELECT id FROM passages WHERE section IN ({sections})");
    conn.execute(&format!("DELETE FROM words WHERE rowid IN ({passages})"), [book])?;
    conn.execute(&format!("DELETE FROM passages WHERE section IN ({sections})"), [book])?;
    conn.execute("DELETE FROM sections WHERE book = ?1", [book])?;
    conn.execute("DELETE FROM books WHERE id = ?1", [book])?;
    Ok(())
}

impl Index {
    pub fn open(path: &Path) -> Result<Index> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let write = match prepare(path) {
            Ok(Some(conn)) => conn,
            _ => {
                remove(path);
                prepare(path)?.ok_or(rusqlite::Error::InvalidQuery)?
            }
        };
        Ok(Index {
            write: Mutex::new(write),
            read: Mutex::new(connect(path)?),
        })
    }

    pub fn books(&self) -> Result<HashMap<i64, (Source, i64)>> {
        let conn = lock(&self.write);
        let mut rows =
            conn.prepare("SELECT format, modified, size, written, id, passages FROM books")?;
        let rows = rows.query_map([], |row| Ok((row.get(4)?, (source(row)?, row.get(5)?))))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn source(&self, book: i64) -> Result<Option<Source>> {
        let conn = lock(&self.write);
        let found = conn.query_row(
            "SELECT format, modified, size, written FROM books WHERE id = ?1",
            [book],
            source,
        );
        Ok(found.optional()?)
    }

    pub fn put(&self, book: i64, source: &Source, sections: &[Section]) -> Result<()> {
        let mut conn = lock(&self.write);
        let tx = conn.transaction()?;
        forget(&tx, book)?;
        let mut count = 0;
        for section in sections.iter().filter(|section| !section.passages.is_empty()) {
            let texts: Vec<&str> = section.passages.iter().map(|p| p.text.as_str()).collect();
            tx.prepare_cached(
                "INSERT INTO sections(book, href, media_type, ink, start, span, text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                book,
                section.href,
                section.media_type,
                section.ink as i64,
                section.start,
                section.span,
                pack(&texts.join("\n"))?,
            ])?;
            let id = tx.last_insert_rowid();
            let mut start = 0;
            for passage in &section.passages {
                let end = start + passage.text.len();
                tx.prepare_cached(
                    "INSERT INTO passages(section, start, end, ink, chapter)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )?
                .execute(params![
                    id,
                    start as i64,
                    end as i64,
                    passage.ink as i64,
                    passage.chapter,
                ])?;
                let row = tx.last_insert_rowid();
                tx.prepare_cached("INSERT INTO words(rowid, text) VALUES (?1, ?2)")?
                    .execute(params![row, joined(&words(&passage.text))])?;
                start = end + 1;
                count += 1;
            }
        }
        tx.execute(
            "INSERT INTO books(id, format, modified, size, written, passages)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                book,
                source.format,
                source.modified,
                source.size,
                source.written,
                count
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn touch(&self, book: i64, modified: &str) -> Result<()> {
        lock(&self.write).execute(
            "UPDATE books SET modified = ?2 WHERE id = ?1",
            params![book, modified],
        )?;
        Ok(())
    }

    pub fn forget(&self, book: i64) -> Result<()> {
        let mut conn = lock(&self.write);
        let tx = conn.transaction()?;
        forget(&tx, book)?;
        Ok(tx.commit()?)
    }
}
