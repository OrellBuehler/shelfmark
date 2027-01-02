use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, HttpBody};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, Response, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::FutureExt;
use serde_json::{Value, json};
use shelfmark_accounts::{Accounts, Entry};
use shelfmark_app::{Caller, Hosted, PrefsStore, Role, Security, Service, Smtp};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::auth::{self, Gate, PENALTY};
use crate::openapi::tests::{check_call, operation};
use crate::routes::{Server, csp, router, snap};
use crate::{Limits, bootstrap, config, serve};

#[path = "../../audio/tests/common/audio_gen.rs"]
mod audio_gen;
mod factors;

const PASSWORD: &str = "correct horse";
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
const ADMIN: &str = "admin";
const INDEX: &str = "<!doctype html><html><head><title>Shelfmark</title></head><body><div><script>\n\tconsole.log(1);\n</script></div><script src=\"/_app/immutable/app.js\"></script></body></html>";

struct Fixture {
    dir: TempDir,
    app: Router,
    accounts: Arc<Accounts>,
    service: Service,
}

fn fixture(gate: impl FnOnce(Arc<Accounts>) -> Gate, max_upload: u64) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let accounts = Arc::new(Accounts::open(&dir.path().join("data")).unwrap());
    let gate = gate(accounts.clone());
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
    let prefs: Arc<dyn PrefsStore> = accounts.clone();
    let service = Service::hosted(
        &dir.path().join("data").join("config"),
        &dir.path().join("data").join("cache"),
        Hosted {
            library: dir.path().join("library"),
            media_roots: vec![dir.path().join("media")],
            uploads: dir.path().join("data").join("uploads"),
        },
        Some(prefs),
    )
    .unwrap();
    let app = router(Server::new(service.clone(), gate, &build, max_upload));
    Fixture {
        dir,
        app,
        accounts,
        service,
    }
}

fn accounts_gate(accounts: Arc<Accounts>) -> Gate {
    Gate::accounts(accounts, true, None).unwrap()
}

fn password(accounts: Arc<Accounts>) -> Gate {
    accounts.create(ADMIN, Some(PASSWORD), Role::Admin).unwrap();
    accounts_gate(accounts)
}

fn proxy(accounts: Arc<Accounts>) -> Gate {
    Gate::proxy(accounts, None, "Remote-User", None).unwrap()
}

fn proxy_admin(accounts: Arc<Accounts>) -> Gate {
    Gate::proxy(accounts, None, "Remote-User", Some("root")).unwrap()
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

async fn bytes(body: Body) -> Vec<u8> {
    axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

async fn send(app: &Router, request: Request<Body>) -> Reply {
    let method = request.method().as_str().to_lowercase();
    let operation = operation(&method, &request.uri().to_string());
    let (parts, body) = request.into_parts();
    let (body, sent) = match body.size_hint().exact() {
        Some(_) => {
            bytes(body)
                .map(|sent| (Body::from(sent.clone()), sent))
                .await
        }
        None => (body, Vec::new()),
    };
    let request = Request::from_parts(parts, body);
    let response: Response<Body> = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = bytes(response.into_body()).await;
    let kind = headers
        .get(header::CONTENT_TYPE)
        .map_or("", |v| v.to_str().unwrap());
    if let Some(operation) = operation
        && !kind.starts_with("text/")
    {
        check_call(&operation, &sent, status.as_u16(), &body);
    }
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

async fn sign_in_as(app: &Router, name: &str, password: &str) -> String {
    let reply = send(app, login_as(name, password)).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT, "{:?}", reply.json());
    reply
        .header(header::SET_COOKIE)
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

async fn sign_in(app: &Router) -> String {
    sign_in_as(app, ADMIN, PASSWORD).await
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
    zip.write_all(br#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">x</dc:identifier><dc:title>Dune: Messiah</dc:title><dc:creator>Frank Herbert</dc:creator></metadata><manifest><item id="c1" href="c1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/></spine></package>"#).unwrap();
    zip.start_file("c1.xhtml", stored).unwrap();
    zip.write_all(br#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><h1>One</h1><p>Arrakis.</p></body></html>"#).unwrap();
    zip.finish().unwrap().into_inner()
}

fn picture_epub() -> Vec<u8> {
    let page = image::GrayImage::from_fn(560, 750, |x, y| {
        let line = (100..450).contains(&x) && (60..640).contains(&y) && y % 30 < 18;
        image::Luma([if line { 0 } else { 255 }])
    });
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&page)
        .unwrap();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut items = String::new();
    let mut body = String::new();
    for n in 0..8 {
        items += &format!(r#"<item id="p{n}" href="p{n}.jpg" media-type="image/jpeg"/>"#);
        body += &format!(r#"<p><img src="p{n}.jpg"/></p>"#);
        zip.start_file(format!("p{n}.jpg"), stored).unwrap();
        zip.write_all(&jpeg).unwrap();
    }
    for (name, text) in [
        ("META-INF/container.xml", r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.to_string()),
        ("content.opf", format!(r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">y</dc:identifier><dc:title>Pictures</dc:title><dc:creator>Ann Author</dc:creator></metadata><manifest><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/>{items}</manifest><spine><itemref idref="c"/></spine></package>"#)),
        ("c.xhtml", format!(r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body>{body}</body></html>"#)),
    ] {
        zip.start_file(name, stored).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn is_cut(book: &[u8]) -> bool {
    let zip = zip::ZipArchive::new(std::io::Cursor::new(book)).unwrap();
    zip.index_for_name("images/0001-01.png").is_some()
}

async fn upload(app: &Router, cookie: &str, name: &str, body: Vec<u8>) -> Reply {
    send(
        app,
        post(&format!("/api/uploads?name={name}"), Some(cookie), body),
    )
    .await
}

fn login_as(name: &str, password: &str) -> Request<Body> {
    post(
        "/api/login",
        None,
        json!({ "name": name, "password": password }).to_string(),
    )
}

fn login(password: &str) -> Request<Body> {
    login_as(ADMIN, password)
}

#[tokio::test(start_paused = true)]
async fn signing_in_and_out_sets_and_clears_the_session_cookie() {
    let f = fixture(password, 1 << 20);
    let session = send(&f.app, get("/api/session", None)).await;
    assert_eq!(session.status, StatusCode::OK);
    assert_eq!(
        session.json(),
        json!({
            "authenticated": false,
            "auth": "accounts",
            "version": env!("CARGO_PKG_VERSION"),
            "setup": false,
            "user": null,
        })
    );

    let wrong = send(&f.app, login("nope")).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.json(), json!({"error": "Wrong name or password"}));
    assert!(wrong.headers.get(header::SET_COOKIE).is_none());
    tokio::time::advance(PENALTY).await;
    let malformed = send(&f.app, post("/api/login", None, "password")).await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    let nameless = send(
        &f.app,
        post(
            "/api/login",
            None,
            json!({"password": PASSWORD}).to_string(),
        ),
    )
    .await;
    assert_eq!(nameless.status, StatusCode::BAD_REQUEST);

    let login = send(&f.app, login_as(" ADMIN ", PASSWORD)).await;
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
    assert_eq!(cookie.len(), "shelfmark_session=".len() + 64);
    let session = send(&f.app, get("/api/session", Some(cookie))).await;
    assert_eq!(session.json()["authenticated"], true);
    assert_eq!(
        session.json()["user"],
        json!({"id": 1, "name": "admin", "role": "admin"})
    );

    let logout = send(&f.app, post("/api/logout", Some(cookie), "")).await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    assert_eq!(
        logout.header(header::SET_COOKIE),
        "shelfmark_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0; Secure"
    );
    let after = send(&f.app, get("/api/session", Some(cookie))).await;
    assert_eq!(after.json()["authenticated"], false);
    assert_eq!(after.json()["user"], Value::Null);
}

#[test]
fn the_cookie_is_only_left_insecure_when_asked() {
    assert_eq!(
        auth::cookie("v", 5, false),
        "shelfmark_session=v; Path=/; HttpOnly; SameSite=Strict; Max-Age=5"
    );
}

#[tokio::test]
async fn an_insecure_cookie_drops_the_secure_flag() {
    let f = fixture(
        |accounts| {
            accounts.create(ADMIN, Some(PASSWORD), Role::Admin).unwrap();
            Gate::accounts(accounts, false, None).unwrap()
        },
        1 << 20,
    );
    let reply = send(&f.app, login(PASSWORD)).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert!(!reply.header(header::SET_COOKIE).contains("Secure"));
    let logout = send(&f.app, post("/api/logout", None, "")).await;
    assert!(!logout.header(header::SET_COOKIE).contains("Secure"));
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
    let huge = json!({ "name": ADMIN, "password": "x".repeat(5000) }).to_string();
    let refused = send(&f.app, post("/api/login", None, huge)).await;
    assert_eq!(refused.status, StatusCode::PAYLOAD_TOO_LARGE);
    let accepted = send(&f.app, login(PASSWORD)).await;
    assert_eq!(
        accepted.status,
        StatusCode::NO_CONTENT,
        "an oversized body is not an attempt"
    );
}

#[tokio::test]
async fn everything_else_under_api_needs_a_session() {
    let f = fixture(password, 1 << 20);
    for request in [
        post("/api/rpc/list_books", None, "{}"),
        post("/api/jobs/audio_scan", None, "{}"),
        post("/api/uploads?name=a.epub", None, "x"),
        post("/api/account/password", None, "{}"),
        post("/api/users", None, "{}"),
        Request::patch("/api/users/1")
            .header("x-shelfmark", "1")
            .body(Body::from("{}"))
            .unwrap(),
        Request::delete("/api/users/1")
            .header("x-shelfmark", "1")
            .body(Body::empty())
            .unwrap(),
        Request::delete("/api/account/sessions/0123456789abcdef")
            .header("x-shelfmark", "1")
            .body(Body::empty())
            .unwrap(),
        get("/api/users", None),
        get("/api/account/sessions", None),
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
async fn forged_expired_and_revoked_cookies_are_rejected() {
    let f = fixture(password, 1 << 20);
    let admin = f.accounts.user(1).unwrap().unwrap();
    let valid = f
        .accounts
        .begin(admin.id, "test", shelfmark_accounts::now())
        .unwrap();
    let expired = f
        .accounts
        .begin(
            admin.id,
            "test",
            shelfmark_accounts::now() - shelfmark_accounts::LIFETIME - 1,
        )
        .unwrap();
    let forged = [
        expired,
        "0".repeat(64),
        "f".repeat(64),
        valid.to_uppercase(),
        valid[..63].to_string(),
        format!("{valid}0"),
        format!("+{}", &valid[1..]),
        format!("{} ", &valid[..63]),
        format!("{valid}{valid}"),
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
    f.accounts.end(&valid).unwrap();
    let reply = send(
        &f.app,
        get("/api/jobs", Some(&format!("shelfmark_session={valid}"))),
    )
    .await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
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
        .body(Body::from(
            json!({"name": ADMIN, "password": PASSWORD}).to_string(),
        ))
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
async fn an_unchanged_answer_is_not_sent_again() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let known = async |tag: &str| {
        let mut request = post("/api/rpc/list_books", Some(&cookie), r#"{"query":{}}"#);
        request
            .headers_mut()
            .insert(header::IF_NONE_MATCH, tag.parse().unwrap());
        send(&f.app, request).await
    };
    let first = rpc(&f.app, &cookie, "list_books", json!({"query": {}})).await;
    let tag = first.header(header::ETAG).to_string();
    let same = known(&tag).await;
    assert_eq!(same.status, StatusCode::NOT_MODIFIED);
    assert_eq!(same.header(header::ETAG), tag);
    assert!(same.body.is_empty());
    add_book(&f, "Dune.epub").await;
    let changed = known(&tag).await;
    assert_eq!(changed.status, StatusCode::OK);
    assert_eq!(changed.json()[0]["title"], "Dune: Messiah");
    assert_ne!(changed.header(header::ETAG), tag);
}

#[tokio::test]
async fn version_one_is_the_api_without_a_version() {
    let f = fixture(password, 1 << 20);
    for path in ["/api/v1/rpc/list_books", "/api/v1/uploads?name=a.epub"] {
        let reply = send(&f.app, post(path, None, "{}")).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{path}");
    }
    let body = json!({ "name": ADMIN, "password": PASSWORD }).to_string();
    let mut unmarked = post("/api/v1/login", None, body.clone());
    unmarked.headers_mut().remove("x-shelfmark");
    let refused = send(&f.app, unmarked).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let login = send(&f.app, post("/api/v1/login", None, body)).await;
    assert_eq!(login.status, StatusCode::NO_CONTENT);
    let cookie = login.header(header::SET_COOKIE).split(';').next().unwrap();

    let name = "/api/v1/uploads?name=Dune.epub";
    let staged = send(&f.app, post(name, Some(cookie), epub())).await;
    let paths = json!({ "paths": [staged.json()["token"]] }).to_string();
    let added = send(&f.app, post("/api/v1/rpc/add_books", Some(cookie), paths)).await;
    let id = added.json()[0]["bookId"].as_i64().unwrap();

    for path in [
        "session".to_string(),
        "users".to_string(),
        "jobs".to_string(),
        format!("books/{id}/EPUB"),
        format!("books/{id}/EPUB?download"),
        "covers/999".to_string(),
        "nothing/here".to_string(),
    ] {
        let first = send(&f.app, get(&format!("/api/v1/{path}"), Some(cookie))).await;
        let plain = send(&f.app, get(&format!("/api/{path}"), Some(cookie))).await;
        assert_eq!(first.status, plain.status, "{path}");
        assert_eq!(first.body, plain.body, "{path}");
        assert_eq!(first.headers, plain.headers, "{path}");
    }
    let session = send(&f.app, get("/api/v1/session", Some(cookie))).await;
    assert_eq!(session.json()["user"]["name"], ADMIN);
    for path in ["/api/v2/session", "/api/v1", "/api/v1/v1/session"] {
        let reply = send(&f.app, get(path, Some(cookie))).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{path}");
    }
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
async fn a_large_file_is_uploaded_in_parts_and_a_part_can_be_sent_again() {
    let f = fixture(password, 10_000);
    let cookie = sign_in(&f.app).await;
    let book = epub();
    let (first, rest) = book.split_at(300);
    let staged = upload(&f.app, &cookie, "Dune.epub", first.to_vec()).await;
    let token = staged.json()["token"].as_str().unwrap().to_string();
    let more = |offset: usize, body: Vec<u8>| {
        let mut request = post(
            &format!("/api/uploads/{token}?offset={offset}"),
            Some(&cookie),
            body,
        );
        *request.method_mut() = Method::PUT;
        send(&f.app, request)
    };
    let gap = more(900, vec![1; 10]).await;
    assert_eq!(gap.status, StatusCode::CONFLICT);
    assert_eq!(more(300, vec![7; 50]).await.status, StatusCode::OK);
    assert_eq!(more(300, rest.to_vec()).await.status, StatusCode::OK);
    let added = rpc(&f.app, &cookie, "add_books", json!({"paths": [token]})).await;
    assert_eq!(added.json()[0]["error"], Value::Null);
    let id = added.json()[0]["bookId"].as_i64().unwrap();
    let whole = send(&f.app, get(&format!("/api/books/{id}/EPUB"), Some(&cookie))).await;
    assert_eq!(whole.body, book);
    assert_eq!(more(0, vec![1]).await.status, StatusCode::NOT_FOUND);

    let staged = upload(&f.app, &cookie, "big.epub", vec![0; 9000]).await;
    let token = staged.json()["token"].as_str().unwrap().to_string();
    let mut request = post(
        &format!("/api/uploads/{token}?offset=9000"),
        Some(&cookie),
        vec![0; 1001],
    );
    *request.method_mut() = Method::PUT;
    assert_eq!(
        send(&f.app, request).await.status,
        StatusCode::PAYLOAD_TOO_LARGE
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

fn proxied(uri: &str, user: Option<&str>) -> Request<Body> {
    let mut request = Request::get(uri);
    if let Some(user) = user {
        request = request.header("Remote-User", user);
    }
    request.body(Body::empty()).unwrap()
}

fn proxied_post(uri: &str, user: &str, body: &str) -> Request<Body> {
    Request::post(uri)
        .header("x-shelfmark", "1")
        .header("remote-user", user)
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn behind_a_signing_proxy_the_user_comes_from_the_header() {
    let f = fixture(proxy, 1 << 20);
    let anonymous = send(&f.app, proxied("/api/session", None)).await;
    assert_eq!(
        anonymous.json(),
        json!({
            "authenticated": false,
            "auth": "proxy",
            "version": env!("CARGO_PKG_VERSION"),
            "setup": false,
            "user": null,
        })
    );
    assert_eq!(
        send(&f.app, proxied("/api/jobs", None)).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&f.app, proxied("/api/jobs", Some("  "))).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(f.accounts.count().unwrap(), 0);

    let first = send(&f.app, proxied("/api/session", Some("alice"))).await;
    assert_eq!(first.json()["authenticated"], true);
    assert_eq!(
        first.json()["user"],
        json!({"id": 1, "name": "alice", "role": "admin"})
    );
    let later = send(&f.app, proxied("/api/session", Some("bob"))).await;
    assert_eq!(
        later.json()["user"],
        json!({"id": 2, "name": "bob", "role": "member"})
    );
    let again = send(&f.app, proxied("/api/session", Some("ALICE"))).await;
    assert_eq!(again.json()["user"]["id"], 1);
    let named = send(&f.app, proxied("/api/session", Some(ADMIN))).await;
    assert_eq!(
        named.json()["user"],
        json!({"id": 3, "name": "admin", "role": "member"}),
        "no name is an admin unless it was the first or SHELFMARK_ADMIN_USER"
    );
    assert_eq!(f.accounts.count().unwrap(), 3);
    assert!(!f.accounts.user(2).unwrap().unwrap().has_password);

    let books = send(
        &f.app,
        proxied_post(
            "/api/rpc/list_books",
            "bob",
            &json!({"query": {}}).to_string(),
        ),
    )
    .await;
    assert_eq!(books.status, StatusCode::OK);
    let refused = send(
        &f.app,
        proxied_post(
            "/api/rpc/delete_books",
            "bob",
            &json!({"ids": []}).to_string(),
        ),
    )
    .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let listed = send(&f.app, proxied("/api/users", Some("bob"))).await;
    assert_eq!(listed.status, StatusCode::FORBIDDEN);
    let listed = send(&f.app, proxied("/api/users", Some("alice"))).await;
    assert_eq!(listed.json().as_array().unwrap().len(), 3);

    let no_header = Request::post("/api/rpc/list_books")
        .header("remote-user", "alice")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(send(&f.app, no_header).await.status, StatusCode::FORBIDDEN);
    let login = send(&f.app, login_as("x", PASSWORD)).await;
    assert_eq!(login.status, StatusCode::NO_CONTENT);
    assert!(login.headers.get(header::SET_COOKIE).is_none());
    let logout = send(&f.app, post("/api/logout", None, "")).await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    assert!(logout.headers.get(header::SET_COOKIE).is_none());
    let setup = send(
        &f.app,
        post(
            "/api/setup",
            None,
            json!({"code": "x", "name": "x", "password": PASSWORD}).to_string(),
        ),
    )
    .await;
    assert_eq!(setup.status, StatusCode::NOT_FOUND);
    let password = send(
        &f.app,
        proxied_post(
            "/api/account/password",
            "alice",
            &json!({"current": PASSWORD, "password": "another password"}).to_string(),
        ),
    )
    .await;
    assert_eq!(password.status, StatusCode::BAD_REQUEST);

    let sessions = send(&f.app, proxied("/api/account/sessions", Some("bob"))).await;
    assert_eq!(sessions.status, StatusCode::OK);
    assert_eq!(sessions.json(), json!([]));
    let ended = send(
        &f.app,
        Request::delete("/api/account/sessions/0123456789abcdef")
            .header("x-shelfmark", "1")
            .header("remote-user", "bob")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(ended.status, StatusCode::NO_CONTENT);
    let added = send(
        &f.app,
        proxied_post(
            "/api/users",
            "alice",
            &json!({"name": "carol", "role": "member"}).to_string(),
        ),
    )
    .await;
    assert_eq!(added.status, StatusCode::CREATED);
    assert_eq!(added.json()["name"], "carol");
    assert_eq!(added.json()["hasPassword"], false);
    assert!(!f.accounts.user(4).unwrap().unwrap().has_password);
    let upload = send(
        &f.app,
        Request::post("/api/uploads?name=a.epub")
            .header("x-shelfmark", "1")
            .header("remote-user", "bob")
            .body(Body::from(epub()))
            .unwrap(),
    )
    .await;
    assert_eq!(upload.status, StatusCode::OK);
}

#[tokio::test]
async fn a_disabled_proxy_user_is_refused_and_a_removed_one_comes_back_as_a_member() {
    let f = fixture(proxy, 1 << 20);
    send(&f.app, proxied("/api/session", Some("alice"))).await;
    send(&f.app, proxied("/api/session", Some("bob"))).await;
    let off = |disabled: bool| {
        Request::patch("/api/users/2")
            .header("x-shelfmark", "1")
            .header("remote-user", "alice")
            .body(Body::from(json!({"disabled": disabled}).to_string()))
            .unwrap()
    };
    assert_eq!(send(&f.app, off(true)).await.status, StatusCode::OK);
    for uri in ["/api/session", "/api/jobs"] {
        let reply = send(&f.app, proxied(uri, Some("bob"))).await;
        if uri == "/api/jobs" {
            assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        } else {
            assert_eq!(reply.json()["authenticated"], false);
        }
    }
    assert_eq!(f.accounts.count().unwrap(), 2);
    assert_eq!(send(&f.app, off(false)).await.status, StatusCode::OK);
    assert_eq!(
        send(&f.app, proxied("/api/jobs", Some("bob"))).await.status,
        StatusCode::OK
    );
    let delete = Request::delete("/api/users/2")
        .header("x-shelfmark", "1")
        .header("remote-user", "alice")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&f.app, delete).await.status, StatusCode::NO_CONTENT);
    let back = send(&f.app, proxied("/api/session", Some("bob"))).await;
    assert_eq!(
        back.json()["user"],
        json!({"id": 3, "name": "bob", "role": "member"}),
        "ids are never reused"
    );
}

#[tokio::test]
async fn the_first_proxy_user_takes_over_the_existing_reading_state() {
    let f = fixture(proxy, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let local = Caller::local();
    f.service
        .call(
            &local,
            "set_reading_state",
            json!({"state": {"bookId": book, "format": "EPUB", "position": "p", "progress": 0.5, "updated": ""}}),
        )
        .await
        .unwrap();
    let state = |user: &str| {
        proxied_post(
            "/api/rpc/reading_state",
            user,
            &json!({"id": book}).to_string(),
        )
    };
    let alice = send(&f.app, state("alice")).await;
    assert_eq!(alice.json()["progress"], 0.5);
    let bob = send(&f.app, state("bob")).await;
    assert_eq!(bob.json(), Value::Null);
    let mine = f
        .service
        .call(&local, "reading_state", json!({"id": book}))
        .await
        .unwrap();
    assert_eq!(mine.get(), "null");
}

#[tokio::test]
async fn a_proxy_secret_must_come_with_every_api_request() {
    const SHARED: &str = "0123456789abcdef0123456789abcdef";
    let f = fixture(
        |accounts| Gate::proxy(accounts, Some(SHARED), "X-Forwarded-User", None).unwrap(),
        1 << 20,
    );
    let with = |value: Option<&str>, user: Option<&str>| {
        let mut request = Request::post("/api/rpc/list_books").header("x-shelfmark", "1");
        if let Some(value) = value {
            request = request.header("x-shelfmark-proxy-secret", value);
        }
        if let Some(user) = user {
            request = request.header("x-forwarded-user", user);
        }
        request
            .body(Body::from(json!({"query": {}}).to_string()))
            .unwrap()
    };
    for value in [None, Some(""), Some("0123456789abcdef0123456789abcdeX")] {
        assert_eq!(
            send(&f.app, with(value, Some("alice"))).await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        f.accounts.count().unwrap(),
        0,
        "nobody is created without the secret"
    );
    assert_eq!(
        send(&f.app, with(Some(SHARED), None)).await.status,
        StatusCode::UNAUTHORIZED,
        "the secret alone is no sign-in"
    );
    assert_eq!(
        send(&f.app, with(Some(SHARED), Some("alice"))).await.status,
        StatusCode::OK
    );
    let wrong_header = Request::post("/api/rpc/list_books")
        .header("x-shelfmark", "1")
        .header("x-shelfmark-proxy-secret", SHARED)
        .header("remote-user", "alice")
        .body(Body::from(json!({"query": {}}).to_string()))
        .unwrap();
    assert_eq!(
        send(&f.app, wrong_header).await.status,
        StatusCode::UNAUTHORIZED,
        "only the configured header names the user"
    );
    let session = send(&f.app, get("/api/session", None)).await;
    assert_eq!(session.json()["authenticated"], false);
    assert_eq!(session.json()["auth"], "proxy");
    assert_eq!(send(&f.app, get("/", None)).await.status, StatusCode::OK);
}

async fn add_book(f: &Fixture, name: &str) -> i64 {
    add_file(f, name, epub()).await
}

async fn add_file(f: &Fixture, name: &str, data: Vec<u8>) -> i64 {
    let (token, path) = f.service.upload(name).unwrap();
    std::fs::write(path, data).unwrap();
    let added = f
        .service
        .call(&Caller::local(), "add_books", json!({"paths": [token]}))
        .await
        .unwrap();
    serde_json::from_str::<Value>(added.get()).unwrap()[0]["bookId"]
        .as_i64()
        .unwrap()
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

const CODE: &str = "ABCD-EFGH-JKLM-NPQR";

async fn member(f: &Fixture, name: &str) -> String {
    f.accounts
        .create(name, Some(PASSWORD), Role::Member)
        .unwrap();
    sign_in_as(&f.app, name, PASSWORD).await
}

fn api(method: &str, uri: &str, cookie: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("x-shelfmark", "1")
        .header(header::COOKIE, cookie)
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn from(mut request: Request<Body>, peer: &str) -> Request<Body> {
    let peer: std::net::SocketAddr = peer.parse().unwrap();
    request.extensions_mut().insert(ConnectInfo(peer));
    request
}

fn setup_request(code: &str, name: &str, password: &str) -> Request<Body> {
    post(
        "/api/setup",
        None,
        json!({"code": code, "name": name, "password": password}).to_string(),
    )
}

fn with_code(accounts: Arc<Accounts>) -> Gate {
    Gate::accounts(accounts, true, Some(CODE.into())).unwrap()
}

#[tokio::test(start_paused = true)]
async fn the_setup_code_creates_the_first_admin_exactly_once() {
    let f = fixture(with_code, 1 << 20);
    let session = send(&f.app, get("/api/session", None)).await;
    assert_eq!(session.json()["setup"], true);
    assert_eq!(session.json()["authenticated"], false);
    assert_eq!(session.json()["auth"], "accounts");

    let wrong = send(
        &f.app,
        setup_request("ABCD-EFGH-JKLM-NPQS", "ann", PASSWORD),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    assert_eq!(wrong.json(), json!({"error": "Wrong setup code"}));
    assert!(wrong.headers.get(header::SET_COOKIE).is_none());
    let throttled = send(&f.app, setup_request(CODE, "ann", PASSWORD)).await;
    assert_eq!(throttled.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(throttled.header(header::RETRY_AFTER), "1");
    assert_eq!(f.accounts.count().unwrap(), 0);
    tokio::time::advance(PENALTY).await;

    for (name, password) in [("  ", PASSWORD), ("ann", "short")] {
        let invalid = send(&f.app, setup_request(CODE, name, password)).await;
        assert_eq!(invalid.status, StatusCode::BAD_REQUEST, "{name:?}");
    }
    let malformed = send(&f.app, post("/api/setup", None, "{}")).await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(f.accounts.count().unwrap(), 0);
    assert_eq!(
        send(&f.app, get("/api/session", None)).await.json()["setup"],
        true,
        "a refused setup keeps the code"
    );

    let made = send(
        &f.app,
        setup_request("abcd efgh-jklm npqr", " Ann ", PASSWORD),
    )
    .await;
    assert_eq!(made.status, StatusCode::NO_CONTENT);
    let cookie = made
        .header(header::SET_COOKIE)
        .split(';')
        .next()
        .unwrap()
        .to_string();
    assert!(made.header(header::SET_COOKIE).contains("; HttpOnly"));
    let session = send(&f.app, get("/api/session", Some(&cookie))).await;
    assert_eq!(session.json()["setup"], false);
    assert_eq!(session.json()["authenticated"], true);
    assert_eq!(
        session.json()["user"],
        json!({"id": 1, "name": "Ann", "role": "admin"})
    );
    let users = send(&f.app, get("/api/users", Some(&cookie))).await;
    assert_eq!(users.json().as_array().unwrap().len(), 1);

    for code in [CODE, "nope"] {
        let again = send(&f.app, setup_request(code, "bob", PASSWORD)).await;
        assert_eq!(again.status, StatusCode::CONFLICT, "{code}");
    }
    assert_eq!(f.accounts.count().unwrap(), 1);
    sign_in_as(&f.app, "ann", PASSWORD).await;
}

#[tokio::test]
async fn setup_is_refused_when_accounts_exist_or_no_code_was_made() {
    let f = fixture(password, 1 << 20);
    let reply = send(&f.app, setup_request(CODE, "bob", PASSWORD)).await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(f.accounts.count().unwrap(), 1);
    assert_eq!(
        send(&f.app, get("/api/session", None)).await.json()["setup"],
        false
    );

    let f = fixture(accounts_gate, 1 << 20);
    let reply = send(&f.app, setup_request(CODE, "bob", PASSWORD)).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(f.accounts.count().unwrap(), 0);
}

#[tokio::test]
async fn the_environment_password_creates_the_admin_and_adopts_the_old_reading_state() {
    let f = fixture(accounts_gate, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let local = Caller::local();
    f.service
        .call(
            &local,
            "set_reading_state",
            json!({"state": {"bookId": book, "format": "EPUB", "position": "p", "progress": 0.5, "updated": ""}}),
        )
        .await
        .unwrap();
    f.service
        .call(
            &local,
            "set_book_status",
            json!({"id": book, "status": "read", "rating": 9}),
        )
        .await
        .unwrap();

    let code = bootstrap(&f.accounts, &f.service, "Librarian", Some(PASSWORD))
        .await
        .unwrap();
    assert_eq!(code, None);
    let users = f.accounts.list().unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(
        (users[0].id, users[0].name.as_str(), users[0].role),
        (1, "Librarian", Role::Admin)
    );

    let cookie = sign_in_as(&f.app, "librarian", PASSWORD).await;
    let state = rpc(&f.app, &cookie, "reading_state", json!({"id": book})).await;
    assert_eq!(state.json()["progress"], 0.5);
    let status = rpc(&f.app, &cookie, "book_status", json!({"id": book})).await;
    assert_eq!(status.json(), json!({"status": "read", "rating": 9}));
    let old = f
        .service
        .call(&local, "reading_state", json!({"id": book}))
        .await
        .unwrap();
    assert_eq!(old.get(), "null");

    let again = bootstrap(&f.accounts, &f.service, "other", Some("another password"))
        .await
        .unwrap();
    assert_eq!(again, None);
    assert_eq!(f.accounts.count().unwrap(), 1);
    assert!(
        !enters(&f.accounts, "librarian", "another password"),
        "the environment password is ignored once accounts exist"
    );
}

#[tokio::test]
async fn without_a_password_a_setup_code_is_made_until_accounts_exist() {
    let f = fixture(accounts_gate, 1 << 20);
    let mut seen = Vec::new();
    for _ in 0..3 {
        let code = bootstrap(&f.accounts, &f.service, ADMIN, None)
            .await
            .unwrap()
            .unwrap();
        let groups: Vec<&str> = code.split('-').collect();
        assert_eq!(groups.len(), 4, "{code}");
        for group in &groups {
            assert_eq!(group.len(), 4, "{code}");
            assert!(
                group
                    .chars()
                    .all(|c| "ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(c)),
                "{code}"
            );
        }
        assert!(!seen.contains(&code));
        seen.push(code);
    }
    assert_eq!(f.accounts.count().unwrap(), 0);
    f.accounts.setup("ann", PASSWORD).unwrap();
    assert_eq!(
        bootstrap(&f.accounts, &f.service, ADMIN, None)
            .await
            .unwrap(),
        None
    );
}

#[tokio::test(start_paused = true)]
async fn wrong_unknown_disabled_and_passwordless_logins_all_get_the_same_answer() {
    let f = fixture(password, 1 << 20);
    f.accounts
        .create("dan", Some(PASSWORD), Role::Member)
        .unwrap();
    f.accounts.create("ghost", None, Role::Member).unwrap();
    f.accounts
        .update(
            2,
            shelfmark_accounts::Patch {
                disabled: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    for (name, password) in [
        (ADMIN, "wrong password"),
        ("nobody", PASSWORD),
        ("dan", PASSWORD),
        ("ghost", PASSWORD),
        ("ghost", ""),
        ("", ""),
    ] {
        let reply = send(&f.app, login_as(name, password)).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{name}");
        assert_eq!(reply.json(), json!({"error": "Wrong name or password"}));
        assert!(reply.headers.get(header::SET_COOKIE).is_none());
        tokio::time::advance(PENALTY).await;
    }
    let ok = send(&f.app, login_as("AdMiN", PASSWORD)).await;
    assert_eq!(ok.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn signing_out_ends_only_that_session_and_sessions_survive_a_restart() {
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
    let reply = send(&f.app, get("/api/jobs", Some(&first))).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    assert!(ok(send(&f.app, get("/api/jobs", Some(&second))).await));

    let restarted = Accounts::open(&f.dir.path().join("data")).unwrap();
    let value = |cookie: &str| cookie.split_once('=').unwrap().1.to_string();
    let now = shelfmark_accounts::now();
    assert!(restarted.resolve(&value(&first), now).unwrap().is_none());
    assert!(restarted.resolve(&value(&second), now).unwrap().is_some());
}

#[tokio::test]
async fn members_cannot_run_admin_ops_or_manage_users() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let books = rpc(&f.app, &mia, "list_books", json!({"query": {}})).await;
    assert_eq!(books.status, StatusCode::OK);

    let refusal = json!({"error": "This needs an admin account"});
    for (op, args) in [
        ("delete_books", json!({"ids": []})),
        ("update_book", json!({"id": 1, "patch": {}})),
        ("add_books", json!({"paths": []})),
        ("audio_add_root", json!({"path": "/", "inLibrary": false})),
    ] {
        let reply = rpc(&f.app, &mia, op, args).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{op}");
        assert_eq!(reply.json(), refusal, "{op}");
    }
    let job = send(&f.app, post("/api/jobs/audio_scan", Some(&mia), "{}")).await;
    assert_eq!(job.status, StatusCode::FORBIDDEN);
    assert_eq!(job.json(), refusal);
    let allowed = send(&f.app, post("/api/jobs/audible_sync", Some(&mia), "{}")).await;
    assert_eq!(allowed.status, StatusCode::BAD_REQUEST);
    assert_eq!(allowed.json(), json!({"error": "Audible is not connected"}));

    let body = json!({"name": "eve", "password": PASSWORD, "role": "admin"});
    for request in [
        get("/api/users", Some(&mia)),
        api("POST", "/api/users", &mia, body.clone()),
        api("PATCH", "/api/users/1", &mia, json!({"role": "member"})),
        api("PATCH", "/api/users/2", &mia, json!({"role": "admin"})),
        api("DELETE", "/api/users/1", &mia, json!({})),
    ] {
        let uri = request.uri().to_string();
        let reply = send(&f.app, request).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{uri}");
        assert_eq!(reply.json(), refusal, "{uri}");
    }
    assert_eq!(f.accounts.count().unwrap(), 2);
    assert_eq!(f.accounts.user(2).unwrap().unwrap().role, Role::Member);
    assert_eq!(
        send(&f.app, get("/api/users", Some(&admin))).await.status,
        StatusCode::OK
    );
    assert_eq!(
        rpc(&f.app, &admin, "delete_books", json!({"ids": []}))
            .await
            .status,
        StatusCode::OK
    );
    let own = send(&f.app, get("/api/account/sessions", Some(&mia))).await;
    assert_eq!(
        own.status,
        StatusCode::OK,
        "members manage their own sessions"
    );
    let uploaded = upload(&f.app, &mia, "mine.epub", epub()).await;
    assert_eq!(uploaded.status, StatusCode::OK, "members may stage uploads");
}

#[tokio::test]
async fn two_users_keep_their_own_reading_state_and_book_status() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    for (cookie, progress) in [(&ann, 0.2), (&mia, 0.8)] {
        let set = rpc(
            &f.app,
            cookie,
            "set_reading_state",
            json!({"state": {"bookId": book, "format": "EPUB", "position": "p", "progress": progress, "updated": ""}}),
        )
        .await;
        assert_eq!(set.status, StatusCode::OK, "{:?}", set.json());
    }
    let progress = |reply: Reply| reply.json()["progress"].as_f64().unwrap();
    let state =
        async |cookie: &String| rpc(&f.app, cookie, "reading_state", json!({"id": book})).await;
    assert_eq!(progress(state(&ann).await), 0.2);
    assert_eq!(progress(state(&mia).await), 0.8);

    for (cookie, status, rating) in [(&ann, "read", json!(9)), (&mia, "want", Value::Null)] {
        let set = rpc(
            &f.app,
            cookie,
            "set_book_status",
            json!({"id": book, "status": status, "rating": rating}),
        )
        .await;
        assert_eq!(set.status, StatusCode::OK, "{:?}", set.json());
    }
    let status =
        async |cookie: &String| rpc(&f.app, cookie, "book_status", json!({"id": book})).await;
    assert_eq!(
        status(&ann).await.json(),
        json!({"status": "read", "rating": 9})
    );
    assert_eq!(
        status(&mia).await.json(),
        json!({"status": "want", "rating": null})
    );
    let listed =
        async |cookie: &String| rpc(&f.app, cookie, "list_books", json!({"query": {}})).await;
    let (a, m) = (listed(&ann).await.json(), listed(&mia).await.json());
    assert_eq!(
        (a[0]["status"].clone(), a[0]["myRating"].clone()),
        (json!("read"), json!(9))
    );
    assert_eq!(m[0]["status"], "want");
    assert_eq!(m[0]["myRating"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn changing_the_password_ends_the_other_sessions_and_keeps_this_one() {
    let f = fixture(password, 1 << 20);
    let this = sign_in(&f.app).await;
    let other = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let change = |current: &str, new: &str| {
        api(
            "POST",
            "/api/account/password",
            &this,
            json!({"current": current, "password": new}),
        )
    };

    let wrong = send(&f.app, change("not the password", "another password")).await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    assert_eq!(wrong.json(), json!({"error": "Wrong password"}));
    let throttled = send(&f.app, change(PASSWORD, "another password")).await;
    assert_eq!(throttled.status, StatusCode::TOO_MANY_REQUESTS);
    tokio::time::advance(PENALTY).await;
    let short = send(&f.app, change(PASSWORD, "short")).await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST);
    assert!(short.json()["error"].as_str().unwrap().contains("12"));
    let malformed = send(
        &f.app,
        api("POST", "/api/account/password", &this, json!({})),
    )
    .await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&other))).await.status,
        StatusCode::OK,
        "nothing changed yet"
    );

    let changed = send(&f.app, change(PASSWORD, "another password")).await;
    assert_eq!(changed.status, StatusCode::NO_CONTENT);
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&this))).await.status,
        StatusCode::OK
    );
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&other))).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&mia))).await.status,
        StatusCode::OK,
        "other users keep their sessions"
    );
    let old = send(&f.app, login(PASSWORD)).await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    tokio::time::advance(PENALTY).await;
    sign_in_as(&f.app, ADMIN, "another password").await;
}

#[tokio::test]
async fn an_account_without_a_password_cannot_set_one_here() {
    let f = fixture(password, 1 << 20);
    let ghost = f.accounts.create("ghost", None, Role::Member).unwrap();
    let token = f
        .accounts
        .begin(ghost.id, "", shelfmark_accounts::now())
        .unwrap();
    let cookie = format!("shelfmark_session={token}");
    let reply = send(
        &f.app,
        api(
            "POST",
            "/api/account/password",
            &cookie,
            json!({"current": "", "password": "another password"}),
        ),
    )
    .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(start_paused = true)]
async fn disabling_a_user_or_setting_their_password_ends_their_sessions() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let first = member(&f, "mia").await;
    let second = sign_in_as(&f.app, "mia", PASSWORD).await;
    let id = f.accounts.list().unwrap()[1].id;
    let uri = format!("/api/users/{id}");

    let off = send(
        &f.app,
        api("PATCH", &uri, &admin, json!({"disabled": true})),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK);
    assert_eq!(off.json()["disabled"], true);
    for cookie in [&first, &second] {
        let reply = send(&f.app, get("/api/jobs", Some(cookie))).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let denied = send(&f.app, login_as("mia", PASSWORD)).await;
    assert_eq!(denied.status, StatusCode::UNAUTHORIZED);
    tokio::time::advance(PENALTY).await;
    let on = send(
        &f.app,
        api("PATCH", &uri, &admin, json!({"disabled": false})),
    )
    .await;
    assert_eq!(on.json()["disabled"], false);
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&first))).await.status,
        StatusCode::UNAUTHORIZED,
        "enabling again does not bring the sessions back"
    );
    let again = sign_in_as(&f.app, "mia", PASSWORD).await;

    let short = send(
        &f.app,
        api("PATCH", &uri, &admin, json!({"password": "short"})),
    )
    .await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&again))).await.status,
        StatusCode::OK
    );
    let set = send(
        &f.app,
        api(
            "PATCH",
            &uri,
            &admin,
            json!({"password": "a brand new password"}),
        ),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK);
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&again))).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&admin))).await.status,
        StatusCode::OK
    );
    sign_in_as(&f.app, "mia", "a brand new password").await;
}

#[tokio::test]
async fn the_last_enabled_admin_cannot_be_demoted_disabled_or_deleted() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let guarded = |reply: &Reply| reply.status == StatusCode::CONFLICT;
    for body in [json!({"role": "member"}), json!({"disabled": true})] {
        let reply = send(&f.app, api("PATCH", "/api/users/1", &ann, body)).await;
        assert!(guarded(&reply), "{:?}", reply.json());
    }
    let own = send(&f.app, api("DELETE", "/api/users/1", &ann, json!({}))).await;
    assert!(guarded(&own));
    assert_eq!(f.accounts.user(1).unwrap().unwrap().role, Role::Admin);
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&ann))).await.status,
        StatusCode::OK
    );

    let made = send(
        &f.app,
        api(
            "POST",
            "/api/users",
            &ann,
            json!({"name": "bob", "password": PASSWORD, "role": "admin"}),
        ),
    )
    .await;
    assert_eq!(made.status, StatusCode::CREATED);
    sign_in_as(&f.app, "bob", PASSWORD).await;
    let off = send(
        &f.app,
        api("PATCH", "/api/users/2", &ann, json!({"disabled": true})),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK);
    let reply = send(
        &f.app,
        api("PATCH", "/api/users/1", &ann, json!({"role": "member"})),
    )
    .await;
    assert!(guarded(&reply), "a disabled admin does not count");
    let on = send(
        &f.app,
        api("PATCH", "/api/users/2", &ann, json!({"disabled": false})),
    )
    .await;
    assert_eq!(on.status, StatusCode::OK);
    let bob = sign_in_as(&f.app, "bob", PASSWORD).await;

    let demote = send(
        &f.app,
        api("PATCH", "/api/users/1", &ann, json!({"role": "member"})),
    )
    .await;
    assert_eq!(demote.status, StatusCode::OK);
    assert_eq!(
        send(&f.app, get("/api/users", Some(&ann))).await.status,
        StatusCode::FORBIDDEN,
        "the demotion applies to open sessions at once"
    );
    let last = send(
        &f.app,
        api("PATCH", "/api/users/2", &bob, json!({"role": "member"})),
    )
    .await;
    assert!(guarded(&last));
    let delete = send(&f.app, api("DELETE", "/api/users/1", &bob, json!({}))).await;
    assert_eq!(delete.status, StatusCode::NO_CONTENT);
    let myself = send(&f.app, api("DELETE", "/api/users/2", &bob, json!({}))).await;
    assert!(guarded(&myself));
    assert_eq!(f.accounts.count().unwrap(), 1);
}

#[tokio::test]
async fn admins_create_list_edit_and_delete_users() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let create = |body: Value| api("POST", "/api/users", &admin, body);

    let made = send(
        &f.app,
        create(json!({"name": " Mia ", "password": PASSWORD, "role": "member"})),
    )
    .await;
    assert_eq!(made.status, StatusCode::CREATED);
    let mia = made.json();
    assert_eq!(mia["id"], 2);
    assert_eq!(mia["name"], "Mia");
    assert_eq!(mia["role"], "member");
    assert_eq!(mia["disabled"], false);
    assert_eq!(mia["hasPassword"], true);
    assert!(mia["created"].as_i64().unwrap() > 1_700_000_000_000);
    assert!(mia.get("password").is_none() && mia.get("passwordHash").is_none());

    for (body, status) in [
        (
            json!({"name": "mia", "password": PASSWORD, "role": "member"}),
            StatusCode::CONFLICT,
        ),
        (
            json!({"name": "x", "password": "short", "role": "member"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({"name": "x", "role": "member"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({"name": "x", "password": PASSWORD, "role": "root"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({"name": "x", "password": PASSWORD}),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({"name": "  ", "password": PASSWORD, "role": "member"}),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let reply = send(&f.app, create(body.clone())).await;
        assert_eq!(reply.status, status, "{body}");
        assert!(reply.json()["error"].is_string());
    }

    let listed = send(&f.app, get("/api/users", Some(&admin))).await.json();
    assert_eq!(listed.as_array().unwrap().len(), 2);
    assert_eq!(listed[0]["name"], "admin");
    assert_eq!(listed[0]["role"], "admin");
    assert_eq!(listed[1], mia);

    let promoted = send(
        &f.app,
        api("PATCH", "/api/users/2", &admin, json!({"role": "admin"})),
    )
    .await;
    assert_eq!(promoted.status, StatusCode::OK);
    assert_eq!(promoted.json()["role"], "admin");
    assert_eq!(promoted.json()["name"], "Mia");
    let same = send(&f.app, api("PATCH", "/api/users/2", &admin, json!({}))).await;
    assert_eq!(same.json()["role"], "admin");
    for (uri, body, status) in [
        (
            "/api/users/99",
            json!({"role": "member"}),
            StatusCode::NOT_FOUND,
        ),
        (
            "/api/users/abc",
            json!({"role": "member"}),
            StatusCode::NOT_FOUND,
        ),
        (
            "/api/users/2",
            json!({"role": "owner"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            "/api/users/2",
            json!({"disabled": "yes"}),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let reply = send(&f.app, api("PATCH", uri, &admin, body.clone())).await;
        assert_eq!(reply.status, status, "{uri} {body}");
    }

    let config = f.dir.path().join("data").join("config").join("users");
    for id in ["2", "3"] {
        std::fs::create_dir_all(config.join(id)).unwrap();
        std::fs::write(config.join(id).join("audible-accounts.json"), "{}").unwrap();
    }
    let gone = send(&f.app, api("DELETE", "/api/users/2", &admin, json!({}))).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    assert!(
        !config.join("2").exists(),
        "the audible file goes with the user"
    );
    assert!(config.join("3").exists());
    for uri in ["/api/users/2", "/api/users/abc"] {
        let reply = send(&f.app, api("DELETE", uri, &admin, json!({}))).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{uri}");
    }
    let denied = send(&f.app, login_as("mia", PASSWORD)).await;
    assert_eq!(denied.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn own_sessions_are_listed_and_can_be_ended() {
    let f = fixture(password, 1 << 20);
    let agent = |name: &'static str| {
        let mut request = login(PASSWORD);
        request
            .headers_mut()
            .insert(header::USER_AGENT, name.parse().unwrap());
        request
    };
    let cookie = |reply: Reply| {
        reply
            .header(header::SET_COOKIE)
            .split(';')
            .next()
            .unwrap()
            .to_string()
    };
    let first = cookie(send(&f.app, agent("Firefox")).await);
    let second = cookie(send(&f.app, agent("Safari")).await);
    let mia = member(&f, "mia").await;

    let listed = send(&f.app, get("/api/account/sessions", Some(&first))).await;
    assert_eq!(listed.status, StatusCode::OK);
    let sessions = listed.json();
    let sessions = sessions.as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    for session in sessions {
        let id = session["id"].as_str().unwrap();
        assert_eq!(id.len(), 16);
        assert!(!first.contains(id) && !second.contains(id));
        assert!(session["created"].as_i64().unwrap() > 1_700_000_000_000);
        assert!(session["lastSeen"].as_i64().unwrap() >= session["created"].as_i64().unwrap());
    }
    let current: Vec<&Value> = sessions.iter().filter(|s| s["current"] == true).collect();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0]["agent"], "Firefox");
    let other = sessions.iter().find(|s| s["current"] == false).unwrap();
    assert_eq!(other["agent"], "Safari");
    let other = other["id"].as_str().unwrap().to_string();
    let theirs = send(&f.app, get("/api/account/sessions", Some(&mia)))
        .await
        .json();
    assert_eq!(theirs.as_array().unwrap().len(), 1);

    let uri = format!("/api/account/sessions/{other}");
    let not_mine = send(&f.app, api("DELETE", &uri, &mia, json!({}))).await;
    assert_eq!(not_mine.status, StatusCode::NO_CONTENT);
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&second))).await.status,
        StatusCode::OK,
        "another user cannot end it"
    );
    let ended = send(&f.app, api("DELETE", &uri, &first, json!({}))).await;
    assert_eq!(ended.status, StatusCode::NO_CONTENT);
    assert!(ended.headers.get(header::SET_COOKIE).is_none());
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&second))).await.status,
        StatusCode::UNAUTHORIZED
    );
    let unknown = send(
        &f.app,
        api(
            "DELETE",
            "/api/account/sessions/not-an-id",
            &first,
            json!({}),
        ),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NO_CONTENT);

    let sessions = send(&f.app, get("/api/account/sessions", Some(&first)))
        .await
        .json();
    let own = sessions[0]["id"].as_str().unwrap().to_string();
    let uri = format!("/api/account/sessions/{own}");
    let last = send(&f.app, api("DELETE", &uri, &first, json!({}))).await;
    assert_eq!(last.status, StatusCode::NO_CONTENT);
    assert!(last.header(header::SET_COOKIE).contains("Max-Age=0"));
    assert_eq!(
        send(&f.app, get("/api/jobs", Some(&first))).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn an_active_session_gets_its_cookie_renewed_at_most_once_a_minute() {
    let f = fixture(password, 1 << 20);
    let stale = shelfmark_accounts::now() - 5 * 60 * 1000;
    let token = f.accounts.begin(1, "", stale).unwrap();
    let cookie = format!("shelfmark_session={token}");

    let first = send(&f.app, get("/api/jobs", Some(&cookie))).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(
        first.header(header::SET_COOKIE),
        format!("{cookie}; Path=/; HttpOnly; SameSite=Strict; Max-Age=2592000; Secure")
    );
    let second = send(&f.app, get("/api/jobs", Some(&cookie))).await;
    assert_eq!(second.status, StatusCode::OK);
    assert!(second.headers.get(header::SET_COOKIE).is_none());

    let other = f.accounts.begin(1, "", stale).unwrap();
    let other = format!("shelfmark_session={other}");
    let listed = send(&f.app, get("/api/account/sessions", Some(&other))).await;
    let current = listed.json()[0]["id"].as_str().unwrap().to_string();
    let ended = send(
        &f.app,
        api(
            "DELETE",
            &format!("/api/account/sessions/{current}"),
            &other,
            json!({}),
        ),
    )
    .await;
    assert_eq!(ended.status, StatusCode::NO_CONTENT);
    assert_eq!(ended.headers.get_all(header::SET_COOKIE).iter().count(), 1);
    assert!(ended.header(header::SET_COOKIE).contains("Max-Age=0"));
}

#[tokio::test(start_paused = true)]
async fn attempts_are_throttled_per_address_and_per_name() {
    let f = fixture(password, 1 << 20);
    f.accounts
        .create("mia", Some(PASSWORD), Role::Member)
        .unwrap();
    let attempt = |name: &str, password: &str, peer: &str| from(login_as(name, password), peer);

    let wrong = send(&f.app, attempt(ADMIN, "guess one", "10.0.0.1:1")).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let same_address = send(&f.app, attempt("mia", PASSWORD, "10.0.0.1:2")).await;
    assert_eq!(same_address.status, StatusCode::TOO_MANY_REQUESTS);
    let same_name = send(&f.app, attempt("ADMIN", PASSWORD, "10.0.0.2:1")).await;
    assert_eq!(same_name.status, StatusCode::TOO_MANY_REQUESTS);
    let elsewhere = send(&f.app, attempt("mia", PASSWORD, "10.0.0.2:2")).await;
    assert_eq!(elsewhere.status, StatusCode::NO_CONTENT);

    let ghost = send(&f.app, attempt("ghost", "guess", "10.0.0.3:1")).await;
    assert_eq!(ghost.status, StatusCode::UNAUTHORIZED);
    let again = send(&f.app, attempt("ghost", "guess", "10.0.0.3:2")).await;
    assert_eq!(again.status, StatusCode::TOO_MANY_REQUESTS);
    let again = send(&f.app, attempt("ghost", "guess", "10.0.0.4:1")).await;
    assert_eq!(again.status, StatusCode::TOO_MANY_REQUESTS);

    tokio::time::advance(PENALTY).await;
    let accepted = send(&f.app, attempt(ADMIN, PASSWORD, "10.0.0.1:3")).await;
    assert_eq!(accepted.status, StatusCode::NO_CONTENT);
}

fn libation(id: &str) -> Vec<u8> {
    json!({"Accounts": [{
        "AccountId": id,
        "AccountName": format!("{id} - us"),
        "IdentityTokens": {
            "LocaleName": "us",
            "AdpToken": {"Value": "{enc:x}"},
            "PrivateKey": {"Value": "PEM"},
            "DeviceType": "A10KISP2GWF0E4",
            "DeviceSerialNumber": "0123456789ABCDEF0123",
            "AmazonAccountId": "A1TESTCUSTOMER0001"
        }
    }]})
    .to_string()
    .into_bytes()
}

async fn connect_audible(f: &Fixture, cookie: &str, id: &str) -> Value {
    let staged = upload(&f.app, cookie, "AccountsSettings.json", libation(id)).await;
    assert_eq!(staged.status, StatusCode::OK, "{:?}", staged.json());
    let token = staged.json()["token"].as_str().unwrap().to_string();
    let status = rpc(&f.app, cookie, "audible_connect", json!({"path": token})).await;
    assert_eq!(status.status, StatusCode::OK, "{:?}", status.json());
    status.json()
}

async fn finished(f: &Fixture, cookie: &str, id: u64) {
    for _ in 0..300 {
        let snapshot = send(&f.app, get(&format!("/api/jobs/{id}"), Some(cookie))).await;
        if snapshot.json()["event"]["event"]
            .as_str()
            .is_some_and(|e| e != "progress")
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("job {id} did not finish");
}

#[tokio::test]
async fn a_member_sees_only_their_own_jobs() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let max = member(&f, "max").await;
    std::fs::create_dir_all(f.dir.path().join("media").join("audiobooks")).unwrap();
    let root = rpc(
        &f.app,
        &admin,
        "audio_add_root",
        json!({"path": f.dir.path().join("media").join("audiobooks"), "inLibrary": false}),
    )
    .await;
    assert_eq!(root.status, StatusCode::OK, "{:?}", root.json());
    let managed = rpc(
        &f.app,
        &admin,
        "audio_update_root",
        json!({"id": root.json()["id"], "patch": {"managed": true}}),
    )
    .await;
    assert_eq!(managed.status, StatusCode::OK, "{:?}", managed.json());
    let target = rpc(
        &f.app,
        &admin,
        "audible_set_download_target",
        json!({"rootId": root.json()["id"]}),
    )
    .await;
    assert_eq!(target.status, StatusCode::OK, "{:?}", target.json());
    connect_audible(&f, &mia, "mia@example.com").await;

    let started = send(
        &f.app,
        post(
            "/api/jobs/audible_download",
            Some(&mia),
            json!({"ids": []}).to_string(),
        ),
    )
    .await;
    assert_eq!(started.status, StatusCode::OK, "{:?}", started.json());
    let id = started.json()["id"].as_u64().unwrap();
    finished(&f, &mia, id).await;

    for cookie in [&mia, &admin] {
        let all = send(&f.app, get("/api/jobs", Some(cookie))).await.json();
        assert_eq!(all.as_array().unwrap().len(), 1);
        assert_eq!(all[0]["id"], id);
        let one = send(&f.app, get(&format!("/api/jobs/{id}"), Some(cookie))).await;
        assert_eq!(one.status, StatusCode::OK);
    }
    let theirs = send(&f.app, get("/api/jobs", Some(&max))).await;
    assert_eq!(theirs.json(), json!([]));
    let one = send(&f.app, get(&format!("/api/jobs/{id}"), Some(&max))).await;
    assert_eq!(one.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn preferences_round_trip_per_user_and_obey_their_limits() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let get_prefs = async |cookie: &String| rpc(&f.app, cookie, "get_prefs", json!({})).await;
    let set = async |cookie: &String, key: &str, value: Value| {
        rpc(
            &f.app,
            cookie,
            "set_prefs",
            json!({"key": key, "value": value}),
        )
        .await
    };
    assert_eq!(get_prefs(&admin).await.json(), json!({}));

    let stored = set(
        &admin,
        "library",
        json!({"view": "grid", "sort": ["title", "asc"]}),
    )
    .await;
    assert_eq!(stored.status, StatusCode::OK);
    assert_eq!(stored.body, b"null");
    set(&admin, "reader", json!({"size": 18})).await;
    set(&mia, "library", json!({"view": "list"})).await;
    set(&mia, "appearance", json!({"theme": "cobalt"})).await;
    assert_eq!(
        get_prefs(&admin).await.json(),
        json!({"library": {"view": "grid", "sort": ["title", "asc"]}, "reader": {"size": 18}})
    );
    assert_eq!(
        get_prefs(&mia).await.json(),
        json!({"appearance": {"theme": "cobalt"}, "library": {"view": "list"}})
    );
    set(&admin, "reader", json!({"size": 20})).await;
    assert_eq!(
        get_prefs(&admin).await.json()["reader"],
        json!({"size": 20})
    );

    for refused in ["k", "big", "Reader", String::new().as_str()] {
        let reply = set(&admin, refused, json!(1)).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{refused:?}");
        assert!(
            reply.json()["error"]
                .as_str()
                .unwrap()
                .contains("library, reader")
        );
    }
    assert_eq!(get_prefs(&admin).await.json().as_object().unwrap().len(), 2);
    let fits = Value::String("v".repeat(64 * 1024 - 2));
    assert_eq!(set(&admin, "reader", fits).await.status, StatusCode::OK);
    let large = Value::String("v".repeat(64 * 1024 - 1));
    let reply = set(&admin, "reader", large).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert!(reply.json()["error"].as_str().unwrap().contains("64 KiB"));
    assert_eq!(
        get_prefs(&admin).await.json()["reader"]
            .as_str()
            .unwrap()
            .len(),
        64 * 1024 - 2
    );
}

#[tokio::test]
async fn the_health_check_url_needs_no_session_in_either_mode() {
    for gate in [password as fn(Arc<Accounts>) -> Gate, proxy] {
        let f = fixture(gate, 1 << 20);
        let reply = send(&f.app, get("/api/session", None)).await;
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(reply.json()["authenticated"], false);
    }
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
        "audiofile:",
        "http://audiofile.localhost",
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
fn the_server_needs_no_password_but_checks_the_ones_it_gets() {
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
    let bare = with(&[]).unwrap();
    assert_eq!(bare.password, None);
    assert!(!bare.proxy);
    assert_eq!(bare.admin, None);
    assert_eq!(bare.proxy_header, "Remote-User");
    assert_eq!(with(&[("SHELFMARK_PASSWORD", "")]).unwrap().password, None);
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
    assert!(with(&[("SHELFMARK_AUTH", "password")]).is_ok());

    let admin = with(&[("SHELFMARK_ADMIN_USER", "Librarian")]).unwrap();
    assert_eq!(admin.admin.as_deref(), Some("Librarian"));
    assert_eq!(with(&[("SHELFMARK_ADMIN_USER", "")]).unwrap().admin, None);
    for name in ["x".repeat(65), "two\nlines".into()] {
        let bad = with(&[("SHELFMARK_ADMIN_USER", &name)]).err().unwrap();
        assert!(bad.contains("SHELFMARK_ADMIN_USER"), "{bad}");
    }

    let proxy = with(&[("SHELFMARK_AUTH", "proxy")]).unwrap();
    assert!(proxy.proxy);
    assert_eq!(proxy.password, None);
    assert_eq!(proxy.proxy_secret, None);
    assert_eq!(proxy.proxy_header, "Remote-User");
    assert_eq!(
        with(&[
            ("SHELFMARK_AUTH", "proxy"),
            ("SHELFMARK_ADMIN_USER", "root")
        ])
        .unwrap()
        .admin
        .as_deref(),
        Some("root")
    );
    for set in ["SHELFMARK_PASSWORD", "SHELFMARK_PASSWORD_FILE"] {
        let value = if set == "SHELFMARK_PASSWORD" {
            LONG
        } else {
            &file
        };
        let refused = with(&[("SHELFMARK_AUTH", "proxy"), (set, value)])
            .err()
            .unwrap();
        assert!(refused.contains("there are no passwords"), "{refused}");
    }
    let header = with(&[
        ("SHELFMARK_AUTH", "proxy"),
        ("SHELFMARK_PROXY_USER_HEADER", "X-Authentik-Username"),
    ])
    .unwrap();
    assert_eq!(header.proxy_header, "X-Authentik-Username");
    let bad = with(&[
        ("SHELFMARK_AUTH", "proxy"),
        ("SHELFMARK_PROXY_USER_HEADER", "not a header"),
    ])
    .err()
    .unwrap();
    assert!(bad.contains("not a header name"), "{bad}");
    let stray = with(&[("SHELFMARK_PROXY_USER_HEADER", "X-User")])
        .err()
        .unwrap();
    assert!(
        stray.contains("only used with SHELFMARK_AUTH=proxy"),
        "{stray}"
    );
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

fn cookies(pairs: &[&str]) -> Request<Body> {
    Request::get("/api/jobs")
        .header(header::COOKIE, pairs.join("; "))
        .body(Body::empty())
        .unwrap()
}

#[test]
fn only_two_distinct_well_formed_session_cookies_are_ever_considered() {
    let token = |c: char| c.to_string().repeat(64);
    let pair = |c: char| format!("{}={}", auth::NAME, token(c));
    let mut headers = axum::http::HeaderMap::new();
    let junk = [
        format!("{}=", auth::NAME),
        format!("{}=nonsense", auth::NAME),
        format!("{}={}", auth::NAME, "A".repeat(64)),
        format!("{}={}", auth::NAME, "a".repeat(63)),
        format!("{}={}", auth::NAME, "a".repeat(65)),
        format!("{}={}", auth::NAME, "g".repeat(64)),
        "other=aaaa".to_string(),
    ];
    let line = junk
        .iter()
        .cloned()
        .chain([pair('a'), pair('a'), pair('b'), pair('c')])
        .collect::<Vec<_>>()
        .join("; ");
    headers.append(header::COOKIE, line.parse().unwrap());
    headers.append(header::COOKIE, pair('d').parse().unwrap());
    assert_eq!(auth::tokens(&headers), [token('a'), token('b')]);

    let mut none = axum::http::HeaderMap::new();
    none.append(header::COOKIE, junk.join("; ").parse().unwrap());
    assert!(auth::tokens(&none).is_empty());
    let flood = (0..2000)
        .map(|i| format!("{}={:064x}", auth::NAME, i))
        .collect::<Vec<_>>()
        .join("; ");
    let mut many = axum::http::HeaderMap::new();
    many.append(header::COOKIE, flood.parse().unwrap());
    assert_eq!(auth::tokens(&many).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn two_valid_session_cookies_sign_nobody_in_and_junk_cookies_cost_nothing() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let ok = |reply: &Reply| reply.status == StatusCode::OK;

    assert!(ok(&send(&f.app, cookies(&[&admin])).await));
    assert!(ok(&send(&f.app, cookies(&[&admin, &admin])).await));
    for both in [[&admin, &mia], [&mia, &admin]] {
        let reply = send(&f.app, cookies(&both.map(String::as_str))).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{both:?}");
        let session = send(
            &f.app,
            Request::get("/api/session")
                .header(header::COOKIE, format!("{}; {}", both[0], both[1]))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(session.json()["authenticated"], false);
    }

    let junk: Vec<String> = (0..500)
        .map(|i| format!("{}=junk{i}", auth::NAME))
        .collect();
    let mut with_junk: Vec<&str> = junk.iter().map(String::as_str).collect();
    with_junk.push(&admin);
    assert!(ok(&send(&f.app, cookies(&with_junk)).await));

    let unknown = |c: char| format!("{}={}", auth::NAME, c.to_string().repeat(64));
    let (x, y) = (unknown('e'), unknown('f'));
    assert_eq!(
        send(&f.app, cookies(&[&x, &y, &admin])).await.status,
        StatusCode::UNAUTHORIZED,
        "only the first two well-formed cookies are looked up"
    );
    assert!(ok(&send(&f.app, cookies(&[&x, &admin])).await));

    let out = send(
        &f.app,
        post("/api/logout", Some(&format!("{admin}; {mia}")), ""),
    )
    .await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert_eq!(
        send(&f.app, cookies(&[&admin])).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&f.app, cookies(&[&mia])).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_repeated_or_empty_proxy_header_is_refused() {
    const SHARED: &str = "0123456789abcdef0123456789abcdef";
    for secret in [None, Some(SHARED)] {
        let f = fixture(
            |accounts| Gate::proxy(accounts, secret, "Remote-User", None).unwrap(),
            1 << 20,
        );
        let build = |users: &[&str], secrets: &[&str]| {
            let mut request = Request::get("/api/jobs");
            for user in users {
                request = request.header("Remote-User", *user);
            }
            for value in secrets {
                request = request.header("x-shelfmark-proxy-secret", *value);
            }
            request.body(Body::empty()).unwrap()
        };
        let good: &[&str] = if secret.is_some() { &[SHARED] } else { &[] };
        assert_eq!(
            send(&f.app, build(&["alice"], good)).await.status,
            StatusCode::OK
        );
        for users in [
            &["alice", "alice"][..],
            &["alice", "bob"],
            &["bob", "alice"],
            &[""],
            &["alice", ""],
        ] {
            assert_eq!(
                send(&f.app, build(users, good)).await.status,
                StatusCode::UNAUTHORIZED,
                "{users:?}"
            );
        }
        if secret.is_some() {
            for secrets in [
                &[SHARED, SHARED][..],
                &[SHARED, "wrong"],
                &["wrong", SHARED],
                &[""],
            ] {
                assert_eq!(
                    send(&f.app, build(&["alice"], secrets)).await.status,
                    StatusCode::UNAUTHORIZED,
                    "{secrets:?}"
                );
            }
        }
        assert_eq!(
            f.accounts.count().unwrap(),
            1,
            "only alice was ever created"
        );
    }
}

#[tokio::test]
async fn with_an_admin_name_nobody_else_is_promoted_and_that_admin_takes_over_the_old_data() {
    let f = fixture(proxy_admin, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    f.service
        .call(
            &Caller::local(),
            "set_reading_state",
            json!({"state": {"bookId": book, "format": "EPUB", "position": "p", "progress": 0.5, "updated": ""}}),
        )
        .await
        .unwrap();
    let state = |user: &str| {
        proxied_post(
            "/api/rpc/reading_state",
            user,
            &json!({"id": book}).to_string(),
        )
    };
    let first = send(&f.app, proxied("/api/session", Some("alice"))).await;
    assert_eq!(first.json()["user"]["role"], "member");
    assert_eq!(send(&f.app, state("alice")).await.json(), Value::Null);
    assert_eq!(send(&f.app, state("bob")).await.json(), Value::Null);
    assert_eq!(
        send(&f.app, proxied("/api/users", Some("alice")))
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert!(f.accounts.adopter().unwrap().is_none());
    assert!(!f.accounts.adopted().unwrap());

    let root = send(&f.app, proxied("/api/session", Some("Root"))).await;
    assert_eq!(
        root.json()["user"],
        json!({"id": 3, "name": "Root", "role": "admin"})
    );
    assert!(f.accounts.adopted().unwrap());
    assert_eq!(send(&f.app, state("root")).await.json()["progress"], 0.5);
    assert_eq!(send(&f.app, state("alice")).await.json(), Value::Null);
}

fn blocked_audible_move(f: &Fixture) -> std::path::PathBuf {
    let users = f.dir.path().join("data").join("config").join("users");
    std::fs::create_dir_all(&users).unwrap();
    users.join("1")
}

#[tokio::test]
async fn adoption_is_retried_until_it_works_and_never_repeated() {
    let f = fixture(accounts_gate, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let local = Caller::local();
    let (token, path) = f.service.upload("AccountsSettings.json").unwrap();
    std::fs::write(path, libation("old@example.com")).unwrap();
    f.service
        .call(&local, "audible_connect", json!({"path": token}))
        .await
        .unwrap();
    let progress = |progress: f64| json!({"state": {"bookId": book, "format": "EPUB", "position": "p", "progress": progress, "updated": ""}});
    f.service
        .call(&local, "set_reading_state", progress(0.5))
        .await
        .unwrap();
    let ann = f
        .accounts
        .create("ann", Some(PASSWORD), Role::Admin)
        .unwrap();
    let kept = |caller: Caller| {
        let service = f.service.clone();
        async move {
            let state = service
                .call(&caller, "reading_state", json!({"id": book}))
                .await
                .unwrap();
            serde_json::from_str::<Value>(state.get()).unwrap()
        }
    };

    let blocker = blocked_audible_move(&f);
    std::fs::write(&blocker, "in the way").unwrap();
    assert!(auth::adopt(&f.accounts, &f.service).is_err());
    assert!(
        !f.accounts.adopted().unwrap(),
        "a failed adoption is not remembered"
    );
    assert!(auth::adopt_now(&f.accounts, &f.service).await.eq(&false));

    std::fs::remove_file(&blocker).unwrap();
    assert_eq!(auth::adopt(&f.accounts, &f.service), Ok(true));
    assert!(f.accounts.adopted().unwrap());
    let owner = Caller {
        user: ann.id,
        role: Role::Admin,
    };
    assert_eq!(kept(owner).await["progress"], 0.5);
    assert_eq!(kept(local).await, Value::Null);
    let status = f
        .service
        .call(
            &Caller {
                user: ann.id,
                role: Role::Admin,
            },
            "audible_status",
            json!({}),
        )
        .await
        .unwrap();
    let status: Value = serde_json::from_str(status.get()).unwrap();
    assert_eq!(status["accounts"].as_array().unwrap().len(), 1);

    f.service
        .call(&local, "set_reading_state", progress(0.9))
        .await
        .unwrap();
    assert_eq!(auth::adopt(&f.accounts, &f.service), Ok(true));
    assert_eq!(
        kept(local).await["progress"],
        0.9,
        "once adopted, data written for the desktop user is left alone"
    );
}

#[tokio::test]
async fn adoption_waits_for_an_admin_and_starts_with_the_server() {
    let f = fixture(accounts_gate, 1 << 20);
    assert_eq!(auth::adopt(&f.accounts, &f.service), Ok(false));
    f.accounts
        .create("mem", Some(PASSWORD), Role::Member)
        .unwrap();
    assert_eq!(auth::adopt(&f.accounts, &f.service), Ok(false));
    assert!(!f.accounts.adopted().unwrap());

    let book = add_book(&f, "Dune.epub").await;
    f.service
        .call(
            &Caller::local(),
            "set_book_status",
            json!({"id": book, "status": "read", "rating": 4}),
        )
        .await
        .unwrap();
    let admin = f
        .accounts
        .create("ann", Some(PASSWORD), Role::Admin)
        .unwrap();
    assert_eq!(admin.id, 2);
    let code = bootstrap(&f.accounts, &f.service, "ignored", None)
        .await
        .unwrap();
    assert_eq!(code, None);
    assert!(f.accounts.adopted().unwrap());
    let cookie = sign_in_as(&f.app, "ann", PASSWORD).await;
    let status = rpc(&f.app, &cookie, "book_status", json!({"id": book})).await;
    assert_eq!(status.json(), json!({"status": "read", "rating": 4}));
}

#[tokio::test]
async fn members_may_upload_one_mebibyte_and_admins_up_to_the_limit() {
    let f = fixture(password, 3 << 20);
    let admin = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let uploads = f.dir.path().join("data").join("uploads");
    let staged = || std::fs::read_dir(&uploads).unwrap().count();

    assert_eq!(
        upload(&f.app, &mia, "a.epub", vec![0; 1 << 20])
            .await
            .status,
        StatusCode::OK
    );
    let before = staged();
    let over = upload(&f.app, &mia, "b.epub", vec![0; (1 << 20) + 1]).await;
    assert_eq!(over.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        over.json()["error"],
        "The file is larger than the 1 MB upload limit"
    );
    let streamed = Body::from_stream(futures_util::stream::iter(
        (0..3).map(|_| Ok::<_, std::io::Error>(vec![0u8; 400 << 10])),
    ));
    let chunked = send(
        &f.app,
        post("/api/uploads?name=c.epub", Some(&mia), streamed),
    )
    .await;
    assert_eq!(chunked.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(staged(), before, "a refused upload leaves nothing behind");

    assert_eq!(
        upload(&f.app, &admin, "d.epub", vec![0; 2 << 20])
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        upload(&f.app, &admin, "e.epub", vec![0; (3 << 20) + 1])
            .await
            .status,
        StatusCode::PAYLOAD_TOO_LARGE
    );

    let small = fixture(password, 1000);
    let mia = member(&small, "mia").await;
    assert_eq!(
        upload(&small.app, &mia, "f.epub", vec![0; 1001])
            .await
            .status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "the server limit still applies below one mebibyte"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_that_is_dropped_halfway_leaves_no_staged_file() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let uploads = f.dir.path().join("data").join("uploads");
    let limits = Limits {
        header: Duration::from_secs(5),
        stall: Duration::from_secs(30),
        connections: 8,
    };
    let (addr, stop) = listening(f.app.clone(), limits).await;
    let watched = uploads.clone();
    tokio::task::spawn_blocking(move || {
        let mut stream = std::net::TcpStream::connect(addr).unwrap();
        stream
            .write_all(
                format!(
                    "POST /api/uploads?name=half.epub HTTP/1.1\r\nHost: x\r\nx-shelfmark: 1\r\nCookie: {cookie}\r\nContent-Length: 500000\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();
        stream.write_all(&[0u8; 1000]).unwrap();
        let staged = || std::fs::read_dir(&watched).map_or(0, Iterator::count);
        let started = Instant::now();
        while staged() == 0 {
            assert!(started.elapsed() < Duration::from_secs(5), "never staged");
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(stream);
        let started = Instant::now();
        while staged() != 0 {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the staged file stayed behind"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    })
    .await
    .unwrap();
    let _ = stop.send(());
}

#[tokio::test]
async fn api_answers_are_never_cached_unless_the_route_says_so() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let no_store = |reply: &Reply| reply.header(header::CACHE_CONTROL).to_string();

    for uri in [
        "/api/session",
        "/api/jobs",
        "/api/users",
        "/api/account/sessions",
    ] {
        let reply = send(&f.app, get(uri, Some(&admin))).await;
        assert_eq!(no_store(&reply), "no-store", "{uri}");
    }
    let reply = rpc(&f.app, &admin, "get_prefs", json!({})).await;
    assert_eq!(no_store(&reply), "no-store");
    let unauthorised = send(&f.app, get("/api/jobs", None)).await;
    assert_eq!(unauthorised.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_store(&unauthorised), "no-store");
    let out = send(&f.app, post("/api/logout", Some(&admin), "")).await;
    assert_eq!(no_store(&out), "no-store");

    let admin = sign_in(&f.app).await;
    let staged = upload(&f.app, &admin, "Dune.epub", epub()).await;
    assert_eq!(no_store(&staged), "no-store");
    let token = staged.json()["token"].as_str().unwrap().to_string();
    let added = rpc(&f.app, &admin, "add_books", json!({"paths": [token]})).await;
    let id = added.json()[0]["bookId"].as_i64().unwrap();
    let image = upload(&f.app, &admin, "cover.png", BASE64.decode(PIXEL).unwrap()).await;
    let token = image.json()["token"].as_str().unwrap().to_string();
    rpc(
        &f.app,
        &admin,
        "set_cover_from_file",
        json!({"id": id, "path": token}),
    )
    .await;
    let cover = send(&f.app, get(&format!("/api/covers/{id}"), Some(&admin))).await;
    assert_eq!(cover.status, StatusCode::OK);
    assert_eq!(cover.header(header::CACHE_CONTROL), "private, no-cache");
    let file = send(&f.app, get(&format!("/api/books/{id}/EPUB"), Some(&admin))).await;
    assert_eq!(file.header(header::CACHE_CONTROL), "private, no-cache");
    let page = send(&f.app, get("/", None)).await;
    assert_eq!(page.header(header::CACHE_CONTROL), "no-cache");
}

#[tokio::test]
async fn deleting_a_user_removes_their_reading_data_and_audible_connection() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let book = add_book(&f, "Dune.epub").await;
    connect_audible(&f, &mia, "mia@example.com").await;
    let set = rpc(
        &f.app,
        &mia,
        "set_book_status",
        json!({"id": book, "status": "read", "rating": 7}),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK);
    let mia_id = f
        .accounts
        .list()
        .unwrap()
        .iter()
        .find(|u| u.name == "mia")
        .unwrap()
        .id;
    let theirs = f
        .dir
        .path()
        .join("data")
        .join("config")
        .join("users")
        .join(mia_id.to_string());
    assert!(theirs.is_dir());

    let gone = send(
        &f.app,
        api("DELETE", &format!("/api/users/{mia_id}"), &admin, json!({})),
    )
    .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    assert!(!theirs.exists());
    let ghost = Caller {
        user: mia_id,
        role: Role::Member,
    };
    let status = f
        .service
        .call(&ghost, "book_status", json!({"id": book}))
        .await
        .unwrap();
    assert_eq!(status.get(), r#"{"status":null,"rating":null}"#);
}

fn enters(accounts: &Accounts, name: &str, password: &str) -> bool {
    let now = shelfmark_accounts::now();
    let entry = accounts.enter(name, password, None, now).unwrap();
    matches!(entry, Entry::Open(_))
}

fn reset_with(data: &Path, args: &[&str], input: &str) -> Result<String, String> {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    crate::reset::reset(
        data,
        &args,
        &mut std::io::Cursor::new(input.as_bytes().to_vec()),
    )
}

#[test]
fn reset_password_recovers_an_admin_and_can_make_one() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let new = "a brand new passphrase";

    let none = reset_with(&data, &["admin"], &format!("{new}\n")).unwrap_err();
    assert!(none.contains("--create"), "{none}");
    assert!(
        !data.join("accounts.db").exists(),
        "nothing is made without --create"
    );
    let made = reset_with(&data, &["admin", "--create"], &format!("{new}\r\n")).unwrap();
    assert!(made.contains("created the admin admin"), "{made}");

    let accounts = Accounts::open(&data).unwrap();
    let t = shelfmark_accounts::now();
    assert!(enters(&accounts, "admin", new));
    let guest = accounts
        .proxy_user("viewer", Some("nobody"))
        .unwrap()
        .unwrap();
    let token = accounts.begin(guest.id, "t", t).unwrap();
    accounts
        .update(
            guest.id,
            shelfmark_accounts::Patch {
                disabled: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    drop(accounts);

    let done = reset_with(&data, &["VIEWER"], &format!("{new}\n")).unwrap();
    assert!(done.contains("signed it out everywhere"), "{done}");
    let accounts = Accounts::open(&data).unwrap();
    assert!(accounts.resolve(&token, t).unwrap().is_none());
    let Entry::Open(user) = accounts.enter("viewer", new, None, t).unwrap() else {
        panic!("the new password works");
    };
    assert_eq!((user.role, user.disabled), (Role::Admin, false));
    assert_eq!(accounts.count().unwrap(), 2);

    for (args, input) in [
        (vec![], "x\n"),
        (vec!["a", "b"], "x\n"),
        (vec!["admin", "--bogus"], "x\n"),
        (vec!["admin"], ""),
        (vec!["admin"], "\n"),
        (vec!["admin"], "short\n"),
        (vec!["ghost"], &format!("{new}\n")[..]),
        (vec!["bad\u{202e}name", "--create"], &format!("{new}\n")[..]),
    ] {
        let refused = reset_with(&data, &args, input);
        assert!(refused.is_err(), "{args:?} {input:?}");
    }
    assert_eq!(accounts.count().unwrap(), 2);
    assert!(
        enters(&accounts, "admin", new),
        "a refused reset changes nothing"
    );
}

#[tokio::test]
async fn a_reset_user_can_sign_in_after_switching_from_proxy_to_password_mode() {
    let f = fixture(proxy, 1 << 20);
    send(&f.app, proxied("/api/session", Some("alice"))).await;
    send(&f.app, proxied("/api/session", Some("bob"))).await;
    assert!(!f.accounts.user(1).unwrap().unwrap().has_password);
    let data = f.dir.path().join("data");

    reset_with(&data, &["alice"], "twelve chars!\n").unwrap();
    let password_mode = router(Server::new(
        f.service.clone(),
        accounts_gate(f.accounts.clone()),
        &f.dir.path().join("build"),
        1 << 20,
    ));
    let cookie = sign_in_as(&password_mode, "alice", "twelve chars!").await;
    let users = send(&password_mode, get("/api/users", Some(&cookie))).await;
    assert_eq!(users.status, StatusCode::OK);
    assert_eq!(users.json().as_array().unwrap().len(), 2);
}

fn bearer(method: &str, uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("x-shelfmark", "1")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

async fn link_device(f: &Fixture, cookie: &str, name: &str, kind: &str) -> (i64, String) {
    let reply = send(
        &f.app,
        api(
            "POST",
            "/api/account/devices",
            cookie,
            json!({"name": name, "kind": kind}),
        ),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let made = reply.json();
    assert_eq!(made["name"], name);
    assert_eq!(made["kind"], kind);
    (
        made["id"].as_i64().unwrap(),
        made["token"].as_str().unwrap().to_string(),
    )
}

async fn pending(f: &Fixture, token: &str) -> Vec<Vec<String>> {
    let reply = send(&f.app, bearer("GET", "/api/device/pending", token)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header(header::CACHE_CONTROL), "no-store");
    String::from_utf8(reply.body)
        .unwrap()
        .lines()
        .map(|line| line.split('\t').map(str::to_string).collect())
        .collect()
}

#[tokio::test]
async fn a_device_token_opens_the_device_api_and_nothing_else() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let id = add_book(&f, "book.epub").await;
    let (_, token) = link_device(&f, &cookie, "Paperwhite", "kindle").await;

    assert!(pending(&f, &token).await.is_empty());
    let typed = token.replace('-', "").to_lowercase();
    assert!(pending(&f, &typed).await.is_empty());

    for (method, uri) in [
        ("POST", "/api/rpc/list_books".to_string()),
        ("GET", format!("/api/books/{id}/EPUB")),
        ("GET", "/api/account/sessions".to_string()),
        ("GET", "/api/users".to_string()),
        ("GET", "/api/jobs".to_string()),
    ] {
        let reply = send(&f.app, bearer(method, &uri, &token)).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{uri}");
    }

    let with_cookie = send(&f.app, get("/api/device/pending", Some(&cookie))).await;
    assert_eq!(with_cookie.status, StatusCode::UNAUTHORIZED);
    let nothing = send(&f.app, get("/api/device/pending", None)).await;
    assert_eq!(nothing.status, StatusCode::UNAUTHORIZED);
    let wrong = send(
        &f.app,
        bearer(
            "GET",
            "/api/device/pending",
            "AAAAA-AAAAA-AAAAA-AAAAA-AAAAA",
        ),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let basic = Request::get("/api/device/pending")
        .header(
            header::AUTHORIZATION,
            format!("Basic {}", BASE64.encode(format!("admin:{token}"))),
        )
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&f.app, basic).await.status, StatusCode::UNAUTHORIZED);
    let unsigned = Request::post(format!("/api/device/books/{id}/done"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&f.app, unsigned).await.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_sent_book_is_converted_for_the_kindle_and_pending_until_confirmed() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let id = add_book(&f, "book.epub").await;
    let (device, token) = link_device(&f, &cookie, "Paperwhite", "kindle").await;
    let target = format!("device:{device}");

    let sent = rpc(
        &f.app,
        &cookie,
        "kindle_send",
        json!({"ids": [id, 999], "target": target}),
    )
    .await;
    assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    assert_eq!(sent.json(), json!(1));

    let lines = pending(&f, &token).await;
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0][0], id.to_string());
    assert_eq!(lines[0][1].len(), 36, "a converted book carries its uuid");
    assert!(lines[0][2].ends_with(&format!("({id}).azw3")), "{lines:?}");

    let file = send(
        &f.app,
        bearer("GET", &format!("/api/device/books/{id}/file"), &token),
    )
    .await;
    assert_eq!(file.status, StatusCode::OK);
    assert_eq!(
        file.header(header::CONTENT_TYPE),
        "application/x-mobipocket-ebook"
    );
    assert!(file.header(header::CONTENT_DISPOSITION).contains(".azw3"));
    assert_eq!(&file.body[60..68], b"BOOKMOBI");
    let formats = rpc(&f.app, &cookie, "get_book", json!({"id": id})).await;
    assert_eq!(formats.json()["formats"], json!(["EPUB"]));
    let again = send(
        &f.app,
        bearer("GET", &format!("/api/device/books/{id}/file"), &token),
    )
    .await;
    assert_eq!(again.body, file.body);
    let missing = send(&f.app, bearer("GET", "/api/device/books/999/file", &token)).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);

    let status = rpc(&f.app, &cookie, "kindle_status", json!({}))
        .await
        .json();
    assert_eq!(status["devices"][0]["name"], "Paperwhite");
    assert_eq!(status["devices"][0]["target"], target);
    assert_eq!(status["queue"][0]["bookId"], id);
    assert_eq!(status["queue"][0]["delivered"], Value::Null);

    let done = format!("/api/device/books/{id}/done");
    assert_eq!(
        send(&f.app, bearer("POST", &done, &token)).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&f.app, bearer("POST", "/api/device/books/999/done", &token))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert!(pending(&f, &token).await.is_empty());
    let status = rpc(&f.app, &cookie, "kindle_status", json!({}))
        .await
        .json();
    assert!(status["queue"][0]["delivered"].is_string());
    assert!(status["devices"][0]["lastSeen"].is_i64());

    rpc(
        &f.app,
        &cookie,
        "kindle_send",
        json!({"ids": [id], "target": target}),
    )
    .await;
    assert_eq!(pending(&f, &token).await.len(), 1);
    let removed = rpc(
        &f.app,
        &cookie,
        "kindle_remove",
        json!({"target": target, "bookId": id}),
    )
    .await;
    assert_eq!(removed.status, StatusCode::OK);
    assert!(pending(&f, &token).await.is_empty());
}

#[tokio::test]
async fn automatic_sending_queues_only_books_added_afterwards() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let old = add_book(&f, "old.epub").await;
    let (device, token) = link_device(&f, &cookie, "Paperwhite", "kindle").await;
    let target = format!("device:{device}");
    let auto = |on: bool| json!({"target": target, "auto": on});

    let set = rpc(&f.app, &cookie, "kindle_set_auto", auto(true)).await;
    assert_eq!(set.status, StatusCode::OK, "{:?}", set.json());
    assert!(pending(&f, &token).await.is_empty());
    let new = add_book(&f, "new.epub").await;
    assert_ne!(old, new);
    let lines = pending(&f, &token).await;
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0][0], new.to_string());
    let status = rpc(&f.app, &cookie, "kindle_status", json!({}))
        .await
        .json();
    assert_eq!(status["devices"][0]["auto"], true);

    send(
        &f.app,
        bearer("POST", &format!("/api/device/books/{new}/done"), &token),
    )
    .await;
    rpc(&f.app, &cookie, "kindle_set_auto", auto(true)).await;
    assert!(pending(&f, &token).await.is_empty());
    rpc(&f.app, &cookie, "kindle_set_auto", auto(false)).await;
    add_book(&f, "later.epub").await;
    assert!(pending(&f, &token).await.is_empty());
}

#[tokio::test]
async fn devices_and_their_queues_belong_to_one_user() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let ann = member(&f, "ann").await;
    let id = add_book(&f, "book.epub").await;
    let (device, token) = link_device(&f, &ann, "Ann's Kindle", "kindle").await;
    let target = format!("device:{device}");
    let send_to = |target: &str| json!({"ids": [id], "target": target});

    let foreign = rpc(&f.app, &admin, "kindle_send", send_to(&target)).await;
    assert_eq!(foreign.status, StatusCode::BAD_REQUEST);
    for bad in ["device:999", "device:x", "printer", ""] {
        let reply = rpc(&f.app, &ann, "kindle_send", send_to(bad)).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let no_address = rpc(&f.app, &ann, "kindle_send", send_to("email")).await;
    assert_eq!(no_address.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        no_address.json()["error"],
        "Set your Kindle email address first"
    );
    let status = rpc(&f.app, &admin, "kindle_status", json!({})).await.json();
    assert_eq!(status["devices"], json!([]));

    rpc(&f.app, &ann, "kindle_send", send_to(&target)).await;
    assert_eq!(pending(&f, &token).await.len(), 1);
    let uri = format!("/api/account/devices/{device}");
    let other = send(&f.app, api("DELETE", &uri, &admin, json!({}))).await;
    assert_eq!(other.status, StatusCode::NO_CONTENT);
    assert_eq!(pending(&f, &token).await.len(), 1);
    let own = send(&f.app, api("DELETE", &uri, &ann, json!({}))).await;
    assert_eq!(own.status, StatusCode::NO_CONTENT);
    let gone = send(&f.app, bearer("GET", "/api/device/pending", &token)).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["devices"], json!([]));
    assert_eq!(status["queue"], json!([]));

    let unnamed = send(
        &f.app,
        api(
            "POST",
            "/api/account/devices",
            &ann,
            json!({"name": " ", "kind": "kindle"}),
        ),
    )
    .await;
    assert_eq!(unnamed.status, StatusCode::BAD_REQUEST);
    let unknown = send(
        &f.app,
        api(
            "POST",
            "/api/account/devices",
            &ann,
            json!({"name": "Kobo", "kind": "kobo"}),
        ),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::BAD_REQUEST);
}

type Mails = Arc<std::sync::Mutex<Vec<String>>>;

fn smtp_server(refused: &'static str) -> (u16, Mails) {
    use std::io::{BufRead, BufReader};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mails = Mails::default();
    let seen = mails.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut out) = stream else { break };
            let mut reader = BufReader::new(out.try_clone().unwrap());
            out.write_all(b"220 test ESMTP\r\n").unwrap();
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let command = line.to_ascii_uppercase();
                let reply = if command.starts_with("EHLO") {
                    "250-test\r\n250 SIZE 100000000\r\n"
                } else if command.starts_with("RCPT") && line.contains(refused) {
                    "550 no such user\r\n"
                } else if command.starts_with("DATA") {
                    out.write_all(b"354 go on\r\n").unwrap();
                    let mut mail = String::new();
                    loop {
                        line.clear();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == ".\r\n" {
                            break;
                        }
                        mail.push_str(&line);
                    }
                    seen.lock().unwrap().push(mail);
                    "250 ok\r\n"
                } else if command.starts_with("QUIT") {
                    let _ = out.write_all(b"221 bye\r\n");
                    break;
                } else {
                    "250 ok\r\n"
                };
                if out.write_all(reply.as_bytes()).is_err() {
                    break;
                }
            }
        }
    });
    (port, mails)
}

fn mail_through(f: &Fixture, port: u16) {
    f.service
        .set_smtp(Smtp {
            host: "127.0.0.1".into(),
            port,
            security: Security::None,
            user: None,
            password: None,
            from: "Shelfmark <books@example.org>".into(),
        })
        .unwrap();
}

async fn sweep(f: &Fixture) -> Result<(), String> {
    let service = f.service.clone();
    tokio::task::spawn_blocking(move || service.kindle_sweep())
        .await
        .unwrap()
}

fn address(address: Option<&str>, auto: bool) -> Value {
    json!({"address": address, "auto": auto})
}

#[tokio::test]
async fn pictures_of_pages_are_cut_only_for_devices() {
    let f = fixture(password, 1 << 20);
    let (port, mails) = smtp_server("bob@");
    mail_through(&f, port);
    let cookie = sign_in(&f.app).await;
    let plain = add_book(&f, "Dune.epub").await;
    let id = add_file(&f, "Pictures.epub", picture_epub()).await;
    let (_, token) = link_device(&f, &cookie, "Reader", "koreader").await;
    let (_, kindle) = link_device(&f, &cookie, "Paperwhite", "kindle").await;
    let file = async |id: i64, token: &str| {
        let uri = format!("/api/device/books/{id}/file");
        send(&f.app, bearer("GET", &uri, token)).await
    };
    let library = async |id: i64| {
        let uri = format!("/api/books/{id}/EPUB");
        send(&f.app, get(&uri, Some(&cookie))).await.body
    };

    let got = file(id, &token).await;
    assert_eq!(got.status, StatusCode::OK);
    assert_eq!(got.header(header::CONTENT_TYPE), "application/epub+zip");
    assert!(got.header(header::CONTENT_DISPOSITION).contains(&format!("({id}).epub")));
    assert!(is_cut(&got.body));
    assert_eq!(&file(id, &kindle).await.body[60..68], b"BOOKMOBI");
    assert_eq!(file(id, &token).await.body, got.body);
    assert_eq!(library(id).await, picture_epub());
    assert_eq!(file(plain, &token).await.body, library(plain).await);

    rpc(&f.app, &cookie, "kindle_set_email", address(Some("ann@kindle.com"), false)).await;
    rpc(&f.app, &cookie, "kindle_send", json!({"ids": [id], "target": "email"})).await;
    sweep(&f).await.unwrap();
    let mail = mails.lock().unwrap()[0].replace("\r\n", "");
    assert!(mail.contains(&BASE64.encode(&got.body)));

    let uri = format!("/api/device/books/{id}/progress");
    for (position, kept) in [
        ("/body/DocFragment[1]/body/main/div[3]/div[2]/img.0", "KOREADER"),
        ("/body/DocFragment[1]/body/p[3]/img.0", "EPUB"),
    ] {
        let sent = json!({"fraction": 0.5, "position": position, "cfi": "epubcfi(/6/2!/4/6)"});
        let put = send(&f.app, device("PUT", &uri, &token, sent)).await;
        assert_eq!(put.status, StatusCode::OK, "{:?}", put.json());
        let state = rpc(&f.app, &cookie, "reading_state", json!({"id": id})).await.json();
        assert_eq!(state["format"], kept, "{position}");
        assert_eq!(state["progress"], 0.5);
    }
}

#[tokio::test]
async fn pictures_of_pages_are_cut_when_sent_over_usb() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    std::fs::create_dir(at("reader")).unwrap();
    std::fs::create_dir(at("library")).unwrap();
    std::fs::write(at("Pictures.epub"), picture_epub()).unwrap();
    let service = Service::new(&at("config"), &at("cache"));
    let call = async |op: &str, args: Value| {
        let out = service.call(&Caller::local(), op, args).await.unwrap();
        serde_json::from_str::<Value>(out.get()).unwrap()
    };
    call("create_library", json!({"path": at("library")})).await;
    let added = call("add_books", json!({"paths": [at("Pictures.epub")]})).await;
    let reader = call("add_folder_device", json!({"path": at("reader")})).await;
    let args = json!({"deviceId": reader["id"], "ids": [added[0]["bookId"]]});
    let sent = call("send_to_device", args).await;
    assert_eq!(sent[0]["error"], Value::Null);
    let path = sent[0]["book"]["path"].as_str().unwrap();
    assert!(is_cut(&std::fs::read(path).unwrap()), "{path}");
}

#[tokio::test]
async fn queued_books_are_mailed_to_the_kindle_address_once() {
    let f = fixture(password, 1 << 20);
    let (port, mails) = smtp_server("bob@");
    mail_through(&f, port);
    let ann = sign_in(&f.app).await;
    let bob = member(&f, "bob").await;
    let id = add_book(&f, "book.epub").await;
    let count = || mails.lock().unwrap().len();

    for bad in [
        "nope",
        "ann@gmail.com",
        "ann@kindle.com.example.org",
        "a b@kindle.com",
    ] {
        let reply = rpc(&f.app, &ann, "kindle_set_email", address(Some(bad), false)).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let set = rpc(
        &f.app,
        &ann,
        "kindle_set_email",
        address(Some(" Ann@Kindle.com "), false),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "{:?}", set.json());
    rpc(
        &f.app,
        &bob,
        "kindle_set_email",
        address(Some("bob@kindle.com"), false),
    )
    .await;
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["smtp"], true);
    assert_eq!(status["sender"], "books@example.org");
    assert_eq!(
        status["email"],
        json!({"address": "ann@kindle.com", "auto": false, "rules": null})
    );

    for cookie in [&ann, &bob] {
        let sent = rpc(
            &f.app,
            cookie,
            "kindle_send",
            json!({"ids": [id], "target": "email"}),
        )
        .await;
        assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.json());
    }
    sweep(&f).await.unwrap();
    assert_eq!(count(), 1);
    let mail = mails.lock().unwrap()[0].clone();
    assert!(mail.contains("To: ann@kindle.com\r\n"), "{mail}");
    assert!(mail.contains("books@example.org"), "{mail}");
    assert!(mail.contains("Subject: Dune: Messiah\r\n"), "{mail}");
    assert!(mail.contains("application/epub+zip"), "{mail}");
    assert!(
        mail.contains("Dune_ Messiah - Frank Herbert.epub"),
        "{mail}"
    );
    let file = send(&f.app, get(&format!("/api/books/{id}/EPUB"), Some(&ann))).await;
    let unwrapped = mail.replace("\r\n", "");
    assert!(unwrapped.contains(&BASE64.encode(&file.body)));

    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert!(status["queue"][0]["delivered"].is_string());
    assert_eq!(status["queue"][0]["error"], Value::Null);
    let status = rpc(&f.app, &bob, "kindle_status", json!({})).await.json();
    assert_eq!(status["queue"][0]["delivered"], Value::Null);
    let refused = status["queue"][0]["error"].as_str().unwrap();
    assert!(refused.contains("550"), "{refused}");

    sweep(&f).await.unwrap();
    assert_eq!(count(), 1);

    let test = rpc(&f.app, &ann, "kindle_test_email", json!({})).await;
    assert_eq!(test.status, StatusCode::OK, "{:?}", test.json());
    assert_eq!(count(), 2);
    assert!(mails.lock().unwrap()[1].contains("Shelfmark test.txt"));

    rpc(
        &f.app,
        &ann,
        "kindle_set_email",
        address(Some("ann@kindle.com"), true),
    )
    .await;
    sweep(&f).await.unwrap();
    assert_eq!(count(), 2);
    add_book(&f, "new.epub").await;
    sweep(&f).await.unwrap();
    assert_eq!(count(), 3);

    let cleared = rpc(&f.app, &ann, "kindle_set_email", address(None, false)).await;
    assert_eq!(cleared.status, StatusCode::OK);
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["email"], Value::Null);
    assert!(
        status["queue"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["target"] != "email")
    );
    let unset = rpc(
        &f.app,
        &ann,
        "kindle_send",
        json!({"ids": [id], "target": "email"}),
    )
    .await;
    assert_eq!(unset.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn mail_waits_while_the_mail_server_is_down_and_needs_one_at_all() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let id = add_book(&f, "book.epub").await;
    let wanted = address(Some("ann@kindle.com"), false);
    let none = rpc(&f.app, &cookie, "kindle_set_email", wanted.clone()).await;
    assert_eq!(none.status, StatusCode::BAD_REQUEST);
    assert!(
        none.json()["error"]
            .as_str()
            .unwrap()
            .contains("SHELFMARK_SMTP_HOST")
    );
    let status = rpc(&f.app, &cookie, "kindle_status", json!({}))
        .await
        .json();
    assert_eq!(status["smtp"], false);
    sweep(&f).await.unwrap();

    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    mail_through(&f, closed);
    let set = rpc(&f.app, &cookie, "kindle_set_email", wanted).await;
    assert_eq!(set.status, StatusCode::OK, "{:?}", set.json());
    rpc(
        &f.app,
        &cookie,
        "kindle_send",
        json!({"ids": [id], "target": "email"}),
    )
    .await;
    assert!(sweep(&f).await.is_err());
    let status = rpc(&f.app, &cookie, "kindle_status", json!({}))
        .await
        .json();
    assert_eq!(status["queue"][0]["delivered"], Value::Null);
    assert_eq!(status["queue"][0]["error"], Value::Null);
    let test = rpc(&f.app, &cookie, "kindle_test_email", json!({})).await;
    assert_eq!(test.status, StatusCode::BAD_REQUEST);
}

#[test]
fn mail_settings_come_from_the_environment_together() {
    let with = |extra: &[(&'static str, &str)]| {
        let mut pairs = vec![
            ("SHELFMARK_LIBRARY", "/library".to_string()),
            ("SHELFMARK_DATA_DIR", "/data".to_string()),
        ];
        pairs.extend(extra.iter().map(|(k, v)| (*k, v.to_string())));
        config(move |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.clone())
        })
    };
    const HOST: (&str, &str) = ("SHELFMARK_SMTP_HOST", "mail.example.org");
    const FROM: (&str, &str) = ("SHELFMARK_SMTP_FROM", "books@example.org");
    assert!(with(&[]).unwrap().smtp.is_none());
    let plain = with(&[HOST, FROM]).unwrap().smtp.unwrap();
    assert_eq!((plain.host.as_str(), plain.port), ("mail.example.org", 587));
    assert_eq!(plain.security, Security::StartTls);
    assert_eq!((plain.user, plain.password), (None, None));
    let tls = with(&[HOST, FROM, ("SHELFMARK_SMTP_SECURITY", "tls")]).unwrap();
    assert_eq!(tls.smtp.unwrap().port, 465);
    let relay = with(&[
        HOST,
        FROM,
        ("SHELFMARK_SMTP_SECURITY", "none"),
        ("SHELFMARK_SMTP_PORT", "2525"),
        ("SHELFMARK_SMTP_USER", "books"),
        ("SHELFMARK_SMTP_PASSWORD", "secret"),
    ])
    .unwrap()
    .smtp
    .unwrap();
    assert_eq!((relay.port, relay.security), (2525, Security::None));
    assert_eq!(relay.password.as_deref(), Some("secret"));
    for bad in [
        vec![HOST],
        vec![FROM],
        vec![("SHELFMARK_SMTP_PORT", "25")],
        vec![HOST, FROM, ("SHELFMARK_SMTP_PORT", "0")],
        vec![HOST, FROM, ("SHELFMARK_SMTP_PORT", "smtp")],
        vec![HOST, FROM, ("SHELFMARK_SMTP_SECURITY", "ssl")],
        vec![HOST, FROM, ("SHELFMARK_SMTP_USER", "books")],
        vec![HOST, FROM, ("SHELFMARK_SMTP_PASSWORD", "secret")],
    ] {
        assert!(with(&bad).is_err(), "{bad:?}");
    }
}

fn basic(uri: &str, token: &str) -> Request<Body> {
    Request::get(uri)
        .header(
            header::AUTHORIZATION,
            format!("Basic {}", BASE64.encode(format!("reader:{token}"))),
        )
        .body(Body::empty())
        .unwrap()
}

async fn feed(f: &Fixture, uri: &str, token: &str) -> String {
    let reply = send(&f.app, basic(uri, token)).await;
    assert_eq!(reply.status, StatusCode::OK, "{uri}");
    assert!(
        reply
            .header(header::CONTENT_TYPE)
            .starts_with("application/atom+xml;profile=opds-catalog"),
        "{uri}"
    );
    let xml = String::from_utf8(reply.body).unwrap();
    assert!(
        xml.starts_with("<?xml") && xml.ends_with("</feed>\n"),
        "{xml}"
    );
    assert_eq!(
        xml.matches("<entry>").count(),
        xml.matches("</entry>").count()
    );
    xml
}

#[tokio::test]
async fn the_catalog_lists_books_for_a_device_that_signs_in_with_its_token() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let id = add_book(&f, "book.epub").await;
    let (device, token) = link_device(&f, &cookie, "KOReader", "koreader").await;

    let anonymous = send(&f.app, get("/opds", None)).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert!(
        anonymous
            .header(header::WWW_AUTHENTICATE)
            .starts_with("Basic realm=")
    );
    let signed_in = send(&f.app, get("/opds/all", Some(&cookie))).await;
    assert_eq!(signed_in.status, StatusCode::UNAUTHORIZED);
    let wrong = send(&f.app, basic("/opds", "AAAAA-AAAAA-AAAAA-AAAAA-AAAAA")).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let by_bearer = send(&f.app, bearer("GET", "/opds", &token)).await;
    assert_eq!(by_bearer.status, StatusCode::OK);

    let root = feed(&f, "/opds", &token).await;
    for href in [
        "/opds/queue",
        "/opds/new",
        "/opds/all",
        "/opds/opensearch.xml",
    ] {
        assert!(root.contains(&format!("href=\"{href}\"")), "{href}");
    }
    assert!(root.contains("/opds/search?q={searchTerms}"));
    let described = send(&f.app, basic("/opds/opensearch.xml", &token)).await;
    assert_eq!(described.status, StatusCode::OK);

    let link = format!("href=\"/opds/books/{id}/book.epub\" type=\"application/epub+zip\"");
    for uri in [
        "/opds/all",
        "/opds/new",
        "/opds/search?q=dune",
        "/opds/all?page=1",
    ] {
        let xml = feed(&f, uri, &token).await;
        assert!(xml.contains("<title>Dune: Messiah</title>"), "{uri}");
        assert!(xml.contains("<author><name>Frank Herbert</name></author>"));
        assert!(xml.contains(&link), "{xml}");
        assert!(!xml.contains("rel=\"next\""));
    }
    for uri in ["/opds/search?q=zzz", "/opds/all?page=2", "/opds/queue"] {
        assert!(!feed(&f, uri, &token).await.contains("<entry>"), "{uri}");
    }
    assert!(
        feed(&f, "/opds/all?page=2", &token)
            .await
            .contains("rel=\"previous\" href=\"/opds/all?page=1\"")
    );

    let file = send(
        &f.app,
        basic(&format!("/opds/books/{id}/book.epub"), &token),
    )
    .await;
    assert_eq!(file.status, StatusCode::OK);
    assert_eq!(file.header(header::CONTENT_TYPE), "application/epub+zip");
    assert_eq!(&file.body[..2], b"PK");
    for missing in [
        format!("/opds/books/{id}/book.pdf"),
        format!("/opds/books/{id}/book"),
        "/opds/books/999/book.epub".to_string(),
        "/opds/covers/999".to_string(),
        "/opds/nothing".to_string(),
    ] {
        let reply = send(&f.app, basic(&missing, &token)).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{missing}");
    }

    rpc(
        &f.app,
        &cookie,
        "kindle_send",
        json!({"ids": [id], "target": format!("device:{device}")}),
    )
    .await;
    assert!(feed(&f, "/opds/queue", &token).await.contains(&link));
}

#[test]
fn catalog_text_is_escaped_dated_and_paged() {
    use crate::opds::{PAGE, esc, page_of, stamp};
    assert_eq!(
        esc("Tom & <Jerry> \"x\" 'y'\u{1}\u{b}\tz"),
        "Tom &amp; &lt;Jerry&gt; &quot;x&quot; &apos;y&apos;\tz"
    );
    assert_eq!(stamp(0), "1970-01-01T00:00:00Z");
    assert_eq!(stamp(951_782_400_000), "2000-02-29T00:00:00Z");
    assert_eq!(stamp(1_797_206_399_999), "2026-12-13T23:59:59Z");
    let items: Vec<usize> = (0..PAGE + 3).collect();
    assert_eq!(page_of(&items, 1), (&items[..PAGE], true));
    assert_eq!(page_of(&items, 2), (&items[PAGE..], false));
    assert_eq!(page_of(&items, 3), (&items[..0], false));
    assert_eq!(page_of(&items, 0), (&items[..PAGE], true));
}

#[tokio::test]
async fn the_kindle_client_is_packed_with_this_server_and_the_device_token() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let (_, token) = link_device(&f, &cookie, "Paperwhite", "kindle").await;
    let pack = |server: &str, token: &str| {
        api(
            "POST",
            "/api/account/devices/client",
            &cookie,
            json!({"server": server, "token": token}),
        )
    };

    let reply = send(&f.app, pack("https://books.example.org/", &token)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header(header::CONTENT_TYPE), "application/zip");
    assert!(
        reply
            .header(header::CONTENT_DISPOSITION)
            .contains("shelfmark-sync.zip")
    );
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(reply.body)).unwrap();
    let mut names: Vec<String> = zip
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "shelfmark-sync/README.txt",
            "shelfmark-sync/bin/daemon.sh",
            "shelfmark-sync/bin/sync.sh",
            "shelfmark-sync/config",
            "shelfmark-sync/config.xml",
            "shelfmark-sync/menu.json",
        ]
    );
    let mut config = String::new();
    zip.by_name("shelfmark-sync/config")
        .unwrap()
        .read_to_string(&mut config)
        .unwrap();
    assert_eq!(
        config,
        format!("SERVER='https://books.example.org'\nTOKEN='{token}'\nINSECURE=0\n")
    );
    let mut menu = String::new();
    zip.by_name("shelfmark-sync/menu.json")
        .unwrap()
        .read_to_string(&mut menu)
        .unwrap();
    assert!(serde_json::from_str::<Value>(&menu).unwrap()["items"].is_array());

    for (server, token) in [
        ("books.example.org", token.as_str()),
        ("ftp://books.example.org", token.as_str()),
        ("https://", token.as_str()),
        ("https://x'; rm -rf /mnt/us; '", token.as_str()),
        ("https://books.example.org/$(id)", token.as_str()),
        ("https://books.example.org", "a'b"),
        ("https://books.example.org", ""),
    ] {
        let reply = send(&f.app, pack(server, token)).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{server} {token}");
    }
    let plugin = send(
        &f.app,
        api(
            "POST",
            "/api/account/devices/client",
            &cookie,
            json!({"server": "https://books.example.org", "token": token, "kind": "koreader"}),
        ),
    )
    .await;
    assert_eq!(plugin.status, StatusCode::OK);
    assert!(
        plugin
            .header(header::CONTENT_DISPOSITION)
            .contains("shelfmark.koplugin.zip")
    );
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(plugin.body)).unwrap();
    let mut names: Vec<String> = zip
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "shelfmark.koplugin/README.txt",
            "shelfmark.koplugin/_meta.lua",
            "shelfmark.koplugin/config.lua",
            "shelfmark.koplugin/main.lua",
            "shelfmark.koplugin/shelfmark_browser.lua",
            "shelfmark.koplugin/shelfmark_dictionaries.lua",
            "shelfmark.koplugin/shelfmark_files.lua",
            "shelfmark.koplugin/shelfmark_log.lua",
            "shelfmark.koplugin/shelfmark_notes.lua",
            "shelfmark.koplugin/shelfmark_positions.lua",
            "shelfmark.koplugin/shelfmark_ratings.lua",
            "shelfmark.koplugin/shelfmark_screens.lua",
            "shelfmark.koplugin/shelfmark_shelves.lua",
            "shelfmark.koplugin/shelfmark_words.lua",
        ]
    );
    let mut config = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("shelfmark.koplugin/config.lua").unwrap(),
        &mut config,
    )
    .unwrap();
    assert_eq!(
        config,
        format!(
            "return {{\n    server = \"https://books.example.org\",\n    token = \"{token}\",\n}}\n"
        )
    );

    let anonymous = send(
        &f.app,
        post(
            "/api/account/devices/client",
            None,
            json!({"server": "https://x.org", "token": token}).to_string(),
        ),
    )
    .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_koreader_device_gets_the_book_as_it_is_in_the_library() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let id = add_book(&f, "book.epub").await;
    let (device, token) = link_device(&f, &cookie, "KOReader", "koreader").await;
    rpc(
        &f.app,
        &cookie,
        "kindle_send",
        json!({"ids": [id], "target": format!("device:{device}")}),
    )
    .await;

    let lines = pending(&f, &token).await;
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0][1], "-");
    assert!(lines[0][2].ends_with(&format!("({id}).epub")), "{lines:?}");
    let file = send(
        &f.app,
        bearer("GET", &format!("/api/device/books/{id}/file"), &token),
    )
    .await;
    assert_eq!(file.status, StatusCode::OK);
    assert_eq!(file.header(header::CONTENT_TYPE), "application/epub+zip");
    assert!(file.header(header::CONTENT_DISPOSITION).contains(".epub"));
    let original = send(&f.app, get(&format!("/api/books/{id}/EPUB"), Some(&cookie))).await;
    assert_eq!(file.body, original.body);
}

fn device(method: &str, uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("x-shelfmark", "1")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn devices_of_two_users_keep_their_own_progress_in_the_same_book() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (_, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let uri = format!("/api/device/books/{book}/progress");

    let none = send(&f.app, bearer("GET", &uri, &anns)).await;
    assert_eq!(none.status, StatusCode::NO_CONTENT);

    let put = send(
        &f.app,
        device(
            "PUT",
            &uri,
            &anns,
            json!({"fraction": 0.25, "position": "/body/DocFragment[2]/body/p[4]/text().0", "cfi": "epubcfi(/6/4!/4/8/1:0)"}),
        ),
    )
    .await;
    assert_eq!(put.status, StatusCode::OK, "{:?}", put.json());
    let stamp = put.json()["updated"].as_str().unwrap().to_string();
    let put = send(
        &f.app,
        device(
            "PUT",
            &uri,
            &mias,
            json!({"fraction": 0.75, "position": "/body/DocFragment[5]"}),
        ),
    )
    .await;
    assert_eq!(put.status, StatusCode::OK);

    let got = send(&f.app, bearer("GET", &uri, &anns)).await;
    assert_eq!(got.header(header::CACHE_CONTROL), "no-store");
    assert_eq!(
        got.json(),
        json!({"fraction": 0.25, "updated": stamp, "position": "/body/DocFragment[2]/body/p[4]/text().0"})
    );
    let got = send(&f.app, bearer("GET", &uri, &mias)).await.json();
    assert_eq!(got["fraction"], 0.75);
    assert_eq!(got["position"], "/body/DocFragment[5]");

    let state = async |cookie: &String| {
        rpc(&f.app, cookie, "reading_state", json!({"id": book}))
            .await
            .json()
    };
    let web = state(&ann).await;
    assert_eq!(web["format"], "EPUB");
    assert_eq!(web["position"], "epubcfi(/6/4!/4/8/1:0)");
    assert_eq!(web["progress"], 0.25);
    let web = state(&mia).await;
    assert_eq!(web["format"], "KOREADER");
    assert_eq!(web["progress"], 0.75);
    let all = rpc(&f.app, &ann, "reading_progress", json!({}))
        .await
        .json();
    assert_eq!(all[book.to_string()], 0.25);

    let set = rpc(
        &f.app,
        &ann,
        "set_reading_state",
        json!({"state": {"bookId": book, "format": "EPUB", "position": "epubcfi(/6/8!/4)", "progress": 0.5, "updated": "2999-01-01T00:00:00.000Z"}}),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK);
    assert_eq!(
        send(&f.app, bearer("GET", &uri, &anns)).await.json(),
        json!({"fraction": 0.5, "updated": "2999-01-01T00:00:00.000Z"})
    );
    assert_eq!(
        send(&f.app, bearer("GET", &uri, &mias)).await.json()["fraction"],
        0.75
    );

    let missing = "/api/device/books/999/progress";
    assert_eq!(
        send(&f.app, bearer("GET", missing, &anns)).await.status,
        StatusCode::NOT_FOUND
    );
    let put = send(
        &f.app,
        device("PUT", missing, &anns, json!({"fraction": 0.1})),
    )
    .await;
    assert_eq!(put.status, StatusCode::NOT_FOUND);
    let bad = send(&f.app, device("PUT", &uri, &anns, json!({"fraction": "x"}))).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let cookie = send(&f.app, api("PUT", &uri, &ann, json!({"fraction": 0.9}))).await;
    assert_eq!(cookie.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn what_was_read_last_wins_over_what_was_sent_last() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let (_, kindle) = link_device(&f, &ann, "Kindle", "koreader").await;
    let (_, kobo) = link_device(&f, &ann, "Kobo", "koreader").await;
    let uri = format!("/api/device/books/{book}/progress");
    let put = async |token: &str, body: Value| {
        let put = send(&f.app, device("PUT", &uri, token, body)).await;
        assert_eq!(put.status, StatusCode::OK, "{:?}", put.json());
        put.json()["updated"].as_str().unwrap().to_string()
    };
    let current = async || {
        let web = rpc(&f.app, &ann, "reading_state", json!({"id": book})).await.json();
        let all = rpc(&f.app, &ann, "reading_progress", json!({})).await.json();
        let there = send(&f.app, bearer("GET", &uri, &kindle)).await.json();
        assert_eq!(all[book.to_string()], web["progress"]);
        let recent = rpc(&f.app, &ann, "reading_recent", json!({})).await.json();
        assert_eq!(recent, json!([{"id": book, "progress": web["progress"], "updated": web["updated"]}]));
        assert_eq!(there["fraction"], web["progress"]);
        assert_eq!(there["updated"], web["updated"]);
        (web["position"].clone(), there["position"].clone())
    };

    put(&kindle, json!({"fraction": 0.2, "position": "/a", "at": 1_000, "now": 9_000})).await;
    assert_eq!(current().await, (json!("/a"), json!("/a")));
    let set = rpc(
        &f.app,
        &ann,
        "set_reading_state",
        json!({"state": {"bookId": book, "format": "EPUB", "position": "epubcfi(/6/8!/4)", "progress": 0.6, "updated": ""}}),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK);
    let late = json!({"fraction": 0.4, "position": "/b", "cfi": "epubcfi(/6/6!/4)", "at": 5_000, "now": 9_100});
    put(&kindle, late).await;
    assert_eq!(current().await, (json!("epubcfi(/6/8!/4)"), Value::Null));

    let read = put(&kobo, json!({"fraction": 0.7, "position": "/c", "at": 100, "now": 101})).await;
    assert_eq!(current().await, (json!("epubcfi(/6/8!/4)"), Value::Null));
    tokio::time::sleep(Duration::from_millis(5)).await;
    let again = put(&kobo, json!({"fraction": 0.7, "position": "/c", "at": 101, "now": 101})).await;
    assert!(again > read);
    assert_eq!(current().await, (json!("/c"), json!("/c")));

    tokio::time::sleep(Duration::from_millis(5)).await;
    put(&kindle, json!({"fraction": 0.45, "position": "/d"})).await;
    assert_eq!(current().await, (json!("/d"), json!("/d")));
}

#[tokio::test]
async fn a_place_in_a_book_is_the_same_on_a_device_and_in_the_browser() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let (_, kindle) = link_device(&f, &ann, "Kindle", "koreader").await;
    let uri = format!("/api/device/books/{book}/progress");
    let sent = async |body: Value| {
        tokio::time::sleep(Duration::from_millis(5)).await;
        let put = send(&f.app, device("PUT", &uri, &kindle, body)).await;
        assert_eq!(put.status, StatusCode::OK, "{:?}", put.json());
        let state = rpc(&f.app, &ann, "reading_state", json!({"id": book}))
            .await
            .json();
        (state["format"].clone(), state["position"].clone())
    };

    let at = |place: &str| format!("/body/DocFragment[1]/body/{place}");
    let word = (json!("EPUB"), json!("epubcfi(/6/2!/4/4/1:2)"));
    let place = json!({"fraction": 0.5, "position": at("p/text().2"), "text": "rakis."});
    assert_eq!(sent(place).await, word);
    assert_eq!(
        sent(json!({"fraction": 0.5, "position": at("p[1]/text()[1].2")})).await,
        word
    );
    let there = send(&f.app, bearer("GET", &uri, &kindle)).await.json();
    assert_eq!(there["position"], at("p[1]/text()[1].2"));
    assert_eq!(there["text"], "rakis.");

    for place in [
        json!({"fraction": 0.5, "position": at("p/text().2"), "text": "Caladan"}),
        json!({"fraction": 0.5, "position": at("p[8]/text().2")}),
        json!({"fraction": 0.5, "position": "12"}),
    ] {
        let raw = (json!("KOREADER"), place["position"].clone());
        assert_eq!(sent(place).await, raw);
    }

    tokio::time::sleep(Duration::from_millis(5)).await;
    let set = async |cfi: &str| {
        let state = json!({"bookId": book, "format": "EPUB", "position": cfi, "progress": 0.6, "updated": ""});
        let set = rpc(&f.app, &ann, "set_reading_state", json!({"state": state})).await;
        assert_eq!(set.status, StatusCode::OK);
        let there = send(&f.app, bearer("GET", &uri, &kindle)).await.json();
        (there["position"].clone(), there["text"].clone())
    };
    let found = set("epubcfi(/6/2!/4,/2/1:1,/4/1:3)").await;
    assert_eq!(found, (json!(at("h1[1]/text()[1].1")), json!("ne")));
    let lost = set("epubcfi(/6/20!/4/2/1:0)").await;
    assert_eq!(lost, (Value::Null, Value::Null));
}

#[tokio::test]
async fn readers_sync_what_they_did_while_offline() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let (_, kindle) = link_device(&f, &ann, "Kindle", "koreader").await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let sync = async |device: &str, more: Value| {
        let mut body = json!({"device": {"id": device, "name": format!("Ann's {device}")}, "sentAt": now});
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let reply = rpc(&f.app, &ann, "sync", body).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };

    let locator = json!({
        "href": "c1.xhtml", "locations": {"progression": 0.3}, "text": {"highlight": "rakis."},
    });
    let sent = json!({
        "positions": [
            {"book": book, "format": "epub", "at": now - 60_000, "fraction": 0.4, "locator": locator},
            {"book": 999, "format": "EPUB", "at": now, "fraction": 0.4},
            {"book": book, "format": "PDF", "at": now, "fraction": 0.4, "page": 3},
        ],
        "spans": [
            {"id": "s1", "book": book, "start": now - 120_000, "seconds": 60, "from": 0.0, "to": 0.4},
            {"id": "s2", "book": book, "start": now, "seconds": 0, "from": 0.0, "to": 0.4},
        ],
        "annotations": [
            {"id": "a1", "book": book, "updated": now - 50_000, "locator": locator, "text": "rakis."},
            {"id": "a2", "book": book, "updated": now - 50_000, "text": "nowhere"},
        ],
        "statuses": [{"book": book, "status": "reading", "at": now - 70_000}],
    });
    let phone = sync("phone", sent.clone()).await;
    for kind in ["positions", "annotations", "statuses"] {
        assert_eq!(phone[kind], json!([]), "{kind}");
    }
    let refused = phone["refused"].as_array().unwrap();
    let kinds: Vec<_> = refused.iter().map(|r| r["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["position", "position", "span", "annotation"]);
    sync("phone", sent).await;
    let stats = rpc(&f.app, &ann, "reading_stats", json!({"offset": 0})).await;
    let stats = stats.json();
    assert_eq!(stats["progress"]["year"]["seconds"], 60);
    let on = &stats["devices"];
    assert_eq!(on.as_array().unwrap().len(), 1);
    assert_eq!(on[0]["device"], "Ann's phone");
    assert_eq!((&on[0]["seconds"], &on[0]["recent"]), (&json!(60), &json!(60)));

    let tablet = sync("tablet", json!({})).await;
    let there = &tablet["positions"][0];
    assert_eq!(there["device"], "Ann's phone");
    assert_eq!(there["format"], "EPUB");
    assert_eq!(there["fraction"], 0.4);
    assert_eq!(there["cfi"], "epubcfi(/6/2!/4/4/1:2)");
    assert_eq!(there["locator"]["href"], "c1.xhtml");
    assert_eq!(there["locator"]["text"], json!({"before": "One Ar", "highlight": "rakis."}));
    assert!((now - 60_000 - there["at"].as_i64().unwrap()).abs() < 30_000);
    let note = &tablet["annotations"][0];
    assert_eq!(note["cfi"], "epubcfi(/6/2!,/4/4/1:2,/4/4/1:8)");
    assert_eq!(note["locator"]["text"]["highlight"], "rakis.");
    assert_eq!(tablet["statuses"][0]["status"], "reading");
    assert_eq!((&tablet["more"], &tablet["refused"]), (&json!(false), &json!([])));
    let read = json!([{"book": book, "pages": 1, "seconds": 60, "fraction": 1.0}]);
    assert_eq!(tablet["books"], read);
    assert_eq!(sync("phone", json!({"books": [book, 999]})).await["books"], read);

    let cursor = tablet["cursor"].clone();
    let later = sync("tablet", json!({"cursor": cursor})).await;
    assert_eq!(later["positions"], json!([]));
    assert_eq!(later["annotations"], json!([]));

    let uri = format!("/api/device/books/{book}/progress");
    let place = json!({
        "fraction": 0.7, "position": "/body/DocFragment[1]/body/p/text().2", "text": "rakis.",
    });
    let put = send(&f.app, device("PUT", &uri, &kindle, place)).await;
    assert_eq!(put.status, StatusCode::OK);
    let gone = json!({"annotations": [{"id": "a1", "book": book, "updated": now, "deleted": true}]});
    sync("phone", gone).await;
    let news = sync("tablet", json!({"cursor": cursor})).await;
    assert_eq!(news["positions"][0]["device"], "Kindle");
    assert_eq!(news["positions"][0]["cfi"], "epubcfi(/6/2!/4/4/1:2)");
    assert_eq!(news["annotations"][0]["id"], "a1");
    assert_eq!(news["annotations"][0]["deleted"], true);

    let all = rpc(&f.app, &ann, "reading_position", json!({"id": book})).await.json();
    let devices: Vec<_> = all.as_array().unwrap().iter().map(|p| p["device"].as_str().unwrap()).collect();
    assert_eq!(devices, ["Kindle", "Ann's phone"]);

    for wrong in [
        json!({"device": {"id": "no spaces", "name": "x"}, "sentAt": now}),
        json!({"device": {"id": "x", "name": "x"}, "sentAt": now, "cursor": "yesterday"}),
        json!({"device": {"id": "x", "name": "x"}}),
    ] {
        let reply = rpc(&f.app, &ann, "sync", wrong).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    }
    let mia = member(&f, "mia").await;
    let hers = json!({"device": {"id": "phone", "name": "Mia's"}, "sentAt": now});
    let hers = rpc(&f.app, &mia, "sync", hers).await.json();
    assert_eq!((&hers["positions"], &hers["annotations"]), (&json!([]), &json!([])));
}

#[tokio::test]
async fn highlights_of_all_books_come_in_one_list() {
    let f = fixture(password, 1 << 20);
    let dune = add_book(&f, "Dune.epub").await;
    let other = add_file(&f, "Inline.fb2", fb2()).await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let save = async |cookie: &str, id: &str, book: i64, more: Value| {
        let mut mark = json!({
            "id": id, "bookId": book, "kind": "highlight", "position": "epubcfi(/6/2)", "text": id,
            "created": "2020-01-01T00:00:00Z", "updated": "2020-01-01T00:00:00Z",
        });
        mark.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let reply = rpc(&f.app, cookie, "save_annotation", json!({"annotation": mark})).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    };
    let list = async |cookie: &str| {
        let reply = rpc(&f.app, cookie, "highlights", json!({"offset": 60})).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };
    assert_eq!(list(&ann).await, json!({"today": null, "books": []}));

    save(&ann, "second", dune, json!({"created": "2021-01-01T00:00:00Z"})).await;
    save(&ann, "first", dune, json!({"note": "worms"})).await;
    save(&ann, "third", other, json!({"created": "2022-01-01T00:00:00Z"})).await;
    save(&ann, "bare", dune, json!({"kind": "bookmark"})).await;
    save(&ann, "noted", dune, json!({"kind": "bookmark", "note": "here"})).await;
    save(&mia, "hers", dune, json!({})).await;

    let mine = list(&ann).await;
    let ids = |book: &Value| -> Vec<String> {
        let marks = book["marks"].as_array().unwrap();
        marks.iter().map(|m| m["id"].as_str().unwrap().into()).collect()
    };
    assert_eq!(mine["books"][0]["book"]["id"], other);
    assert_eq!(ids(&mine["books"][0]), ["third"]);
    assert_eq!(mine["books"][1]["book"]["id"], dune);
    assert_eq!(ids(&mine["books"][1]), ["first", "noted", "second"]);
    assert!(["first", "second", "third"].contains(&mine["today"].as_str().unwrap()));
    assert_eq!(list(&mia).await["today"], "hers");

    let gone = rpc(&f.app, &ann, "delete_books", json!({"ids": [dune]})).await;
    assert_eq!(gone.status, StatusCode::OK, "{:?}", gone.json());
    let mine = list(&ann).await;
    assert_eq!(mine["books"].as_array().unwrap().len(), 1);
    assert_eq!(mine["today"], "third");
}

#[tokio::test]
async fn words_looked_up_on_one_device_can_be_practised_on_another() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let (_, kindle) = link_device(&f, &ann, "Kindle", "koreader").await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let sync = async |device: &str, cursor: &Value, words: Value| {
        let body = json!({"device": {"id": device, "name": device}, "sentAt": now, "cursor": cursor, "words": words});
        let reply = rpc(&f.app, &ann, "sync", body).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };
    let day = 86_400_000;
    let looked = json!([
        {"book": book, "word": " melange ", "before": "The spice ", "after": " extends life", "at": now / 1000 - 600},
        {"book": 999, "word": "unknown", "at": now / 1000},
        {"book": book, "word": "  ", "at": now / 1000},
        {"book": book, "word": "x".repeat(101), "at": now / 1000},
    ]);
    let answer = send(&f.app, device("POST", "/api/device/reading", &kindle, json!({"words": looked}))).await;
    assert_eq!(answer.json()["words"], 1);

    let phone = sync("phone", &Value::Null, json!([])).await;
    let word = &phone["words"][0];
    assert_eq!((&word["word"], &word["book"], &word["streak"]), (&json!("melange"), &json!(book), &json!(0)));
    assert_eq!((&word["before"], &word["after"]), (&json!("The spice "), &json!(" extends life")));
    assert_eq!(word["due"], word["looked"]);

    let known = json!([
        {"word": "Melange", "book": 999, "looked": now - 600_000, "streak": 1, "due": now + day, "updated": now},
        {"word": "", "updated": now},
    ]);
    let answer = sync("phone", &phone["cursor"], known).await;
    assert_eq!(answer["words"], json!([]));
    assert_eq!(answer["refused"][0]["kind"], "word");
    let tablet = sync("tablet", &Value::Null, json!([])).await;
    let word = &tablet["words"][0];
    assert_eq!((&word["word"], &word["book"], &word["streak"]), (&json!("Melange"), &Value::Null, &json!(1)));
    let wait = word["due"].as_i64().unwrap() - word["updated"].as_i64().unwrap();
    assert_eq!(wait, day);

    sync("tablet", &tablet["cursor"], json!([{"word": "melange", "updated": now + 1000, "deleted": true}])).await;
    let phone = sync("phone", &answer["cursor"], json!([])).await;
    assert_eq!(phone["words"][0]["deleted"], true);
}

#[tokio::test]
async fn settings_are_shared_by_every_phone_of_an_account() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let now = 1_798_000_000_000i64;
    let sync = async |cookie: &str, device: &str, settings: Value| {
        let body = json!({"device": {"id": device, "name": device}, "sentAt": now, "settings": settings});
        let reply = rpc(&f.app, cookie, "sync", body).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };
    let phone = json!([
        {"name": "reader.size", "value": 1.2, "at": now - 5_000},
        {"name": "reader.night", "value": {"from": 1320, "to": 420}, "at": now},
        {"name": "reader font", "value": "Sans", "at": now},
        {"name": "reader.font", "value": "x".repeat(999), "at": now},
    ]);
    let answer = sync(&ann, "phone", phone).await;
    let refused = answer["refused"].as_array().unwrap();
    let refused: Vec<_> = refused.iter().map(|r| (&r["kind"], &r["id"])).collect();
    let kind = json!("setting");
    assert_eq!(refused, [(&kind, &json!("reader font")), (&kind, &json!("reader.font"))]);

    let tablet = json!([
        {"name": "reader.size", "value": 0.9, "at": now - 60_000},
        {"name": "reader.slide", "value": false, "at": now - 60_000},
    ]);
    let answer = sync(&ann, "tablet", tablet).await;
    let all = json!([
        {"name": "reader.night", "value": {"from": 1320, "to": 420}},
        {"name": "reader.size", "value": 1.2},
        {"name": "reader.slide", "value": false},
    ]);
    assert_eq!(answer["settings"], all);
    let mia = member(&f, "mia").await;
    assert_eq!(sync(&mia, "phone", json!([])).await["settings"], json!([]));
}

#[tokio::test]
async fn listening_counts_in_the_statistics_and_bookmarks_reach_every_player() {
    use audio_gen::M4b;
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let dune = M4b::new(60_000)
        .text(b"\xa9nam", "Dune")
        .text(b"\xa9ART", "Frank Herbert")
        .build();
    shelve(&f, &ann, &[("Frank Herbert/Dune.m4b", dune)]).await;
    let query = json!({"query": {"scope": "all"}});
    let id = rpc(&f.app, &ann, "list_books", query).await.json()[0]["audiobookId"]
        .as_i64()
        .unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let sync = async |device: &str, more: Value| {
        let mut body =
            json!({"device": {"id": device, "name": device}, "sentAt": now, "audio": true});
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let reply = rpc(&f.app, &ann, "sync", body).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };
    let stats = async || {
        let noon = 720 - now / 60_000 % 1440;
        rpc(&f.app, &ann, "reading_stats", json!({"offset": noon}))
            .await
            .json()
    };

    let goals = json!({"goals": {"secondsDay": 1200, "daysWeek": 1}});
    rpc(&f.app, &ann, "set_reading_goals", goals).await;
    let day = 86_400_000;
    let heard = |session: &str, at: i64, seconds: i64| json!({"id": session, "audiobook": id, "start": at, "at": at, "seconds": seconds, "position": 1, "fraction": 0.1});
    let sessions = json!([
        heard("a", now - day, 1000),
        heard("b", now, 900),
        heard("c", now, 400),
        heard("d", now - 3 * day, 0)
    ]);
    let first = sync("phone", json!({"listened": sessions})).await;
    assert_eq!(first["refused"], json!([]));
    let mine = stats().await;
    assert_eq!(
        (&mine["seconds"], &mine["listened"], &mine["streak"]),
        (&json!(0), &json!(2300), &json!(2))
    );
    let days = mine["days"].as_array().unwrap();
    let days: Vec<_> = days.iter().map(|d| (&d["listened"], &d["met"])).collect();
    assert_eq!(
        days,
        [(&json!(1000), &json!(false)), (&json!(1300), &json!(true))]
    );
    assert_eq!(mine["progress"]["today"]["seconds"], 1300);
    assert_eq!(mine["progress"]["today"]["pages"], 0);
    assert_eq!(
        mine["audiobooks"],
        json!([{"audiobookId": id, "title": "Dune", "listened": 2300}])
    );

    let mark = |key: &str, more: Value| {
        let mut mark = json!({"id": key, "book": -id, "kind": "bookmark", "updated": now});
        mark.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        mark
    };
    let marks = json!([
        mark("m1", json!({"position": 12_500, "chapter": "Arrakis"})),
        mark("m2", json!({"position": 30_001, "text": "Spice"})),
        mark("m3", json!({"position": -1})),
        mark("m4", json!({})),
    ]);
    let sent = sync("phone", json!({"annotations": marks})).await;
    let refused: Vec<_> = sent["refused"].as_array().unwrap().iter().collect();
    assert_eq!(refused.len(), 2, "{refused:?}");
    let token = player(&f, ADMIN).await["user"]["token"]
        .as_str()
        .unwrap()
        .to_string();
    let call = async |method: &str, uri: &str, body: Value| {
        send(&f.app, plain(method, uri, &token, body)).await
    };
    let shown = call("GET", "/api/me/bookmarks", json!(null)).await.json();
    let shown: Vec<_> = shown["bookmarks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["time"].as_f64().unwrap(), b["title"].as_str().unwrap()))
        .collect();
    assert_eq!(shown, [(12.5, "Arrakis"), (30.001, "Spice")]);
    let item =
        call("GET", "/api/me/bookmarks", json!(null)).await.json()["bookmarks"][0]["libraryItemId"]
            .as_str()
            .unwrap()
            .to_string();
    let item = format!("/api/me/item/{item}/bookmark");
    call("PATCH", &item, json!({"time": 12.5, "title": "Sand"})).await;
    call("POST", &item, json!({"time": 40.25, "title": "Worms"})).await;
    let gone = call("DELETE", &format!("{item}/30.001"), json!(null)).await;
    assert_eq!(gone.status, StatusCode::OK);
    let tablet = sync("tablet", json!({})).await;
    let mut there: Vec<_> = tablet["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["deleted"] == false)
        .map(|a| (a["position"].as_i64().unwrap(), a["text"].as_str().unwrap()))
        .collect();
    there.sort();
    assert_eq!(there, [(12_500, "Sand"), (40_250, "Worms")]);
    assert!(
        tablet["annotations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == "m2" && a["deleted"] == true)
    );
}

#[tokio::test]
async fn an_audiobook_goes_on_where_another_device_stopped() {
    use audio_gen::M4b;
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let dune = M4b::new(60_000).text(b"\xa9nam", "Dune").text(b"\xa9ART", "Frank Herbert").build();
    shelve(&f, &ann, &[("Frank Herbert/Dune.m4b", dune)]).await;
    let all = rpc(&f.app, &ann, "list_books", json!({"query": {"scope": "all"}})).await.json();
    let id = all[0]["audiobookId"].as_i64().unwrap();
    assert_eq!(all[0]["id"], -id);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let sync = async |device: &str, more: Value| {
        let mut body = json!({"device": {"id": device, "name": device}, "sentAt": now, "audio": true});
        body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let reply = rpc(&f.app, &ann, "sync", body).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };
    let heard = |session: &str, at: i64, seconds: i64, position: i64| {
        json!({
            "id": session, "audiobook": id, "start": now - 90_000, "at": at,
            "seconds": seconds, "position": position, "fraction": position as f64 / 60_000.0,
        })
    };

    let reading = json!([{"book": -id, "status": "reading", "at": now - 50_000}]);
    let first = sync("phone", json!({"listened": [heard("l1", now - 60_000, 10, 10_000)], "statuses": reading})).await;
    assert_eq!((&first["listened"], &first["refused"]), (&json!([]), &json!([])));
    sync("phone", json!({"listened": [heard("l1", now - 40_000, 25, 25_000)]})).await;
    let web = rpc(&f.app, &ann, "reading_state", json!({"id": -id})).await.json();
    assert_eq!((&web["position"], &web["format"]), (&json!("25000"), &json!("AUDIO")));

    let tablet = sync("tablet", json!({})).await;
    let there = &tablet["listened"][0];
    assert_eq!((&there["audiobook"], &there["position"]), (&json!(id), &json!(25_000)));
    assert_eq!(tablet["statuses"][0]["book"], -id);
    assert_eq!(tablet["positions"], json!([]));
    let old = sync("tablet", json!({"cursor": tablet["cursor"], "listened": [heard("l2", now - 80_000, 5, 5_000)]})).await;
    assert_eq!(old["listened"], json!([]));
    let web = rpc(&f.app, &ann, "reading_state", json!({"id": -id})).await.json();
    assert_eq!(web["position"], "25000");

    let quiet = sync("reader", json!({"audio": false})).await;
    assert_eq!((&quiet["listened"], &quiet["statuses"]), (&json!([]), &json!([])));

    let mut wrong = heard("l3", now, 5, 5_000);
    wrong["audiobook"] = json!(id + 1);
    let mut late = heard("l4", now, 5, 5_000);
    late["fraction"] = json!(1.5);
    let refused = sync("phone", json!({"listened": [wrong, late, heard("no spaces", now, 5, 5_000)]})).await;
    assert_eq!(refused["refused"].as_array().unwrap().len(), 3);

    let token = player(&f, ADMIN).await["user"]["token"].as_str().unwrap().to_string();
    let sessions = send(&f.app, plain("GET", "/api/me/listening-sessions", &token, json!(null))).await.json();
    let mut times: Vec<_> =
        sessions["sessions"].as_array().unwrap().iter().map(|s| s["timeListening"].as_f64().unwrap()).collect();
    times.sort_by(f64::total_cmp);
    assert_eq!(times, [5.0, 25.0]);
}

#[tokio::test]
async fn highlights_go_both_ways_between_a_device_and_the_reader() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let (id, kindle) = link_device(&f, &ann, "Kindle", "koreader").await;
    let (_, other) = link_device(&f, &ann, "Other", "koreader").await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let near = |time: &Value, at: i64| (time.as_i64().unwrap() - at).abs() < 30;
    let uri = format!("/api/device/books/{book}/annotations");
    let tell = async |token: &str, body: Value| {
        let reply = send(&f.app, device("POST", &uri, token, body)).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()["saved"].as_i64().unwrap()
    };
    let ask = async |token: &str, cursor: i64, now: i64| {
        let mut books = serde_json::Map::new();
        books.insert(book.to_string(), cursor.into());
        let body = json!({"now": now, "books": books});
        let reply = send(&f.app, device("POST", "/api/device/notes", token, body)).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        let mut reply = reply.json();
        let notes = reply["notes"].take().as_array().unwrap().clone();
        (reply["cursor"].as_i64().unwrap(), notes)
    };
    let list = async || rpc(&f.app, &ann, "annotations", json!({"id": book})).await.json();
    let web = async |more: Value| {
        let mut note = json!({"book": book, "updated": now * 1000});
        note.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let body = json!({
            "device": {"id": "web", "name": "Browser"}, "sentAt": now * 1000, "annotations": [note],
        });
        let reply = rpc(&f.app, &ann, "sync", body).await.json();
        assert_eq!(reply["refused"], json!([]));
    };

    let highlight = |text: &str, at: i64| {
        json!({"now": now, "annotations": [{
            "datetime": "2026-12-14 10:11:12",
            "created": now - 900,
            "updated": at,
            "position": "/body/DocFragment[1]/body/p/text().2",
            "text": text,
        }]})
    };
    assert_eq!(tell(&kindle, highlight("rakis.", now - 900)).await, 1);
    let mine = list().await[0].clone();
    assert_eq!(mine["position"], "epubcfi(/6/2!,/4/4/1:2,/4/4/1:8)");
    let own = mine["id"].as_str().unwrap().to_string();
    let key = own.strip_prefix(&format!("ko{id}-")).unwrap().to_string();

    let (cursor, notes) = ask(&other, 0, now).await;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["id"], own);
    assert_eq!(notes[0]["text"], "rakis.");
    assert_eq!(notes[0]["color"], "yellow");
    assert_eq!(
        notes[0]["pos0"],
        "/body/DocFragment[1]/body/p[1]/text()[1].2"
    );
    assert_eq!(
        notes[0]["pos1"],
        "/body/DocFragment[1]/body/p[1]/text()[1].8"
    );
    assert!(near(&notes[0]["created"], now - 900));
    assert!(near(&notes[0]["updated"], now - 900));
    assert!(notes[0].get("note").is_none());
    assert!(ask(&other, cursor, now).await.1.is_empty());
    let (_, slow) = ask(&other, 0, now - 7200).await;
    assert!(near(&slow[0]["updated"], now - 8100));

    let mut edited = json!({"id": own, "text": "rakis.", "color": "pink", "note": "a planet"});
    edited["cfi"] = mine["position"].clone();
    edited["updated"] = ((now - 600) * 1000).into();
    web(edited).await;
    let (cursor, notes) = ask(&kindle, cursor, now).await;
    assert_eq!(notes[0]["note"], "a planet");
    assert_eq!(notes[0]["color"], "pink");
    assert!(near(&notes[0]["updated"], now - 600));
    let mut stale = highlight("rakis.", now - 700);
    assert_eq!(tell(&kindle, stale.clone()).await, 0);
    stale["annotations"][0]["id"] = json!(own);
    stale["annotations"][0]["updated"] = json!(now - 500);
    assert_eq!(tell(&other, stale).await, 1);
    let all = list().await;
    assert_eq!(all.as_array().unwrap().len(), 1);
    assert_eq!((&all[0]["note"], &all[0]["color"]), (&Value::Null, &json!("yellow")));

    let gone = |key: &str, at: i64| json!({"now": now, "annotations": [], "deleted": [{"id": key, "at": at}]});
    let key = format!("ko-{key}");
    tell(&other, gone(&key, now)).await;
    tell(&kindle, gone(&key, now - 550)).await;
    assert_eq!(list().await.as_array().unwrap().len(), 1);
    tell(&kindle, gone(&key, now - 400)).await;
    assert_eq!(list().await, json!([]));
    let (_, notes) = ask(&other, cursor, now).await;
    assert!(near(&notes[0]["updated"], now - 400));
    let deleted =
        json!([{"id": own, "book": book, "updated": notes[0]["updated"], "deleted": true}]);
    assert_eq!(json!(notes), deleted);
    assert_eq!(tell(&kindle, highlight("rakis.", now - 450)).await, 0);

    let early = json!({"now": now - 86_400, "annotations": [{
        "datetime": "2026-12-13 09:00:00", "created": now - 86_500, "position": "12", "text": "nowhere",
    }]});
    assert_eq!(tell(&kindle, early).await, 1);
    let (_, notes) = ask(&other, 0, now).await;
    let late = notes.last().unwrap();
    assert!(near(&late["updated"], now - 100));
    assert_eq!((late.get("pos0"), &late["text"]), (None, &json!("nowhere")));

    let wrong = json!({"now": now, "annotations": [{
        "id": "no spaces", "datetime": "", "created": now, "position": "1", "text": "x",
    }]});
    let wrong = send(&f.app, device("POST", &uri, &kindle, wrong)).await;
    assert_eq!(wrong.status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_device_reports_its_books_and_is_told_which_to_remove() {
    let f = fixture(password, 1 << 20);
    let one = add_book(&f, "One.epub").await;
    let two = add_book(&f, "Two.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (ann_id, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (mia_id, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let target = |id: i64| format!("device:{id}");
    let has = async |token: &str, books: Value| {
        let reply = send(
            &f.app,
            device(
                "POST",
                "/api/device/inventory",
                token,
                json!({"books": books}),
            ),
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };
    let status =
        async |cookie: &String| rpc(&f.app, cookie, "kindle_status", json!({})).await.json();

    for (cookie, id, token) in [(&ann, ann_id, &anns), (&mia, mia_id, &mias)] {
        rpc(
            &f.app,
            cookie,
            "kindle_send",
            json!({"ids": [one, two], "target": target(id)}),
        )
        .await;
        for book in [one, two] {
            let done = bearer("POST", &format!("/api/device/books/{book}/done"), token);
            assert_eq!(send(&f.app, done).await.status, StatusCode::NO_CONTENT);
        }
    }
    assert_eq!(
        has(&anns, json!([one as f64, two, 999])).await,
        json!({"remove": [], "removeFinished": false})
    );
    assert_eq!(has(&mias, json!([one])).await["remove"], json!([]));

    let mine = status(&ann).await;
    assert_eq!(mine["devices"][0]["books"], 2);
    assert_eq!(mine["devices"][0]["removeFinished"], false);
    assert!(
        mine["queue"]
            .as_array()
            .unwrap()
            .iter()
            .all(|q| q["onDevice"] == true)
    );
    let hers = status(&mia).await;
    assert_eq!(hers["devices"][0]["books"], 1);
    let on = hers["queue"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|q| q["onDevice"] == true)
        .count();
    assert_eq!(on, 1);

    let ask = async |cookie: &String, id: i64, book: i64| {
        rpc(
            &f.app,
            cookie,
            "kindle_remove_from_device",
            json!({"target": target(id), "bookId": book}),
        )
        .await
    };
    assert_eq!(ask(&mia, ann_id, one).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(ask(&mia, mia_id, two).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(ask(&ann, ann_id, one).await.status, StatusCode::OK);
    let mine = status(&ann).await;
    let row = |status: &Value, book: i64| {
        status["queue"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["bookId"] == book)
            .cloned()
    };
    assert_eq!(row(&mine, one).unwrap()["removing"], true);
    assert_eq!(row(&mine, two).unwrap()["removing"], false);
    assert_eq!(has(&mias, json!([one])).await["remove"], json!([]));
    assert_eq!(has(&anns, json!([one, two])).await["remove"], json!([one]));
    assert_eq!(has(&anns, json!([two])).await["remove"], json!([]));
    let mine = status(&ann).await;
    assert_eq!(row(&mine, one), None);
    assert_eq!(row(&mine, two).unwrap()["onDevice"], true);
    assert_eq!(row(&status(&mia).await, one).unwrap()["onDevice"], true);

    let finished = async |cookie: &String, id: i64| {
        rpc(
            &f.app,
            cookie,
            "kindle_set_remove_finished",
            json!({"target": target(id), "on": true}),
        )
        .await
    };
    assert_eq!(finished(&mia, ann_id).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(finished(&ann, ann_id).await.status, StatusCode::OK);
    assert_eq!(has(&anns, json!([two])).await["removeFinished"], true);
    assert_eq!(has(&mias, json!([one])).await["removeFinished"], false);
    assert_eq!(status(&ann).await["devices"][0]["removeFinished"], true);
    assert_eq!(status(&ann).await["devices"][0]["auto"], false);
}

#[tokio::test]
async fn highlights_from_devices_of_two_users_stay_with_their_owner() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (ann_id, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let uri = format!("/api/device/books/{book}/annotations");
    let highlight = |text: &str, note: Value, updated: i64| {
        json!({"annotations": [{
            "datetime": "2026-12-14 10:11:12",
            "created": 1_797_243_072,
            "updated": updated,
            "position": "/body/DocFragment[2]/body/p[4]/text().0",
            "cfi": "epubcfi(/6/4!/4/8,/1:0,/1:12)",
            "text": text,
            "note": note,
            "chapter": "One",
            "color": "red",
        }, {
            "datetime": "2026-12-14 10:15:00",
            "created": 1_797_243_300,
            "position": "/body/DocFragment[2]/body/p[9]",
        }]})
    };
    let import = async |token: &str, body: Value| {
        let reply = send(&f.app, device("POST", &uri, token, body)).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()["saved"].as_i64().unwrap()
    };
    let list = async |cookie: &String| {
        rpc(&f.app, cookie, "annotations", json!({"id": book}))
            .await
            .json()
    };

    assert_eq!(
        import(&anns, highlight("fear is the", Value::Null, 1_797_243_072)).await,
        1
    );
    assert_eq!(
        import(&anns, highlight("fear is the", Value::Null, 1_797_243_072)).await,
        0
    );
    let mine = list(&ann).await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(
        mine[0]["id"].as_str().unwrap().len(),
        format!("ko{ann_id}-20261214101112-").len() + 16
    );
    assert!(
        mine[0]["id"]
            .as_str()
            .unwrap()
            .starts_with(&format!("ko{ann_id}-20261214101112-"))
    );
    assert_eq!(mine[0]["kind"], "highlight");
    assert_eq!(mine[0]["position"], "epubcfi(/6/4!/4/8,/1:0,/1:12)");
    assert_eq!(mine[0]["text"], "fear is the");
    assert_eq!(mine[0]["color"], "pink");
    assert_eq!(mine[0]["chapter"], "One");
    assert_eq!(mine[0]["created"], "2026-12-14T10:11:12.000Z");
    assert_eq!(list(&mia).await, json!([]));

    assert_eq!(
        import(&mias, highlight("hers", json!("mine"), 1_797_243_072)).await,
        1
    );
    assert_eq!(
        import(
            &anns,
            highlight("fear is the mind", json!("yes"), 1_797_243_100)
        )
        .await,
        1
    );
    let mine = list(&ann).await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(mine[0]["text"], "fear is the mind");
    assert_eq!(mine[0]["note"], "yes");
    let hers = list(&mia).await;
    assert_eq!(hers.as_array().unwrap().len(), 1);
    assert_eq!(hers[0]["text"], "hers");
    assert_ne!(hers[0]["id"], mine[0]["id"]);

    let pdf = json!({"annotations": [{
        "datetime": "2026-12-14 11:00:00",
        "created": 1_797_246_000,
        "position": "12",
        "text": "from a pdf",
    }]});
    assert_eq!(import(&anns, pdf).await, 1);
    assert_eq!(list(&ann).await[1]["position"], "koreader:12");

    let random =
        async |token: &str| send(&f.app, bearer("GET", "/api/device/highlight", token)).await;
    let zoe = member(&f, "zoe").await;
    let (_, zoes) = link_device(&f, &zoe, "Zoe's", "koreader").await;
    assert_eq!(random(&zoes).await.status, StatusCode::NO_CONTENT);
    let hers = random(&mias).await.json();
    assert_eq!(hers["text"], "hers");
    assert_eq!(hers["title"], "Dune: Messiah");
    for _ in 0..8 {
        assert_ne!(random(&anns).await.json()["text"], "hers");
    }

    let missing = device(
        "POST",
        "/api/device/books/999/annotations",
        &anns,
        json!({"annotations": []}),
    );
    assert_eq!(send(&f.app, missing).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn reading_time_from_devices_counts_for_its_own_user_only() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (_, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let noon = now / 86400 * 86400 + 12 * 3600;
    let pages = |from: i64, days_ago: i64, seconds: i64| {
        (0..3)
            .map(|n| {
                json!({"book": book, "start": noon - days_ago * 86400 + n * 100, "duration": seconds, "page": from + n, "pages": 200})
            })
            .collect::<Vec<_>>()
    };
    let add = async |token: &str, sessions: Vec<Value>| {
        let reply = send(
            &f.app,
            device(
                "POST",
                "/api/device/stats",
                token,
                json!({"sessions": sessions}),
            ),
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()["saved"].as_i64().unwrap()
    };
    let stats = async |cookie: &String| {
        let reply = rpc(&f.app, cookie, "reading_stats", json!({"offset": 0})).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };

    let mut sent = pages(1, 1, 60);
    sent.extend(pages(4, 2, 30));
    sent.extend(pages(7, 5, 10));
    sent.push(json!({"book": 999.0, "start": noon as f64, "duration": 60.0, "page": 1.0}));
    sent.push(json!({"book": book, "start": noon, "duration": 0, "page": 1}));
    assert_eq!(add(&anns, sent.clone()).await, 9);
    assert_eq!(add(&anns, sent).await, 0);
    assert_eq!(add(&mias, pages(1, 9, 1000)).await, 3);

    let mine = stats(&ann).await;
    assert_eq!(mine["seconds"], 300);
    assert_eq!(mine["pages"], 9);
    assert_eq!(mine["streak"], 2);
    assert_eq!(mine["longestStreak"], 2);
    assert_eq!(mine["days"].as_array().unwrap().len(), 3);
    assert_eq!(mine["days"][2]["seconds"], 180);
    assert_eq!(mine["books"][0]["title"], "Dune: Messiah");
    assert_eq!(mine["books"][0]["seconds"], 300);
    let hers = stats(&mia).await;
    assert_eq!(hers["seconds"], 3000);
    assert_eq!(hers["streak"], 0);
    assert_eq!(hers["longestStreak"], 1);
}

#[tokio::test]
async fn reading_goals_and_finished_books_sync_per_user() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (_, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let reading = async |token: &str, body: Value| {
        let reply = send(&f.app, device("POST", "/api/device/reading", token, body)).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };
    let stats = async |cookie: &String| {
        let reply = rpc(&f.app, cookie, "reading_stats", json!({"offset": 0})).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()
    };

    let first = reading(
        &anns,
        json!({"initial": true, "goals": {"booksYear": 24, "secondsDay": 60.0, "pagesDay": 5000, "other": 1}}),
    )
    .await;
    assert_eq!(first["goals"]["booksYear"], 24);
    assert_eq!(first["goals"]["secondsDay"], 60);
    assert_eq!(first["goals"]["pagesDay"], 1000);
    assert_eq!(first["goals"]["daysWeek"], 0);

    let kept = reading(&anns, json!({"initial": true, "goals": {"booksYear": 3}})).await;
    assert_eq!(kept["goals"]["booksYear"], 24);
    let changed = reading(&anns, json!({"goals": {"booksYear": 30}})).await;
    assert_eq!(changed["goals"]["booksYear"], 30);
    assert_eq!(changed["goals"]["secondsDay"], 60);

    let set = rpc(
        &f.app,
        &ann,
        "set_reading_goals",
        json!({"goals": {"daysWeek": 5, "pagesDay": 0}}),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "{:?}", set.json());
    assert_eq!(set.json()["daysWeek"], 5);
    assert_eq!(set.json()["booksYear"], 30);
    for wrong in [
        json!({"daysWeek": 8}),
        json!({"daysWeek": 1.5}),
        json!({"daysWeek": "3"}),
        json!({"other": 1}),
    ] {
        let reply = rpc(&f.app, &ann, "set_reading_goals", json!({"goals": wrong})).await;
        assert_ne!(reply.status, StatusCode::OK);
    }
    assert_eq!(reading(&anns, json!({})).await["goals"]["daysWeek"], 5);
    let hers = reading(&mias, json!({})).await;
    assert_eq!(hers["goals"]["booksYear"], 0);
    assert_eq!(hers["goals"]["daysWeek"], 0);

    let done = reading(
        &anns,
        json!({"finished": [
            {"book": book, "date": "2020-03-04"},
            {"book": 999, "date": "2020-03-04"},
            {"book": 0},
        ]}),
    )
    .await;
    assert_eq!(done["finished"], 1);
    let again = reading(&anns, json!({"finished": [{"book": book, "date": "2021-01-01"}]})).await;
    assert_eq!(again["finished"], 0);
    let status = rpc(&f.app, &ann, "book_status", json!({"id": book})).await;
    assert_eq!(status.json()["status"], "read", "{:?}", status.json());

    let sessions = json!({"sessions": [
        {"book": book, "start": now - 30, "duration": 40, "page": 1, "pages": 200},
        {"book": 0, "start": now - 20, "duration": 30, "page": 2},
    ]});
    let sent = send(&f.app, device("POST", "/api/device/stats", &anns, sessions)).await;
    assert_eq!(sent.json()["saved"], 2, "{:?}", sent.json());

    let mine = stats(&ann).await;
    assert_eq!(mine["goals"]["booksYear"], 30);
    assert_eq!(mine["progress"]["today"]["seconds"], 70);
    assert_eq!(mine["progress"]["today"]["pages"], 2);
    assert_eq!(mine["progress"]["week"]["days"], 1);
    assert_eq!(mine["progress"]["month"]["seconds"], 70);
    assert_eq!(mine["progress"]["year"]["seconds"], 70);
    assert_eq!(mine["progress"]["year"]["books"], 0);
    assert_eq!(mine["goalStreak"], 1);
    assert_eq!(mine["days"][0]["met"], true);
    assert_eq!(mine["months"].as_array().unwrap().len(), 12);
    assert_eq!(mine["months"][11]["seconds"], 70);
    assert_eq!(mine["finished"][0]["date"], "2020-03-04");
    assert_eq!(mine["finished"][0]["title"], "Dune: Messiah");
    let years = mine["years"].as_array().unwrap();
    assert_eq!(years.len(), 2);
    assert_eq!(years[1]["year"], 2020);
    assert_eq!(years[1]["books"], 1);
    assert_eq!(mine["books"].as_array().unwrap().len(), 1);

    let other = stats(&mia).await;
    assert_eq!(other["seconds"], 0);
    assert_eq!(other["goalStreak"], 0);
    assert!(other["finished"].as_array().unwrap().is_empty());
    assert_eq!(other["goals"]["booksYear"], 0);
}

#[tokio::test]
async fn ratings_given_on_a_device_reach_its_owner() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (_, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let rate = async |ratings: Value| {
        let body = json!({"ratings": ratings});
        let reply = send(&f.app, device("POST", "/api/device/reading", &anns, body)).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
        reply.json()["rated"].clone()
    };
    let status = async |cookie: &String| {
        rpc(&f.app, cookie, "book_status", json!({"id": book})).await.json()
    };

    let first = json!([
        {"book": book, "rating": 8.0, "initial": true},
        {"book": 999, "rating": 8},
        {"book": 0, "rating": 8},
    ]);
    assert_eq!(rate(first).await, 1);
    assert_eq!(status(&ann).await, json!({"status": null, "rating": 8}));
    assert_eq!(status(&mia).await, json!({"status": null, "rating": null}));

    let set = json!({"id": book, "status": "read", "rating": 9});
    assert_eq!(rpc(&f.app, &ann, "set_book_status", set).await.status, StatusCode::OK);
    assert_eq!(rate(json!([{"book": book, "rating": 4, "initial": true}])).await, 0);
    for wrong in [0.0, -2.0, 11.0, 400.0] {
        assert_eq!(rate(json!([{"book": book, "rating": wrong}])).await, 0);
    }
    assert_eq!(status(&ann).await, json!({"status": "read", "rating": 9}));
    assert_eq!(rate(json!([{"book": book, "rating": 4}])).await, 1);
    assert_eq!(status(&ann).await, json!({"status": "read", "rating": 4}));

    let many = vec![json!({"book": book, "rating": 2}); 2001];
    let body = json!({"ratings": many});
    let refused = send(&f.app, device("POST", "/api/device/reading", &anns, body)).await;
    assert_ne!(refused.status, StatusCode::OK);
    assert_eq!(status(&ann).await["rating"], 4);
}

fn eink(method: &str, uri: &str, cookie: Option<&str>, form: &str) -> Request<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    request.body(Body::from(form.to_string())).unwrap()
}

#[tokio::test]
async fn the_kindle_page_lists_searches_and_sends_without_scripts() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (ann_id, anns) = link_device(&f, &ann, "Ann's", "kindle").await;
    let (_, mias) = link_device(&f, &mia, "Mia's", "kindle").await;
    let html = |reply: &Reply| String::from_utf8(reply.body.clone()).unwrap();

    let anonymous = send(&f.app, eink("GET", "/kindle", None, "")).await;
    assert_eq!(anonymous.status, StatusCode::OK);
    assert_eq!(
        anonymous.header(header::CONTENT_TYPE),
        "text/html; charset=utf-8"
    );
    assert!(
        anonymous
            .header(header::CONTENT_SECURITY_POLICY)
            .starts_with("default-src 'none'")
    );
    let page = html(&anonymous);
    assert!(
        page.contains("name=\"token\"") && !page.contains("Dune"),
        "{page}"
    );
    assert!(!page.contains("<script"));

    let wrong = send(
        &f.app,
        eink("POST", "/kindle/login", None, "token=AAAAA-BBBBB"),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.header(header::SET_COOKIE), "");
    let session = send(&f.app, eink("GET", "/kindle", Some(&ann), "")).await;
    assert!(html(&session).contains("name=\"token\""));

    let sign = async |token: &str| {
        let reply = send(
            &f.app,
            eink(
                "POST",
                "/kindle/login",
                None,
                &format!("token={}", token.to_lowercase()),
            ),
        )
        .await;
        assert_eq!(reply.status, StatusCode::SEE_OTHER);
        assert_eq!(reply.header(header::LOCATION), "/kindle");
        let cookie = reply.header(header::SET_COOKIE).to_string();
        assert!(
            cookie.contains("Path=/kindle; HttpOnly; SameSite=Strict"),
            "{cookie}"
        );
        cookie.split(';').next().unwrap().to_string()
    };
    let (hers, mine) = (sign(&mias).await, sign(&anns).await);
    assert!(!mine.contains('-'));

    let home = send(&f.app, eink("GET", "/kindle", Some(&mine), "")).await;
    let page = html(&home);
    assert!(page.contains("<b>Dune: Messiah</b>"), "{page}");
    assert!(page.contains("Send to this device") && !page.contains("Download"));
    assert!(!page.contains("<script") && !page.contains("onclick"));
    assert!(page.contains("Page 1 of 1"));
    let none = send(&f.app, eink("GET", "/kindle?q=zzzz", Some(&mine), "")).await;
    assert!(html(&none).contains("No books found"));
    let found = send(&f.app, eink("GET", "/kindle?q=dune", Some(&mine), "")).await;
    assert!(html(&found).contains("Dune: Messiah"));

    let sent = send(
        &f.app,
        eink(
            "POST",
            "/kindle/send",
            Some(&mine),
            &format!("id={book}&q=dune&page=1"),
        ),
    )
    .await;
    assert_eq!(sent.status, StatusCode::SEE_OTHER);
    assert_eq!(
        sent.header(header::LOCATION),
        format!("/kindle?q=dune&sent={book}")
    );
    let after = send(
        &f.app,
        eink("GET", sent.header(header::LOCATION), Some(&mine), ""),
    )
    .await;
    let page = html(&after);
    assert!(
        page.contains("will be on this device after its next sync"),
        "{page}"
    );
    assert!(page.contains("Sent to this device") && page.contains("Send again"));
    assert_eq!(pending(&f, &anns).await.len(), 1);
    assert!(pending(&f, &mias).await.is_empty());
    let other = send(&f.app, eink("GET", "/kindle", Some(&hers), "")).await;
    assert!(!html(&other).contains("Sent to this device"));

    let stranger = send(
        &f.app,
        eink("POST", "/kindle/send", None, &format!("id={book}")),
    )
    .await;
    assert_eq!(stranger.status, StatusCode::SEE_OTHER);
    let queue = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(queue["queue"].as_array().unwrap().len(), 1);
    assert_eq!(queue["queue"][0]["target"], format!("device:{ann_id}"));

    let epub = format!("/kindle/books/{book}/book.epub");
    assert_eq!(
        send(&f.app, eink("GET", &epub, Some(&mine), ""))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    let azw3 = format!("/kindle/books/{book}/book.azw3");
    assert_eq!(
        send(&f.app, eink("GET", &azw3, Some(&mine), ""))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(&f.app, eink("GET", &azw3, None, "")).await.status,
        StatusCode::UNAUTHORIZED
    );

    let out = send(&f.app, eink("POST", "/kindle/logout", Some(&mine), "")).await;
    assert!(out.header(header::SET_COOKIE).contains("Max-Age=0"));
}

#[tokio::test]
async fn old_files_on_a_device_are_matched_to_books_with_an_epub() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (ann_id, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let files = json!({"files": [
        {"key": 1, "title": "Dune: Messiah", "authors": "Frank Herbert", "name": "B00ABC.azw3"},
        {"key": 2, "title": "DUNE - Messiah", "authors": "Somebody Else", "name": "x.mobi"},
        {"key": 3, "name": "Dune Messiah - Frank Herbert.mobi"},
        {"key": 4, "name": "Frank Herbert - Dune_ Messiah.azw"},
        {"key": 5, "name": "Dune Messiah.prc"},
        {"key": 6, "title": "Another Book", "name": "another.mobi"},
        {"key": 7.0, "title": "dune messiah", "name": ""},
    ]});
    let reply = send(&f.app, device("POST", "/api/device/match", &anns, files)).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let matches = reply.json()["matches"].as_array().unwrap().clone();
    let keys: Vec<i64> = matches.iter().map(|m| m["key"].as_i64().unwrap()).collect();
    assert_eq!(keys, [1, 3, 4, 5, 7]);
    assert_eq!(matches[0]["id"], book);
    assert_eq!(matches[0]["title"], "Dune: Messiah");
    assert!(
        matches[0]["name"]
            .as_str()
            .unwrap()
            .ends_with(&format!("({book}).epub"))
    );

    let adopted = format!("/api/device/books/{book}/adopted");
    assert_eq!(
        send(&f.app, bearer("POST", &adopted, &anns)).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(pending(&f, &anns).await.is_empty());
    let mine = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(mine["queue"][0]["target"], format!("device:{ann_id}"));
    assert!(mine["queue"][0]["delivered"].is_string());
    let hers = rpc(&f.app, &mia, "kindle_status", json!({})).await.json();
    assert_eq!(hers["queue"], json!([]));
    assert!(pending(&f, &mias).await.is_empty());
    assert_eq!(
        send(
            &f.app,
            bearer("POST", "/api/device/books/999/adopted", &anns)
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    let file = send(
        &f.app,
        bearer("GET", &format!("/api/device/books/{book}/file"), &anns),
    )
    .await;
    assert_eq!(file.header(header::CONTENT_TYPE), "application/epub+zip");
}

#[tokio::test]
async fn a_device_reports_its_state_to_its_own_account() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (_, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    link_device(&f, &mia, "Mia's", "koreader").await;

    let reply = send(
        &f.app,
        device(
            "POST",
            "/api/device/state",
            &anns,
            json!({
                "battery": 87.0, "charging": true, "model": "KindlePaperWhite5",
                "koreader": "v2026.07", "plugin": 2, "free": 25242394624.0,
                "total": 29315391488.0, "wifi": "home\u{7}net", "books": 12,
                "firmware": "5.16.2", "memory": 1048576.0, "available": 524288, "used": 4096,
                "started": 1_700_000_000,
                "unknown": "ignored",
            }),
        ),
    )
    .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);

    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    let state = &status["devices"][0]["state"];
    assert_eq!(state["battery"], 87);
    assert_eq!(state["charging"], true);
    assert_eq!(state["model"], "KindlePaperWhite5");
    assert_eq!(state["free"], 25242394624u64);
    assert_eq!(state["wifi"], "homenet");
    assert_eq!(state["books"], 12);
    assert_eq!(state["firmware"], "5.16.2");
    assert_eq!(state["memory"], 1048576);
    assert_eq!(state["available"], 524288);
    assert_eq!(state["used"], 4096);
    assert_eq!(state["started"], 1_700_000_000_000i64);
    assert!(state.get("unknown").is_none());
    assert!(status["devices"][0]["stateAt"].is_i64());

    let other = rpc(&f.app, &mia, "kindle_status", json!({})).await.json();
    assert!(other["devices"][0]["state"].is_null());

    let odd = send(
        &f.app,
        device(
            "POST",
            "/api/device/state",
            &anns,
            json!({"battery": 250, "model": "x".repeat(300), "free": -1}),
        ),
    )
    .await;
    assert_eq!(odd.status, StatusCode::NO_CONTENT);
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    let state = &status["devices"][0]["state"];
    assert_eq!(state["battery"], 100);
    assert_eq!(state["model"].as_str().unwrap().len(), 64);
    assert!(state["free"].is_null());
}

#[tokio::test]
async fn a_state_saved_by_an_older_server_has_every_field() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (device, _) = link_device(&f, &ann, "Ann's", "koreader").await;
    let saved = json!({"battery": 87, "model": "KindlePaperWhite5"});
    assert!(f.accounts.set_device_state(1, device, &saved, 1).unwrap());

    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    let state = &status["devices"][0]["state"];
    assert_eq!(state["battery"], 87);
    assert_eq!(state["model"], "KindlePaperWhite5");
    assert_eq!(state.get("firmware"), Some(&Value::Null));
    assert_eq!(state.get("started"), Some(&Value::Null));
}

#[tokio::test]
async fn a_kindle_device_becomes_koreader_once_the_plugin_reports() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let (_, token) = link_device(&f, &cookie, "Paperwhite", "kindle").await;
    for (state, kind, plugin) in [
        (json!({"battery": 50}), "kindle", StatusCode::NOT_FOUND),
        (json!({"plugin": 4}), "koreader", StatusCode::OK),
    ] {
        let reply = send(&f.app, device("POST", "/api/device/state", &token, state)).await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT);
        let status = rpc(&f.app, &cookie, "kindle_status", json!({})).await.json();
        assert_eq!(status["devices"][0]["kind"], kind);
        let reply = send(&f.app, bearer("GET", "/api/device/plugin", &token)).await;
        assert_eq!(reply.status, plugin);
    }
}

#[tokio::test]
async fn a_koreader_device_can_fetch_the_current_plugin() {
    use ring::digest::{SHA256, digest};
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let (_, reader) = link_device(&f, &cookie, "Reader", "koreader").await;
    let (_, kindle) = link_device(&f, &cookie, "Kindle", "kindle").await;

    let listed = send(&f.app, bearer("GET", "/api/device/plugin", &reader)).await;
    assert_eq!(listed.status, StatusCode::OK);
    let listed = listed.json();
    assert!(listed["version"].as_u64().unwrap() >= 2);
    assert_eq!(listed["version"], crate::routes::plugin_version());
    let files = listed["files"].as_array().unwrap();
    let names: Vec<&str> = files.iter().map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "_meta.lua",
            "main.lua",
            "shelfmark_files.lua",
            "shelfmark_shelves.lua",
            "shelfmark_browser.lua",
            "shelfmark_log.lua",
            "shelfmark_notes.lua",
            "shelfmark_positions.lua",
            "shelfmark_ratings.lua",
            "shelfmark_words.lua",
            "shelfmark_screens.lua",
            "shelfmark_dictionaries.lua",
            "README.txt"
        ]
    );
    for file in files {
        let name = file["name"].as_str().unwrap();
        let got = send(
            &f.app,
            bearer("GET", &format!("/api/device/plugin/{name}"), &reader),
        )
        .await;
        assert_eq!(got.status, StatusCode::OK);
        let hash: String = digest(&SHA256, &got.body)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(file["sha256"], hash);
    }
    let meta = send(&f.app, bearer("GET", "/api/device/plugin/_meta.lua", &reader)).await;
    assert!(String::from_utf8_lossy(&meta.body).contains("version = "));

    for uri in ["/api/device/plugin/config.lua", "/api/device/plugin/..%2Fmain.lua"] {
        let missing = send(&f.app, bearer("GET", uri, &reader)).await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
    }
    for uri in ["/api/device/plugin", "/api/device/plugin/main.lua"] {
        assert_eq!(
            send(&f.app, bearer("GET", uri, &kindle)).await.status,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        send(&f.app, get("/api/device/plugin", Some(&cookie))).await.status,
        StatusCode::UNAUTHORIZED
    );
}

fn png() -> Vec<u8> {
    let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
    data.extend_from_slice(&[7; 64]);
    data
}

async fn save_profile(f: &Fixture, cookie: &str, name: &str, settings: Value) -> Reply {
    send(
        &f.app,
        api(
            "POST",
            "/api/account/profiles",
            cookie,
            json!({"name": name, "settings": settings}),
        ),
    )
    .await
}

#[tokio::test]
async fn reader_settings_reach_only_the_device_they_are_assigned_to() {
    use ring::digest::{SHA256, digest};
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (anns_id, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (mias_id, mias) = link_device(&f, &mia, "Mia's", "koreader").await;

    let none = send(&f.app, bearer("GET", "/api/device/settings", &anns)).await;
    assert_eq!(none.status, StatusCode::NO_CONTENT);

    let uploaded = send(
        &f.app,
        post("/api/account/wallpapers?name=Lake", Some(&ann), png()),
    )
    .await;
    assert_eq!(uploaded.status, StatusCode::OK, "{:?}", uploaded.json());
    let picture = uploaded.json()["id"].as_i64().unwrap();
    let text = send(
        &f.app,
        post("/api/account/wallpapers?name=Notes", Some(&ann), "just text"),
    )
    .await;
    assert_eq!(text.status, StatusCode::BAD_REQUEST);

    let saved = save_profile(
        &f,
        &ann,
        "Evening",
        json!({
            "sleep": {"show": "wallpaper", "wallpaper": picture, "message": "text", "text": "Back soon"},
            "library": {"flat": true, "sort": "title", "view": "mosaic_image"},
            "reading": {"size": 22.5, "spacing": 110, "night": true},
            "device": {"suspend": 30, "light": 40},
        }),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let profile = saved.json()["id"].as_i64().unwrap();
    let updated = saved.json()["updated"].as_i64().unwrap();

    for wrong in [
        json!({"reading": {"size": 90}}),
        json!({"sleep": {"show": "wallpaper", "wallpaper": picture + 100}}),
        json!({"sleep": {"message": "text"}}),
        json!({"library": {"sort": "shuffled"}}),
        json!({"device": {"language": "../etc"}}),
        json!({"gestures": {"tap": "anything"}}),
        json!({"reading": {"cre_font": "x"}}),
    ] {
        let reply = save_profile(&f, &ann, "Wrong", wrong.clone()).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{wrong}");
    }

    let assign = |cookie: String, device: i64, profile: Value| {
        let app = f.app.clone();
        async move {
            send(
                &app,
                api(
                    "PUT",
                    &format!("/api/account/devices/{device}/profile"),
                    &cookie,
                    json!({"profile": profile}),
                ),
            )
            .await
            .status
        }
    };
    assert_eq!(
        assign(mia.clone(), mias_id, json!(profile)).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        assign(mia.clone(), anns_id, json!(profile)).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        assign(ann.clone(), anns_id, json!(profile)).await,
        StatusCode::NO_CONTENT
    );

    let got = send(
        &f.app,
        bearer("GET", "/api/device/settings?sorts=safe", &anns),
    )
    .await;
    assert_eq!(got.status, StatusCode::OK);
    let got = got.json();
    assert_eq!(got["profile"], profile);
    assert_eq!(got["updated"], updated);
    assert!(got["applied"].is_null());
    assert_eq!(got["settings"]["sleep"]["text"], "Back soon");
    assert_eq!(got["settings"]["library"]["flat"], true);
    assert_eq!(got["settings"]["reading"]["size"], 22.5);
    assert!(got["settings"]["reading"].get("font").is_none());
    assert_eq!(got["wallpapers"].as_array().unwrap().len(), 1);
    assert_eq!(got["wallpapers"][0]["id"], picture);
    assert_eq!(got["wallpapers"][0]["name"], format!("{picture}.png"));
    let sum: String = digest(&SHA256, &png())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(got["wallpapers"][0]["sha256"], sum.as_str());

    let uri = format!("/api/device/wallpapers/{picture}");
    let file = send(&f.app, bearer("GET", &uri, &anns)).await;
    assert_eq!(file.status, StatusCode::OK);
    assert_eq!(file.header(header::CONTENT_TYPE), "image/png");
    assert_eq!(file.body, png());
    let foreign = send(&f.app, bearer("GET", &uri, &mias)).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    let foreign = send(
        &f.app,
        get(&format!("/api/account/wallpapers/{picture}"), Some(&mia)),
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(
        send(&f.app, bearer("GET", "/api/device/settings", &mias))
            .await
            .status,
        StatusCode::NO_CONTENT
    );

    let applied = send(
        &f.app,
        device(
            "POST",
            "/api/device/settings/applied",
            &anns,
            json!({"updated": updated}),
        ),
    )
    .await;
    assert_eq!(applied.status, StatusCode::NO_CONTENT);
    let list = send(&f.app, get("/api/account/profiles", Some(&ann)))
        .await
        .json();
    assert_eq!(list["profiles"][0]["name"], "Evening");
    assert_eq!(list["wallpapers"][0]["name"], "Lake");
    assert_eq!(list["devices"][0]["profile"], profile);
    assert_eq!(list["devices"][0]["applied"], updated);
    let others = send(&f.app, get("/api/account/profiles", Some(&mia)))
        .await
        .json();
    assert_eq!(others["profiles"], json!([]));
    assert_eq!(others["wallpapers"], json!([]));

    let edited = send(
        &f.app,
        api(
            "PUT",
            &format!("/api/account/profiles/{profile}"),
            &mia,
            json!({"name": "Mine now", "settings": {}}),
        ),
    )
    .await;
    assert_eq!(edited.status, StatusCode::NOT_FOUND);
    let edited = send(
        &f.app,
        api(
            "PUT",
            &format!("/api/account/profiles/{profile}"),
            &ann,
            json!({"name": "Evening", "settings": {"sleep": {"show": "wallpapers"}}}),
        ),
    )
    .await;
    assert_eq!(edited.status, StatusCode::OK, "{:?}", edited.json());
    let later = edited.json()["updated"].as_i64().unwrap();
    assert!(later > updated);

    let gone = send(
        &f.app,
        api(
            "DELETE",
            &format!("/api/account/wallpapers/{picture}"),
            &ann,
            json!({}),
        ),
    )
    .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    let got = send(&f.app, bearer("GET", "/api/device/settings", &anns))
        .await
        .json();
    assert!(got["updated"].as_i64().unwrap() > later);
    assert_eq!(got["wallpapers"], json!([]));

    let removed = send(
        &f.app,
        api(
            "DELETE",
            &format!("/api/account/profiles/{profile}"),
            &ann,
            json!({}),
        ),
    )
    .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    assert_eq!(
        send(&f.app, bearer("GET", "/api/device/settings", &anns))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn sorts_that_open_books_only_reach_a_plugin_that_says_it_is_safe() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (id, token) = link_device(&f, &ann, "Libra", "koreader").await;
    let assign = async |name: &str, settings: Value| {
        let saved = save_profile(&f, &ann, name, settings).await;
        assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
        let uri = format!("/api/account/devices/{id}/profile");
        let body = json!({"profile": saved.json()["id"]});
        let assigned = send(&f.app, api("PUT", &uri, &ann, body)).await;
        assert_eq!(assigned.status, StatusCode::NO_CONTENT);
        saved.json()["updated"].as_i64().unwrap()
    };
    let ask = async |query: &str| {
        let uri = format!("/api/device/settings{query}");
        let got = send(&f.app, bearer("GET", &uri, &token)).await;
        assert_eq!(got.status, StatusCode::OK, "{query}");
        got.json()
    };
    let tell = async |updated: i64| {
        let body = json!({"updated": updated});
        let reply = send(
            &f.app,
            device("POST", "/api/device/settings/applied", &token, body),
        )
        .await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT);
        let list = send(&f.app, get("/api/account/profiles", Some(&ann))).await;
        assert_eq!(list.json()["devices"][0]["applied"], updated);
    };
    let state = json!({"plugin": 6});
    let reply = send(&f.app, device("POST", "/api/device/state", &token, state)).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);

    for sort in ["title", "authors", "series"] {
        let updated = assign(sort, json!({"library": {"flat": true, "sort": sort}})).await;
        for query in [
            "",
            "?sorts=",
            "?sorts",
            "?sorts=safely",
            "?sorts=all",
            "?plugin=6",
            "?%&=&sorts=%ff",
        ] {
            let got = ask(query).await;
            let served = json!({"flat": true, "sort": "strcoll"});
            assert_eq!(got["settings"]["library"], served, "{sort} {query}");
            assert_eq!(got["updated"], updated - 1, "{sort} {query}");
        }
        for query in ["?sorts=safe", "?other=1&sorts=safe"] {
            let got = ask(query).await;
            let served = json!({"flat": true, "sort": sort});
            assert_eq!(got["settings"]["library"], served, "{sort} {query}");
            assert_eq!(got["updated"], updated, "{sort} {query}");
        }
    }

    let updated = assign("Upgrade", json!({"library": {"sort": "title"}})).await;
    let old = ask("").await;
    assert!(old["applied"].is_null());
    assert_eq!(old["updated"], updated - 1);
    tell(updated - 1).await;
    let again = ask("").await;
    assert_eq!(again["updated"], updated - 1);
    assert_eq!(again["applied"], updated - 1);
    let new = ask("?sorts=safe").await;
    assert_eq!(new["settings"]["library"]["sort"], "title");
    assert_eq!(new["updated"], updated);
    assert_eq!(new["applied"], updated - 1);
    tell(updated).await;
    assert_eq!(ask("?sorts=safe").await["applied"], updated);

    for (name, settings) in [
        (
            "Name",
            json!({"library": {"flat": true, "sort": "strcoll"}}),
        ),
        ("Natural", json!({"library": {"sort": "natural"}})),
        ("Date", json!({"library": {"sort": "date"}})),
        (
            "Percent",
            json!({"library": {"sort": "percent_unopened_first"}}),
        ),
        ("No sort", json!({"library": {"flat": true}})),
        ("No library", json!({"reading": {"size": 20.0}})),
    ] {
        let updated = assign(name, settings.clone()).await;
        for query in ["", "?sorts=safe"] {
            let got = ask(query).await;
            assert_eq!(got["settings"], settings, "{name} {query}");
            assert_eq!(got["updated"], updated, "{name} {query}");
        }
    }
}

fn mcp(token: &str, body: Value) -> Request<Body> {
    Request::post("/mcp")
        .header(header::HOST, "shelf.example")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-06-18")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn access_token(f: &Fixture, cookie: &str, scopes: &[&str]) -> (i64, String) {
    let reply = send(
        &f.app,
        api(
            "POST",
            "/api/account/tokens",
            cookie,
            json!({"name": "Assistant", "scopes": scopes}),
        ),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    let made = reply.json();
    (
        made["id"].as_i64().unwrap(),
        made["token"].as_str().unwrap().to_string(),
    )
}

async fn tool(f: &Fixture, token: &str, name: &str, arguments: Value) -> (bool, String) {
    let reply = send(
        &f.app,
        mcp(
            token,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                   "params": {"name": name, "arguments": arguments}}),
        ),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    let result = reply.json()["result"].clone();
    (
        result["isError"] == true,
        result["content"][0]["text"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn an_access_token_opens_mcp_within_its_permissions_and_nothing_else() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, mias_device) = link_device(&f, &mia, "Mia's", "koreader").await;
    let (id, token) = access_token(&f, &mia, &["read", "edit", "delete"]).await;
    let (_, anns) = access_token(&f, &ann, &["read", "admin"]).await;

    let refused = send(
        &f.app,
        api(
            "POST",
            "/api/account/tokens",
            &mia,
            json!({"name": "Root", "scopes": ["admin"]}),
        ),
    )
    .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"}}});
    for wrong in ["", "smk_0000000000000000000000000000000000000000", &mias_device] {
        let reply = send(&f.app, mcp(wrong, hello.clone())).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{wrong}");
        assert_eq!(reply.header(header::WWW_AUTHENTICATE), "Bearer");
    }
    let mut by_cookie = mcp("", hello.clone());
    by_cookie
        .headers_mut()
        .insert(header::COOKIE, mia.parse().unwrap());
    assert_eq!(send(&f.app, by_cookie).await.status, StatusCode::UNAUTHORIZED);
    for uri in ["/api/account/tokens", "/api/device/pending", "/api/session"] {
        let reply = send(&f.app, bearer("GET", uri, &token)).await;
        assert!(
            reply.status == StatusCode::UNAUTHORIZED || reply.json()["authenticated"] == false,
            "{uri}"
        );
    }

    let mut elsewhere = mcp(&token, hello.clone());
    elsewhere
        .headers_mut()
        .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(send(&f.app, elsewhere).await.status, StatusCode::FORBIDDEN);
    let mut same = mcp(&token, hello.clone());
    same.headers_mut()
        .insert(header::ORIGIN, "https://shelf.example".parse().unwrap());
    let reply = send(&f.app, same).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["result"]["serverInfo"]["name"], "shelfmark");

    let mut modern = mcp(
        &token,
        json!({"jsonrpc": "2.0", "id": 2, "method": "server/discover", "params": {"_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
            "io.modelcontextprotocol/clientCapabilities": {}}}}),
    );
    modern
        .headers_mut()
        .insert("mcp-protocol-version", "2026-07-28".parse().unwrap());
    modern
        .headers_mut()
        .insert("mcp-method", "server/discover".parse().unwrap());
    let reply = send(&f.app, modern).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", String::from_utf8_lossy(&reply.body));
    assert!(
        reply.json()["result"]["supportedVersions"]
            .as_array()
            .unwrap()
            .contains(&json!("2026-07-28"))
    );

    let names = |reply: Reply| -> Vec<String> {
        reply.json()["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    let list = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"});
    let mine = names(send(&f.app, mcp(&token, list.clone())).await);
    assert!(mine.contains(&"search_books".to_string()));
    assert!(mine.contains(&"update_book".to_string()));
    assert!(mine.contains(&"delete_books".to_string()));
    assert!(!mine.contains(&"send_to_device".to_string()));
    assert!(!mine.contains(&"list_users".to_string()));
    let admins = names(send(&f.app, mcp(&anns, list)).await);
    assert!(admins.contains(&"list_users".to_string()));
    assert!(!admins.contains(&"update_book".to_string()));

    let (failed, found) = tool(&f, &token, "search_books", json!({"search": "dune"})).await;
    assert!(!failed, "{found}");
    let found: Value = serde_json::from_str(&found).unwrap();
    assert_eq!(found["total"], 1);
    assert_eq!(found["books"][0]["id"], book);
    inside(&f, &mia, "arrakis", book).await;
    let words = json!({"text": "one arrakis"});
    let (failed, found) = tool(&f, &token, "search_inside_books", words).await;
    assert!(!failed, "{found}");
    let found: Value = serde_json::from_str(&found).unwrap();
    assert_eq!(found["books"][0]["book"]["id"], book);
    let passage = &found["books"][0]["passages"][0];
    assert_eq!(passage["text"], "One Arrakis");
    assert_eq!((&passage["progress"], &passage["locator"]), (&json!(0.0), &Value::Null));

    let (failed, why) = tool(&f, &token, "send_to_device", json!({"ids": [book], "target": "device:1"})).await;
    assert!(failed);
    assert!(why.contains("send"), "{why}");
    let (failed, why) = tool(&f, &token, "delete_books", json!({"ids": [book]})).await;
    assert!(failed);
    assert!(why.contains("admin"), "{why}");
    let (failed, why) = tool(&f, &token, "list_users", json!({})).await;
    assert!(failed, "{why}");
    let (failed, users) = tool(&f, &anns, "list_users", json!({})).await;
    assert!(!failed);
    assert!(users.contains("mia"));

    let (failed, devices) = tool(&f, &token, "list_devices", json!({})).await;
    assert!(!failed);
    assert!(devices.contains("Mia's") && !devices.contains("Ann's"), "{devices}");
    let (failed, _) = tool(&f, &token, "set_book_status", json!({"id": book, "status": "read"})).await;
    assert!(!failed);
    let status = rpc(&f.app, &mia, "book_status", json!({"id": book})).await.json();
    assert_eq!(status["status"], "read");
    let other = rpc(&f.app, &ann, "book_status", json!({"id": book})).await.json();
    assert!(other["status"].is_null());

    let listed = send(&f.app, get("/api/account/tokens", Some(&mia))).await.json();
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert!(listed[0]["lastUsed"].is_i64());
    assert!(listed[0].get("token").is_none());
    let foreign = send(
        &f.app,
        api("DELETE", &format!("/api/account/tokens/{id}"), &ann, json!({})),
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    let revoked = send(
        &f.app,
        api("DELETE", &format!("/api/account/tokens/{id}"), &mia, json!({})),
    )
    .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    assert_eq!(
        send(&f.app, mcp(&token, hello)).await.status,
        StatusCode::UNAUTHORIZED
    );
}

async fn shelve(f: &Fixture, admin: &str, books: &[(&str, Vec<u8>)]) {
    let folder = f.dir.path().join("media").join("audiobooks");
    for (rel, bytes) in books {
        let path = folder.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(hour_ago)
            .unwrap();
    }
    let root = rpc(&f.app, admin, "audio_add_root", json!({"path": folder, "inLibrary": false})).await;
    assert_eq!(root.status, StatusCode::OK, "{:?}", root.json());
    let started = send(&f.app, post("/api/jobs/audio_scan", Some(admin), "")).await;
    assert_eq!(started.status, StatusCode::OK, "{:?}", started.json());
    finished(f, admin, started.json()["id"].as_u64().unwrap()).await;
}

async fn player(f: &Fixture, name: &str) -> Value {
    let request = Request::post("/login")
        .header("x-return-tokens", "true")
        .header(header::USER_AGENT, "Prologue/4.2 iOS")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({"username": name, "password": PASSWORD}).to_string()))
        .unwrap();
    let reply = send(&f.app, request).await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json()
}

fn plain(method: &str, uri: &str, token: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn an_audiobook_app_signs_in_browses_plays_and_keeps_its_place() {
    use audio_gen::{M4b, jpeg};
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let dune = M4b::new(60_000)
        .text(b"\xa9nam", "Dune")
        .text(b"\xa9ART", "Frank Herbert")
        .text(b"\xa9wrt", "Scott Brick")
        .cover(jpeg(300, 300))
        .build();
    let cue = "FILE \"Dune.m4b\" MP4\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Two\"\n    INDEX 01 00:20:00\n  TRACK 03 AUDIO\n    TITLE \"Three\"\n    INDEX 01 00:40:00\n";
    let emma = M4b::new(40_000).text(b"\xa9nam", "Emma").text(b"\xa9ART", "Jane Austen").build();
    shelve(&f, &admin, &[("Frank Herbert/Dune.m4b", dune), ("Frank Herbert/Dune.cue", cue.into()), ("Jane Austen/Emma.m4b", emma)]).await;

    let status = send(&f.app, get("/status", None)).await.json();
    assert_eq!(status["app"], "audiobookshelf");
    assert_eq!(status["isInit"], true);
    assert_eq!(send(&f.app, get("/ping", None)).await.json()["success"], true);

    let with_cookie = Request::post("/login")
        .body(Body::from(json!({"username": ADMIN, "password": PASSWORD}).to_string()))
        .unwrap();
    let with_cookie = send(&f.app, with_cookie).await;
    assert_eq!(with_cookie.status, StatusCode::OK);
    assert_eq!(with_cookie.json()["user"]["refreshToken"], Value::Null);
    assert!(with_cookie.header(header::SET_COOKIE).starts_with("refresh_token="));

    let signed = player(&f, ADMIN).await;
    let token = signed["user"]["token"].as_str().unwrap().to_string();
    assert_eq!(token.split('.').count(), 3);
    assert!(signed["user"]["accessToken"].is_string());
    assert!(signed["user"]["refreshToken"].is_string());
    assert_eq!(signed["user"]["mediaProgress"], json!([]));
    assert_eq!(signed["user"]["bookmarks"], json!([]));
    assert_eq!(signed["user"]["permissions"]["download"], true);
    let library = signed["userDefaultLibraryId"].as_str().unwrap().to_string();
    let call = async |method: &str, uri: &str, body: Value| send(&f.app, plain(method, uri, &token, body)).await;

    let refreshed = Request::post("/auth/refresh")
        .header("x-refresh-token", signed["user"]["refreshToken"].as_str().unwrap())
        .body(Body::empty())
        .unwrap();
    let refreshed = send(&f.app, refreshed).await;
    assert_eq!(refreshed.status, StatusCode::OK);
    assert!(refreshed.json()["user"]["accessToken"].is_string());
    let again = call("POST", "/api/authorize", json!({})).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json()["user"]["username"], ADMIN);
    assert!(again.json()["user"].get("accessToken").is_none());
    assert!(again.json()["serverSettings"]["version"].is_string());

    assert_eq!(send(&f.app, get("/api/libraries", None)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(send(&f.app, get("/api/libraries", Some(&admin))).await.status, StatusCode::UNAUTHORIZED);
    let (_, mcp_token) = access_token(&f, &admin, &["read", "audio"]).await;
    assert_eq!(send(&f.app, bearer("GET", "/api/libraries", &mcp_token)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(send(&f.app, bearer("GET", "/api/rpc/list_books", &token)).await.status, StatusCode::UNAUTHORIZED);

    let libraries = call("GET", "/api/libraries", json!(null)).await.json();
    assert_eq!(libraries["libraries"].as_array().unwrap().len(), 1);
    assert_eq!(libraries["libraries"][0]["id"], library);
    assert_eq!(libraries["libraries"][0]["mediaType"], "book");
    let items = call("GET", &format!("/api/libraries/{library}/items?limit=10&page=0&sort=media.metadata.title"), json!(null)).await.json();
    assert_eq!(items["total"], 2);
    assert_eq!(items["results"][0]["media"]["metadata"]["title"], "Dune");
    assert_eq!(items["results"][0]["media"]["metadata"]["authorName"], "Frank Herbert");
    assert!(items["results"][0]["ino"].is_string());
    let id = items["results"][0]["id"].as_str().unwrap().to_string();
    let shelfmark_id: i64 = items["results"][0]["ino"].as_str().unwrap().parse().unwrap();
    let author = items["results"][1]["media"]["metadata"]["authorName"].clone();
    assert_eq!(author, "Jane Austen");
    let authors = call("GET", &format!("/api/libraries/{library}/authors?limit=5&page=0"), json!(null)).await.json();
    assert_eq!(authors["total"], 2);
    let by = authors["results"][0]["id"].as_str().unwrap();
    let filter = BASE64.encode(by);
    let hers = call("GET", &format!("/api/libraries/{library}/items?filter=authors.{filter}"), json!(null)).await.json();
    assert_eq!(hers["total"], 1);
    let one = call("GET", &format!("/api/authors/{by}?include=items"), json!(null)).await.json();
    assert_eq!(one["libraryItems"].as_array().unwrap().len(), 1);
    let found = call("GET", &format!("/api/libraries/{library}/search?q=dun"), json!(null)).await.json();
    assert_eq!(found["book"][0]["libraryItem"]["media"]["metadata"]["title"], "Dune");
    let other = call("GET", "/api/libraries/00000000-0000-4000-8000-000000000000/items", json!(null)).await;
    assert_eq!(other.status, StatusCode::NOT_FOUND);

    let item = call("GET", &format!("/api/items/{id}?expanded=1&include=progress"), json!(null)).await.json();
    assert_eq!(item["media"]["chapters"].as_array().unwrap().len(), 3);
    assert_eq!(item["media"]["chapters"][0]["id"], 0);
    assert_eq!(item["media"]["chapters"][1]["start"], 20.0);
    assert_eq!(item["media"]["chapters"][2]["end"], 60.0);
    assert_eq!(item["media"]["metadata"]["authors"][0]["name"], "Frank Herbert");
    assert_eq!(item["media"]["metadata"]["narrators"][0], "Scott Brick");
    assert_eq!(item["userMediaProgress"], Value::Null);
    let track = &item["media"]["tracks"][0];
    assert_eq!(track["mimeType"], "audio/mp4");
    assert_eq!(track["duration"], 60.0);
    let url = track["contentUrl"].as_str().unwrap().to_string();
    assert_eq!(url, format!("/api/items/{id}/file/1"));

    let cover = send(&f.app, get(&format!("/api/items/{id}/cover"), None)).await;
    assert_eq!(cover.status, StatusCode::OK);
    assert_eq!(cover.header(header::CONTENT_TYPE), "image/jpeg");
    let guessed = send(&f.app, get(&format!("/api/items/01000000-0000-4000-8000-{shelfmark_id:012x}/cover"), None)).await;
    assert_eq!(guessed.status, StatusCode::NOT_FOUND);

    assert_eq!(send(&f.app, get(&url, None)).await.status, StatusCode::UNAUTHORIZED);
    let ranged = Request::get(&url)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::RANGE, "bytes=0-99")
        .body(Body::empty())
        .unwrap();
    let ranged = send(&f.app, ranged).await;
    assert_eq!(ranged.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(ranged.body.len(), 100);
    assert_eq!(ranged.header(header::CONTENT_TYPE), "audio/mp4");
    let by_query = send(&f.app, get(&format!("{url}/download?token={token}"), None)).await;
    assert_eq!(by_query.status, StatusCode::OK);

    let playing = call("POST", &format!("/api/items/{id}/play"), json!({"deviceInfo": {"clientName": "Prologue"}, "supportedMimeTypes": ["audio/mp4"]})).await.json();
    let session = playing["id"].as_str().unwrap().to_string();
    assert_eq!(playing["audioTracks"][0]["contentUrl"], url);
    assert_eq!(playing["chapters"].as_array().unwrap().len(), 3);
    assert_eq!(playing["startTime"], 0.0);
    assert_eq!(playing["playMethod"], 0);
    assert_eq!(playing["libraryItem"]["id"], id);
    let direct = Request::get(format!("/public/session/{session}/track/1"))
        .header(header::RANGE, "bytes=0-99")
        .body(Body::empty())
        .unwrap();
    let direct = send(&f.app, direct).await;
    assert_eq!((direct.status, direct.body.len()), (StatusCode::PARTIAL_CONTENT, 100));
    assert_eq!(direct.header(header::CONTENT_TYPE), "audio/mp4");
    for wrong in [
        format!("/public/session/{session}/track/0"),
        format!("/public/session/{session}/track/2"),
        "/public/session/00000000-0000-4000-8000-000000000000/track/1".into(),
        "/public/other".into(),
    ] {
        assert_eq!(send(&f.app, get(&wrong, None)).await.status, StatusCode::NOT_FOUND, "{wrong}");
    }
    let synced = call("POST", &format!("/api/session/{session}/sync"), json!({"currentTime": 30.5, "timeListened": 12, "duration": 60})).await;
    assert_eq!((synced.status, synced.body.as_slice()), (StatusCode::OK, &b"OK"[..]));

    let me = call("GET", "/api/me", json!(null)).await.json();
    let heard = &me["mediaProgress"][0];
    assert_eq!(heard["libraryItemId"], id);
    assert_eq!(heard["currentTime"], 30.5);
    assert_eq!(heard["isFinished"], false);
    assert!(heard["lastUpdate"].is_i64() && heard["startedAt"].is_i64());
    assert!((heard["progress"].as_f64().unwrap() - 30.5 / 60.0).abs() < 1e-9);
    let web = rpc(&f.app, &admin, "reading_state", json!({"id": -shelfmark_id})).await.json();
    assert_eq!(web["position"], "30500");
    let shelves = call("GET", &format!("/api/libraries/{library}/personalized"), json!(null)).await.json();
    assert_eq!(shelves[0]["id"], "continue-listening");
    assert_eq!(shelves[0]["entities"][0]["id"], id);
    let going = call("GET", "/api/me/items-in-progress", json!(null)).await.json();
    assert_eq!(going["libraryItems"].as_array().unwrap().len(), 1);
    let resumed = call("POST", &format!("/api/items/{id}/play"), json!({})).await.json();
    assert_eq!(resumed["startTime"], 30.5);

    let saved = rpc(&f.app, &admin, "set_reading_state", json!({"state": {"bookId": -shelfmark_id, "format": "AUDIO", "position": "42000", "progress": 0.7, "updated": ""}})).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let one = call("GET", &format!("/api/me/progress/{id}"), json!(null)).await.json();
    assert_eq!(one["currentTime"], 42.0);

    let stale = json!([{"libraryItemId": id, "currentTime": 10, "duration": 60, "progress": 0.1, "lastUpdate": 1000}]);
    assert_eq!(call("PATCH", "/api/me/progress/batch/update", stale).await.status, StatusCode::OK);
    assert_eq!(call("GET", &format!("/api/me/progress/{id}"), json!(null)).await.json()["currentTime"], 42.0);
    let fresh = json!([{"libraryItemId": id, "currentTime": 45, "duration": 60, "progress": 0.75}]);
    assert_eq!(call("PATCH", "/api/me/progress/batch/update", fresh).await.status, StatusCode::OK);
    assert_eq!(call("GET", &format!("/api/me/progress/{id}"), json!(null)).await.json()["currentTime"], 45.0);

    let mark = call("POST", &format!("/api/me/item/{id}/bookmark"), json!({"time": 12.5, "title": "Spice"})).await;
    assert_eq!(mark.json()["title"], "Spice");
    let marks = call("GET", "/api/me", json!(null)).await.json();
    assert_eq!(marks["bookmarks"][0]["time"], 12.5);
    assert_eq!(marks["bookmarks"][0]["libraryItemId"], id);
    assert_eq!(call("DELETE", &format!("/api/me/item/{id}/bookmark/12.5"), json!(null)).await.status, StatusCode::OK);
    assert_eq!(call("GET", "/api/me/bookmarks", json!(null)).await.json()["bookmarks"], json!([]));

    let hers = player(&f, "mia").await;
    let her_token = hers["user"]["token"].as_str().unwrap().to_string();
    assert_eq!(hers["user"]["mediaProgress"], json!([]));
    let foreign = send(&f.app, plain("POST", &format!("/api/session/{session}/sync"), &her_token, json!({"currentTime": 1}))).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    let own = send(&f.app, plain("POST", "/api/session/local", &her_token, json!({"id": "11111111-1111-4111-8111-111111111111", "libraryItemId": id, "currentTime": 5, "timeListening": 5, "updatedAt": 1_700_000_000_000i64, "startedAt": 1_700_000_000_000i64}))).await;
    assert_eq!(own.status, StatusCode::OK);
    let her_state = rpc(&f.app, &mia, "reading_state", json!({"id": -shelfmark_id})).await.json();
    assert_eq!(her_state["position"], "5000");

    let closed = call("POST", &format!("/api/session/{session}/close"), json!({"currentTime": 58, "timeListened": 3, "duration": 60})).await;
    assert_eq!(closed.status, StatusCode::OK);
    let done = call("GET", &format!("/api/me/progress/{id}"), json!(null)).await.json();
    assert_eq!(done["isFinished"], true);
    assert_eq!(done["progress"], 1.0);
    assert!(done["finishedAt"].is_i64());
    let status = rpc(&f.app, &admin, "book_status", json!({"id": -shelfmark_id})).await.json();
    assert_eq!(status["status"], "read");
    let sessions = call("GET", "/api/me/listening-sessions", json!(null)).await.json();
    assert_eq!(sessions["total"], 1);
    assert_eq!(sessions["sessions"][0]["timeListening"], 15.0);
    let stats = call("GET", "/api/me/listening-stats", json!(null)).await.json();
    assert_eq!(stats["totalTime"], 15.0);
    let again = call("GET", &format!("/api/libraries/{library}/personalized"), json!(null)).await.json();
    assert!(again.as_array().unwrap().iter().any(|s| s["id"] == "listen-again"));

    let unmarked = call("PATCH", &format!("/api/me/progress/{id}"), json!({"isFinished": false})).await;
    assert_eq!(unmarked.status, StatusCode::OK);
    let long_ago = json!({"isFinished": true, "finishedAt": 1_700_000_000_000i64});
    assert_eq!(call("PATCH", &format!("/api/me/progress/{id}"), long_ago).await.status, StatusCode::OK);
    let restarted = call("POST", &format!("/api/items/{id}/play"), json!({})).await.json();
    assert_eq!(restarted["startTime"], 0.0);
    let restarted = restarted["id"].as_str().unwrap();
    call("POST", &format!("/api/session/{restarted}/sync"), json!({"currentTime": 20, "timeListened": 0, "duration": 60})).await;
    let relisten = call("GET", &format!("/api/me/progress/{id}"), json!(null)).await.json();
    assert_eq!((&relisten["isFinished"], &relisten["currentTime"]), (&json!(false), &json!(20.0)));
    let status = rpc(&f.app, &admin, "book_status", json!({"id": -shelfmark_id})).await.json();
    assert_eq!(status["status"], "read");
    call("POST", &format!("/api/session/{restarted}/close"), json!({"currentTime": 58, "duration": 60})).await;
    let done = call("GET", &format!("/api/me/progress/{id}"), json!(null)).await.json();
    assert_eq!(done["isFinished"], true);

    let pid = done["id"].as_str().unwrap();
    assert_eq!(call("DELETE", &format!("/api/me/progress/{pid}"), json!(null)).await.status, StatusCode::OK);
    assert_eq!(call("GET", &format!("/api/me/progress/{id}"), json!(null)).await.status, StatusCode::NOT_FOUND);

    let listed = send(&f.app, get("/api/account/tokens", Some(&admin))).await.json();
    let mine: Vec<&Value> = listed.as_array().unwrap().iter().filter(|t| t["scopes"] == json!(["player"])).collect();
    assert_eq!(mine.len(), 2);
    assert_eq!(mine[0]["name"], "Audiobook app");
    assert_eq!(mine[1]["name"], "Audiobook app (Prologue)");
    for t in mine {
        let gone = send(&f.app, api("DELETE", &format!("/api/account/tokens/{}", t["id"]), &admin, json!({}))).await;
        assert_eq!(gone.status, StatusCode::NO_CONTENT, "{:?}", gone.body);
    }
    assert_eq!(call("GET", "/api/me", json!(null)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(send(&f.app, plain("GET", "/api/me", &her_token, json!(null))).await.status, StatusCode::OK);
    let wrong = Request::post("/login")
        .body(Body::from(json!({"username": ADMIN, "password": "nope"}).to_string()))
        .unwrap();
    assert_eq!(send(&f.app, wrong).await.status, StatusCode::UNAUTHORIZED);
}

async fn retitle(f: &Fixture, cookie: &str, book: i64, title: &str, author: &str) {
    let reply = rpc(
        &f.app,
        cookie,
        "update_book",
        json!({"id": book, "patch": {"title": title, "authors": [author]}}),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
}

async fn report_files(f: &Fixture, token: &str, files: &Value, more: bool) -> Value {
    let body = json!({"files": files, "more": more});
    let reply = send(&f.app, device("POST", "/api/device/files", token, body)).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.header(header::CACHE_CONTROL), "no-store");
    reply.json()
}

async fn device_files(f: &Fixture, cookie: &str, target: &str) -> Value {
    let reply = rpc(&f.app, cookie, "kindle_device_files", json!({"target": target})).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()
}

fn row<'a>(listing: &'a Value, path: &str) -> &'a Value {
    listing["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == path)
        .unwrap()
}

#[tokio::test]
async fn a_device_lists_its_files_and_is_told_what_to_link_unlink_and_remove() {
    let f = fixture(password, 1 << 20);
    let dune = add_book(&f, "Dune.epub").await;
    let emma = add_book(&f, "Emma.epub").await;
    let ann = sign_in(&f.app).await;
    retitle(&f, &ann, emma, "Emma", "Jane Austen").await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let target = format!("device:{id}");

    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert!(status["devices"][0]["files"].is_null());
    assert!(status["devices"][0]["filesAt"].is_null());
    assert_eq!(
        device_files(&f, &ann, &target).await,
        json!({"reported": null, "more": false, "files": []})
    );

    let mut files = json!([
        {"path": "Sub/b.epub", "size": 10.0, "modified": 1_700_000_000.0,
         "title": "Dune: Messiah", "authors": "Frank Herbert"},
        {"path": "Jane Austen - Emma.epub", "size": 20, "modified": 1_700_000_001},
        {"path": "Zed.mobi", "size": 30, "modified": 1_700_000_002, "title": "Dune: Messiah"},
        {"path": "a.cbz", "size": 40, "modified": 1_700_000_003},
        {"path": "../out.epub", "size": 1, "modified": 1},
        {"path": "/abs.epub", "size": 1, "modified": 1},
        {"path": "bad\nname.epub", "size": 1, "modified": 1},
        {"path": "", "size": 1, "modified": 1},
        {"path": "x".repeat(1001), "size": 1, "modified": 1},
    ]);
    let answer = report_files(&f, &token, &files, true).await;
    assert_eq!(
        answer,
        json!({
            "links": [
                {"path": "Sub/b.epub", "book": dune},
                {"path": "Jane Austen - Emma.epub", "book": emma},
            ],
            "unlink": [],
            "remove": [],
        })
    );

    let listing = device_files(&f, &ann, &target).await;
    assert!(listing["reported"].as_i64().unwrap() > 1_700_000_000_000);
    assert_eq!(listing["more"], true);
    let order: Vec<&str> = listing["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["a.cbz", "Jane Austen - Emma.epub", "Sub/b.epub", "Zed.mobi"]);
    assert_eq!(
        *row(&listing, "Sub/b.epub"),
        json!({"path": "Sub/b.epub", "size": 10, "modified": 1_700_000_000, "title": "Dune: Messiah",
               "authors": "Frank Herbert", "bookId": dune, "bookTitle": "Dune: Messiah",
               "source": "matched", "unlinked": false, "removing": false})
    );
    assert_eq!(
        *row(&listing, "a.cbz"),
        json!({"path": "a.cbz", "size": 40, "modified": 1_700_000_003, "title": null, "authors": null,
               "bookId": null, "bookTitle": null, "source": null, "unlinked": false, "removing": false})
    );
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["devices"][0]["files"], 4);
    assert_eq!(status["devices"][0]["filesAt"], listing["reported"]);

    let link = async |path: &str, link: bool| {
        rpc(
            &f.app,
            &ann,
            "kindle_link_file",
            json!({"target": target, "path": path, "link": link}),
        )
        .await
        .status
    };
    assert_eq!(link("Zed.mobi", false).await, StatusCode::BAD_REQUEST);
    assert_eq!(link("nothing.epub", false).await, StatusCode::BAD_REQUEST);
    assert_eq!(link("Jane Austen - Emma.epub", false).await, StatusCode::OK);
    assert_eq!(link("Jane Austen - Emma.epub", false).await, StatusCode::OK);
    let listing = device_files(&f, &ann, &target).await;
    assert_eq!(row(&listing, "Jane Austen - Emma.epub")["unlinked"], true);

    files[0]["book"] = json!(dune as f64);
    files[0]["matched"] = json!(true);
    files[1]["book"] = json!(emma);
    files[1]["matched"] = json!(true);
    let answer = report_files(&f, &token, &files, false).await;
    assert_eq!(
        answer,
        json!({"links": [], "unlink": ["Jane Austen - Emma.epub"], "remove": []})
    );
    let listing = device_files(&f, &ann, &target).await;
    let row_now = row(&listing, "Jane Austen - Emma.epub");
    assert_eq!(row_now["unlinked"], true);
    assert!(row_now["bookId"].is_null() && row_now["source"].is_null());
    files[1] = json!({"path": "Jane Austen - Emma.epub", "size": 20, "modified": 1_700_000_001});
    let answer = report_files(&f, &token, &files, false).await;
    assert_eq!(answer, json!({"links": [], "unlink": [], "remove": []}));
    let listing = device_files(&f, &ann, &target).await;
    let row_now = row(&listing, "Jane Austen - Emma.epub");
    assert_eq!(row_now["unlinked"], true);
    assert!(row_now["bookId"].is_null() && row_now["source"].is_null());
    assert_eq!(link("Jane Austen - Emma.epub", false).await, StatusCode::OK);
    assert_eq!(link("Jane Austen - Emma.epub", true).await, StatusCode::OK);
    let answer = report_files(&f, &token, &files, false).await;
    assert_eq!(
        answer["links"],
        json!([{"path": "Jane Austen - Emma.epub", "book": emma}])
    );

    files[0]["matched"] = json!(false);
    files[1]["book"] = json!(emma);
    files[1]["matched"] = json!(true);
    report_files(&f, &token, &files, false).await;
    assert_eq!(row(&device_files(&f, &ann, &target).await, "Sub/b.epub")["source"], "sent");
    assert_eq!(link("Sub/b.epub", false).await, StatusCode::BAD_REQUEST);

    let remove = async |paths: Value, remove: bool| {
        rpc(
            &f.app,
            &ann,
            "kindle_remove_files",
            json!({"target": target, "paths": paths, "remove": remove}),
        )
        .await
    };
    let unknown = remove(json!(["Zed.mobi", "../out.epub"]), true).await;
    assert_eq!(unknown.status, StatusCode::BAD_REQUEST);
    assert_eq!(row(&device_files(&f, &ann, &target).await, "Zed.mobi")["removing"], false);
    let asked = remove(json!(["Zed.mobi", "Sub/b.epub", "a.cbz"]), true).await;
    assert_eq!(asked.json(), 3);
    assert_eq!(remove(json!(["a.cbz"]), false).await.json(), 1);
    let answer = report_files(&f, &token, &files, false).await;
    assert_eq!(answer["remove"], json!(["Sub/b.epub", "Zed.mobi"]));
    files[2]["size"] = json!(31);
    let answer = report_files(&f, &token, &files, false).await;
    assert_eq!(answer["remove"], json!(["Sub/b.epub"]));
    files[0]["modified"] = json!(1_700_000_009);
    let answer = report_files(&f, &token, &files, false).await;
    assert_eq!(answer["remove"], json!([]));
    assert_eq!(row(&device_files(&f, &ann, &target).await, "Sub/b.epub")["removing"], false);

    let gone = rpc(&f.app, &ann, "delete_books", json!({"ids": [emma]})).await;
    assert_eq!(gone.status, StatusCode::OK);
    let listing = device_files(&f, &ann, &target).await;
    let row_now = row(&listing, "Jane Austen - Emma.epub");
    assert!(row_now["bookId"].is_null() && row_now["source"].is_null());
    let answer = report_files(&f, &token, &json!([]), false).await;
    assert_eq!(answer, json!({"links": [], "unlink": [], "remove": []}));
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["devices"][0]["files"], 0);
}

#[tokio::test]
async fn a_file_report_is_limited_in_count_and_size() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let many = |count: usize, title: &str| {
        let files: Vec<Value> = (0..count)
            .map(|n| json!({"path": format!("{n}.epub"), "size": 1, "modified": 1, "title": title}))
            .collect();
        json!({"files": files})
    };
    let post = async |body: Value| {
        send(&f.app, device("POST", "/api/device/files", &token, body))
            .await
            .status
    };
    assert_eq!(post(many(5001, "")).await, StatusCode::BAD_REQUEST);
    assert!(device_files(&f, &ann, &format!("device:{id}")).await["reported"].is_null());
    assert_eq!(post(many(5000, &"t".repeat(400))).await, StatusCode::OK);
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["devices"][0]["files"], 5000);
    assert_eq!(
        post(many(5000, &"t".repeat(900))).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(post(json!({"files": "none"})).await, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn device_files_syncs_and_names_belong_to_one_user() {
    let f = fixture(password, 1 << 20);
    add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (ann_id, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (mia_id, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let anns_target = format!("device:{ann_id}");
    let mias_target = format!("device:{mia_id}");
    let files = json!([{"path": "Dune.epub", "size": 1, "modified": 1, "title": "Dune: Messiah"}]);
    report_files(&f, &anns, &files, false).await;
    let synced = json!({"syncs": [{"at": 1_800_000_000, "ok": true}]});
    let sent = send(&f.app, device("POST", "/api/device/sync", &anns, synced)).await;
    assert_eq!(sent.status, StatusCode::NO_CONTENT);

    for (op, args) in [
        ("kindle_device_files", json!({"target": anns_target})),
        ("kindle_remove_files", json!({"target": anns_target, "paths": ["Dune.epub"], "remove": true})),
        ("kindle_link_file", json!({"target": anns_target, "path": "Dune.epub", "link": false})),
        ("kindle_device_files", json!({"target": "email"})),
        ("kindle_device_files", json!({"target": "device:999"})),
        ("kindle_remove_files", json!({"target": mias_target, "paths": ["Dune.epub"], "remove": true})),
        ("kindle_link_file", json!({"target": mias_target, "path": "Dune.epub", "link": false})),
    ] {
        let reply = rpc(&f.app, &mia, op, args.clone()).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{op} {args}");
    }
    assert_eq!(device_files(&f, &mia, &mias_target).await["files"], json!([]));
    report_files(&f, &mias, &json!([]), false).await;
    let mine = device_files(&f, &ann, &anns_target).await;
    assert_eq!(mine["files"].as_array().unwrap().len(), 1);
    assert_eq!(mine["files"][0]["unlinked"], false);
    assert_eq!(mine["files"][0]["removing"], false);

    let hers = rpc(&f.app, &mia, "kindle_status", json!({})).await.json();
    assert_eq!(hers["devices"][0]["files"], 0);
    assert!(hers["devices"][0]["lastSync"].is_null());

    let one = format!("/api/account/devices/{ann_id}");
    for request in [
        api("PATCH", &one, &mia, json!({"name": "Mine"})),
        api("POST", &format!("{one}/token"), &mia, json!({})),
        api("GET", &format!("{one}/syncs"), &mia, json!({})),
    ] {
        assert_eq!(send(&f.app, request).await.status, StatusCode::NOT_FOUND);
    }
    for request in [
        bearer("PATCH", &one, &anns),
        bearer("POST", &format!("{one}/token"), &anns),
        bearer("GET", &format!("{one}/syncs"), &anns),
        api("POST", "/api/device/files", &ann, json!({"files": []})),
        api("POST", "/api/device/sync", &ann, json!({"syncs": []})),
    ] {
        assert_eq!(send(&f.app, request).await.status, StatusCode::UNAUTHORIZED);
    }
    let unsigned = Request::patch(&one)
        .header(header::COOKIE, &ann)
        .body(Body::from(json!({"name": "x"}).to_string()))
        .unwrap();
    assert_eq!(send(&f.app, unsigned).await.status, StatusCode::FORBIDDEN);
    assert_eq!(pending(&f, &anns).await.len(), 0);
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["devices"][0]["name"], "Ann's");
}

#[tokio::test]
async fn a_device_is_renamed_and_gets_a_new_token_without_losing_anything() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let (id, old) = link_device(&f, &ann, "Ann's", "koreader").await;
    let target = format!("device:{id}");
    rpc(&f.app, &ann, "kindle_send", json!({"ids": [book], "target": target})).await;
    rpc(&f.app, &ann, "kindle_set_auto", json!({"target": target, "auto": true})).await;
    let files = json!([{"path": "a.epub", "size": 1, "modified": 1}]);
    report_files(&f, &old, &files, false).await;
    let state = json!({"battery": 40, "plugin": 5});
    send(&f.app, device("POST", "/api/device/state", &old, state)).await;

    let one = format!("/api/account/devices/{id}");
    let renamed = send(&f.app, api("PATCH", &one, &ann, json!({"name": " Bedside "}))).await;
    assert_eq!(renamed.status, StatusCode::NO_CONTENT);
    assert_eq!(renamed.header(header::CACHE_CONTROL), "no-store");
    for bad in [json!({"name": " "}), json!({"name": "x".repeat(65)}), json!({})] {
        let reply = send(&f.app, api("PATCH", &one, &ann, bad.clone())).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let before = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(before["devices"][0]["name"], "Bedside");

    let renewed = send(&f.app, api("POST", &format!("{one}/token"), &ann, json!({}))).await;
    assert_eq!(renewed.status, StatusCode::OK);
    assert_eq!(renewed.header(header::CACHE_CONTROL), "no-store");
    let made = renewed.json();
    assert_eq!(made["id"], id);
    assert_eq!(made["name"], "Bedside");
    assert_eq!(made["kind"], "koreader");
    let token = made["token"].as_str().unwrap().to_string();
    assert_ne!(token, old);

    let refused = send(&f.app, bearer("GET", "/api/device/pending", &old)).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(pending(&f, &token).await.len(), 1);
    let after = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    for key in ["name", "auto", "files", "filesAt", "state", "stateAt"] {
        assert_eq!(after["devices"][0][key], before["devices"][0][key], "{key}");
    }
    assert_eq!(after["queue"], before["queue"]);
    assert_eq!(device_files(&f, &ann, &target).await["files"][0]["path"], "a.epub");

    let missing = format!("/api/account/devices/{}", id + 100);
    let reply = send(&f.app, api("PATCH", &missing, &ann, json!({"name": "x"}))).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sync_reports_show_in_the_status_and_in_the_list() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let list = async || {
        let uri = format!("/api/account/devices/{id}/syncs");
        let reply = send(&f.app, get(&uri, Some(&ann))).await;
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(reply.header(header::CACHE_CONTROL), "no-store");
        reply.json()["syncs"].as_array().unwrap().clone()
    };
    let report = async |syncs: Value| {
        send(
            &f.app,
            device("POST", "/api/device/sync", &token, json!({"syncs": syncs})),
        )
        .await
        .status
    };
    assert!(list().await.is_empty());

    let syncs = json!([
        {"at": 1_700_000_000.0, "ok": true, "manual": true, "received": 2.0, "removed": 1, "failed": 0},
        {"at": 1_700_000_600, "ok": false, "error": format!("no\nroute {}", "x".repeat(5000))},
    ]);
    assert_eq!(report(syncs).await, StatusCode::NO_CONTENT);
    let kept = list().await;
    assert_eq!(
        kept[1],
        json!({"at": 1_700_000_000_000i64, "ok": true, "manual": true, "received": 2,
               "removed": 1, "failed": 0, "error": null})
    );
    assert_eq!(kept[0]["at"], 1_700_000_600_000i64);
    assert_eq!(kept[0]["manual"], false);
    assert_eq!(kept[0]["received"], 0);
    let error = kept[0]["error"].as_str().unwrap();
    assert!(error.starts_with("no route x"));
    assert_eq!(error.len(), 300);
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["devices"][0]["lastSync"], kept[0]);

    let many: Vec<Value> = (0..30).map(|n| json!({"at": 1_700_001_000 + n, "ok": true})).collect();
    assert_eq!(report(json!(many)).await, StatusCode::NO_CONTENT);
    assert_eq!(list().await.len(), 30);
    assert_eq!(list().await[29]["at"], 1_700_001_000_000i64);
    let too_many: Vec<Value> = (0..31).map(|n| json!({"at": 1_700_002_000 + n, "ok": true})).collect();
    assert_eq!(report(json!(too_many)).await, StatusCode::BAD_REQUEST);
    assert_eq!(list().await[0]["at"], 1_700_001_029_000i64);

    let before = shelfmark_accounts::now();
    let odd = json!([{"at": 9_999_999_999i64, "ok": true}, {"at": 0, "ok": true}]);
    assert_eq!(report(odd).await, StatusCode::NO_CONTENT);
    let after = shelfmark_accounts::now();
    let kept = list().await;
    for sync in &kept[..2] {
        let at = sync["at"].as_i64().unwrap();
        assert!((before - 1..=after).contains(&at), "{at}");
    }
    assert!(kept[0]["at"].as_i64() > kept[1]["at"].as_i64());
    assert_eq!(kept[2]["at"], 1_700_001_029_000i64);
    let again = json!([{"at": 1_700_001_029, "ok": true}, {"at": 1_700_001_028, "ok": true}]);
    assert_eq!(report(again).await, StatusCode::NO_CONTENT);
    assert_eq!(list().await, kept);
}

#[tokio::test]
async fn an_access_token_lists_and_removes_device_files_within_its_permissions() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (ann_id, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (mia_id, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let files = json!([{"path": "Old.mobi", "size": 1, "modified": 1}]);
    report_files(&f, &anns, &files, false).await;
    report_files(&f, &mias, &files, false).await;
    let (_, reader) = access_token(&f, &mia, &["read"]).await;
    let (_, keeper) = access_token(&f, &mia, &["devices"]).await;
    let mine = format!("device:{mia_id}");
    let theirs = format!("device:{ann_id}");

    let (failed, listed) = tool(&f, &reader, "list_device_files", json!({"target": mine})).await;
    assert!(!failed, "{listed}");
    let listed: Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(listed["files"][0]["path"], "Old.mobi");
    let (failed, why) = tool(&f, &reader, "list_device_files", json!({"target": theirs})).await;
    assert!(failed, "{why}");

    let asked = json!({"target": mine, "paths": ["Old.mobi"]});
    let (failed, why) = tool(&f, &reader, "remove_device_files", asked.clone()).await;
    assert!(failed && why.contains("devices"), "{why}");
    let (failed, count) = tool(&f, &keeper, "remove_device_files", asked).await;
    assert!(!failed, "{count}");
    assert_eq!(count, "1");
    let (failed, why) = tool(
        &f,
        &keeper,
        "remove_device_files",
        json!({"target": theirs, "paths": ["Old.mobi"]}),
    )
    .await;
    assert!(failed, "{why}");
    assert_eq!(device_files(&f, &mia, &mine).await["files"][0]["removing"], true);
    assert_eq!(device_files(&f, &ann, &theirs).await["files"][0]["removing"], false);
    let back = json!({"target": mine, "paths": ["Old.mobi"], "remove": false});
    let (failed, count) = tool(&f, &keeper, "remove_device_files", back).await;
    assert!(!failed && count == "1", "{count}");
}

async fn asked(f: &Fixture, cookie: &str, op: &str, args: Value) -> Value {
    let reply = rpc(&f.app, cookie, op, args).await;
    assert_eq!(reply.status, StatusCode::OK, "{op}: {}", String::from_utf8_lossy(&reply.body));
    reply.json()
}

async fn patched(f: &Fixture, cookie: &str, book: i64, patch: Value) {
    asked(f, cookie, "update_book", json!({"id": book, "patch": patch})).await;
}

async fn listed_book(
    f: &Fixture,
    cookie: &str,
    title: &str,
    author: &str,
    series: Option<(&str, f64)>,
    tags: &[&str],
) -> i64 {
    let id = add_book(f, "book.epub").await;
    let mut patch = json!({"title": title, "authors": [author], "tags": tags});
    if let Some((series, index)) = series {
        patch["series"] = json!(series);
        patch["seriesIndex"] = json!(index);
    }
    patched(f, cookie, id, patch).await;
    id
}

async fn ruled(f: &Fixture, cookie: &str, target: &str, rules: Value) {
    asked(f, cookie, "kindle_set_rules", json!({"target": target, "rules": rules})).await;
}

async fn automatic(f: &Fixture, cookie: &str, target: &str, on: bool) {
    asked(f, cookie, "kindle_set_auto", json!({"target": target, "auto": on})).await;
}

async fn finish(f: &Fixture, cookie: &str, book: i64) {
    let args = json!({"id": book, "status": "read", "rating": null});
    asked(f, cookie, "set_book_status", args).await;
}

async fn waiting(f: &Fixture, token: &str) -> Vec<i64> {
    let mut books: Vec<i64> = pending(f, token)
        .await
        .iter()
        .map(|line| line[0].parse().unwrap())
        .collect();
    books.sort_unstable();
    books
}

async fn fetched(f: &Fixture, token: &str, book: i64) {
    let done = bearer("POST", &format!("/api/device/books/{book}/done"), token);
    assert_eq!(send(&f.app, done).await.status, StatusCode::NO_CONTENT);
}

async fn holds(f: &Fixture, token: &str, books: &[i64]) -> Value {
    let body = json!({"books": books});
    let reply = send(&f.app, device("POST", "/api/device/inventory", token, body)).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    reply.json()["remove"].clone()
}

async fn status_of(f: &Fixture, cookie: &str) -> Value {
    asked(f, cookie, "kindle_status", json!({})).await
}

async fn reader(f: &Fixture, cookie: &str, name: &str, kind: &str) -> (String, String) {
    let (id, token) = link_device(f, cookie, name, kind).await;
    (format!("device:{id}"), token)
}

#[tokio::test]
async fn sending_rules_are_checked_tidied_and_shown() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (target, _) = reader(&f, &ann, "Libra", "koreader").await;
    mail_through(&f, smtp_server("nobody@").0);
    asked(
        &f,
        &ann,
        "kindle_set_email",
        json!({"address": "ann@kindle.com", "auto": false}),
    )
    .await;

    let tag = |value: &str| json!({"field": "tag", "value": value});
    let many: Vec<Value> = (0..51).map(|n| tag(&format!("t{n}"))).collect();
    for wrong in [
        json!({"match": [], "keep": 0}),
        json!({"match": [], "keep": 51}),
        json!({"match": [{"field": "publisher", "value": "x"}]}),
        json!({"match": [tag("  ")]}),
        json!({"match": [tag(&"x".repeat(201))]}),
        json!({"match": many}),
        json!({"match": [], "always": true}),
        json!("all"),
    ] {
        let args = json!({"target": target, "rules": wrong});
        let reply = rpc(&f.app, &ann, "kindle_set_rules", args).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{wrong}");
    }
    let args = json!({"target": "email", "rules": {"match": [], "keep": 3}});
    let refused = rpc(&f.app, &ann, "kindle_set_rules", args).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&refused.body).contains("Only a device can keep"));
    let reply = rpc(&f.app, &ann, "kindle_set_rules", json!({"target": target})).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    let args = json!({"target": target, "rules": {"match": [], "keep": 2}});
    let foreign = rpc(&f.app, &mia, "kindle_set_rules", args).await;
    assert_eq!(foreign.status, StatusCode::BAD_REQUEST);
    assert!(status_of(&f, &ann).await["devices"][0]["rules"].is_null());

    ruled(
        &f,
        &ann,
        &target,
        json!({"match": [tag(" Fantasy "), tag("fantasy"), {"field": "series", "value": "Fantasy"}], "keep": 2}),
    )
    .await;
    ruled(&f, &ann, "email", json!({"match": [tag("News")]})).await;
    let status = status_of(&f, &ann).await;
    assert_eq!(
        status["devices"][0]["rules"],
        json!({"match": [tag("Fantasy"), {"field": "series", "value": "Fantasy"}], "keep": 2})
    );
    assert_eq!(status["email"]["rules"], json!({"match": [tag("News")], "keep": null}));
    assert_eq!(status["devices"][0]["auto"], false);

    automatic(&f, &ann, &target, true).await;
    automatic(&f, &ann, &target, false).await;
    assert_eq!(status_of(&f, &ann).await["devices"][0]["rules"]["keep"], 2);

    ruled(&f, &ann, &target, json!({"match": [], "keep": null})).await;
    ruled(&f, &ann, "email", Value::Null).await;
    let status = status_of(&f, &ann).await;
    assert!(status["devices"][0]["rules"].is_null());
    assert!(status["email"]["rules"].is_null());
}

#[tokio::test]
async fn match_rules_send_only_new_books_that_fit_any_entry() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    listed_book(&f, &ann, "Old", "Ursula Le Guin", None, &["Fantasy"]).await;
    let rules = json!({"match": [
        {"field": "tag", "value": "fantasy"},
        {"field": "series", "value": "DUNE"},
        {"field": "author", "value": "jane austen"},
    ]});
    ruled(&f, &ann, &target, rules).await;
    automatic(&f, &ann, &target, true).await;
    assert!(waiting(&f, &token).await.is_empty());

    let tagged = listed_book(&f, &ann, "Tagged", "A", None, &["Fantasy"]).await;
    let other = listed_book(&f, &ann, "Other", "B", None, &["Crime"]).await;
    let series = listed_book(&f, &ann, "Serial", "C", Some(("Dune", 1.0)), &[]).await;
    let author = listed_book(&f, &ann, "Written", "Jane Austen", None, &[]).await;
    assert_eq!(waiting(&f, &token).await, [tagged, series, author]);

    patched(&f, &ann, other, json!({"tags": ["Fantasy"]})).await;
    assert_eq!(waiting(&f, &token).await, [tagged, series, author]);
    ruled(&f, &ann, &target, Value::Null).await;
    assert_eq!(waiting(&f, &token).await, [tagged, series, author]);
    let next = listed_book(&f, &ann, "Next", "D", None, &[]).await;
    assert_eq!(waiting(&f, &token).await, [tagged, series, author, next]);
}

#[tokio::test]
async fn a_kept_number_follows_started_series_and_moves_on_when_a_book_is_finished() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let zed_two = listed_book(&f, &ann, "Zed 2", "A", Some(("Zed", 2.0)), &[]).await;
    let lone = listed_book(&f, &ann, "Alone", "B", None, &[]).await;
    let alpha_one = listed_book(&f, &ann, "Alpha 1", "C", Some(("Alpha", 1.0)), &[]).await;
    let zed_one = listed_book(&f, &ann, "Zed 1", "A", Some(("Zed", 1.0)), &[]).await;
    let alpha_two = listed_book(&f, &ann, "Alpha 2", "C", Some(("Alpha", 2.0)), &[]).await;
    finish(&f, &ann, alpha_one).await;
    ruled(&f, &ann, &target, json!({"keep": 1})).await;
    assert!(waiting(&f, &token).await.is_empty());
    automatic(&f, &ann, &target, true).await;

    let mut there = Vec::new();
    for expected in [alpha_two, zed_one, zed_two, lone] {
        assert_eq!(waiting(&f, &token).await, [expected]);
        assert_eq!(waiting(&f, &token).await, [expected]);
        fetched(&f, &token, expected).await;
        there.push(expected);
        assert_eq!(holds(&f, &token, &there).await, json!([]));
        assert!(waiting(&f, &token).await.is_empty());
        finish(&f, &ann, expected).await;
    }
    assert!(waiting(&f, &token).await.is_empty());
    let added = listed_book(&f, &ann, "Added", "E", None, &[]).await;
    assert_eq!(waiting(&f, &token).await, [added]);
}

#[tokio::test]
async fn progress_to_the_end_counts_as_finished_and_a_kept_number_is_topped_up() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let one = listed_book(&f, &ann, "One", "A", None, &["keep"]).await;
    listed_book(&f, &ann, "No", "B", None, &[]).await;
    let two = listed_book(&f, &ann, "Two", "C", None, &["keep"]).await;
    let three = listed_book(&f, &ann, "Three", "D", None, &["keep"]).await;
    asked(&f, &ann, "kindle_send", json!({"ids": [one], "target": target})).await;
    let rules = json!({"match": [{"field": "tag", "value": "keep"}], "keep": 2});
    ruled(&f, &ann, &target, rules).await;
    automatic(&f, &ann, &target, true).await;
    assert_eq!(waiting(&f, &token).await, [one, two]);

    fetched(&f, &token, one).await;
    fetched(&f, &token, two).await;
    holds(&f, &token, &[one, two]).await;
    assert!(waiting(&f, &token).await.is_empty());
    let uri = format!("/api/device/books/{one}/progress");
    let put = send(&f.app, device("PUT", &uri, &token, json!({"fraction": 1.0}))).await;
    assert!(put.status.is_success(), "{}", put.status);
    assert_eq!(waiting(&f, &token).await, [three]);
}

#[tokio::test]
async fn a_rule_never_sends_the_same_book_again() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let mut books = Vec::new();
    for n in 1..=5 {
        books.push(listed_book(&f, &ann, &format!("Book {n}"), "A", None, &[]).await);
    }
    let [one, two, three, four, five] = books[..] else {
        unreachable!()
    };
    ruled(&f, &ann, &target, json!({"keep": 2})).await;
    automatic(&f, &ann, &target, true).await;
    assert_eq!(waiting(&f, &token).await, [one, two]);

    asked(&f, &ann, "kindle_remove", json!({"target": target, "bookId": one})).await;
    assert_eq!(waiting(&f, &token).await, [two, three]);

    fetched(&f, &token, two).await;
    fetched(&f, &token, three).await;
    holds(&f, &token, &[two, three]).await;
    let args = json!({"target": target, "bookId": two});
    asked(&f, &ann, "kindle_remove_from_device", args).await;
    assert_eq!(waiting(&f, &token).await, [four]);
    assert_eq!(holds(&f, &token, &[two, three]).await, json!([two]));
    assert_eq!(holds(&f, &token, &[three]).await, json!([]));
    assert_eq!(waiting(&f, &token).await, [four]);

    fetched(&f, &token, four).await;
    holds(&f, &token, &[three, four]).await;
    holds(&f, &token, &[four]).await;
    assert_eq!(waiting(&f, &token).await, [five]);
    assert_eq!(waiting(&f, &token).await, [five]);

    asked(&f, &ann, "kindle_send", json!({"ids": [one], "target": target})).await;
    assert_eq!(waiting(&f, &token).await, [one, five]);
}

#[tokio::test]
async fn changing_rules_while_sending_is_on_neither_bursts_nor_skips() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let old = listed_book(&f, &ann, "Old", "A", None, &["x", "y"]).await;
    let older = listed_book(&f, &ann, "Older", "A", None, &["x", "y"]).await;
    let tag = |value: &str| json!({"match": [{"field": "tag", "value": value}]});

    automatic(&f, &ann, &target, true).await;
    let first = listed_book(&f, &ann, "First", "B", None, &[]).await;
    ruled(&f, &ann, &target, tag("x")).await;
    assert_eq!(waiting(&f, &token).await, [first]);

    let second = listed_book(&f, &ann, "Second", "B", None, &["x"]).await;
    ruled(&f, &ann, &target, tag("y")).await;
    assert_eq!(waiting(&f, &token).await, [first, second]);

    let third = listed_book(&f, &ann, "Third", "B", None, &["y"]).await;
    ruled(&f, &ann, &target, json!({"match": [{"field": "tag", "value": "none"}], "keep": 4})).await;
    assert_eq!(waiting(&f, &token).await, [first, second, third]);

    ruled(&f, &ann, &target, json!({"match": [], "keep": 4})).await;
    assert_eq!(waiting(&f, &token).await, [old, first, second, third]);
    ruled(&f, &ann, &target, Value::Null).await;
    assert_eq!(waiting(&f, &token).await, [old, first, second, third]);
    let fourth = listed_book(&f, &ann, "Fourth", "B", None, &[]).await;
    assert_eq!(waiting(&f, &token).await, [old, first, second, third, fourth]);
    assert!(!waiting(&f, &token).await.contains(&older));
}

#[tokio::test]
async fn a_kindle_sync_client_counts_delivered_books_and_skips_what_it_cannot_use() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Scribe", "kindle").await;
    let staged = upload(&f.app, &ann, "Inline.fb2", fb2()).await;
    let added = asked(&f, &ann, "add_books", json!({"paths": [staged.json()["token"]]})).await;
    let odd = added[0]["bookId"].as_i64().unwrap();
    let one = listed_book(&f, &ann, "One", "A", None, &[]).await;
    let two = listed_book(&f, &ann, "Two", "A", None, &[]).await;
    ruled(&f, &ann, &target, json!({"keep": 1})).await;
    automatic(&f, &ann, &target, true).await;

    assert_eq!(waiting(&f, &token).await, [one]);
    fetched(&f, &token, one).await;
    assert!(waiting(&f, &token).await.is_empty());
    finish(&f, &ann, one).await;
    assert_eq!(waiting(&f, &token).await, [two]);
    fetched(&f, &token, two).await;
    finish(&f, &ann, two).await;
    assert!(waiting(&f, &token).await.is_empty());
    let queue = status_of(&f, &ann).await["queue"].clone();
    assert!(
        queue.as_array().unwrap().iter().all(|q| q["bookId"] != odd),
        "{queue}"
    );
}

#[tokio::test]
async fn a_failed_book_does_not_hold_a_place_and_is_not_sent_again() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let one = listed_book(&f, &ann, "One", "A", None, &[]).await;
    let two = listed_book(&f, &ann, "Two", "A", None, &[]).await;
    ruled(&f, &ann, &target, json!({"keep": 1})).await;
    automatic(&f, &ann, &target, true).await;
    assert_eq!(waiting(&f, &token).await, [one]);

    let path = f.service.device_file(one, false).unwrap().unwrap().0;
    std::fs::remove_file(path).unwrap();
    let uri = format!("/api/device/books/{one}/file");
    let download = send(&f.app, bearer("GET", &uri, &token)).await;
    assert_eq!(download.status, StatusCode::UNPROCESSABLE_ENTITY);
    let queue = status_of(&f, &ann).await["queue"].clone();
    assert_eq!(queue[0]["bookId"], one);
    assert!(queue[0]["error"].is_string(), "{queue}");

    assert_eq!(waiting(&f, &token).await, [two]);
    asked(&f, &ann, "kindle_remove", json!({"target": target, "bookId": one})).await;
    fetched(&f, &token, two).await;
    holds(&f, &token, &[two]).await;
    finish(&f, &ann, two).await;
    assert!(waiting(&f, &token).await.is_empty());
}

#[tokio::test]
async fn email_follows_match_rules() {
    let f = fixture(password, 1 << 20);
    let (port, mails) = smtp_server("nobody@");
    mail_through(&f, port);
    let ann = sign_in(&f.app).await;
    asked(
        &f,
        &ann,
        "kindle_set_email",
        json!({"address": "ann@kindle.com", "auto": false}),
    )
    .await;
    listed_book(&f, &ann, "Old", "Jane Austen", None, &[]).await;
    let rules = json!({"match": [{"field": "author", "value": "Jane Austen"}]});
    ruled(&f, &ann, "email", rules).await;
    automatic(&f, &ann, "email", true).await;
    let mine = listed_book(&f, &ann, "Emma", "Jane Austen", None, &[]).await;
    listed_book(&f, &ann, "Dracula", "Bram Stoker", None, &[]).await;
    for _ in 0..2 {
        sweep(&f).await.unwrap();
    }
    assert_eq!(mails.lock().unwrap().len(), 1);
    let queue = status_of(&f, &ann).await["queue"].clone();
    assert_eq!(queue.as_array().unwrap().len(), 1, "{queue}");
    assert_eq!(queue[0]["bookId"], mine);
}

#[tokio::test]
async fn the_rules_of_two_users_never_touch_each_other() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (anns_target, anns) = reader(&f, &ann, "Ann's", "koreader").await;
    let (mias_target, mias) = reader(&f, &mia, "Mia's", "koreader").await;
    let first = listed_book(&f, &ann, "First", "A", None, &["x"]).await;
    let second = listed_book(&f, &ann, "Second", "B", None, &["x"]).await;
    ruled(&f, &ann, &anns_target, json!({"keep": 1})).await;
    let b = json!({"match": [{"field": "author", "value": "B"}], "keep": 1});
    ruled(&f, &mia, &mias_target, b).await;
    automatic(&f, &ann, &anns_target, true).await;
    automatic(&f, &mia, &mias_target, true).await;
    assert_eq!(waiting(&f, &anns).await, [first]);
    assert_eq!(waiting(&f, &mias).await, [second]);
    finish(&f, &mia, first).await;
    assert_eq!(waiting(&f, &anns).await, [first]);
    finish(&f, &ann, first).await;
    assert_eq!(waiting(&f, &anns).await, [first, second]);
    assert_eq!(waiting(&f, &mias).await, [second]);
    assert!(status_of(&f, &mia).await["devices"][0]["rules"]["match"][0].is_object());
    assert_eq!(status_of(&f, &ann).await["devices"][0]["rules"]["match"], json!([]));
}

#[tokio::test]
async fn a_removed_sent_file_leaves_the_list_and_can_be_kept_again() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let dune = add_book(&f, "Dune.epub").await;
    let other = listed_book(&f, &ann, "Other", "A", None, &[]).await;
    let both = json!({"ids": [dune, other], "target": target});
    asked(&f, &ann, "kindle_send", both).await;
    fetched(&f, &token, dune).await;
    fetched(&f, &token, other).await;
    let files = json!([
        {"path": "Dune.epub", "size": 1, "modified": 1, "book": dune},
        {"path": "Other.epub", "size": 2, "modified": 2, "book": other},
    ]);
    report_files(&f, &token, &files, false).await;
    holds(&f, &token, &[dune, other]).await;

    let ask = |paths: Value, remove: bool| json!({"target": target, "paths": paths, "remove": remove});
    asked(&f, &ann, "kindle_remove_files", ask(json!(["Dune.epub"]), true)).await;
    let args = json!({"target": target, "bookId": other});
    asked(&f, &ann, "kindle_remove_from_device", args).await;
    let listed = device_files(&f, &ann, &target).await;
    assert_eq!(row(&listed, "Dune.epub")["removing"], true);
    assert_eq!(row(&listed, "Other.epub")["removing"], true);

    asked(
        &f,
        &ann,
        "kindle_remove_files",
        ask(json!(["Dune.epub", "Other.epub"]), false),
    )
    .await;
    let listed = device_files(&f, &ann, &target).await;
    assert_eq!(row(&listed, "Dune.epub")["removing"], false);
    assert_eq!(row(&listed, "Other.epub")["removing"], false);
    assert_eq!(holds(&f, &token, &[dune, other]).await, json!([]));

    asked(&f, &ann, "kindle_remove_files", ask(json!(["Dune.epub"]), true)).await;
    assert_eq!(holds(&f, &token, &[dune, other]).await, json!([dune]));
    let gone = json!([{"path": "Other.epub", "size": 2, "modified": 2, "book": other}]);
    report_files(&f, &token, &gone, false).await;
    holds(&f, &token, &[other]).await;
    let queue = status_of(&f, &ann).await["queue"].clone();
    assert_eq!(queue.as_array().unwrap().len(), 1, "{queue}");
    assert_eq!(queue[0]["bookId"], other);
}

#[tokio::test]
async fn a_pending_removal_never_reaches_the_readers_own_copy() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let dune = add_book(&f, "Dune.epub").await;
    let sent = json!({"path": "Sent/Dune.epub", "size": 1, "modified": 1, "book": dune});
    let own = json!({"path": "Own/Dune.epub", "size": 2, "modified": 2,
                     "title": "Dune: Messiah", "authors": "Frank Herbert"});
    let both = json!([sent, own]);
    let left = json!([own]);
    let send_and_fetch = async || {
        asked(&f, &ann, "kindle_send", json!({"ids": [dune], "target": target})).await;
        assert_eq!(waiting(&f, &token).await, [dune]);
        fetched(&f, &token, dune).await;
        assert_eq!(report_files(&f, &token, &both, false).await["links"], json!([]));
        assert_eq!(holds(&f, &token, &[dune]).await, json!([]));
    };
    for by_file in [false, true] {
        send_and_fetch().await;
        if by_file {
            let args = json!({"target": target, "paths": ["Sent/Dune.epub"], "remove": true});
            asked(&f, &ann, "kindle_remove_files", args).await;
        } else {
            let args = json!({"target": target, "bookId": dune});
            asked(&f, &ann, "kindle_remove_from_device", args).await;
        }
        let answer = report_files(&f, &token, &left, false).await;
        assert_eq!(answer["links"], json!([]), "{answer}");
        assert_eq!(answer["remove"], json!([]), "{answer}");
        assert_eq!(holds(&f, &token, &[]).await, json!([]));
        let listed = device_files(&f, &ann, &target).await;
        assert_eq!(row(&listed, "Own/Dune.epub")["removing"], false);
        let status = status_of(&f, &ann).await;
        assert_eq!(status["queue"], json!([]));
        let answer = report_files(&f, &token, &left, false).await;
        assert_eq!(answer["links"], json!([{"path": "Own/Dune.epub", "book": dune}]));
        assert_eq!(answer["remove"], json!([]), "{answer}");
        assert_eq!(holds(&f, &token, &[dune]).await, json!([]));
        holds(&f, &token, &[]).await;
        report_files(&f, &token, &json!([]), false).await;
    }
}

#[tokio::test]
async fn a_device_browses_searches_and_picks_from_the_library() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (_, token) = reader(&f, &ann, "Libra", "koreader").await;
    let (_, mias) = reader(&f, &mia, "Mia's", "koreader").await;
    let saga = Some(("Dune", 1.0));
    let dune = listed_book(&f, &ann, "Dune", "Frank Herbert", saga, &["Sci & Fi"]).await;
    let saga = Some(("Dune", 2.0));
    let messiah = listed_book(&f, &ann, "Messiah", "Frank Herbert", saga, &[]).await;
    let emma = listed_book(&f, &ann, "Emma", "Jane Austen", None, &["Romance"]).await;
    let about = "<p>Spice &amp; sand.</p><p>Second<br>line</p>";
    let patch = json!({"publisher": "Chilton", "pubdate": "1965-08-01", "comments": about});
    patched(&f, &ann, dune, patch).await;

    let get_from = async |token: &str, path: &str| {
        let uri = format!("/api/device/library{path}");
        let reply = send(&f.app, bearer("GET", &uri, token)).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}");
        assert_eq!(reply.header(header::CACHE_CONTROL), "no-store", "{path}");
        reply.json()
    };
    let ids = |found: &Value| -> Vec<i64> {
        found["books"]
            .as_array()
            .unwrap()
            .iter()
            .map(|book| book["id"].as_i64().unwrap())
            .collect()
    };
    for (query, expected) in [
        ("", vec![dune, emma, messiah]),
        ("?view=all", vec![dune, emma, messiah]),
        ("?view=new", vec![emma, messiah, dune]),
        ("?view=author&value=frank%20herbert", vec![dune, messiah]),
        ("?view=series&value=Dune", vec![dune, messiah]),
        ("?view=tag&value=Sci%20%26%20Fi", vec![dune]),
        ("?view=tag&value=none", vec![]),
        ("?q=austen", vec![emma]),
        ("?view=nonsense&q=herbert", vec![dune, messiah]),
    ] {
        assert_eq!(ids(&get_from(&token, query).await), expected, "{query}");
    }
    for bad in ["?view=nonsense", "/groups", "/groups?by=publisher"] {
        let uri = format!("/api/device/library{bad}");
        let reply = send(&f.app, bearer("GET", &uri, &token)).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{bad}");
    }

    let first = get_from(&token, "").await;
    let size = first["books"][0]["size"].as_i64().unwrap();
    assert!(size > 0);
    assert_eq!(
        first["books"][0],
        json!({"id": dune, "title": "Dune", "authors": ["Frank Herbert"], "series": "Dune",
               "index": 1.0, "format": "EPUB", "size": size, "onDevice": false,
               "waiting": false, "finished": false, "progress": null})
    );
    assert!(first["books"][1]["index"].is_null());

    let uri = format!("/api/device/library/{dune}/send");
    let sent = send(&f.app, bearer("POST", &uri, &token)).await;
    assert_eq!(sent.status, StatusCode::NO_CONTENT);
    assert_eq!(waiting(&f, &token).await, [dune]);
    assert_eq!(get_from(&token, "").await["books"][0]["waiting"], true);
    assert_eq!(get_from(&mias, "").await["books"][0]["waiting"], false);
    fetched(&f, &token, dune).await;
    holds(&f, &token, &[dune]).await;
    let uri = format!("/api/device/books/{dune}/progress");
    let put = send(&f.app, device("PUT", &uri, &token, json!({"fraction": 0.5}))).await;
    assert!(put.status.is_success(), "{}", put.status);
    finish(&f, &ann, emma).await;
    let mine = get_from(&token, "").await;
    assert_eq!(mine["books"][0]["onDevice"], true);
    assert_eq!(mine["books"][0]["waiting"], false);
    assert_eq!(mine["books"][0]["progress"], 0.5);
    assert_eq!(mine["books"][0]["finished"], false);
    assert_eq!(mine["books"][1]["finished"], true);
    let hers = get_from(&mias, "").await;
    assert_eq!(hers["books"][0]["onDevice"], false);
    assert!(hers["books"][0]["progress"].is_null());
    assert_eq!(hers["books"][1]["finished"], false);

    let one = get_from(&token, &format!("/{dune}")).await;
    assert_eq!(one["title"], "Dune");
    assert_eq!(one["onDevice"], true);
    assert_eq!(one["tags"], json!(["Sci & Fi"]));
    assert_eq!(one["publisher"], "Chilton");
    assert_eq!(one["published"], "1965-08-01");
    assert_eq!(one["description"], "Spice & sand.\n\nSecond\nline");
    let bare = get_from(&token, &format!("/{emma}")).await;
    assert!(bare["publisher"].is_null(), "{bare}");
    assert!(bare["published"].is_null(), "{bare}");
    assert!(bare["description"].is_null(), "{bare}");
    for (method, path) in [("GET", "/999"), ("GET", "/x"), ("POST", "/999/send")] {
        let uri = format!("/api/device/library{path}");
        let reply = send(&f.app, bearer(method, &uri, &token)).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{method} {path}");
    }

    assert_eq!(
        get_from(&token, "/groups?by=author").await,
        json!({"groups": [{"name": "Frank Herbert", "count": 2}, {"name": "Jane Austen", "count": 1}],
               "page": 1, "pages": 1, "total": 2})
    );
    assert_eq!(
        get_from(&token, "/groups?by=series").await["groups"],
        json!([{"name": "Dune", "count": 2}])
    );
    let tags: Vec<String> = (0..100).map(|n| format!("t{n:03}")).collect();
    patched(&f, &ann, messiah, json!({"tags": tags})).await;
    let many = get_from(&token, "/groups?by=tag&page=2").await;
    assert_eq!((&many["page"], &many["pages"], &many["total"]), (&json!(2), &json!(2), &json!(102)));
    assert_eq!(many["groups"].as_array().unwrap().len(), 2);

    for _ in 0..49 {
        add_book(&f, "book.epub").await;
    }
    for (query, page, shown) in [("", 1, 50), ("?page=2", 2, 2), ("?page=99", 2, 2), ("?page=0", 1, 50)] {
        let found = get_from(&token, query).await;
        assert_eq!(found["page"], page, "{query}");
        assert_eq!(found["pages"], 2, "{query}");
        assert_eq!(found["total"], 52, "{query}");
        assert_eq!(found["books"].as_array().unwrap().len(), shown, "{query}");
    }
}

#[tokio::test]
async fn a_device_asks_for_the_details_of_the_books_it_holds() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (_, token) = reader(&f, &ann, "Libra", "koreader").await;
    let saga = Some(("Dune", 1.5));
    let dune = listed_book(&f, &ann, "Dune", "Frank Herbert", saga, &["Sci"]).await;
    let emma = listed_book(&f, &ann, "Emma", "Jane Austen", None, &[]).await;
    let ask = async |books: Value| {
        let body = json!({"books": books});
        send(&f.app, device("POST", "/api/device/books/meta", &token, body)).await
    };
    let reply = ask(json!([dune as f64, emma, 999])).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.header(header::CACHE_CONTROL), "no-store");
    let found = reply.json()["books"].as_array().unwrap().clone();
    assert_eq!(found.len(), 2);
    let of = |id: i64| found.iter().find(|book| book["id"] == id).unwrap().clone();
    assert_eq!(
        of(dune),
        json!({"id": dune, "title": "Dune", "author": "Frank Herbert", "series": "Dune",
               "index": 1.5, "tags": ["Sci"]})
    );
    assert_eq!(
        of(emma),
        json!({"id": emma, "title": "Emma", "author": "Jane Austen", "series": null,
               "index": null, "tags": []})
    );
    assert_eq!(ask(json!([])).await.json(), json!({"books": []}));
    let most: Vec<i64> = (1..=5000).collect();
    assert_eq!(ask(json!(most)).await.status, StatusCode::OK);
    let over: Vec<i64> = (1..=5001).collect();
    assert_eq!(ask(json!(over)).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(ask(json!("all")).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn reader_settings_take_a_files_group() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (id, token) = link_device(&f, &ann, "Libra", "koreader").await;
    let files = json!({"files": {"folders": "author_series", "collections": "both"}});
    let saved = save_profile(&f, &ann, "Tidy", files.clone()).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    let uri = format!("/api/account/devices/{id}/profile");
    let body = json!({"profile": saved.json()["id"]});
    let assigned = send(&f.app, api("PUT", &uri, &ann, body)).await;
    assert_eq!(assigned.status, StatusCode::NO_CONTENT);
    let got = send(&f.app, bearer("GET", "/api/device/settings", &token)).await;
    assert_eq!(got.json()["settings"], files);

    for folders in ["none", "author", "series"] {
        let one = json!({"files": {"folders": folders}});
        let reply = save_profile(&f, &ann, folders, one).await;
        assert_eq!(reply.status, StatusCode::OK, "{folders}");
    }
    for collections in ["none", "series", "tags"] {
        let one = json!({"files": {"collections": collections}});
        let reply = save_profile(&f, &ann, &format!("c {collections}"), one).await;
        assert_eq!(reply.status, StatusCode::OK, "{collections}");
    }
    for wrong in [
        json!({"files": {"folders": "tags"}}),
        json!({"files": {"collections": "author"}}),
        json!({"files": {"shelves": "none"}}),
        json!({"files": "none"}),
    ] {
        let reply = save_profile(&f, &ann, "Wrong", wrong.clone()).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{wrong}");
    }
}

#[tokio::test]
async fn a_device_can_forget_its_file_list_and_only_its_own() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (first, anns) = reader(&f, &ann, "Ann's", "koreader").await;
    let (second, other) = reader(&f, &ann, "Second", "koreader").await;
    let (hers, mias) = reader(&f, &mia, "Mia's", "koreader").await;
    let files = json!([{"path": "Old.mobi", "size": 1, "modified": 1}]);
    report_files(&f, &anns, &files, true).await;
    report_files(&f, &other, &files, false).await;
    report_files(&f, &mias, &files, false).await;
    let ask = json!({"target": first, "paths": ["Old.mobi"], "remove": true});
    asked(&f, &ann, "kindle_remove_files", ask).await;

    let unmarked = Request::builder()
        .method("DELETE")
        .uri("/api/device/files")
        .header(header::AUTHORIZATION, format!("Bearer {anns}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&f.app, unmarked).await.status, StatusCode::FORBIDDEN);
    let stranger = bearer("DELETE", "/api/device/files", "AAAA-AAAA-AAAA-AAAA");
    assert_eq!(send(&f.app, stranger).await.status, StatusCode::UNAUTHORIZED);
    for _ in 0..2 {
        let reply = send(&f.app, bearer("DELETE", "/api/device/files", &anns)).await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT);
    }

    assert_eq!(
        device_files(&f, &ann, &first).await,
        json!({"reported": null, "more": false, "files": []})
    );
    let status = status_of(&f, &ann).await;
    let devices = status["devices"].as_array().unwrap();
    let of = |target: &str| devices.iter().find(|d| d["target"] == target).unwrap();
    assert!(of(&first)["files"].is_null() && of(&first)["filesAt"].is_null());
    assert_eq!(of(&second)["files"], 1);
    assert_eq!(device_files(&f, &ann, &second).await["files"][0]["path"], "Old.mobi");
    assert_eq!(device_files(&f, &mia, &hers).await["files"][0]["path"], "Old.mobi");

    let again = report_files(&f, &anns, &files, false).await;
    assert_eq!(again["remove"], json!([]));
    assert_eq!(row(&device_files(&f, &ann, &first).await, "Old.mobi")["removing"], false);
}

#[tokio::test]
async fn an_access_token_sets_sending_rules_and_the_switch() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (anns, _) = reader(&f, &ann, "Ann's", "koreader").await;
    let (target, _) = reader(&f, &mia, "Mia's", "koreader").await;
    let (_, sender) = access_token(&f, &mia, &["send"]).await;
    let (_, looker) = access_token(&f, &mia, &["read"]).await;
    let set = async |token: &str, args: Value| tool(&f, token, "set_send_rules", args).await;

    let keep = json!({"target": target, "rules": {"keep": 2}});
    let (failed, why) = set(&looker, keep.clone()).await;
    assert!(failed && why.contains("send"), "{why}");
    let (failed, state) = set(&sender, keep).await;
    assert!(!failed, "{state}");
    let state: Value = serde_json::from_str(&state).unwrap();
    let rules = json!({"match": [], "keep": 2});
    assert_eq!(state, json!({"target": target, "auto": false, "rules": rules}));

    let on = json!({"target": target, "rules": {"keep": 3}, "auto": true});
    let (failed, state) = set(&sender, on).await;
    assert!(!failed, "{state}");
    let state: Value = serde_json::from_str(&state).unwrap();
    assert_eq!((&state["auto"], &state["rules"]["keep"]), (&json!(true), &json!(3)));
    let cleared = json!({"target": target, "rules": null});
    let (failed, state) = set(&sender, cleared).await;
    assert!(!failed, "{state}");
    let state: Value = serde_json::from_str(&state).unwrap();
    assert_eq!(state, json!({"target": target, "auto": true, "rules": null}));

    let odd = json!({"target": target, "rules": {"keep": 1}, "auto": "yes"});
    let (failed, why) = set(&sender, odd).await;
    assert!(failed, "{why}");
    assert!(status_of(&f, &mia).await["devices"][0]["rules"].is_null());
    let theirs = json!({"target": anns, "rules": {"keep": 1}, "auto": true});
    let (failed, why) = set(&sender, theirs).await;
    assert!(failed, "{why}");
    let status = status_of(&f, &ann).await;
    assert_eq!(status["devices"][0]["auto"], false);
    assert!(status["devices"][0]["rules"].is_null());

    add_book(&f, "book.epub").await;
    let off = json!({"target": target, "rules": {"keep": 2}, "auto": false});
    let (failed, state) = set(&sender, off).await;
    assert!(!failed, "{state}");
    let state: Value = serde_json::from_str(&state).unwrap();
    assert_eq!(state, json!({"target": target, "auto": false, "rules": rules}));
    assert_eq!(status_of(&f, &mia).await["queue"], json!([]));
    for auto in [true, false] {
        let switch = json!({"target": target, "auto": auto});
        let (failed, state) = set(&sender, switch).await;
        assert!(!failed, "{state}");
        let state: Value = serde_json::from_str(&state).unwrap();
        assert_eq!(state, json!({"target": target, "auto": auto, "rules": rules}));
    }
    let (failed, why) = set(&sender, json!({"target": target})).await;
    assert!(failed && why.contains("rules, auto or both"), "{why}");
}

fn own_copy(path: &str, title: &str, author: &str) -> Value {
    json!({"path": path, "size": 1, "modified": 1, "title": title, "authors": author})
}

#[tokio::test]
async fn a_book_just_matched_on_the_device_is_not_sent_to_it_again() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let dune = add_book(&f, "Dune.epub").await;
    let emma = listed_book(&f, &ann, "Emma", "Jane Austen", None, &[]).await;
    listed_book(&f, &ann, "Ulysses", "James Joyce", None, &[]).await;
    ruled(&f, &ann, &target, json!({"keep": 2})).await;
    automatic(&f, &ann, &target, true).await;
    let files = json!([own_copy("Own/Dune.epub", "Dune: Messiah", "Frank Herbert")]);
    let answer = report_files(&f, &token, &files, false).await;
    assert_eq!(answer["links"], json!([{"path": "Own/Dune.epub", "book": dune}]));
    holds(&f, &token, &[]).await;
    assert_eq!(waiting(&f, &token).await, [emma]);

    let (second, other) = reader(&f, &ann, "Second", "koreader").await;
    automatic(&f, &ann, &second, true).await;
    let walden = listed_book(&f, &ann, "Walden", "Henry Thoreau", None, &[]).await;
    let iliad = listed_book(&f, &ann, "Iliad", "Homer", None, &[]).await;
    let files = json!([own_copy("Walden.epub", "Walden", "Henry Thoreau")]);
    let answer = report_files(&f, &other, &files, false).await;
    assert_eq!(answer["links"], json!([{"path": "Walden.epub", "book": walden}]));
    holds(&f, &other, &[]).await;
    assert_eq!(waiting(&f, &other).await, [iliad]);
    assert_eq!(waiting(&f, &other).await, [iliad]);
}

#[tokio::test]
async fn not_this_book_lets_a_rule_send_the_real_one() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let dune = add_book(&f, "Dune.epub").await;
    let own = own_copy("Own.epub", "Dune: Messiah", "Frank Herbert");
    let mut linked = own.clone();
    linked["book"] = json!(dune);
    linked["matched"] = json!(true);
    report_files(&f, &token, &json!([own]), false).await;
    holds(&f, &token, &[dune]).await;
    ruled(&f, &ann, &target, json!({"keep": 1})).await;
    automatic(&f, &ann, &target, true).await;
    assert!(waiting(&f, &token).await.is_empty());

    let unlink = json!({"target": target, "path": "Own.epub", "link": false});
    asked(&f, &ann, "kindle_link_file", unlink).await;
    holds(&f, &token, &[dune]).await;
    let answer = report_files(&f, &token, &json!([linked]), false).await;
    assert_eq!(answer["unlink"], json!(["Own.epub"]));
    holds(&f, &token, &[]).await;
    assert_eq!(waiting(&f, &token).await, [dune]);

    let (second, other) = reader(&f, &ann, "Second", "koreader").await;
    asked(&f, &ann, "kindle_send", json!({"ids": [dune], "target": second})).await;
    fetched(&f, &other, dune).await;
    holds(&f, &other, &[dune]).await;
    let args = json!({"target": second, "bookId": dune});
    asked(&f, &ann, "kindle_remove_from_device", args).await;
    holds(&f, &other, &[]).await;
    let answer = report_files(&f, &other, &json!([own]), false).await;
    assert_eq!(answer["links"], json!([{"path": "Own.epub", "book": dune}]));
    let unlink = json!({"target": second, "path": "Own.epub", "link": false});
    asked(&f, &ann, "kindle_link_file", unlink).await;
    report_files(&f, &other, &json!([linked]), false).await;
    holds(&f, &other, &[]).await;
    ruled(&f, &ann, &second, json!({"keep": 1})).await;
    automatic(&f, &ann, &second, true).await;
    assert!(waiting(&f, &other).await.is_empty());
}

#[tokio::test]
async fn a_book_the_device_holds_elsewhere_does_not_match_another_file() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (target, token) = reader(&f, &ann, "Libra", "koreader").await;
    let dune = add_book(&f, "Dune.epub").await;
    let files = json!([own_copy("Own.epub", "Dune: Messiah", "Frank Herbert")]);
    let link = json!([{"path": "Own.epub", "book": dune}]);
    for _ in 0..2 {
        let answer = report_files(&f, &token, &files, false).await;
        assert_eq!(answer["links"], link);
        holds(&f, &token, &[dune]).await;
        let listed = device_files(&f, &ann, &target).await;
        assert_eq!(row(&listed, "Own.epub")["source"], "matched");
    }

    let (second, other) = reader(&f, &ann, "Second", "koreader").await;
    asked(&f, &ann, "kindle_send", json!({"ids": [dune], "target": second})).await;
    fetched(&f, &other, dune).await;
    holds(&f, &other, &[dune]).await;
    let answer = report_files(&f, &other, &files, false).await;
    assert_eq!(answer["links"], json!([]));
    let listed = device_files(&f, &ann, &second).await;
    assert!(row(&listed, "Own.epub")["source"].is_null(), "{listed}");
    holds(&f, &other, &[]).await;
    assert_eq!(report_files(&f, &other, &files, false).await["links"], link);
}

fn jpeg() -> Vec<u8> {
    let mut data = b"\xff\xd8\xff".to_vec();
    data.extend_from_slice(&[9; 64]);
    data
}

fn sha256(data: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn put_screen(f: &Fixture, token: &str, kind: &str, size: &str, data: Vec<u8>) -> Reply {
    let request = Request::put(format!("/api/device/screens/{kind}{size}"))
        .header("x-shelfmark", "1")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(data))
        .unwrap();
    send(&f.app, request).await
}

async fn captured(f: &Fixture, token: &str, kind: &str, data: Vec<u8>) -> StatusCode {
    put_screen(f, token, kind, "?width=1236&height=1648", data)
        .await
        .status
}

async fn told(f: &Fixture, token: &str, look: &Value) -> Value {
    let request = device("POST", "/api/device/look", token, look.clone());
    let reply = send(&f.app, request).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    assert_eq!(reply.header(header::CACHE_CONTROL), "no-store");
    reply.json()
}

async fn listed(f: &Fixture, token: &str, catalogue: Value) {
    let request = device("POST", "/api/device/catalogue", token, catalogue);
    assert_eq!(send(&f.app, request).await.status, StatusCode::NO_CONTENT);
}

async fn seen(f: &Fixture, cookie: &str, device: i64, what: &str) -> Value {
    let uri = format!("/api/account/devices/{device}/{what}");
    let reply = send(&f.app, get(&uri, Some(cookie))).await;
    assert_eq!(reply.status, StatusCode::OK, "{uri}");
    assert_eq!(reply.header(header::CACHE_CONTROL), "no-store");
    reply.json()
}

fn full_look() -> Value {
    json!({
        "screen": {"width": 1236, "height": 1648, "scale": 2.06, "color": false, "light": true, "warmth": true},
        "settings": {
            "sleep": {"show": "wallpaper", "wallpaper": 3, "message": "highlight", "background": "black", "fit": "stretch"},
            "library": {"flat": false, "sort": "percent_unopened_first", "reverse": true, "hidden": false, "unsupported": false, "view": "mosaic_image"},
            "reading": {"font": "Noto Serif", "size": 22.5, "spacing": 100, "margin": 10, "night": false, "clock12": true},
            "device": {"suspend": 15, "light": 20, "warmth": 0, "language": "de_CH"},
            "files": {"folders": "author_series", "collections": "both"},
            "dictionaries": {"use": [{"name": "Wide", "catalogue": {"from": "eng", "to": "deu"}}, {"name": "Own "}], "fuzzy": true},
        },
        "sleep": {"container": "banner", "position": 80, "alpha": 60, "around": "white", "stretch": 8, "message": "Dune\nFrank Herbert"},
        "browser": {"columns": 4, "rows": 2, "lines": null, "plainLines": 12, "title": "Home", "mixed": true, "progress": false},
        "book": {"id": 12, "title": "Dune", "authors": "Frank Herbert", "series": null, "pages": 310, "page": 42, "fraction": 0.13, "status": "reading"},
        "fonts": ["Noto Sans", "Noto Serif"],
        "dictionaries": [
            {"name": "Wide", "language": "en-de", "words": 12345, "enabled": true, "catalogue": {"name": "Wide", "from": "eng", "to": "deu"}},
            {"name": "Own ", "language": null, "words": null, "enabled": false, "catalogue": null},
        ],
    })
}

#[tokio::test]
async fn a_devices_look_and_screens_are_shown_only_to_its_owner() {
    let f = fixture(password, 1 << 20);
    let book = add_book(&f, "Dune.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (anns_id, anns) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (mias_id, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let nothing = json!({"at": null, "look": null, "screens": {}, "highlight": null});
    assert_eq!(seen(&f, &ann, anns_id, "look").await, nothing);

    assert_eq!(
        told(&f, &anns, &full_look()).await,
        json!({"catalogue": true, "screens": {}})
    );
    assert_eq!(
        captured(&f, &anns, "sleep", png()).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        captured(&f, &anns, "browser", png()).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        captured(&f, &anns, "browser", jpeg()).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        told(&f, &anns, &full_look()).await["screens"],
        json!({"sleep": sha256(&png()), "browser": sha256(&jpeg())})
    );
    assert_eq!(told(&f, &mias, &json!({})).await["screens"], json!({}));

    let highlights = json!({"annotations": [{
        "datetime": "2026-12-14 10:11:12",
        "created": 1_797_243_072,
        "position": "/body/DocFragment[2]",
        "cfi": "epubcfi(/6/4!/4/8,/1:0,/1:12)",
        "text": "fear is the mind-killer",
    }]});
    let uri = format!("/api/device/books/{book}/annotations");
    let saved = send(&f.app, device("POST", &uri, &anns, highlights)).await;
    assert_eq!(saved.status, StatusCode::OK);

    let got = seen(&f, &ann, anns_id, "look").await;
    assert_eq!(got["look"], full_look());
    assert!(got["at"].as_i64().unwrap() > 1_700_000_000_000);
    assert_eq!(
        got["highlight"],
        json!({"text": "fear is the mind-killer", "title": "Dune: Messiah", "author": "Frank Herbert"})
    );
    let sleep = &got["screens"]["sleep"];
    assert!(sleep["at"].as_i64().unwrap() >= got["at"].as_i64().unwrap() - 60_000);
    assert_eq!(
        (&sleep["width"], &sleep["height"]),
        (&json!(1236), &json!(1648))
    );
    assert_eq!(sleep["sha256"], sha256(&png()));
    assert_eq!(got["screens"].as_object().unwrap().len(), 2);

    let others = seen(&f, &mia, mias_id, "look").await;
    assert_eq!(others["screens"], json!({}));
    assert_eq!(others["highlight"], Value::Null);
    assert!(
        others["look"]
            .as_object()
            .unwrap()
            .values()
            .all(Value::is_null)
    );

    let shot = format!(
        "/api/account/devices/{anns_id}/screens/browser?v={}",
        sha256(&jpeg())
    );
    let picture = send(&f.app, get(&shot, Some(&ann))).await;
    assert_eq!(picture.status, StatusCode::OK);
    assert_eq!(picture.header(header::CONTENT_TYPE), "image/jpeg");
    assert_eq!(
        picture.header(header::CACHE_CONTROL),
        "private, max-age=31536000, immutable"
    );
    assert_eq!(picture.body, jpeg());

    for uri in [
        format!("/api/account/devices/{anns_id}/look"),
        format!("/api/account/devices/{anns_id}/screens/sleep"),
        format!("/api/account/devices/{anns_id}/shelf"),
        format!("/api/account/devices/{anns_id}/catalogue"),
    ] {
        assert_eq!(
            send(&f.app, get(&uri, Some(&mia))).await.status,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
        assert_eq!(
            send(&f.app, get(&uri, None)).await.status,
            StatusCode::UNAUTHORIZED,
            "{uri}"
        );
        let token = send(&f.app, bearer("GET", &uri, &anns)).await;
        assert_eq!(token.status, StatusCode::UNAUTHORIZED, "{uri}");
    }
    for what in ["look", "screens/sleep", "shelf", "catalogue"] {
        let uri = format!("/api/account/devices/{}/{what}", mias_id + 100);
        assert_eq!(
            send(&f.app, get(&uri, Some(&ann))).await.status,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
    for kind in ["page", "cover"] {
        let uri = format!("/api/account/devices/{anns_id}/screens/{kind}");
        assert_eq!(
            send(&f.app, get(&uri, Some(&ann))).await.status,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
    let session = send(&f.app, api("POST", "/api/device/look", &ann, full_look())).await;
    assert_eq!(session.status, StatusCode::UNAUTHORIZED);

    let forgotten = send(&f.app, bearer("DELETE", "/api/device/screens", &mias)).await;
    assert_eq!(forgotten.status, StatusCode::NO_CONTENT);
    assert_eq!(
        seen(&f, &ann, anns_id, "look").await["screens"]
            .as_object()
            .unwrap()
            .len(),
        2
    );
    listed(&f, &anns, json!({"koreader": "v1", "dictionaries": []})).await;
    let forgotten = send(&f.app, bearer("DELETE", "/api/device/screens", &anns)).await;
    assert_eq!(forgotten.status, StatusCode::NO_CONTENT);
    let after = seen(&f, &ann, anns_id, "look").await;
    assert_eq!(
        (&after["at"], &after["look"], &after["screens"]),
        (&Value::Null, &Value::Null, &json!({}))
    );
    assert_eq!(
        seen(&f, &ann, anns_id, "catalogue").await["koreader"],
        Value::Null
    );
    assert_eq!(
        send(&f.app, get(&shot, Some(&ann))).await.status,
        StatusCode::NOT_FOUND
    );

    told(&f, &anns, &full_look()).await;
    let one = format!("/api/account/devices/{anns_id}");
    let renewed = send(
        &f.app,
        api("POST", &format!("{one}/token"), &ann, json!({})),
    )
    .await;
    assert_eq!(renewed.status, StatusCode::OK);
    assert_eq!(seen(&f, &ann, anns_id, "look").await["look"], full_look());
    let removed = send(&f.app, api("DELETE", &one, &ann, json!({}))).await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    let gone = send(&f.app, get(&format!("{one}/look"), Some(&ann))).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    assert_eq!(f.accounts.device_look(1, anns_id).unwrap(), None);
}

#[tokio::test]
async fn screens_are_png_or_jpeg_of_a_sensible_size() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, kindle) = link_device(&f, &ann, "Kindle", "kindle").await;

    for data in [
        b"just text".to_vec(),
        b"GIF89a-and-more".to_vec(),
        Vec::new(),
    ] {
        assert_eq!(
            captured(&f, &token, "sleep", data).await,
            StatusCode::BAD_REQUEST
        );
    }
    let mut large = png();
    large.resize(shelfmark_accounts::MAX_SCREEN, 1);
    assert_eq!(
        captured(&f, &token, "page", large.clone()).await,
        StatusCode::NO_CONTENT
    );
    large.push(1);
    assert_eq!(
        captured(&f, &token, "status", large).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    for size in [
        "",
        "?width=1236",
        "?width=0&height=1648",
        "?width=1236&height=10001",
        "?width=a&height=1",
    ] {
        let reply = put_screen(&f, &token, "sleep", size, png()).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{size}");
    }
    assert_eq!(
        captured(&f, &token, "cover", png()).await,
        StatusCode::NOT_FOUND
    );
    let screens = seen(&f, &ann, id, "look").await["screens"].clone();
    assert_eq!(
        screens.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["page"]
    );

    let unsigned = Request::put("/api/device/screens/sleep?width=1&height=1")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(png()))
        .unwrap();
    assert_eq!(send(&f.app, unsigned).await.status, StatusCode::FORBIDDEN);

    assert_eq!(
        captured(&f, &kindle, "sleep", png()).await,
        StatusCode::NOT_FOUND
    );
    for request in [
        device("POST", "/api/device/look", &kindle, json!({})),
        device("POST", "/api/device/catalogue", &kindle, json!({})),
        bearer("DELETE", "/api/device/screens", &kindle),
    ] {
        assert_eq!(send(&f.app, request).await.status, StatusCode::NOT_FOUND);
    }
}

#[tokio::test]
async fn junk_in_a_reported_look_is_dropped_or_clamped_and_never_refused() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;

    told(&f, &token, &json!({
        "screen": {"width": 1e9, "height": 600.0, "color": "yes", "dpi": 300},
        "settings": {
            "sleep": {"show": "own", "wallpaper": -4, "message": "shout", "text": " ", "background": 3, "fit": "cover"},
            "library": {"flat": "true", "sort": "shuffled", "view": ["classic"], "extra": true},
            "reading": {"font": "x".repeat(200), "size": 90, "spacing": 12.4, "margin": -1, "night": 1},
            "device": {"suspend": 0, "light": 250, "warmth": 33.6, "language": "../etc"},
            "files": [],
            "dictionaries": {"use": [
                {"name": "A\u{7}", "catalogue": {"from": "english", "to": "deu"}},
                {"name": "A"},
                {"name": ""},
                "B",
                {"catalogue": {"from": "eng", "to": "deu"}},
                {"name": "C", "catalogue": {"from": "eng", "to": "de", "name": "C"}, "extra": 1},
            ], "fuzzy": "yes"},
            "secrets": {"token": "x"},
        },
        "sleep": {"container": "bubble", "position": 400, "alpha": -5, "around": 7, "stretch": "8", "message": 12},
        "browser": {"columns": 0, "rows": 99, "lines": 7.0, "plainLines": "many", "title": "t".repeat(900)},
        "book": {"id": 1.5, "title": "a\u{0}b", "authors": "Ann\nMia", "series": 4, "pages": -3, "page": "9", "fraction": 7, "status": "lost"},
        "fonts": (0..700).map(|n| format!("Font {n}")).chain([String::new()]).collect::<Vec<_>>(),
        "dictionaries": [
            {"name": "A", "language": 5, "words": -1, "enabled": "no", "catalogue": {"from": "eng", "to": "deu"}},
            {"language": "en"},
            5,
        ],
        "unknown": {"deep": [1, 2, 3]},
    })).await;
    let look = seen(&f, &ann, id, "look").await["look"].clone();
    assert_eq!(
        look["screen"],
        json!({"width": 10000, "height": 600, "scale": 1.0, "color": false, "light": false, "warmth": false})
    );
    assert_eq!(
        look["settings"],
        json!({
            "sleep": {"show": "own"},
            "reading": {"font": "x".repeat(64), "size": 44.0, "spacing": 70},
            "device": {"light": 100, "warmth": 34},
            "dictionaries": {"use": [{"name": "A"}, {"name": "C", "catalogue": {"from": "eng", "to": "de"}}]},
        })
    );
    assert_eq!(
        look["sleep"],
        json!({"container": "box", "position": 100, "alpha": 0, "around": "none", "stretch": null, "message": null})
    );
    assert_eq!(
        look["browser"],
        json!({"columns": 1, "rows": 10, "lines": 7, "plainLines": 14, "title": "t".repeat(500), "mixed": false, "progress": true})
    );
    assert_eq!(
        look["book"],
        json!({"id": null, "title": "ab", "authors": "Ann, Mia", "series": null, "pages": 0, "page": null, "fraction": 1.0, "status": null})
    );
    assert_eq!(look["fonts"].as_array().unwrap().len(), 500);
    assert_eq!(
        look["dictionaries"],
        json!([{"name": "A", "language": null, "words": null, "enabled": true, "catalogue": null}])
    );
    let mut keys: Vec<&String> = look.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "book",
            "browser",
            "dictionaries",
            "fonts",
            "screen",
            "settings",
            "sleep"
        ]
    );

    told(
        &f,
        &token,
        &json!({"screen": {"width": 1}, "settings": [], "fonts": {}, "sleep": null, "book": []}),
    )
    .await;
    let look = seen(&f, &ann, id, "look").await["look"].clone();
    assert!(
        look.as_object().unwrap().values().all(Value::is_null),
        "{look}"
    );

    for body in ["", "[1]", "not json"] {
        let request = Request::post("/api/device/look")
            .header("x-shelfmark", "1")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from(body))
            .unwrap();
        assert_eq!(
            send(&f.app, request).await.status,
            StatusCode::BAD_REQUEST,
            "{body}"
        );
    }
    let huge = json!({"fonts": ["x".repeat(1 << 20)]});
    for uri in ["/api/device/look", "/api/device/catalogue"] {
        let request = device("POST", uri, &token, huge.clone());
        assert_eq!(
            send(&f.app, request).await.status,
            StatusCode::PAYLOAD_TOO_LARGE,
            "{uri}"
        );
    }
}

#[tokio::test]
async fn the_dictionary_catalogue_is_asked_for_once_per_koreader_version() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let runs = async |version: &str| {
        let state = json!({"koreader": version, "plugin": 9});
        let reply = send(&f.app, device("POST", "/api/device/state", &token, state)).await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT);
    };
    let wanted = async || told(&f, &token, &json!({})).await["catalogue"].clone();

    assert_eq!(
        seen(&f, &ann, id, "catalogue").await,
        json!({"koreader": null, "dictionaries": []})
    );
    runs("v2026.07.1").await;
    assert_eq!(wanted().await, true);
    listed(&f, &token, json!({"koreader": "v2026.07.1", "dictionaries": [
        {"name": "English-German", "from": "eng", "to": "deu", "words": 1234, "license": "CC", "url": "http://x"},
        {"name": "Plain", "from": "en", "to": "fr"},
        {"name": "", "from": "eng", "to": "deu"},
        {"name": "No target", "from": "eng"},
        {"name": "Words", "from": "eng", "to": "../x"},
    ]})).await;
    assert_eq!(wanted().await, false);
    assert_eq!(
        seen(&f, &ann, id, "catalogue").await,
        json!({"koreader": "v2026.07.1", "dictionaries": [
            {"name": "English-German", "from": "eng", "to": "deu", "words": 1234, "license": "CC"},
            {"name": "Plain", "from": "en", "to": "fr", "words": null, "license": null},
        ]})
    );
    runs("v2026.08").await;
    assert_eq!(wanted().await, true);
    let many: Vec<Value> = (0..2100)
        .map(|n| json!({"name": format!("D{n}"), "from": "eng", "to": "deu"}))
        .collect();
    listed(
        &f,
        &token,
        json!({"koreader": "v2026.08", "dictionaries": many}),
    )
    .await;
    assert_eq!(wanted().await, false);
    let got = seen(&f, &ann, id, "catalogue").await;
    assert_eq!(got["dictionaries"].as_array().unwrap().len(), 2000);
    listed(&f, &token, json!({})).await;
    assert_eq!(
        seen(&f, &ann, id, "catalogue").await,
        json!({"koreader": null, "dictionaries": []})
    );
}

#[tokio::test]
async fn the_shelf_joins_the_listed_files_with_the_library_and_the_readers_state() {
    let f = fixture(password, 1 << 20);
    let dune = add_book(&f, "Dune.epub").await;
    let emma = add_book(&f, "Emma.epub").await;
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    retitle(&f, &ann, emma, "Emma", "Jane Austen").await;
    let patch = json!({"series": "Dune", "seriesIndex": 2.0, "tags": ["Fiction"]});
    let patched = rpc(
        &f.app,
        &ann,
        "update_book",
        json!({"id": dune, "patch": patch}),
    )
    .await;
    assert_eq!(patched.status, StatusCode::OK, "{:?}", patched.json());
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    assert_eq!(
        seen(&f, &ann, id, "shelf").await,
        json!({"files": [], "more": false})
    );

    let files = json!([
        {"path": "Sub/dune.epub", "size": 10, "modified": 100, "title": "Dune: Messiah", "authors": "Frank Herbert"},
        {"path": "Emma.epub", "size": 20, "modified": 101, "title": "Old title", "authors": "Old", "book": emma},
        {"path": "loose.pdf", "size": 30, "modified": 102, "title": "Loose Pages", "authors": "Ann\nMia"},
        {"path": "a.cbz", "size": 40, "modified": 103},
    ]);
    report_files(&f, &token, &files, true).await;
    for (token, fraction) in [(&token, 0.4), (&mias, 0.9)] {
        let uri = format!("/api/device/books/{dune}/progress");
        let put = send(
            &f.app,
            device("PUT", &uri, token, json!({"fraction": fraction})),
        )
        .await;
        assert_eq!(put.status, StatusCode::OK);
    }
    for (book, status) in [(dune, "reading"), (emma, "read")] {
        let set = json!({"id": book, "status": status, "rating": null});
        assert_eq!(
            rpc(&f.app, &ann, "set_book_status", set).await.status,
            StatusCode::OK
        );
    }

    let cbz = json!({"path": "a.cbz", "size": 40, "modified": 103, "title": null, "authors": null,
        "series": null, "seriesIndex": null, "tags": [], "bookId": null, "sent": false,
        "fraction": null, "status": null});
    let sent = json!({"path": "Emma.epub", "size": 20, "modified": 101, "title": "Emma",
        "authors": "Jane Austen", "series": null, "seriesIndex": null, "tags": [], "bookId": emma,
        "sent": true, "fraction": null, "status": "complete"});
    let loose = json!({"path": "loose.pdf", "size": 30, "modified": 102, "title": "Loose Pages",
        "authors": "Ann, Mia", "series": null, "seriesIndex": null, "tags": [], "bookId": null,
        "sent": false, "fraction": null, "status": null});
    let matched = json!({"path": "Sub/dune.epub", "size": 10, "modified": 100, "title": "Dune: Messiah",
        "authors": "Frank Herbert", "series": "Dune", "seriesIndex": 2.0, "tags": ["Fiction"],
        "bookId": dune, "sent": false, "fraction": 0.4, "status": "reading"});
    assert_eq!(
        seen(&f, &ann, id, "shelf").await,
        json!({"files": [cbz, sent, loose, matched], "more": true})
    );

    let want = json!({"id": emma, "status": "want", "rating": null});
    assert_eq!(
        rpc(&f.app, &ann, "set_book_status", want).await.status,
        StatusCode::OK
    );
    let unlink = json!({"target": format!("device:{id}"), "path": "Sub/dune.epub", "link": false});
    assert_eq!(
        rpc(&f.app, &ann, "kindle_link_file", unlink).await.status,
        StatusCode::OK
    );
    report_files(&f, &token, &files, false).await;
    let shelf = seen(&f, &ann, id, "shelf").await;
    assert_eq!(shelf["more"], false);
    assert_eq!(row(&shelf, "Emma.epub")["status"], Value::Null);
    let unlinked = row(&shelf, "Sub/dune.epub");
    assert_eq!(unlinked["bookId"], Value::Null);
    assert_eq!(unlinked["title"], "Dune: Messiah");
    assert_eq!(unlinked["authors"], "Frank Herbert");
    assert_eq!(
        (&unlinked["series"], &unlinked["tags"]),
        (&Value::Null, &json!([]))
    );
    assert_eq!(
        (&unlinked["fraction"], &unlinked["status"]),
        (&Value::Null, &Value::Null)
    );
}

#[tokio::test]
async fn dictionaries_are_a_group_of_reader_settings() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let named = |count: usize| {
        (0..count)
            .map(|n| json!({"name": format!("D{n}")}))
            .collect::<Vec<_>>()
    };
    let dictionaries = json!({
        "use": [{"name": "English-German", "catalogue": {"from": "eng", "to": "deu"}}, {"name": "x".repeat(200)}],
        "fuzzy": false,
    });
    let saved = save_profile(&f, &ann, "Words", json!({"dictionaries": dictionaries})).await;
    assert_eq!(saved.status, StatusCode::OK, "{:?}", saved.json());
    assert_eq!(
        saved.json()["settings"],
        json!({"dictionaries": dictionaries})
    );
    let profile = saved.json()["id"].as_i64().unwrap();
    for fine in [
        json!({"use": named(50)}),
        json!({"use": named(1)}),
        json!({"fuzzy": true}),
        json!({}),
    ] {
        let reply = save_profile(&f, &ann, "Fine", json!({"dictionaries": fine})).await;
        assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json());
    }
    for wrong in [
        json!({"use": []}),
        json!({"use": named(51)}),
        json!({"use": [{"name": "A"}, {"name": "A"}]}),
        json!({"use": [{"name": ""}]}),
        json!({"use": [{"name": "x".repeat(201)}]}),
        json!({"use": [{"name": "a\nb"}]}),
        json!({"use": [{"name": "A", "catalogue": {"from": "english", "to": "deu"}}]}),
        json!({"use": [{"name": "A", "catalogue": {"from": "eng", "to": "d1"}}]}),
        json!({"use": [{"name": "A", "catalogue": {"from": "eng"}}]}),
        json!({"use": [{"name": "A", "catalogue": {"from": "eng", "to": "deu", "url": "http://x"}}]}),
        json!({"use": [{"name": "A", "url": "http://x"}]}),
        json!({"use": ["A"], "fuzzy": true}),
        json!({"fuzzy": "yes"}),
        json!({"unknown": 1}),
    ] {
        let reply = save_profile(&f, &ann, "Wrong", json!({"dictionaries": wrong})).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{wrong}");
    }

    let assign = api(
        "PUT",
        &format!("/api/account/devices/{id}/profile"),
        &ann,
        json!({"profile": profile}),
    );
    assert_eq!(send(&f.app, assign).await.status, StatusCode::NO_CONTENT);
    let got = send(&f.app, bearer("GET", "/api/device/settings", &token))
        .await
        .json();
    assert_eq!(got["settings"], json!({"dictionaries": dictionaries}));
}

#[tokio::test]
async fn an_unchanged_picture_is_confirmed_by_its_hash_and_cached_only_under_it() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, other) = link_device(&f, &ann, "Other", "koreader").await;
    let (_, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let confirm = async |token: &str, kind: &str, sha256: &str| {
        let query = format!("?width=1236&height=1648&sha256={sha256}");
        put_screen(&f, token, kind, &query, Vec::new()).await.status
    };
    let shot = async || seen(&f, &ann, id, "look").await["screens"]["sleep"].clone();
    let hash = sha256(&png());

    assert_eq!(confirm(&token, "sleep", &hash).await, StatusCode::NOT_FOUND);
    assert_eq!(
        captured(&f, &token, "sleep", png()).await,
        StatusCode::NO_CONTENT
    );
    let first = shot().await;
    tokio::time::sleep(Duration::from_millis(5)).await;

    for (token, kind, sha256) in [
        (&token, "sleep", sha256(&jpeg())),
        (&token, "page", hash.clone()),
        (&token, "cover", hash.clone()),
        (&token, "sleep", String::new()),
        (&other, "sleep", hash.clone()),
        (&mias, "sleep", hash.clone()),
    ] {
        assert_eq!(
            confirm(token, kind, &sha256).await,
            StatusCode::NOT_FOUND,
            "{kind} {sha256}"
        );
    }
    assert_eq!(shot().await, first);
    assert_eq!(
        captured(&f, &token, "sleep", Vec::new()).await,
        StatusCode::BAD_REQUEST
    );

    assert_eq!(
        confirm(&token, "sleep", &hash).await,
        StatusCode::NO_CONTENT
    );
    let again = shot().await;
    assert!(again["at"].as_i64().unwrap() > first["at"].as_i64().unwrap());
    assert_eq!(again["sha256"], hash);

    let uri = format!("/api/account/devices/{id}/screens/sleep");
    let cached = async |query: &str| {
        let reply = send(&f.app, get(&format!("{uri}{query}"), Some(&ann))).await;
        assert_eq!(reply.status, StatusCode::OK, "{query}");
        (reply.header(header::CACHE_CONTROL).to_string(), reply.body)
    };
    let immutable = "private, max-age=31536000, immutable".to_string();
    assert_eq!(
        cached(&format!("?v={hash}")).await,
        (immutable.clone(), png())
    );
    for query in ["", "?v=", "?v=0000", &format!("?v={}", sha256(&jpeg()))] {
        assert_eq!(
            cached(query).await,
            ("no-store".to_string(), png()),
            "{query}"
        );
    }
    assert_eq!(
        captured(&f, &token, "sleep", jpeg()).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        cached(&format!("?v={hash}")).await,
        ("no-store".to_string(), jpeg())
    );
    assert_eq!(
        cached(&format!("?v={}", sha256(&jpeg()))).await,
        (immutable, jpeg())
    );
    assert_eq!(confirm(&token, "sleep", &hash).await, StatusCode::NOT_FOUND);
    let foreign = send(&f.app, get(&format!("{uri}?v={hash}"), Some(&mia))).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_sync_report_carries_its_steps_and_junk_in_them_is_dropped() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let steps: Vec<Value> = (0..60).map(|n| json!({"name": format!("s{n}")})).collect();
    let syncs = json!({"syncs": [
        {"at": 1_700_000_300, "ok": true, "detail": {
            "ms": 61_500.7, "plugin": 7, "battery": 250, "extra": "x",
            "steps": [
                {"name": "receive", "ms": 60_000, "requests": 3, "sent": 10, "received": 4096.0,
                 "problems": ["GET /x\u{7} answered 504", 5]},
                {"ms": 4},
                "junk",
            ],
            "books": [
                {"what": "received", "title": "Dune", "note": null},
                {"what": "progress", "title": "Moby Dick", "note": "40 %"},
                {"what": "eaten", "title": "Dune"},
                {"what": "moved"},
            ],
        }},
        {"at": 1_700_000_200, "ok": true, "detail": "none"},
        {"at": 1_700_000_100, "ok": true, "detail": {"steps": steps}},
    ]});
    let sent = send(&f.app, device("POST", "/api/device/sync", &token, syncs)).await;
    assert_eq!(sent.status, StatusCode::NO_CONTENT);
    let uri = format!("/api/account/devices/{id}/syncs");
    let kept = send(&f.app, get(&uri, Some(&ann))).await.json()["syncs"].clone();
    assert_eq!(
        kept[0]["detail"],
        json!({
            "ms": 61_500, "plugin": 7, "battery": 100,
            "steps": [{"name": "receive", "ms": 60_000, "requests": 3, "sent": 10,
                       "received": 4096, "problems": ["GET /x answered 504"]}],
            "books": [{"what": "received", "title": "Dune", "note": null},
                      {"what": "progress", "title": "Moby Dick", "note": "40 %"}],
        })
    );
    assert!(kept[1].get("detail").is_none());
    assert_eq!(kept[2]["detail"]["steps"].as_array().unwrap().len(), 40);
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["devices"][0]["lastSync"]["at"], 1_700_000_300_000i64);
    assert!(status["devices"][0]["lastSync"].get("detail").is_none());
}

#[tokio::test]
async fn device_logs_are_shown_to_their_owner_until_the_device_takes_them_back() {
    let f = fixture(password, 1 << 20);
    let ann = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let (id, token) = link_device(&f, &ann, "Ann's", "koreader").await;
    let (_, mias) = link_device(&f, &mia, "Mia's", "koreader").await;
    let (_, kindle) = link_device(&f, &ann, "Kindle", "kindle").await;
    let uri = format!("/api/account/devices/{id}/log");
    let shown = async || {
        let reply = send(&f.app, get(&uri, Some(&ann))).await;
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(reply.header(header::CACHE_CONTROL), "no-store");
        reply.json()
    };
    let report = async |body: Value| {
        send(&f.app, device("POST", "/api/device/log", &token, body))
            .await
            .status
    };
    let empty = json!({"koreader": null, "plugin": null, "at": null, "crashes": []});
    assert_eq!(shown().await, empty);

    let first = json!({
        "koreader": "one\ntwo\u{1b}[0m\u{0}",
        "plugin": "Sync: files",
        "crashes": [{"at": 1_700_000_000, "started": 1_699_999_000, "step": "Sync:\n files", "log": "bad\n"}],
    });
    assert_eq!(report(first).await, StatusCode::NO_CONTENT);
    let long = format!("{}é{}", "a".repeat(100), "x".repeat(shelfmark_accounts::MAX_LOG - 1));
    assert_eq!(report(json!({"plugin": long})).await, StatusCode::NO_CONTENT);
    let kept = shown().await;
    assert_eq!(kept["koreader"], "one\ntwo[0m");
    assert_eq!(
        kept["plugin"].as_str().unwrap(),
        "x".repeat(shelfmark_accounts::MAX_LOG - 1)
    );
    assert!(kept["at"].is_i64());
    assert_eq!(
        kept["crashes"],
        json!([{"at": 1_700_000_000_000i64, "started": 1_699_999_000_000i64,
                "step": "Sync: files", "log": "bad\n"}])
    );
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert_eq!(status["devices"][0]["lastCrash"], 1_700_000_000_000i64);
    assert_eq!(report(json!({"koreader": 5})).await, StatusCode::BAD_REQUEST);

    assert_eq!(
        send(&f.app, get(&uri, Some(&mia))).await.status,
        StatusCode::NOT_FOUND
    );
    for request in [
        get(&uri, None),
        bearer("GET", &uri, &token),
        api("POST", "/api/device/log", &ann, json!({})),
    ] {
        assert_eq!(send(&f.app, request).await.status, StatusCode::UNAUTHORIZED);
    }
    for request in [
        device("POST", "/api/device/log", &kindle, json!({})),
        bearer("DELETE", "/api/device/log", &kindle),
    ] {
        assert_eq!(send(&f.app, request).await.status, StatusCode::NOT_FOUND);
    }
    let forgotten = send(&f.app, bearer("DELETE", "/api/device/log", &mias)).await;
    assert_eq!(forgotten.status, StatusCode::NO_CONTENT);
    assert_eq!(shown().await["koreader"], "one\ntwo[0m");
    let forgotten = send(&f.app, bearer("DELETE", "/api/device/log", &token)).await;
    assert_eq!(forgotten.status, StatusCode::NO_CONTENT);
    assert_eq!(shown().await, empty);
    let status = rpc(&f.app, &ann, "kindle_status", json!({})).await.json();
    assert!(status["devices"][0]["lastCrash"].is_null());
}

fn settle(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            if fields.get("id").is_some_and(|id| id == "authors") {
                fields["reason"] = json!("Ada Birk, Jürg Zünd, Lewis Carroll, Marek Lund, Ines Albrecht");
            }
            for (name, value) in fields {
                match name.as_str() {
                    "timestamp" | "lastModified" => *value = json!("2026-12-24T18:00:00+00:00"),
                    "uuid" => *value = json!("7f7bb0a5-6ab9-4c5c-9a5d-3f0f4c6a2f11"),
                    "version" => *value = json!("1.0.0"),
                    "queued" if value.is_string() => *value = json!("2026-12-24T18:00:00.000Z"),
                    "updated" if *value == 0 => {}
                    "at" | "updated" | "looked" | "due" | "lastSeen" | "stateAt" | "filesAt" | "reported" => {
                        *value = json!(1_798_000_000_000i64)
                    }
                    "created" if value.is_i64() => *value = json!(1_798_000_000_000i64),
                    "lastScan" if value.is_string() => *value = json!("2026-12-24T18:00:00+00:00"),
                    "today" | "day" if value.is_i64() => *value = json!(20_811),
                    "year" if value.as_i64().is_some_and(|year| year > 2025) => *value = json!(2026),
                    "month" if value.is_string() => *value = json!("2026-12"),
                    "date" | "last" if value.is_string() => *value = json!("2026-12-24"),
                    _ => settle(value),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(settle),
        _ => {}
    }
}

#[tokio::test]
async fn the_answers_the_mobile_app_is_tested_with_are_up_to_date() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let alice = std::fs::read(sample("Alice's Adventures in Wonderland.epub")).unwrap();
    let id = add_file(&f, "Alice.epub", alice).await;
    let edit = async |id: i64, patch: Value| {
        let args = json!({"id": id, "patch": patch});
        assert_eq!(rpc(&f.app, &cookie, "update_book", args).await.status, StatusCode::OK);
    };
    edit(id, json!({
        "series": "Alice", "seriesIndex": 1, "tags": ["Fantasy", "Classics"], "rating": 8,
        "publisher": "Project Gutenberg", "pubdate": "1865-11-26",
        "comments": "<p>Alice follows a <b>white rabbit</b> down a hole.</p><p>Nothing is the same &amp; nobody minds.</p>",
    })).await;
    for (title, author, series, index, tags) in [
        ("The Quiet Orchard", "Ines Albrecht", "The Coast Road", 1.0, vec!["Fiction"]),
        ("The Salt Road", "Ines Albrecht", "The Coast Road", 2.0, vec!["Fiction"]),
        ("Émile und die Brücke", "Jürg Zünd", "", 1.0, vec![]),
    ] {
        let id = add_file(&f, &format!("{title}.epub"), epub()).await;
        edit(id, json!({
            "title": title, "authors": [author], "series": series, "seriesIndex": index, "tags": tags,
        })).await;
    }
    let scan = add_file(&f, "Scan.fb2", fb2()).await;
    edit(scan, json!({"title": "A Distant Almanac", "authors": ["Marek Lund", "Ada Birk"]})).await;
    let walks = std::fs::read(sample("Harbour Walks.pdf")).unwrap();
    let walks = add_file(&f, "Harbour Walks.pdf", walks).await;
    edit(walks, json!({"title": "Harbour Walks", "authors": ["Nora Feld"]})).await;
    let cat = std::fs::read(sample("The Lighthouse Cat.cbz")).unwrap();
    let cat = add_file(&f, "The Lighthouse Cat.cbz", cat).await;
    edit(cat, json!({"title": "The Lighthouse Cat", "authors": ["Nora Feld"]})).await;
    let status = json!({"id": id, "status": "reading", "rating": 5});
    assert_eq!(rpc(&f.app, &cookie, "set_book_status", status).await.status, StatusCode::OK);

    add_audiobooks(&f, &cookie).await;
    let query = json!({"query": {"scope": "all", "sortBy": "title"}});
    let books = rpc(&f.app, &cookie, "list_books", query.clone()).await.json();
    let audiobook = |title: &str| {
        let books = books.as_array().unwrap();
        books.iter().find(|book| book["title"] == title).unwrap()["audiobookId"].clone()
    };
    let (songs, orchard) = (audiobook("Songs of the Estuary"), audiobook("The Quiet Orchard"));

    let firefox = json!({
        "device": {"id": "firefox", "name": "Firefox on Linux"}, "sentAt": 1_000, "positions": [{
            "book": id, "format": "EPUB", "at": 1_000, "fraction": 0.4,
            "locator": {
                "href": "OEBPS/8620333367427747180_11-h-6.htm.xhtml",
                "locations": {"progression": 0.5},
            },
        }, {"book": walks, "format": "PDF", "at": 1_000, "fraction": 0.25, "page": 3}],
        "spans": [{"id": "s1", "book": id, "start": 1_000, "seconds": 600, "from": 0.35, "to": 0.4, "pages": 200}],
        "annotations": [
            {
                "id": "a1", "book": id, "updated": 1_000, "color": "green", "note": "Mind the baby.",
                "chapter": "CHAPTER VI. Pig and Pepper", "text": "the poor little thing",
                "created": "2026-12-20T08:00:00.000Z",
                "locator": {
                    "href": "OEBPS/8620333367427747180_11-h-6.htm.xhtml",
                    "locations": {"progression": 0.5}, "text": {"highlight": "the poor little thing"},
                },
            },
            {
                "id": "b1", "book": id, "updated": 1_000, "kind": "bookmark",
                "chapter": "CHAPTER II. The Pool of Tears", "created": "2026-12-21T08:00:00.000Z",
                "locator": {"href": "OEBPS/8620333367427747180_11-h-2.htm.xhtml", "locations": {"progression": 0.1}},
            },
            {
                "id": "b2", "book": walks, "updated": 1_000, "kind": "bookmark", "chapter": "Along the Breakwater",
                "created": "2026-12-22T08:00:00.000Z", "cfi": "epubcfi(/6/12)",
            },
            {
                "id": "b3", "book": -songs.as_i64().unwrap(), "updated": 1_000, "kind": "bookmark",
                "chapter": "Songs of the Estuary 1", "created": "2026-12-23T08:00:00.000Z", "position": 20_000,
            },
        ],
        "listened": [{
            "id": "l1", "audiobook": songs, "start": 1_000, "at": 1_000, "seconds": 42, "position": 42_000, "fraction": 0.35,
        }],
        "words": [{
            "word": "hookah", "book": id, "before": "quietly smoking a long", "after": ", and taking not the smallest notice of her",
            "looked": 1_000, "due": 1_000, "updated": 1_000,
        }],
    });
    assert_eq!(rpc(&f.app, &cookie, "sync", firefox).await.status, StatusCode::OK);
    let sent = std::fs::read(sample("sent.json")).unwrap();
    let sent = serde_json::from_slice(&sent).unwrap();

    let by_the_coast = "series:\"=The Coast Road\"";
    let searches = json!({"searches": [{"name": "By the coast", "query": by_the_coast}]});
    let saved = rpc(&f.app, &cookie, "set_saved_searches", searches).await;
    assert_eq!(saved.status, StatusCode::OK);

    let place = json!({"scope": "ebooks", "country": "ch"});
    for item in [
        json!({
            "key": "gutenberg:1", "kind": "ebook", "title": "The Last Ferry North", "authors": ["Callum Whitby"], "year": 1898,
            "subjects": ["Travel"], "gutenbergId": 1, "url": "https://example.com/ferry", "language": "en",
        }),
        json!({
            "key": "ol:OL1W", "kind": "ebook", "title": "Glass Harbour", "authors": ["Sofia Lindqvist"], "year": 2017,
            "rating": 4.2, "ratingCount": 1840, "subjects": ["Fiction", "Coastal towns"], "isbn": "9780000000002",
        }),
        json!({
            "key": "audible:B000000001", "kind": "audiobook", "title": "Signal Fires", "authors": ["Tomas Reyes"],
            "narrators": ["Mira Castell"], "series": "The Coast Road", "seriesIndex": 3, "year": 2014, "asin": "B000000001",
            "description": "<p>A family across <b>three winters</b> on a coast.</p><p>The coast is slowly changing.</p>",
        }),
    ] {
        let args = json!({"item": item, "mark": "want"});
        let wish = rpc(&f.app, &cookie, "wishlist_set", args).await;
        assert_eq!(wish.status, StatusCode::OK, "{}", wish.json());
    }

    let (device_id, token) = link_device(&f, &cookie, "Paperwhite", "koreader").await;
    let target = format!("device:{device_id}");
    let state = json!({
        "battery": 82, "charging": false, "model": "KindlePaperWhite5", "koreader": "2026.07.1", "plugin": 12,
        "free": 20_186_146_406u64, "total": 23_729_694_310u64, "wifi": "Home", "books": 3,
    });
    let state = send(&f.app, device("POST", "/api/device/state", &token, state)).await;
    assert_eq!(state.status, StatusCode::NO_CONTENT);
    let files = json!([
        {"path": "Ines Albrecht/The Quiet Orchard.epub", "size": 734_003, "modified": 1_798_000_000,
         "title": "The Quiet Orchard", "authors": "Ines Albrecht"},
        {"path": "manuals/washing-machine.pdf", "size": 5_242_880, "modified": 1_790_000_000},
    ]);
    report_files(&f, &token, &files, false).await;
    for (op, args) in [
        ("kindle_send", json!({"ids": [scan], "target": target})),
        ("kindle_set_remove_finished", json!({"target": target, "on": true})),
        ("kindle_set_rules", json!({"target": target, "rules": {
            "keep": 5, "match": [{"field": "series", "value": "The Coast Road"}, {"field": "author", "value": "Marek Lund"}],
        }})),
        ("kindle_set_auto", json!({"target": target, "auto": true})),
    ] {
        assert_eq!(rpc(&f.app, &cookie, op, args).await.status, StatusCode::OK, "{op}");
    }
    let sync = json!({"syncs": [{"at": 1_700_000_000, "received": 2, "removed": 1, "failed": 0, "ok": true, "manual": false}]});
    let sync = send(&f.app, device("POST", "/api/device/sync", &token, sync)).await;
    assert!(sync.status.is_success(), "{:?}", sync.status);

    let search = json!({"query": {"scope": "ebooks", "search": by_the_coast}});
    let stats = async {
        for (op, args) in [
            ("set_book_status", json!({"id": id, "status": "read", "rating": 5})),
            ("set_reading_goals", json!({"goals": {"secondsDay": 1800, "daysWeek": 5, "booksYear": 12}})),
        ] {
            assert_eq!(rpc(&f.app, &cookie, op, args).await.status, StatusCode::OK, "{op}");
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        let noon = 720 - (now.as_secs() / 60 % 1440) as i64;
        rpc(&f.app, &cookie, "reading_stats", json!({"offset": noon})).await
    };
    for (name, reply) in [
        ("session", send(&f.app, get("/api/session", Some(&cookie))).await),
        ("books", rpc(&f.app, &cookie, "list_books", query).await),
        ("searches", rpc(&f.app, &cookie, "saved_searches", json!({})).await),
        ("found", rpc(&f.app, &cookie, "list_books", search).await),
        ("news", rpc(&f.app, &cookie, "sync", sent).await),
        ("book", rpc(&f.app, &cookie, "get_book", json!({"id": id})).await),
        ("ideas", rpc(&f.app, &cookie, "discover_shelves", place).await),
        ("countries", rpc(&f.app, &cookie, "discover_countries", json!({})).await),
        ("wishes", rpc(&f.app, &cookie, "wishlist", json!({"country": "ch"})).await),
        ("devices", rpc(&f.app, &cookie, "kindle_status", json!({})).await),
        ("files", rpc(&f.app, &cookie, "kindle_device_files", json!({"target": target})).await),
        ("stats", stats.await),
    ] {
        assert_eq!(reply.status, StatusCode::OK, "{name}");
        check_sample(name, reply.json());
    }
    let patch: Value = serde_json::from_slice(&std::fs::read(sample("patch.json")).unwrap()).unwrap();
    edit(id, patch.clone()).await;
    let mut edited = rpc(&f.app, &cookie, "get_book", json!({"id": id})).await.json();
    edited["pubdate"] = json!(edited["pubdate"].as_str().unwrap().replace(".000000", ""));
    for (name, value) in patch.as_object().unwrap() {
        assert_eq!(&edited[name], value, "{name}");
    }
    check_sample("inside", inside(&f, &cookie, "the tide", id).await);
    let mut audiobooks = serde_json::Map::new();
    for id in [songs, orchard] {
        let mut book = rpc(&f.app, &cookie, "audiobook", json!({"id": id})).await.json();
        for name in ["added", "modified"] {
            book[name] = json!("2026-12-24T18:00:00Z");
        }
        book["location"] = json!("/srv/media/Audiobooks");
        audiobooks.insert(id.to_string(), book);
    }
    check_sample("audiobooks", Value::Object(audiobooks));
}

async fn inside(f: &Fixture, cookie: &str, query: &str, book: i64) -> Value {
    for _ in 0..400 {
        let args = json!({"query": query, "limit": 4});
        let found = rpc(&f.app, cookie, "search_inside", args).await.json();
        let books = found["books"].as_array().unwrap();
        if found["left"] == 0 && books.iter().any(|there| there["book"]["id"] == book) {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{query} was not found in book {book}")
}

fn check_sample(name: &str, mut answer: Value) {
    settle(&mut answer);
    let text = serde_json::to_string_pretty(&answer).unwrap() + "\n";
    let file = sample(&format!("{name}.json"));
    if std::env::var_os("UPDATE_SAMPLES").is_some() {
        std::fs::write(&file, &text).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(&file).unwrap_or_default(),
        text,
        "{name}.json is out of date: run this test with UPDATE_SAMPLES=1 and check the app"
    );
}

fn sample(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mobile/sample").join(name)
}

#[test]
fn every_app_has_the_version_of_the_server() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (file, before, after) in [
        ("package.json", "\"version\": \"", "\""),
        ("src-tauri/tauri.conf.json", "\"version\": \"", "\""),
        ("mobile/androidApp/build.gradle.kts", "versionName = \"", "\""),
        ("mobile/iosApp/project.yml", "CFBundleShortVersionString: &version ", "\n"),
    ] {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        let version = text.split_once(before).unwrap().1.split_once(after).unwrap().0;
        assert_eq!(version.trim(), env!("CARGO_PKG_VERSION"), "{file}");
    }
}

async fn add_audiobooks(f: &Fixture, cookie: &str) -> (Value, Value) {
    let audiobooks = f.dir.path().join("media/Audiobooks");
    std::fs::create_dir_all(&audiobooks).unwrap();
    let path = std::fs::canonicalize(&audiobooks).unwrap();
    let root = json!({"path": path, "inLibrary": false});
    let root = rpc(&f.app, cookie, "audio_add_root", root).await;
    assert_eq!(root.status, StatusCode::OK, "{}", root.json());
    let root = root.json()["id"].clone();
    let managed = json!({"id": root, "patch": {"managed": true}});
    let managed = rpc(&f.app, cookie, "audio_update_root", managed).await;
    assert_eq!(managed.status, StatusCode::OK);
    let mut last = Value::Null;
    let [one, two] = [1, 2].map(|n| format!("Songs of the Estuary {n}.m4a"));
    for (folder, files, about) in [
        ("The Quiet Orchard", vec![(&one, &"The Quiet Orchard.m4a".to_string())], json!({
            "title": "The Quiet Orchard", "authors": [{"name": "Ines Albrecht"}], "narrators": [{"name": "Ida Holm"}],
            "ChapterInfo": {"runtime_length_ms": 60_000, "chapters": [
                {"title": "The Gate", "start_offset_ms": 0},
                {"title": "Windfall", "start_offset_ms": 20_000},
                {"title": "The Last Row", "start_offset_ms": 40_000},
            ]},
        })),
        ("Songs of the Estuary", vec![(&one, &one), (&two, &two)], json!({
            "title": "Songs of the Estuary", "authors": [{"name": "Nora Lindqvist"}], "narrators": [{"name": "Tom Reyes"}],
            "publisher_name": "Tideline Audio", "release_date": "2025-05-01", "language": "english",
            "publisher_summary": "<p>Two walks along the water, told in sound.</p>",
        })),
    ] {
        let folder = audiobooks.join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        for (from, to) in files {
            let sound = std::fs::File::create(folder.join(to)).unwrap();
            (&sound).write_all(&std::fs::read(sample(from)).unwrap()).unwrap();
            let earlier = std::time::SystemTime::now() - Duration::from_secs(3600);
            sound.set_modified(earlier).unwrap();
        }
        std::fs::write(folder.join("book.metadata.json"), about.to_string()).unwrap();
        let scan = json!({"rootIds": [root]}).to_string();
        let scan = send(&f.app, post("/api/jobs/audio_scan", Some(cookie), scan)).await.json()["id"]
            .as_u64()
            .unwrap();
        finished(f, cookie, scan).await;
        last = send(&f.app, get(&format!("/api/jobs/{scan}"), Some(cookie))).await.json();
    }
    (root, last)
}

#[tokio::test]
async fn the_answers_the_settings_of_the_mobile_app_are_tested_with_are_up_to_date() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let mia = json!({"name": "mia", "password": PASSWORD, "role": "member"});
    let mia = send(&f.app, api("POST", "/api/users", &cookie, mia)).await.json();
    let patch = json!({"disabled": true});
    let mia = format!("/api/users/{}", mia["id"]);
    let changed = send(&f.app, api("PATCH", &mia, &cookie, patch)).await;
    assert_eq!(changed.status, StatusCode::OK);
    let users = send(&f.app, get("/api/users", Some(&cookie))).await;

    let (root, scan) = add_audiobooks(&f, &cookie).await;
    let top = rpc(&f.app, &cookie, "browse_dirs", json!({"path": null})).await.json();
    let browse = json!({"path": top["dirs"][0]["path"]});
    let directory = rpc(&f.app, &cookie, "browse_dirs", browse).await;
    connect_audible(&f, &cookie, "ann@example.com").await;
    let target = json!({"rootId": root});
    let target = rpc(&f.app, &cookie, "audible_set_download_target", target).await;
    let start = json!({"locale": "germany"});
    let start = rpc(&f.app, &cookie, "audible_login_start", start).await.json();
    assert!(start["url"].as_str().unwrap().starts_with("https://www.amazon.de/"));
    assert_eq!(start["landing"], "https://www.audible.de/ap/maplanding");

    let mut logins = send(&f.app, get("/api/account/sessions", Some(&cookie))).await.json();
    logins[0]["id"] = json!("0123456789abcdef");
    let audio = rpc(&f.app, &cookie, "audio_status", json!({})).await;
    let audible = rpc(&f.app, &cookie, "audible_status", json!({})).await;
    let folder = std::fs::canonicalize(f.dir.path()).unwrap();
    for (name, answer) in [
        ("users", users.json()),
        ("logins", logins),
        ("directory", directory.json()),
        ("audio", audio.json()),
        ("scan", scan),
        ("audible", audible.json()),
        ("target", target.json()),
    ] {
        let text = answer.to_string().replace(folder.to_str().unwrap(), "/srv");
        check_sample(name, serde_json::from_str(&text).unwrap());
    }
}
