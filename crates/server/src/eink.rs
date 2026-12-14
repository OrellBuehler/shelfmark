use std::collections::HashMap;
use std::path::Path;

use axum::Form;
use axum::extract::{Path as Params, Query, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, COOKIE, LOCATION, SET_COOKIE,
};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use shelfmark_app::Caller;

use crate::auth::{DeviceAuthed, blocking};
use crate::opds::{PAGE, esc, page_of};
use crate::routes::{Server, disposition, serve};

const NAME: &str = "shelfmark_device";
const YEAR: u64 = 365 * 24 * 60 * 60;
const NATIVE: [&str; 4] = ["AZW3", "MOBI", "AZW", "PDF"];
const STYLE: &str = "body{font:20px/1.4 Georgia,serif;margin:0;padding:14px;color:#000;background:#fff}\
h1{font-size:26px;margin:0 0 14px}\
form{margin:0}\
p{margin:8px 0}\
ul{margin:14px 0;padding:0}\
li{list-style:none;border-top:2px solid #000;padding:14px 0}\
b{font-size:22px}\
input[type=text]{font:inherit;width:100%;box-sizing:border-box;padding:12px;border:2px solid #000;margin:0 0 10px}\
button,.b{font:inherit;display:inline-block;box-sizing:border-box;min-height:52px;padding:12px 18px;margin:8px 10px 0 0;\
border:2px solid #000;border-radius:0;background:#fff;color:#000;text-decoration:none}\
.go{background:#000;color:#fff}\
.row form{display:inline}\
.nav{border-top:2px solid #000;padding-top:6px}";

fn page(title: &str, body: &str, status: StatusCode) -> Response {
    let html = format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{}</title><style>{STYLE}</style></head><body>\n{body}</body></html>\n",
        esc(title)
    );
    (
        status,
        [
            (CONTENT_TYPE, "text/html; charset=utf-8"),
            (CACHE_CONTROL, "no-store"),
        ],
        html,
    )
        .into_response()
}

fn login_page(message: &str, status: StatusCode) -> Response {
    let note = if message.is_empty() {
        String::new()
    } else {
        format!("<p><b>{}</b></p>\n", esc(message))
    };
    page(
        "Shelfmark",
        &format!(
            "<h1>Shelfmark</h1>\n{note}\
             <p>Enter the token of this device. It is shown once in Shelfmark under \
             Settings, Kindle, when you add a device.</p>\n\
             <form method=\"post\" action=\"/kindle/login\">\
             <input type=\"text\" name=\"token\" autocomplete=\"off\" autocapitalize=\"characters\" \
             placeholder=\"XXXXX-XXXXX-XXXXX-XXXXX-XXXXX\">\
             <button class=\"go\" type=\"submit\">Sign in</button></form>\n"
        ),
        status,
    )
}

fn squeezed(token: &str) -> Option<String> {
    let token: String = token
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (!token.is_empty() && token.len() <= 40 && token.chars().all(|c| c.is_ascii_alphanumeric()))
        .then_some(token)
}

fn cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(NAME)?.strip_prefix('='))
        .and_then(squeezed)
}

fn set_cookie(server: &Server, value: &str, max_age: u64) -> String {
    let secure = if server.secure_cookies() {
        "; Secure"
    } else {
        ""
    };
    format!("{NAME}={value}; Path=/kindle; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}")
}

fn redirect(to: &str) -> Response {
    (StatusCode::SEE_OTHER, [(LOCATION, to.to_string())]).into_response()
}

async fn linked(server: &Server, headers: &HeaderMap) -> Option<DeviceAuthed> {
    let token = cookie(headers)?;
    server.device_by_token(headers, token).await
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

fn at(search: &str, page: usize) -> String {
    let mut parts = Vec::new();
    if !search.is_empty() {
        parts.push(format!("q={}", encode(search)));
    }
    if page > 1 {
        parts.push(format!("page={page}"));
    }
    if parts.is_empty() {
        "/kindle".into()
    } else {
        format!("/kindle?{}", parts.join("&"))
    }
}

fn texts(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

pub async fn home(
    State(server): State<Server>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let Some(linked) = linked(&server, &headers).await else {
        return login_page("", StatusCode::OK);
    };
    let search = query.get("q").map(|q| q.trim()).unwrap_or_default();
    let number = query
        .get("page")
        .and_then(|p| p.parse().ok())
        .unwrap_or(1)
        .max(1);
    let caller = Caller {
        user: linked.user.id,
        role: linked.user.role,
    };
    let (sort, descending) = if search.is_empty() {
        ("added", true)
    } else {
        ("title", false)
    };
    let list = json!({"query": {
        "search": (!search.is_empty()).then_some(search),
        "sortBy": sort,
        "descending": descending,
        "scope": "ebooks",
    }});
    let all: Vec<Value> = match server.service.call(&caller, "list_books", list).await {
        Ok(raw) => serde_json::from_str(raw.get()).unwrap_or_default(),
        Err(err) => {
            return page(
                "Shelfmark",
                &format!("<p>{}</p>", esc(&err)),
                StatusCode::OK,
            );
        }
    };
    let service = server.service.clone();
    let (user, device) = (linked.user.id, linked.device);
    let (sent, there) = blocking(move || {
        (
            service.device_queue(user, device).unwrap_or_default(),
            service.device_books(user, device).unwrap_or_default(),
        )
    })
    .await;
    let (shown, more) = page_of(&all, number);
    let mut body = format!(
        "<h1>Shelfmark</h1>\n\
         <form method=\"get\" action=\"/kindle\">\
         <input type=\"text\" name=\"q\" value=\"{}\" placeholder=\"Title or author\">\
         <button class=\"go\" type=\"submit\">Search</button>",
        esc(search)
    );
    if !search.is_empty() {
        body.push_str("<a class=\"b\" href=\"/kindle\">All books</a>");
    }
    body.push_str("</form>\n");
    if let Some(id) = query.get("sent").and_then(|id| id.parse::<i64>().ok())
        && let Some(book) = all.iter().find(|book| book["id"] == id)
    {
        body.push_str(&format!(
            "<p><b>{} will be on this device after its next sync.</b></p>\n",
            esc(book["title"].as_str().unwrap_or("The book"))
        ));
    }
    if shown.is_empty() {
        body.push_str("<p>No books found.</p>\n");
    }
    body.push_str("<ul>\n");
    for book in shown {
        let id = book["id"].as_i64().unwrap_or_default();
        let title = book["title"].as_str().unwrap_or("Unknown");
        let formats: Vec<String> = texts(&book["formats"])
            .iter()
            .map(|f| f.to_ascii_uppercase())
            .collect();
        body.push_str(&format!("<li><b>{}</b>", esc(title)));
        let authors = texts(&book["authors"]).join(", ");
        if !authors.is_empty() {
            body.push_str(&format!("<br>{}", esc(&authors)));
        }
        let state = if there.contains(&id) {
            "On this device"
        } else if sent.contains(&id) {
            "Sent to this device"
        } else {
            ""
        };
        if !state.is_empty() {
            body.push_str(&format!("<br><i>{state}</i>"));
        }
        body.push_str(&format!(
            "<div class=\"row\"><form method=\"post\" action=\"/kindle/send\">\
             <input type=\"hidden\" name=\"id\" value=\"{id}\">\
             <input type=\"hidden\" name=\"q\" value=\"{}\">\
             <input type=\"hidden\" name=\"page\" value=\"{number}\">\
             <button type=\"submit\">{}</button></form>",
            esc(search),
            if state.is_empty() {
                "Send to this device"
            } else {
                "Send again"
            },
        ));
        if let Some(format) = NATIVE.iter().find(|n| formats.iter().any(|f| f == *n)) {
            body.push_str(&format!(
                "<a class=\"b\" href=\"/kindle/books/{id}/book.{}\">Download {format}</a>",
                format.to_ascii_lowercase()
            ));
        }
        body.push_str("</div></li>\n");
    }
    body.push_str("</ul>\n<div class=\"nav\">");
    if number > 1 {
        body.push_str(&format!(
            "<a class=\"b\" href=\"{}\">Previous page</a>",
            esc(&at(search, number - 1))
        ));
    }
    if more {
        body.push_str(&format!(
            "<a class=\"b go\" href=\"{}\">Next page</a>",
            esc(&at(search, number + 1))
        ));
    }
    let pages = all.len().div_ceil(PAGE).max(1);
    body.push_str(&format!(
        "<p>Page {number} of {pages} · {} books</p>\
         <form method=\"post\" action=\"/kindle/logout\"><button type=\"submit\">Sign out</button></form></div>\n",
        all.len()
    ));
    page("Shelfmark", &body, StatusCode::OK)
}

pub async fn login(
    State(server): State<Server>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let token: Option<String> = form.get("token").and_then(|token| squeezed(token));
    let found = match &token {
        Some(token) => server.device_by_token(&headers, token.clone()).await,
        None => None,
    };
    let (Some(token), Some(_)) = (token, found) else {
        return login_page(
            "That token is not known. Check it and try again.",
            StatusCode::UNAUTHORIZED,
        );
    };
    let mut response = redirect("/kindle");
    if let Ok(value) = set_cookie(&server, &token, YEAR).parse() {
        response.headers_mut().insert(SET_COOKIE, value);
    }
    response
}

pub async fn logout(State(server): State<Server>) -> Response {
    let mut response = redirect("/kindle");
    if let Ok(value) = set_cookie(&server, "", 0).parse() {
        response.headers_mut().insert(SET_COOKIE, value);
    }
    response
}

pub async fn send(
    State(server): State<Server>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let Some(linked) = linked(&server, &headers).await else {
        return redirect("/kindle");
    };
    let Some(id) = form.get("id").and_then(|id| id.parse::<i64>().ok()) else {
        return redirect("/kindle");
    };
    let caller = Caller {
        user: linked.user.id,
        role: linked.user.role,
    };
    let args = json!({"ids": [id], "target": format!("device:{}", linked.device)});
    let sent = server.service.call(&caller, "kindle_send", args).await;
    let search = form.get("q").map(|q| q.trim()).unwrap_or_default();
    let number = form.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
    let back = at(search, number);
    if sent.is_ok_and(|n| n.get() == "1") {
        let joiner = if back.contains('?') { '&' } else { '?' };
        redirect(&format!("{back}{joiner}sent={id}"))
    } else {
        redirect(&back)
    }
}

pub async fn file(
    State(server): State<Server>,
    Params((id, name)): Params<(String, String)>,
    request: Request,
) -> Response {
    let missing = || page("Shelfmark", "<p>Not found.</p>", StatusCode::NOT_FOUND);
    if linked(&server, request.headers()).await.is_none() {
        return login_page("", StatusCode::UNAUTHORIZED);
    }
    let (Ok(id), Some(("book", format))) = (id.parse::<i64>(), name.rsplit_once('.')) else {
        return missing();
    };
    let format = format.to_ascii_uppercase();
    if !NATIVE.contains(&format.as_str()) {
        return missing();
    }
    let service = server.service.clone();
    let found = blocking(move || {
        let file = service.book_file(id, &format)?;
        Ok::<_, String>((file, service.device_name(id, &format)?))
    })
    .await;
    let Ok(((path, mime), name)) = found else {
        return missing();
    };
    let mut response = serve(request, path, mime).await;
    response
        .headers_mut()
        .insert(CONTENT_DISPOSITION, disposition(Path::new(&name)));
    response
}
