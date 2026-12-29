use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::http::header::{AUTHORIZATION, COOKIE};
use axum::http::{HeaderMap, HeaderName, HeaderValue};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use shelfmark_accounts::{Accounts, DeviceKind, User, now};
use shelfmark_app::{Caller, Role, Service};
use tokio::time::Instant;

use crate::factors::Ceremonies;

pub const NAME: &str = "shelfmark_session";
pub const LIFETIME: u64 = 30 * 24 * 60 * 60;
pub const PENALTY: Duration = Duration::from_secs(1);
pub const MIN_PROXY_SECRET: usize = 32;
pub const PROXY_HEADER: &str = "x-shelfmark-proxy-secret";
pub const USER_HEADER: &str = "Remote-User";
pub const ADMIN_USER: &str = "admin";
const MAX_TOKENS: usize = 2;
const CODE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub enum Gate {
    Proxy(Box<Proxy>),
    Accounts(Box<Cookies>),
}

pub struct Proxy {
    accounts: Arc<Accounts>,
    secret: Option<Secret>,
    header: HeaderName,
    admin: Option<String>,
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
    pub ceremonies: Ceremonies,
}

#[derive(Clone)]
pub struct Authed {
    pub user: User,
    pub session: String,
    pub renew: Option<String>,
}

#[derive(Clone)]
pub struct DeviceAuthed {
    pub user: User,
    pub device: i64,
    pub kindle: bool,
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

fn well_formed(token: &str) -> bool {
    token.len() == 64
        && token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn tokens(headers: &HeaderMap) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for token in headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix(NAME)?.strip_prefix('='))
        .filter(|token| well_formed(token))
    {
        if !found.iter().any(|seen| seen == token) {
            found.push(token.to_string());
            if found.len() == MAX_TOKENS {
                break;
            }
        }
    }
    found
}

fn device_token(headers: &HeaderMap, basic: bool) -> Option<String> {
    let value = single(headers, &AUTHORIZATION)?.to_str().ok()?;
    let (scheme, rest) = value.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        return Some(rest.trim().to_string());
    }
    if !basic || !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = String::from_utf8(BASE64.decode(rest.trim()).ok()?).ok()?;
    let (_, password) = decoded.split_once(':')?;
    Some(password.to_string())
}

fn single<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a HeaderValue> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    (values.next().is_none() && !value.as_bytes().is_empty()).then_some(value)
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
        single(headers, &HeaderName::from_static(PROXY_HEADER))
            .is_some_and(|value| self.check(value.as_bytes()))
    }
}

impl Proxy {
    async fn authenticate(&self, headers: &HeaderMap) -> Option<Authed> {
        if self.secret.as_ref().is_some_and(|s| !s.matches(headers)) {
            return None;
        }
        let name = std::str::from_utf8(single(headers, &self.header)?.as_bytes())
            .ok()?
            .to_string();
        let (accounts, admin) = (self.accounts.clone(), self.admin.clone());
        let found = blocking(move || accounts.proxy_user(&name, admin.as_deref())).await;
        match found {
            Ok(found) => found.map(|user| Authed {
                user,
                session: String::new(),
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
            let mut live = Vec::new();
            for token in tokens {
                if let Some(signed) = accounts.resolve(&token, now())? {
                    live.push((signed, token));
                }
            }
            Ok::<_, shelfmark_accounts::Error>(match live.len() {
                1 => live.pop(),
                _ => None,
            })
        })
        .await;
        match found {
            Ok(found) => found.map(|(signed, token)| Authed {
                user: signed.user,
                session: signed.session,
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
            ceremonies: Ceremonies::default(),
        })))
    }

    pub fn proxy(
        accounts: Arc<Accounts>,
        secret: Option<&str>,
        header: &str,
        admin: Option<&str>,
    ) -> Result<Self, String> {
        Ok(Gate::Proxy(Box::new(Proxy {
            accounts,
            secret: secret.map(Secret::new).transpose()?,
            header: HeaderName::from_bytes(header.as_bytes())
                .map_err(|_| format!("{header} is not a header name"))?,
            admin: admin.map(str::to_string),
        })))
    }

    pub async fn authenticate(&self, headers: &HeaderMap) -> Option<Authed> {
        match self {
            Gate::Proxy(proxy) => proxy.authenticate(headers).await,
            Gate::Accounts(cookies) => cookies.authenticate(headers).await,
        }
    }

    pub async fn device(&self, headers: &HeaderMap, basic: bool) -> Option<DeviceAuthed> {
        if let Gate::Proxy(proxy) = self
            && proxy.secret.as_ref().is_some_and(|s| !s.matches(headers))
        {
            return None;
        }
        let token = device_token(headers, basic)?;
        self.device_by_token(headers, token).await
    }

    pub async fn device_by_token(
        &self,
        headers: &HeaderMap,
        token: String,
    ) -> Option<DeviceAuthed> {
        if let Gate::Proxy(proxy) = self
            && proxy.secret.as_ref().is_some_and(|s| !s.matches(headers))
        {
            return None;
        }
        let accounts = self.users().clone();
        match blocking(move || accounts.resolve_device(&token, now())).await {
            Ok(found) => found.map(|linked| DeviceAuthed {
                user: linked.user,
                device: linked.device.id,
                kindle: linked.device.kind == DeviceKind::Kindle,
            }),
            Err(err) => {
                eprintln!("shelfmark-server: could not look up the device: {err}");
                None
            }
        }
    }

    pub fn trusts(&self, headers: &HeaderMap) -> bool {
        match self {
            Gate::Proxy(proxy) => proxy.secret.as_ref().is_none_or(|s| s.matches(headers)),
            Gate::Accounts(_) => true,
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

pub fn adopt(accounts: &Accounts, service: &Service) -> Result<bool, String> {
    if accounts.adopted().map_err(|err| err.to_string())? {
        return Ok(true);
    }
    let Some(admin) = accounts.adopter().map_err(|err| err.to_string())? else {
        return Ok(false);
    };
    service.reassign(0, admin.id)?;
    accounts.mark_adopted().map_err(|err| err.to_string())?;
    Ok(true)
}

pub async fn adopt_now(accounts: &Arc<Accounts>, service: &Service) -> bool {
    let (accounts, service) = (accounts.clone(), service.clone());
    match blocking(move || adopt(&accounts, &service)).await {
        Ok(done) => done,
        Err(err) => {
            eprintln!(
                "shelfmark-server: could not hand the existing reading data to the admin yet, will try again: {err}"
            );
            false
        }
    }
}

pub fn cookie(value: &str, max_age: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{NAME}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}")
}
