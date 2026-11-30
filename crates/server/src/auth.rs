use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::HeaderMap;
use axum::http::header::COOKIE;
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use tokio::time::Instant;

pub const NAME: &str = "shelfmark_session";
pub const LIFETIME: u64 = 30 * 24 * 60 * 60;
pub const PENALTY: Duration = Duration::from_secs(1);
pub const MIN_PASSWORD: usize = 12;
pub const MIN_PROXY_SECRET: usize = 32;
pub const PROXY_HEADER: &str = "x-shelfmark-proxy-secret";

pub enum Gate {
    Proxy(Option<Box<ProxySecret>>),
    Password(Box<Sessions>),
}

pub struct ProxySecret {
    key: hmac::Key,
    expected: hmac::Tag,
}

pub struct Sessions {
    secret: hmac::Key,
    expected: hmac::Tag,
    signing: hmac::Key,
    pub secure: bool,
    revocation: PathBuf,
    revoked: Mutex<u64>,
    next_try: Mutex<Instant>,
}

pub enum Attempt {
    Accepted,
    Wrong,
    Throttled(Duration),
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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

fn revoked(path: &Path) -> Result<u64, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text.trim().parse().unwrap_or_else(|_| now() + 1)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(err) => Err(format!("{}: {err}", path.display())),
    }
}

impl ProxySecret {
    pub fn new(secret: &str) -> Result<Self, String> {
        let key = hmac::Key::generate(hmac::HMAC_SHA256, &SystemRandom::new())
            .map_err(|_| "could not create a key for the proxy secret".to_string())?;
        let expected = hmac::sign(&key, secret.as_bytes());
        Ok(ProxySecret { key, expected })
    }

    fn matches(&self, headers: &HeaderMap) -> bool {
        headers.get(PROXY_HEADER).is_some_and(|value| {
            hmac::verify(&self.key, value.as_bytes(), self.expected.as_ref()).is_ok()
        })
    }
}

impl Sessions {
    pub fn new(
        secret: &[u8],
        password: &str,
        revocation: PathBuf,
        secure: bool,
    ) -> Result<Self, String> {
        let secret = hmac::Key::new(hmac::HMAC_SHA256, secret);
        let expected = hmac::sign(&secret, password.as_bytes());
        let signing = hmac::Key::new(hmac::HMAC_SHA256, expected.as_ref());
        Ok(Sessions {
            secret,
            expected,
            signing,
            secure,
            revoked: Mutex::new(revoked(&revocation)?),
            revocation,
            next_try: Mutex::new(Instant::now()),
        })
    }

    fn matches(&self, password: &str) -> bool {
        hmac::verify(&self.secret, password.as_bytes(), self.expected.as_ref()).is_ok()
    }

    pub fn attempt(&self, password: &str, from: &str) -> Attempt {
        let mut next_try = lock(&self.next_try);
        let now = Instant::now();
        if now < *next_try {
            return Attempt::Throttled(*next_try - now);
        }
        println!("sign-in attempt from {from}");
        if self.matches(password) {
            Attempt::Accepted
        } else {
            *next_try = now + PENALTY;
            Attempt::Wrong
        }
    }

    pub fn issue(&self, now: u64) -> String {
        let issued = now.max(*lock(&self.revoked) + 1).to_string();
        let tag = hmac::sign(&self.signing, issued.as_bytes());
        format!("{issued}.{}", hex(tag.as_ref()))
    }

    pub fn valid(&self, value: &str, now: u64) -> bool {
        let Some((issued, tag)) = value.split_once('.') else {
            return false;
        };
        let (Ok(at), Some(tag)) = (issued.parse::<u64>(), unhex(tag)) else {
            return false;
        };
        at > *lock(&self.revoked)
            && at.saturating_add(LIFETIME * 1000) > now
            && hmac::verify(&self.signing, issued.as_bytes(), &tag).is_ok()
    }

    pub fn revoke(&self, now: u64) -> Result<(), String> {
        let mut revoked = lock(&self.revoked);
        *revoked = now.max(*revoked);
        let tmp = self.revocation.with_extension("tmp");
        std::fs::write(&tmp, revoked.to_string())
            .and_then(|()| std::fs::rename(&tmp, &self.revocation))
            .map_err(|err| format!("{}: {err}", self.revocation.display()))
    }
}

impl Gate {
    pub fn allows(&self, headers: &HeaderMap) -> bool {
        match self {
            Gate::Proxy(None) => true,
            Gate::Proxy(Some(secret)) => secret.matches(headers),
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

    pub fn kind(&self) -> &'static str {
        match self {
            Gate::Proxy(_) => "proxy",
            Gate::Password(_) => "password",
        }
    }
}

pub fn cookie(value: &str, max_age: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{NAME}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}")
}
