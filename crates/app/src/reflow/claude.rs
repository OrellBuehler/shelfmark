use std::sync::Arc;
use std::time::Duration;

use anthropic::types::beta::messages::{
    BetaBase64ImageSourceMediaType, BetaContentBlockParam, BetaEffortLevel, BetaFallbacksParam,
    BetaImageBlockParam, BetaJsonOutputFormat, BetaMessageParam, BetaOutputConfig, BetaStopReason,
    MessageCreateParams,
};
use anthropic::{ApiErrorKind, CallError, Client};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shelfmark_model::BookId;
use shelfmark_reflow::Closeups;

use crate::audible::write_private;
use crate::state::AppState;
use crate::{R, e};

const MODEL: &str = "claude-opus-5-6";
const FALLBACKS: &str = "server-side-fallback-2026-07-01";
const ANSWER: i64 = 16_000;
const TRIES: usize = 2;
const PATIENCE: Duration = Duration::from_secs(5 * 60);
const INPUT_PRICE: f64 = 4.0 / 1e6;
const OUTPUT_PRICE: f64 = 20.0 / 1e6;
const NO_KEY: &str = "Add an API key for Claude in the settings first";
const TASK: &str = r#"You correct the text of a book page. The page was scanned, and text recognition turned it into blocks of text. At some spots the text may be read wrong, or it was not read at all.

You get a picture of the page, a closer picture of each spot and the blocks as JSON in reading order. Compare the blocks with the pictures and return what has to change so that the blocks say what is printed on the page.

- `changes` replace words in a block. `old` is copied letter by letter from the text of the block and must occur in it only once, so take neighboring words along if you need them. To add missing words, put the words beside them in `old`, and the same words together with the missing ones in `new`. An empty `new` removes the words.
- `added` puts printed text that is in no block into a new block after the block with the number `after`, or at the top of the page if `after` is 0.
- `spot` is the number of the spot that a change belongs to, or null for other words on the page that were read wrong.
- Write what is printed, even if it has a mistake or an unusual spelling. Do not improve the wording or the punctuation. Write a word that is split at the end of a line in one piece.
- Leave out running headers, page numbers and text that is part of a photo, such as a sign.
- A spot needs no change if its text is right or if nothing is printed there.
- If you cannot read something, leave it as it is and do not guess.
- The text of blocks with the type "picture" or "table" is not shown and cannot be changed, but a new block can follow them."#;

#[derive(Deserialize, Serialize)]
struct Saved {
    key: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct Sheet {
    page: usize,
    blocks: Vec<Written>,
    spots: Vec<Unclear>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
struct Written {
    block: usize,
    #[serde(rename = "type")]
    kind: String,
    text: String,
}

#[derive(Deserialize, JsonSchema)]
struct Unclear {
    spot: usize,
    rect: [f32; 4],
    text: String,
}

#[derive(Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
struct Change {
    spot: Option<usize>,
    block: usize,
    old: String,
    new: String,
}

#[derive(Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
struct Added {
    spot: Option<usize>,
    after: usize,
    #[serde(rename = "type")]
    kind: String,
    text: String,
}

#[derive(Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
pub struct Answer {
    changes: Vec<Change>,
    added: Vec<Added>,
    #[serde(default)]
    cost: f64,
}

fn saved(state: &AppState) -> Option<String> {
    let data = std::fs::read(state.claude_file()).ok()?;
    Some(serde_json::from_slice::<Saved>(&data).ok()?.key)
}

fn client(key: &str) -> R<Client> {
    let client = Client::builder().api_key(key).timeout(PATIENCE);
    client.build().map_err(e)
}

fn explained(err: CallError) -> String {
    match &err {
        CallError::Api(api) => match api.kind() {
            ApiErrorKind::Authentication => "Anthropic does not accept this API key".into(),
            ApiErrorKind::RateLimit => {
                "Your Anthropic account has reached its limit. Try again later.".into()
            }
            _ => format!("Anthropic returned an error. {err}"),
        },
        CallError::Timeout(_) => "Claude took too long to answer".into(),
        CallError::Connection(_) => "Anthropic could not be reached".into(),
        _ => err.to_string(),
    }
}

pub fn ready(state: &AppState) -> bool {
    saved(state).is_some()
}

pub async fn set_key(state: &AppState, key: Option<String>) -> R<()> {
    let file = state.claude_file();
    let Some(key) = key else {
        return match std::fs::remove_file(file) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(e(err)),
            _ => Ok(()),
        };
    };
    let key = key.trim().to_string();
    let found = client(&key)?.models().retrieve(MODEL).await;
    found.map_err(explained)?;
    let saved = serde_json::to_vec(&Saved { key }).map_err(e)?;
    write_private(&file, &saved)
}

fn schema() -> Value {
    let spot = json!({ "type": ["integer", "null"] });
    let kinds = [
        "paragraph",
        "heading-1",
        "heading-2",
        "heading-3",
        "bullet",
        "numbered",
        "code",
    ];
    let list = |fields: Value| {
        let names: Vec<&String> = fields
            .as_object()
            .into_iter()
            .flat_map(|f| f.keys())
            .collect();
        let item = json!({
            "type": "object",
            "properties": fields,
            "required": names,
            "additionalProperties": false,
        });
        json!({ "type": "array", "items": item })
    };
    json!({
        "type": "object",
        "properties": {
            "changes": list(json!({
                "spot": spot,
                "block": { "type": "integer" },
                "old": { "type": "string" },
                "new": { "type": "string" },
            })),
            "added": list(json!({
                "spot": spot,
                "after": { "type": "integer" },
                "type": { "type": "string", "enum": kinds },
                "text": { "type": "string" },
            })),
        },
        "required": ["changes", "added"],
        "additionalProperties": false,
    })
}

fn request(sheet: &Sheet, closeups: &Closeups) -> R<MessageCreateParams> {
    let image = |jpeg: &[u8]| -> BetaContentBlockParam {
        BetaImageBlockParam::from_bytes(jpeg, BetaBase64ImageSourceMediaType::Jpeg).into()
    };
    let mut content = vec![
        BetaContentBlockParam::text("The page:"),
        image(&closeups.page),
    ];
    for (spot, jpeg) in sheet.spots.iter().zip(&closeups.spots) {
        let title = match spot.text.as_str() {
            "" => format!("Spot {}, nothing was read here:", spot.spot),
            text => format!("Spot {}, read as {}:", spot.spot, json!(text)),
        };
        content.extend([BetaContentBlockParam::text(title), image(jpeg)]);
    }
    let blocks = serde_json::to_string(&sheet.blocks).map_err(e)?;
    content.push(BetaContentBlockParam::text(format!(
        "The blocks:\n{blocks}"
    )));
    let output = BetaOutputConfig::new()
        .effort(BetaEffortLevel::Medium)
        .format(BetaJsonOutputFormat::new(schema()));
    Ok(
        MessageCreateParams::new(MODEL, [BetaMessageParam::user(content)], ANSWER)
            .system(TASK)
            .output_config(output)
            .add_beta(FALLBACKS)
            .fallbacks(BetaFallbacksParam::Default),
    )
}

async fn send(client: &Client, sheet: &Sheet, closeups: &Closeups) -> R<Answer> {
    let request = request(sheet, closeups)?;
    let mut cost = 0.0;
    for _ in 0..TRIES {
        let sent = client.beta().messages().create(&request).await;
        let message = sent.map_err(explained)?;
        cost += message.usage.input_tokens as f64 * INPUT_PRICE
            + message.usage.output_tokens as f64 * OUTPUT_PRICE;
        match message.stop_reason {
            Some(BetaStopReason::EndTurn) => {
                let answer: Answer = serde_json::from_str(&message.text()).map_err(e)?;
                return Ok(Answer { cost, ..answer });
            }
            Some(BetaStopReason::SchemaEnforcementFailed) => {}
            Some(BetaStopReason::Refusal) => return Err("Claude did not want to read it".into()),
            _ => return Err("The answer of Claude was cut off".into()),
        }
    }
    Err("Claude gave no usable answer".into())
}

pub async fn ask(state: &Arc<AppState>, id: BookId, sheet: Sheet) -> R<Answer> {
    let client = client(&saved(state).ok_or(NO_KEY)?)?;
    let pdf = {
        let open = state.current()?;
        open.library.format_path(id, "PDF").map_err(e)?
    };
    let page = sheet.page;
    let rects: Vec<[f32; 4]> = sheet.spots.iter().map(|spot| spot.rect).collect();
    let draw = move || shelfmark_reflow::closeups(&pdf, page, &rects);
    let drawn = tokio::task::spawn_blocking(draw).await.map_err(e)?;
    let closeups = drawn.map_err(e)?.ok_or("The PDF has no such page")?;
    let answer = send(&client, &sheet, &closeups).await;
    answer.map_err(|err| format!("Page {}: {err}", page + 1))
}

#[cfg(test)]
mod tests;
