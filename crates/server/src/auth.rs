use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::http::header::COOKIE;
use axum::http::{HeaderMap, HeaderName};
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use shelfmark_accounts::{Accounts, User, now};
use shelfmark_app::{Caller, Role};
use tokio::time::Instant;

pub const NAME: &str = "shelfmark_session";
pub const LIFETIME: u64 = 30 * 24 * 60 * 60;
pub const PENALTY: Duration = Duration::from_secs(1);
pub const MIN_PROXY_SECRET: usize = 32;
pub const PROXY_HEADER: &str = "x-shelfmark-proxy-secret";
pub const USER_HEADER: &str = "Remote-User";
pub const ADMIN_USER: &str = "admin";
const CODE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub enum Gate {
    Proxy(Box<Proxy>),
    Accounts(Box<Cookies>),
}

pub struct Proxy {
    accounts: Arc<Accounts>,
    secret: Option<Secret>,
    header: HeaderName,
    admin: String,
}

pub struct Secret {
    key: hmac::Key,
    expected: hmac::Tag,
}

pub struct Cookies {
    accounts: Arc<Accounts>,
    pub secure: bool,
    next_try: Mutex<HashMap<String, Instant>>,
    setup: Mutex<Option<Secret>>,
}

#[derive(Clone)]
pub struct Authed {
    pub user: User,
    pub session: String,
    pub first: bool,
    pub renew: Option<String>,
}

impl Authed {
    pub fn caller(&self) -> Caller {
        Caller {
            user: self.user.id,
            role: self.user.role,
        }
    }

    pub fn admin(&self) -> bool {
        self.user.role == Role::Admin
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work)
        .await
        .expect("a blocking task stopped")
}

pub fn setup_code() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "could not create a setup code".to_string())?;
    let letters: Vec<char> = bytes
        .iter()
        .map(|b| CODE_ALPHABET[usize::from(b & 31)] as char)
        .collect();
    Ok(letters
        .chunks(4)
        .map(|group| group.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-"))
}

fn squeeze(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

pub fn tokens(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix(NAME)?.strip_prefix('='))
        .map(str::to_string)
        .collect()
}

impl Secret {
    pub fn new(secret: &str) -> Result<Self, String> {
        let key = hmac::Key::generate(hmac::HMAC_SHA256, &SystemRandom::new())
            .map_err(|_| "could not create a key for the proxy secret".to_string())?;
        let expected = hmac::sign(&key, secret.as_bytes());
        Ok(Secret { key, expected })
    }

    fn check(&self, value: &[u8]) -> bool {
        hmac::verify(&self.key, value, self.expected.as_ref()).is_ok()
    }

    fn matches(&self, headers: &HeaderMap) -> bool {
        headers
            .get(PROXY_HEADER)
            .is_some_and(|value| self.check(value.as_bytes()))
    }
}

impl Proxy {
    async fn authenticate(&self, headers: &HeaderMap) -> Option<Authed> {
        if self.secret.as_ref().is_some_and(|s| !s.matches(headers)) {
            return None;
        }
        let name = std::str::from_utf8(headers.get(&self.header)?.as_bytes())
            .ok()?
            .to_string();
        let (accounts, admin) = (self.accounts.clone(), self.admin.clone());
        let found = blocking(move || accounts.proxy_user(&name, Some(&admin))).await;
        match found {
            Ok(found) => found.map(|(user, first)| Authed {
                user,
                session: String::new(),
                first,
                renew: None,
            }),
            Err(err) => {
                eprintln!("shelfmark-server: could not look up the proxy user: {err}");
                None
            }
        }
    }
}

impl Cookies {
    async fn authenticate(&self, headers: &HeaderMap) -> Option<Authed> {
        let tokens = tokens(headers);
        if tokens.is_empty() {
            return None;
        }
        let accounts = self.accounts.clone();
        let found = blocking(move || {
            tokens
                .into_iter()
                .find_map(|token| {
                    let signed = accounts.resolve(&token, now()).transpose()?;
                    Some(signed.map(|signed| (signed, token)))
                })
                .transpose()
        })
        .await;
        match found {
            Ok(found) => found.map(|(signed, token)| Authed {
                user: signed.user,
                session: signed.session,
                first: false,
                renew: signed.touched.then_some(token),
            }),
            Err(err) => {
                eprintln!("shelfmark-server: could not look up the session: {err}");
                None
            }
        }
    }

    pub fn enter(&self, from: &str, name: &str) -> Result<Vec<String>, Duration> {
        let keys = vec![
            format!("ip {from}"),
            format!("name {}", name.trim().to_lowercase()),
        ];
        let mut next_try = lock(&self.next_try);
        let at = Instant::now();
        next_try.retain(|_, until| *until > at);
        if let Some(wait) = keys
            .iter()
            .filter_map(|key| next_try.get(key))
            .map(|until| *until - at)
            .max()
        {
            return Err(wait);
        }
        for key in &keys {
            next_try.insert(key.clone(), at + PENALTY);
        }
        Ok(keys)
    }

    pub fn leave(&self, keys: &[String]) {
        let mut next_try = lock(&self.next_try);
        for key in keys {
            next_try.remove(key);
        }
    }

    pub fn open_for_setup(&self) -> bool {
        lock(&self.setup).is_some()
    }

    pub fn code_matches(&self, given: &str) -> bool {
        lock(&self.setup)
            .as_ref()
            .is_some_and(|code| code.check(squeeze(given).as_bytes()))
    }

    pub fn close_setup(&self) {
        *lock(&self.setup) = None;
    }
}

impl Gate {
    pub fn accounts(
        accounts: Arc<Accounts>,
        secure: bool,
        setup: Option<String>,
    ) -> Result<Self, String> {
        Ok(Gate::Accounts(Box::new(Cookies {
            accounts,
            secure,
            next_try: Mutex::new(HashMap::new()),
            setup: Mutex::new(setup.map(|code| Secret::new(&squeeze(&code))).transpose()?),
        })))
    }

    pub fn proxy(
        accounts: Arc<Accounts>,
        secret: Option<&str>,
        header: &str,
        admin: &str,
    ) -> Result<Self, String> {
        Ok(Gate::Proxy(Box::new(Proxy {
            accounts,
            secret: secret.map(Secret::new).transpose()?,
            header: HeaderName::from_bytes(header.as_bytes())
                .map_err(|_| format!("{header} is not a header name"))?,
            admin: admin.to_string(),
        })))
    }

    pub async fn authenticate(&self, headers: &HeaderMap) -> Option<Authed> {
        match self {
            Gate::Proxy(proxy) => proxy.authenticate(headers).await,
            Gate::Accounts(cookies) => cookies.authenticate(headers).await,
        }
    }

    pub fn users(&self) -> &Arc<Accounts> {
        match self {
            Gate::Proxy(proxy) => &proxy.accounts,
            Gate::Accounts(cookies) => &cookies.accounts,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Gate::Proxy(_) => "proxy",
            Gate::Accounts(_) => "accounts",
        }
    }

    pub fn setup(&self) -> bool {
        match self {
            Gate::Proxy(_) => false,
            Gate::Accounts(cookies) => cookies.open_for_setup(),
        }
    }
}

pub fn cookie(value: &str, max_age: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{NAME}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}")
}
