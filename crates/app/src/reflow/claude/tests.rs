use anthropic::transport::mock::{InstantSleep, MockHttpClient};

use super::*;

fn sheet() -> Sheet {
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

fn reply(stop: &str, text: &str) -> String {
    json!({
        "id": "msg_1",
        "type": "message",
        "role": "assistant",
        "model": MODEL,
        "content": [{ "type": "text", "text": text }],
        "stop_reason": stop,
        "stop_sequence": null,
        "usage": { "input_tokens": 5000, "output_tokens": 1000 },
    })
    .to_string()
}

async fn asked(replies: &[(u16, String)]) -> (R<Answer>, MockHttpClient) {
    let mock = MockHttpClient::new();
    for (status, body) in replies {
        mock.push_json(*status, body.clone());
    }
    let client = Client::builder()
        .api_key("a-key")
        .http_client(mock.clone())
        .async_sleep(InstantSleep::new())
        .build()
        .unwrap();
    let closeups = Closeups {
        page: b"page".to_vec(),
        spots: vec![b"one".to_vec(), b"two".to_vec()],
    };
    (send(&client, &sheet(), &closeups).await, mock)
}

const FOUND: &str = r#"{"changes":[{"spot":1,"block":3,"old":"tumed","new":"turned"}],"added":[{"spot":2,"after":3,"type":"paragraph","text":"It was bright."}]}"#;

#[tokio::test]
async fn claude_gets_the_page_with_its_spots_and_returns_changes() {
    let (answer, mock) = asked(&[(200, reply("end_turn", FOUND))]).await;
    let answer = serde_json::to_value(answer.unwrap()).unwrap();
    assert_eq!(answer["changes"][0]["new"], "turned");
    assert_eq!(answer["added"][0]["type"], "paragraph");
    assert!((answer["cost"].as_f64().unwrap() - 0.04).abs() < 1e-9);

    let sent = mock.last_request();
    assert_eq!(sent.header("authorization"), Some("Bearer a-key"));
    assert_eq!(sent.header("anthropic-beta"), Some(FALLBACKS));
    let body = sent.json();
    assert_eq!(body["fallbacks"], "default");
    let content = body["messages"][0]["content"].as_array().unwrap();
    let kinds: Vec<&str> = content
        .iter()
        .map(|c| c["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        ["text", "image", "text", "image", "text", "image", "text"]
    );
    assert_eq!(content[2]["text"], "Spot 1, read as \"tumed\":");
    assert_eq!(content[4]["text"], "Spot 2, nothing was read here:");
    let blocks = content[6]["text"].as_str().unwrap();
    assert!(blocks.contains(r#"{"block":3,"type":"paragraph","text":"He tumed it on."}"#));
    let fields = &body["output_config"]["format"]["schema"]["properties"];
    let mut needed: Vec<String> =
        serde_json::from_value(fields["added"]["items"]["required"].clone()).unwrap();
    needed.sort();
    assert_eq!(needed, ["after", "spot", "text", "type"]);
}

#[tokio::test]
async fn an_unusable_answer_is_asked_for_once_more() {
    let failed = || (200, reply("schema_enforcement_failed", "{\"cha"));
    let (answer, _) = asked(&[failed(), (200, reply("end_turn", FOUND))]).await;
    assert!((answer.unwrap().cost - 0.08).abs() < 1e-9);
    let (answer, mock) = asked(&[failed(), failed()]).await;
    assert_eq!(answer, Err("Claude gave no usable answer".into()));
    assert_eq!(mock.requests().len(), TRIES);
}

#[tokio::test]
async fn a_refusal_and_a_wrong_key_are_explained() {
    let (answer, _) = asked(&[(200, reply("refusal", ""))]).await;
    assert_eq!(answer, Err("Claude did not want to read it".into()));
    let (answer, _) = asked(&[(200, reply("max_tokens", FOUND))]).await;
    assert_eq!(answer, Err("The answer of Claude was cut off".into()));
    let body = json!({ "type": "error", "error": { "type": "authentication_error", "message": "invalid x-api-key" } });
    let (answer, _) = asked(&[(401, body.to_string())]).await;
    assert_eq!(answer, Err("Anthropic does not accept this API key".into()));
}

#[tokio::test]
async fn without_a_key_nothing_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(AppState::load(&dir.path().join("a"), &dir.path().join("b")));
    assert!(!ready(&state));
    assert_eq!(ask(&state, 1, sheet()).await, Err(NO_KEY.into()));
    write_private(&state.claude_file(), br#"{"key":"a-key"}"#).unwrap();
    assert!(ready(&state));
    set_key(&state, None).await.unwrap();
    set_key(&state, None).await.unwrap();
    assert!(!ready(&state));
}
