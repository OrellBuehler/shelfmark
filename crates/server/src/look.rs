use axum::body::Bytes;
use axum::extract::{Path as Params, Query, State};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use shelfmark_accounts::{Capture, Error as AccountsError, SCREEN_KINDS, now};
use shelfmark_app::DeviceCall;

use crate::auth::{Authed, DeviceAuthed, blocking};
use crate::profiles::{self, MAX_DICTIONARIES, MAX_DICTIONARY, cut, done, language, reported};
use crate::routes::{
    Denied, PRIVATE_IMMUTABLE, Reply, Server, error, failure, not_found, parse, short,
};

const MAX_SIDE: u32 = 10_000;
const MAX_FONTS: usize = 500;
const MAX_CATALOGUE: usize = 2000;
const MAX_TITLE: usize = 500;
const MAX_AUTHORS: usize = 1000;
const MAX_MESSAGE: usize = 2000;
const MAX_PAGES: u32 = 1_000_000;

fn count(value: &Value, low: u32, high: u32) -> Option<u32> {
    let value = value.as_f64()?;
    Some(value.clamp(low.into(), high.into()).round() as u32)
}

fn word<'a>(value: &Value, known: &[&'a str]) -> Option<&'a str> {
    let value = value.as_str()?;
    known.iter().copied().find(|word| *word == value)
}

fn list<T>(value: &Value, most: usize, each: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    Some(
        value
            .as_array()?
            .iter()
            .filter_map(each)
            .take(most)
            .collect(),
    )
}

fn screen(sent: &Value) -> Value {
    let side = |key: &str| {
        let side = sent[key].as_f64().filter(|side| *side >= 1.0)?;
        Some(side.min(MAX_SIDE.into()).round() as u32)
    };
    let (Some(width), Some(height)) = (side("width"), side("height")) else {
        return Value::Null;
    };
    let scale = sent["scale"]
        .as_f64()
        .filter(|scale| *scale > 0.0)
        .map_or(f64::from(width.min(height)) / 600.0, |scale| {
            scale.clamp(0.1, 20.0)
        });
    let has = |key: &str| sent[key].as_bool().unwrap_or(false);
    json!({
        "width": width,
        "height": height,
        "scale": scale,
        "color": has("color"),
        "light": has("light"),
        "warmth": has("warmth"),
    })
}

fn sleep(sent: &Value) -> Value {
    if !sent.is_object() {
        return Value::Null;
    }
    let message = sent["message"].as_str().map(|message| {
        message
            .chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .take(MAX_MESSAGE)
            .collect::<String>()
    });
    json!({
        "container": word(&sent["container"], &["box", "banner"]).unwrap_or("box"),
        "position": count(&sent["position"], 0, 100).unwrap_or(50),
        "alpha": count(&sent["alpha"], 0, 100).unwrap_or(100),
        "around": word(&sent["around"], &["none", "black", "white"]).unwrap_or("none"),
        "stretch": count(&sent["stretch"], 0, 100),
        "message": message.filter(|message| !message.trim().is_empty()),
    })
}

fn browser(sent: &Value) -> Value {
    if !sent.is_object() {
        return Value::Null;
    }
    json!({
        "columns": count(&sent["columns"], 1, 10).unwrap_or(3),
        "rows": count(&sent["rows"], 1, 10).unwrap_or(3),
        "lines": count(&sent["lines"], 1, 50),
        "plainLines": count(&sent["plainLines"], 1, 50).unwrap_or(14),
        "title": cut(&sent["title"], MAX_TITLE).unwrap_or_default(),
        "mixed": sent["mixed"].as_bool().unwrap_or(false),
        "progress": sent["progress"].as_bool().unwrap_or(true),
    })
}

fn book(sent: &Value) -> Value {
    if !sent.is_object() {
        return Value::Null;
    }
    let authors = sent["authors"].as_str().map(|authors| {
        let names: Vec<&str> = authors.split('\n').filter(|a| !a.is_empty()).collect();
        Value::from(names.join(", "))
    });
    json!({
        "id": sent["id"]
            .as_f64()
            .filter(|id| *id >= 1.0 && id.fract() == 0.0)
            .map(|id| id as i64),
        "title": cut(&sent["title"], MAX_TITLE).unwrap_or_default(),
        "authors": authors.and_then(|a| cut(&a, MAX_AUTHORS)).unwrap_or_default(),
        "series": cut(&sent["series"], MAX_TITLE),
        "pages": count(&sent["pages"], 0, MAX_PAGES),
        "page": count(&sent["page"], 0, MAX_PAGES),
        "fraction": sent["fraction"].as_f64().map(|f| f.clamp(0.0, 1.0)),
        "status": word(&sent["status"], &["reading", "complete", "abandoned"]),
    })
}

fn catalogue_key(sent: &Value) -> Option<Value> {
    let code = |key: &str| sent[key].as_str().filter(|code| language(code));
    Some(json!({
        "name": cut(&sent["name"], MAX_DICTIONARY)?,
        "from": code("from")?,
        "to": code("to")?,
    }))
}

fn dictionary(sent: &Value) -> Option<Value> {
    Some(json!({
        "name": cut(&sent["name"], MAX_DICTIONARY)?,
        "language": cut(&sent["language"], 32),
        "words": words(&sent["words"]),
        "enabled": sent["enabled"].as_bool().unwrap_or(true),
        "catalogue": catalogue_key(&sent["catalogue"]),
    }))
}

fn words(value: &Value) -> Option<u64> {
    let words = value.as_f64().filter(|words| *words >= 0.0)?;
    Some(words.min(1e12) as u64)
}

fn entry(sent: &Value) -> Option<Value> {
    let mut entry = catalogue_key(sent)?;
    entry["words"] = words(&sent["words"]).into();
    entry["license"] = cut(&sent["license"], MAX_DICTIONARY).into();
    Some(entry)
}

fn normalise(sent: &Value) -> Value {
    json!({
        "screen": screen(&sent["screen"]),
        "settings": reported(&sent["settings"]),
        "sleep": sleep(&sent["sleep"]),
        "browser": browser(&sent["browser"]),
        "book": book(&sent["book"]),
        "fonts": list(&sent["fonts"], MAX_FONTS, |font| cut(font, MAX_DICTIONARY)),
        "dictionaries": list(&sent["dictionaries"], MAX_DICTIONARIES, dictionary),
    })
}

pub async fn report(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    if linked.kindle {
        return Ok(not_found());
    }
    let look = normalise(&Value::Object(parse::<Map<String, Value>>(&body)?));
    let accounts = server.users().clone();
    let (user, device) = (linked.user.id, linked.device);
    let answer = blocking(move || {
        accounts.set_device_look(user, device, &look, now())?;
        let screens: Map<String, Value> = accounts
            .device_screens(user, device)?
            .into_iter()
            .map(|screen| (screen.kind, screen.sha256.into()))
            .collect();
        let running = accounts
            .devices(user)?
            .into_iter()
            .find(|d| d.id == device)
            .and_then(|d| d.state)
            .and_then(|state| serde_json::from_str::<Value>(&state).ok())
            .and_then(|state| state["koreader"].as_str().map(str::to_owned));
        let wanted = match accounts.device_catalogue(user, device)? {
            Some((had, _)) => running.is_some() && had != running,
            None => true,
        };
        Ok::<_, AccountsError>(json!({ "catalogue": wanted, "screens": screens }))
    })
    .await
    .map_err(failure)?;
    Ok(Json(answer).into_response())
}

#[derive(Deserialize)]
pub struct Size {
    width: u32,
    height: u32,
    sha256: Option<String>,
}

pub async fn capture(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(kind): Params<String>,
    Query(size): Query<Size>,
    body: Bytes,
) -> Reply {
    if linked.kindle || !SCREEN_KINDS.contains(&kind.as_str()) {
        return Ok(not_found());
    }
    let accounts = server.users().clone();
    let (user, device) = (linked.user.id, linked.device);
    if body.is_empty()
        && let Some(sha256) = size.sha256
    {
        let found =
            blocking(move || accounts.confirm_device_screen(user, device, &kind, &sha256, now()))
                .await
                .map_err(failure)?;
        return Ok(done(found));
    }
    let Some(mime) =
        profiles::kind(&body).filter(|mime| matches!(*mime, "image/png" | "image/jpeg"))
    else {
        return Err(error(StatusCode::BAD_REQUEST, "A screen is a PNG or JPEG picture").into());
    };
    let side = 1..=MAX_SIDE;
    if !side.contains(&size.width) || !side.contains(&size.height) {
        let message = format!("A screen is 1 to {MAX_SIDE} pixels wide and high");
        return Err(error(StatusCode::BAD_REQUEST, &message).into());
    }
    blocking(move || {
        let capture = Capture {
            kind: &kind,
            mime,
            width: size.width,
            height: size.height,
            data: &body,
        };
        accounts.set_device_screen(user, device, capture, now())
    })
    .await
    .map_err(failure)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn forget(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
) -> Reply {
    if linked.kindle {
        return Ok(not_found());
    }
    let accounts = server.users().clone();
    let (user, device) = (linked.user.id, linked.device);
    let found = blocking(move || accounts.forget_device_look(user, device))
        .await
        .map_err(failure)?;
    Ok(done(found))
}

pub async fn catalogue_report(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    if linked.kindle {
        return Ok(not_found());
    }
    let sent = Value::Object(parse::<Map<String, Value>>(&body)?);
    let koreader = short(sent["koreader"].as_str().map(str::to_owned));
    let entries =
        Value::from(list(&sent["dictionaries"], MAX_CATALOGUE, entry).unwrap_or_default());
    let accounts = server.users().clone();
    let (user, device) = (linked.user.id, linked.device);
    blocking(move || {
        accounts.set_device_catalogue(user, device, koreader.as_deref(), &entries, now())
    })
    .await
    .map_err(failure)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn owned(server: &Server, user: i64, device: i64) -> Result<(), Denied> {
    let accounts = server.users().clone();
    let found = blocking(move || accounts.owns_device(user, device))
        .await
        .map_err(failure)?;
    if found {
        Ok(())
    } else {
        Err(not_found().into())
    }
}

async fn highlight(server: &Server, user: i64, device: i64) -> Value {
    let service = server.service.clone();
    match blocking(move || service.device_call(user, device, DeviceCall::Highlight)).await {
        Ok(found) => found.unwrap_or_default(),
        Err(err) => {
            eprintln!("shelfmark-server: could not pick a highlight: {err}");
            Value::Null
        }
    }
}

pub async fn show(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let user = authed.user.id;
    owned(&server, user, id).await?;
    let accounts = server.users().clone();
    let (look, screens) = blocking(move || {
        Ok::<_, AccountsError>((
            accounts.device_look(user, id)?,
            accounts.device_screens(user, id)?,
        ))
    })
    .await
    .map_err(failure)?;
    let screens: Map<String, Value> = screens
        .into_iter()
        .map(|screen| {
            let shot = json!({
                "at": screen.at,
                "width": screen.width,
                "height": screen.height,
                "sha256": screen.sha256,
            });
            (screen.kind, shot)
        })
        .collect();
    let at = look.as_ref().map(|(_, at)| *at);
    let look = look.and_then(|(look, _)| serde_json::from_str::<Value>(&look).ok());
    Ok(Json(json!({
        "at": at,
        "look": look,
        "screens": screens,
        "highlight": highlight(&server, user, id).await,
    }))
    .into_response())
}

#[derive(Deserialize)]
pub struct Version {
    v: Option<String>,
}

pub async fn picture(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params((id, kind)): Params<(i64, String)>,
    Query(version): Query<Version>,
) -> Reply {
    let accounts = server.users().clone();
    let user = authed.user.id;
    let found = blocking(move || accounts.device_screen(user, id, &kind))
        .await
        .map_err(failure)?;
    Ok(match found {
        Some((screen, data)) => {
            let cache = if version.v.as_ref() == Some(&screen.sha256) {
                PRIVATE_IMMUTABLE
            } else {
                "no-store"
            };
            (
                [
                    (CONTENT_TYPE, screen.mime),
                    (CACHE_CONTROL, cache.to_owned()),
                ],
                data,
            )
                .into_response()
        }
        None => not_found(),
    })
}

pub async fn shelf(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let user = authed.user.id;
    owned(&server, user, id).await?;
    let service = server.service.clone();
    let shelf = blocking(move || service.device_shelf(user, id))
        .await
        .map_err(|err| error(StatusCode::INTERNAL_SERVER_ERROR, &err))?;
    Ok(Json(shelf).into_response())
}

pub async fn catalogue(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let user = authed.user.id;
    owned(&server, user, id).await?;
    let accounts = server.users().clone();
    let found = blocking(move || accounts.device_catalogue(user, id))
        .await
        .map_err(failure)?;
    let (koreader, entries) = match found {
        Some((koreader, entries)) => (koreader, serde_json::from_str(&entries).ok()),
        None => (None, None),
    };
    Ok(Json(json!({
        "koreader": koreader,
        "dictionaries": entries.unwrap_or_else(|| json!([])),
    }))
    .into_response())
}
