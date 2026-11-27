use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, RANGE};
use reqwest::{Client, Response};

use crate::{Error, Result};

const USER_AGENT: &str = "com.audible.playersdk.player/3.96.1 (Linux;Android 14) AndroidXMedia3/1.3.0";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
const CANCEL_POLL: Duration = Duration::from_millis(200);
const REPORT_EVERY: Duration = Duration::from_millis(200);
const WRITE_BUFFER: usize = 1 << 20;

#[derive(Clone, Copy)]
struct Pace {
    retries: u32,
    pause: Duration,
}

const PACE: Pace = Pace {
    retries: 5,
    pause: Duration::from_secs(2),
};

enum Step {
    Done,
    Restart,
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(STALL_TIMEOUT)
        .no_gzip()
        .build()?)
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

async fn cancellable<T>(cancel: &AtomicBool, future: impl Future<Output = T>) -> Result<T> {
    let mut future = pin!(future);
    loop {
        check(cancel)?;
        if let Ok(value) = tokio::time::timeout(CANCEL_POLL, future.as_mut()).await {
            return Ok(value);
        }
    }
}

fn stored(dest: &Path) -> u64 {
    fs::metadata(dest).map(|m| m.len()).unwrap_or(0)
}

fn discard(dest: &Path) -> Result<()> {
    match fs::remove_file(dest) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn content_range(response: &Response) -> Option<(Option<u64>, Option<u64>)> {
    let value = response.headers().get(CONTENT_RANGE)?.to_str().ok()?;
    let (span, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let first = span.split_once('-').and_then(|(first, _)| first.trim().parse().ok());
    Some((first, total.trim().parse().ok()))
}

fn is_error_page(response: &Response) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/") || kind.contains("json"))
}

fn transient(error: &Error) -> bool {
    match error {
        Error::Http(e) => !e.is_builder() && !e.is_redirect(),
        Error::Incomplete => true,
        _ => false,
    }
}

async fn pump(
    response: &mut Response,
    out: &mut impl Write,
    done: &mut u64,
    total: u64,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<()> {
    let mut reported = Instant::now();
    progress(*done, total);
    while let Some(chunk) = cancellable(cancel, response.chunk()).await?? {
        out.write_all(&chunk)?;
        *done += chunk.len() as u64;
        if reported.elapsed() >= REPORT_EVERY {
            progress(*done, total);
            reported = Instant::now();
        }
    }
    Ok(())
}

async fn fetch(
    client: &Client,
    url: &str,
    dest: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<Step> {
    check(cancel)?;
    let have = stored(dest);
    let mut request = client.get(url);
    if have > 0 {
        request = request.header(RANGE, format!("bytes={have}-"));
    }
    let mut response = cancellable(cancel, request.send()).await??;
    let (start, total) = match response.status().as_u16() {
        206 => match content_range(&response) {
            Some((Some(first), total)) if first == have => (
                first,
                total.or_else(|| response.content_length().map(|n| first + n)),
            ),
            _ => {
                discard(dest)?;
                return Ok(Step::Restart);
            }
        },
        200 => (0, response.content_length()),
        416 => {
            if content_range(&response).and_then(|(_, total)| total) == Some(have) {
                progress(have, have);
                return Ok(Step::Done);
            }
            discard(dest)?;
            return Ok(Step::Restart);
        }
        403 | 404 | 410 => return Err(Error::LinkExpired),
        status => {
            return Err(Error::Api {
                status,
                message: "the download server refused the request".into(),
            });
        }
    };
    if is_error_page(&response) {
        return Err(Error::LinkExpired);
    }
    let file = if start > 0 {
        OpenOptions::new().append(true).open(dest)?
    } else {
        File::create(dest)?
    };
    let mut out = BufWriter::with_capacity(WRITE_BUFFER, file);
    let mut done = start;
    let streamed = pump(&mut response, &mut out, &mut done, total.unwrap_or(0), cancel, progress).await;
    let flushed = out.flush();
    streamed?;
    flushed?;
    if total.is_some_and(|total| done < total) {
        return Err(Error::Incomplete);
    }
    progress(done, total.unwrap_or(done));
    Ok(Step::Done)
}

async fn run(
    client: &Client,
    url: &str,
    dest: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
    pace: Pace,
) -> Result<()> {
    if let Some(dir) = dest.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let mut failures = 0;
    loop {
        let before = stored(dest);
        match fetch(client, url, dest, cancel, progress).await {
            Ok(Step::Done) => return Ok(()),
            Ok(Step::Restart) => {}
            Err(error) if transient(&error) => {
                failures = if stored(dest) > before { 1 } else { failures + 1 };
                if failures > pace.retries {
                    return Err(error);
                }
                cancellable(cancel, tokio::time::sleep(pace.pause)).await?;
            }
            Err(error) => return Err(error),
        }
    }
}

pub async fn download(
    url: &str,
    dest: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<()> {
    run(&client()?, url, dest, cancel, progress, PACE).await
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::thread;

    use super::*;
    use crate::testserver::{Server, head, reply, serve};

    const FAST: Pace = Pace {
        retries: 3,
        pause: Duration::from_millis(10),
    };

    fn data(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 31 % 251) as u8).collect()
    }

    fn url(server: &Server) -> String {
        format!("{}/download/B01GSIZ5AC.aaxc?token=abc", server.base)
    }

    fn serve_file(content: Vec<u8>, ranges: bool) -> Server {
        serve(move |_, request, stream| match request.range_start() {
            Some(from) if ranges && from >= content.len() as u64 => reply(
                stream,
                "416 Range Not Satisfiable",
                &[("Content-Range", format!("bytes */{}", content.len()))],
                b"",
            ),
            Some(from) if ranges => reply(
                stream,
                "206 Partial Content",
                &[
                    ("Content-Type", "audio/vnd.audible.aax".into()),
                    (
                        "Content-Range",
                        format!("bytes {from}-{}/{}", content.len() - 1, content.len()),
                    ),
                ],
                &content[from as usize..],
            ),
            _ => reply(
                stream,
                "200 OK",
                &[("Content-Type", "audio/vnd.audible.aax".into())],
                &content,
            ),
        })
    }

    async fn run_with(server: &Server, dest: &Path, pace: Pace) -> Result<()> {
        let cancel = AtomicBool::new(false);
        run(&client().unwrap(), &url(server), dest, &cancel, &|_, _| {}, pace).await
    }

    #[tokio::test]
    async fn downloads_a_file_and_reports_progress() {
        let content = data(3 * WRITE_BUFFER + 12_345);
        let server = serve_file(content.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("nested/B01GSIZ5AC.aaxc");
        let reports = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        run(
            &client().unwrap(),
            &url(&server),
            &dest,
            &cancel,
            &|done, total| reports.lock().unwrap().push((done, total)),
            FAST,
        )
        .await
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        let reports = reports.lock().unwrap();
        let total = content.len() as u64;
        assert_eq!(reports.first(), Some(&(0, total)));
        assert_eq!(reports.last(), Some(&(total, total)));
        assert!(reports.windows(2).all(|w| w[0].0 <= w[1].0));
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].range_start(), None);
        assert_eq!(
            requests[0].header("user-agent"),
            Some("com.audible.playersdk.player/3.96.1 (Linux;Android 14) AndroidXMedia3/1.3.0")
        );
        assert_eq!(requests[0].header("accept-encoding"), None);
    }

    #[tokio::test]
    async fn resumes_a_partial_file_with_a_range_request() {
        let content = data(900_000);
        let server = serve_file(content.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content[..350_000]).unwrap();
        let reports = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        run(
            &client().unwrap(),
            &url(&server),
            &dest,
            &cancel,
            &|done, total| reports.lock().unwrap().push((done, total)),
            FAST,
        )
        .await
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(server.requests()[0].range_start(), Some(350_000));
        assert_eq!(reports.lock().unwrap().first(), Some(&(350_000, 900_000)));
    }

    #[tokio::test]
    async fn starts_over_when_the_server_ignores_the_range() {
        let content = data(200_000);
        let server = serve_file(content.clone(), false);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content[..50_000]).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
    }

    #[tokio::test]
    async fn treats_a_complete_file_as_done() {
        let content = data(100_000);
        let server = serve_file(content.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn discards_a_partial_file_longer_than_the_source() {
        let content = data(100_000);
        let server = serve_file(content.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, data(150_000)).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        let ranges: Vec<Option<u64>> = server.requests().iter().map(|r| r.range_start()).collect();
        assert_eq!(ranges, [Some(150_000), None]);
    }

    #[tokio::test]
    async fn restarts_when_the_server_answers_a_different_range() {
        let content = data(100_000);
        let body = content.clone();
        let server = serve(move |n, request, stream| {
            if n == 0 {
                let headers = [("Content-Range", "bytes 0-99999/100000".to_string())];
                reply(stream, "206 Partial Content", &headers, &body);
            } else {
                assert_eq!(request.range_start(), None);
                reply(stream, "200 OK", &[], &body);
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content[..40_000]).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
    }

    #[tokio::test]
    async fn continues_after_the_connection_drops_mid_file() {
        let content = data(600_000);
        let body = content.clone();
        let server = serve(move |n, request, stream| match (n, request.range_start()) {
            (0, None) => {
                head(stream, "200 OK", &[], body.len());
                let _ = stream.write_all(&body[..250_000]);
            }
            (_, Some(from)) => {
                let headers = [(
                    "Content-Range",
                    format!("bytes {from}-{}/{}", body.len() - 1, body.len()),
                )];
                reply(stream, "206 Partial Content", &headers, &body[from as usize..]);
            }
            _ => reply(stream, "500 Internal Server Error", &[], b""),
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        let ranges: Vec<Option<u64>> = server.requests().iter().map(|r| r.range_start()).collect();
        assert_eq!(ranges, [None, Some(250_000)]);
    }

    #[tokio::test]
    async fn gives_up_after_repeated_failures_and_keeps_the_partial_file() {
        let content = data(600_000);
        let server = serve(move |_, _, stream| {
            head(stream, "200 OK", &[], content.len());
            let _ = stream.write_all(&content[..1000]);
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let pace = Pace {
            retries: 1,
            pause: Duration::from_millis(5),
        };
        let error = run_with(&server, &dest, pace).await.unwrap_err();
        assert!(matches!(error, Error::Http(_)), "{error:?}");
        assert!(stored(&dest) >= 1000);
        assert!(server.requests().len() <= 4);
    }

    #[tokio::test]
    async fn gives_up_on_a_stalled_server_instead_of_hanging() {
        let content = data(300_000);
        let hold = Arc::new(AtomicBool::new(true));
        let release = hold.clone();
        let server = serve(move |_, _, stream| {
            head(stream, "200 OK", &[], content.len());
            let _ = stream.write_all(&content[..100_000]);
            let _ = stream.flush();
            let waited = Instant::now();
            while release.load(Ordering::Relaxed) && waited.elapsed() < Duration::from_secs(5) {
                thread::sleep(Duration::from_millis(20));
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let patient = Client::builder()
            .read_timeout(Duration::from_millis(300))
            .no_gzip()
            .build()
            .unwrap();
        let cancel = AtomicBool::new(false);
        let pace = Pace {
            retries: 0,
            pause: Duration::from_millis(5),
        };
        let started = Instant::now();
        let error = run(&patient, &url(&server), &dest, &cancel, &|_, _| {}, pace)
            .await
            .unwrap_err();
        hold.store(false, Ordering::Relaxed);
        assert!(matches!(&error, Error::Http(e) if e.is_timeout()), "{error:?}");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(stored(&dest), 100_000);
    }

    #[tokio::test]
    async fn cancels_promptly_keeps_the_partial_file_and_resumes_later() {
        let content = data(800_000);
        let sent = Arc::new(AtomicBool::new(false));
        let flag = sent.clone();
        let body = content.clone();
        let server = serve(move |n, request, stream| {
            if n == 0 {
                head(stream, "200 OK", &[], body.len());
                let _ = stream.write_all(&body[..300_000]);
                let _ = stream.flush();
                flag.store(true, Ordering::SeqCst);
                thread::sleep(Duration::from_secs(3));
            } else {
                let from = request.range_start().unwrap() as usize;
                let headers = [(
                    "Content-Range",
                    format!("bytes {from}-{}/{}", body.len() - 1, body.len()),
                )];
                reply(stream, "206 Partial Content", &headers, &body[from..]);
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = cancel.clone();
        thread::spawn(move || {
            while !sent.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(150));
            trigger.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let error = run(&client().unwrap(), &url(&server), &dest, &cancel, &|_, _| {}, FAST)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Cancelled), "{error:?}");
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
        let kept = stored(&dest);
        assert!(kept > 0 && kept <= 300_000, "{kept}");
        assert_eq!(fs::read(&dest).unwrap(), content[..kept as usize]);

        let again = AtomicBool::new(false);
        run(&client().unwrap(), &url(&server), &dest, &again, &|_, _| {}, FAST)
            .await
            .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(server.requests()[1].range_start(), Some(kept));
    }

    #[tokio::test]
    async fn does_nothing_when_already_cancelled() {
        let server = serve_file(data(10), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let cancel = AtomicBool::new(true);
        let error = run(&client().unwrap(), &url(&server), &dest, &cancel, &|_, _| {}, FAST)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Cancelled));
        assert!(server.requests().is_empty());
        assert!(!dest.exists());
    }

    #[tokio::test]
    async fn explains_expired_links_and_server_errors() {
        let server = serve(move |n, _, stream| match n {
            0 => reply(stream, "403 Forbidden", &[], b"<Error>Request has expired</Error>"),
            1 => reply(stream, "404 Not Found", &[], b""),
            2 => reply(
                stream,
                "200 OK",
                &[("Content-Type", "application/json".into())],
                br#"{"message":"expired"}"#,
            ),
            3 => reply(
                stream,
                "200 OK",
                &[("Content-Type", "text/html; charset=utf-8".into())],
                b"<html>login</html>",
            ),
            _ => reply(stream, "503 Service Unavailable", &[], b""),
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        for _ in 0..4 {
            let error = run_with(&server, &dest, FAST).await.unwrap_err();
            assert!(matches!(error, Error::LinkExpired), "{error:?}");
        }
        let error = run_with(&server, &dest, FAST).await.unwrap_err();
        assert!(matches!(error, Error::Api { status: 503, .. }), "{error:?}");
        assert!(!dest.exists() || stored(&dest) == 0);
    }

    #[tokio::test]
    async fn reports_a_short_file_as_incomplete() {
        let server = serve(move |_, _, stream| {
            let headers = [("Content-Range", "bytes 0-999/5000".to_string())];
            reply(stream, "206 Partial Content", &headers, &data(1000));
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let cancel = AtomicBool::new(false);
        let outcome = fetch(&client().unwrap(), &url(&server), &dest, &cancel, &|_, _| {}).await;
        assert!(matches!(outcome, Err(Error::Incomplete)));
        assert_eq!(stored(&dest), 1000);
    }
}
