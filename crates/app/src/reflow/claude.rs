use std::time::Duration;

use anthropic::types::beta::messages::{
    BetaBase64ImageSourceMediaType, BetaContentBlockParam, BetaEffortLevel, BetaFallbacksParam,
    BetaImageBlockParam, BetaJsonOutputFormat, BetaMessageParam, BetaOutputConfig, BetaStopReason,
    MessageCreateParams,
};
use anthropic::{ApiErrorKind, CallError, Client};
use serde::{Deserialize, Serialize};
use shelfmark_model::BookId;
use shelfmark_reflow::Closeups;

use super::reread::{Answer, Part, Sheet, TASK, schema};
use crate::audible::write_private;
use crate::state::AppState;
use crate::{R, e};

const MODEL: &str = "claude-opus-5-6";
const FALLBACKS: &str = "server-side-fallback-2026-07-01";
const HEIGHT: u32 = 1600;
const ANSWER: i64 = 16_000;
const TRIES: usize = 2;
const PATIENCE: Duration = Duration::from_secs(5 * 60);
const INPUT_PRICE: f64 = 4.0 / 1e6;
const OUTPUT_PRICE: f64 = 20.0 / 1e6;
const NO_KEY: &str = "Add an API key for Claude in the settings first";

#[derive(Deserialize, Serialize)]
struct Saved {
    key: String,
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

fn request(sheet: &Sheet, closeups: &Closeups) -> R<MessageCreateParams> {
    let content: Vec<BetaContentBlockParam> = sheet
        .parts(closeups)?
        .into_iter()
        .map(|part| match part {
            Part::Text(text) => BetaContentBlockParam::text(text),
            Part::Picture(jpeg) => {
                BetaImageBlockParam::from_bytes(jpeg, BetaBase64ImageSourceMediaType::Jpeg).into()
            }
        })
        .collect();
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
                let mut answer: Answer = serde_json::from_str(&message.text()).map_err(e)?;
                answer.cost = cost;
                return Ok(answer);
            }
            Some(BetaStopReason::SchemaEnforcementFailed) => {}
            Some(BetaStopReason::Refusal) => return Err("Claude did not want to read it".into()),
            _ => return Err("The answer of Claude was cut off".into()),
        }
    }
    Err("Claude gave no usable answer".into())
}

pub async fn ask(state: &AppState, id: BookId, sheet: &Sheet) -> R<Answer> {
    let client = client(&saved(state).ok_or(NO_KEY)?)?;
    let closeups = sheet.draw(state, id, HEIGHT).await?;
    send(&client, sheet, &closeups).await
}

#[cfg(test)]
mod tests;
