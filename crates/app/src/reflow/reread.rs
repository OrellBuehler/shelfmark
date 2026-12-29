use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shelfmark_audible::cancellable;
use shelfmark_model::BookId;
use shelfmark_reflow::Closeups;

use super::{claude, vision};
use crate::audible_download::block_on;
use crate::jobs::{End, Job};
use crate::state::AppState;
use crate::{R, e};

pub(super) const TASK: &str = r#"You correct the text of a book page. The page was scanned, and text recognition turned it into blocks of text. At some spots the text may be read wrong, or it was not read at all.

You get a picture of the page, a closer picture of each spot and the blocks as JSON in reading order. Compare the blocks with the pictures and return what has to change so that the blocks say what is printed on the page.

- `changes` replace words in a block. `old` is copied letter by letter from the text of the block and must occur in it only once, so take neighboring words along if you need them. To add missing words, put the words beside them in `old`, and the same words together with the missing ones in `new`. An empty `new` removes the words.
- `added` puts printed text that is in no block into a new block after the block with the number `after`, or at the top of the page if `after` is 0.
- `spot` is the number of the spot that a change belongs to, or null for other words on the page that were read wrong.
- Write what is printed, even if it has a mistake or an unusual spelling. Do not improve the wording or the punctuation. Write a word that is split at the end of a line in one piece.
- Leave out running headers, page numbers and text that is part of a photo, such as a sign.
- A spot needs no change if its text is right or if nothing is printed there.
- If you cannot read something, leave it as it is and do not guess.
- The text of blocks with the type "picture" or "table" is not shown and cannot be changed, but a new block can follow them."#;

#[derive(Deserialize, JsonSchema)]
pub struct Sheet {
    page: usize,
    blocks: Vec<Written>,
    spots: Vec<Unclear>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub(super) struct Written {
    block: usize,
    #[serde(rename = "type")]
    kind: String,
    text: String,
}

#[derive(Deserialize, JsonSchema)]
pub(super) struct Unclear {
    spot: usize,
    rect: [f32; 4],
    text: String,
}

#[derive(Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
pub(super) struct Change {
    spot: Option<usize>,
    block: usize,
    old: String,
    new: String,
}

#[derive(Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
pub(super) struct Added {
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
    pub(super) cost: f64,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Reader {
    Claude,
    Server,
}

#[derive(Serialize, JsonSchema)]
pub struct VisionStatus {
    claude: bool,
    server: Option<vision::Server>,
}

pub fn status(state: &AppState) -> VisionStatus {
    VisionStatus {
        claude: claude::ready(state),
        server: vision::server(state),
    }
}

pub async fn ask(state: &AppState, reader: Reader, id: BookId, sheet: Sheet) -> R<Answer> {
    let answer = match reader {
        Reader::Claude => claude::ask(state, id, &sheet).await,
        Reader::Server => vision::ask(state, id, &sheet).await,
    };
    let page = sheet.page + 1;
    let mut answer = answer.map_err(|err| format!("Page {page}: {err}"))?;
    answer.changes.retain(|change| change.old != change.new);
    Ok(answer)
}

fn ended<T>(cancel: &AtomicBool, work: impl Future<Output = R<T>>) -> End<T> {
    match block_on(cancellable(cancel, work)) {
        Ok(Ok(result)) => End::Done(result),
        Ok(Err(message)) => End::Failed(message),
        Err(shelfmark_audible::Error::Cancelled) => End::Cancelled,
        Err(err) => End::Failed(err.to_string()),
    }
}

pub fn read_again(state: &Arc<AppState>, reader: Reader, id: BookId, sheet: Sheet) -> Job<Answer> {
    let state = state.clone();
    Box::new(move |_, cancel| ended(cancel, ask(&state, reader, id, sheet)))
}

pub fn connect(state: &Arc<AppState>, given: vision::Given) -> Job<()> {
    let state = state.clone();
    Box::new(move |_, cancel| ended(cancel, vision::connect(&state, given)))
}

pub(super) enum Part<'a> {
    Text(String),
    Picture(&'a [u8]),
}

impl Sheet {
    pub(super) async fn draw(&self, state: &AppState, id: BookId, height: u32) -> R<Closeups> {
        let pdf = {
            let open = state.current()?;
            open.library.format_path(id, "PDF").map_err(e)?
        };
        let page = self.page;
        let rects: Vec<[f32; 4]> = self.spots.iter().map(|spot| spot.rect).collect();
        let draw = move || shelfmark_reflow::closeups(&pdf, page, height, &rects);
        let drawn = tokio::task::spawn_blocking(draw).await.map_err(e)?;
        Ok(drawn.map_err(e)?.ok_or("The PDF has no such page")?)
    }

    pub(super) fn parts<'a>(&self, closeups: &'a Closeups) -> R<Vec<Part<'a>>> {
        let mut parts = vec![
            Part::Text("The page:".into()),
            Part::Picture(&closeups.page),
        ];
        for (spot, jpeg) in self.spots.iter().zip(&closeups.spots) {
            let title = match spot.text.as_str() {
                "" => format!("Spot {}, nothing was read here:", spot.spot),
                text => format!("Spot {}, read as {}:", spot.spot, json!(text)),
            };
            parts.extend([Part::Text(title), Part::Picture(jpeg)]);
        }
        let blocks = serde_json::to_string(&self.blocks).map_err(e)?;
        parts.push(Part::Text(format!("The blocks:\n{blocks}")));
        Ok(parts)
    }
}

pub(super) fn schema() -> Value {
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

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(crate) const FOUND: &str = r#"{"changes":[{"spot":1,"block":3,"old":"tumed","new":"turned"}],"added":[{"spot":2,"after":3,"type":"paragraph","text":"It was bright."}]}"#;

    pub(crate) fn sheet() -> Sheet {
        serde_json::from_value(json!({
            "page": 4,
            "blocks": [
                { "block": 1, "type": "heading-1", "text": "The Lamp" },
                { "block": 2, "type": "picture", "text": "" },
                { "block": 3, "type": "paragraph", "text": "He tumed it on." },
            ],
            "spots": [
                { "spot": 1, "rect": [0.1, 0.2, 0.3, 0.4], "text": "tumed" },
                { "spot": 2, "rect": [0.1, 0.6, 0.3, 0.7], "text": "" },
            ],
        }))
        .unwrap()
    }
}
