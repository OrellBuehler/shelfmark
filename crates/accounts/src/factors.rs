use ring::hmac;
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use crate::{Accounts, Error, Result, User, clean, find, key, matches, random, user};

const SECRET: usize = 20;
const STEP: i64 = 30 * 1000;
const FREE_TRIES: i64 = 5;
const FIRST_LOCK: i64 = 30 * 1000;
const LONGEST_LOCK: i64 = 60 * 60 * 1000;
const RECOVERY_LENGTH: usize = 12;
const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
pub const CODE_LENGTH: usize = 6;
pub const RECOVERY_CODES: usize = 10;
pub const MAX_PASSKEYS: i64 = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Refused,
    NeedsCode,
    WrongCode,
    UsedCode,
    Locked(i64),
    Open(User),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Factors {
    pub totp: bool,
    pub recovery_codes: i64,
    pub passkeys: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passkey {
    pub id: i64,
    pub name: String,
    pub site: String,
    pub created: i64,
    pub last_used: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presented {
    pub id: i64,
    pub site: String,
    pub credential: String,
    pub handle: [u8; 16],
    pub user: User,
}

struct Totp {
    secret: Vec<u8>,
    enabled: bool,
    last_step: i64,
    failures: i64,
    locked_until: i64,
}

enum Match {
    Fresh(i64),
    Used,
    None,
}

pub fn base32(bytes: &[u8]) -> String {
    let mut text = String::new();
    for chunk in bytes.chunks(5) {
        let mut block = [0u8; 5];
        block[..chunk.len()].copy_from_slice(chunk);
        let bits = block
            .iter()
            .fold(0u64, |all, byte| (all << 8) | u64::from(*byte));
        for i in 0..(chunk.len() * 8).div_ceil(5) {
            text.push(BASE32[(bits >> (35 - 5 * i)) as usize & 31] as char);
        }
    }
    text
}

pub fn totp_code(secret: &[u8], at: i64) -> String {
    code_of(secret, at.div_euclid(STEP))
}

fn code_of(secret: &[u8], step: i64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let tag = tag.as_ref();
    let at = usize::from(tag[tag.len() - 1] & 15);
    let number = u32::from_be_bytes([tag[at] & 127, tag[at + 1], tag[at + 2], tag[at + 3]]);
    format!("{:06}", number % 1_000_000)
}

fn plain(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn recovery_code() -> Result<String> {
    let bytes = random()?;
    let letters: Vec<char> = bytes[..RECOVERY_LENGTH]
        .iter()
        .map(|byte| crate::TOKEN_ALPHABET[usize::from(byte & 31)] as char)
        .collect();
    Ok(letters
        .chunks(4)
        .map(|group| group.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-"))
}

fn new_recovery_codes(conn: &Connection, user: i64) -> Result<Vec<String>> {
    conn.execute("DELETE FROM recovery_code WHERE user_id = ?1", [user])?;
    let codes = (0..RECOVERY_CODES)
        .map(|_| recovery_code())
        .collect::<Result<Vec<_>>>()?;
    for code in &codes {
        conn.execute(
            "INSERT INTO recovery_code (user_id, code_hash) VALUES (?1, ?2)",
            params![user, key(&plain(code))],
        )?;
    }
    Ok(codes)
}

fn totp(conn: &Connection, user: i64) -> Result<Option<Totp>> {
    Ok(conn
        .query_row(
            "SELECT secret, enabled, last_step, failures, locked_until FROM totp
             WHERE user_id = ?1",
            [user],
            |r| {
                Ok(Totp {
                    secret: r.get(0)?,
                    enabled: r.get(1)?,
                    last_step: r.get(2)?,
                    failures: r.get(3)?,
                    locked_until: r.get(4)?,
                })
            },
        )
        .optional()?)
}

impl Totp {
    fn find(&self, code: &str, now: i64) -> Match {
        let current = now.div_euclid(STEP);
        let found = [current, current - 1, current + 1]
            .into_iter()
            .find(|step| code_of(&self.secret, *step) == code);
        match found {
            Some(step) if step > self.last_step => Match::Fresh(step),
            Some(_) => Match::Used,
            None => Match::None,
        }
    }
}

fn passkey(r: &Row) -> rusqlite::Result<Passkey> {
    Ok(Passkey {
        id: r.get(0)?,
        name: r.get(1)?,
        site: r.get(2)?,
        created: r.get(3)?,
        last_used: r.get(4)?,
    })
}

pub(crate) fn forget(conn: &Connection, user: i64) -> Result<()> {
    for table in ["totp", "recovery_code", "passkey"] {
        conn.execute(&format!("DELETE FROM {table} WHERE user_id = ?1"), [user])?;
    }
    Ok(())
}

impl Accounts {
    pub(crate) fn recognise(&self, name: &str, password: &str) -> Result<Option<User>> {
        let found = self
            .conn()
            .query_row(
                &format!(
                    "SELECT {}, password_hash FROM users WHERE name = ?1",
                    crate::USER
                ),
                [name.trim()],
                |r| Ok((user(r, 0)?, r.get::<_, Option<String>>(6)?)),
            )
            .optional()?;
        let stored = found
            .as_ref()
            .and_then(|(_, hash)| hash.as_deref())
            .unwrap_or(&self.dummy);
        let right = matches(password, stored);
        Ok(match found {
            Some((user, Some(_))) if right && !user.disabled => Some(user),
            _ => None,
        })
    }

    pub fn enter(&self, name: &str, password: &str, code: Option<&str>, now: i64) -> Result<Entry> {
        match self.recognise(name, password)? {
            Some(user) => self.second(user, code, now),
            None => Ok(Entry::Refused),
        }
    }

    pub(crate) fn second(&self, user: User, code: Option<&str>, now: i64) -> Result<Entry> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(totp) = totp(&tx, user.id)?.filter(|totp| totp.enabled) else {
            return Ok(Entry::Open(user));
        };
        let code = plain(code.unwrap_or_default());
        if code.is_empty() {
            return Ok(Entry::NeedsCode);
        }
        let recovered = code.len() == RECOVERY_LENGTH
            && tx.execute(
                "DELETE FROM recovery_code WHERE user_id = ?1 AND code_hash = ?2",
                params![user.id, key(&code)],
            )? > 0;
        let step = if recovered {
            totp.last_step
        } else if totp.locked_until > now {
            return Ok(Entry::Locked(totp.locked_until - now));
        } else {
            match totp.find(&code, now) {
                Match::Fresh(step) => step,
                Match::Used => return Ok(Entry::UsedCode),
                Match::None => {
                    let failures = totp.failures + 1;
                    let lock = match failures - FREE_TRIES {
                        ..0 => 0,
                        over => (FIRST_LOCK << over.min(20)).min(LONGEST_LOCK),
                    };
                    tx.execute(
                        "UPDATE totp SET failures = ?2, locked_until = ?3 WHERE user_id = ?1",
                        params![user.id, failures, now + lock],
                    )?;
                    tx.commit()?;
                    return Ok(Entry::WrongCode);
                }
            }
        };
        tx.execute(
            "UPDATE totp SET last_step = ?2, failures = 0, locked_until = 0 WHERE user_id = ?1",
            params![user.id, step],
        )?;
        tx.commit()?;
        Ok(Entry::Open(user))
    }

    pub fn has_password(&self, user: i64, password: &str) -> Result<bool> {
        let stored: Option<String> = self
            .conn()
            .query_row(
                "SELECT password_hash FROM users WHERE id = ?1",
                [user],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Missing)?;
        match stored {
            Some(stored) => Ok(matches(password, &stored)),
            None => Err(Error::Invalid("This account has no password".into())),
        }
    }

    pub fn factors(&self, user: i64) -> Result<Factors> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM totp WHERE user_id = ?1 AND enabled = 1),
                    (SELECT COUNT(*) FROM recovery_code WHERE user_id = ?1),
                    (SELECT COUNT(*) FROM passkey WHERE user_id = ?1)",
            [user],
            |r| {
                Ok(Factors {
                    totp: r.get(0)?,
                    recovery_codes: r.get(1)?,
                    passkeys: r.get(2)?,
                })
            },
        )?)
    }

    pub fn start_totp(&self, user: i64) -> Result<String> {
        let secret = &random()?[..SECRET];
        let stored = self.conn().execute(
            "INSERT INTO totp (user_id, secret) VALUES (?1, ?2)
             ON CONFLICT (user_id) DO UPDATE SET secret = excluded.secret WHERE enabled = 0",
            params![user, secret],
        )?;
        if stored == 0 {
            return Err(Error::Conflict(
                "Two-factor authentication is already on".into(),
            ));
        }
        Ok(base32(secret))
    }

    pub fn confirm_totp(&self, user: i64, code: &str, now: i64) -> Result<Option<Vec<String>>> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(totp) = totp(&tx, user)?.filter(|totp| !totp.enabled) else {
            return Err(Error::Conflict(
                "There is no authenticator app to confirm. Start again.".into(),
            ));
        };
        let Match::Fresh(step) = totp.find(&plain(code), now) else {
            return Ok(None);
        };
        tx.execute(
            "UPDATE totp SET enabled = 1, last_step = ?2 WHERE user_id = ?1",
            params![user, step],
        )?;
        let codes = new_recovery_codes(&tx, user)?;
        tx.commit()?;
        Ok(Some(codes))
    }

    pub fn remove_totp(&self, user: i64) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM totp WHERE user_id = ?1", [user])?;
        tx.execute("DELETE FROM recovery_code WHERE user_id = ?1", [user])?;
        tx.commit()?;
        Ok(())
    }

    pub fn renew_recovery_codes(&self, user: i64) -> Result<Vec<String>> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if totp(&tx, user)?.is_none_or(|totp| !totp.enabled) {
            return Err(Error::Conflict("Two-factor authentication is off".into()));
        }
        let codes = new_recovery_codes(&tx, user)?;
        tx.commit()?;
        Ok(codes)
    }

    pub fn handle(&self, user: i64) -> Result<[u8; 16]> {
        let mut fresh = [0u8; 16];
        fresh.copy_from_slice(&random()?[..16]);
        Ok(self
            .conn()
            .query_row(
                "UPDATE users SET handle = COALESCE(handle, ?2) WHERE id = ?1 RETURNING handle",
                params![user, fresh],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Missing)?)
    }

    pub fn passkeys(&self, user: i64) -> Result<Vec<Passkey>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, name, site, created, last_used FROM passkey WHERE user_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([user], passkey)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn credential_ids(&self, user: i64, site: &str) -> Result<Vec<Vec<u8>>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT credential_id FROM passkey WHERE user_id = ?1 AND site = ?2")?;
        let rows = stmt.query_map(params![user, site], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_passkey(
        &self,
        user: i64,
        name: &str,
        site: &str,
        credential_id: &[u8],
        credential: &str,
        now: i64,
    ) -> Result<Passkey> {
        let name = clean(name)?;
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if find(&tx, user)?.is_none() {
            return Err(Error::Missing);
        }
        let owned: i64 = tx.query_row(
            "SELECT COUNT(*) FROM passkey WHERE user_id = ?1",
            [user],
            |r| r.get(0),
        )?;
        if owned >= MAX_PASSKEYS {
            return Err(Error::Conflict(format!(
                "An account has at most {MAX_PASSKEYS} passkeys"
            )));
        }
        let added = tx
            .query_row(
                "INSERT INTO passkey (user_id, name, site, credential_id, credential, created)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT (credential_id) DO NOTHING
                 RETURNING id, name, site, created, last_used",
                params![user, name, site, credential_id, credential, now],
                passkey,
            )
            .optional()?
            .ok_or_else(|| Error::Conflict("This passkey is already in use".into()))?;
        tx.commit()?;
        Ok(added)
    }

    pub fn present(&self, credential_id: &[u8]) -> Result<Option<Presented>> {
        let found = self
            .conn()
            .query_row(
                "SELECT u.id, u.name, u.role, u.disabled, u.created, u.password_hash IS NOT NULL,
                        u.handle, p.id, p.site, p.credential
                 FROM passkey p JOIN users u ON u.id = p.user_id WHERE p.credential_id = ?1",
                [credential_id],
                |r| {
                    Ok(Presented {
                        user: user(r, 0)?,
                        handle: r.get(6)?,
                        id: r.get(7)?,
                        site: r.get(8)?,
                        credential: r.get(9)?,
                    })
                },
            )
            .optional()?;
        Ok(found.filter(|found| !found.user.disabled))
    }

    pub fn used_passkey(&self, id: i64, credential: &str, now: i64) -> Result<bool> {
        let changed = self.conn().execute(
            "UPDATE passkey SET credential = ?2, last_used = ?3 WHERE id = ?1",
            params![id, credential, now],
        )?;
        Ok(changed > 0)
    }

    pub fn remove_passkey(&self, user: i64, id: i64) -> Result<bool> {
        let removed = self.conn().execute(
            "DELETE FROM passkey WHERE user_id = ?1 AND id = ?2",
            params![user, id],
        )?;
        Ok(removed > 0)
    }

    pub fn reset_factors(&self, user: i64) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if find(&tx, user)?.is_none() {
            return Err(Error::Missing);
        }
        forget(&tx, user)?;
        tx.execute("DELETE FROM sessions WHERE user_id = ?1", [user])?;
        tx.commit()?;
        Ok(())
    }
}
