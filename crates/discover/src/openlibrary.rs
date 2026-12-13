use serde_json::Value;
use shelfmark_model::{DiscoverItem, EntryKind};

use crate::{Result, get_json, text};

pub const BASE: &str = "https://openlibrary.org";

const FIELDS: &str =
    "key,title,author_name,first_publish_year,cover_i,ratings_average,ratings_count,subject";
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
        let (Some(id), Some(title)) = (id, text(doc, "title")) else {
            continue;
        };
        let count = doc["ratings_count"].as_u64().filter(|&n| n > 0);
        out.push(DiscoverItem {
            key: format!("ol:{id}"),
            kind: EntryKind::Ebook,
            title,
            authors: strings(&doc["author_name"], usize::MAX),
            year: doc["first_publish_year"]
                .as_i64()
                .and_then(|y| i32::try_from(y).ok()),
            cover_url: doc["cover_i"]
                .as_i64()
                .filter(|&c| c > 0)
                .map(|c| format!("https://covers.openlibrary.org/b/id/{c}-M.jpg")),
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
            {"key": "/authors/OL3A", "title": "Not a work"},
            {"key": "/works/../../x", "title": "Odd"}
        ]});
        let got = parse_works(&json);
        assert_eq!(got.len(), 2);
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
}
