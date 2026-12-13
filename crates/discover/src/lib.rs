pub mod apple;
pub mod audible;
pub mod gutenberg;
pub mod lang;
pub mod openlibrary;
mod owned;
pub mod profile;
pub mod wikidata;
#[cfg(test)]
mod testserver;

use reqwest::Url;
use serde_json::Value;
use shelfmark_formats::sources::client_builder;
use shelfmark_model::{DiscoverCountry, DiscoverItem, DiscoverLink};

pub use owned::Owned;
pub use profile::Profile;

pub const DEFAULT_COUNTRY: &str = "us";

const REPOSITORY: &str = "https://github.com/OrellBuehler/shelfmark";
const MAX_BODY: usize = 8 << 20;
const SLOW: std::time::Duration = std::time::Duration::from_secs(30);

const COUNTRIES: &[(&str, &str, &str)] = &[
    ("ar", "Argentina", "com"),
    ("au", "Australia", "com.au"),
    ("at", "Austria", "de"),
    ("be", "Belgium", "fr"),
    ("br", "Brazil", "com.br"),
    ("ca", "Canada", "ca"),
    ("cl", "Chile", "com"),
    ("co", "Colombia", "com"),
    ("cz", "Czechia", "com"),
    ("dk", "Denmark", "com"),
    ("fi", "Finland", "com"),
    ("fr", "France", "fr"),
    ("de", "Germany", "de"),
    ("gr", "Greece", "com"),
    ("hu", "Hungary", "com"),
    ("in", "India", "in"),
    ("ie", "Ireland", "co.uk"),
    ("it", "Italy", "it"),
    ("jp", "Japan", "co.jp"),
    ("lu", "Luxembourg", "de"),
    ("mx", "Mexico", "com"),
    ("nl", "Netherlands", "com"),
    ("nz", "New Zealand", "com.au"),
    ("no", "Norway", "com"),
    ("pl", "Poland", "com"),
    ("pt", "Portugal", "com"),
    ("es", "Spain", "es"),
    ("se", "Sweden", "com"),
    ("ch", "Switzerland", "de"),
    ("gb", "United Kingdom", "co.uk"),
    ("us", "United States", "com"),
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Http(#[from] reqwest::Error),
    #[error("{0} answered with an unexpected response")]
    Unexpected(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Country {
    pub code: &'static str,
    pub name: &'static str,
    pub audible: &'static str,
}

pub fn country(code: &str) -> Country {
    let code = code.trim().to_lowercase();
    let (code, name, audible) = COUNTRIES
        .iter()
        .find(|c| c.0 == code)
        .or_else(|| COUNTRIES.iter().find(|c| c.0 == DEFAULT_COUNTRY))
        .copied()
        .unwrap_or((DEFAULT_COUNTRY, "United States", "com"));
    Country {
        code,
        name,
        audible,
    }
}

pub fn countries() -> Vec<DiscoverCountry> {
    COUNTRIES
        .iter()
        .map(|c| DiscoverCountry {
            code: c.0.into(),
            name: c.1.into(),
        })
        .collect()
}

pub fn client() -> Result<reqwest::Client> {
    let agent = format!("Shelfmark/{} ({REPOSITORY})", env!("CARGO_PKG_VERSION"));
    Ok(client_builder().user_agent(agent).build()?)
}

pub(crate) async fn get_json(
    client: &reqwest::Client,
    url: &str,
    params: &[(&str, &str)],
) -> Result<Value> {
    read_json(client.get(url).query(params), url).await
}

pub(crate) async fn get_json_slowly(
    client: &reqwest::Client,
    url: &str,
    params: &[(&str, &str)],
) -> Result<Value> {
    read_json(client.get(url).query(params).timeout(SLOW), url).await
}

pub(crate) async fn get_text(
    client: &reqwest::Client,
    url: &str,
    params: &[(&str, &str)],
) -> Result<String> {
    let body = read(client.get(url).query(params), url).await?;
    String::from_utf8(body).map_err(|_| Error::Unexpected(resp_host(url)))
}

async fn read(request: reqwest::RequestBuilder, url: &str) -> Result<Vec<u8>> {
    let mut resp = request.send().await?.error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if body.len() + chunk.len() > MAX_BODY {
            return Err(Error::Unexpected(resp_host(url)));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn read_json(request: reqwest::RequestBuilder, url: &str) -> Result<Value> {
    let body = read(request, url).await?;
    serde_json::from_slice(&body).map_err(|_| Error::Unexpected(resp_host(url)))
}

fn resp_host(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| url.to_string())
}

pub(crate) fn tokens(text: &str) -> Vec<String> {
    shelfmark_formats::sources::tokens(&deunicode::deunicode(text))
}

pub(crate) fn text(v: &Value, key: &str) -> Option<String> {
    let s = v.get(key)?.as_str()?.trim();
    (!s.is_empty()).then(|| s.to_string())
}

pub(crate) fn secure(url: &str) -> bool {
    url.starts_with("https://")
}

pub(crate) fn year(date: &str) -> Option<i32> {
    let y: i32 = date.get(..4)?.parse().ok()?;
    (1000..=9999).contains(&y).then_some(y)
}

fn link(label: &str, base: &str, params: &[(&str, &str)]) -> Option<DiscoverLink> {
    let url = if params.is_empty() {
        Url::parse(base)
    } else {
        Url::parse_with_params(base, params)
    };
    Some(DiscoverLink {
        label: label.into(),
        url: url.ok()?.into(),
    })
}

pub fn links(item: &DiscoverItem, country: Country) -> Vec<DiscoverLink> {
    let (source, id) = item.key.split_once(':').unwrap_or(("", ""));
    let plain = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric());
    let asin = item.asin.as_deref().filter(|a| plain(a));
    let query = format!(
        "{} {}",
        item.title,
        item.authors.first().map_or("", String::as_str)
    );
    let query = query.trim();
    let shop = country.audible;
    let mut out = Vec::new();
    if source == "apple"
        && let Some(url) = item.url.as_deref().filter(|u| secure(u))
    {
        out.extend(link("Apple Books", url, &[]));
    }
    if let Some(book) = item.gutenberg_id {
        out.extend(link(
            "Project Gutenberg",
            &format!("https://www.gutenberg.org/ebooks/{book}"),
            &[],
        ));
    }
    if source == "ol" && plain(id) {
        out.extend(link(
            "Open Library",
            &format!("https://openlibrary.org/works/{id}"),
            &[],
        ));
    } else {
        out.extend(link(
            "Open Library",
            "https://openlibrary.org/search",
            &[("q", query)],
        ));
    }
    match asin {
        Some(asin) => out.extend(link(
            "Audible",
            &format!("https://www.audible.{shop}/pd/{asin}"),
            &[],
        )),
        None => out.extend(link(
            "Audible",
            &format!("https://www.audible.{shop}/search"),
            &[("keywords", query)],
        )),
    }
    out.extend(link(
        "Google Books",
        "https://www.google.com/search",
        &[("tbm", "bks"), ("q", query)],
    ));
    out.extend(link(
        "Amazon",
        &format!("https://www.amazon.{shop}/s"),
        &[("k", query)],
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_countries_fall_back() {
        assert_eq!(country("CH").audible, "de");
        assert_eq!(country(" gb ").name, "United Kingdom");
        assert_eq!(country("zz").code, "us");
        assert_eq!(country("../x").code, "us");
        assert!(countries().iter().any(|c| c.code == "ch"));
    }

    #[test]
    fn links_point_at_the_source_and_search_elsewhere() {
        let item = DiscoverItem {
            key: "ol:OL45804W".into(),
            title: "Fantastic Mr Fox & Co".into(),
            authors: vec!["Roald Dahl".into()],
            ..Default::default()
        };
        let got = links(&item, country("ch"));
        let urls: Vec<&str> = got.iter().map(|l| l.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://openlibrary.org/works/OL45804W",
                "https://www.audible.de/search?keywords=Fantastic+Mr+Fox+%26+Co+Roald+Dahl",
                "https://www.google.com/search?tbm=bks&q=Fantastic+Mr+Fox+%26+Co+Roald+Dahl",
                "https://www.amazon.de/s?k=Fantastic+Mr+Fox+%26+Co+Roald+Dahl",
            ]
        );

        let item = DiscoverItem {
            key: "audible:B003ZWFO7E".into(),
            asin: Some("B003ZWFO7E".into()),
            title: "The Way of Kings".into(),
            ..Default::default()
        };
        let got = links(&item, country("us"));
        assert_eq!(got[1].url, "https://www.audible.com/pd/B003ZWFO7E");
        assert_eq!(
            got[0].url,
            "https://openlibrary.org/search?q=The+Way+of+Kings"
        );
    }

    #[test]
    fn links_never_carry_unsafe_addresses() {
        let item = DiscoverItem {
            key: "apple:1".into(),
            asin: Some("../../evil".into()),
            url: Some("javascript:alert(1)".into()),
            title: "T".into(),
            ..Default::default()
        };
        let got = links(&item, country("us"));
        assert!(got.iter().all(|l| l.url.starts_with("https://")));
        assert!(got.iter().all(|l| l.label != "Apple Books"));
        assert!(got.iter().all(|l| !l.url.contains("evil")));

        let item = DiscoverItem {
            key: "gutenberg:1342".into(),
            gutenberg_id: Some(1342),
            title: "Pride and Prejudice".into(),
            ..Default::default()
        };
        let got = links(&item, country("us"));
        assert_eq!(got[0].label, "Project Gutenberg");
        assert_eq!(got[0].url, "https://www.gutenberg.org/ebooks/1342");
        assert_eq!(got[1].label, "Open Library");

        let item = DiscoverItem {
            key: "ol:../../x".into(),
            title: "T".into(),
            ..Default::default()
        };
        assert_eq!(
            links(&item, country("us"))[0].url,
            "https://openlibrary.org/search?q=T"
        );
    }
}
