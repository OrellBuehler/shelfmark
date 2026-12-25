use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, RANGE, RETRY_AFTER};
use reqwest::{Client, Response};

use crate::client::secure;
use crate::{Error, Result};

const USER_AGENT: &str =
    "com.audible.playersdk.player/3.96.1 (Linux;Android 14) AndroidXMedia3/1.3.0";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
const CANCEL_POLL: Duration = Duration::from_millis(200);
const REPORT_EVERY: Duration = Duration::from_millis(200);
const WRITE_BUFFER: usize = 1 << 20;
const MAX_RETRY_AFTER: Duration = Duration::from_secs(60);
const RESUME_MARGIN: u64 = 4 << 20;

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
    Later(Error, Option<Duration>),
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

pub async fn cancellable<T>(cancel: &AtomicBool, future: impl Future<Output = T>) -> Result<T> {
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

fn trim(dest: &Path) -> Result<()> {
    let have = stored(dest);
    if have > 0 {
        OpenOptions::new()
            .write(true)
            .open(dest)?
            .set_len(have.saturating_sub(RESUME_MARGIN))?;
    }
    Ok(())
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
    let first = span
        .split_once('-')
        .and_then(|(first, _)| first.trim().parse().ok());
    Some((first, total.trim().parse().ok()))
}

fn wait_for(value: &str) -> Option<Duration> {
    let value = value.trim();
    let wait = match value.parse::<u64>() {
        Ok(seconds) => Duration::from_secs(seconds),
        Err(_) => chrono::DateTime::parse_from_rfc2822(value)
            .ok()?
            .signed_duration_since(chrono::Utc::now())
            .to_std()
            .ok()?,
    };
    Some(wait.min(MAX_RETRY_AFTER))
}

fn retry_after(response: &Response) -> Option<Duration> {
    wait_for(response.headers().get(RETRY_AFTER)?.to_str().ok()?)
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
    known: &mut Option<u64>,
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
            Some((Some(first), total))
                if first == have && (known.is_none() || total.is_none() || *known == total) =>
            {
                (
                    first,
                    total.or_else(|| response.content_length().map(|n| first.saturating_add(n))),
                )
            }
            _ => return restart(dest, known),
        },
        200 => (0, response.content_length()),
        416 => {
            if have > 0 && content_range(&response).and_then(|(_, total)| total) == Some(have) {
                progress(have, have);
                return Ok(Step::Done);
            }
            return restart(dest, known);
        }
        403 | 404 | 410 => return Err(Error::LinkExpired),
        status @ (429 | 500..=599) => {
            let error = Error::Api {
                status,
                message: "the download server is busy or unavailable".into(),
            };
            return Ok(Step::Later(error, retry_after(&response)));
        }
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
    if total.is_some() {
        *known = total;
    }
    let file = if start > 0 {
        OpenOptions::new().append(true).open(dest)?
    } else {
        File::create(dest)?
    };
    let mut out = BufWriter::with_capacity(WRITE_BUFFER, file);
    let mut done = start;
    let streamed = pump(
        &mut response,
        &mut out,
        &mut done,
        total.unwrap_or(0),
        cancel,
        progress,
    )
    .await;
    let flushed = out.flush();
    streamed?;
    flushed?;
    if total.is_some_and(|total| done < total) {
        return Err(Error::Incomplete);
    }
    progress(done, total.unwrap_or(done));
    Ok(Step::Done)
}

fn restart(dest: &Path, known: &mut Option<u64>) -> Result<Step> {
    discard(dest)?;
    *known = None;
    Ok(Step::Restart)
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
    trim(dest)?;
    let mut known = None;
    let mut restarted = false;
    let mut failures = 0;
    loop {
        let before = stored(dest);
        let (error, wait) = match fetch(client, url, dest, &mut known, cancel, progress).await {
            Ok(Step::Done) => return Ok(()),
            Ok(Step::Restart) if restarted => {
                return Err(Error::BadResponse(
                    "the download server kept sending the wrong part of the file".into(),
                ));
            }
            Ok(Step::Restart) => {
                restarted = true;
                continue;
            }
            Ok(Step::Later(error, wait)) => (error, wait),
            Err(error) if transient(&error) => (error, None),
            Err(error) => return Err(error),
        };
        failures = if stored(dest) > before {
            1
        } else {
            failures + 1
        };
        if failures > pace.retries {
            return Err(error);
        }
        let pause = wait.map_or(pace.pause, |wait| wait.max(pace.pause));
        cancellable(cancel, tokio::time::sleep(pause)).await?;
    }
}

pub async fn download(
    url: &str,
    dest: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<()> {
    if !secure(url) {
        return Err(Error::BadResponse(
            "the download link is not a secure address".into(),
        ));
    }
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
        run(
            &client().unwrap(),
            &url(server),
            dest,
            &cancel,
            &|_, _| {},
            pace,
        )
        .await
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
        let content = data(9 * MIB);
        let server = serve_file(content.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content[..6 * MIB]).unwrap();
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
        assert_eq!(server.requests()[0].range_start(), Some(2 * MIB as u64));
        assert_eq!(
            reports.lock().unwrap().first(),
            Some(&(2 * MIB as u64, 9 * MIB as u64))
        );
    }

    #[tokio::test]
    async fn starts_over_when_the_server_ignores_the_range() {
        let content = data(8 * MIB);
        let server = serve_file(content.clone(), false);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content[..5 * MIB]).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(ranges(&server), [Some(MIB as u64)]);
    }

    #[tokio::test]
    async fn treats_a_complete_file_as_done() {
        let content = data(100_000);
        let server = serve_file(content.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content).unwrap();
        let cancel = AtomicBool::new(false);
        let step = fetch(
            &client().unwrap(),
            &url(&server),
            &dest,
            &mut None,
            &cancel,
            &|_, _| {},
        )
        .await
        .unwrap();
        assert!(matches!(step, Step::Done));
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(ranges(&server), [Some(100_000)]);

        let big = data(6 * MIB);
        let server = serve_file(big.clone(), true);
        fs::write(&dest, &big).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), big);
        assert_eq!(ranges(&server), [Some(2 * MIB as u64)]);
    }

    #[tokio::test]
    async fn discards_a_partial_file_longer_than_the_source() {
        let content = data(5 * MIB);
        let server = serve_file(content.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, data(10 * MIB)).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(ranges(&server), [Some(6 * MIB as u64), None]);
    }

    #[tokio::test]
    async fn restarts_when_the_server_answers_a_different_range() {
        let content = data(9 * MIB);
        let body = content.clone();
        let server = serve(move |n, request, stream| {
            if n == 0 {
                let headers = [(
                    "Content-Range",
                    format!("bytes 0-{}/{}", body.len() - 1, body.len()),
                )];
                reply(stream, "206 Partial Content", &headers, &body);
            } else {
                assert_eq!(request.range_start(), None);
                reply(stream, "200 OK", &[], &body);
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content[..6 * MIB]).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(ranges(&server), [Some(2 * MIB as u64), None]);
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
                reply(
                    stream,
                    "206 Partial Content",
                    &headers,
                    &body[from as usize..],
                );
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
        assert!(
            matches!(&error, Error::Http(e) if e.is_timeout()),
            "{error:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(stored(&dest), 100_000);
    }

    #[tokio::test]
    async fn cancels_promptly_keeps_the_partial_file_and_resumes_later() {
        let content = data(8 * MIB);
        let sent = Arc::new(AtomicBool::new(false));
        let flag = sent.clone();
        let body = content.clone();
        let server = serve(move |n, request, stream| {
            if n == 0 {
                head(stream, "200 OK", &[], body.len());
                let _ = stream.write_all(&body[..5 * MIB]);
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
        let error = run(
            &client().unwrap(),
            &url(&server),
            &dest,
            &cancel,
            &|_, _| {},
            FAST,
        )
        .await
        .unwrap_err();
        assert!(matches!(error, Error::Cancelled), "{error:?}");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        let kept = stored(&dest);
        assert!(kept > RESUME_MARGIN && kept <= 5 * MIB as u64, "{kept}");
        assert_eq!(fs::read(&dest).unwrap(), content[..kept as usize]);

        let again = AtomicBool::new(false);
        run(
            &client().unwrap(),
            &url(&server),
            &dest,
            &again,
            &|_, _| {},
            FAST,
        )
        .await
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(
            server.requests()[1].range_start(),
            Some(kept - RESUME_MARGIN)
        );
    }

    #[tokio::test]
    async fn does_nothing_when_already_cancelled() {
        let server = serve_file(data(10), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let cancel = AtomicBool::new(true);
        let error = run(
            &client().unwrap(),
            &url(&server),
            &dest,
            &cancel,
            &|_, _| {},
            FAST,
        )
        .await
        .unwrap_err();
        assert!(matches!(error, Error::Cancelled));
        assert!(server.requests().is_empty());
        assert!(!dest.exists());
    }

    #[tokio::test]
    async fn explains_expired_links_and_server_errors() {
        let server = serve(move |n, _, stream| match n {
            0 => reply(
                stream,
                "403 Forbidden",
                &[],
                b"<Error>Request has expired</Error>",
            ),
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
        assert_eq!(server.requests().len(), 4 + 4);
    }

    const MIB: usize = 1 << 20;

    fn ranges(server: &Server) -> Vec<Option<u64>> {
        server.requests().iter().map(|r| r.range_start()).collect()
    }

    fn no_retries() -> Pace {
        Pace {
            retries: 0,
            pause: Duration::from_millis(5),
        }
    }

    #[tokio::test]
    async fn a_failed_download_does_not_show_the_signed_link() {
        let server = serve(|_, _, _| {});
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let error = run_with(&server, &dest, no_retries()).await.unwrap_err();
        assert!(matches!(error, Error::Http(_)), "{error:?}");
        for shown in [error.to_string(), format!("{error:?}")] {
            for leak in ["token=abc", "127.0.0.1", "http://", "/download/"] {
                assert!(!shown.contains(leak), "{leak} in {shown}");
            }
        }
    }

    #[tokio::test]
    async fn resumes_a_few_mib_before_the_end_of_the_partial_file() {
        let content = data(9 * MIB);
        let server = serve_file(content.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let mut torn = content[..6 * MIB].to_vec();
        torn[5 * MIB..].fill(0);
        fs::write(&dest, &torn).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(ranges(&server), [Some(2 * MIB as u64)]);
    }

    #[tokio::test]
    async fn a_short_partial_file_is_fetched_again_from_the_start() {
        let content = data(3 * MIB);
        let server = serve_file(content.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content[..MIB]).unwrap();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(ranges(&server), [None]);
    }

    #[tokio::test]
    async fn retries_a_busy_server_and_honours_retry_after() {
        let content = data(50_000);
        let body = content.clone();
        let server = serve(move |n, _, stream| match n {
            0 => reply(stream, "503 Service Unavailable", &[], b""),
            1 => reply(
                stream,
                "429 Too Many Requests",
                &[("Retry-After", "1".to_string())],
                b"",
            ),
            _ => reply(
                stream,
                "200 OK",
                &[("Content-Type", "audio/vnd.audible.aax".into())],
                &body,
            ),
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let started = Instant::now();
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), content);
        assert_eq!(server.requests().len(), 3);
        assert!(
            started.elapsed() >= Duration::from_millis(900),
            "{:?}",
            started.elapsed()
        );
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn gives_up_on_a_server_that_stays_busy() {
        let server = serve(|_, _, stream| reply(stream, "502 Bad Gateway", &[], b""));
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let error = run_with(&server, &dest, FAST).await.unwrap_err();
        assert!(matches!(error, Error::Api { status: 502, .. }), "{error:?}");
        assert_eq!(server.requests().len(), 4);

        let refusing = serve(|_, _, stream| reply(stream, "400 Bad Request", &[], b""));
        let error = run_with(&refusing, &dest, FAST).await.unwrap_err();
        assert!(matches!(error, Error::Api { status: 400, .. }), "{error:?}");
        assert_eq!(refusing.requests().len(), 1);
    }

    #[tokio::test]
    async fn a_long_retry_after_can_be_cancelled() {
        let server = serve(|_, _, stream| {
            reply(
                stream,
                "429 Too Many Requests",
                &[("Retry-After", "30".to_string())],
                b"",
            )
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            trigger.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let error = run(
            &client().unwrap(),
            &url(&server),
            &dest,
            &cancel,
            &|_, _| {},
            FAST,
        )
        .await
        .unwrap_err();
        assert!(matches!(error, Error::Cancelled), "{error:?}");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn retry_after_is_read_as_seconds_or_date_and_capped() {
        assert_eq!(wait_for("3"), Some(Duration::from_secs(3)));
        assert_eq!(wait_for(" 0 "), Some(Duration::ZERO));
        assert_eq!(wait_for("86400"), Some(MAX_RETRY_AFTER));
        assert_eq!(
            wait_for("Wed, 21 Oct 2099 07:28:00 GMT"),
            Some(MAX_RETRY_AFTER)
        );
        assert_eq!(wait_for("Wed, 21 Oct 2015 07:28:00 GMT"), None);
        assert_eq!(wait_for("soon"), None);
    }

    #[tokio::test]
    async fn a_server_that_keeps_sending_the_wrong_range_is_given_up_on() {
        let content = data(9 * MIB);
        let body = content[..2000].to_vec();
        let server = serve(move |_, _, stream| {
            let headers = [("Content-Range", "bytes 5-1999/9437184".to_string())];
            reply(stream, "206 Partial Content", &headers, &body);
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, &content[..6 * MIB]).unwrap();
        let outcome =
            tokio::time::timeout(Duration::from_secs(5), run_with(&server, &dest, FAST)).await;
        let error = outcome.expect("the download must stop").unwrap_err();
        assert!(matches!(error, Error::BadResponse(_)), "{error:?}");
        assert_eq!(ranges(&server), [Some(2 * MIB as u64), None]);
        assert!(!dest.exists() || stored(&dest) == 0);
    }

    #[tokio::test]
    async fn a_server_that_keeps_refusing_the_range_is_given_up_on() {
        let server = serve(|_, _, stream| {
            reply(
                stream,
                "416 Range Not Satisfiable",
                &[("Content-Range", "bytes */1234".to_string())],
                b"",
            )
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        fs::write(&dest, data(6 * MIB)).unwrap();
        let outcome =
            tokio::time::timeout(Duration::from_secs(5), run_with(&server, &dest, FAST)).await;
        let error = outcome.expect("the download must stop").unwrap_err();
        assert!(matches!(error, Error::BadResponse(_)), "{error:?}");
        assert_eq!(server.requests().len(), 2);

        let empty = tempfile::tempdir().unwrap();
        let outcome = tokio::time::timeout(
            Duration::from_secs(5),
            run_with(&server, &empty.path().join("none.aaxc"), FAST),
        )
        .await;
        assert!(matches!(
            outcome.expect("the download must stop"),
            Err(Error::BadResponse(_))
        ));
    }

    #[tokio::test]
    async fn starts_over_when_the_file_changed_between_attempts() {
        let old = data(600_000);
        let new = data(700_000).into_iter().rev().collect::<Vec<u8>>();
        let (first, second) = (old.clone(), new.clone());
        let server = serve(move |n, request, stream| match (n, request.range_start()) {
            (0, None) => {
                head(stream, "200 OK", &[], first.len());
                let _ = stream.write_all(&first[..250_000]);
            }
            (1, Some(from)) => {
                let headers = [(
                    "Content-Range",
                    format!("bytes {from}-{}/{}", second.len() - 1, second.len()),
                )];
                reply(
                    stream,
                    "206 Partial Content",
                    &headers,
                    &second[from as usize..],
                );
            }
            _ => reply(stream, "200 OK", &[], &second),
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        run_with(&server, &dest, FAST).await.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), new);
        assert_eq!(ranges(&server), [None, Some(250_000), None]);
    }

    #[tokio::test]
    async fn refuses_links_that_are_not_https() {
        let server = serve_file(data(10), true);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("book.aaxc");
        let cancel = AtomicBool::new(false);
        let error = download(&url(&server), &dest, &cancel, &|_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(error, Error::BadResponse(_)), "{error:?}");
        assert!(server.requests().is_empty() && !dest.exists());
    }

    #[tokio::test]
    async fn a_request_that_never_answers_can_be_cancelled() {
        let server = serve(|_, _, _| thread::sleep(Duration::from_secs(3)));
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            trigger.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let waiting = client().unwrap().get(url(&server)).send();
        let outcome = cancellable(&cancel, waiting).await;
        assert!(matches!(outcome, Err(Error::Cancelled)));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        let already = AtomicBool::new(true);
        assert!(matches!(
            cancellable(&already, async { 1 }).await,
            Err(Error::Cancelled)
        ));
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
        let outcome = fetch(
            &client().unwrap(),
            &url(&server),
            &dest,
            &mut None,
            &cancel,
            &|_, _| {},
        )
        .await;
        assert!(matches!(outcome, Err(Error::Incomplete)));
        assert_eq!(stored(&dest), 1000);
    }
}
