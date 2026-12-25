use std::ops::RangeInclusive;

use axum::body::Bytes;
use axum::extract::{Path as Params, Query, RawQuery, State};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shelfmark_accounts::{Profile, Wallpaper, now};

use crate::auth::{Authed, DeviceAuthed, blocking};
use crate::routes::{Reply, Server, error, failure, not_found, parse};

const SIZE: RangeInclusive<f64> = 12.0..=44.0;
const SPACING: RangeInclusive<u32> = 70..=200;
const MARGIN: RangeInclusive<u32> = 0..=100;
const SUSPEND: RangeInclusive<u32> = 1..=240;
const PERCENT: RangeInclusive<u32> = 0..=100;
const MAX_TEXT: usize = 500;
const MAX_FONT: usize = 64;
const MAX_USED: usize = 50;
pub(crate) const MAX_DICTIONARY: usize = 200;
pub(crate) const MAX_DICTIONARIES: usize = 500;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Show {
    Cover,
    Wallpaper,
    Wallpapers,
    Progress,
    Status,
    Keep,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Message {
    None,
    Text,
    Highlight,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Background {
    Black,
    White,
    None,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Fit {
    Fit,
    Stretch,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Sort {
    Strcoll,
    Natural,
    Access,
    Date,
    Size,
    Type,
    Title,
    Authors,
    Series,
    PercentUnopenedFirst,
    PercentUnopenedLast,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum View {
    Classic,
    MosaicImage,
    ListImageMeta,
    ListOnlyMeta,
    ListImageFilename,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Folders {
    None,
    Author,
    Series,
    AuthorSeries,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Collections {
    None,
    Series,
    Tags,
    Both,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
struct Files {
    #[serde(skip_serializing_if = "Option::is_none")]
    folders: Option<Folders>,
    #[serde(skip_serializing_if = "Option::is_none")]
    collections: Option<Collections>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
struct Sleep {
    #[serde(skip_serializing_if = "Option::is_none")]
    show: Option<Show>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wallpaper: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background: Option<Background>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fit: Option<Fit>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
struct Library {
    #[serde(skip_serializing_if = "Option::is_none")]
    flat: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sort: Option<Sort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reverse: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unsupported: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    view: Option<View>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
struct Reading {
    #[serde(skip_serializing_if = "Option::is_none")]
    font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spacing: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    margin: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    night: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    clock12: Option<bool>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
struct Behaviour {
    #[serde(skip_serializing_if = "Option::is_none")]
    suspend: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    light: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warmth: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Languages {
    from: String,
    to: String,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Dictionary {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    catalogue: Option<Languages>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
struct Dictionaries {
    #[serde(skip_serializing_if = "Option::is_none")]
    r#use: Option<Vec<Dictionary>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fuzzy: Option<bool>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    sleep: Option<Sleep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    library: Option<Library>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reading: Option<Reading>,
    #[serde(skip_serializing_if = "Option::is_none")]
    device: Option<Behaviour>,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Files>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dictionaries: Option<Dictionaries>,
}

fn plain(text: &str, most: usize) -> bool {
    !text.is_empty() && text.chars().count() <= most && !text.chars().any(char::is_control)
}

pub(crate) fn language(code: &str) -> bool {
    (2..=3).contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphabetic())
}

fn locale(code: &str) -> bool {
    (2..=10).contains(&code.len()) && code.chars().all(|c| c.is_ascii_alphabetic() || c == '_')
}

fn within(value: Option<u32>, range: RangeInclusive<u32>, what: &str) -> Result<(), String> {
    match value {
        Some(v) if !range.contains(&v) => Err(format!(
            "{what} is between {} and {}",
            range.start(),
            range.end()
        )),
        _ => Ok(()),
    }
}

impl Settings {
    fn check(&self, wallpapers: &[Wallpaper]) -> Result<(), String> {
        if let Some(sleep) = &self.sleep {
            if sleep.show == Some(Show::Wallpaper) {
                match sleep.wallpaper {
                    Some(id) if wallpapers.iter().any(|w| w.id == id) => {}
                    _ => return Err("Choose one of your wallpapers".into()),
                }
            } else if sleep.wallpaper.is_some() {
                return Err("A wallpaper goes with the sleep screen \"wallpaper\"".into());
            }
            if sleep.show == Some(Show::Wallpapers) && wallpapers.is_empty() {
                return Err("Upload a wallpaper first".into());
            }
            match (&sleep.text, sleep.message) {
                (Some(text), Some(Message::Text))
                    if text.chars().count() <= MAX_TEXT && !text.trim().is_empty() => {}
                (None, message) if message != Some(Message::Text) => {}
                _ => {
                    return Err(
                        "A fixed sleep screen message needs a text of up to 500 characters".into(),
                    );
                }
            }
        }
        if let Some(reading) = &self.reading {
            if reading
                .font
                .as_deref()
                .is_some_and(|font| !plain(font, MAX_FONT))
            {
                return Err("The font is a name of up to 64 characters".into());
            }
            if reading.size.is_some_and(|size| !SIZE.contains(&size)) {
                return Err("The font size is between 12 and 44".into());
            }
            within(reading.spacing, SPACING, "The line spacing")?;
            within(reading.margin, MARGIN, "The margin")?;
        }
        if let Some(device) = &self.device {
            within(device.suspend, SUSPEND, "The time until sleep")?;
            within(device.light, PERCENT, "The front light")?;
            within(device.warmth, PERCENT, "The warmth")?;
            if device.language.as_deref().is_some_and(|code| !locale(code)) {
                return Err("The language is a code such as en or de_DE".into());
            }
        }
        if let Some(wanted) = self.dictionaries.as_ref().and_then(|d| d.r#use.as_ref()) {
            if !(1..=MAX_USED).contains(&wanted.len()) {
                return Err(format!("Choose 1 to {MAX_USED} dictionaries"));
            }
            for (at, dictionary) in wanted.iter().enumerate() {
                if !plain(&dictionary.name, MAX_DICTIONARY) {
                    return Err(format!(
                        "A dictionary has a name of up to {MAX_DICTIONARY} characters"
                    ));
                }
                if dictionary
                    .catalogue
                    .as_ref()
                    .is_some_and(|c| !language(&c.from) || !language(&c.to))
                {
                    return Err("A dictionary language is a code such as eng".into());
                }
                if wanted[..at].contains(dictionary) {
                    return Err("A dictionary is listed once".into());
                }
            }
        }
        Ok(())
    }

    fn pictures<'a>(&self, wallpapers: &'a [Wallpaper]) -> Vec<&'a Wallpaper> {
        match self
            .sleep
            .as_ref()
            .and_then(|sleep| Some((sleep.show?, sleep.wallpaper)))
        {
            Some((Show::Wallpaper, Some(id))) => wallpapers.iter().filter(|w| w.id == id).collect(),
            Some((Show::Wallpapers, _)) => wallpapers.iter().collect(),
            _ => Vec::new(),
        }
    }
}

fn known<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

pub(crate) fn cut(value: &Value, most: usize) -> Option<String> {
    let text: String = value
        .as_str()?
        .chars()
        .filter(|c| !c.is_control())
        .take(most)
        .collect();
    (!text.trim().is_empty()).then_some(text)
}

fn nearest(value: &Value, range: RangeInclusive<u32>) -> Option<u32> {
    let value = value.as_f64().filter(|v| *v >= 0.0)?;
    Some((value.round() as u32).clamp(*range.start(), *range.end()))
}

fn used(sent: &Value) -> Option<Vec<Dictionary>> {
    let mut found: Vec<Dictionary> = Vec::new();
    for entry in sent.as_array()? {
        if found.len() == MAX_DICTIONARIES {
            break;
        }
        let Some(name) = cut(&entry["name"], MAX_DICTIONARY) else {
            continue;
        };
        let code = |key: &str| {
            let code = entry["catalogue"][key].as_str().filter(|c| language(c))?;
            Some(code.to_owned())
        };
        let catalogue = code("from")
            .zip(code("to"))
            .map(|(from, to)| Languages { from, to });
        let dictionary = Dictionary { name, catalogue };
        if !found.contains(&dictionary) {
            found.push(dictionary);
        }
    }
    Some(found)
}

pub(crate) fn reported(sent: &Value) -> Value {
    if !sent.is_object() {
        return Value::Null;
    }
    let (sleep, library, reading) = (&sent["sleep"], &sent["library"], &sent["reading"]);
    let (device, files, dictionaries) = (&sent["device"], &sent["files"], &sent["dictionaries"]);
    let message = sleep["text"].as_str().map(|text| {
        text.chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .take(MAX_TEXT)
            .collect::<String>()
    });
    let settings = Settings {
        sleep: Some(Sleep {
            show: known(&sleep["show"]),
            wallpaper: sleep["wallpaper"].as_i64().filter(|id| *id > 0),
            message: known(&sleep["message"]),
            text: message.filter(|text| !text.trim().is_empty()),
            background: known(&sleep["background"]),
            fit: known(&sleep["fit"]),
        }),
        library: Some(Library {
            flat: library["flat"].as_bool(),
            sort: known(&library["sort"]),
            reverse: library["reverse"].as_bool(),
            hidden: library["hidden"].as_bool(),
            unsupported: library["unsupported"].as_bool(),
            view: known(&library["view"]),
        }),
        reading: Some(Reading {
            font: cut(&reading["font"], MAX_FONT),
            size: reading["size"]
                .as_f64()
                .filter(|v| *v >= 0.0)
                .map(|v| v.clamp(*SIZE.start(), *SIZE.end())),
            spacing: nearest(&reading["spacing"], SPACING),
            margin: nearest(&reading["margin"], MARGIN),
            night: reading["night"].as_bool(),
            clock12: reading["clock12"].as_bool(),
        }),
        device: Some(Behaviour {
            suspend: nearest(&device["suspend"], SUSPEND)
                .filter(|_| device["suspend"].as_f64() >= Some(1.0)),
            light: nearest(&device["light"], PERCENT),
            warmth: nearest(&device["warmth"], PERCENT),
            language: device["language"]
                .as_str()
                .filter(|code| locale(code))
                .map(str::to_owned),
        }),
        files: Some(Files {
            folders: known(&files["folders"]),
            collections: known(&files["collections"]),
        }),
        dictionaries: Some(Dictionaries {
            r#use: used(&dictionaries["use"]),
            fuzzy: dictionaries["fuzzy"].as_bool(),
        }),
    };
    let mut found = serde_json::to_value(&settings).unwrap_or_default();
    if sleep["show"] == "own" {
        found["sleep"]["show"] = "own".into();
    }
    if let Some(groups) = found.as_object_mut() {
        groups.retain(|_, group| group.as_object().is_some_and(|g| !g.is_empty()));
    }
    found
}

fn profile_json(profile: &Profile) -> Value {
    json!({
        "id": profile.id,
        "name": profile.name,
        "settings": serde_json::from_str::<Value>(&profile.settings).unwrap_or(Value::Null),
        "updated": profile.updated,
    })
}

fn wallpaper_json(wallpaper: &Wallpaper) -> Value {
    json!({"id": wallpaper.id, "name": wallpaper.name, "size": wallpaper.size})
}

pub(crate) async fn overview(
    server: &Server,
    user: i64,
) -> Result<Value, shelfmark_accounts::Error> {
    let accounts = server.users().clone();
    let (profiles, wallpapers, devices) = blocking(move || {
        Ok::<_, shelfmark_accounts::Error>((
            accounts.profiles(user)?,
            accounts.wallpapers(user)?,
            accounts.devices(user)?,
        ))
    })
    .await?;
    Ok(json!({
        "profiles": profiles.iter().map(profile_json).collect::<Vec<_>>(),
        "wallpapers": wallpapers.iter().map(wallpaper_json).collect::<Vec<_>>(),
        "devices": devices.iter().map(|d| json!({
            "id": d.id,
            "profile": d.profile,
            "applied": d.profile_applied,
        })).collect::<Vec<_>>(),
    }))
}

pub async fn list(State(server): State<Server>, Extension(authed): Extension<Authed>) -> Reply {
    let found = overview(&server, authed.user.id).await.map_err(failure)?;
    Ok(Json(found).into_response())
}

pub(crate) async fn store(
    server: &Server,
    user: i64,
    id: Option<i64>,
    name: String,
    settings: Settings,
) -> Result<Value, shelfmark_accounts::Error> {
    let accounts = server.users().clone();
    let profile = blocking(move || {
        let wallpapers = accounts.wallpapers(user)?;
        settings
            .check(&wallpapers)
            .map_err(shelfmark_accounts::Error::Invalid)?;
        let settings = serde_json::to_value(&settings).unwrap_or(Value::Null);
        accounts.save_profile(user, id, &name, &settings, now())
    })
    .await?;
    Ok(profile_json(&profile))
}

#[derive(Deserialize)]
struct Saved {
    name: String,
    settings: Settings,
}

async fn save(server: Server, user: i64, id: Option<i64>, body: Bytes) -> Reply {
    let saved: Saved = parse(&body)?;
    let profile = store(&server, user, id, saved.name, saved.settings)
        .await
        .map_err(|err| match err {
            shelfmark_accounts::Error::Missing => not_found(),
            err => failure(err),
        })?;
    Ok(Json(profile).into_response())
}

pub async fn create(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    body: Bytes,
) -> Reply {
    save(server, authed.user.id, None, body).await
}

pub async fn update(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
    body: Bytes,
) -> Reply {
    save(server, authed.user.id, Some(id), body).await
}

pub(crate) fn done(found: bool) -> Response {
    if found {
        StatusCode::NO_CONTENT.into_response()
    } else {
        not_found()
    }
}

pub async fn remove(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let accounts = server.users().clone();
    let user = authed.user.id;
    let found = blocking(move || accounts.delete_profile(user, id))
        .await
        .map_err(failure)?;
    Ok(done(found))
}

#[derive(Deserialize)]
struct Assigned {
    profile: Option<i64>,
}

pub async fn assign(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(device): Params<i64>,
    body: Bytes,
) -> Reply {
    let assigned: Assigned = parse(&body)?;
    let accounts = server.users().clone();
    let user = authed.user.id;
    let found = blocking(move || accounts.assign_profile(user, device, assigned.profile))
        .await
        .map_err(failure)?;
    Ok(done(found))
}

pub(crate) fn kind(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.len() > 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

#[derive(Deserialize)]
pub struct Named {
    name: String,
}

pub async fn upload(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Query(named): Query<Named>,
    body: Bytes,
) -> Reply {
    let Some(mime) = kind(&body) else {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "A wallpaper is a PNG, JPEG, GIF or WebP picture",
        )
        .into());
    };
    let accounts = server.users().clone();
    let user = authed.user.id;
    let wallpaper = blocking(move || accounts.add_wallpaper(user, &named.name, mime, &body, now()))
        .await
        .map_err(failure)?;
    Ok(Json(wallpaper_json(&wallpaper)).into_response())
}

async fn serve(server: Server, user: i64, id: i64) -> Reply {
    let accounts = server.users().clone();
    let found = blocking(move || accounts.wallpaper(user, id))
        .await
        .map_err(failure)?;
    Ok(match found {
        Some((wallpaper, data)) => (
            [
                (CONTENT_TYPE, wallpaper.mime),
                (
                    CACHE_CONTROL,
                    "private, max-age=31536000, immutable".to_owned(),
                ),
            ],
            data,
        )
            .into_response(),
        None => not_found(),
    })
}

pub async fn picture(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    serve(server, authed.user.id, id).await
}

pub async fn discard(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    let accounts = server.users().clone();
    let user = authed.user.id;
    let found = blocking(move || accounts.delete_wallpaper(user, id, now()))
        .await
        .map_err(failure)?;
    Ok(done(found))
}

pub async fn device_settings(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    RawQuery(query): RawQuery,
) -> Reply {
    let accounts = server.users().clone();
    let (user, device) = (linked.user.id, linked.device);
    let found = blocking(move || {
        let Some(profile) = accounts.device_profile(user, device)? else {
            return Ok(None);
        };
        let applied = accounts
            .devices(user)?
            .into_iter()
            .find(|d| d.id == device)
            .and_then(|d| d.profile_applied);
        Ok::<_, shelfmark_accounts::Error>(Some((profile, accounts.wallpapers(user)?, applied)))
    })
    .await
    .map_err(failure)?;
    let Some((profile, wallpapers, applied)) = found else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let mut settings: Settings = serde_json::from_str(&profile.settings).unwrap_or_default();
    let mut updated = profile.updated;
    let safe = query.is_some_and(|query| query.split('&').any(|pair| pair == "sorts=safe"));
    if !safe
        && let Some(library) = &mut settings.library
        && matches!(
            library.sort,
            Some(Sort::Title | Sort::Authors | Sort::Series)
        )
    {
        library.sort = Some(Sort::Strcoll);
        updated -= 1;
    }
    let pictures: Vec<Value> = settings
        .pictures(&wallpapers)
        .into_iter()
        .map(|w| {
            let suffix = w.mime.rsplit('/').next().unwrap_or("png");
            json!({"id": w.id, "name": format!("{}.{suffix}", w.id), "sha256": w.sha256})
        })
        .collect();
    Ok((
        [(CACHE_CONTROL, "no-store")],
        Json(json!({
            "profile": profile.id,
            "updated": updated,
            "applied": applied,
            "settings": settings,
            "wallpapers": pictures,
        })),
    )
        .into_response())
}

#[derive(Deserialize)]
struct Applied {
    updated: f64,
}

pub async fn device_applied(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    body: Bytes,
) -> Reply {
    let applied: Applied = parse(&body)?;
    let accounts = server.users().clone();
    let (user, device) = (linked.user.id, linked.device);
    blocking(move || accounts.profile_applied(user, device, applied.updated as i64))
        .await
        .map_err(failure)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn device_picture(
    State(server): State<Server>,
    Extension(linked): Extension<DeviceAuthed>,
    Params(id): Params<i64>,
) -> Reply {
    serve(server, linked.user.id, id).await
}
