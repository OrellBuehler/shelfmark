use std::collections::HashMap;
use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path as Params, Query, Request, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, COOKIE, USER_AGENT};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Extension, Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64;
use serde_json::{Value, json};
use shelfmark_accounts::{ACCESS_PREFIX, PLAYER, now};
use shelfmark_app::abs::{self, Fail, Listener};

use crate::auth::{Gate, blocking};
use crate::routes::{Server, serve};

const OWNED: [&str; 9] = [
    "/api/me",
    "/api/libraries",
    "/api/items/",
    "/api/session/",
    "/api/authorize",
    "/api/authors/",
    "/api/series/",
    "/api/collections",
    "/api/playlists",
];
const YEARS: i64 = 10 * 365 * 86_400;

pub fn owns(path: &str) -> bool {
    OWNED.iter().any(|prefix| path.starts_with(prefix))
}

#[derive(Clone)]
struct Player {
    who: std::sync::Arc<Listener>,
    token: String,
    key: String,
}

type Args = Query<HashMap<String, String>>;

fn text(status: StatusCode, message: &str) -> Response {
    (status, message.to_owned()).into_response()
}

fn ok() -> Response {
    text(StatusCode::OK, "OK")
}

fn failed(fail: Fail) -> Response {
    let status = StatusCode::from_u16(fail.0).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if status.is_server_error() {
        eprintln!("shelfmark-server: audiobook app request failed: {}", fail.1);
        return text(status, "Internal Server Error");
    }
    text(status, &fail.1)
}

fn reply(result: Result<Value, Fail>) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(fail) => failed(fail),
    }
}

fn done(result: Result<(), Fail>) -> Response {
    match result {
        Ok(()) => ok(),
        Err(fail) => failed(fail),
    }
}

fn body(bytes: &Bytes) -> Value {
    crate::routes::parse(bytes).unwrap_or(Value::Null)
}

fn wrap(name: &str, id: i64, key: &str, kind: Option<&str>) -> String {
    let at = now() / 1000;
    let mut claims = json!({"userId": id.to_string(), "username": name, "iat": at, "key": key});
    if let Some(kind) = kind {
        claims["type"] = json!(kind);
        claims["exp"] = json!(at + YEARS);
    }
    let head = BASE64.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let claims = BASE64.encode(claims.to_string());
    let seal = ring::digest::digest(
        &ring::digest::SHA256,
        format!("{head}.{claims}.{key}").as_bytes(),
    );
    format!("{head}.{claims}.{}", BASE64.encode(seal))
}

fn unwrap(token: &str) -> Option<String> {
    let claims = BASE64.decode(token.split('.').nth(1)?).ok()?;
    let claims: Value = serde_json::from_slice(&claims).ok()?;
    claims["key"]
        .as_str()
        .filter(|k| k.starts_with(ACCESS_PREFIX))
        .map(str::to_owned)
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
}

fn presented(request: &Request) -> Option<String> {
    let bearer = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim().to_owned());
    bearer.or_else(|| {
        request
            .uri()
            .query()?
            .split('&')
            .find_map(|pair| pair.strip_prefix("token=").map(str::to_owned))
    })
}

async fn known(server: &Server, headers: &HeaderMap, token: &str) -> Option<Player> {
    if !matches!(&**server.gate(), Gate::Accounts(_)) || !server.trusts(headers) {
        return None;
    }
    let key = unwrap(token)?;
    let accounts = server.users().clone();
    let secret = key.clone();
    let (user, access) = blocking(move || accounts.resolve_access_token(&secret, now()))
        .await
        .ok()??;
    if !access.scopes.iter().any(|s| s == PLAYER) {
        return None;
    }
    Some(Player {
        token: wrap(&user.name, user.id, &key, None),
        who: std::sync::Arc::new(Listener {
            id: user.id,
            name: user.name,
            created: user.created,
        }),
        key,
    })
}

async fn admit(State(server): State<Server>, mut request: Request, next: Next) -> Response {
    let found = match presented(&request) {
        Some(token) => known(&server, request.headers(), &token).await,
        None => None,
    };
    let Some(player) = found else {
        return text(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    request.extensions_mut().insert(player);
    next.run(request).await
}

async fn work<T: Send + 'static>(
    server: &Server,
    player: &Player,
    job: impl FnOnce(&shelfmark_app::Service, &Listener, &str) -> T + Send + 'static,
) -> T {
    let (service, player) = (server.service.clone(), player.clone());
    blocking(move || job(&service, &player.who, &player.token)).await
}

async fn signed(server: &Server, player: &Player, refresh: Option<bool>) -> Response {
    let (name, id, key) = (player.who.name.clone(), player.who.id, player.key.clone());
    reply(
        work(server, player, move |service, who, token| match refresh {
            None => abs::session(service, who, token, None),
            Some(in_body) => {
                let access = wrap(&name, id, &key, Some("access"));
                let again = in_body.then(|| wrap(&name, id, &key, Some("refresh")));
                let mut payload = abs::session(service, who, &access, Some(again.as_deref()))?;
                payload["user"]["token"] = json!(token);
                Ok(payload)
            }
        })
        .await,
    )
}

fn returns(headers: &HeaderMap) -> bool {
    headers
        .get("x-return-tokens")
        .is_some_and(|v| v.as_bytes() == b"true")
}

fn keep(response: &mut Response, player: &Player, secure: bool) {
    let refresh = wrap(
        &player.who.name,
        player.who.id,
        &player.key,
        Some("refresh"),
    );
    let flag = if secure { "; Secure" } else { "" };
    let value =
        format!("refresh_token={refresh}; HttpOnly; SameSite=Lax; Path=/; Max-Age=2592000{flag}");
    if let Ok(value) = HeaderValue::from_str(&value) {
        response
            .headers_mut()
            .append(axum::http::header::SET_COOKIE, value);
    }
}

async fn login(
    State(server): State<Server>,
    info: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    let Gate::Accounts(cookies) = &**server.gate() else {
        return text(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let sent = body(&bytes);
    let (Some(name), Some(password)) = (sent["username"].as_str(), sent["password"].as_str())
    else {
        return text(StatusCode::BAD_REQUEST, "Bad Request");
    };
    let from = info.map_or_else(
        || "unknown".to_string(),
        |Extension(ConnectInfo(peer))| peer.ip().to_string(),
    );
    let Ok(keys) = cookies.enter(&from, name) else {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({"error": "Too many authentication requests"})),
        )
            .into_response();
    };
    println!("audiobook app sign-in attempt from {from}");
    let app = headers
        .get(USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .and_then(|agent| agent.split(['/', ' ']).next())
        .filter(|app| !app.is_empty())
        .map_or_else(
            || "Audiobook app".to_string(),
            |app| {
                format!(
                    "Audiobook app ({})",
                    app.chars().take(40).collect::<String>()
                )
            },
        );
    let accounts = server.users().clone();
    let (name, password) = (name.to_owned(), password.to_owned());
    let found = blocking(move || accounts.player_login(&name, &password, &app, now())).await;
    let Ok(Some((user, key))) = found else {
        return text(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    cookies.leave(&keys);
    let player = Player {
        token: wrap(&user.name, user.id, &key, None),
        who: std::sync::Arc::new(Listener {
            id: user.id,
            name: user.name,
            created: user.created,
        }),
        key,
    };
    let in_body = returns(&headers);
    let mut response = signed(&server, &player, Some(in_body)).await;
    if !in_body && response.status().is_success() {
        keep(&mut response, &player, cookies.secure);
    }
    response
}

async fn refresh(State(server): State<Server>, headers: HeaderMap) -> Response {
    let sent = headers
        .get("x-refresh-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let in_body = sent.is_some();
    let Some(token) = sent.or_else(|| cookie(&headers, "refresh_token")) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "No refresh token provided"})),
        )
            .into_response();
    };
    let Some(player) = known(&server, &headers, &token).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "Invalid refresh token"})),
        )
            .into_response();
    };
    let mut response = signed(&server, &player, Some(in_body)).await;
    if !in_body && response.status().is_success() {
        keep(&mut response, &player, server.secure_cookies());
    }
    response
}

async fn logout(State(server): State<Server>, headers: HeaderMap) -> Response {
    let token = headers
        .get("x-refresh-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .or_else(|| cookie(&headers, "refresh_token"));
    if let Some(key) = token.as_deref().and_then(unwrap)
        && matches!(&**server.gate(), Gate::Accounts(_))
    {
        let accounts = server.users().clone();
        let _ = blocking(move || accounts.delete_access_token_by_secret(&key)).await;
    }
    Json(json!({"redirect_url": null})).into_response()
}

async fn authorize(State(server): State<Server>, Extension(player): Extension<Player>) -> Response {
    signed(&server, &player, None).await
}

async fn me(State(server): State<Server>, Extension(player): Extension<Player>) -> Response {
    reply(work(&server, &player, abs::me).await)
}

async fn libraries(State(server): State<Server>, Extension(player): Extension<Player>) -> Response {
    reply(work(&server, &player, |s, who, _| abs::libraries(s, who)).await)
}

async fn library(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    Query(query): Args,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::library(s, who, &id, "", &query)
        })
        .await,
    )
}

async fn library_part(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params((id, part)): Params<(String, String)>,
    Query(query): Args,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::library(s, who, &id, &part, &query)
        })
        .await,
    )
}

async fn library_series(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params((_, id)): Params<(String, String)>,
    Query(query): Args,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::series(s, who, &id, &query)
        })
        .await,
    )
}

async fn series(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    Query(query): Args,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::series(s, who, &id, &query)
        })
        .await,
    )
}

async fn author(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    Query(query): Args,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::author(s, who, &id, &query)
        })
        .await,
    )
}

async fn item(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    Query(query): Args,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::item(s, who, &id, &query)
        })
        .await,
    )
}

async fn batch(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    bytes: Bytes,
) -> Response {
    let sent = body(&bytes);
    reply(work(&server, &player, move |s, who, _| abs::batch(s, who, &sent)).await)
}

async fn cover(
    State(server): State<Server>,
    Params(id): Params<String>,
    Query(query): Args,
) -> Response {
    let width = query.get("width").and_then(|w| w.parse().ok());
    let service = server.service.clone();
    match blocking(move || abs::cover(&service, &id, width)).await {
        Some((bytes, mime)) => (
            [
                (CONTENT_TYPE, mime),
                (CACHE_CONTROL, "private, max-age=86400"),
            ],
            bytes,
        )
            .into_response(),
        None => text(StatusCode::NOT_FOUND, "Not Found"),
    }
}

async fn nothing() -> Response {
    text(StatusCode::NOT_FOUND, "Not Found")
}

async fn file(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params((id, ino)): Params<(String, String)>,
    request: Request,
) -> Response {
    match work(&server, &player, move |s, who, _| {
        abs::file(s, who, &id, &ino)
    })
    .await
    {
        Ok(path) => {
            let mime = shelfmark_app::audio_mime(&path);
            serve(request, path, mime).await
        }
        Err(fail) => failed(fail),
    }
}

async fn track(
    State(server): State<Server>,
    Params((session, index)): Params<(String, String)>,
    request: Request,
) -> Response {
    let gate = matches!(&**server.gate(), Gate::Accounts(_)) && server.trusts(request.headers());
    if !gate {
        return text(StatusCode::NOT_FOUND, "Not Found");
    }
    let (service, accounts) = (server.service.clone(), server.users().clone());
    let found = blocking(move || {
        let (user, path) = abs::session_track(&service, &session, &index)?;
        match accounts.user(user) {
            Ok(Some(user)) if !user.disabled => Ok(path),
            _ => Err(Fail(404, "Not Found".into())),
        }
    })
    .await;
    match found {
        Ok(path) => {
            let mime = shelfmark_app::audio_mime(&path);
            serve(request, path, mime).await
        }
        Err(fail) => failed(fail),
    }
}

async fn play(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    bytes: Bytes,
) -> Response {
    let sent = body(&bytes);
    reply(
        work(&server, &player, move |s, who, _| {
            abs::play(s, who, &id, &sent)
        })
        .await,
    )
}

async fn session_open(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::session_open(s, who, &id)
        })
        .await,
    )
}

async fn session_sync(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    bytes: Bytes,
) -> Response {
    let sent = body(&bytes);
    done(
        work(&server, &player, move |s, who, _| {
            abs::session_sync(s, who, &id, &sent)
        })
        .await,
    )
}

async fn session_local(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    bytes: Bytes,
) -> Response {
    let sent = body(&bytes);
    done(
        work(&server, &player, move |s, who, _| {
            abs::session_local(s, who, &sent)
        })
        .await,
    )
}

async fn sessions_local(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    bytes: Bytes,
) -> Response {
    let sent = body(&bytes);
    reply(
        work(&server, &player, move |s, who, _| {
            abs::sessions_local(s, who, &sent)
        })
        .await,
    )
}

async fn progress_all(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
) -> Response {
    reply(work(&server, &player, |s, who, _| abs::progress(s, who, None)).await)
}

async fn progress(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::progress(s, who, Some(&id))
        })
        .await,
    )
}

async fn progress_patch(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    bytes: Bytes,
) -> Response {
    let sent = body(&bytes);
    done(
        work(&server, &player, move |s, who, _| {
            abs::progress_patch(s, who, &id, &sent)
        })
        .await,
    )
}

async fn progress_batch(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    bytes: Bytes,
) -> Response {
    let sent = body(&bytes);
    done(
        work(&server, &player, move |s, who, _| {
            abs::progress_batch(s, who, &sent)
        })
        .await,
    )
}

async fn progress_delete(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
) -> Response {
    done(
        work(&server, &player, move |s, who, _| {
            abs::progress_delete(s, who, &id)
        })
        .await,
    )
}

async fn progress_hide(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
) -> Response {
    reply(
        work(&server, &player, move |s, who, token| {
            abs::progress_hide(s, who, token, &id)
        })
        .await,
    )
}

async fn in_progress(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Query(query): Args,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::in_progress(s, who, &query)
        })
        .await,
    )
}

async fn bookmarks(State(server): State<Server>, Extension(player): Extension<Player>) -> Response {
    reply(work(&server, &player, |s, who, _| abs::bookmarks(s, who, None)).await)
}

async fn item_bookmarks(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::bookmarks(s, who, Some(&id))
        })
        .await,
    )
}

async fn bookmark_add(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    bytes: Bytes,
) -> Response {
    let sent = body(&bytes);
    reply(
        work(&server, &player, move |s, who, _| {
            abs::bookmark_save(s, who, &id, &sent, false)
        })
        .await,
    )
}

async fn bookmark_change(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    bytes: Bytes,
) -> Response {
    let sent = body(&bytes);
    reply(
        work(&server, &player, move |s, who, _| {
            abs::bookmark_save(s, who, &id, &sent, true)
        })
        .await,
    )
}

async fn bookmark_delete(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params((id, time)): Params<(String, String)>,
) -> Response {
    done(
        work(&server, &player, move |s, who, _| {
            abs::bookmark_delete(s, who, &id, &time)
        })
        .await,
    )
}

async fn listening_sessions(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Query(query): Args,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::listening_sessions(s, who, &query, None)
        })
        .await,
    )
}

async fn item_sessions(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
    Params(id): Params<String>,
    Query(query): Args,
) -> Response {
    reply(
        work(&server, &player, move |s, who, _| {
            abs::listening_sessions(s, who, &query, Some(&id))
        })
        .await,
    )
}

async fn listening_stats(
    State(server): State<Server>,
    Extension(player): Extension<Player>,
) -> Response {
    reply(work(&server, &player, |s, who, _| abs::listening_stats(s, who)).await)
}

pub fn router(server: Server) -> Router<Server> {
    let private = Router::new()
        .route("/api/authorize", post(authorize))
        .route("/api/me", get(me))
        .route("/api/me/progress", get(progress_all))
        .route("/api/me/progress/batch/update", patch(progress_batch))
        .route(
            "/api/me/progress/{id}",
            get(progress).patch(progress_patch).delete(progress_delete),
        )
        .route(
            "/api/me/progress/{id}/remove-from-continue-listening",
            get(progress_hide),
        )
        .route("/api/me/items-in-progress", get(in_progress))
        .route("/api/me/bookmarks", get(bookmarks))
        .route("/api/me/bookmarks/{id}", get(item_bookmarks))
        .route(
            "/api/me/item/{id}/bookmark",
            post(bookmark_add).patch(bookmark_change),
        )
        .route("/api/me/item/{id}/bookmark/{time}", delete(bookmark_delete))
        .route("/api/me/listening-sessions", get(listening_sessions))
        .route("/api/me/item/listening-sessions/{id}", get(item_sessions))
        .route("/api/me/listening-stats", get(listening_stats))
        .route("/api/libraries", get(libraries))
        .route("/api/libraries/{id}", get(library))
        .route("/api/libraries/{id}/{part}", get(library_part))
        .route("/api/libraries/{id}/series/{series}", get(library_series))
        .route("/api/series/{id}", get(series))
        .route("/api/authors/{id}", get(author))
        .route(
            "/api/collections",
            get(|| async { Json(json!({"collections": []})) }),
        )
        .route(
            "/api/playlists",
            get(|| async { Json(json!({"playlists": []})) }),
        )
        .route("/api/items/batch/get", post(batch))
        .route("/api/items/{id}", get(item))
        .route("/api/items/{id}/play", post(play))
        .route("/api/items/{id}/file/{ino}", get(file))
        .route("/api/items/{id}/file/{ino}/download", get(file))
        .route("/api/session/local", post(session_local))
        .route("/api/session/local-all", post(sessions_local))
        .route("/api/session/{id}", get(session_open).delete(ok_handler))
        .route("/api/session/{id}/sync", post(session_sync))
        .route("/api/session/{id}/close", post(session_sync))
        .route_layer(middleware::from_fn_with_state(server, admit));
    Router::new()
        .route("/status", get(|| async { Json(abs::status()) }))
        .route("/ping", get(|| async { Json(json!({"success": true})) }))
        .route("/healthcheck", get(ok_handler))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/auth/refresh", post(refresh))
        .route("/public/session/{id}/track/{index}", get(track))
        .route("/api/items/{id}/cover", get(cover))
        .route("/api/authors/{id}/image", get(nothing))
        .merge(private)
}

async fn ok_handler() -> Response {
    ok()
}
