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
                if let Some(image) = format.strip_prefix("review/") {
                    let (kind, index) = image.split_once('/')?;
                    let image = service.review_image(id, kind, index.parse().ok()?)?;
                    return Some(respond(StatusCode::OK, "image/jpeg", image));
                }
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

const AUDIO_CHUNK: u64 = 2 << 20;

fn requested_range(request: &Request<Vec<u8>>, len: u64) -> Option<(u64, u64)> {
    let spec = request
        .headers()
        .get("Range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().strip_prefix("bytes="))
        .map(|v| v.split(',').next().unwrap_or_default().trim().to_string());
    let (start, end) = match spec.as_deref().and_then(|s| s.split_once('-')) {
        None => (0, None),
        Some(("", suffix)) => (len.saturating_sub(suffix.parse().ok()?), None),
        Some((start, "")) => (start.parse().ok()?, None),
        Some((start, end)) => (start.parse().ok()?, Some(end.parse::<u64>().ok()?)),
    };
    if start >= len {
        return None;
    }
    let last = end
        .unwrap_or(u64::MAX)
        .min(start + AUDIO_CHUNK - 1)
        .min(len - 1);
    (last >= start).then_some((start, last))
}

fn audio_range(path: &std::path::Path, request: &Request<Vec<u8>>) -> Option<Response<Body>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let Some((start, last)) = requested_range(request, len) else {
        return Some(
            Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header("Content-Range", format!("bytes */{len}"))
                .header("Access-Control-Allow-Origin", "*")
                .body(Cow::Borrowed(&[][..]))
                .unwrap(),
        );
    };
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut body = Vec::with_capacity((last - start + 1) as usize);
    file.take(last - start + 1).read_to_end(&mut body).ok()?;
    let last = start + body.len().max(1) as u64 - 1;
    Response::builder()
        .status(StatusCode::PARTIAL_CONTENT)
        .header("Content-Type", shelfmark_app::audio_mime(path))
        .header("Content-Range", format!("bytes {start}-{last}/{len}"))
        .header("Content-Length", body.len().to_string())
        .header("Accept-Ranges", "bytes")
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "no-store")
        .body(Cow::Owned(body))
        .ok()
}

pub fn audiofile<R: Runtime>(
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
            .and_then(|(id, n)| {
                let file = service
                    .audiobook_file(&Caller::local(), id.parse().ok()?, n.parse().ok()?)
                    .ok()?;
                audio_range(&file, &request)
            })
            .unwrap_or_else(not_found);
        responder.respond(response);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(header: Option<&str>, len: u64) -> Option<(u64, u64)> {
        let mut builder = Request::builder().uri("audiofile://localhost/1/0");
        if let Some(h) = header {
            builder = builder.header("Range", h);
        }
        requested_range(&builder.body(Vec::new()).unwrap(), len)
    }

    #[test]
    fn ranges_are_clamped_to_the_file_and_the_chunk() {
        assert_eq!(range(None, 100), Some((0, 99)));
        assert_eq!(range(Some("bytes=0-"), 100), Some((0, 99)));
        assert_eq!(range(Some("bytes=10-19"), 100), Some((10, 19)));
        assert_eq!(range(Some("bytes=90-500"), 100), Some((90, 99)));
        assert_eq!(range(Some("bytes=-10"), 100), Some((90, 99)));
        assert_eq!(
            range(Some("bytes=0-"), 10 * AUDIO_CHUNK),
            Some((0, AUDIO_CHUNK - 1))
        );
        assert_eq!(range(Some("bytes=100-"), 100), None);
        assert_eq!(range(Some("bytes=20-10"), 100), None);
        assert_eq!(range(Some("bytes=x-"), 100), None);
        assert_eq!(range(None, 0), None);
    }
}
