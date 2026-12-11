use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::FutureExt;
use serde_json::{Value, json};
use shelfmark_app::{Hosted, Service};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::auth::{self, Gate, LIFETIME, PENALTY, ProxySecret, Sessions};
use crate::routes::{Server, csp, router, snap};
use crate::{Limits, config, serve};

const PASSWORD: &str = "correct horse";
const SECRET: &[u8] = &[7; 32];
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
const INDEX: &str = "<!doctype html><html><head><title>Shelfmark</title></head><body><div><script>\n\tconsole.log(1);\n</script></div><script src=\"/_app/immutable/app.js\"></script></body></html>";

struct Fixture {
    dir: TempDir,
    app: Router,
}

fn fixture(gate: impl FnOnce(&Path) -> Gate, max_upload: u64) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let gate = gate(dir.path());
    let build = dir.path().join("build");
    std::fs::create_dir_all(build.join("_app").join("immutable")).unwrap();
    std::fs::create_dir_all(dir.path().join("media")).unwrap();
    std::fs::write(build.join("index.html"), INDEX).unwrap();
    std::fs::write(
        build.join("_app").join("immutable").join("app.js"),
        "console.log('app');".repeat(20),
    )
    .unwrap();
    std::fs::write(build.join("favicon.svg"), "<svg/>").unwrap();
    let service = Service::hosted(
        &dir.path().join("data").join("config"),
        &dir.path().join("data").join("cache"),
        Hosted {
            library: dir.path().join("library"),
            media_roots: vec![dir.path().join("media")],
            uploads: dir.path().join("data").join("uploads"),
        },
        None,
    )
    .unwrap();
    let app = router(Server::new(service, gate, &build, max_upload));
    Fixture { dir, app }
}

fn sessions(dir: &Path) -> Sessions {
    Sessions::new(SECRET, PASSWORD, dir.join("session.revoked"), true).unwrap()
}

fn password(dir: &Path) -> Gate {
    Gate::Password(Box::new(sessions(dir)))
}

fn proxy(_: &Path) -> Gate {
    Gate::Proxy(None)
}

struct Reply {
    status: StatusCode,
    headers: header::HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    fn header(&self, name: header::HeaderName) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }
}

async fn send(app: &Router, request: Request<Body>) -> Reply {
    let response: Response<Body> = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    Reply {
        status,
        headers,
        body,
    }
}

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut request = Request::get(uri);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    request.body(Body::empty()).unwrap()
}

fn post(uri: &str, cookie: Option<&str>, body: impl Into<Body>) -> Request<Body> {
    let mut request = Request::post(uri).header("x-shelfmark", "1");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    request.body(body.into()).unwrap()
}

async fn sign_in(app: &Router) -> String {
    let reply = send(
        app,
        post(
            "/api/login",
            None,
            json!({ "password": PASSWORD }).to_string(),
        ),
    )
    .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    reply
        .header(header::SET_COOKIE)
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

async fn rpc(app: &Router, cookie: &str, op: &str, args: Value) -> Reply {
    send(
        app,
        post(&format!("/api/rpc/{op}"), Some(cookie), args.to_string()),
    )
    .await
}

fn epub() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    zip.start_file("META-INF/container.xml", stored).unwrap();
    zip.write_all(br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
    zip.start_file("content.opf", stored).unwrap();
    zip.write_all(br#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">x</dc:identifier><dc:title>Dune: Messiah</dc:title><dc:creator>Frank Herbert</dc:creator></metadata><manifest/><spine/></package>"#).unwrap();
    zip.finish().unwrap().into_inner()
}

async fn upload(app: &Router, cookie: &str, name: &str, body: Vec<u8>) -> Reply {
    send(
        app,
        post(&format!("/api/uploads?name={name}"), Some(cookie), body),
    )
    .await
}

fn login(password: &str) -> Request<Body> {
    post(
        "/api/login",
        None,
        json!({ "password": password }).to_string(),
    )
}

#[tokio::test(start_paused = true)]
async fn signing_in_and_out_sets_and_clears_the_session_cookie() {
    let f = fixture(password, 1 << 20);
    let session = send(&f.app, get("/api/session", None)).await;
    assert_eq!(session.status, StatusCode::OK);
    assert_eq!(
        session.json(),
        json!({"authenticated": false, "auth": "password", "version": env!("CARGO_PKG_VERSION")})
    );

    let wrong = send(&f.app, login("nope")).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.json(), json!({"error": "Wrong password"}));
    assert!(wrong.headers.get(header::SET_COOKIE).is_none());
    let malformed = send(&f.app, post("/api/login", None, "password")).await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    tokio::time::advance(PENALTY).await;

    let login = send(
        &f.app,
        post(
            "/api/login",
            None,
            json!({"password": PASSWORD}).to_string(),
        ),
    )
    .await;
    assert_eq!(login.status, StatusCode::NO_CONTENT);
    let set = login.header(header::SET_COOKIE).to_string();
    assert!(set.starts_with("shelfmark_session="), "{set}");
    for attribute in [
        "; Path=/",
        "; HttpOnly",
        "; SameSite=Strict",
        "; Max-Age=2592000",
        "; Secure",
    ] {
        assert!(set.contains(attribute), "{set} lacks {attribute}");
    }
    let cookie = set.split(';').next().unwrap();
    let session = send(&f.app, get("/api/session", Some(cookie))).await;
    assert_eq!(session.json()["authenticated"], true);

    let logout = send(&f.app, post("/api/logout", Some(cookie), "")).await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    assert_eq!(
        logout.header(header::SET_COOKIE),
        "shelfmark_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0; Secure"
    );
}

#[test]
fn the_cookie_is_only_left_insecure_when_asked() {
    assert_eq!(
        auth::cookie("v", 5, false),
        "shelfmark_session=v; Path=/; HttpOnly; SameSite=Strict; Max-Age=5"
    );
    let dir = tempfile::tempdir().unwrap();
    let plain = Sessions::new(SECRET, PASSWORD, dir.path().join("r"), false).unwrap();
    assert!(!plain.secure);
    assert!(sessions(dir.path()).secure);
}

#[tokio::test(start_paused = true)]
async fn a_wrong_password_blocks_every_attempt_for_a_second_without_queueing() {
    let f = fixture(password, 1 << 20);
    let first = f.app.clone().oneshot(login("guess one"));
    let reply = first.now_or_never();
    drop(reply);

    let started = tokio::time::Instant::now();
    let throttled = send(&f.app, login(PASSWORD)).await;
    assert_eq!(
        started.elapsed(),
        Duration::ZERO,
        "answered without waiting"
    );
    assert_eq!(throttled.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(throttled.header(header::RETRY_AFTER), "1");
    assert!(
        throttled.json()["error"]
            .as_str()
            .unwrap()
            .contains("Too many")
    );
    assert!(throttled.headers.get(header::SET_COOKIE).is_none());

    tokio::time::advance(PENALTY / 2).await;
    for guess in ["guess two", PASSWORD] {
        let reply = send(&f.app, login(guess)).await;
        assert_eq!(reply.status, StatusCode::TOO_MANY_REQUESTS, "{guess}");
    }
    tokio::time::advance(PENALTY / 2).await;
    let accepted = send(&f.app, login(PASSWORD)).await;
    assert_eq!(accepted.status, StatusCode::NO_CONTENT);
    assert!(
        accepted
            .header(header::SET_COOKIE)
            .starts_with("shelfmark_session=")
    );

    let again = send(&f.app, login(PASSWORD)).await;
    assert_eq!(
        again.status,
        StatusCode::NO_CONTENT,
        "success sets no penalty"
    );
    let wrong = send(&f.app, login("guess three")).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    tokio::time::advance(PENALTY * 5).await;
    let wrong = send(&f.app, login("guess four")).await;
    assert_eq!(
        wrong.status,
        StatusCode::UNAUTHORIZED,
        "the penalty does not add up"
    );

    tokio::time::advance(PENALTY).await;
    let huge = json!({ "password": "x".repeat(5000) }).to_string();
    let refused = send(&f.app, post("/api/login", None, huge)).await;
    assert_eq!(refused.status, StatusCode::PAYLOAD_TOO_LARGE);
    let accepted = send(&f.app, login(PASSWORD)).await;
    assert_eq!(
        accepted.status,
        StatusCode::NO_CONTENT,
        "an oversized body is not an attempt"
    );
}

#[tokio::test(start_paused = true)]
async fn signing_out_revokes_every_session_and_survives_a_restart() {
    let f = fixture(password, 1 << 20);
    let first = sign_in(&f.app).await;
    let second = sign_in(&f.app).await;
    let ok = |reply: Reply| reply.status == StatusCode::OK;
    assert!(ok(send(&f.app, get("/api/jobs", Some(&second))).await));

    let stranger = send(&f.app, post("/api/logout", None, "")).await;
    assert_eq!(stranger.status, StatusCode::NO_CONTENT);
    assert!(
        ok(send(&f.app, get("/api/jobs", Some(&first))).await),
        "signing out without a session revokes nothing"
    );

    send(&f.app, post("/api/logout", Some(&first), "")).await;
    for cookie in [&first, &second] {
        let reply = send(&f.app, get("/api/jobs", Some(cookie))).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let fresh = sign_in(&f.app).await;
    assert!(ok(send(&f.app, get("/api/jobs", Some(&fresh))).await));

    let restarted = sessions(f.dir.path());
    let now = auth::now();
    let value = |cookie: &str| cookie.split_once('=').unwrap().1.to_string();
    assert!(!restarted.valid(&value(&first), now));
    assert!(!restarted.valid(&value(&second), now));
    assert!(restarted.valid(&value(&fresh), now));
    std::fs::write(f.dir.path().join("session.revoked"), "garbage").unwrap();
    assert!(!sessions(f.dir.path()).valid(&value(&fresh), now));
}

#[tokio::test]
async fn everything_else_under_api_needs_a_session() {
    let f = fixture(password, 1 << 20);
    for request in [
        post("/api/rpc/list_books", None, "{}"),
        post("/api/jobs/audio_scan", None, "{}"),
        post("/api/uploads?name=a.epub", None, "x"),
        get("/api/jobs", None),
        get("/api/jobs/1", None),
        get("/api/covers/1", None),
        get("/api/covers/a/1", None),
        get("/api/books/1/EPUB", None),
        get("/api/audiobooks/1/files/0", None),
        get("/api/nothing/here", None),
        get("/api/rpc/list_books", None),
    ] {
        let uri = request.uri().to_string();
        let reply = send(&f.app, request).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(reply.json(), json!({"error": "unauthorized"}), "{uri}");
        assert!(reply.headers.get("access-control-allow-origin").is_none());
    }
}

#[tokio::test]
async fn forged_and_expired_cookies_are_rejected() {
    let f = fixture(password, 1 << 20);
    let scratch = tempfile::tempdir().unwrap();
    let revocation = scratch.path().join("r");
    let sessions = sessions(scratch.path());
    let other_secret = Sessions::new(&[8; 32], PASSWORD, revocation.clone(), true).unwrap();
    let other_password = Sessions::new(SECRET, "something else!", revocation, true).unwrap();
    let now = auth::now();
    let valid = sessions.issue(now);
    let (expiry, tag) = valid.split_once('.').unwrap();
    let forged = [
        sessions.issue(now - LIFETIME * 1000 - 1),
        other_secret.issue(now),
        other_password.issue(now),
        format!("{}.{tag}", expiry.parse::<u64>().unwrap() + 1),
        format!("{expiry}.{}", "0".repeat(64)),
        format!("{expiry}.{}", &tag[..62]),
        format!("+{expiry}.{tag}"),
        format!("{expiry}{tag}"),
        "9999999999.zz".into(),
        String::new(),
    ];
    for value in forged {
        let reply = send(
            &f.app,
            get("/api/jobs", Some(&format!("shelfmark_session={value}"))),
        )
        .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{value}");
    }
    let mixed = format!("theme=dark; shelfmark_session=bad; shelfmark_session={valid}");
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&mixed))).await.status,
        StatusCode::OK
    );
    assert_eq!(
        send(
            &f.app,
            get("/api/jobs", Some(&format!("xshelfmark_session={valid}")))
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn posts_without_the_csrf_header_are_forbidden() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    for value in [None, Some("0"), Some("true")] {
        let mut request = Request::post("/api/rpc/list_books").header(header::COOKIE, &cookie);
        if let Some(value) = value {
            request = request.header("x-shelfmark", value);
        }
        let reply = send(&f.app, request.body(Body::from("{}")).unwrap()).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{value:?}");
    }
    let login = Request::post("/api/login")
        .body(Body::from(json!({"password": PASSWORD}).to_string()))
        .unwrap();
    let reply = send(&f.app, login).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert!(reply.headers.get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn rpc_returns_the_op_result_or_its_bare_error() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let books = rpc(&f.app, &cookie, "list_books", json!({"query": {}})).await;
    assert_eq!(books.status, StatusCode::OK);
    assert_eq!(books.header(header::CONTENT_TYPE), "application/json");
    assert_eq!(books.json(), json!([]));

    let empty = send(&f.app, post("/api/rpc/current_library", Some(&cookie), "")).await;
    assert_eq!(empty.json()["bookCount"], 0);
    let unit = rpc(
        &f.app,
        &cookie,
        "set_saved_searches",
        json!({"searches": []}),
    )
    .await;
    assert_eq!(unit.status, StatusCode::OK);
    assert_eq!(unit.body, b"null");

    for (op, args, message) in [
        ("nope", json!({}), "Command nope not found".to_string()),
        (
            "open_library",
            json!({"path": "/"}),
            "Command open_library is not available on a Shelfmark server".to_string(),
        ),
        (
            "get_book",
            json!({}),
            "invalid args `id` for command `get_book`: command get_book missing required key id"
                .to_string(),
        ),
        (
            "add_books",
            json!({"paths": ["/etc/passwd"]}),
            "Not a file uploaded to this server: /etc/passwd".to_string(),
        ),
    ] {
        let reply = rpc(&f.app, &cookie, op, args).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{op}");
        assert_eq!(reply.json(), json!({ "error": message }), "{op}");
    }
    let bad = send(&f.app, post("/api/rpc/list_books", Some(&cookie), "{")).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert!(
        bad.json()["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid JSON body")
    );
}

#[tokio::test]
async fn an_uploaded_book_is_added_and_served_with_ranges() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let book = epub();
    let staged = upload(
        &f.app,
        &cookie,
        "..%2F..%2FDune%20Messiah.epub",
        book.clone(),
    )
    .await;
    assert_eq!(staged.status, StatusCode::OK);
    let token = staged.json()["token"].as_str().unwrap().to_string();
    assert_eq!(token.len(), 32);

    let added = rpc(&f.app, &cookie, "add_books", json!({"paths": [token]})).await;
    assert_eq!(added.status, StatusCode::OK);
    let outcome = &added.json()[0];
    assert_eq!(outcome["error"], Value::Null);
    assert!(
        outcome["path"]
            .as_str()
            .unwrap()
            .ends_with("/Dune Messiah.epub")
    );
    let id = outcome["bookId"].as_i64().unwrap();
    let again = rpc(&f.app, &cookie, "add_books", json!({"paths": [token]})).await;
    assert_eq!(
        again.status,
        StatusCode::BAD_REQUEST,
        "an upload is consumed once"
    );

    let mut ranged = get(&format!("/api/books/{id}/EPUB"), Some(&cookie));
    ranged
        .headers_mut()
        .insert(header::RANGE, "bytes=0-99".parse().unwrap());
    let part = send(&f.app, ranged).await;
    assert_eq!(part.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        part.header(header::CONTENT_RANGE),
        format!("bytes 0-99/{}", book.len())
    );
    assert_eq!(part.body, book[..100]);
    assert_eq!(part.header(header::CONTENT_TYPE), "application/epub+zip");
    assert!(part.headers.get(header::CONTENT_ENCODING).is_none());

    let whole = send(&f.app, get(&format!("/api/books/{id}/epub"), Some(&cookie))).await;
    assert_eq!(whole.status, StatusCode::OK);
    assert_eq!(whole.body, book);
    let download = send(
        &f.app,
        get(&format!("/api/books/{id}/EPUB?download"), Some(&cookie)),
    )
    .await;
    for reply in [&part, &whole, &download] {
        let disposition = reply.header(header::CONTENT_DISPOSITION);
        assert!(
            disposition.starts_with("attachment; filename=\""),
            "{disposition}"
        );
        assert!(disposition.contains("filename*=UTF-8''"), "{disposition}");
        assert!(!disposition[..disposition.find(';').unwrap()].contains('/'));
        assert_eq!(
            reply.header(header::CONTENT_SECURITY_POLICY),
            "sandbox; default-src 'none'"
        );
        assert_eq!(reply.header(header::X_CONTENT_TYPE_OPTIONS), "nosniff");
    }

    for missing in [
        format!("/api/books/{id}/PDF"),
        "/api/books/999/EPUB".to_string(),
        "/api/books/x/EPUB".to_string(),
        "/api/audiobooks/1/files/0".to_string(),
    ] {
        let reply = send(&f.app, get(&missing, Some(&cookie))).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{missing}");
    }
}

#[tokio::test]
async fn uploads_are_capped_and_need_a_usable_name() {
    let f = fixture(password, 1000);
    let cookie = sign_in(&f.app).await;
    let big = upload(&f.app, &cookie, "big.epub", vec![0; 1001]).await;
    assert_eq!(big.status, StatusCode::PAYLOAD_TOO_LARGE);
    let streamed = Body::from_stream(futures_util::stream::iter(
        (0..3).map(|_| Ok::<_, std::io::Error>(vec![0u8; 400])),
    ));
    let chunked = send(
        &f.app,
        post("/api/uploads?name=big.epub", Some(&cookie), streamed),
    )
    .await;
    assert_eq!(chunked.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        std::fs::read_dir(f.dir.path().join("data").join("uploads"))
            .unwrap()
            .count(),
        0,
        "a refused upload leaves nothing behind"
    );
    let nameless = send(&f.app, post("/api/uploads", Some(&cookie), "x")).await;
    assert_eq!(nameless.status, StatusCode::BAD_REQUEST);
    let dots = upload(&f.app, &cookie, "..", b"x".to_vec()).await;
    assert_eq!(dots.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        upload(&f.app, &cookie, "ok.epub", vec![1; 1000])
            .await
            .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn covers_are_served_with_their_type_or_404() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    for missing in [
        "/api/covers/1",
        "/api/covers/a/1",
        "/api/covers/x",
        "/api/covers/a/x",
    ] {
        let reply = send(&f.app, get(missing, Some(&cookie))).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{missing}");
        assert_eq!(reply.json(), json!({"error": "not found"}));
    }
    let staged = upload(&f.app, &cookie, "Dune.epub", epub()).await;
    let token = staged.json()["token"].as_str().unwrap().to_string();
    let added = rpc(&f.app, &cookie, "add_books", json!({"paths": [token]})).await;
    let id = added.json()[0]["bookId"].as_i64().unwrap();
    let image = upload(&f.app, &cookie, "cover.png", BASE64.decode(PIXEL).unwrap()).await;
    let token = image.json()["token"].as_str().unwrap().to_string();
    let set = rpc(
        &f.app,
        &cookie,
        "set_cover_from_file",
        json!({"id": id, "path": token}),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "{:?}", set.json());

    let versioned = send(
        &f.app,
        get(&format!("/api/covers/{id}?w=97&v=2026"), Some(&cookie)),
    )
    .await;
    assert_eq!(versioned.status, StatusCode::OK);
    assert_eq!(versioned.header(header::CONTENT_TYPE), "image/jpeg");
    assert_eq!(
        versioned.header(header::CACHE_CONTROL),
        "private, max-age=31536000, immutable"
    );
    let plain = send(&f.app, get(&format!("/api/covers/{id}"), Some(&cookie))).await;
    assert_eq!(plain.header(header::CACHE_CONTROL), "private, no-cache");
    let odd = send(
        &f.app,
        get(&format!("/api/covers/{id}?w=abc"), Some(&cookie)),
    )
    .await;
    assert_eq!(odd.status, StatusCode::OK);
}

#[test]
fn requested_cover_widths_snap_to_a_few_sizes() {
    let snapped: Vec<u32> = [0, 1, 96, 120, 121, 300, 450, 600, 799, 1000, 5000]
        .into_iter()
        .map(snap)
        .collect();
    assert_eq!(
        snapped,
        vec![120, 120, 120, 120, 240, 400, 600, 600, 800, 1200, 1200]
    );
}

#[tokio::test]
async fn a_job_can_be_started_and_polled_until_it_ends() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let started = send(&f.app, post("/api/jobs/audio_scan", Some(&cookie), "")).await;
    assert_eq!(started.status, StatusCode::OK);
    let id = started.json()["id"].as_u64().unwrap();
    let mut snapshot = Value::Null;
    for _ in 0..300 {
        snapshot = send(&f.app, get(&format!("/api/jobs/{id}"), Some(&cookie)))
            .await
            .json();
        if snapshot["event"]["event"]
            .as_str()
            .is_some_and(|e| e != "progress")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(snapshot["id"], id);
    assert_eq!(snapshot["op"], "audio_scan");
    assert_eq!(snapshot["event"]["event"], "done");
    assert_eq!(snapshot["event"]["result"]["complete"], true);
    let all = send(&f.app, get("/api/jobs", Some(&cookie))).await.json();
    assert_eq!(all, json!([snapshot]));

    assert_eq!(
        send(&f.app, get("/api/jobs/999", Some(&cookie)))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let refused = send(&f.app, post("/api/jobs/nope", Some(&cookie), "{}")).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(refused.json(), json!({"error": "Command nope not found"}));
    let cancel = rpc(&f.app, &cookie, "job_cancel", json!({"id": id})).await;
    assert_eq!(cancel.status, StatusCode::OK);
}

#[tokio::test]
async fn the_interface_is_served_with_an_spa_fallback_and_cache_rules() {
    let f = fixture(password, 1 << 20);
    for path in ["/", "/reader/5", "/settings/deep/link"] {
        let reply = send(&f.app, get(path, None)).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}");
        assert_eq!(reply.body, INDEX.as_bytes(), "{path}");
        assert_eq!(reply.header(header::CACHE_CONTROL), "no-cache", "{path}");
        assert!(reply.header(header::CONTENT_TYPE).starts_with("text/html"));
    }
    let asset = send(&f.app, get("/_app/immutable/app.js", None)).await;
    assert_eq!(asset.status, StatusCode::OK);
    assert_eq!(
        asset.header(header::CACHE_CONTROL),
        "public, max-age=31536000, immutable"
    );
    let missing = send(&f.app, get("/_app/immutable/missing.js", None)).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.header(header::CACHE_CONTROL), "no-cache");
    let icon = send(&f.app, get("/favicon.svg", None)).await;
    assert_eq!(icon.header(header::CACHE_CONTROL), "no-cache");

    let zipped = send(
        &f.app,
        Request::get("/_app/immutable/app.js")
            .header(header::ACCEPT_ENCODING, "gzip")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(zipped.header(header::CONTENT_ENCODING), "gzip");

    let page = send(&f.app, get("/", None)).await;
    assert_eq!(page.header(header::X_CONTENT_TYPE_OPTIONS), "nosniff");
    assert_eq!(page.header(header::X_FRAME_OPTIONS), "DENY");
    assert_eq!(page.header(header::REFERRER_POLICY), "same-origin");
    let policy = page.header(header::CONTENT_SECURITY_POLICY);
    assert!(
        !policy.contains("frame-ancestors"),
        "WebKit applies frame-ancestors to the reader's blob frames"
    );
    let digest = ring::digest::digest(&ring::digest::SHA256, b"\n\tconsole.log(1);\n");
    assert!(policy.contains(&format!("'sha256-{}'", BASE64.encode(digest))));
    assert_eq!(policy.matches("'sha256-").count(), 1);
    let api = send(&f.app, get("/api/session", None)).await;
    assert_eq!(api.header(header::CONTENT_SECURITY_POLICY), policy);
}

#[tokio::test]
async fn behind_a_signing_proxy_no_login_is_needed_but_posts_still_need_the_header() {
    let f = fixture(proxy, 1 << 20);
    let session = send(&f.app, get("/api/session", None)).await;
    assert_eq!(session.json()["authenticated"], true);
    assert_eq!(session.json()["auth"], "proxy");
    let books = send(
        &f.app,
        post(
            "/api/rpc/list_books",
            None,
            json!({"query": {}}).to_string(),
        ),
    )
    .await;
    assert_eq!(books.status, StatusCode::OK);
    let login = send(&f.app, post("/api/login", None, "{}")).await;
    assert_eq!(login.status, StatusCode::NO_CONTENT);
    let no_header = Request::post("/api/rpc/list_books")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(send(&f.app, no_header).await.status, StatusCode::FORBIDDEN);
    let logout = send(&f.app, post("/api/logout", None, "")).await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    assert!(logout.headers.get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn a_proxy_secret_must_come_with_every_api_request() {
    const SHARED: &str = "0123456789abcdef0123456789abcdef";
    let f = fixture(
        |_| Gate::Proxy(Some(Box::new(ProxySecret::new(SHARED).unwrap()))),
        1 << 20,
    );
    let with = |value: Option<&str>| {
        let mut request = Request::post("/api/rpc/list_books").header("x-shelfmark", "1");
        if let Some(value) = value {
            request = request.header("x-shelfmark-proxy-secret", value);
        }
        request
            .body(Body::from(json!({"query": {}}).to_string()))
            .unwrap()
    };
    for value in [None, Some(""), Some("0123456789abcdef0123456789abcdeX")] {
        assert_eq!(
            send(&f.app, with(value)).await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        send(&f.app, with(Some(SHARED))).await.status,
        StatusCode::OK
    );
    let session = send(&f.app, get("/api/session", None)).await;
    assert_eq!(session.json()["authenticated"], false);
    assert_eq!(session.json()["auth"], "proxy");
    assert_eq!(send(&f.app, get("/", None)).await.status, StatusCode::OK);
}

fn fb2() -> Vec<u8> {
    br#"<?xml version="1.0" encoding="utf-8"?><FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><description><title-info><book-title>Inline</book-title></title-info></description><body><section><p><a href="javascript:alert(1)">x</a></p></section></body></FictionBook>"#.to_vec()
}

#[tokio::test]
async fn book_files_are_inert_attachments_whatever_their_format() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let staged = upload(&f.app, &cookie, "Inline.fb2", fb2()).await;
    let token = staged.json()["token"].as_str().unwrap().to_string();
    let added = rpc(&f.app, &cookie, "add_books", json!({"paths": [token]})).await;
    let id = added.json()[0]["bookId"].as_i64().unwrap();
    for uri in [
        format!("/api/books/{id}/FB2"),
        format!("/api/books/{id}/fb2?download"),
    ] {
        let reply = send(&f.app, get(&uri, Some(&cookie))).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
        assert_eq!(reply.body, fb2());
        assert_eq!(
            reply.header(header::CONTENT_TYPE),
            "application/octet-stream"
        );
        assert!(
            reply
                .header(header::CONTENT_DISPOSITION)
                .starts_with("attachment;")
        );
        assert_eq!(
            reply.header(header::CONTENT_SECURITY_POLICY),
            "sandbox; default-src 'none'"
        );
        assert_eq!(reply.header(header::X_CONTENT_TYPE_OPTIONS), "nosniff");
    }
    let missing = send(&f.app, get(&format!("/api/books/{id}/EPUB"), Some(&cookie))).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.header(header::CONTENT_TYPE), "application/json");
}

async fn listening(
    app: Router,
    limits: Limits,
) -> (std::net::SocketAddr, tokio::sync::oneshot::Sender<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(serve(listener, app, limits, async move {
        let _ = stopped.await;
    }));
    (addr, stop)
}

fn closed_within(stream: &mut std::net::TcpStream, limit: Duration) -> bool {
    stream.set_read_timeout(Some(limit)).unwrap();
    let mut rest = Vec::new();
    match stream.read_to_end(&mut rest) {
        Ok(_) => true,
        Err(err) => err.kind() == std::io::ErrorKind::ConnectionReset,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn half_sent_headers_and_idle_connections_are_closed() {
    let f = fixture(password, 1 << 20);
    let limits = Limits {
        header: Duration::from_millis(300),
        stall: Duration::from_millis(300),
        connections: 1,
    };
    let (addr, stop) = listening(f.app.clone(), limits).await;
    tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        let mut slow = std::net::TcpStream::connect(addr).unwrap();
        slow.write_all(b"GET /api/session HTTP/1.1\r\nHost: x\r\n")
            .unwrap();
        let mut waiting = std::net::TcpStream::connect(addr).unwrap();
        waiting
            .write_all(b"GET /api/session HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .unwrap();
        waiting
            .set_read_timeout(Some(Duration::from_millis(150)))
            .unwrap();
        let mut byte = [0u8; 1];
        let early = waiting.read(&mut byte).unwrap_err().kind();
        assert!(
            matches!(
                early,
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
            "the second connection waits for the only slot"
        );
        assert!(closed_within(&mut slow, Duration::from_secs(5)));
        assert!(started.elapsed() >= Duration::from_millis(250));
        waiting
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut answer = String::new();
        waiting.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

        let mut idle = std::net::TcpStream::connect(addr).unwrap();
        idle.write_all(b"GET /api/session HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let mut head = [0u8; 12];
        idle.read_exact(&mut head).unwrap();
        assert_eq!(&head, b"HTTP/1.1 200");
        assert!(
            closed_within(&mut idle, Duration::from_secs(5)),
            "an idle keep-alive connection is closed"
        );
    })
    .await
    .unwrap();
    let _ = stop.send(());
}

#[test]
fn the_policy_hashes_every_inline_script() {
    let page =
        "<script>a()</script><script type=\"module\" src=\"/x.js\"></script><script>b()</script>";
    let policy = csp(page);
    for body in ["a()", "b()"] {
        let digest = ring::digest::digest(&ring::digest::SHA256, body.as_bytes());
        assert!(policy.contains(&format!("'sha256-{}'", BASE64.encode(digest))));
    }
    assert_eq!(policy.matches("'sha256-").count(), 2);
    assert!(!csp("").contains("sha256"));
}

#[test]
fn the_desktop_policy_allows_only_what_the_server_does_plus_its_own_protocols() {
    const PROTOCOLS: &[&str] = &[
        "cover:",
        "http://cover.localhost",
        "bookfile:",
        "http://bookfile.localhost",
        "ipc:",
        "http://ipc.localhost",
    ];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let config: Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("src-tauri/tauri.conf.json")).unwrap(),
    )
    .unwrap();
    let desktop = config["app"]["security"]["csp"].as_object().unwrap();
    let server = csp("");
    let server: Vec<(&str, Vec<&str>)> = server
        .split(';')
        .filter_map(|d| {
            let mut words = d.split_whitespace();
            Some((words.next()?, words.collect()))
        })
        .collect();
    assert_eq!(desktop.len(), server.len());
    for (directive, allowed) in &server {
        let sources = desktop[*directive].as_str().unwrap();
        for source in sources.split_whitespace() {
            assert!(
                allowed.contains(&source) || PROTOCOLS.contains(&source),
                "the desktop {directive} allows {source}"
            );
        }
    }
}

#[test]
fn the_server_needs_a_password_unless_a_proxy_signs_users_in() {
    let dir = tempfile::tempdir().unwrap();
    let password_file = dir.path().join("password");
    std::fs::write(&password_file, "from a file!\r\n").unwrap();
    let file = password_file.to_str().unwrap().to_string();
    let env = |pairs: Vec<(&'static str, String)>| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.clone())
        }
    };
    let base = || {
        vec![
            ("SHELFMARK_LIBRARY", "/library".to_string()),
            ("SHELFMARK_DATA_DIR", "/data".to_string()),
        ]
    };
    let with = |extra: &[(&'static str, &str)]| {
        let mut pairs = base();
        pairs.extend(extra.iter().map(|(k, v)| (*k, v.to_string())));
        config(env(pairs))
    };

    const LONG: &str = "twelve chars";
    assert!(with(&[]).err().unwrap().contains("SHELFMARK_PASSWORD"));
    assert!(with(&[("SHELFMARK_PASSWORD", "")]).is_err());
    assert!(with(&[("SHELFMARK_AUTH", "none")]).is_err());
    assert!(
        with(&[
            ("SHELFMARK_PASSWORD", LONG),
            ("SHELFMARK_PASSWORD_FILE", &file)
        ])
        .is_err()
    );
    assert!(config(env(vec![("SHELFMARK_PASSWORD", LONG.into())])).is_err());
    let short = with(&[("SHELFMARK_PASSWORD", "eleven char")])
        .err()
        .unwrap();
    assert!(short.contains("at least 12 characters"), "{short}");
    assert!(with(&[("SHELFMARK_PASSWORD", "zwölf zeichen")]).is_ok());

    let proxy = with(&[("SHELFMARK_AUTH", "proxy")]).unwrap();
    assert_eq!(proxy.password, None);
    assert_eq!(proxy.proxy_secret, None);
    for set in ["SHELFMARK_PASSWORD", "SHELFMARK_PASSWORD_FILE"] {
        let value = if set == "SHELFMARK_PASSWORD" {
            LONG
        } else {
            &file
        };
        let refused = with(&[("SHELFMARK_AUTH", "proxy"), (set, value)])
            .err()
            .unwrap();
        assert!(refused.contains("turns the password off"), "{refused}");
    }
    let shared = "s".repeat(32);
    let guarded = with(&[
        ("SHELFMARK_AUTH", "proxy"),
        ("SHELFMARK_PROXY_SECRET", &shared),
    ])
    .unwrap();
    assert_eq!(guarded.proxy_secret.as_deref(), Some(shared.as_str()));
    assert!(
        with(&[
            ("SHELFMARK_AUTH", "proxy"),
            ("SHELFMARK_PROXY_SECRET", &shared[1..])
        ])
        .is_err()
    );
    assert!(
        with(&[
            ("SHELFMARK_PASSWORD", LONG),
            ("SHELFMARK_PROXY_SECRET", &shared)
        ])
        .is_err()
    );
    let from_file = with(&[("SHELFMARK_PASSWORD_FILE", &file)]).unwrap();
    assert_eq!(from_file.password.as_deref(), Some("from a file!"));

    assert!(from_file.secure_cookie);
    let insecure = with(&[
        ("SHELFMARK_PASSWORD", LONG),
        ("SHELFMARK_INSECURE_COOKIE", "1"),
    ])
    .unwrap();
    assert!(!insecure.secure_cookie);
    assert!(
        with(&[
            ("SHELFMARK_PASSWORD", LONG),
            ("SHELFMARK_INSECURE_COOKIE", "0")
        ])
        .unwrap()
        .secure_cookie
    );
    assert!(
        with(&[
            ("SHELFMARK_PASSWORD", LONG),
            ("SHELFMARK_INSECURE_COOKIE", "yes")
        ])
        .is_err()
    );

    let full = with(&[
        ("SHELFMARK_PASSWORD", LONG),
        (
            "SHELFMARK_MEDIA_ROOTS",
            if cfg!(windows) {
                "C:\\a;;C:\\b"
            } else {
                "/a::/b"
            },
        ),
        ("SHELFMARK_BIND", "127.0.0.1:9000"),
        ("SHELFMARK_STATIC_DIR", "/srv/build"),
        ("SHELFMARK_MAX_UPLOAD_MB", "5"),
    ])
    .unwrap();
    assert_eq!(full.media_roots.len(), 2);
    assert_eq!(full.bind, "127.0.0.1:9000");
    assert_eq!(full.static_dir, std::path::PathBuf::from("/srv/build"));
    assert_eq!(full.max_upload, 5 << 20);
    assert_eq!(full.library, std::path::PathBuf::from("/library"));
    let defaults = with(&[("SHELFMARK_PASSWORD", LONG)]).unwrap();
    assert_eq!(defaults.bind, "0.0.0.0:8080");
    assert_eq!(defaults.static_dir, std::path::PathBuf::from("build"));
    assert!(defaults.media_roots.is_empty());
    assert!(
        with(&[
            ("SHELFMARK_PASSWORD", LONG),
            ("SHELFMARK_MAX_UPLOAD_MB", "lots")
        ])
        .is_err()
    );
}

#[test]
fn the_session_secret_is_created_once_and_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.key");
    let first = auth::secret(&path).unwrap();
    assert_eq!(first.len(), 32);
    assert_eq!(auth::secret(&path).unwrap(), first);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    std::fs::write(&path, b"short").unwrap();
    assert!(auth::secret(&path).is_err());
}
