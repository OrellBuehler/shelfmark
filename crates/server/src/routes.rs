use std::any::Any;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Query, RawQuery, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE,
    REFERRER_POLICY, RETRY_AFTER, SET_COOKIE, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Extension, Router};
use axum::{Json, extract::Path as Params};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::StreamExt;
use serde_json::{Value, json};
use shelfmark_app::{Caller, Service};
use tokio::io::AsyncWriteExt;
use tower::ServiceExt;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::timeout::{RequestBodyTimeoutLayer, TimeoutLayer};

use crate::auth::{self, Attempt, Gate, LIFETIME};

const COVER_WIDTHS: &[u32] = &[120, 240, 400, 600, 800, 1200];
const LOGIN_LIMIT: usize = 4096;
const QUICK: Duration = Duration::from_secs(30);
const BODY_IDLE: Duration = Duration::from_secs(60);
const SANDBOX: &str = "sandbox; default-src 'none'";
const IMMUTABLE: &str = "public, max-age=31536000, immutable";
const PRIVATE_IMMUTABLE: &str = "private, max-age=31536000, immutable";
const PRIVATE_REVALIDATE: &str = "private, no-cache";

#[derive(Clone)]
pub struct Server {
    service: Service,
    gate: Arc<Gate>,
    static_dir: PathBuf,
    csp: HeaderValue,
    max_upload: u64,
}

impl Server {
    pub fn new(service: Service, gate: Gate, static_dir: &Path, max_upload: u64) -> Self {
        let index = std::fs::read_to_string(static_dir.join("index.html")).unwrap_or_default();
        Server {
            service,
            gate: Arc::new(gate),
            static_dir: static_dir.to_path_buf(),
            csp: HeaderValue::from_str(&csp(&index)).expect("the policy is plain ASCII"),
            max_upload,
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
    Router::new()
        .route("/api/session", get(session))
        .route(
            "/api/login",
            post(login).layer(DefaultBodyLimit::max(LOGIN_LIMIT)),
        )
        .route("/api/logout", post(logout))
        .route("/api/covers/{id}", get(book_cover))
        .route("/api/covers/a/{id}", get(audiobook_cover))
        .route("/api/books/{id}/{format}", get(book_file))
        .route("/api/audiobooks/{id}/files/{n}", get(audio_file))
        .route("/api/{*rest}", any(|| async { not_found() }))
        .route_layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            QUICK,
        ))
        .route("/api/uploads", post(upload))
        .merge(compressed)
        .layer(middleware::from_fn_with_state(server.clone(), guard))
        .layer(CatchPanicLayer::custom(|_: Box<dyn Any + Send>| {
            error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
        }))
        .layer(RequestBodyTimeoutLayer::new(BODY_IDLE))
        .layer(middleware::from_fn_with_state(server.clone(), headers))
        .with_state(server)
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not found")
}

async fn guard(State(server): State<Server>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if !path.starts_with("/api/") {
        return next.run(request).await;
    }
    let safe = matches!(*request.method(), Method::GET | Method::HEAD);
    if !safe
        && request
            .headers()
            .get("x-shelfmark")
            .is_none_or(|v| v.as_bytes() != b"1")
    {
        return error(StatusCode::FORBIDDEN, "missing X-Shelfmark header");
    }
    let open = matches!(path, "/api/session" | "/api/login" | "/api/logout");
    if !open && !server.gate.allows(request.headers()) {
        return error(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    next.run(request).await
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

fn origin(peer: Option<SocketAddr>, headers: &HeaderMap) -> String {
    let peer = peer.map_or_else(|| "unknown".to_string(), |p| p.ip().to_string());
    match headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        Some(forwarded) => format!("{peer} (forwarded for {forwarded})"),
        None => peer,
    }
}

async fn headers(State(server): State<Server>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    let file = path.starts_with("/api/books/") || path.starts_with("/api/audiobooks/");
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
        } else {
            server.csp.clone()
        },
    );
    headers.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    response
}

async fn session(State(server): State<Server>, headers: HeaderMap) -> Response {
    Json(json!({
        "authenticated": server.gate.allows(&headers),
        "auth": server.gate.kind(),
        "version": env!("CARGO_PKG_VERSION"),
    }))
    .into_response()
}

async fn login(
    State(server): State<Server>,
    info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Gate::Password(sessions) = &*server.gate else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let password = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v.get("password")?.as_str().map(str::to_string));
    let Some(password) = password else {
        return error(StatusCode::BAD_REQUEST, "expected {\"password\": \"...\"}");
    };
    let from = origin(info.map(|Extension(ConnectInfo(peer))| peer), &headers);
    match sessions.attempt(&password, &from) {
        Attempt::Accepted => {
            let cookie = auth::cookie(&sessions.issue(auth::now()), LIFETIME, sessions.secure);
            (StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]).into_response()
        }
        Attempt::Wrong => error(StatusCode::UNAUTHORIZED, "Wrong password"),
        Attempt::Throttled(wait) => {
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
    }
}

async fn logout(State(server): State<Server>, headers: HeaderMap) -> Response {
    let Gate::Password(sessions) = &*server.gate else {
        return StatusCode::NO_CONTENT.into_response();
    };
    if server.gate.allows(&headers)
        && let Err(err) = sessions.revoke(auth::now())
    {
        eprintln!("shelfmark-server: could not save the sign-out: {err}");
    }
    let cookie = auth::cookie("", 0, sessions.secure);
    (StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]).into_response()
}

fn args(body: &[u8]) -> Result<Value, String> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(json!({}));
    }
    serde_json::from_slice(body).map_err(|err| format!("invalid JSON body: {err}"))
}

async fn rpc(State(server): State<Server>, Params(op): Params<String>, body: Bytes) -> Response {
    let args = match args(&body) {
        Ok(args) => args,
        Err(err) => return error(StatusCode::BAD_REQUEST, &err),
    };
    match server.service.call(&Caller::local(), &op, args).await {
        Ok(raw) => ([(CONTENT_TYPE, "application/json")], raw.get().to_string()).into_response(),
        Err(err) => error(StatusCode::BAD_REQUEST, &err),
    }
}

async fn start_job(
    State(server): State<Server>,
    Params(op): Params<String>,
    body: Bytes,
) -> Response {
    let args = match args(&body) {
        Ok(args) => args,
        Err(err) => return error(StatusCode::BAD_REQUEST, &err),
    };
    let service = server.service.clone();
    match tokio::task::spawn_blocking(move || service.start(&Caller::local(), &op, args, |_| {}))
        .await
    {
        Ok(Ok(id)) => Json(json!({ "id": id })).into_response(),
        Ok(Err(err)) => error(StatusCode::BAD_REQUEST, &err),
        Err(err) => error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

async fn jobs(State(server): State<Server>) -> Response {
    Json(server.service.jobs(&Caller::local())).into_response()
}

async fn job(State(server): State<Server>, Params(key): Params<String>) -> Response {
    match key
        .parse()
        .ok()
        .and_then(|id| server.service.job(&Caller::local(), id))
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

async fn cover(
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
    Params(id): Params<String>,
    RawQuery(query): RawQuery,
) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    cover(server, query, move |service, width| {
        service.audiobook_cover(id, width)
    })
    .await
}

fn disposition(path: &Path) -> HeaderValue {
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

async fn serve(request: Request, path: PathBuf, mime: &'static str) -> Response {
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

fn audio_mime(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some("m4b" | "m4a" | "mp4" | "aac") => "audio/mp4",
        Some("mp3") => "audio/mpeg",
        Some("ogg" | "oga" | "opus") => "audio/ogg",
        Some("flac") => "audio/flac",
        Some("wav") => "audio/wav",
        _ => "application/octet-stream",
    }
}

async fn audio_file(
    State(server): State<Server>,
    Params((id, n)): Params<(String, String)>,
    request: Request,
) -> Response {
    let (Ok(id), Ok(n)) = (id.parse(), n.parse::<usize>()) else {
        return not_found();
    };
    let service = server.service.clone();
    let Ok(Ok(files)) = tokio::task::spawn_blocking(move || service.audiobook_files(id)).await
    else {
        return not_found();
    };
    let Some(path) = files.into_iter().nth(n) else {
        return not_found();
    };
    let mime = audio_mime(&path);
    serve(request, path, mime).await
}

async fn receive(path: &Path, body: Body, limit: u64) -> Result<(), Response> {
    let failed = |err: std::io::Error| error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string());
    let mut file = tokio::fs::File::create(path).await.map_err(failed)?;
    let mut stream = body.into_data_stream();
    let mut size = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| {
            error(
                StatusCode::BAD_REQUEST,
                &format!("the upload was interrupted: {err}"),
            )
        })?;
        size += chunk.len() as u64;
        if size > limit {
            return Err(too_large(limit));
        }
        file.write_all(&chunk).await.map_err(failed)?;
    }
    file.sync_all().await.map_err(failed)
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

async fn upload(
    State(server): State<Server>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let declared = headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    if declared.is_some_and(|n| n > server.max_upload) {
        return too_large(server.max_upload);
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
    match receive(&path, body, server.max_upload).await {
        Ok(()) => Json(json!({ "token": token })).into_response(),
        Err(response) => {
            if let Some(dir) = path.parent() {
                let _ = tokio::fs::remove_dir_all(dir).await;
            }
            response
        }
    }
}

async fn static_files(State(server): State<Server>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path().to_string();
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
