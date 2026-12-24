use axum::body::Bytes;
use axum::extract::{Path as Params, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Value, json};
use shelfmark_accounts::{Crash, MAX_CRASHES, MAX_LOG, now};

use crate::auth::{Authed, DeviceAuthed, blocking};
use crate::profiles::{cut, done};
use crate::routes::{Reply, Server, failure, not_found, parse, whole};

const MAX_STEPS: usize = 40;
const MAX_PROBLEMS: usize = 10;
const MAX_BOOKS: usize = 200;
const MAX_TEXT: usize = 300;
const MAX_STEP: usize = 40;
const WHAT: [&str; 9] = [
    "received",
    "failed",
    "removed",
    "progress",
    "highlights",
    "finished",
    "rated",
    "moved",
    "linked",
];

fn number(value: &Value, most: f64) -> Option<u64> {
    whole(value.as_f64(), most)
}

fn each<T>(value: &Value, most: usize, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    value
        .as_array()
        .map(|list| list.iter().filter_map(read).take(most).collect())
        .unwrap_or_default()
}

fn step(sent: &Value) -> Option<Value> {
    Some(json!({
        "name": cut(&sent["name"], MAX_STEP)?,
        "ms": number(&sent["ms"], 1e9).unwrap_or(0),
        "requests": number(&sent["requests"], 1e6).unwrap_or(0),
        "sent": number(&sent["sent"], 1e15).unwrap_or(0),
        "received": number(&sent["received"], 1e15).unwrap_or(0),
        "problems": each(&sent["problems"], MAX_PROBLEMS, |problem| cut(problem, MAX_TEXT)),
    }))
}

fn book(sent: &Value) -> Option<Value> {
    let what = sent["what"].as_str()?;
    Some(json!({
        "what": WHAT.iter().find(|known| **known == what)?,
        "title": cut(&sent["title"], MAX_TEXT)?,
        "note": cut(&sent["note"], MAX_TEXT),
    }))
}

pub fn detail(sent: &Value) -> Option<Value> {
    sent.is_object().then(|| {
        json!({
            "ms": number(&sent["ms"], 1e9),
            "plugin": number(&sent["plugin"], 1e9),
            "battery": number(&sent["battery"], 100.0),
            "steps": each(&sent["steps"], MAX_STEPS, step),
            "books": each(&sent["books"], MAX_BOOKS, book),
        })
    })
}

#[derive(Deserialize)]
struct SentLog {
    koreader: Option<String>,
    plugin: Option<String>,
    #[serde(default)]
    crashes: Vec<SentCrash>,
}

#[derive(Deserialize)]
struct SentCrash {
    at: f64,
    started: Option<f64>,
    step: Option<Value>,
    log: Option<String>,
}

fn clean(text: Option<String>) -> Option<String> {
    let mut text = text?;
    if text.len() > MAX_LOG {
        let from = (text.len() - MAX_LOG..)
            .find(|at| text.is_char_boundary(*at))
            .unwrap_or(text.len());
        text.drain(..from);
    }
    text.retain(|c| matches!(c, '\n' | '\t') || !c.is_control());
    Some(text)
}

fn moment(at: f64) -> i64 {
    (at * 1000.0) as i64
}

pub async fn report(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    if linked.kindle {
        return Ok(not_found());
    }
    let sent: SentLog = parse(&body)?;
    let koreader = clean(sent.koreader);
    let plugin = clean(sent.plugin);
    let crashes: Vec<Crash> = sent
        .crashes
        .into_iter()
        .take(MAX_CRASHES)
        .map(|crash| Crash {
            at: moment(crash.at),
            started: crash.started.map(moment),
            step: crash.step.and_then(|step| cut(&step, MAX_TEXT)),
            log: clean(crash.log),
        })
        .collect();
    let accounts = server.users().clone();
    let (user, device) = (linked.user.id, linked.device);
    blocking(move || {
        accounts.add_device_log(
            user,
            device,
            koreader.as_deref(),
            plugin.as_deref(),
            &crashes,
            now(),
        )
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
    let found = blocking(move || accounts.forget_device_log(user, device))
        .await
        .map_err(failure)?;
    Ok(done(found))
}

pub async fn show(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let accounts = server.users().clone();
    let user = authed.user.id;
    let found = blocking(move || accounts.device_log(user, id))
        .await
        .map_err(failure)?;
    Ok(match found {
        Some(log) => Json(log).into_response(),
        None => not_found(),
    })
}
