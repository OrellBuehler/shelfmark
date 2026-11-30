use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::HeaderMap;
use axum::http::header::COOKIE;
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};

pub const NAME: &str = "shelfmark_session";
pub const LIFETIME: u64 = 30 * 24 * 60 * 60;
pub const PENALTY: Duration = Duration::from_secs(1);

pub enum Gate {
    Proxy,
    Password(Box<Sessions>),
}

pub struct Sessions {
    secret: hmac::Key,
    expected: hmac::Tag,
    signing: hmac::Key,
    pub turn: tokio::sync::Mutex<()>,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

pub fn secret(path: &Path) -> Result<Vec<u8>, String> {
    let fail = |err: std::io::Error| format!("{}: {err}", path.display());
    match std::fs::read(path) {
        Ok(bytes) if bytes.len() >= 32 => return Ok(bytes),
        Ok(_) => {
            return Err(format!(
                "{} is too short; delete it to create a new one",
                path.display()
            ));
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(fail(err)),
    }
    let mut bytes = vec![0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "could not create a session secret".to_string())?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(fail)?;
    file.write_all(&bytes).map_err(fail)?;
    file.sync_all().map_err(fail)?;
    Ok(bytes)
}

impl Sessions {
    pub fn new(secret: &[u8], password: &str) -> Self {
        let secret = hmac::Key::new(hmac::HMAC_SHA256, secret);
        let expected = hmac::sign(&secret, password.as_bytes());
        let signing = hmac::Key::new(hmac::HMAC_SHA256, expected.as_ref());
        Sessions {
            secret,
            expected,
            signing,
            turn: tokio::sync::Mutex::new(()),
        }
    }

    pub fn matches(&self, password: &str) -> bool {
        hmac::verify(&self.secret, password.as_bytes(), self.expected.as_ref()).is_ok()
    }

    pub fn issue(&self, now: u64) -> String {
        let expiry = (now + LIFETIME).to_string();
        let tag = hmac::sign(&self.signing, expiry.as_bytes());
        format!("{expiry}.{}", hex(tag.as_ref()))
    }

    pub fn valid(&self, value: &str, now: u64) -> bool {
        let Some((expiry, tag)) = value.split_once('.') else {
            return false;
        };
        let (Ok(at), Some(tag)) = (expiry.parse::<u64>(), unhex(tag)) else {
            return false;
        };
        at > now && hmac::verify(&self.signing, expiry.as_bytes(), &tag).is_ok()
    }
}

impl Gate {
    pub fn allows(&self, headers: &HeaderMap) -> bool {
        match self {
            Gate::Proxy => true,
            Gate::Password(sessions) => {
                let now = now();
                headers
                    .get_all(COOKIE)
                    .iter()
                    .filter_map(|v| v.to_str().ok())
                    .flat_map(|v| v.split(';'))
                    .filter_map(|pair| pair.trim().strip_prefix(NAME)?.strip_prefix('='))
                    .any(|value| sessions.valid(value, now))
            }
        }
    }
}

pub fn https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .is_some_and(|proto| proto.trim().eq_ignore_ascii_case("https"))
}

pub fn cookie(value: &str, max_age: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{NAME}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}")
}
