use std::borrow::Cow;

use shelfmark_app::{Caller, Service};
use tauri::http::{Request, Response, StatusCode};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

type Body = Cow<'static, [u8]>;

fn respond(status: StatusCode, mime: &str, body: Vec<u8>) -> Response<Body> {
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "private, max-age=31536000, immutable")
        .body(Cow::Owned(body))
        .unwrap()
}

fn not_found() -> Response<Body> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header("Access-Control-Allow-Origin", "*")
        .body(Cow::Borrowed(&[][..]))
        .unwrap()
}

fn decoded_path(request: &Request<Vec<u8>>) -> String {
    let raw = request.uri().path().trim_start_matches('/');
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && raw.is_char_boundary(i + 3)
            && let Ok(b) = u8::from_str_radix(&raw[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_width(request: &Request<Vec<u8>>) -> Option<u32> {
    request.uri().query().and_then(|q| {
        q.split('&')
            .find_map(|kv| kv.strip_prefix("w=").and_then(|w| w.parse::<u32>().ok()))
    })
}

pub fn cover<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let service = app.state::<Service>();
        let width = query_width(&request);
        let path = decoded_path(&request);
        let cover = match path.strip_prefix("a/") {
            Some(id) => id
                .parse::<i64>()
                .ok()
                .and_then(|id| service.audiobook_cover(&Caller::local(), id, width)),
            None => path
                .parse::<i64>()
                .ok()
                .and_then(|id| service.book_cover(id, width)),
        };
        let response = cover
            .map(|(bytes, mime)| respond(StatusCode::OK, mime, bytes))
            .unwrap_or_else(not_found);
        responder.respond(response);
    });
}

pub fn bookfile<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let service = app.state::<Service>();
        let path = decoded_path(&request);
        let response = path
            .split_once('/')
            .and_then(|(id, format)| {
                let id = id.parse::<i64>().ok()?;
                let (file, mime) = service.book_file(id, format).ok()?;
                let bytes = std::fs::read(file).ok()?;
                let mut response = respond(StatusCode::OK, mime, bytes);
                response
                    .headers_mut()
                    .insert("Cache-Control", "no-store".parse().unwrap());
                Some(response)
            })
            .unwrap_or_else(not_found);
        responder.respond(response);
    });
}
