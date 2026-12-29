use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::{Client, RequestBuilder, StatusCode, Url, redirect};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shelfmark_formats::sources;
use shelfmark_model::BookId;

use super::reread::{Answer, Part, Sheet, TASK, schema};
use crate::audible::write_private;
use crate::net::describe;
use crate::state::AppState;
use crate::{R, e};

const CONNECT: Duration = Duration::from_secs(15);
const LISTING: Duration = Duration::from_secs(20);
const PATIENCE: Duration = Duration::from_secs(20 * 60);
const HEIGHT: u32 = 1280;
const TRIES: usize = 2;
const SHOWN: usize = 300;
const PICTURE: &[u8] = include_bytes!("vision/number.png");
const NUMBER: &str = "5274";
const NO_SERVER: &str = "Add a model in the settings first";
const FORM: &str = r#"Answer only with JSON in this form, where ... stands for the text and 0 for a number:
{"changes":[{"spot":0,"block":0,"old":"...","new":"..."}],"added":[{"spot":0,"after":0,"type":"paragraph","text":"..."}]}
Other types are "heading-1", "heading-2", "heading-3", "bullet", "numbered" and "code". Leave a list empty if nothing belongs in it."#;

#[derive(Clone, Deserialize, Serialize)]
struct Saved {
    url: String,
    model: String,
    key: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    url: String,
    model: String,
    has_key: bool,
}

#[derive(Deserialize, JsonSchema)]
pub struct Given {
    url: String,
    model: String,
    key: Option<String>,
}

#[derive(Deserialize)]
struct Models {
    data: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

fn saved(state: &AppState) -> Option<Saved> {
    let data = std::fs::read(state.vision_file()).ok()?;
    serde_json::from_slice(&data).ok()
}

pub fn server(state: &AppState) -> Option<Server> {
    let Saved { url, model, key } = saved(state)?;
    let has_key = key.is_some();
    Some(Server {
        url,
        model,
        has_key,
    })
}

pub fn remove(state: &AppState) -> R<()> {
    match std::fs::remove_file(state.vision_file()) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(e(err)),
        _ => Ok(()),
    }
}

fn address(url: &str) -> R<String> {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix("/chat/completions").unwrap_or(url);
    let parsed = Url::parse(url).ok();
    let mut parsed = parsed
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or("The address of the server has to start with http:// or https://")?;
    if parsed.path() == "/" {
        parsed.set_path("/v1");
    }
    Ok(parsed.into())
}

fn chosen(state: &AppState, given: Given) -> R<Saved> {
    let url = address(&given.url)?;
    let key = match given.key {
        Some(key) => Some(key.trim().to_string()).filter(|key| !key.is_empty()),
        None => saved(state)
            .filter(|old| old.url == url)
            .and_then(|old| old.key),
    };
    let model = given.model.trim().to_string();
    Ok(Saved { url, model, key })
}

fn client() -> R<Client> {
    let client = sources::client_builder()
        .timeout(PATIENCE)
        .connect_timeout(CONNECT)
        .redirect(redirect::Policy::none());
    client.build().map_err(|err| describe(&err))
}

fn endpoint(server: &Saved, path: &[&str]) -> R<Url> {
    let mut url = Url::parse(&server.url).map_err(e)?;
    if let Ok(mut parts) = url.path_segments_mut() {
        parts.pop_if_empty().extend(path);
    }
    Ok(url)
}

fn said(body: &str) -> Option<String> {
    let body: Value = serde_json::from_str(body).ok()?;
    let places = ["/error/message", "/error", "/message", "/detail"];
    let mut found = places.iter().filter_map(|at| body.pointer(at)?.as_str());
    found.next().map(|text| text.chars().take(SHOWN).collect())
}

async fn answered(
    server: &Saved,
    request: RequestBuilder,
) -> R<Result<Value, (StatusCode, String)>> {
    let request = match &server.key {
        Some(key) => request.bearer_auth(key),
        None => request,
    };
    let host = || {
        let url = Url::parse(&server.url).ok();
        url.map_or(server.url.clone(), |url| url.authority().to_string())
    };
    let failed = |err: reqwest::Error| match err.is_timeout() && !err.is_connect() {
        true => "The model took too long to answer".to_string(),
        false => format!("{} could not be reached. {}", host(), describe(&err)),
    };
    let response = request.send().await.map_err(failed)?;
    let status = response.status();
    let body = response.text().await.map_err(failed)?;
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Err(match server.key {
            Some(_) => format!("{} does not accept this API key", host()),
            None => format!("{} needs an API key", host()),
        });
    }
    let found = serde_json::from_str::<Value>(&body).ok();
    match (said(&body), found) {
        (None, Some(found)) if status.is_success() => Ok(Ok(found)),
        (Some(message), _) => Ok(Err((status, format!("{} answered: {message}", host())))),
        (None, _) if status.is_success() => Err(format!(
            "{} does not offer the OpenAI API at this address",
            host()
        )),
        (None, _) => Ok(Err((status, format!("{} answered with {status}", host())))),
    }
}

async fn complete(client: &Client, server: &Saved, parts: &[Part<'_>], form: Value) -> R<String> {
    let content: Vec<Value> = parts
        .iter()
        .map(|part| match part {
            Part::Text(text) => json!({ "type": "text", "text": text }),
            Part::Picture(picture) => {
                let kind = if picture.starts_with(b"\x89PNG") {
                    "png"
                } else {
                    "jpeg"
                };
                let url = format!("data:image/{kind};base64,{}", STANDARD.encode(picture));
                json!({ "type": "image_url", "image_url": { "url": url } })
            }
        })
        .collect();
    let mut body = json!({
        "model": server.model,
        "messages": [{ "role": "user", "content": content }],
        "temperature": 0,
        "response_format": {
            "type": "json_schema",
            "json_schema": { "name": "answer", "strict": true, "schema": form },
        },
    });
    let url = endpoint(server, &["chat", "completions"])?;
    let mut extras = ["temperature", "response_format"].iter();
    let answer = loop {
        let sent = client.post(url.clone()).json(&body);
        match answered(server, sent).await? {
            Ok(answer) => break answer,
            Err((StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY, message)) => {
                let extra = extras.next().ok_or(message)?;
                body.as_object_mut().map(|body| body.remove(*extra));
            }
            Err((_, message)) => return Err(message),
        }
    };
    let choice = &answer["choices"][0];
    match choice["finish_reason"].as_str() {
        Some("length") => Err(
            "The answer of the model was cut off. Give the model a larger context length.".into(),
        ),
        Some("content_filter") => Err("The model did not want to read it".into()),
        _ => Ok(choice["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string()),
    }
}

fn read(text: &str) -> Option<Answer> {
    let text = text.rsplit("</think>").next()?;
    serde_json::from_str(text.get(text.find('{')?..=text.rfind('}')?)?).ok()
}

pub async fn models(state: &AppState, url: String, key: Option<String>) -> R<Vec<String>> {
    let model = String::new();
    let server = chosen(state, Given { url, model, key })?;
    let listing = client()?
        .get(endpoint(&server, &["models"])?)
        .timeout(LISTING);
    let found = answered(&server, listing)
        .await?
        .map_err(|(_, message)| message)?;
    let models: Models = serde_json::from_value(found).map_err(e)?;
    let mut names: Vec<String> = models.data.into_iter().map(|model| model.id).collect();
    names.sort();
    Ok(names)
}

pub(super) async fn connect(state: &AppState, given: Given) -> R<()> {
    let server = chosen(state, given)?;
    let parts = [
        Part::Picture(PICTURE),
        Part::Text("Which number is in the picture? Answer only with JSON in this form, where 0 stands for the number: {\"number\":0}".into()),
    ];
    let form = json!({
        "type": "object",
        "properties": { "number": { "type": "integer" } },
        "required": ["number"],
        "additionalProperties": false,
    });
    let answer = complete(&client()?, &server, &parts, form).await?;
    let digits: String = answer.chars().filter(char::is_ascii_digit).collect();
    if !digits.contains(NUMBER) {
        return Err(format!(
            "{} could not read a test picture. Choose a model that can see pictures.",
            server.model
        ));
    }
    write_private(
        &state.vision_file(),
        &serde_json::to_vec(&server).map_err(e)?,
    )
}

pub(super) async fn ask(state: &AppState, id: BookId, sheet: &Sheet) -> R<Answer> {
    let server = saved(state).ok_or(NO_SERVER)?;
    let client = client()?;
    let closeups = sheet.draw(state, id, HEIGHT).await?;
    let mut parts = vec![Part::Text(TASK.into())];
    parts.extend(sheet.parts(&closeups)?);
    parts.push(Part::Text(FORM.into()));
    for _ in 0..TRIES {
        if let Some(answer) = read(&complete(&client, &server, &parts, schema()).await?) {
            return Ok(answer);
        }
    }
    Err("The model gave no usable answer".into())
}

#[cfg(test)]
mod tests;
