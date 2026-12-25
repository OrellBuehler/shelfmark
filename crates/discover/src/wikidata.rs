use serde_json::Value;
use shelfmark_model::{DiscoverItem, EntryKind};

use crate::openlibrary::{cover_of, work_id};
use crate::{Result, get_json_slowly};

pub const BASE: &str = "https://query.wikidata.org";

const AWARDS: &[(&str, &str)] = &[
    ("Q160082", "Booker Prize"),
    ("Q2052291", "International Booker Prize"),
    ("Q833633", "Pulitzer Prize for Fiction"),
    ("Q3873144", "National Book Award for Fiction"),
    ("Q255032", "Hugo Award for Best Novel"),
    ("Q266012", "Nebula Award for Best Novel"),
    ("Q708830", "Arthur C. Clarke Award"),
    ("Q700236", "German Book Prize"),
];
const SINCE: &str = "2000-01-01T00:00:00Z";
const ROWS: usize = 400;

fn query() -> String {
    let awards: Vec<String> = AWARDS.iter().map(|(id, _)| format!("wd:{id}")).collect();
    format!(
        r#"SELECT ?title ?name ?award ?year ?ol WHERE {{
  VALUES ?award {{ {} }}
  ?st ps:P166 ?award ; pq:P585 ?date .
  ?work p:P166 ?st ; wdt:P648 ?ol ; wdt:P50 ?author .
  ?work rdfs:label ?title . FILTER(LANG(?title) = "en")
  ?author rdfs:label ?name . FILTER(LANG(?name) = "en")
  BIND(YEAR(?date) AS ?year)
  FILTER(?date >= "{SINCE}"^^xsd:dateTime)
}}
ORDER BY DESC(?date) LIMIT {ROWS}"#,
        awards.join(" ")
    )
}

pub async fn winners(client: &reqwest::Client, base: &str) -> Result<Vec<DiscoverItem>> {
    let query = query();
    let params = [("format", "json"), ("query", query.as_str())];
    let json = get_json_slowly(client, &format!("{base}/sparql"), &params).await?;
    Ok(parse_winners(&json))
}

pub fn parse_winners(json: &Value) -> Vec<DiscoverItem> {
    let value = |row: &Value, name: &str| -> Option<String> {
        let text = row[name]["value"].as_str()?.trim();
        (!text.is_empty()).then(|| text.to_string())
    };
    let mut out: Vec<DiscoverItem> = Vec::new();
    for row in json["results"]["bindings"].as_array().into_iter().flatten() {
        let (Some(id), Some(title)) = (
            value(row, "ol").filter(|id| work_id(id)),
            value(row, "title"),
        ) else {
            continue;
        };
        let award = value(row, "award").and_then(|uri| {
            let id = uri.rsplit('/').next()?;
            AWARDS.iter().find(|a| a.0 == id).map(|a| a.1)
        });
        let prize = match (award, value(row, "year")) {
            (Some(award), Some(year)) => Some(format!("{award} {year}")),
            (Some(award), None) => Some(award.to_string()),
            _ => None,
        };
        let key = format!("ol:{id}");
        let at = out
            .iter()
            .position(|item| item.key == key)
            .unwrap_or_else(|| {
                out.push(DiscoverItem {
                    key,
                    kind: EntryKind::Ebook,
                    title,
                    cover_url: Some(cover_of(&id)),
                    ..Default::default()
                });
                out.len() - 1
            });
        let item = &mut out[at];
        for (list, entry) in [
            (&mut item.authors, value(row, "name")),
            (&mut item.subjects, prize),
        ] {
            if let Some(entry) = entry
                && !list.contains(&entry)
            {
                list.push(entry);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testserver::{block, serve};

    fn row(ol: &str, title: &str, name: &str, award: &str, year: &str) -> Value {
        json!({
            "ol": {"type": "literal", "value": ol},
            "title": {"xml:lang": "en", "type": "literal", "value": title},
            "name": {"xml:lang": "en", "type": "literal", "value": name},
            "award": {"type": "uri", "value": format!("http://www.wikidata.org/entity/{award}")},
            "year": {"type": "literal", "value": year}
        })
    }

    #[test]
    fn winners_are_merged_per_book() {
        let json = json!({"results": {"bindings": [
            row("OL35708581W", "Orbital", "Samantha Harvey", "Q160082", "2024"),
            row("OL1W", "Good Omens", "Terry Pratchett", "Q255032", "2001"),
            row("OL1W", "Good Omens", "Neil Gaiman", "Q255032", "2001"),
            row("OL1W", "Good Omens", "Neil Gaiman", "Q266012", "2002"),
            row("../x", "Odd id", "A", "Q160082", "2020"),
            row("OL2W", " ", "A", "Q160082", "2020"),
            row("OL3W", "Unknown prize", "A", "Q1", "2020"),
        ]}});
        let got = parse_winners(&json);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].key, "ol:OL35708581W");
        assert_eq!(got[0].subjects, ["Booker Prize 2024"]);
        assert_eq!(
            got[0].cover_url.as_deref(),
            Some("https://covers.openlibrary.org/w/olid/OL35708581W-M.jpg?default=false")
        );
        assert_eq!(got[1].authors, ["Terry Pratchett", "Neil Gaiman"]);
        assert_eq!(
            got[1].subjects,
            [
                "Hugo Award for Best Novel 2001",
                "Nebula Award for Best Novel 2002"
            ]
        );
        assert!(got[2].subjects.is_empty());
        assert!(parse_winners(&json!({})).is_empty());
    }

    #[test]
    fn the_query_names_every_award() {
        let server = serve(200, r#"{"results":{"bindings":[]}}"#);
        let client = crate::client().unwrap();
        assert!(block(winners(&client, &server.base)).unwrap().is_empty());
        let target = &server.targets()[0];
        assert!(
            target.starts_with("/sparql?format=json&query=SELECT"),
            "{target}"
        );
        for (id, _) in AWARDS {
            assert!(target.contains(&format!("wd%3A{id}")), "{id}");
        }
    }
}
