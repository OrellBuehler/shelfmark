use std::collections::HashMap;

use axum::Extension;
use axum::extract::{Path as Params, Query, RawQuery, Request, State};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use shelfmark_accounts::now;
use shelfmark_app::Caller;

use crate::auth::{DeviceAuthed, blocking};
use crate::routes::{Server, cover, error, not_found, serve};

pub const PAGE: usize = 50;
const NAVIGATION: &str = "application/atom+xml;profile=opds-catalog;kind=navigation";
const ACQUISITION: &str = "application/atom+xml;profile=opds-catalog;kind=acquisition";

pub fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

pub fn stamp(millis: i64) -> String {
    let secs = millis.div_euclid(1000);
    let (days, rest) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn mime(format: &str) -> &'static str {
    match format {
        "EPUB" | "KEPUB" => "application/epub+zip",
        "PDF" => "application/pdf",
        "MOBI" | "AZW" | "AZW3" => "application/x-mobipocket-ebook",
        "CBZ" => "application/vnd.comicbook+zip",
        "FB2" => "application/x-fictionbook+xml",
        _ => "application/octet-stream",
    }
}

fn open(id: &str, title: &str, this: &str, kind: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <feed xmlns=\"http://www.w3.org/2005/Atom\" xmlns:dc=\"http://purl.org/dc/terms/\" \
         xmlns:opds=\"http://opds-spec.org/2010/catalog\">\n\
         <id>urn:shelfmark:opds:{}</id>\n<title>{}</title>\n<updated>{}</updated>\n\
         <author><name>Shelfmark</name></author>\n\
         <link rel=\"self\" href=\"{}\" type=\"{kind}\"/>\n\
         <link rel=\"start\" href=\"/opds\" type=\"{NAVIGATION}\"/>\n\
         <link rel=\"search\" href=\"/opds/opensearch.xml\" \
         type=\"application/opensearchdescription+xml\"/>\n\
         <link rel=\"search\" href=\"/opds/search?q={{searchTerms}}\" type=\"application/atom+xml\"/>\n",
        esc(id),
        esc(title),
        stamp(now()),
        esc(this),
    )
}

fn shelf(title: &str, href: &str, about: &str) -> String {
    format!(
        "<entry>\n<title>{}</title>\n<id>urn:shelfmark:opds:{}</id>\n<updated>{}</updated>\n\
         <content type=\"text\">{}</content>\n\
         <link rel=\"subsection\" href=\"{}\" type=\"{ACQUISITION}\"/>\n</entry>\n",
        esc(title),
        esc(href),
        stamp(now()),
        esc(about),
        esc(href),
    )
}

fn texts(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn entry(book: &Value) -> String {
    let id = book["id"].as_i64().unwrap_or_default();
    let mut xml = format!(
        "<entry>\n<title>{}</title>\n<id>urn:shelfmark:book:{id}</id>\n<updated>{}</updated>\n",
        esc(book["title"].as_str().unwrap_or("Unknown")),
        esc(book["lastModified"].as_str().unwrap_or_default()),
    );
    for author in texts(&book["authors"]) {
        xml.push_str(&format!("<author><name>{}</name></author>\n", esc(author)));
    }
    for language in texts(&book["languages"]) {
        xml.push_str(&format!("<dc:language>{}</dc:language>\n", esc(language)));
    }
    if let Some(publisher) = book["publisher"].as_str() {
        xml.push_str(&format!(
            "<dc:publisher>{}</dc:publisher>\n",
            esc(publisher)
        ));
    }
    for tag in texts(&book["tags"]) {
        let tag = esc(tag);
        xml.push_str(&format!("<category term=\"{tag}\" label=\"{tag}\"/>\n"));
    }
    if let Some(series) = book["series"].as_str() {
        let index = book["seriesIndex"].as_f64().unwrap_or(1.0);
        xml.push_str(&format!(
            "<content type=\"text\">{} #{index}</content>\n",
            esc(series)
        ));
    }
    if book["hasCover"].as_bool().unwrap_or(false) {
        xml.push_str(&format!(
            "<link rel=\"http://opds-spec.org/image\" href=\"/opds/covers/{id}\" type=\"image/jpeg\"/>\n\
             <link rel=\"http://opds-spec.org/image/thumbnail\" href=\"/opds/covers/{id}?w=240\" \
             type=\"image/jpeg\"/>\n"
        ));
    }
    for format in texts(&book["formats"]) {
        let format = format.to_ascii_uppercase();
        if format.chars().all(|c| c.is_ascii_alphanumeric()) {
            xml.push_str(&format!(
                "<link rel=\"http://opds-spec.org/acquisition\" href=\"/opds/books/{id}/book.{}\" \
                 type=\"{}\"/>\n",
                format.to_ascii_lowercase(),
                mime(&format),
            ));
        }
    }
    xml.push_str("</entry>\n");
    xml
}

fn atom(xml: String, kind: &'static str) -> Response {
    (
        [(CONTENT_TYPE, kind), (CACHE_CONTROL, "private, no-cache")],
        xml + "</feed>\n",
    )
        .into_response()
}

pub fn page_of<T>(items: &[T], page: usize) -> (&[T], bool) {
    let start = page.saturating_sub(1).saturating_mul(PAGE).min(items.len());
    let end = start.saturating_add(PAGE).min(items.len());
    (&items[start..end], end < items.len())
}

fn listing(id: &str, title: &str, base: &str, page: usize, books: &[Value]) -> Response {
    let joiner = if base.contains('?') { '&' } else { '?' };
    let at = |page: usize| format!("{base}{joiner}page={page}");
    let (shown, more) = page_of(books, page);
    let mut xml = open(id, title, &at(page), ACQUISITION);
    if more {
        xml.push_str(&format!(
            "<link rel=\"next\" href=\"{}\" type=\"{ACQUISITION}\"/>\n",
            esc(&at(page + 1))
        ));
    }
    if page > 1 {
        xml.push_str(&format!(
            "<link rel=\"previous\" href=\"{}\" type=\"{ACQUISITION}\"/>\n",
            esc(&at(page - 1))
        ));
    }
    for book in shown {
        xml.push_str(&entry(book));
    }
    atom(xml, ACQUISITION)
}

async fn books(
    server: &Server,
    linked: &DeviceAuthed,
    search: Option<&str>,
    sort: &str,
    descending: bool,
) -> Result<Vec<Value>, String> {
    let caller = Caller {
        user: linked.user.id,
        role: linked.user.role,
    };
    let query = json!({"query": {
        "search": search,
        "sortBy": sort,
        "descending": descending,
        "scope": "ebooks",
    }});
    let raw = server.service.call(&caller, "list_books", query).await?;
    let all: Vec<Value> = serde_json::from_str(raw.get()).unwrap_or_default();
    Ok(all
        .into_iter()
        .filter(|book| book["formats"].as_array().is_some_and(|f| !f.is_empty()))
        .collect())
}

fn page(query: &HashMap<String, String>) -> usize {
    query
        .get("page")
        .and_then(|p| p.parse().ok())
        .unwrap_or(1)
        .max(1)
}

pub async fn root() -> Response {
    let mut xml = open("root", "Shelfmark", "/opds", NAVIGATION);
    xml.push_str(&shelf(
        "Sent to this device",
        "/opds/queue",
        "Books you sent to this device from Shelfmark",
    ));
    xml.push_str(&shelf(
        "Recently added",
        "/opds/new",
        "The newest books in the library",
    ));
    xml.push_str(&shelf("All books", "/opds/all", "Every book, by title"));
    atom(xml, NAVIGATION)
}

pub async fn queue(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let service = server.service.clone();
    let (user, device) = (linked.user.id, linked.device);
    let ids = match blocking(move || service.device_queue(user, device)).await {
        Ok(ids) => ids,
        Err(err) => return error(StatusCode::INTERNAL_SERVER_ERROR, &err),
    };
    let mut all = match books(&server, &linked, None, "added", true).await {
        Ok(all) => all,
        Err(err) => return error(StatusCode::BAD_REQUEST, &err),
    };
    let order: HashMap<i64, usize> = ids
        .iter()
        .rev()
        .enumerate()
        .map(|(i, id)| (*id, i))
        .collect();
    all.retain(|book| {
        book["id"]
            .as_i64()
            .is_some_and(|id| order.contains_key(&id))
    });
    all.sort_by_key(|book| order[&book["id"].as_i64().unwrap_or_default()]);
    listing(
        "queue",
        "Sent to this device",
        "/opds/queue",
        page(&query),
        &all,
    )
}

pub async fn newest(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
) -> Response {
    match books(&server, &linked, None, "added", true).await {
        Ok(mut all) => {
            all.truncate(PAGE);
            listing("new", "Recently added", "/opds/new", 1, &all)
        }
        Err(err) => error(StatusCode::BAD_REQUEST, &err),
    }
}

pub async fn all(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    match books(&server, &linked, None, "title", false).await {
        Ok(all) => listing("all", "All books", "/opds/all", page(&query), &all),
        Err(err) => error(StatusCode::BAD_REQUEST, &err),
    }
}

pub async fn search(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let terms = query
        .get("q")
        .map(String::as_str)
        .unwrap_or_default()
        .trim();
    match books(&server, &linked, Some(terms), "title", false).await {
        Ok(found) => listing(
            "search",
            &format!("Search: {terms}"),
            &format!("/opds/search?q={}", encode(terms)),
            page(&query),
            &found,
        ),
        Err(err) => error(StatusCode::BAD_REQUEST, &err),
    }
}

pub async fn description() -> Response {
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <OpenSearchDescription xmlns=\"http://a9.com/-/spec/opensearch/1.1/\">\n\
        <ShortName>Shelfmark</ShortName>\n<Description>Search the Shelfmark library</Description>\n\
        <InputEncoding>UTF-8</InputEncoding>\n<OutputEncoding>UTF-8</OutputEncoding>\n\
        <Url type=\"application/atom+xml;profile=opds-catalog;kind=acquisition\" \
        template=\"/opds/search?q={searchTerms}\"/>\n</OpenSearchDescription>\n";
    (
        [(CONTENT_TYPE, "application/opensearchdescription+xml")],
        xml,
    )
        .into_response()
}

pub async fn book_cover(
    State(server): State<Server>,
    Params(id): Params<String>,
    RawQuery(query): RawQuery,
) -> Response {
    let Ok(id) = id.parse() else {
        return not_found();
    };
    cover(server, query, move |service, width| {
        service.book_cover(id, width)
    })
    .await
}

pub async fn book_file(
    State(server): State<Server>,
    Params((id, file)): Params<(String, String)>,
    request: Request,
) -> Response {
    let (Ok(id), Some((_, format))) = (id.parse(), file.rsplit_once('.')) else {
        return not_found();
    };
    let (service, format) = (server.service.clone(), format.to_ascii_uppercase());
    match blocking(move || service.book_file(id, &format)).await {
        Ok((path, mime)) => serve(request, path, mime).await,
        Err(_) => not_found(),
    }
}
