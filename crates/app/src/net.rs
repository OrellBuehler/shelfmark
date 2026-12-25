use std::error::Error;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Url, redirect};
use shelfmark_formats::sources;

use crate::R;

const REDIRECTS: usize = 5;

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113))
}

fn embedded(high: u16, low: u16) -> Ipv4Addr {
    Ipv4Addr::from(((high as u32) << 16) | low as u32)
}

fn public(ip: IpAddr) -> bool {
    let ip = match ip {
        IpAddr::V4(ip) => return public_v4(ip),
        IpAddr::V6(ip) => ip,
    };
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let s = ip.segments();
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return public_v4(embedded(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        return public_v4(embedded(s[1], s[2]));
    }
    (0x2000..0x4000).contains(&s[0])
        && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8))
        && !(s[0] == 0x3fff && s[1] < 0x1000)
}

fn check(url: &Url) -> R<()> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!(
            "Only http and https addresses can be fetched: {url}"
        ));
    }
    let host = url.host_str().ok_or_else(|| format!("No host in {url}"))?;
    match host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
    {
        Ok(ip) if !public(ip) => Err(format!("{host} is not a public address")),
        _ => Ok(()),
    }
}

struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            match addrs.iter().find(|addr| !public(addr.ip())) {
                Some(addr) => Err(format!(
                    "{host} resolves to {}, which is not a public address",
                    addr.ip()
                )
                .into()),
                None if addrs.is_empty() => Err(format!("{host} has no address").into()),
                None => Ok(Box::new(addrs.into_iter()) as Addrs),
            }
        })
    }
}

pub(crate) fn describe(err: &dyn Error) -> String {
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text = format!("{text}: {cause_text}");
        }
        source = cause.source();
    }
    text
}

fn client() -> R<reqwest::Client> {
    sources::client_builder()
        .no_proxy()
        .dns_resolver(PublicOnly)
        .redirect(redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= REDIRECTS {
                attempt.error("too many redirects")
            } else if let Err(err) = check(attempt.url()) {
                attempt.error(err)
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|err| describe(&err))
}

fn within(url: &Url, site: &str) -> bool {
    let host = url.host_str().unwrap_or_default();
    let under = host
        .strip_suffix(site)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
    url.scheme() == "https" && under
}

pub async fn download_from(
    site: &'static str,
    url: &str,
    file: &Path,
    max: u64,
    patience: Duration,
) -> R<u64> {
    let parsed = Url::parse(url).map_err(|_| format!("Not a web address: {url}"))?;
    if !within(&parsed, site) {
        return Err(format!("{url} is not on {site}"));
    }
    let client = sources::client_builder()
        .no_proxy()
        .dns_resolver(PublicOnly)
        .redirect(redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= REDIRECTS {
                attempt.error("too many redirects")
            } else if !within(attempt.url(), site) {
                attempt.error(format!("{site} sent the download elsewhere"))
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|err| describe(&err))?;
    let sent = client.get(parsed).timeout(patience).send().await;
    let mut resp = sent
        .and_then(reqwest::Response::error_for_status)
        .map_err(|err| describe(&err))?;
    let too_large = || format!("The download from {site} is too large");
    if resp.content_length().is_some_and(|size| size > max) {
        return Err(too_large());
    }
    let mut out = std::fs::File::create(file).map_err(|err| err.to_string())?;
    let mut size = 0u64;
    while let Some(chunk) = resp.chunk().await.map_err(|err| describe(&err))? {
        size += chunk.len() as u64;
        if size > max {
            return Err(too_large());
        }
        out.write_all(&chunk).map_err(|err| err.to_string())?;
    }
    Ok(size)
}

pub async fn fetch_cover(url: &str) -> R<Vec<u8>> {
    let parsed = Url::parse(url).map_err(|_| format!("Not a web address: {url}"))?;
    check(&parsed)?;
    sources::fetch_cover_with(&client()?, parsed.as_str())
        .await
        .map_err(|err| describe(&err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_stay_on_the_named_site() {
        let on = |url: &str| within(&Url::parse(url).unwrap(), "gutenberg.org");
        assert!(on("https://www.gutenberg.org/ebooks/84.epub3.images"));
        assert!(on("https://gutenberg.org/cache/epub/84/pg84.epub"));
        assert!(!on("http://www.gutenberg.org/ebooks/84.epub3.images"));
        assert!(!on("https://evilgutenberg.org/x"));
        assert!(!on("https://gutenberg.org.evil.example/x"));
        assert!(!on("https://127.0.0.1/gutenberg.org"));

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("book.epub");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let wait = Duration::from_secs(1);
        let refused = rt.block_on(download_from(
            "gutenberg.org",
            "https://example.org/a.epub",
            &file,
            10,
            wait,
        ));
        assert_eq!(
            refused,
            Err("https://example.org/a.epub is not on gutenberg.org".to_string())
        );
        assert!(
            rt.block_on(download_from("gutenberg.org", "not a url", &file, 10, wait))
                .is_err()
        );
        assert!(!file.exists());
    }

    #[test]
    fn only_globally_reachable_addresses_count_as_public() {
        let private = [
            "0.0.0.0",
            "0.1.2.3",
            "10.1.2.3",
            "100.64.0.1",
            "100.100.100.200",
            "100.127.255.255",
            "127.0.0.1",
            "127.255.0.9",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.192",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.1.10",
            "198.18.0.1",
            "198.51.100.7",
            "203.0.113.9",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::127.0.0.1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:10.0.0.1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b:1::1",
            "100::1",
            "2001::1",
            "2001:db8::1",
            "2001:10::1",
            "2002:7f00:1::1",
            "2002:c0a8:101::1",
            "3fff::1",
            "fc00::1",
            "fd00:ec2::254",
            "fe80::1",
            "fec0::1",
            "ff02::1",
        ];
        for ip in private {
            assert!(!public(ip.parse().unwrap()), "{ip} counted as public");
        }
        let reachable = [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "172.15.255.255",
            "172.32.0.1",
            "192.0.1.1",
            "192.169.0.1",
            "198.20.0.1",
            "223.255.255.255",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2002:808:808::1",
            "2001:4860:4860::8888",
            "2606:4700:4700::1111",
            "3ffe::1",
        ];
        for ip in reachable {
            assert!(public(ip.parse().unwrap()), "{ip} counted as private");
        }
    }

    #[test]
    fn addresses_are_checked_before_anything_is_fetched() {
        let refused = [
            "file:///etc/passwd",
            "ftp://example.org/cover.jpg",
            "gopher://example.org/",
            "http://127.0.0.1:9/cover.jpg",
            "http://[::1]/cover.jpg",
            "http://[::ffff:7f00:1]/cover.jpg",
            "http://2130706433/cover.jpg",
            "http://0x7f.1/cover.jpg",
            "http://017700000001/cover.jpg",
            "https://169.254.169.254/latest/meta-data/",
            "http://10.0.0.1/",
            "http://[fd00:ec2::254]/",
        ];
        for url in refused {
            assert!(check(&Url::parse(url).unwrap()).is_err(), "{url} allowed");
        }
        for url in [
            "https://covers.openlibrary.org/b/id/1-L.jpg",
            "http://books.google.com/books/content?id=x",
            "https://8.8.8.8/x",
        ] {
            assert_eq!(check(&Url::parse(url).unwrap()), Ok(()), "{url} refused");
        }
    }

    #[test]
    fn fetching_a_private_address_fails_without_connecting() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = runtime
            .block_on(fetch_cover("http://127.0.0.1:9/cover.jpg"))
            .unwrap_err();
        assert!(err.contains("not a public address"), "{err}");
        assert!(
            runtime
                .block_on(fetch_cover("not a url"))
                .unwrap_err()
                .starts_with("Not a web address")
        );
    }

    #[test]
    fn names_that_resolve_to_private_addresses_are_refused() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = match runtime.block_on(PublicOnly.resolve("localhost".parse().unwrap())) {
            Ok(_) => panic!("localhost resolved"),
            Err(err) => err.to_string(),
        };
        assert!(err.contains("not a public address"), "{err}");
    }
}
