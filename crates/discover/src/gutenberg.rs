use shelfmark_model::{DiscoverItem, EntryKind};

use crate::lang::Language;
use crate::{Error, Result, get_text};

pub const BASE: &str = "https://www.gutenberg.org";

pub fn epub_url(id: u32) -> String {
    format!("{BASE}/ebooks/{id}.epub3.images")
}

async fn feed(client: &reqwest::Client, base: &str, query: &str) -> Result<String> {
    let url = format!("{base}/ebooks/search.opds/");
    get_text(
        client,
        &url,
        &[("sort_order", "downloads"), ("query", query)],
    )
    .await
}

fn parsed(base: &str, xml: &str, language: Option<Language>) -> Result<Vec<DiscoverItem>> {
    parse_feed(xml, language).ok_or_else(|| Error::Unexpected(base.to_string()))
}

pub async fn popular(
    client: &reqwest::Client,
    base: &str,
    language: Language,
) -> Result<Vec<DiscoverItem>> {
    let xml = feed(client, base, &format!("l.{}", language.short)).await?;
    parsed(base, &xml, Some(language))
}

pub async fn search(client: &reqwest::Client, base: &str, text: &str) -> Result<Vec<DiscoverItem>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    parsed(base, &feed(client, base, text).await?, None)
}

fn book_id(entry: &str) -> Option<u32> {
    let number = entry
        .strip_prefix("https://www.gutenberg.org/ebooks/")?
        .strip_suffix(".opds")?;
    number.parse().ok().filter(|&id| id > 0)
}

fn counted(text: &str) -> bool {
    let number = text
        .strip_suffix(" downloads")
        .or_else(|| text.strip_suffix(" download"));
    number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn plain(title: &str, language: Language) -> &str {
    let named = title.strip_suffix(')').and_then(|t| t.rsplit_once(" ("));
    match named {
        Some((head, name)) if name.eq_ignore_ascii_case(language.name) => head.trim(),
        _ => title,
    }
}

pub fn parse_feed(xml: &str, language: Option<Language>) -> Option<Vec<DiscoverItem>> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let entries = doc
        .root_element()
        .children()
        .filter(|n| n.tag_name().name() == "entry");
    let mut out = Vec::new();
    for entry in entries {
        let text = |name: &str| {
            let found = entry.children().find(|c| c.tag_name().name() == name)?;
            let text = found.text()?.trim();
            (!text.is_empty()).then(|| text.to_string())
        };
        let (Some(id), Some(title)) = (text("id").and_then(|id| book_id(&id)), text("title"))
        else {
            continue;
        };
        let title = match language {
            Some(language) => plain(&title, language).to_string(),
            None => title,
        };
        out.push(DiscoverItem {
            key: format!("gutenberg:{id}"),
            kind: EntryKind::Ebook,
            title,
            authors: text("content")
                .into_iter()
                .filter(|by| !counted(by))
                .collect(),
            cover_url: Some(format!("{BASE}/cache/epub/{id}/pg{id}.cover.medium.jpg")),
            language: language.map(|l| l.code.to_string()),
            url: Some(format!("{BASE}/ebooks/{id}")),
            gutenberg_id: Some(id),
            ..Default::default()
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::language;
    use crate::testserver::{block, serve};

    const FEED: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:opds="http://opds-spec.org/2010/catalog">
<id>http://www.gutenberg.org/ebooks/search.opds/?sort_order=downloads&amp;query=l.de</id>
<title>Books:  Language: German </title>
<entry>
<id>https://www.gutenberg.org/ebooks/search.opds/?sort_order=title</id>
<title>Sort Alphabetically</title>
</entry>
<entry>
<id>https://www.gutenberg.org/ebooks/2229.opds</id>
<title>Faust: Der Tragödie erster Teil (German)</title>
<content type="text">Johann Wolfgang von Goethe</content>
<link type="image/png" rel="http://opds-spec.org/image/thumbnail" href="data:image/png;base64,AAAA"/>
</entry>
<entry>
<id>https://www.gutenberg.org/ebooks/5200.opds</id>
<title>Metamorphosis &amp; Co (Illustrated)</title>
<content type="text">250 downloads</content>
</entry>
<entry><id>https://www.gutenberg.org/ebooks/x.opds</id><title>Odd</title></entry>
<entry><id>https://www.gutenberg.org/ebooks/7.opds</id><title> </title></entry>
</feed>"#;

    #[test]
    fn a_catalog_feed_is_parsed() {
        let german = language("deu").unwrap();
        let got = parse_feed(FEED, Some(german)).unwrap();
        assert_eq!(got.len(), 2);
        let a = &got[0];
        assert_eq!(a.key, "gutenberg:2229");
        assert_eq!(a.gutenberg_id, Some(2229));
        assert_eq!(a.title, "Faust: Der Tragödie erster Teil");
        assert_eq!(a.authors, ["Johann Wolfgang von Goethe"]);
        assert_eq!(a.language.as_deref(), Some("deu"));
        assert_eq!(
            a.cover_url.as_deref(),
            Some("https://www.gutenberg.org/cache/epub/2229/pg2229.cover.medium.jpg")
        );
        assert_eq!(
            a.url.as_deref(),
            Some("https://www.gutenberg.org/ebooks/2229")
        );
        assert_eq!(got[1].title, "Metamorphosis & Co (Illustrated)");
        assert!(got[1].authors.is_empty());

        let found = parse_feed(FEED, None).unwrap();
        assert_eq!(found[0].title, "Faust: Der Tragödie erster Teil (German)");
        assert_eq!(found[0].language, None);
        assert_eq!(parse_feed("<feed/>", None), Some(Vec::new()));
        assert_eq!(parse_feed("<html>", None), None);
        assert_eq!(
            epub_url(84),
            "https://www.gutenberg.org/ebooks/84.epub3.images"
        );
    }

    #[test]
    fn the_most_downloaded_books_and_searches_are_requested_from_the_catalog() {
        let server = serve(200, FEED);
        let client = crate::client().unwrap();
        let german = language("de").unwrap();
        assert_eq!(
            block(popular(&client, &server.base, german)).unwrap().len(),
            2
        );
        block(search(&client, &server.base, " pride & prejudice ")).unwrap();
        assert!(
            block(search(&client, &server.base, " "))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            server.targets(),
            [
                "/ebooks/search.opds/?sort_order=downloads&query=l.de",
                "/ebooks/search.opds/?sort_order=downloads&query=pride+%26+prejudice"
            ]
        );
        let broken = serve(200, "<html>");
        assert!(block(search(&client, &broken.base, "x")).is_err());
    }
}
