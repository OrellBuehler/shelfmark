use std::sync::{Arc, LazyLock};

use axum::body::Bytes;
use axum::extract::{Path as Params, Request, State};
use axum::http::header::{AUTHORIZATION, HOST, ORIGIN, WWW_AUTHENTICATE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, ServerHandler};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use shelfmark_accounts::{ACCESS_PREFIX, AccessToken, User, now};
use shelfmark_app::{Caller, Role};

use crate::auth::{Authed, blocking};
use crate::profiles;
use crate::routes::{Reply, Server, error, failure, not_found, parse};

const DAY: i64 = 24 * 60 * 60 * 1000;
const INSTRUCTIONS: &str = "Shelfmark is a personal library of ebooks and audiobooks. \
Books are found with search_books and named by their numeric id. The search text takes plain \
words or fields such as author:\"Le Guin\", tag:fantasy, series:Earthsea. Which tools are \
listed depends on what this access token was allowed to do.";

#[derive(Clone)]
pub struct Access {
    user: User,
    scopes: Vec<String>,
}

impl Access {
    fn caller(&self) -> Caller {
        Caller {
            user: self.user.id,
            role: self.user.role,
        }
    }

    fn allows(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
            && (scope != "admin" || self.user.role == Role::Admin)
    }
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && token.starts_with(ACCESS_PREFIX))
        .then(|| token.to_owned())
}

fn foreign(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(ORIGIN) else {
        return false;
    };
    let host = headers.get(HOST).and_then(|h| h.to_str().ok());
    let origin = origin.to_str().ok().and_then(|o| o.split_once("://"));
    match (origin, host) {
        (Some((_, from)), Some(host)) => !from.eq_ignore_ascii_case(host),
        _ => true,
    }
}

pub async fn admit(State(server): State<Server>, mut request: Request, next: Next) -> Response {
    if foreign(request.headers()) {
        return error(
            StatusCode::FORBIDDEN,
            "requests from other sites are refused",
        );
    }
    let token = bearer(request.headers()).filter(|_| server.trusts(request.headers()));
    let found = match token {
        Some(token) => {
            let accounts = server.users().clone();
            blocking(move || accounts.resolve_access_token(&token, now()))
                .await
                .unwrap_or_else(|err| {
                    eprintln!("shelfmark-server: could not look up the access token: {err}");
                    None
                })
        }
        None => None,
    };
    let Some((user, token)) =
        found.filter(|(_, token)| token.scopes.iter().any(|s| s != shelfmark_accounts::PLAYER))
    else {
        let mut response = error(StatusCode::UNAUTHORIZED, "unauthorized");
        response
            .headers_mut()
            .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return response;
    };
    request.extensions_mut().insert(Access {
        user,
        scopes: token.scopes,
    });
    next.run(request).await
}

struct Spec {
    name: &'static str,
    title: &'static str,
    scope: &'static str,
    about: &'static str,
    input: Value,
    changes: bool,
    destroys: bool,
}

impl Spec {
    fn tool(&self) -> Tool {
        let schema: JsonObject = match &self.input {
            Value::Object(map) => map.clone(),
            _ => Map::new(),
        };
        Tool::new(self.name, self.about, Arc::new(schema))
            .with_title(self.title)
            .with_annotations(
                ToolAnnotations::with_title(self.title)
                    .read_only(!self.changes)
                    .destructive(self.destroys)
                    .open_world(self.name == "fetch_metadata"),
            )
    }
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn spec(
    name: &'static str,
    title: &'static str,
    scope: &'static str,
    about: &'static str,
    input: Value,
) -> Spec {
    Spec {
        name,
        title,
        scope,
        about,
        input,
        changes: !matches!(scope, "read")
            && !name.starts_with("list_")
            && !name.starts_with("get_")
            && name != "fetch_metadata",
        destroys: scope == "delete",
    }
}

static TOOLS: LazyLock<Vec<Spec>> = LazyLock::new(|| {
    let id = json!({"type": "integer", "description": "The book's id"});
    let ids = json!({"type": "array", "items": {"type": "integer"}, "minItems": 1, "description": "Book ids"});
    let target = json!({"type": "string", "description": "A device's target from list_devices, or \"email\" for Send to Kindle by email"});
    let words = json!({"type": "array", "items": {"type": "string"}});
    let device = json!({"type": "string", "description": "A device's target from list_devices"});
    vec![
        spec(
            "search_books",
            "Search books",
            "read",
            "Lists books of the library, newest first unless sorted otherwise. Returns the number of matches and one page of them with id, title, authors, series, tags, formats, rating and the reader's own status.",
            object(
                json!({
                    "search": {"type": "string", "description": "Words or fields such as author:\"Le Guin\", tag:fantasy, series:Earthsea, format:epub. Leave out to list everything."},
                    "sortBy": {"type": "string", "enum": ["title", "author", "series", "added", "published", "modified", "rating", "size", "publisher", "duration"]},
                    "descending": {"type": "boolean"},
                    "scope": {"type": "string", "enum": ["ebooks", "audiobooks", "all"], "description": "Defaults to ebooks"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "Defaults to 50"},
                    "offset": {"type": "integer", "minimum": 0},
                }),
                &[],
            ),
        ),
        spec(
            "get_book",
            "Get a book",
            "read",
            "Everything the library holds about one book: metadata, description, identifiers and files.",
            object(json!({"id": id}), &["id"]),
        ),
        spec(
            "list_categories",
            "List authors, tags and series",
            "read",
            "The values books are grouped by, each with its number of books: authors, series, tags, publishers, languages, formats and ratings.",
            object(
                json!({
                    "kind": {"type": "string", "description": "Only this group, such as authors, tags or series"},
                    "search": {"type": "string", "description": "Only count books matching this search"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000, "description": "Most values per group, largest first. Defaults to 100"},
                }),
                &[],
            ),
        ),
        spec(
            "get_highlights",
            "Get highlights",
            "read",
            "The reader's highlights, notes and bookmarks in one book.",
            object(json!({"id": id}), &["id"]),
        ),
        spec(
            "reading_overview",
            "Reading overview",
            "read",
            "Reading time, pages and streaks from the reader's devices, the reading goals with the progress towards them, finished books by date, and how far each started book was read.",
            object(
                json!({"utcOffsetMinutes": {"type": "integer", "description": "The reader's time zone as minutes east of UTC, for counting days. Defaults to 0"}}),
                &[],
            ),
        ),
        spec(
            "list_devices",
            "List devices",
            "read",
            "The reader's e-readers with battery, storage and last connection, the Send to Kindle address, and the books sent to each with their delivery state.",
            object(json!({}), &[]),
        ),
        spec(
            "update_book",
            "Edit a book",
            "edit",
            "Changes the metadata of one book. Only the given fields change; a list replaces the old list.",
            object(
                json!({
                    "id": id,
                    "patch": {
                        "type": "object",
                        "properties": {
                            "title": {"type": "string"},
                            "titleSort": {"type": "string"},
                            "authors": words,
                            "authorSort": {"type": "string"},
                            "series": {"type": "string", "description": "An empty text removes the series"},
                            "seriesIndex": {"type": "number"},
                            "tags": words,
                            "publisher": {"type": "string"},
                            "pubdate": {"type": "string", "description": "ISO date"},
                            "languages": words,
                            "identifiers": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Such as {\"isbn\": \"…\"}"},
                            "rating": {"type": "integer", "minimum": 0, "maximum": 10, "description": "Half stars: 10 is five stars"},
                            "comments": {"type": "string", "description": "The description, as HTML"},
                        },
                        "additionalProperties": false,
                    },
                }),
                &["id", "patch"],
            ),
        ),
        spec(
            "bulk_update_books",
            "Edit several books",
            "edit",
            "Applies the same change to several books, for example adding a tag or putting them in a series.",
            object(
                json!({
                    "ids": ids,
                    "patch": {
                        "type": "object",
                        "properties": {
                            "authors": words,
                            "series": {"type": "string"},
                            "seriesStart": {"type": "number", "description": "Number the books from here, in the order of ids"},
                            "addTags": words,
                            "removeTags": words,
                            "clearTags": {"type": "boolean"},
                            "publisher": {"type": "string"},
                            "pubdate": {"type": "string"},
                            "languages": words,
                            "rating": {"type": "integer", "minimum": 0, "maximum": 10},
                        },
                        "additionalProperties": false,
                    },
                }),
                &["ids", "patch"],
            ),
        ),
        spec(
            "set_book_status",
            "Set reading status",
            "edit",
            "Sets the reader's own status or rating of a book. Leave a field out to keep it; null clears it.",
            object(
                json!({
                    "id": id,
                    "status": {"type": ["string", "null"], "enum": ["want", "reading", "read", null]},
                    "rating": {"type": ["integer", "null"], "minimum": 1, "maximum": 10, "description": "Half stars: 10 is five stars"},
                }),
                &["id"],
            ),
        ),
        spec(
            "set_reading_goals",
            "Set reading goals",
            "edit",
            "Sets the reader's reading goals, which their e-reader takes over at its next sync. Only the given goals change; 0 switches a goal off. reading_overview shows the goals and how far along the reader is.",
            object(
                json!({
                    "booksYear": {"type": "integer", "minimum": 0, "maximum": 365, "description": "Books to finish in a year"},
                    "secondsMonth": {"type": "integer", "minimum": 0, "maximum": 1260000, "description": "Reading time in a month, in seconds"},
                    "secondsDay": {"type": "integer", "minimum": 0, "maximum": 43200, "description": "Reading time in a day, in seconds"},
                    "pagesDay": {"type": "integer", "minimum": 0, "maximum": 1000, "description": "Pages in a day"},
                    "daysWeek": {"type": "integer", "minimum": 0, "maximum": 7, "description": "Days with reading in a week"},
                }),
                &[],
            ),
        ),
        spec(
            "fetch_metadata",
            "Look up metadata",
            "edit",
            "Looks a book up in online catalogues and returns the best matching metadata. Nothing is changed; apply what fits with update_book.",
            object(json!({"id": id}), &["id"]),
        ),
        spec(
            "send_to_device",
            "Send books to a device",
            "send",
            "Queues books for one of the reader's devices or for Send to Kindle by email. A device fetches them at its next sync.",
            object(json!({"ids": ids, "target": target}), &["ids", "target"]),
        ),
        spec(
            "unsend_book",
            "Take a book off the list",
            "send",
            "Removes a book from a device's list. A copy already on the device stays there.",
            object(
                json!({"target": target, "bookId": id}),
                &["target", "bookId"],
            ),
        ),
        spec(
            "set_send_rules",
            "Set automatic sending rules",
            "send",
            "Narrows what automatic sending queues for a device or for Send to Kindle by email. Rules have no effect while automatic sending is off, so give auto to switch it on or off too; left out, the switch stays as it is. Give rules, auto or both: without rules the stored rules stay as they are, and rules null removes them. Returns the target's switch and rules as they are afterwards. A book is sent when any entry of match fits it, and every book when match is empty. keep, for devices only, instead holds that many unfinished matching books on the device and brings the next one when a book is finished. Without rules every new book is sent.",
            object(
                json!({
                    "target": target,
                    "rules": {
                        "type": ["object", "null"],
                        "description": "The new rules, or null for none",
                        "properties": {
                            "match": {
                                "type": "array",
                                "maxItems": 50,
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "field": {"type": "string", "enum": ["series", "author", "tag"]},
                                        "value": {"type": "string", "minLength": 1, "maxLength": 200},
                                    },
                                    "required": ["field", "value"],
                                    "additionalProperties": false,
                                },
                            },
                            "keep": {"type": ["integer", "null"], "minimum": 1, "maximum": 50},
                        },
                        "additionalProperties": false,
                    },
                    "auto": {"type": "boolean", "description": "Switches automatic sending: on after the rules are stored, off before"},
                }),
                &["target"],
            ),
        ),
        spec(
            "remove_from_device",
            "Remove a book from a device",
            "devices",
            "Has a KOReader device delete its copy of a book at its next sync.",
            object(
                json!({"target": target, "bookId": id}),
                &["target", "bookId"],
            ),
        ),
        spec(
            "list_device_files",
            "List the files on a device",
            "read",
            "Every book file a KOReader device listed at its last sync, with its path, size, title, the library book it is linked to and whether it is waiting to be removed.",
            object(json!({"target": device}), &["target"]),
        ),
        spec(
            "remove_device_files",
            "Remove files from a device",
            "devices",
            "Has a KOReader device delete these files at its next sync, also ones Shelfmark did not put there. With remove false the request is taken back. Paths are those of list_device_files.",
            object(
                json!({
                    "target": device,
                    "paths": {"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "File paths from list_device_files"},
                    "remove": {"type": "boolean", "description": "Defaults to true"},
                }),
                &["target", "paths"],
            ),
        ),
        spec(
            "list_reader_settings",
            "List reader settings",
            "devices",
            "The reader's sets of KOReader settings, their wallpapers, and which device uses which set.",
            object(json!({}), &[]),
        ),
        spec(
            "save_reader_settings",
            "Save reader settings",
            "devices",
            "Creates a set of KOReader settings, or replaces one when its id is given. Devices using it apply it at their next sync. Groups: sleep {show: cover|wallpaper|wallpapers|progress|status|keep, wallpaper: id, message: none|text|highlight, text, background: black|white|none, fit: fit|stretch}, library {flat, sort, reverse, hidden, unsupported, view: classic|mosaic_image|list_image_meta|list_only_meta|list_image_filename}, reading {font, size 12-44, spacing 70-200, margin 0-100, night, clock12}, device {suspend minutes, light 0-100, warmth 0-100, language}, files {folders: none|author|series|author_series, collections: none|series|tags|both}, dictionaries {use: 1 to 50 of {name, catalogue: {from, to}} with language codes such as eng and deu, fuzzy: fuzzy search on or off}. In dictionaries.use the listed ones are switched on in that order and all others off; with catalogue the name is an entry of KOReader's own download list, which the device downloads when it is missing, without catalogue it is an installed dictionary by its name. Whatever is left out stays as it is on the device.",
            object(
                json!({
                    "id": {"type": "integer", "description": "The set to replace"},
                    "name": {"type": "string"},
                    "settings": {"type": "object"},
                }),
                &["name", "settings"],
            ),
        ),
        spec(
            "assign_reader_settings",
            "Assign reader settings",
            "devices",
            "Chooses the set of reader settings a device uses, or none.",
            object(
                json!({
                    "device": {"type": "integer", "description": "The device's id from list_devices"},
                    "profile": {"type": ["integer", "null"], "description": "The set's id, or null for none"},
                }),
                &["device", "profile"],
            ),
        ),
        spec(
            "get_audiobook",
            "Get an audiobook",
            "audio",
            "One audiobook with its files, chapters and listening position. Audiobooks are found with search_books and the scope audiobooks.",
            object(
                json!({"id": {"type": "integer", "description": "The audiobook's id"}}),
                &["id"],
            ),
        ),
        spec(
            "link_audiobook",
            "Link an audiobook to a book",
            "audio",
            "Pairs an audiobook with the ebook of the same work.",
            object(
                json!({"audiobookId": {"type": "integer"}, "bookId": id}),
                &["audiobookId", "bookId"],
            ),
        ),
        spec(
            "delete_books",
            "Delete books",
            "delete",
            "Deletes books and all their files from the library. This cannot be undone.",
            object(json!({"ids": ids}), &["ids"]),
        ),
        spec(
            "remove_format",
            "Delete one format of a book",
            "delete",
            "Deletes one file of a book, such as its MOBI, and keeps the book. This cannot be undone.",
            object(
                json!({"id": id, "format": {"type": "string", "description": "Such as EPUB"}}),
                &["id", "format"],
            ),
        ),
        spec(
            "list_users",
            "List users",
            "admin",
            "The accounts on this server with their role.",
            object(json!({}), &[]),
        ),
    ]
});

fn pick(args: &Value, keys: &[&str]) -> Value {
    let mut kept = Map::new();
    for key in keys {
        if let Some(value) = args.get(*key) {
            kept.insert((*key).to_owned(), value.clone());
        }
    }
    Value::Object(kept)
}

fn count(args: &Value, key: &str, default: usize, most: usize) -> usize {
    args.get(key)
        .and_then(Value::as_u64)
        .map_or(default, |n| (n as usize).min(most))
}

fn brief(row: Value) -> Value {
    let Value::Object(row) = row else {
        return row;
    };
    let mut kept = Map::new();
    for key in [
        "id",
        "title",
        "authors",
        "series",
        "seriesIndex",
        "tags",
        "formats",
        "languages",
        "pubdate",
        "rating",
        "status",
        "myRating",
        "kind",
        "audiobookId",
        "pairedBookId",
    ] {
        match row.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::Array(items)) if items.is_empty() => {}
            Some(_) if key == "seriesIndex" && row.get("series").is_none_or(Value::is_null) => {}
            Some(value) => {
                kept.insert(key.to_owned(), value.clone());
            }
        }
    }
    Value::Object(kept)
}

#[derive(Clone)]
pub struct Mcp {
    server: Server,
}

impl Mcp {
    async fn op(&self, access: &Access, op: &str, args: Value) -> Result<String, String> {
        let raw = self.server.service.call(&access.caller(), op, args).await?;
        Ok(match raw.get() {
            "null" => "Done".to_owned(),
            text => text.to_owned(),
        })
    }

    async fn run(&self, name: &str, args: Value, access: &Access) -> Result<String, String> {
        let user = access.user.id;
        match name {
            "search_books" => {
                let query = pick(&args, &["search", "sortBy", "descending", "scope"]);
                let raw = self
                    .op(access, "list_books", json!({"query": query}))
                    .await?;
                let rows: Vec<Value> = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                let (limit, offset) = (
                    count(&args, "limit", 50, 200).max(1),
                    count(&args, "offset", 0, usize::MAX),
                );
                let total = rows.len();
                let books: Vec<Value> = rows
                    .into_iter()
                    .skip(offset)
                    .take(limit)
                    .map(brief)
                    .collect();
                Ok(json!({"total": total, "offset": offset, "books": books}).to_string())
            }
            "get_book" => self.op(access, "get_book", pick(&args, &["id"])).await,
            "list_categories" => {
                let raw = self
                    .op(
                        access,
                        "get_categories",
                        json!({"search": args.get("search"), "scope": "all"}),
                    )
                    .await?;
                let groups: Vec<Value> = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                let kind = args.get("kind").and_then(Value::as_str);
                let limit = count(&args, "limit", 100, 1000).max(1);
                let mut found = Map::new();
                for group in groups {
                    let key = group["key"].as_str().unwrap_or_default().to_owned();
                    if kind.is_some_and(|k| !k.eq_ignore_ascii_case(&key)) {
                        continue;
                    }
                    let mut items: Vec<&Value> = group["items"]
                        .as_array()
                        .map(|a| a.iter().collect())
                        .unwrap_or_default();
                    let total = items.len();
                    items
                        .sort_by_key(|item| std::cmp::Reverse(item["count"].as_u64().unwrap_or(0)));
                    let values: Vec<Value> = items
                        .into_iter()
                        .take(limit)
                        .map(|item| json!({"name": item["name"], "count": item["count"]}))
                        .collect();
                    found.insert(key, json!({"total": total, "values": values}));
                }
                Ok(Value::Object(found).to_string())
            }
            "get_highlights" => self.op(access, "annotations", pick(&args, &["id"])).await,
            "reading_overview" => {
                let offset = args
                    .get("utcOffsetMinutes")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let stats = self
                    .op(access, "reading_stats", json!({"offset": offset}))
                    .await?;
                let progress = self.op(access, "reading_progress", json!({})).await?;
                Ok(format!(r#"{{"stats":{stats},"progress":{progress}}}"#))
            }
            "list_devices" => self.op(access, "kindle_status", json!({})).await,
            "update_book" => {
                self.op(access, "update_book", pick(&args, &["id", "patch"]))
                    .await
            }
            "bulk_update_books" => {
                self.op(access, "bulk_update", pick(&args, &["ids", "patch"]))
                    .await
            }
            "set_book_status" => {
                let now = self.op(access, "book_status", pick(&args, &["id"])).await?;
                let now: Value = serde_json::from_str(&now).map_err(|e| e.to_string())?;
                let mut next = pick(&args, &["id", "status", "rating"]);
                for key in ["status", "rating"] {
                    if next.get(key).is_none() {
                        next[key] = now.get(key).cloned().unwrap_or(Value::Null);
                    }
                }
                self.op(access, "set_book_status", next).await
            }
            "set_reading_goals" => {
                self.op(access, "set_reading_goals", json!({"goals": args}))
                    .await
            }
            "fetch_metadata" => self.op(access, "best_metadata", pick(&args, &["id"])).await,
            "send_to_device" => {
                self.op(access, "kindle_send", pick(&args, &["ids", "target"]))
                    .await
            }
            "set_send_rules" => {
                let auto = match args.get("auto") {
                    None | Some(Value::Null) => None,
                    Some(Value::Bool(on)) => Some(*on),
                    Some(_) => return Err("auto is true or false".to_owned()),
                };
                let rules = args.get("rules").is_some();
                if !rules && auto.is_none() {
                    return Err("Give rules, auto or both".to_owned());
                }
                let target = args.get("target").cloned().unwrap_or(Value::Null);
                let switch = json!({"target": target, "auto": auto});
                if auto == Some(false) {
                    self.op(access, "kindle_set_auto", switch.clone()).await?;
                }
                if rules {
                    self.op(
                        access,
                        "kindle_set_rules",
                        pick(&args, &["target", "rules"]),
                    )
                    .await?;
                }
                if auto == Some(true) {
                    self.op(access, "kindle_set_auto", switch).await?;
                }
                let status = self.op(access, "kindle_status", json!({})).await?;
                let status: Value = serde_json::from_str(&status).map_err(|e| e.to_string())?;
                let found = if target == "email" {
                    &status["email"]
                } else {
                    status["devices"]
                        .as_array()
                        .and_then(|devices| devices.iter().find(|d| d["target"] == target))
                        .unwrap_or(&Value::Null)
                };
                Ok(
                    json!({"target": target, "auto": found["auto"], "rules": found["rules"]})
                        .to_string(),
                )
            }
            "unsend_book" => {
                self.op(access, "kindle_remove", pick(&args, &["target", "bookId"]))
                    .await
            }
            "remove_from_device" => {
                self.op(
                    access,
                    "kindle_remove_from_device",
                    pick(&args, &["target", "bookId"]),
                )
                .await
            }
            "list_device_files" => {
                self.op(access, "kindle_device_files", pick(&args, &["target"]))
                    .await
            }
            "remove_device_files" => {
                let mut asked = pick(&args, &["target", "paths", "remove"]);
                if asked.get("remove").is_none() {
                    asked["remove"] = true.into();
                }
                self.op(access, "kindle_remove_files", asked).await
            }
            "list_reader_settings" => profiles::overview(&self.server, user)
                .await
                .map(|found| found.to_string())
                .map_err(|e| e.to_string()),
            "save_reader_settings" => {
                let name = args
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let settings =
                    serde_json::from_value(args.get("settings").cloned().unwrap_or(json!({})))
                        .map_err(|e| format!("These settings are not understood: {e}"))?;
                let id = args.get("id").and_then(Value::as_i64);
                profiles::store(&self.server, user, id, name, settings)
                    .await
                    .map(|saved| saved.to_string())
                    .map_err(|e| e.to_string())
            }
            "assign_reader_settings" => {
                let device = args
                    .get("device")
                    .and_then(Value::as_i64)
                    .ok_or("device is missing")?;
                let profile = args.get("profile").and_then(Value::as_i64);
                let accounts = self.server.users().clone();
                match blocking(move || accounts.assign_profile(user, device, profile)).await {
                    Ok(true) => Ok("Done".to_owned()),
                    Ok(false) => Err("No such device or set of settings".to_owned()),
                    Err(err) => Err(err.to_string()),
                }
            }
            "get_audiobook" => self.op(access, "audiobook", pick(&args, &["id"])).await,
            "link_audiobook" => {
                self.op(
                    access,
                    "audio_link",
                    pick(&args, &["audiobookId", "bookId"]),
                )
                .await
            }
            "delete_books" => self.op(access, "delete_books", pick(&args, &["ids"])).await,
            "remove_format" => {
                self.op(access, "remove_format", pick(&args, &["id", "format"]))
                    .await
            }
            "list_users" => {
                let accounts = self.server.users().clone();
                let users = blocking(move || accounts.list())
                    .await
                    .map_err(|e| e.to_string())?;
                let users: Vec<Value> = users
                    .iter()
                    .map(|u| {
                        json!({
                            "id": u.id,
                            "name": u.name,
                            "role": if u.role == Role::Admin { "admin" } else { "member" },
                            "disabled": u.disabled,
                        })
                    })
                    .collect();
                Ok(Value::Array(users).to_string())
            }
            _ => Err(format!("Unknown tool {name}")),
        }
    }
}

fn access(context: &RequestContext<RoleServer>) -> Result<Access, ErrorData> {
    context
        .extensions
        .get::<Parts>()
        .and_then(|parts| parts.extensions.get::<Access>())
        .cloned()
        .ok_or_else(|| ErrorData::invalid_request("unauthorized", None))
}

impl ServerHandler for Mcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new("shelfmark", env!("CARGO_PKG_VERSION")).with_title("Shelfmark"),
            )
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let access = access(&context)?;
        Ok(ListToolsResult::with_all_items(
            TOOLS
                .iter()
                .filter(|spec| access.allows(spec.scope))
                .map(Spec::tool)
                .collect(),
        ))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let access = access(&context)?;
        let Some(spec) = TOOLS.iter().find(|spec| spec.name == request.name) else {
            return Err(ErrorData::invalid_params(
                format!("Unknown tool {}", request.name),
                None,
            ));
        };
        if !access.allows(spec.scope) {
            return Ok(CallToolResult::error(vec![ContentBlock::text(format!(
                "This access token is not allowed to {}: it lacks the permission \"{}\".",
                spec.title.to_lowercase(),
                spec.scope
            ))])
            .into());
        }
        let args = Value::Object(request.arguments.unwrap_or_default());
        let result = match self.run(spec.name, args, &access).await {
            Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
            Err(err) => CallToolResult::error(vec![ContentBlock::text(err)]),
        };
        Ok(result.into())
    }
}

pub fn service(server: Server) -> StreamableHttpService<Mcp, NeverSessionManager> {
    StreamableHttpService::new(
        move || {
            Ok(Mcp {
                server: server.clone(),
            })
        },
        Arc::new(NeverSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .with_sse_keep_alive(None)
            .disable_allowed_hosts(),
    )
}

fn token_json(token: &AccessToken) -> Value {
    json!({
        "id": token.id,
        "name": token.name,
        "scopes": token.scopes,
        "created": token.created,
        "lastUsed": token.last_used,
        "expires": token.expires,
    })
}

pub async fn tokens(State(server): State<Server>, Extension(authed): Extension<Authed>) -> Reply {
    let accounts = server.users().clone();
    let user = authed.user.id;
    let found = blocking(move || accounts.access_tokens(user))
        .await
        .map_err(failure)?;
    Ok(Json(found.iter().map(token_json).collect::<Vec<_>>()).into_response())
}

#[derive(Deserialize)]
struct NewToken {
    name: String,
    scopes: Vec<String>,
    #[serde(default)]
    days: Option<u32>,
}

pub async fn create_token(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    body: Bytes,
) -> Reply {
    let new: NewToken = parse(&body)?;
    if new.days.is_some_and(|days| days == 0 || days > 3650) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "The expiry is between 1 and 3650 days",
        )
        .into());
    }
    let accounts = server.users().clone();
    let user = authed.user.id;
    let (made, token) = blocking(move || {
        let at = now();
        let expires = new.days.map(|days| at + i64::from(days) * DAY);
        accounts.add_access_token(user, &new.name, &new.scopes, expires, at)
    })
    .await
    .map_err(failure)?;
    let mut made = token_json(&made);
    made["token"] = json!(token);
    Ok(Json(made).into_response())
}

pub async fn remove_token(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let accounts = server.users().clone();
    let user = authed.user.id;
    let found = blocking(move || accounts.delete_access_token(user, id))
        .await
        .map_err(failure)?;
    Ok(if found {
        StatusCode::NO_CONTENT.into_response()
    } else {
        not_found()
    })
}
