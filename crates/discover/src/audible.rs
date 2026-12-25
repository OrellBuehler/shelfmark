use serde_json::Value;
use shelfmark_model::{DiscoverItem, EntryKind};

use crate::{Error, Result, get_json, secure, text, year};

const GROUPS: &str =
    "contributors,media,product_attrs,product_desc,product_extended_attrs,rating,series";
const IMAGE_SIZE: &str = "500";

pub fn base(shop: &str) -> String {
    format!("https://api.audible.{shop}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Similar {
    NextInSeries,
    Alike,
}

async fn products(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
    params: &[(&str, &str)],
) -> Result<Vec<DiscoverItem>> {
    let limit = limit.min(50).to_string();
    let mut all = vec![
        ("num_results", limit.as_str()),
        ("response_groups", GROUPS),
        ("image_sizes", IMAGE_SIZE),
    ];
    all.extend_from_slice(params);
    Ok(parse_products(&get_json(client, url, &all).await?))
}

pub async fn bestsellers(
    client: &reqwest::Client,
    base: &str,
    limit: usize,
) -> Result<Vec<DiscoverItem>> {
    let url = format!("{base}/1.0/catalog/products");
    products(client, &url, limit, &[("products_sort_by", "BestSellers")]).await
}

pub async fn search(
    client: &reqwest::Client,
    base: &str,
    title: &str,
    author: &str,
    limit: usize,
) -> Result<Vec<DiscoverItem>> {
    let (title, author) = (title.trim(), author.trim());
    if title.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("{base}/1.0/catalog/products");
    let mut params = vec![("title", title)];
    if !author.is_empty() {
        params.push(("author", author));
    }
    products(client, &url, limit, &params).await
}

pub async fn keywords(
    client: &reqwest::Client,
    base: &str,
    text: &str,
    limit: usize,
) -> Result<Vec<DiscoverItem>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("{base}/1.0/catalog/products");
    products(client, &url, limit, &[("keywords", text)]).await
}

pub async fn releases(
    client: &reqwest::Client,
    base: &str,
    author: &str,
    limit: usize,
) -> Result<Vec<DiscoverItem>> {
    let author = author.trim();
    if author.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("{base}/1.0/catalog/products");
    let params = [("author", author), ("products_sort_by", "-ReleaseDate")];
    products(client, &url, limit, &params).await
}

pub fn asin(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub async fn similar(
    client: &reqwest::Client,
    base: &str,
    id: &str,
    kind: Similar,
    limit: usize,
) -> Result<Vec<DiscoverItem>> {
    if !asin(id) {
        return Ok(Vec::new());
    }
    let kind = match kind {
        Similar::NextInSeries => "NextInSameSeries",
        Similar::Alike => "RawSimilarities",
    };
    let url = format!("{base}/1.0/catalog/products/{id}/sims");
    match products(client, &url, limit, &[("similarity_type", kind)]).await {
        Err(Error::Http(err)) if err.status() == Some(reqwest::StatusCode::NOT_FOUND) => {
            Ok(Vec::new())
        }
        other => other,
    }
}

fn names(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| text(p, "name"))
        .collect()
}

fn cover(images: &Value) -> Option<String> {
    images
        .as_object()?
        .iter()
        .filter_map(|(size, url)| Some((size.trim().parse::<u32>().ok()?, url.as_str()?.trim())))
        .filter(|(_, url)| secure(url))
        .max_by_key(|(size, _)| *size)
        .map(|(_, url)| url.to_string())
}

fn series(v: &Value) -> (Option<String>, Option<f64>) {
    let all: Vec<(String, Option<f64>)> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let index = s["sequence"]
                .as_str()
                .and_then(|n| n.trim().parse::<f64>().ok())
                .filter(|n| n.is_finite());
            Some((text(s, "title")?, index))
        })
        .collect();
    let pick = all.iter().find(|s| s.1.is_some()).or(all.first());
    match pick {
        Some((title, index)) => (Some(title.clone()), *index),
        None => (None, None),
    }
}

fn plain_title(title: String) -> String {
    match title.rfind(" (") {
        Some(at) if at > 0 && title.ends_with(" Edition)") => title[..at].trim().to_string(),
        _ => title,
    }
}

pub fn parse_products(json: &Value) -> Vec<DiscoverItem> {
    let products = [&json["products"], &json["similar_products"]]
        .into_iter()
        .find_map(Value::as_array);
    let mut out = Vec::new();
    for p in products.into_iter().flatten() {
        let (Some(asin), Some(title)) = (text(p, "asin").filter(|a| asin(a)), text(p, "title"))
        else {
            continue;
        };
        if p["is_adult_product"].as_bool() == Some(true) {
            continue;
        }
        let stars = &p["rating"]["overall_distribution"];
        let count = stars["num_ratings"].as_u64().filter(|&n| n > 0);
        let (series, series_index) = series(&p["series"]);
        out.push(DiscoverItem {
            key: format!("audible:{asin}"),
            kind: EntryKind::Audiobook,
            title: plain_title(title),
            authors: names(&p["authors"]),
            narrators: names(&p["narrators"]),
            series,
            series_index,
            year: text(p, "release_date").and_then(|d| year(&d)),
            description: text(p, "publisher_summary").or_else(|| text(p, "merchandising_summary")),
            cover_url: cover(&p["product_images"]),
            rating: count.and_then(|_| stars["average_rating"].as_f64()),
            rating_count: count,
            language: text(p, "language"),
            asin: Some(asin),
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
    fn products_are_parsed() {
        let json = json!({"products": [
            {
                "asin": "B003ZWFO7E",
                "title": "The Way of Kings",
                "authors": [{"asin": "B001IGFHW6", "name": "Brandon Sanderson"}],
                "narrators": [{"name": "Kate Reading"}, {"name": "Michael Kramer"}],
                "series": [
                    {"asin": "B0", "sequence": "", "title": "The Cosmere"},
                    {"asin": "B1", "sequence": "1", "title": "The Stormlight Archive"}
                ],
                "release_date": "2010-08-31",
                "language": "english",
                "publisher_summary": "<p>Roshar is a world of stone.</p>",
                "merchandising_summary": "Short.",
                "product_images": {
                    "500": "https://m.media-amazon.com/images/I/a._SL500_.jpg",
                    "1215": "http://m.media-amazon.com/images/I/a._SL1215_.jpg"
                },
                "rating": {"overall_distribution": {"average_rating": 4.83, "num_ratings": 114579}}
            },
            {
                "asin": "B000000001",
                "title": "Plain",
                "series": [{"sequence": "", "title": "Universe"}],
                "merchandising_summary": "Short.",
                "rating": {"overall_distribution": {"average_rating": 5.0, "num_ratings": 0}}
            },
            {"asin": "B000000002", "title": "Grown-up", "is_adult_product": true},
            {"asin": "../x", "title": "Odd id"},
            {"asin": "B000000003"}
        ]});
        let got = parse_products(&json);
        assert_eq!(got.len(), 2);
        let a = &got[0];
        assert_eq!(
            (a.key.as_str(), a.kind),
            ("audible:B003ZWFO7E", EntryKind::Audiobook)
        );
        assert_eq!(a.authors, ["Brandon Sanderson"]);
        assert_eq!(a.narrators, ["Kate Reading", "Michael Kramer"]);
        assert_eq!(
            (a.series.as_deref(), a.series_index),
            (Some("The Stormlight Archive"), Some(1.0))
        );
        assert_eq!(a.year, Some(2010));
        assert_eq!(
            a.description.as_deref(),
            Some("<p>Roshar is a world of stone.</p>")
        );
        assert_eq!(
            a.cover_url.as_deref(),
            Some("https://m.media-amazon.com/images/I/a._SL500_.jpg")
        );
        assert_eq!((a.rating, a.rating_count), (Some(4.83), Some(114579)));
        assert_eq!(a.asin.as_deref(), Some("B003ZWFO7E"));
        let b = &got[1];
        assert_eq!(
            (b.series.as_deref(), b.series_index),
            (Some("Universe"), None)
        );
        assert_eq!(b.description.as_deref(), Some("Short."));
        assert_eq!(
            (b.rating, b.rating_count, b.cover_url.as_ref()),
            (None, None, None)
        );

        let sims = json!({"similar_products": [{"asin": "B000000009", "title": "Similar"}]});
        assert_eq!(parse_products(&sims)[0].title, "Similar");
        let titled = |t: &str| {
            parse_products(&json!({"products": [{"asin": "B000000001", "title": t}]}))[0]
                .title
                .clone()
        };
        assert_eq!(
            titled("Der Pfad 7: Ein Abenteuer (German Edition)"),
            "Der Pfad 7: Ein Abenteuer"
        );
        assert_eq!(titled("Dune (Movie Tie-In)"), "Dune (Movie Tie-In)");
        assert_eq!(titled("(German Edition)"), "(German Edition)");
        assert!(parse_products(&json!({})).is_empty());
    }

    #[test]
    fn bestsellers_are_requested_from_the_catalog() {
        let server = serve(200, r#"{"products":[{"asin":"B000000001","title":"T"}]}"#);
        let client = crate::client().unwrap();
        let got = block(bestsellers(&client, &server.base, 200)).unwrap();
        assert_eq!(got.len(), 1);
        let target = &server.targets()[0];
        assert!(
            target.starts_with("/1.0/catalog/products?num_results=50&"),
            "{target}"
        );
        assert!(
            target.ends_with("&products_sort_by=BestSellers"),
            "{target}"
        );
        assert_eq!(base("co.uk"), "https://api.audible.co.uk");
    }

    #[test]
    fn searches_releases_and_similar_titles_are_requested() {
        let server = serve(
            200,
            r#"{"similar_products":[{"asin":"B000000002","title":"Next"}]}"#,
        );
        let client = crate::client().unwrap();
        let base = &server.base;
        let next = block(similar(
            &client,
            base,
            "B003ZWFO7E",
            Similar::NextInSeries,
            3,
        ))
        .unwrap();
        assert_eq!(next[0].title, "Next");
        block(similar(&client, base, "B003ZWFO7E", Similar::Alike, 30)).unwrap();
        block(search(&client, base, " Dune ", "Frank Herbert", 5)).unwrap();
        block(search(&client, base, "Dune", " ", 5)).unwrap();
        block(releases(&client, base, "Frank Herbert", 20)).unwrap();
        block(keywords(&client, base, " hail mary ", 20)).unwrap();
        assert!(block(keywords(&client, base, " ", 5)).unwrap().is_empty());

        assert!(
            block(similar(&client, base, "../x", Similar::Alike, 3))
                .unwrap()
                .is_empty()
        );
        assert!(
            block(similar(&client, base, "", Similar::Alike, 3))
                .unwrap()
                .is_empty()
        );
        assert!(
            block(search(&client, base, " ", "Frank Herbert", 5))
                .unwrap()
                .is_empty()
        );
        assert!(block(releases(&client, base, "", 5)).unwrap().is_empty());

        let missing = serve(404, "{}");
        let gone = block(similar(
            &client,
            &missing.base,
            "B003ZWFO7E",
            Similar::Alike,
            3,
        ));
        assert!(gone.unwrap().is_empty());
        assert!(block(releases(&client, &missing.base, "Frank Herbert", 3)).is_err());

        let targets = server.targets();
        let tail = |n: usize| targets[n].rsplit_once("image_sizes=500").unwrap().1;
        assert_eq!(targets.len(), 6, "{targets:?}");
        assert_eq!(tail(5), "&keywords=hail+mary");
        assert!(targets[0].starts_with("/1.0/catalog/products/B003ZWFO7E/sims?num_results=3&"));
        assert_eq!(tail(0), "&similarity_type=NextInSameSeries");
        assert_eq!(tail(1), "&similarity_type=RawSimilarities");
        assert_eq!(tail(2), "&title=Dune&author=Frank+Herbert");
        assert_eq!(tail(3), "&title=Dune");
        assert_eq!(
            tail(4),
            "&author=Frank+Herbert&products_sort_by=-ReleaseDate"
        );
    }
}
