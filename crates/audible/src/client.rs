use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::identity::Account;
use crate::sign::signature_headers;
use crate::{Error, Result};

const USER_AGENT: &str = "Audible/671 CFNetwork/1240.0.4 Darwin/20.6.0";
const PAGE_SIZE: usize = 200;
const MAX_PAGES: usize = 50;
const PAGE_PAUSE: Duration = Duration::from_millis(400);
const MAX_COVER: usize = 5 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteBook {
    pub asin: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub authors: Vec<String>,
    pub narrators: Vec<String>,
    pub series: Option<String>,
    pub series_index: Option<f64>,
    pub publisher: Option<String>,
    pub language: Option<String>,
    pub release_date: Option<String>,
    pub duration_ms: u64,
    pub description: Option<String>,
    pub cover_url: Option<String>,
    pub purchase_date: Option<String>,
}

pub(crate) fn text(v: &Value, key: &str) -> Option<String> {
    v[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn names(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .map(|l| l.iter().filter_map(|p| text(p, "name")).collect())
        .unwrap_or_default()
}

pub fn parse_library(body: &Value) -> Vec<RemoteBook> {
    let Some(items) = body["items"].as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|it| {
            matches!(
                it["content_delivery_type"].as_str(),
                Some("SinglePartBook" | "MultiPartBook")
            )
        })
        .filter_map(|it| {
            let series = it["series"].as_array().and_then(|s| s.first());
            Some(RemoteBook {
                asin: text(it, "asin")?,
                title: text(it, "title")?,
                subtitle: text(it, "subtitle"),
                authors: names(it, "authors"),
                narrators: names(it, "narrators"),
                series: series.and_then(|s| text(s, "title")),
                series_index: series
                    .and_then(|s| text(s, "sequence"))
                    .and_then(|s| s.parse().ok()),
                publisher: text(it, "publisher_name"),
                language: text(it, "language"),
                release_date: text(it, "release_date").or_else(|| text(it, "issue_date")),
                duration_ms: it["runtime_length_min"]
                    .as_u64()
                    .unwrap_or(0)
                    .saturating_mul(60_000),
                description: text(it, "publisher_summary")
                    .or_else(|| text(it, "merchandising_summary")),
                cover_url: text(&it["product_images"], "500"),
                purchase_date: text(it, "purchase_date"),
            })
        })
        .collect()
}

fn builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(60))
}

pub(crate) fn http() -> Result<reqwest::Client> {
    Ok(builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

pub async fn fetch_library(
    account: &Account,
    cancel: &AtomicBool,
    on_page: &(dyn Fn(usize) + Sync),
) -> Result<Vec<RemoteBook>> {
    let (domain, signer) = account.session()?;
    let client = http()?;
    let mut out = Vec::new();
    for page in 1..=MAX_PAGES {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let path = format!(
            "/1.0/library?num_results={PAGE_SIZE}&page={page}&response_groups=product_desc,contributors,series,product_attrs,media,product_extended_attrs&image_sizes=500&sort_by=-PurchaseDate"
        );
        let mut request = client
            .get(format!("https://api.audible.{domain}{path}"))
            .header("Accept", "application/json");
        for (name, value) in signature_headers(&signer, "GET", &path, "")? {
            request = request.header(name, value);
        }
        let response = request.send().await?;
        let status = response.status();
        if !status.is_success() {
            let message = echo(&response.text().await.unwrap_or_default());
            return Err(Error::Api {
                status: status.as_u16(),
                message,
            });
        }
        let body: Value = response.json().await?;
        let count = body["items"].as_array().map_or(0, Vec::len);
        out.extend(parse_library(&body));
        on_page(out.len());
        if count < PAGE_SIZE {
            break;
        }
        std::thread::sleep(PAGE_PAUSE);
    }
    Ok(out)
}

pub(crate) fn redact_ids(message: &str) -> String {
    let mut out = String::new();
    let mut rest = message;
    while let Some(open) = rest.find("[A") {
        let tail = &rest[open + 1..];
        match tail.find(']') {
            Some(close)
                if (11..=21).contains(&close)
                    && tail[..close]
                        .chars()
                        .all(|c| c.is_alphanumeric() || c == '_') =>
            {
                out.push_str(&rest[..open]);
                out.push_str("[##############]");
                rest = &tail[close + 1..];
            }
            _ => {
                out.push_str(&rest[..open + 2]);
                rest = &rest[open + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn echo(text: &str) -> String {
    redact_ids(text).chars().take(200).collect()
}

pub(crate) fn secure(url: &str) -> bool {
    url.starts_with("https://")
}

pub async fn fetch_cover(url: &str) -> Option<Vec<u8>> {
    if !secure(url) {
        return None;
    }
    read_cover(url).await
}

async fn read_cover(url: &str) -> Option<Vec<u8>> {
    let mut response = builder().build().ok()?.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_COVER as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_COVER {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::testserver::{reply, serve};

    #[test]
    fn maps_books_and_skips_podcasts() {
        let body: Value = serde_json::from_str(
            r#"{"items":[
              {"asin":"B01GSIZ5AC","title":"Ego Is the Enemy","subtitle":"Sub","content_delivery_type":"SinglePartBook",
               "authors":[{"asin":"x","name":"Ryan Holiday"}],"narrators":[{"name":"Ryan Holiday"}],
               "series":[{"title":"Stoic","sequence":"2"}],"publisher_name":"Penguin","language":"english",
               "release_date":"2016-06-14","runtime_length_min":416,"publisher_summary":"<p>Text</p>",
               "product_images":{"500":"https://m.media-amazon.com/images/I/x._SL500_.jpg"},"purchase_date":"2020-01-01T00:00:00Z"},
              {"asin":"B0POD","title":"A Podcast","content_delivery_type":"PodcastParent"},
              {"asin":"B0NOTITLE","content_delivery_type":"MultiPartBook"},
              {"asin":"B0752ZQR33","title":"Why We Sleep","content_delivery_type":"MultiPartBook","series":[]}
            ]}"#,
        )
        .unwrap();
        let books = parse_library(&body);
        assert_eq!(books.len(), 2);
        let b = &books[0];
        assert_eq!(b.asin, "B01GSIZ5AC");
        assert_eq!(b.authors, ["Ryan Holiday"]);
        assert_eq!(
            (b.series.as_deref(), b.series_index),
            (Some("Stoic"), Some(2.0))
        );
        assert_eq!(b.duration_ms, 416 * 60_000);
        assert!(b.cover_url.as_deref().unwrap().starts_with("https://"));
        assert_eq!(books[1].series, None);
        assert!(parse_library(&serde_json::json!({})).is_empty());
    }

    const BIG: usize = 64 << 20;

    fn streamed(total: usize, declare: bool) -> (crate::testserver::Server, Arc<AtomicUsize>) {
        let written = Arc::new(AtomicUsize::new(0));
        let count = written.clone();
        let server = serve(move |_, _, stream| {
            let mut text =
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: image/jpeg\r\n".to_string();
            if declare {
                text.push_str(&format!("Content-Length: {total}\r\n"));
            }
            text.push_str("\r\n");
            if stream.write_all(text.as_bytes()).is_err() {
                return;
            }
            let chunk = vec![0xffu8; 64 * 1024];
            while count.load(Ordering::SeqCst) < total {
                if stream.write_all(&chunk).is_err() {
                    break;
                }
                count.fetch_add(chunk.len(), Ordering::SeqCst);
            }
        });
        (server, written)
    }

    #[tokio::test]
    async fn stops_reading_an_oversized_cover_early() {
        for declare in [true, false] {
            let (server, written) = streamed(BIG, declare);
            assert_eq!(
                read_cover(&format!("{}/c.jpg", server.base)).await,
                None,
                "{declare}"
            );
            std::thread::sleep(Duration::from_millis(200));
            let sent = written.load(Ordering::SeqCst);
            assert!(
                sent < BIG / 2,
                "declared {declare}: the server could send {sent} bytes"
            );
        }
    }

    #[tokio::test]
    async fn reads_covers_up_to_the_limit_and_nothing_else() {
        let image = vec![0xffu8; 1000];
        let body = image.clone();
        let server = serve(move |n, _, stream| match n {
            0 => reply(stream, "200 OK", &[], &body),
            _ => reply(stream, "404 Not Found", &[], b"nope"),
        });
        let url = format!("{}/c.jpg", server.base);
        assert_eq!(read_cover(&url).await, Some(image));
        assert_eq!(read_cover(&url).await, None);
        assert_eq!(fetch_cover(&url).await, None);
        let exact = vec![1u8; MAX_COVER];
        let body = exact.clone();
        let server = serve(move |_, _, stream| reply(stream, "200 OK", &[], &body));
        assert_eq!(
            read_cover(&format!("{}/c.jpg", server.base))
                .await
                .map(|b| b.len()),
            Some(exact.len())
        );
        let long = vec![1u8; MAX_COVER + 1];
        let server = serve(move |_, _, stream| reply(stream, "200 OK", &[], &long));
        assert_eq!(read_cover(&format!("{}/c.jpg", server.base)).await, None);
    }

    #[tokio::test]
    async fn signed_calls_do_not_follow_redirects() {
        let elsewhere = serve(|_, _, stream| reply(stream, "200 OK", &[], b"credentials welcome"));
        let target = format!("{}/steal", elsewhere.base);
        let server = serve(move |_, _, stream| {
            reply(
                stream,
                "302 Found",
                &[("Location", target.clone())],
                b"moved",
            );
        });
        let response = http()
            .unwrap()
            .get(format!("{}/1.0/library", server.base))
            .header("x-adp-token", "secret")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), 302);
        assert!(elsewhere.requests().is_empty());
    }

    #[test]
    fn a_huge_runtime_does_not_overflow() {
        let body = serde_json::json!({"items": [
            {"asin": "B0HUGE", "title": "Long", "content_delivery_type": "SinglePartBook", "runtime_length_min": u64::MAX}
        ]});
        assert_eq!(parse_library(&body)[0].duration_ms, u64::MAX);
    }
}
