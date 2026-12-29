use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use super::*;
use crate::reflow::reread::tests::{FOUND, sheet};

struct Asked {
    line: String,
    key: Option<String>,
    body: Value,
}

fn listen(answers: Vec<(u16, String)>) -> (String, Receiver<Asked>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (tell, asked) = channel();
    thread::spawn(move || {
        for (status, answer) in answers {
            let mut reader = BufReader::new(listener.accept().unwrap().0);
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                lines.push(line.trim().to_string());
            }
            let header = |name: &str| {
                let mut found = lines.iter().filter_map(|line| line.split_once(": "));
                found
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.to_string())
            };
            let size = header("content-length").map_or(0, |size| size.parse().unwrap());
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            let asked = Asked {
                line: lines[0].clone(),
                key: header("authorization"),
                body: serde_json::from_slice(&body).unwrap_or_default(),
            };
            let size = answer.len();
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {size}\r\nlocation: /v2\r\nconnection: close\r\n\r\n"
            );
            let _ = tell.send(asked);
            reader
                .get_mut()
                .write_all((head + &answer).as_bytes())
                .unwrap();
        }
    });
    (url, asked)
}

fn reply(text: &str) -> (u16, String) {
    let message = json!({ "role": "assistant", "content": text });
    let choice = json!({ "index": 0, "message": message, "finish_reason": "stop" });
    (200, json!({ "choices": [choice] }).to_string())
}

fn refused(status: u16, message: &str) -> (u16, String) {
    let error = json!({ "message": message });
    (status, json!({ "error": error }).to_string())
}

fn given(url: &str, key: Option<&str>) -> Given {
    Given {
        url: url.into(),
        model: " seeing:8b ".into(),
        key: key.map(str::to_string),
    }
}

fn state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::load(&dir.path().join("a"), &dir.path().join("b"));
    (dir, state)
}

#[test]
fn addresses_get_the_usual_path() {
    for (url, expected) in [
        (" http://localhost:11434 ", "http://localhost:11434/v1"),
        ("http://localhost:1234/v1/", "http://localhost:1234/v1"),
        (
            "https://a.example/api/v1/chat/completions",
            "https://a.example/api/v1",
        ),
        (
            "https://a.example/openai/v1?api-version=2",
            "https://a.example/openai/v1?api-version=2",
        ),
    ] {
        assert_eq!(address(url).unwrap(), expected);
    }
    for url in ["", "localhost:11434", "ftp://a.example"] {
        assert!(address(url).is_err(), "{url}");
    }
    let url = address("https://a.example/v1?x=2").unwrap();
    let server = Saved {
        url,
        model: String::new(),
        key: None,
    };
    let models = endpoint(&server, &["models"]).unwrap();
    assert_eq!(models.as_str(), "https://a.example/v1/models?x=2");
}

#[tokio::test]
async fn a_model_is_saved_once_it_reads_the_test_picture() {
    let (_dir, state) = state();
    let (url, asked) = listen(vec![reply("{\"number\": 12}"), reply("5,274")]);
    let blind = connect(&state, given(&url, None)).await.unwrap_err();
    assert!(
        blind.contains("seeing:8b could not read a test picture"),
        "{blind}"
    );
    assert!(server(&state).is_none());
    let first = asked.recv().unwrap();
    assert_eq!(first.line, "POST /v1/chat/completions HTTP/1.1");
    assert_eq!(first.key, None);
    assert_eq!(first.body["model"], "seeing:8b");
    let picture = &first.body["messages"][0]["content"][0]["image_url"]["url"];
    assert!(
        picture
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );

    connect(&state, given(&url, Some(" a-key "))).await.unwrap();
    assert_eq!(asked.recv().unwrap().key.as_deref(), Some("Bearer a-key"));
    let shown = serde_json::to_value(server(&state)).unwrap();
    assert_eq!(
        shown,
        json!({ "url": format!("{url}/v1"), "model": "seeing:8b", "hasKey": true })
    );
    let key = |url: &str, key| chosen(&state, given(url, key)).unwrap().key;
    assert_eq!(key(&url, None).as_deref(), Some("a-key"));
    assert_eq!(key(&url, Some("")), None);
    assert_eq!(key("http://other.example", None), None);
    remove(&state).unwrap();
    remove(&state).unwrap();
    assert!(server(&state).is_none());
}

#[tokio::test]
async fn servers_list_their_models() {
    let (_dir, state) = state();
    let list = json!({ "data": [{ "id": "b" }, { "id": "a", "owned_by": "x" }] });
    let (url, asked) = listen(vec![
        (200, list.to_string()),
        (401, String::new()),
        (200, "<html>".into()),
        (302, String::new()),
    ]);
    assert_eq!(models(&state, url.clone(), None).await.unwrap(), ["a", "b"]);
    assert_eq!(asked.recv().unwrap().line, "GET /v1/models HTTP/1.1");
    let mut errors = Vec::new();
    for _ in 0..3 {
        errors.push(models(&state, url.clone(), None).await.unwrap_err());
    }
    assert!(errors[0].ends_with("needs an API key"), "{errors:?}");
    assert!(
        errors[1].contains("does not offer the OpenAI API"),
        "{errors:?}"
    );
    assert!(errors[2].contains("302"), "{errors:?}");
}

async fn completed(answers: Vec<(u16, String)>) -> (R<String>, Vec<Asked>) {
    let (url, asked) = listen(answers);
    let server = chosen(&state().1, given(&url, None)).unwrap();
    let parts = [Part::Text("Read".into())];
    let answer = complete(&client().unwrap(), &server, &parts, schema()).await;
    (answer, asked.try_iter().collect())
}

#[tokio::test]
async fn options_a_server_does_not_know_are_left_out() {
    let (answer, asked) = completed(vec![
        refused(400, "no temperature"),
        refused(422, "no format"),
        reply("yes"),
    ])
    .await;
    assert_eq!(answer.unwrap(), "yes");
    let sent: Vec<_> = asked
        .iter()
        .map(|asked| {
            (
                asked.body.get("temperature").is_some(),
                asked.body.get("response_format").is_some(),
            )
        })
        .collect();
    assert_eq!(sent, [(true, true), (false, true), (false, false)]);

    let (answer, _) = completed(vec![
        refused(400, "no pictures"),
        refused(400, "no pictures"),
        refused(400, "no pictures"),
    ])
    .await;
    assert!(answer.unwrap_err().ends_with("answered: no pictures"));
    let (answer, _) = completed(vec![(404, json!({ "error": "no such model" }).to_string())]).await;
    assert!(answer.unwrap_err().ends_with("answered: no such model"));
    let cut = json!({ "choices": [{ "message": { "content": "{" }, "finish_reason": "length" }] });
    let (answer, _) = completed(vec![(200, cut.to_string())]).await;
    assert!(answer.unwrap_err().contains("cut off"));
}

#[test]
fn answers_are_found_in_the_words_around_them() {
    let plain = read(FOUND).unwrap();
    for text in [
        format!("<think>{{maybe}}</think>\n{FOUND}"),
        format!("Here it is:\n```json\n{FOUND}\n```"),
    ] {
        assert_eq!(read(&text).unwrap(), plain);
    }
    for text in ["", "} {", "{}", "Nothing to change"] {
        assert_eq!(read(text), None, "{text}");
    }
}

#[tokio::test]
async fn without_a_server_nothing_is_sent() {
    assert_eq!(ask(&state().1, 1, &sheet()).await, Err(NO_SERVER.into()));
}
