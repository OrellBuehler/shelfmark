use serde_json::Value;
use shelfmark_model::{DiscoverItem, EntryKind};

use crate::{Error, Result, get_json, secure, text, year};

pub const BASE: &str = "https://itunes.apple.com";

const COVER_SIZE: &str = "600x600bb.jpg";

pub async fn chart(
    client: &reqwest::Client,
    base: &str,
    country: &str,
    kind: EntryKind,
    limit: usize,
) -> Result<Vec<DiscoverItem>> {
    if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err(Error::Unexpected(format!("country {country:?}")));
    }
    let feed = match kind {
        EntryKind::Audiobook => "topaudiobooks",
        _ => "toppaidebooks",
    };
    let limit = limit.min(100);
    let url = format!("{base}/{country}/rss/{feed}/limit={limit}/json");
    Ok(parse_feed(&get_json(client, &url, &[]).await?, kind))
}

fn label(v: &Value, key: &str) -> Option<String> {
    text(&v[key], "label")
}

fn page(link: &Value) -> Option<String> {
    let links = link
        .as_array()
        .map_or(std::slice::from_ref(link), Vec::as_slice);
    links
        .iter()
        .map(|l| &l["attributes"])
        .find(|a| a["rel"].as_str() == Some("alternate"))
        .and_then(|a| text(a, "href"))
        .filter(|u| secure(u))
}

fn cover(images: &Value) -> (Option<String>, Option<String>) {
    let Some(url) = images
        .as_array()
        .and_then(|a| a.last())
        .and_then(|i| text(i, "label"))
        .filter(|u| secure(u))
    else {
        return (None, None);
    };
    let Some((folder, _)) = url.rsplit_once('/') else {
        return (Some(url), None);
    };
    let isbn = folder
        .rsplit('/')
        .next()
        .and_then(|name| name.split('.').next())
        .filter(|n| n.len() == 13 && n.bytes().all(|b| b.is_ascii_digit()))
        .filter(|n| n.starts_with("978") || n.starts_with("979"))
        .map(str::to_string);
    (Some(format!("{folder}/{COVER_SIZE}")), isbn)
}

fn authors(artist: &str) -> Vec<String> {
    artist
        .split(" & ")
        .flat_map(|part| part.split(", "))
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn parse_feed(json: &Value, kind: EntryKind) -> Vec<DiscoverItem> {
    let entry = &json["feed"]["entry"];
    let entries = entry
        .as_array()
        .map_or(std::slice::from_ref(entry), Vec::as_slice);
    let mut out = Vec::new();
    for e in entries {
        let id =
            text(&e["id"]["attributes"], "im:id").filter(|i| i.bytes().all(|b| b.is_ascii_digit()));
        let (Some(id), Some(title)) = (id, label(e, "im:name")) else {
            continue;
        };
        let (cover_url, isbn) = cover(&e["im:image"]);
        out.push(DiscoverItem {
            key: format!("apple:{id}"),
            kind,
            title,
            authors: label(e, "im:artist")
                .map(|a| authors(&a))
                .unwrap_or_default(),
            year: label(e, "im:releaseDate").and_then(|d| year(&d)),
            description: label(e, "summary"),
            cover_url,
            subjects: text(&e["category"]["attributes"], "label")
                .into_iter()
                .collect(),
            isbn,
            url: page(&e["link"]),
            ..Default::default()
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testserver::{block, serve};

    fn entry(id: &str, name: &str) -> Value {
        json!({
            "im:name": {"label": name},
            "im:image": [
                {"label": "https://is1-ssl.mzstatic.com/image/thumb/P/v4/13/05/9783641332433.jpg/0x55bb.png"},
                {"label": "https://is1-ssl.mzstatic.com/image/thumb/P/v4/13/05/9783641332433.jpg/0x170bb.png"}
            ],
            "summary": {"label": "A blizzard."},
            "link": {"attributes": {"rel": "alternate", "href": "https://books.apple.com/ch/book/x/id1?uo=2"}},
            "id": {"label": "https://books.apple.com/ch/book/x/id1?uo=2", "attributes": {"im:id": id}},
            "im:artist": {"label": "Freida McFadden & Someone Else"},
            "category": {"attributes": {"term": "Mysteries & Thrillers", "label": "Krimis und Thriller"}},
            "im:releaseDate": {"label": "2026-10-01T00:00:00-07:00"}
        })
    }

    #[test]
    fn feeds_are_parsed() {
        let json = json!({"feed": {"entry": [
            entry("6761611796", "Der Unfall"),
            {
                "im:name": {"label": "Audio"},
                "id": {"attributes": {"im:id": "7"}},
                "im:image": [{"label": "http://insecure.example/a.jpg/0x170bb.png"}],
                "link": [
                    {"attributes": {"rel": "enclosure", "href": "https://audio.example/preview.m4a"}},
                    {"attributes": {"rel": "alternate", "href": "https://books.apple.com/ch/audiobook/a/id7"}}
                ]
            },
            entry("x1", "Odd id"),
            {"id": {"attributes": {"im:id": "9"}}}
        ]}});
        let got = parse_feed(&json, EntryKind::Ebook);
        assert_eq!(got.len(), 2);
        let a = &got[0];
        assert_eq!(
            (a.key.as_str(), a.title.as_str()),
            ("apple:6761611796", "Der Unfall")
        );
        assert_eq!(a.authors, ["Freida McFadden", "Someone Else"]);
        assert_eq!(a.year, Some(2026));
        assert_eq!(a.description.as_deref(), Some("A blizzard."));
        assert_eq!(
            a.cover_url.as_deref(),
            Some(
                "https://is1-ssl.mzstatic.com/image/thumb/P/v4/13/05/9783641332433.jpg/600x600bb.jpg"
            )
        );
        assert_eq!(a.isbn.as_deref(), Some("9783641332433"));
        assert_eq!(a.subjects, ["Krimis und Thriller"]);
        assert_eq!(
            a.url.as_deref(),
            Some("https://books.apple.com/ch/book/x/id1?uo=2")
        );
        let b = &got[1];
        assert_eq!((b.cover_url.as_ref(), b.isbn.as_ref()), (None, None));
        assert_eq!(
            b.url.as_deref(),
            Some("https://books.apple.com/ch/audiobook/a/id7")
        );
        assert!(b.authors.is_empty());

        let single = json!({"feed": {"entry": entry("5", "Only one")}});
        assert_eq!(
            parse_feed(&single, EntryKind::Audiobook)[0].kind,
            EntryKind::Audiobook
        );
        assert!(parse_feed(&json!({"feed": {}}), EntryKind::Ebook).is_empty());
    }

    #[test]
    fn charts_are_requested_per_country_and_kind() {
        let server = serve(200, r#"{"feed":{"entry":[]}}"#);
        let client = crate::client().unwrap();
        block(chart(&client, &server.base, "ch", EntryKind::Ebook, 50)).unwrap();
        block(chart(
            &client,
            &server.base,
            "de",
            EntryKind::Audiobook,
            500,
        ))
        .unwrap();
        assert!(block(chart(&client, &server.base, "../", EntryKind::Ebook, 5)).is_err());
        assert!(block(chart(&client, &server.base, "CH", EntryKind::Ebook, 5)).is_err());
        assert_eq!(
            server.targets(),
            [
                "/ch/rss/toppaidebooks/limit=50/json",
                "/de/rss/topaudiobooks/limit=100/json"
            ]
        );
    }
}
