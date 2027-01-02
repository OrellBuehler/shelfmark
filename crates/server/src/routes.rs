use std::any::Any;
use std::collections::HashMap;
use std::io::SeekFrom;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Query, RawQuery, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE,
    ETAG, IF_NONE_MATCH, REFERRER_POLICY, RETRY_AFTER, SET_COOKIE, USER_AGENT, WWW_AUTHENTICATE,
    X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, delete, get, patch, post, put};
use axum::{Extension, Router};
use axum::{Json, extract::Path as Params};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::StreamExt;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shelfmark_accounts::{
    Accounts, Device, DeviceKind, Entry, Error as AccountsError, Factors, MAX_SCREEN, MAX_SYNCS,
    MAX_WALLPAPER, Patch, User, now,
};
use shelfmark_app::jobs::Started;
use shelfmark_app::openapi::later;
use shelfmark_app::{
    Browse, DeviceCall, DeviceCondition, DeviceReport, DeviceSync, Grouping, MetaRequest,
    NEEDS_ADMIN, Role, Service,
};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tower::util::MapRequestLayer;
use tower::{Layer, ServiceExt};
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::timeout::{RequestBodyTimeoutLayer, TimeoutLayer};

use crate::auth::{self, Authed, DeviceAuthed, Gate, LIFETIME, blocking};
use crate::eink;
use crate::factors;
use crate::log;
use crate::look;
use crate::mcp;
use crate::opds;
use crate::profiles;

const COVER_WIDTHS: &[u32] = &[120, 240, 400, 600, 800, 1200];
const LOGIN_LIMIT: usize = 4096;
const PASSKEY_LIMIT: usize = 64 * 1024;
const DEVICE_LIMIT: usize = 1 << 20;
const FILES_LIMIT: usize = 4 << 20;
const QUICK: Duration = Duration::from_secs(30);
const ADOPT_RETRY: Duration = Duration::from_secs(30);
const MEMBER_UPLOAD: u64 = 1 << 20;
const BODY_IDLE: Duration = Duration::from_secs(60);
const SANDBOX: &str = "sandbox; default-src 'none'";
const EINK: &str =
    "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'";
const IMMUTABLE: &str = "public, max-age=31536000, immutable";
pub(crate) const PRIVATE_IMMUTABLE: &str = "private, max-age=31536000, immutable";
const PRIVATE_REVALIDATE: &str = "private, no-cache";

#[derive(Clone)]
pub struct Server {
    pub(crate) service: Service,
    gate: Arc<Gate>,
    static_dir: PathBuf,
    csp: HeaderValue,
    max_upload: u64,
    adoption: Arc<Adoption>,
}

struct Adoption {
    done: AtomicBool,
    tried: Mutex<Option<Instant>>,
}

impl Adoption {
    fn due(&self) -> bool {
        if self.done.load(Ordering::Relaxed) {
            return false;
        }
        let mut tried = self.tried.lock().unwrap_or_else(PoisonError::into_inner);
        if tried.is_some_and(|at| at.elapsed() < ADOPT_RETRY) {
            return false;
        }
        *tried = Some(Instant::now());
        true
    }
}

impl Server {
    pub fn new(service: Service, gate: Gate, static_dir: &Path, max_upload: u64) -> Self {
        let index = std::fs::read_to_string(static_dir.join("index.html")).unwrap_or_default();
        let done = gate.users().adopted().unwrap_or(false);
        service.link_devices(gate.users().clone());
        Server {
            service,
            gate: Arc::new(gate),
            static_dir: static_dir.to_path_buf(),
            csp: HeaderValue::from_str(&csp(&index)).expect("the policy is plain ASCII"),
            max_upload,
            adoption: Arc::new(Adoption {
                done: AtomicBool::new(done),
                tried: Mutex::new(None),
            }),
        }
    }

    async fn adopt(&self) {
        if auth::adopt_now(self.gate.users(), &self.service).await {
            self.adoption.done.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn users(&self) -> &Arc<Accounts> {
        self.gate.users()
    }

    pub(crate) fn gate(&self) -> &Arc<Gate> {
        &self.gate
    }

    pub(crate) fn trusts(&self, headers: &HeaderMap) -> bool {
        self.gate.trusts(headers)
    }

    async fn caller(&self, headers: &HeaderMap) -> Option<Authed> {
        let authed = self.gate.authenticate(headers).await?;
        if authed.admin() && self.adoption.due() {
            self.adopt().await;
        }
        Some(authed)
    }
}

pub(crate) struct Denied(Box<Response>);

pub(crate) type Reply = Result<Response, Denied>;

impl From<Response> for Denied {
    fn from(response: Response) -> Self {
        Denied(Box::new(response))
    }
}

impl IntoResponse for Denied {
    fn into_response(self) -> Response {
        *self.0
    }
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct Setup {
    code: String,
    name: String,
    password: String,
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct Credentials {
    name: String,
    password: String,
    code: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PasswordChange")]
pub(crate) struct Change {
    current: String,
    password: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "UserRole")]
enum Kind {
    Admin,
    Member,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct Session {
    authenticated: bool,
    auth: &'static str,
    version: &'static str,
    setup: bool,
    user: Option<SessionUser>,
}

#[derive(Serialize, JsonSchema)]
struct SessionUser {
    id: i64,
    name: String,
    role: Kind,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SignIn {
    id: String,
    created: i64,
    last_seen: i64,
    agent: String,
    current: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(transform = later(["twoFactor", "passkeys"]))]
pub(crate) struct Account {
    id: i64,
    name: String,
    role: Kind,
    disabled: bool,
    created: i64,
    has_password: bool,
    two_factor: bool,
    passkeys: i64,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct Uploaded {
    token: String,
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct NewUser {
    name: String,
    password: Option<String>,
    role: Kind,
}

#[derive(Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
enum Reader {
    #[default]
    Kindle,
    Koreader,
}

#[derive(Deserialize)]
struct Client {
    server: String,
    token: String,
    #[serde(default)]
    kind: Reader,
}

const PLUGIN: &str = "shelfmark.koplugin";
const PLUGIN_FILES: [(&str, &str, u32); 13] = [
    (
        "_meta.lua",
        include_str!("../kindle/shelfmark.koplugin/_meta.lua"),
        0o644,
    ),
    (
        "main.lua",
        include_str!("../kindle/shelfmark.koplugin/main.lua"),
        0o644,
    ),
    (
        "shelfmark_files.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_files.lua"),
        0o644,
    ),
    (
        "shelfmark_shelves.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_shelves.lua"),
        0o644,
    ),
    (
        "shelfmark_browser.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_browser.lua"),
        0o644,
    ),
    (
        "shelfmark_log.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_log.lua"),
        0o644,
    ),
    (
        "shelfmark_notes.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_notes.lua"),
        0o644,
    ),
    (
        "shelfmark_positions.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_positions.lua"),
        0o644,
    ),
    (
        "shelfmark_ratings.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_ratings.lua"),
        0o644,
    ),
    (
        "shelfmark_words.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_words.lua"),
        0o644,
    ),
    (
        "shelfmark_screens.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_screens.lua"),
        0o644,
    ),
    (
        "shelfmark_dictionaries.lua",
        include_str!("../kindle/shelfmark.koplugin/shelfmark_dictionaries.lua"),
        0o644,
    ),
    (
        "README.txt",
        include_str!("../kindle/shelfmark.koplugin/README.txt"),
        0o644,
    ),
];

const CLIENT: &str = "shelfmark-sync";
const CLIENT_FILES: [(&str, &str, u32); 5] = [
    (
        "config.xml",
        include_str!("../kindle/shelfmark-sync/config.xml"),
        0o644,
    ),
    (
        "menu.json",
        include_str!("../kindle/shelfmark-sync/menu.json"),
        0o644,
    ),
    (
        "README.txt",
        include_str!("../kindle/shelfmark-sync/README.txt"),
        0o644,
    ),
    (
        "bin/sync.sh",
        include_str!("../kindle/shelfmark-sync/bin/sync.sh"),
        0o755,
    ),
    (
        "bin/daemon.sh",
        include_str!("../kindle/shelfmark-sync/bin/daemon.sh"),
        0o755,
    ),
];

#[derive(Deserialize)]
struct NewDevice {
    name: String,
    kind: Reader,
}

#[derive(Deserialize)]
struct Rename {
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "UserChange")]
pub(crate) struct Edit {
    role: Option<Kind>,
    disabled: Option<bool>,
    password: Option<String>,
}

impl Kind {
    fn role(&self) -> Role {
        match self {
            Kind::Admin => Role::Admin,
            Kind::Member => Role::Member,
        }
    }
}

pub fn csp(index: &str) -> String {
    let mut hashes = String::new();
    let mut rest = index;
    while let Some(at) = rest.find("<script") {
        let tag = &rest[at..];
        let Some(open) = tag.find('>') else {
            break;
        };
        let body = &tag[open + 1..];
        let Some(close) = body.find("</script>") else {
            break;
        };
        if !tag[..open].contains("src=") {
            let digest = ring::digest::digest(&ring::digest::SHA256, &body.as_bytes()[..close]);
            hashes.push_str(&format!(" 'sha256-{}'", BASE64.encode(digest)));
        }
        rest = &body[close..];
    }
    format!(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'{hashes}; \
         style-src 'self' 'unsafe-inline' blob:; img-src 'self' blob: data: https:; \
         font-src 'self' blob: data:; media-src 'self' blob:; connect-src 'self' blob: data:; \
         frame-src 'self' blob:; worker-src 'self' blob:; object-src 'none'; base-uri 'self'; \
         form-action 'self'"
    )
}

pub fn router(server: Server) -> Router {
    let compressed = Router::new()
        .route("/api/rpc/{op}", post(rpc))
        .route("/api/jobs", get(jobs))
        .route("/api/jobs/{key}", get(job).post(start_job))
        .fallback(static_files)
        .layer(CompressionLayer::new());
    let app = Router::new()
        .route("/api/session", get(session))
        .route(
            "/api/setup",
            post(setup).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/login",
            post(login).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/api/login/passkey/start", post(factors::start_sign_in))
        .route(
            "/api/login/passkey",
            post(factors::sign_in).layer(DefaultBodyLimit::max(PASSKEY_LIMIT)),
        )
        .route(
            "/api/login/app",
            post(factors::sign_app_in).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/api/login/app/start", post(factors::start_app))
        .route(
            "/api/login/app/passkey",
            post(factors::let_app_in).layer(DefaultBodyLimit::max(PASSKEY_LIMIT)),
        )
        .route("/api/logout", post(logout))
        .route("/api/account/sign-in-methods", get(factors::show))
        .route(
            "/api/account/two-factor",
            post(factors::start_two_factor).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/account/two-factor/confirm",
            post(factors::confirm_two_factor).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/account/two-factor/remove",
            post(factors::remove_two_factor).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/account/recovery-codes",
            post(factors::renew_recovery_codes).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/account/passkeys/start",
            post(factors::start_passkey).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/account/passkeys",
            post(factors::add_passkey).layer(DefaultBodyLimit::max(PASSKEY_LIMIT)),
        )
        .route(
            "/api/account/passkeys/{id}",
            delete(factors::remove_passkey),
        )
        .route(
            "/api/account/password",
            post(change_password).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/api/account/sessions", get(own_sessions))
        .route("/api/account/sessions/{id}", delete(revoke_session))
        .route(
            "/api/users",
            get(users)
                .post(create_user)
                .layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/users/{id}",
            patch(update_user)
                .delete(delete_user)
                .layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/api/users/{id}/sign-in-methods", delete(factors::reset))
        .route(
            "/api/account/devices",
            post(add_device).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/account/devices/client",
            post(device_client).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/api/account/devices/plugin", get(plugin_latest))
        .route(
            "/api/account/devices/{id}/profile",
            put(profiles::assign).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/account/profiles",
            get(profiles::list)
                .post(profiles::create)
                .layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route(
            "/api/account/profiles/{id}",
            put(profiles::update)
                .delete(profiles::remove)
                .layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route(
            "/api/account/wallpapers",
            post(profiles::upload).layer(DefaultBodyLimit::max(MAX_WALLPAPER + 1024)),
        )
        .route(
            "/api/account/wallpapers/{id}",
            get(profiles::picture).delete(profiles::discard),
        )
        .route(
            "/api/account/tokens",
            get(mcp::tokens)
                .post(mcp::create_token)
                .layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/api/account/tokens/{id}", delete(mcp::remove_token))
        .route("/api/device/settings", get(profiles::device_settings))
        .route(
            "/api/device/settings/applied",
            post(profiles::device_applied).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/api/device/wallpapers/{id}", get(profiles::device_picture))
        .route(
            "/api/account/devices/{id}",
            patch(rename_device)
                .delete(remove_device)
                .layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/api/account/devices/{id}/token", post(renew_token))
        .route("/api/account/devices/{id}/syncs", get(device_syncs))
        .route("/api/account/devices/{id}/log", get(log::show))
        .route(
            "/api/device/log",
            post(log::report)
                .delete(log::forget)
                .layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route("/api/account/devices/{id}/look", get(look::show))
        .route(
            "/api/account/devices/{id}/screens/{kind}",
            get(look::picture),
        )
        .route("/api/account/devices/{id}/shelf", get(look::shelf))
        .route("/api/account/devices/{id}/catalogue", get(look::catalogue))
        .route(
            "/api/device/look",
            post(look::report).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route("/api/device/screens", delete(look::forget))
        .route(
            "/api/device/screens/{kind}",
            put(look::capture).layer(DefaultBodyLimit::max(MAX_SCREEN)),
        )
        .route(
            "/api/device/catalogue",
            post(look::catalogue_report).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route("/api/device/pending", get(device_pending))
        .route("/api/device/library", get(device_library))
        .route("/api/device/library/groups", get(device_groups))
        .route("/api/device/library/{id}", get(device_book))
        .route("/api/device/library/{id}/send", post(device_want))
        .route(
            "/api/device/books/meta",
            post(device_meta).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route("/api/device/books/{id}/thumbnail", get(device_thumbnail))
        .route("/api/device/books/{id}/done", post(device_done))
        .route(
            "/api/device/books/{id}/annotations",
            post(device_annotations).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route(
            "/api/device/notes",
            post(device_notes).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route("/api/device/highlight", get(device_highlight))
        .route(
            "/api/device/match",
            post(device_match).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route("/api/device/books/{id}/adopted", post(device_adopted))
        .route(
            "/api/device/stats",
            post(device_stats).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route(
            "/api/device/reading",
            post(device_reading).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route(
            "/api/device/state",
            post(device_state).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route(
            "/api/device/sync",
            post(device_sync).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route(
            "/api/device/files",
            post(device_files)
                .delete(device_forget_files)
                .layer(DefaultBodyLimit::max(FILES_LIMIT)),
        )
        .route("/api/device/plugin", get(device_plugin))
        .route("/api/device/plugin/{name}", get(device_plugin_file))
        .route(
            "/api/device/inventory",
            post(device_inventory).layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route(
            "/api/device/books/{id}/progress",
            get(device_progress)
                .put(device_set_progress)
                .layer(DefaultBodyLimit::max(DEVICE_LIMIT)),
        )
        .route("/kindle", get(eink::home))
        .route("/kindle/", get(eink::home))
        .route(
            "/kindle/login",
            post(eink::login).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/kindle/logout", post(eink::logout))
        .route(
            "/kindle/send",
            post(eink::send).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/opds", get(opds::root))
        .route("/opds/", get(opds::root))
        .route("/opds/queue", get(opds::queue))
        .route("/opds/new", get(opds::newest))
        .route("/opds/all", get(opds::all))
        .route("/opds/search", get(opds::search))
        .route("/opds/opensearch.xml", get(opds::description))
        .route("/opds/covers/{id}", get(opds::book_cover))
        .route("/opds/books/{id}/{file}", get(opds::book_file))
        .route("/opds/{*rest}", any(|| async { not_found() }))
        .route("/api/covers/{id}", get(book_cover))
        .route("/api/covers/a/{id}", get(audiobook_cover))
        .route("/api/books/{id}/{format}", get(book_file))
        .route("/api/books/{id}/review/{kind}/{index}", get(review_image))
        .route("/api/audiobooks/{id}/files/{n}", get(audio_file))
        .route("/api/{*rest}", any(|| async { not_found() }))
        .route_layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            QUICK,
        ))
        .route("/api/uploads", post(upload))
        .route("/api/uploads/{token}", put(upload_more))
        .route("/api/device/books/{id}/file", get(device_file))
        .route("/kindle/books/{id}/{name}", get(eink::file))
        .merge(compressed)
        .merge(crate::abs::router(server.clone()))
        .merge(
            Router::new()
                .route_service("/mcp", mcp::service(server.clone()))
                .layer(middleware::from_fn_with_state(server.clone(), mcp::admit)),
        )
        .layer(middleware::from_fn_with_state(server.clone(), guard))
        .layer(CatchPanicLayer::custom(|_: Box<dyn Any + Send>| {
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
        }))
        .layer(RequestBodyTimeoutLayer::new(BODY_IDLE))
        .layer(middleware::from_fn_with_state(server.clone(), headers))
        .with_state(server);
    Router::new().fallback_service(MapRequestLayer::new(first_version).layer(app))
}

fn first_version(mut request: Request) -> Request {
    let mut parts = request.uri().clone().into_parts();
    let rest = parts
        .path_and_query
        .as_ref()
        .and_then(|path| path.as_str().strip_prefix("/api/v1/"));
    if let Some(rest) = rest {
        parts.path_and_query = format!("/api/{rest}").parse().ok();
        if let Ok(uri) = Uri::from_parts(parts) {
            *request.uri_mut() = uri;
        }
    }
    request
}

impl Server {
    pub(crate) async fn device_by_token(
        &self,
        headers: &HeaderMap,
        token: String,
    ) -> Option<DeviceAuthed> {
        self.gate.device_by_token(headers, token).await
    }

    pub(crate) fn secure_cookies(&self) -> bool {
        matches!(&*self.gate, Gate::Accounts(cookies) if cookies.secure)
    }
}

pub(crate) fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

pub(crate) fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not found")
}

async fn guard(State(server): State<Server>, mut request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let opds = path == "/opds" || path.starts_with("/opds/");
    if !path.starts_with("/api/") && !opds {
        return next.run(request).await;
    }
    if crate::abs::owns(path) {
        return next.run(request).await;
    }
    let device = opds || path.starts_with("/api/device/");
    let open = matches!(
        path,
        "/api/session"
            | "/api/setup"
            | "/api/login"
            | "/api/login/passkey"
            | "/api/login/passkey/start"
            | "/api/login/app"
            | "/api/login/app/start"
            | "/api/login/app/passkey"
            | "/api/logout"
    );
    let safe = matches!(*request.method(), Method::GET | Method::HEAD);
    if !safe
        && request
            .headers()
            .get("x-shelfmark")
            .is_none_or(|v| v.as_bytes() != b"1")
    {
        return error(StatusCode::FORBIDDEN, "missing X-Shelfmark header");
    }
    if open {
        return next.run(request).await;
    }
    if device {
        let Some(linked) = server.gate.device(request.headers(), opds).await else {
            let mut response = error(StatusCode::UNAUTHORIZED, "unauthorized");
            if opds {
                response.headers_mut().insert(
                    WWW_AUTHENTICATE,
                    HeaderValue::from_static("Basic realm=\"Shelfmark\", charset=\"UTF-8\""),
                );
            }
            return response;
        };
        request.extensions_mut().insert(linked);
        return next.run(request).await;
    }
    let Some(authed) = server.caller(request.headers()).await else {
        return error(StatusCode::UNAUTHORIZED, "unauthorized");
    };
    let renew = authed.renew.clone();
    request.extensions_mut().insert(authed);
    let mut response = next.run(request).await;
    if let (Some(token), Gate::Accounts(cookies)) = (renew, &*server.gate)
        && !response.headers().contains_key(SET_COOKIE)
        && let Ok(cookie) = HeaderValue::from_str(&auth::cookie(&token, LIFETIME, cookies.secure))
    {
        response.headers_mut().insert(SET_COOKIE, cookie);
    }
    response
}

struct Logged {
    line: String,
    started: Instant,
    status: Option<StatusCode>,
}

impl Drop for Logged {
    fn drop(&mut self) {
        let status = self
            .status
            .map_or_else(|| "aborted".to_string(), |s| s.as_u16().to_string());
        println!(
            "{} {status} {}ms",
            self.line,
            self.started.elapsed().as_millis()
        );
    }
}

fn peer(request: &Request) -> Option<SocketAddr> {
    request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0)
}

pub(crate) fn origin(peer: Option<SocketAddr>, headers: &HeaderMap) -> String {
    let peer = peer.map_or_else(|| "unknown".to_string(), |p| p.ip().to_string());
    match headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        Some(forwarded) => format!("{peer} (forwarded for {forwarded})"),
        None => peer,
    }
}

async fn headers(State(server): State<Server>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    let file = [
        "/api/books/",
        "/api/audiobooks/",
        "/api/device/",
        "/opds/books/",
        "/kindle/books/",
    ]
    .iter()
    .any(|prefix| path.starts_with(prefix));
    let api = path.starts_with("/api/");
    let mut logged = Logged {
        line: format!(
            "{} {} {path}",
            origin(peer(&request), request.headers()),
            request.method()
        ),
        started: Instant::now(),
        status: None,
    };
    let mut response = next.run(request).await;
    logged.status = Some(response.status());
    let headers = response.headers_mut();
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    headers.insert(
        CONTENT_SECURITY_POLICY,
        if file {
            HeaderValue::from_static(SANDBOX)
        } else if path == "/kindle" || path.starts_with("/kindle/") {
            HeaderValue::from_static(EINK)
        } else {
            server.csp.clone()
        },
    );
    headers.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    let json = headers
        .get(CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"application/json"));
    if api
        && !headers.contains_key(CACHE_CONTROL)
        && (json || response.status() == StatusCode::NO_CONTENT)
    {
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

impl From<Role> for Kind {
    fn from(role: Role) -> Self {
        match role {
            Role::Admin => Kind::Admin,
            Role::Member => Kind::Member,
        }
    }
}

impl From<(User, Factors)> for Account {
    fn from((user, factors): (User, Factors)) -> Self {
        Account {
            id: user.id,
            name: user.name,
            role: user.role.into(),
            disabled: user.disabled,
            created: user.created,
            has_password: user.has_password,
            two_factor: factors.totp,
            passkeys: factors.passkeys,
        }
    }
}

pub(crate) fn failure(err: AccountsError) -> Response {
    match err {
        AccountsError::Invalid(message) => error(StatusCode::BAD_REQUEST, &message),
        AccountsError::Conflict(message) => error(StatusCode::CONFLICT, &message),
        AccountsError::Missing => error(StatusCode::NOT_FOUND, "No such user"),
        err => {
            eprintln!("shelfmark-server: {err}");
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
        }
    }
}

pub(crate) fn throttled(wait: Duration) -> Response {
    let seconds = wait.as_millis().div_ceil(1000).max(1);
    let mut response = error(
        StatusCode::TOO_MANY_REQUESTS,
        "Too many sign-in attempts. Wait a second and try again.",
    );
    response
        .headers_mut()
        .insert(RETRY_AFTER, HeaderValue::from(seconds as u64));
    response
}

pub(crate) fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, Denied> {
    serde_json::from_slice(body)
        .map_err(|err| error(StatusCode::BAD_REQUEST, &format!("invalid request: {err}")).into())
}

pub(crate) fn admin(authed: &Authed) -> Result<(), Denied> {
    if authed.admin() {
        Ok(())
    } else {
        Err(error(StatusCode::FORBIDDEN, NEEDS_ADMIN).into())
    }
}

pub(crate) fn ip(info: &Option<Extension<ConnectInfo<SocketAddr>>>) -> String {
    info.as_ref().map_or_else(
        || "unknown".to_string(),
        |Extension(ConnectInfo(peer))| peer.ip().to_string(),
    )
}

pub(crate) fn agent(headers: &HeaderMap) -> String {
    headers
        .get(USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

pub(crate) fn signed_in(token: &str, secure: bool) -> Response {
    let cookie = auth::cookie(token, LIFETIME, secure);
    (StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]).into_response()
}

async fn session(State(server): State<Server>, headers: HeaderMap) -> Response {
    let authed = server.caller(&headers).await;
    Json(Session {
        authenticated: authed.is_some(),
        auth: server.gate.kind(),
        version: env!("CARGO_PKG_VERSION"),
        setup: server.gate.setup(),
        user: authed.map(|a| SessionUser {
            id: a.user.id,
            name: a.user.name,
            role: a.user.role.into(),
        }),
    })
    .into_response()
}

async fn setup(
    State(server): State<Server>,
    info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Reply {
    let Gate::Accounts(cookies) = &*server.gate else {
        return Ok(not_found());
    };
    let request: Setup = parse(&body)?;
    let accounts = server.gate.users().clone();
    let existing = {
        let accounts = accounts.clone();
        blocking(move || accounts.count()).await.map_err(failure)?
    };
    if existing > 0 {
        return Err(error(StatusCode::CONFLICT, "Accounts already exist").into());
    }
    let keys = cookies.enter(&ip(&info), "setup").map_err(throttled)?;
    let from = origin(info.map(|Extension(ConnectInfo(peer))| peer), &headers);
    println!("setup attempt from {from}");
    if !cookies.code_matches(&request.code) {
        return Err(error(StatusCode::FORBIDDEN, "Wrong setup code").into());
    }
    cookies.leave(&keys);
    let agent = agent(&headers);
    let token = blocking(move || {
        let user = accounts.setup(&request.name, &request.password)?;
        accounts.begin(user.id, &agent, now())
    })
    .await
    .map_err(failure)?;
    cookies.close_setup();
    server.adopt().await;
    Ok(signed_in(&token, cookies.secure))
}

async fn login(
    State(server): State<Server>,
    info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Reply {
    let Gate::Accounts(cookies) = &*server.gate else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let request: Credentials = parse(&body)?;
    let keys = cookies
        .enter(&ip(&info), &request.name)
        .map_err(throttled)?;
    let from = origin(info.map(|Extension(ConnectInfo(peer))| peer), &headers);
    println!("sign-in attempt from {from}");
    let accounts = server.gate.users().clone();
    let agent = agent(&headers);
    let entry = blocking(move || {
        let code = request.code.as_deref();
        accounts.enter(&request.name, &request.password, code, now())
    })
    .await
    .map_err(failure)?;
    match entry {
        Entry::Open(user) => {
            cookies.leave(&keys);
            let accounts = server.gate.users().clone();
            let token = blocking(move || accounts.begin(user.id, &agent, now()))
                .await
                .map_err(failure)?;
            Ok(signed_in(&token, cookies.secure))
        }
        Entry::Refused => Err(error(StatusCode::UNAUTHORIZED, "Wrong name or password").into()),
        Entry::NeedsCode => {
            cookies.leave(&keys);
            Err(code_needed("Enter the code from your authenticator app").into())
        }
        Entry::WrongCode => Err(code_needed("Wrong code").into()),
        Entry::UsedCode => {
            Err(code_needed("This code was already used. Wait for the next one.").into())
        }
        Entry::Locked(wait) => Err(locked(wait).into()),
    }
}

fn code_needed(message: &str) -> Response {
    let body = json!({ "error": message, "reason": "code" });
    (StatusCode::FORBIDDEN, Json(body)).into_response()
}

fn locked(wait: i64) -> Response {
    let seconds = wait.unsigned_abs().div_ceil(1000).max(1);
    let time = match seconds {
        ..=60 => format!("{seconds} seconds"),
        _ => format!("{} minutes", seconds.div_ceil(60)),
    };
    let message = format!("Too many wrong codes. Try again in {time}, or use a recovery code.");
    let body = json!({ "error": message, "reason": "code" });
    let retry = [(RETRY_AFTER, HeaderValue::from(seconds))];
    (StatusCode::TOO_MANY_REQUESTS, retry, Json(body)).into_response()
}

async fn logout(State(server): State<Server>, headers: HeaderMap) -> Response {
    let Gate::Accounts(cookies) = &*server.gate else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let tokens = auth::tokens(&headers);
    let accounts = server.gate.users().clone();
    let ended = blocking(move || tokens.iter().try_for_each(|token| accounts.end(token))).await;
    if let Err(err) = ended {
        eprintln!("shelfmark-server: could not save the sign-out: {err}");
    }
    let cookie = auth::cookie("", 0, cookies.secure);
    (StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]).into_response()
}

async fn change_password(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    info: Option<Extension<ConnectInfo<SocketAddr>>>,
    body: Bytes,
) -> Reply {
    let Gate::Accounts(cookies) = &*server.gate else {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Passwords are managed by the proxy",
        )
        .into());
    };
    let request: Change = parse(&body)?;
    if !authed.user.has_password {
        return Err(error(StatusCode::BAD_REQUEST, "This account has no password").into());
    }
    let keys = cookies
        .enter(&ip(&info), &authed.user.name)
        .map_err(throttled)?;
    let accounts = server.gate.users().clone();
    let (id, session) = (authed.user.id, authed.session);
    let changed = blocking(move || {
        accounts.change_password(id, &request.current, &request.password, &session)
    })
    .await;
    if !matches!(changed, Ok(false)) {
        cookies.leave(&keys);
    }
    if !changed.map_err(failure)? {
        return Err(error(StatusCode::FORBIDDEN, "Wrong password").into());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn own_sessions(State(server): State<Server>, Extension(authed): Extension<Authed>) -> Reply {
    let accounts = server.gate.users().clone();
    let (id, session) = (authed.user.id, authed.session);
    let listed = blocking(move || accounts.sessions(id, &session, now()))
        .await
        .map_err(failure)?;
    let listed: Vec<SignIn> = listed
        .into_iter()
        .map(|s| SignIn {
            id: s.id,
            created: s.created,
            last_seen: s.last_seen,
            agent: s.agent,
            current: s.current,
        })
        .collect();
    Ok(Json(listed).into_response())
}

async fn revoke_session(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<String>,
) -> Reply {
    let accounts = server.gate.users().clone();
    let (user, target) = (authed.user.id, id.clone());
    blocking(move || accounts.revoke(user, &target))
        .await
        .map_err(failure)?;
    match &*server.gate {
        Gate::Accounts(cookies) if id == authed.session => {
            let cookie = auth::cookie("", 0, cookies.secure);
            Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]).into_response())
        }
        _ => Ok(StatusCode::NO_CONTENT.into_response()),
    }
}

async fn add_device(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    body: Bytes,
) -> Reply {
    let new: NewDevice = parse(&body)?;
    let kind = match new.kind {
        Reader::Kindle => DeviceKind::Kindle,
        Reader::Koreader => DeviceKind::KoReader,
    };
    let accounts = server.gate.users().clone();
    let user = authed.user.id;
    let (device, token) = blocking(move || accounts.add_device(user, &new.name, kind))
        .await
        .map_err(failure)?;
    Ok(issued(&device, &token))
}

fn issued(device: &Device, token: &str) -> Response {
    Json(json!({
        "id": device.id,
        "name": device.name,
        "kind": device.kind.name(),
        "token": token,
    }))
    .into_response()
}

async fn rename_device(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
    body: Bytes,
) -> Reply {
    let new: Rename = parse(&body)?;
    let accounts = server.gate.users().clone();
    let user = authed.user.id;
    let found = blocking(move || accounts.rename_device(user, id, &new.name))
        .await
        .map_err(failure)?;
    Ok(if found {
        StatusCode::NO_CONTENT.into_response()
    } else {
        not_found()
    })
}

async fn renew_token(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let accounts = server.gate.users().clone();
    let user = authed.user.id;
    let renewed = blocking(move || accounts.renew_device_token(user, id))
        .await
        .map_err(failure)?;
    Ok(match renewed {
        Some((device, token)) => issued(&device, &token),
        None => not_found(),
    })
}

async fn device_syncs(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let accounts = server.gate.users().clone();
    let user = authed.user.id;
    let syncs = blocking(move || accounts.syncs(user, id))
        .await
        .map_err(failure)?;
    Ok(match syncs {
        Some(syncs) => Json(json!({ "syncs": syncs })).into_response(),
        None => not_found(),
    })
}

fn client_zip(kind: Reader, server: &str, token: &str) -> zip::result::ZipResult<Vec<u8>> {
    use std::io::Write;
    let (folder, files, config, text): (_, &[_], _, _) = match kind {
        Reader::Kindle => (
            CLIENT,
            &CLIENT_FILES,
            "config",
            format!("SERVER='{server}'\nTOKEN='{token}'\nINSECURE=0\n"),
        ),
        Reader::Koreader => (
            PLUGIN,
            &PLUGIN_FILES,
            "config.lua",
            format!("return {{\n    server = \"{server}\",\n    token = \"{token}\",\n}}\n"),
        ),
    };
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, text, mode) in files {
        zip.start_file(format!("{folder}/{name}"), options.unix_permissions(*mode))?;
        zip.write_all(text.as_bytes())?;
    }
    zip.start_file(
        format!("{folder}/{config}"),
        options.unix_permissions(0o600),
    )?;
    zip.write_all(text.as_bytes())?;
    Ok(zip.finish()?.into_inner())
}

async fn device_client(body: Bytes) -> Reply {
    let client: Client = parse(&body)?;
    let server = client.server.trim_end_matches('/');
    let address = server
        .strip_prefix("https://")
        .or_else(|| server.strip_prefix("http://"))
        .is_some_and(|host| {
            !host.is_empty()
                && host.len() <= 255
                && host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-:[]/_".contains(c))
        });
    let token = !client.token.is_empty()
        && client.token.len() <= 40
        && client
            .token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !address || !token {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "the client needs this server's address and a device token",
        )
        .into());
    }
    let bytes = client_zip(client.kind, server, &client.token).map_err(|err| {
        eprintln!("shelfmark-server: could not pack the Kindle client: {err}");
        error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
    })?;
    let name = match client.kind {
        Reader::Kindle => "attachment; filename=\"shelfmark-sync.zip\"",
        Reader::Koreader => "attachment; filename=\"shelfmark.koplugin.zip\"",
    };
    Ok((
        [
            (CONTENT_TYPE, "application/zip"),
            (CONTENT_DISPOSITION, name),
            (CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response())
}

async fn remove_device(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let (accounts, service) = (server.gate.users().clone(), server.service.clone());
    let user = authed.user.id;
    blocking(move || {
        if accounts.remove_device(user, id)?
            && let Err(err) = service.forget_device(user, id)
        {
            eprintln!("shelfmark-server: could not clear the queue of device {id}: {err}");
        }
        Ok::<_, AccountsError>(())
    })
    .await
    .map_err(failure)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn device_pending(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
) -> Response {
    let service = server.service.clone();
    let (user, device, kindle) = (linked.user.id, linked.device, linked.kindle);
    match blocking(move || service.device_pending(user, device, kindle)).await {
        Ok(pending) => {
            let mut lines = String::new();
            for book in pending {
                let uuid = book.uuid.as_deref().unwrap_or("-");
                lines.push_str(&format!("{}\t{uuid}\t{}\n", book.id, book.name));
            }
            (
                [
                    (CONTENT_TYPE, "text/plain; charset=utf-8"),
                    (CACHE_CONTROL, "no-store"),
                ],
                lines,
            )
                .into_response()
        }
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, &err),
    }
}

async fn device_file(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(id): Params<String>,
    request: Request,
) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    let service = server.service.clone();
    let (user, device, kindle) = (linked.user.id, linked.device, linked.kindle);
    let found = blocking(move || {
        let found = service.device_file(id, kindle);
        if let Err(err) = &found {
            let _ = service.device_failed(user, device, id, err);
        }
        found
    })
    .await;
    let (path, mime, name) = match found {
        Ok(Some(file)) => file,
        Ok(None) => return not_found(),
        Err(err) => return error(StatusCode::UNPROCESSABLE_ENTITY, &err),
    };
    let mut response = serve(request, path, mime).await;
    response
        .headers_mut()
        .insert(CONTENT_DISPOSITION, disposition(Path::new(&name)));
    response
}

async fn device_thumbnail(State(server): State<Server>, Params(id): Params<String>) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    let service = server.service.clone();
    match blocking(move || service.device_thumbnail(id)).await {
        Some(bytes) => ([(CONTENT_TYPE, "image/jpeg")], bytes).into_response(),
        None => not_found(),
    }
}

async fn device_done(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(id): Params<String>,
) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    let service = server.service.clone();
    let (user, device) = (linked.user.id, linked.device);
    match blocking(move || service.device_done(user, device, id)).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => not_found(),
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, &err),
    }
}

async fn device_call(server: Server, linked: DeviceAuthed, call: DeviceCall) -> Response {
    let service = server.service.clone();
    let (user, device) = (linked.user.id, linked.device);
    match blocking(move || service.device_call(user, device, call)).await {
        Ok(Some(Value::Null)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Some(found)) => ([(CACHE_CONTROL, "no-store")], Json(found)).into_response(),
        Ok(None) => not_found(),
        Err(err) => error(StatusCode::UNPROCESSABLE_ENTITY, &err),
    }
}

async fn device_set_progress(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(id): Params<i64>,
    body: Bytes,
) -> Reply {
    let call = DeviceCall::SetProgress(id, parse(&body)?);
    Ok(device_call(server, linked, call).await)
}

fn page_number(query: &HashMap<String, String>) -> usize {
    query
        .get("page")
        .and_then(|page| page.parse().ok())
        .unwrap_or(1)
}

async fn device_library(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Query(mut query): Query<HashMap<String, String>>,
) -> Response {
    let page = page_number(&query);
    let browse = match query.remove("q").filter(|q| !q.trim().is_empty()) {
        Some(text) => Browse::Search(text),
        None => {
            let value = query.remove("value").unwrap_or_default();
            match query.get("view").map_or("all", String::as_str) {
                "all" => Browse::All,
                "new" => Browse::New,
                "author" => Browse::Author(value),
                "series" => Browse::Series(value),
                "tag" => Browse::Tag(value),
                _ => return error(StatusCode::BAD_REQUEST, "Unknown view"),
            }
        }
    };
    device_call(server, linked, DeviceCall::Books(browse, page)).await
}

async fn device_groups(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let by = match query.get("by").map(String::as_str) {
        Some("author") => Grouping::Author,
        Some("series") => Grouping::Series,
        Some("tag") => Grouping::Tag,
        _ => return error(StatusCode::BAD_REQUEST, "Unknown grouping"),
    };
    device_call(server, linked, DeviceCall::Groups(by, page_number(&query))).await
}

async fn device_book(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(id): Params<String>,
) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    device_call(server, linked, DeviceCall::Book(id)).await
}

async fn device_want(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(id): Params<String>,
) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    device_call(server, linked, DeviceCall::Want(id)).await
}

async fn device_meta(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let request: MetaRequest = parse(&body)?;
    if let Some(message) = request.oversized() {
        return Err(error(StatusCode::BAD_REQUEST, &message).into());
    }
    Ok(device_call(server, linked, DeviceCall::Meta(request)).await)
}

async fn device_forget_files(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
) -> Response {
    device_call(server, linked, DeviceCall::ForgetFiles).await
}

async fn device_inventory(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let call = DeviceCall::Inventory(parse(&body)?);
    Ok(device_call(server, linked, call).await)
}

async fn device_annotations(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(id): Params<i64>,
    body: Bytes,
) -> Reply {
    let call = DeviceCall::Annotations(id, parse(&body)?);
    Ok(device_call(server, linked, call).await)
}

async fn device_notes(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let call = DeviceCall::Notes(parse(&body)?);
    Ok(device_call(server, linked, call).await)
}

async fn device_reading(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let call = DeviceCall::Reading(parse(&body)?);
    Ok(device_call(server, linked, call).await)
}

async fn device_stats(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let call = DeviceCall::Stats(parse(&body)?);
    Ok(device_call(server, linked, call).await)
}

#[derive(Deserialize)]
struct SentState {
    battery: Option<f64>,
    charging: Option<bool>,
    model: Option<String>,
    koreader: Option<String>,
    plugin: Option<f64>,
    free: Option<f64>,
    total: Option<f64>,
    wifi: Option<String>,
    books: Option<f64>,
    firmware: Option<String>,
    memory: Option<f64>,
    available: Option<f64>,
    used: Option<f64>,
    started: Option<f64>,
}

pub(crate) fn whole(value: Option<f64>, most: f64) -> Option<u64> {
    value
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v.min(most) as u64)
}

#[derive(Deserialize)]
struct SentSyncs {
    syncs: Vec<SentSync>,
}

#[derive(Deserialize)]
struct SentSync {
    at: f64,
    ok: bool,
    #[serde(default)]
    manual: bool,
    received: Option<f64>,
    removed: Option<f64>,
    failed: Option<f64>,
    error: Option<String>,
    #[serde(default)]
    detail: Value,
}

async fn device_sync(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let sent: SentSyncs = parse(&body)?;
    if sent.syncs.len() > MAX_SYNCS {
        let message = format!("At most {MAX_SYNCS} syncs at a time");
        return Err(error(StatusCode::BAD_REQUEST, &message).into());
    }
    let count = |value| whole(value, 1e9).unwrap_or(0) as i64;
    let syncs: Vec<DeviceSync> = sent
        .syncs
        .into_iter()
        .map(|sync| DeviceSync {
            at: (sync.at * 1000.0) as i64,
            ok: sync.ok,
            manual: sync.manual,
            received: count(sync.received),
            removed: count(sync.removed),
            failed: count(sync.failed),
            error: sync.error,
            detail: log::detail(&sync.detail),
        })
        .collect();
    let accounts = server.gate.users().clone();
    let (user, device) = (linked.user.id, linked.device);
    blocking(move || accounts.add_syncs(user, device, &syncs, now()))
        .await
        .map_err(failure)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn device_files(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let report: DeviceReport = parse(&body)?;
    if let Some(message) = report.oversized() {
        return Err(error(StatusCode::BAD_REQUEST, &message).into());
    }
    Ok(device_call(server, linked, DeviceCall::Files(report)).await)
}

pub(crate) fn short(value: Option<String>) -> Option<String> {
    let text: String = value?
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

async fn device_state(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let state: SentState = parse(&body)?;
    let switch = linked.kindle && state.plugin.is_some();
    let state = json!(DeviceCondition {
        battery: whole(state.battery, 100.0),
        charging: state.charging,
        model: short(state.model),
        koreader: short(state.koreader),
        plugin: whole(state.plugin, 1e9),
        free: whole(state.free, 1e18),
        total: whole(state.total, 1e18),
        wifi: short(state.wifi),
        books: whole(state.books, 1e9),
        firmware: short(state.firmware),
        memory: whole(state.memory, 1e18),
        available: whole(state.available, 1e18),
        used: whole(state.used, 1e18),
        started: whole(state.started, 1e12).map(|at| at * 1000),
    });
    let accounts = server.gate.users().clone();
    let (user, device) = (linked.user.id, linked.device);
    blocking(move || {
        if switch {
            accounts.set_device_kind(user, device, DeviceKind::KoReader)?;
        }
        accounts.set_device_state(user, device, &state, now())
    })
    .await
        .map_err(failure)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn plugin_latest() -> Response {
    Json(json!({"version": plugin_version()})).into_response()
}

pub fn plugin_version() -> u64 {
    let meta = PLUGIN_FILES[0].1;
    meta.split_once("version = ")
        .and_then(|(_, rest)| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .unwrap_or(0)
}

async fn device_plugin(Extension(linked): Extension<DeviceAuthed>) -> Response {
    if linked.kindle {
        return not_found();
    }
    let files: Vec<Value> = PLUGIN_FILES
        .iter()
        .map(|(name, text, _)| {
            let hash = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
            let hex: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
            json!({"name": name, "sha256": hex})
        })
        .collect();
    Json(json!({"version": plugin_version(), "files": files})).into_response()
}

async fn device_plugin_file(
    Extension(linked): Extension<DeviceAuthed>,
    Params(name): Params<String>,
) -> Response {
    match PLUGIN_FILES.iter().find(|(file, _, _)| *file == name) {
        Some((_, text, _)) if !linked.kindle => (
            [(CONTENT_TYPE, "text/plain; charset=utf-8")],
            *text,
        )
            .into_response(),
        _ => not_found(),
    }
}

async fn device_highlight(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
) -> Response {
    device_call(server, linked, DeviceCall::Highlight).await
}

async fn device_match(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let call = DeviceCall::Match(parse(&body)?);
    Ok(device_call(server, linked, call).await)
}

async fn device_adopted(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(id): Params<i64>,
) -> Response {
    device_call(server, linked, DeviceCall::Adopted(id)).await
}

async fn device_progress(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(id): Params<i64>,
) -> Response {
    device_call(server, linked, DeviceCall::Progress(id)).await
}

fn described(accounts: &Accounts, user: User) -> Result<Account, AccountsError> {
    let factors = accounts.factors(user.id)?;
    Ok(Account::from((user, factors)))
}

async fn users(State(server): State<Server>, Extension(authed): Extension<Authed>) -> Reply {
    admin(&authed)?;
    let accounts = server.gate.users().clone();
    let all: Vec<Account> = blocking(move || {
        let users = accounts.list()?.into_iter();
        users
            .map(|user| described(&accounts, user))
            .collect::<Result<_, _>>()
    })
    .await
    .map_err(failure)?;
    Ok(Json(all).into_response())
}

async fn create_user(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    body: Bytes,
) -> Reply {
    admin(&authed)?;
    let request: NewUser = parse(&body)?;
    if request.password.is_none() && matches!(&*server.gate, Gate::Accounts(_)) {
        return Err(error(StatusCode::BAD_REQUEST, "A password is needed").into());
    }
    let accounts = server.gate.users().clone();
    let user = blocking(move || {
        let user = accounts.create(
            &request.name,
            request.password.as_deref(),
            request.role.role(),
        )?;
        described(&accounts, user)
    })
    .await
    .map_err(failure)?;
    Ok((StatusCode::CREATED, Json(user)).into_response())
}

async fn update_user(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<String>,
    body: Bytes,
) -> Reply {
    admin(&authed)?;
    let Ok(id) = id.parse() else {
        return Ok(error(StatusCode::NOT_FOUND, "No such user"));
    };
    let edit: Edit = parse(&body)?;
    let patch = Patch {
        role: edit.role.as_ref().map(Kind::role),
        disabled: edit.disabled,
        password: edit.password,
    };
    let (accounts, service) = (server.gate.users().clone(), server.service.clone());
    let user = blocking(move || {
        let before = accounts.user(id)?;
        let user = accounts.update(id, patch)?;
        let demoted = before.is_some_and(|b| b.role == Role::Admin) && user.role == Role::Member;
        if user.disabled || demoted {
            service.cancel_jobs(id);
        }
        described(&accounts, user)
    })
    .await
    .map_err(failure)?;
    Ok(Json(user).into_response())
}

async fn delete_user(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<String>,
) -> Reply {
    admin(&authed)?;
    let Ok(id) = id.parse::<i64>() else {
        return Ok(error(StatusCode::NOT_FOUND, "No such user"));
    };
    if id == authed.user.id {
        return Err(error(StatusCode::CONFLICT, "You cannot delete your own account").into());
    }
    let (accounts, service) = (server.gate.users().clone(), server.service.clone());
    blocking(move || {
        accounts.delete(id)?;
        if let Err(err) = service.forget_user(id) {
            eprintln!("shelfmark-server: could not remove the files of user {id}: {err}");
        }
        Ok::<_, AccountsError>(())
    })
    .await
    .map_err(failure)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn args(body: &[u8]) -> Result<Value, String> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(json!({}));
    }
    serde_json::from_slice(body).map_err(|err| format!("invalid JSON body: {err}"))
}

fn refusal(err: &str) -> Response {
    let status = if err == NEEDS_ADMIN {
        StatusCode::FORBIDDEN
    } else {
        StatusCode::BAD_REQUEST
    };
    error(status, err)
}

async fn rpc(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(op): Params<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let args = match args(&body) {
        Ok(args) => args,
        Err(err) => return error(StatusCode::BAD_REQUEST, &err),
    };
    let raw = match server.service.call(&authed.caller(), &op, args).await {
        Ok(raw) => raw.get().to_string(),
        Err(err) => return refusal(&err),
    };
    let digest = ring::digest::digest(&ring::digest::SHA256, raw.as_bytes());
    let tag = format!("W/\"{}\"", BASE64.encode(digest));
    if headers
        .get(IF_NONE_MATCH)
        .is_some_and(|known| known.as_bytes() == tag.as_bytes())
    {
        return (StatusCode::NOT_MODIFIED, [(ETAG, tag)]).into_response();
    }
    let headers = [(CONTENT_TYPE, "application/json".to_string()), (ETAG, tag)];
    (headers, raw).into_response()
}

async fn start_job(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(op): Params<String>,
    body: Bytes,
) -> Response {
    let args = match args(&body) {
        Ok(args) => args,
        Err(err) => return error(StatusCode::BAD_REQUEST, &err),
    };
    let service = server.service.clone();
    let caller = authed.caller();
    match tokio::task::spawn_blocking(move || service.start(&caller, &op, args, |_| {})).await {
        Ok(Ok(id)) => Json(Started { id }).into_response(),
        Ok(Err(err)) => refusal(&err),
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

async fn jobs(State(server): State<Server>, Extension(authed): Extension<Authed>) -> Response {
    Json(server.service.jobs(&authed.caller())).into_response()
}

async fn job(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(key): Params<String>,
) -> Response {
    match key
        .parse()
        .ok()
        .and_then(|id| server.service.job(&authed.caller(), id))
    {
        Some(job) => Json(job).into_response(),
        None => not_found(),
    }
}

fn param<'a>(query: &'a Option<String>, key: &str) -> Option<&'a str> {
    query.as_deref()?.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        (k == key).then_some(v)
    })
}

pub fn snap(width: u32) -> u32 {
    let last = COVER_WIDTHS[COVER_WIDTHS.len() - 1];
    COVER_WIDTHS
        .iter()
        .copied()
        .find(|&w| w >= width)
        .unwrap_or(last)
}

pub(crate) async fn cover(
    server: Server,
    query: Option<String>,
    load: impl FnOnce(&Service, Option<u32>) -> Option<(Vec<u8>, &'static str)> + Send + 'static,
) -> Response {
    let width = param(&query, "w").and_then(|w| w.parse().ok()).map(snap);
    let cache = match param(&query, "v") {
        Some(_) => PRIVATE_IMMUTABLE,
        None => PRIVATE_REVALIDATE,
    };
    let service = server.service.clone();
    match tokio::task::spawn_blocking(move || load(&service, width)).await {
        Ok(Some((bytes, mime))) => {
            ([(CONTENT_TYPE, mime), (CACHE_CONTROL, cache)], bytes).into_response()
        }
        _ => not_found(),
    }
}

async fn book_cover(
    State(server): State<Server>,
    Params(id): Params<String>,
    RawQuery(query): RawQuery,
) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    cover(server, query, move |service, width| {
        service.book_cover(id, width)
    })
    .await
}

async fn audiobook_cover(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<String>,
    RawQuery(query): RawQuery,
) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    let caller = authed.caller();
    cover(server, query, move |service, width| {
        service.audiobook_cover(&caller, id, width)
    })
    .await
}

pub(crate) fn disposition(path: &Path) -> HeaderValue {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let plain: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " .,_-+()[]&'".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    HeaderValue::from_str(&format!(
        "attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}"
    ))
    .unwrap_or(HeaderValue::from_static("attachment"))
}

fn inert(mime: &'static str) -> &'static str {
    match mime {
        "application/epub+zip"
        | "application/pdf"
        | "application/x-mobipocket-ebook"
        | "application/vnd.comicbook+zip" => mime,
        _ if mime.starts_with("audio/") => mime,
        _ => "application/octet-stream",
    }
}

pub(crate) async fn serve(request: Request, path: PathBuf, mime: &'static str) -> Response {
    let mut response = match ServeFile::new(&path).oneshot(request).await {
        Ok(response) => response.map(Body::new),
        Err(never) => match never {},
    };
    if response.status() == StatusCode::NOT_FOUND {
        return not_found();
    }
    let success = response.status().is_success();
    let headers = response.headers_mut();
    if success {
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(inert(mime)));
        headers.insert(CACHE_CONTROL, HeaderValue::from_static(PRIVATE_REVALIDATE));
    }
    headers.insert(CONTENT_DISPOSITION, disposition(&path));
    response
}

async fn book_file(
    State(server): State<Server>,
    Params((id, format)): Params<(String, String)>,
    request: Request,
) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    let service = server.service.clone();
    let Ok(Ok((path, mime))) =
        tokio::task::spawn_blocking(move || service.book_file(id, &format)).await
    else {
        return not_found();
    };
    serve(request, path, mime).await
}

async fn review_image(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params((id, kind, index)): Params<(String, String, String)>,
) -> Result<Response, Denied> {
    admin(&authed)?;
    let (Ok(id), Ok(index)) = (id.parse(), index.parse()) else {
        return Ok(not_found());
    };
    let service = server.service.clone();
    let load = move || service.review_image(id, &kind, index);
    Ok(match tokio::task::spawn_blocking(load).await {
        Ok(Some(image)) => {
            let headers = [
                (CONTENT_TYPE, "image/jpeg"),
                (CACHE_CONTROL, PRIVATE_IMMUTABLE),
            ];
            (headers, image).into_response()
        }
        _ => not_found(),
    })
}

async fn audio_file(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params((id, n)): Params<(String, String)>,
    request: Request,
) -> Response {
    let (Ok(id), Ok(n)) = (id.parse(), n.parse::<usize>()) else {
        return not_found();
    };
    let service = server.service.clone();
    let caller = authed.caller();
    let Ok(Ok(path)) =
        tokio::task::spawn_blocking(move || service.audiobook_file(&caller, id, n)).await
    else {
        return not_found();
    };
    let mime = shelfmark_app::audio_mime(&path);
    serve(request, path, mime).await
}

async fn receive(path: &Path, offset: u64, body: Body, limit: u64) -> Result<(), Denied> {
    let failed = |err: std::io::Error| error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string());
    let mut options = tokio::fs::File::options();
    let mut file = options.write(true).create(offset == 0).open(path).await.map_err(failed)?;
    if file.metadata().await.map_err(failed)?.len() < offset {
        return Err(error(StatusCode::CONFLICT, "An earlier part of this upload is missing").into());
    }
    file.set_len(offset).await.map_err(failed)?;
    file.seek(SeekFrom::Start(offset)).await.map_err(failed)?;
    let mut stream = body.into_data_stream();
    let mut size = offset;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| {
            error(
                StatusCode::BAD_REQUEST,
                &format!("the upload was interrupted: {err}"),
            )
        })?;
        size += chunk.len() as u64;
        if size > limit {
            return Err(too_large(limit).into());
        }
        file.write_all(&chunk).await.map_err(failed)?;
    }
    file.sync_all().await.map_err(failed)?;
    Ok(())
}

fn too_large(limit: u64) -> Response {
    error(
        StatusCode::PAYLOAD_TOO_LARGE,
        &format!(
            "The file is larger than the {} MB upload limit",
            limit >> 20
        ),
    )
}

struct Staging(Option<PathBuf>);

impl Staging {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Some(dir) = &self.0 {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn upload_limit(server: &Server, authed: &Authed) -> u64 {
    match authed.admin() {
        true => server.max_upload,
        false => server.max_upload.min(MEMBER_UPLOAD),
    }
}

fn declared(headers: &HeaderMap) -> Option<u64> {
    headers.get(CONTENT_LENGTH)?.to_str().ok()?.parse().ok()
}

async fn upload(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let limit = upload_limit(&server, &authed);
    if declared(&headers).is_some_and(|n| n > limit) {
        return too_large(limit);
    }
    let Some(name) = query.get("name").cloned() else {
        return error(StatusCode::BAD_REQUEST, "the upload needs a name");
    };
    let service = server.service.clone();
    let (token, path) = match tokio::task::spawn_blocking(move || service.upload(&name)).await {
        Ok(Ok(staged)) => staged,
        Ok(Err(err)) => return error(StatusCode::BAD_REQUEST, &err),
        Err(err) => return error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    };
    let staging = Staging(path.parent().map(Path::to_path_buf));
    match receive(&path, 0, body, limit).await {
        Ok(()) => {
            staging.keep();
            Json(Uploaded { token }).into_response()
        }
        Err(response) => response.into_response(),
    }
}

async fn upload_more(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(token): Params<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let limit = upload_limit(&server, &authed);
    let Some(offset) = query.get("offset").and_then(|n| n.parse::<u64>().ok()) else {
        return error(StatusCode::BAD_REQUEST, "the upload needs an offset");
    };
    if offset.saturating_add(declared(&headers).unwrap_or(0)) > limit {
        return too_large(limit);
    }
    let service = server.service.clone();
    let found = {
        let token = token.clone();
        tokio::task::spawn_blocking(move || service.uploaded(&token)).await
    };
    let path = match found {
        Ok(Ok(path)) => path,
        Ok(Err(err)) => return error(StatusCode::NOT_FOUND, &err),
        Err(err) => return error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    };
    let staging = Staging(path.parent().map(Path::to_path_buf));
    let response = match receive(&path, offset, body, limit).await {
        Ok(()) => Json(Uploaded { token }).into_response(),
        Err(response) => response.into_response(),
    };
    if response.status() != StatusCode::PAYLOAD_TOO_LARGE {
        staging.keep();
    }
    response
}

async fn static_files(State(server): State<Server>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path().to_string();
    if ["/api/", "/socket.io/", "/public/"].iter().any(|p| path.starts_with(p)) {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    let response = match ServeDir::new(&server.static_dir)
        .oneshot(Request::from_parts(parts.clone(), body))
        .await
    {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let response = if response.status() == StatusCode::NOT_FOUND && !path.starts_with("/_app/") {
        let index = ServeFile::new(server.static_dir.join("index.html"));
        match index
            .oneshot(Request::from_parts(parts, Body::empty()))
            .await
        {
            Ok(response) => response,
            Err(never) => match never {},
        }
    } else {
        response
    };
    let mut response = response.map(Body::new);
    let cache = if path.starts_with("/_app/immutable/") && response.status().is_success() {
        IMMUTABLE
    } else {
        "no-cache"
    };
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    response
}
