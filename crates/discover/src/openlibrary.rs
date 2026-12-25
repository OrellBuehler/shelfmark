use serde_json::Value;
use shelfmark_model::{DiscoverItem, EntryKind};

use crate::{Result, get_json, text, tokens};

pub const BASE: &str = "https://openlibrary.org";

const FIELDS: &str =
    "key,title,author_name,first_publish_year,cover_i,ratings_average,ratings_count,subject";
const EDITION: &str = "editions,editions.title,editions.language,editions.cover_i";
const MAX_SUBJECTS: usize = 8;

pub async fn trending(
    client: &reqwest::Client,
    base: &str,
    limit: usize,
) -> Result<Vec<DiscoverItem>> {
    let limit = limit.to_string();
    let json = get_json(
        client,
        &format!("{base}/trending/weekly.json"),
        &[("limit", &limit), ("fields", FIELDS)],
    )
    .await?;
    Ok(parse_works(&json))
}

fn phrase(text: &str) -> String {
    let plain: String = text
        .chars()
        .map(|c| {
            if c == '"' || c == '\\' || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    format!(
        "\"{}\"",
        plain.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

fn in_languages(query: String, languages: &[&str]) -> String {
    let codes: Vec<&str> = languages
        .iter()
        .copied()
        .filter(|l| l.len() == 3 && l.bytes().all(|b| b.is_ascii_lowercase()))
        .collect();
    match codes.len() {
        0 => query,
        _ => format!("{query} language:({})", codes.join(" OR ")),
    }
}

pub fn by_author(name: &str, languages: &[&str]) -> String {
    in_languages(format!("author:{}", phrase(name)), languages)
}

pub fn by_subject(subject: &str, languages: &[&str]) -> String {
    in_languages(format!("subject:{}", phrase(subject)), languages)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Relevance,
    MostRead,
}

pub async fn search(
    client: &reqwest::Client,
    base: &str,
    query: &str,
    sort: Sort,
    limit: usize,
) -> Result<Vec<DiscoverItem>> {
    let limit = limit.min(100).to_string();
    let fields = format!("{FIELDS},{EDITION}");
    let mut params = vec![("q", query), ("limit", &limit), ("fields", &fields)];
    if sort == Sort::MostRead {
        params.push(("sort", "readinglog"));
    }
    let json = get_json(client, &format!("{base}/search.json"), &params).await?;
    Ok(parse_works(&json))
}

pub fn cover_of(work: &str) -> String {
    format!("https://covers.openlibrary.org/w/olid/{work}-M.jpg?default=false")
}

pub async fn description(client: &reqwest::Client, base: &str, id: &str) -> Result<Option<String>> {
    if !work_id(id) {
        return Ok(None);
    }
    let json = get_json(client, &format!("{base}/works/{id}.json"), &[]).await?;
    Ok(parse_description(&json))
}

pub fn work_id(id: &str) -> bool {
    id.strip_prefix("OL")
        .and_then(|rest| rest.strip_suffix('W'))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

pub fn parse_description(work: &Value) -> Option<String> {
    let d = &work["description"];
    match d.as_str() {
        Some(_) => text(work, "description"),
        None => text(d, "value"),
    }
}

fn strings(v: &Value, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in v.as_array().into_iter().flatten().filter_map(Value::as_str) {
        let s = s.trim();
        if !s.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(s)) {
            out.push(s.to_string());
        }
        if out.len() == max {
            break;
        }
    }
    out
}

fn title(work: Option<String>, edition: Option<String>) -> Option<String> {
    let (Some(work), Some(edition)) = (&work, &edition) else {
        return work.or(edition);
    };
    let (ours, theirs) = (tokens(work), tokens(edition));
    let shared = ours.iter().filter(|t| theirs.contains(t)).count();
    match shared * 2 >= ours.len().min(theirs.len()) {
        true => Some(work.clone()),
        false => Some(edition.clone()),
    }
}

pub fn parse_works(json: &Value) -> Vec<DiscoverItem> {
    let docs = [&json["works"], &json["docs"]]
        .into_iter()
        .find_map(Value::as_array);
    let mut out = Vec::new();
    for doc in docs.into_iter().flatten() {
        let id = doc["key"]
            .as_str()
            .and_then(|k| k.strip_prefix("/works/"))
            .filter(|id| work_id(id));
        let edition = &doc["editions"]["docs"][0];
        let title = title(text(doc, "title"), text(edition, "title"))
            .filter(|t| t.contains(char::is_alphabetic));
        let (Some(id), Some(title)) = (id, title) else {
            continue;
        };
        let count = doc["ratings_count"].as_u64().filter(|&n| n > 0);
        let cover = [&edition["cover_i"], &doc["cover_i"]]
            .into_iter()
            .filter_map(Value::as_i64)
            .find(|&c| c > 0);
        out.push(DiscoverItem {
            key: format!("ol:{id}"),
            kind: EntryKind::Ebook,
            title,
            authors: strings(&doc["author_name"], usize::MAX),
            year: doc["first_publish_year"]
                .as_i64()
                .and_then(|y| i32::try_from(y).ok()),
            cover_url: cover.map(|c| format!("https://covers.openlibrary.org/b/id/{c}-M.jpg")),
            language: strings(&edition["language"], 1).pop(),
            rating: count.and_then(|_| doc["ratings_average"].as_f64()),
            rating_count: count,
            subjects: strings(&doc["subject"], MAX_SUBJECTS),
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

    #[test]
    fn works_are_parsed() {
        let json = json!({"works": [
            {
                "key": "/works/OL17930368W",
                "title": " Atomic Habits ",
                "author_name": ["James Clear", "james clear", ""],
                "cover_i": 12539702,
                "first_publish_year": 2016,
                "subject": ["Habit", "Habit breaking", "habit"],
                "ratings_average": 3.96,
                "ratings_count": 1530
            },
            {"key": "/works/OL1W", "title": "Bare", "cover_i": -1, "ratings_average": 5.0, "ratings_count": 0},
            {"key": "/works/OL2W"},
            {"key": "/works/OL4W", "title": "9137126385"},
            {
                "key": "/works/OL5W",
                "title": "Isprinsessan",
                "cover_i": 6716209,
                "editions": {"docs": [{"title": "Die Eisprinzessin schläft", "language": ["ger"], "cover_i": 15263548}]}
            },
            {"key": "/works/OL6W", "title": "Predikanten", "cover_i": 7, "editions": {"docs": [{"language": ["eng"]}]}},
            {"key": "/works/OL7W", "title": "Ready Player One", "editions": {"docs": [{"title": "Player one"}]}},
            {"key": "/works/OL8W", "title": "Start with why", "editions": {"docs": [{"title": "Start with Why: How Great Leaders Inspire"}]}},
            {"key": "/authors/OL3A", "title": "Not a work"},
            {"key": "/works/../../x", "title": "Odd"}
        ]});
        let got = parse_works(&json);
        assert_eq!(got.len(), 6);
        assert_eq!(got[4].title, "Ready Player One");
        assert_eq!(got[5].title, "Start with why");
        let translated = &got[2];
        assert_eq!(translated.title, "Die Eisprinzessin schläft");
        assert_eq!(translated.language.as_deref(), Some("ger"));
        assert_eq!(
            translated.cover_url.as_deref(),
            Some("https://covers.openlibrary.org/b/id/15263548-M.jpg")
        );
        assert_eq!(got[3].title, "Predikanten");
        assert_eq!(
            got[3].cover_url.as_deref(),
            Some("https://covers.openlibrary.org/b/id/7-M.jpg")
        );
        let a = &got[0];
        assert_eq!(a.key, "ol:OL17930368W");
        assert_eq!(a.title, "Atomic Habits");
        assert_eq!(a.authors, ["James Clear"]);
        assert_eq!(a.year, Some(2016));
        assert_eq!(
            a.cover_url.as_deref(),
            Some("https://covers.openlibrary.org/b/id/12539702-M.jpg")
        );
        assert_eq!((a.rating, a.rating_count), (Some(3.96), Some(1530)));
        assert_eq!(a.subjects, ["Habit", "Habit breaking"]);
        let b = &got[1];
        assert_eq!(
            (b.cover_url.as_ref(), b.rating, b.rating_count),
            (None, None, None)
        );
        assert!(b.authors.is_empty());

        assert_eq!(
            parse_works(&json!({"docs": [{"key": "/works/OL9W", "title": "D"}]})).len(),
            1
        );
        assert!(parse_works(&json!({"works": "x"})).is_empty());
        assert!(parse_works(&json!(null)).is_empty());
    }

    #[test]
    fn descriptions_come_in_two_shapes() {
        assert_eq!(
            parse_description(&json!({"description": " Plain. "})).as_deref(),
            Some("Plain.")
        );
        assert_eq!(
            parse_description(&json!({"description": {"type": "/type/text", "value": "Typed."}}))
                .as_deref(),
            Some("Typed.")
        );
        assert_eq!(parse_description(&json!({"description": ""})), None);
        assert_eq!(parse_description(&json!({})), None);
    }

    #[test]
    fn trending_asks_for_the_weekly_list() {
        let server = serve(200, r#"{"works":[{"key":"/works/OL5W","title":"T"}]}"#);
        let client = crate::client().unwrap();
        let got = block(trending(&client, &server.base, 40)).unwrap();
        assert_eq!(got[0].key, "ol:OL5W");
        let target = &server.targets()[0];
        assert!(
            target.starts_with("/trending/weekly.json?limit=40&fields=key"),
            "{target}"
        );
    }

    #[test]
    fn failures_are_errors_and_odd_ids_are_not_requested() {
        let client = crate::client().unwrap();
        let server = serve(503, "{}");
        assert!(block(trending(&client, &server.base, 5)).is_err());
        let server = serve(200, "<html>");
        assert!(block(trending(&client, &server.base, 5)).is_err());

        let server = serve(200, r#"{"description":"About."}"#);
        assert_eq!(
            block(description(&client, &server.base, "OL5W"))
                .unwrap()
                .as_deref(),
            Some("About.")
        );
        assert_eq!(
            block(description(&client, &server.base, "../x")).unwrap(),
            None
        );
        assert_eq!(server.targets(), ["/works/OL5W.json"]);
    }

    #[test]
    fn searches_ask_for_an_author_or_subject_in_the_given_languages() {
        assert_eq!(
            by_author(" Ursula  K. \"Le Guin\" ", &["eng", "ger"]),
            r#"author:"Ursula K. Le Guin" language:(eng OR ger)"#
        );
        assert_eq!(
            by_subject("sci\\fi", &["eng", "x) OR (", "EN"]),
            r#"subject:"sci fi" language:(eng)"#
        );
        assert_eq!(by_subject("Fantasy", &[]), r#"subject:"Fantasy""#);

        let server = serve(200, r#"{"docs":[{"key":"/works/OL9W","title":"Found"}]}"#);
        let client = crate::client().unwrap();
        let query = by_subject("Fantasy", &[]);
        let got = block(search(&client, &server.base, &query, Sort::MostRead, 500)).unwrap();
        assert_eq!(got[0].key, "ol:OL9W");
        block(search(&client, &server.base, "dune", Sort::Relevance, 5)).unwrap();
        let targets = server.targets();
        assert!(
            targets[0].starts_with("/search.json?q=subject%3A%22Fantasy%22&limit=100&fields="),
            "{targets:?}"
        );
        assert!(
            targets[0].ends_with("editions.cover_i&sort=readinglog"),
            "{targets:?}"
        );
        assert!(
            targets[1].starts_with("/search.json?q=dune&limit=5&"),
            "{targets:?}"
        );
        assert!(targets[1].ends_with("editions.cover_i"), "{targets:?}");
        assert_eq!(
            cover_of("OL5W"),
            "https://covers.openlibrary.org/w/olid/OL5W-M.jpg?default=false"
        );
    }
}
