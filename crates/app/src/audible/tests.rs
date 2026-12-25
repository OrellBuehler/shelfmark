use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;

const EXPIRED: &str = "The sign-in expired. Start again.";

fn state() -> (TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::load(&dir.path().join("config"), &dir.path().join("cache"));
    state.open(&dir.path().join("library"), true).unwrap();
    (dir, state)
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn finish(state: &AppState, user: i64, id: &str, redirect: &str, base: &str) -> R<AudibleStatus> {
    runtime().block_on(finish_login(state, user, id, redirect, Some(base)))
}

fn landing_with(start: &LoginStart, code: &str) -> String {
    format!(
        "{}?openid.mode=id_res&openid.oa2.authorization_code={code}",
        start.landing
    )
}

fn answer(user: &str, name: &str) -> Value {
    json!({"response": {"success": {
        "tokens": {
            "bearer": {"access_token": "Atna|TEST", "refresh_token": "Atnr|TEST", "expires_in": "3600"},
            "mac_dms": {"adp_token": "{enc:TEST}", "device_private_key": "-----BEGIN RSA PRIVATE KEY-----\nTEST\n-----END RSA PRIVATE KEY-----\n"},
            "store_authentication_cookie": {"cookie": "TEST"}
        },
        "extensions": {
            "device_info": {"device_name": "Audible", "device_serial_number": "0123456789abcdef0123", "device_type": "A10KISP2GWF0E4"},
            "customer_info": {"user_id": user, "name": name}
        }
    }}})
}

struct Amazon {
    base: String,
    bodies: Arc<Mutex<Vec<Value>>>,
}

fn amazon(status: &'static str, body: Value) -> Amazon {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let seen = bodies.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut data = Vec::new();
            let mut buf = [0u8; 4096];
            let (head, length) = loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break (data.len(), 0);
                }
                data.extend_from_slice(&buf[..n]);
                if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                    let text = String::from_utf8_lossy(&data[..at]).to_lowercase();
                    let length = text
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0usize);
                    break (at + 4, length);
                }
            };
            while data.len() < head + length {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                data.extend_from_slice(&buf[..n]);
            }
            if let Ok(parsed) = serde_json::from_slice(&data[head..]) {
                seen.lock().unwrap().push(parsed);
            }
            let text = body.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{text}",
                text.len()
            );
        }
    });
    Amazon { base, bodies }
}

fn names(status: &AudibleStatus) -> Vec<String> {
    status.accounts.iter().map(|a| a.name.clone()).collect()
}

fn file_accounts(path: &Path) -> Vec<Value> {
    let root: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    root["Accounts"].as_array().unwrap().clone()
}

#[test]
fn a_login_starts_with_the_address_to_open_and_the_page_to_watch_for() {
    let (_dir, state) = state();
    let start = audible_login_start(&state, 0, "germany".into()).unwrap();
    assert_eq!(start.id.len(), 32);
    assert!(start.url.starts_with("https://www.amazon.de/ap/signin?"));
    assert_eq!(start.landing, "https://www.audible.de/ap/maplanding");
    for bad in ["", "mars", "pre-amazon - us", "de"] {
        assert!(audible_login_start(&state, 0, bad.into()).is_err(), "{bad}");
    }
    let other = audible_login_start(&state, 0, "germany".into()).unwrap();
    assert_ne!(start.id, other.id);
}

#[test]
fn only_three_logins_stay_open_per_user_and_the_oldest_goes_first() {
    let (_dir, state) = state();
    let base = amazon("200 OK", answer("A1", "Ann")).base;
    let theirs = audible_login_start(&state, 2, "us".into()).unwrap();
    let ids: Vec<String> = (0..4)
        .map(|_| audible_login_start(&state, 1, "us".into()).unwrap().id)
        .collect();
    assert_eq!(
        lock(&state.logins).values().filter(|l| l.user == 1).count(),
        3
    );
    let first = finish(&state, 1, &ids[0], "x", &base).unwrap_err();
    assert_eq!(first, EXPIRED);
    assert!(lock(&state.logins).contains_key(&ids[1]));
    assert!(lock(&state.logins).contains_key(&theirs.id));
}

#[test]
fn a_login_expires_and_unknown_ids_are_refused() {
    let (_dir, state) = state();
    let base = amazon("200 OK", answer("A1", "Ann")).base;
    let start = audible_login_start(&state, 0, "us".into()).unwrap();
    let redirect = landing_with(&start, "CODE");
    lock(&state.logins).get_mut(&start.id).unwrap().started = Instant::now()
        .checked_sub(LOGIN_LIFETIME + Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        finish(&state, 0, &start.id, &redirect, &base).unwrap_err(),
        EXPIRED
    );
    assert!(lock(&state.logins).is_empty());
    assert_eq!(
        finish(&state, 0, "nope", &redirect, &base).unwrap_err(),
        EXPIRED
    );
    assert_eq!(
        finish(&state, 0, "", &redirect, &base).unwrap_err(),
        EXPIRED
    );
}

#[test]
fn cancelling_removes_only_your_own_login() {
    let (_dir, state) = state();
    let mine = audible_login_start(&state, 1, "us".into()).unwrap();
    audible_login_cancel(&state, 2, mine.id.clone());
    assert!(lock(&state.logins).contains_key(&mine.id));
    audible_login_cancel(&state, 1, "unknown".into());
    audible_login_cancel(&state, 1, mine.id.clone());
    assert!(lock(&state.logins).is_empty());
    audible_login_cancel(&state, 1, mine.id);
}

#[test]
fn nobody_can_finish_someone_elses_login() {
    let (_dir, state) = state();
    let amazon = amazon("200 OK", answer("A1", "Ann"));
    let start = audible_login_start(&state, 1, "us".into()).unwrap();
    let redirect = landing_with(&start, "CODE");
    assert_eq!(
        finish(&state, 2, &start.id, &redirect, &amazon.base).unwrap_err(),
        EXPIRED
    );
    assert!(amazon.bodies.lock().unwrap().is_empty());
    assert!(lock(&state.logins).contains_key(&start.id));
    assert!(!state.audible_file(2).exists());
}

#[test]
fn a_wrong_paste_can_be_corrected_without_starting_again() {
    let (_dir, state) = state();
    let amazon = amazon("200 OK", answer("A1", "Ann"));
    let start = audible_login_start(&state, 0, "us".into()).unwrap();
    for paste in [
        "",
        "hello",
        "https://www.audible.com/ap/maplanding",
        "https://evil.example/ap/maplanding?openid.oa2.authorization_code=X",
    ] {
        assert!(
            finish(&state, 0, &start.id, paste, &amazon.base).is_err(),
            "{paste}"
        );
    }
    assert!(amazon.bodies.lock().unwrap().is_empty());
    assert!(!state.audible_file(0).exists());
    let status = finish(
        &state,
        0,
        &start.id,
        &format!("  {}\n", landing_with(&start, "CODE")),
        &amazon.base,
    )
    .unwrap();
    assert_eq!(names(&status), ["Ann"]);
}

#[test]
fn signing_in_saves_the_account_in_the_users_own_file() {
    let (_dir, state) = state();
    let amazon = amazon("200 OK", answer("A1", "Ann"));
    let start = audible_login_start(&state, 1, "us".into()).unwrap();
    let status = finish(
        &state,
        1,
        &start.id,
        &landing_with(&start, "CODE"),
        &amazon.base,
    )
    .unwrap();

    let own = state.audible_file(1);
    assert_eq!(names(&status), ["Ann"]);
    assert!(status.imported);
    assert_eq!(status.source.as_deref(), Some(own.to_str().unwrap()));
    assert_eq!(status.accounts[0].problem, None);
    assert_eq!(status.accounts[0].locale, "us");
    assert_eq!(file_accounts(&own).len(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&own).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert!(!own.with_extension("json.tmp").exists());
    assert!(!state.audible_file(0).exists());
    let sent = amazon.bodies.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["auth_data"]["authorization_code"], "CODE");
    drop(sent);

    assert_eq!(
        finish(
            &state,
            1,
            &start.id,
            &landing_with(&start, "CODE"),
            &amazon.base
        )
        .unwrap_err(),
        EXPIRED
    );
    let again = audible_status(&state, 2).unwrap();
    assert!(again.accounts.is_empty() && again.source.is_none());
}

#[test]
fn a_second_sign_in_adds_to_the_file_and_the_same_account_is_replaced() {
    let (_dir, state) = state();
    let sign_in = |locale: &str, user: &str, name: &str| {
        let amazon = amazon("200 OK", answer(user, name));
        let start = audible_login_start(&state, 0, locale.into()).unwrap();
        finish(
            &state,
            0,
            &start.id,
            &landing_with(&start, "C"),
            &amazon.base,
        )
        .unwrap()
    };
    assert_eq!(names(&sign_in("us", "A1", "Ann")), ["Ann"]);
    assert_eq!(names(&sign_in("us", "A2", "Bob")), ["Ann", "Bob"]);
    assert_eq!(
        names(&sign_in("germany", "A1", "Ann DE")),
        ["Ann", "Bob", "Ann DE"]
    );
    assert_eq!(
        names(&sign_in("us", "A1", "Ann again")),
        ["Ann again", "Bob", "Ann DE"]
    );
    assert_eq!(file_accounts(&state.audible_file(0)).len(), 3);
}

#[test]
fn signing_in_leaves_libations_own_file_alone_and_carries_its_accounts_over() {
    let (dir, state) = state();
    let libation = dir.path().join("Libation").join("AccountsSettings.json");
    std::fs::create_dir_all(libation.parent().unwrap()).unwrap();
    let original = json!({"Accounts": [{
        "AccountId": "old@example.com", "AccountName": "Old", "DecryptKey": "", "LibraryScan": true,
        "IdentityTokens": {"LocaleName": "us", "AdpToken": {"Value": "{enc:x}"}, "PrivateKey": {"Value": "PEM"},
            "DeviceType": "A10KISP2GWF0E4", "DeviceSerialNumber": "0123456789ABCDEF0123", "AmazonAccountId": "A1OLD"}
    }]})
    .to_string();
    std::fs::write(&libation, &original).unwrap();
    let open = state.current().unwrap();
    open.audio
        .set_setting(&setting(SOURCE, 0), Some(libation.to_str().unwrap()))
        .unwrap();

    let amazon = amazon("200 OK", answer("A9", "New"));
    let start = audible_login_start(&state, 0, "us".into()).unwrap();
    let status = finish(
        &state,
        0,
        &start.id,
        &landing_with(&start, "C"),
        &amazon.base,
    )
    .unwrap();

    let own = state.audible_file(0);
    assert_eq!(std::fs::read_to_string(&libation).unwrap(), original);
    assert_eq!(names(&status), ["Old", "New"]);
    assert_eq!(status.source.as_deref(), Some(own.to_str().unwrap()));
    assert!(status.imported);
    assert_eq!(file_accounts(&own).len(), 2);
    assert_eq!(
        open.audio.setting(&setting(SOURCE, 0)).unwrap().as_deref(),
        own.to_str()
    );
}

#[test]
fn an_unreadable_accounts_file_is_not_overwritten() {
    let (_dir, state) = state();
    let own = state.audible_file(0);
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::write(&own, "{ broken").unwrap();
    let amazon = amazon("200 OK", answer("A1", "Ann"));
    let start = audible_login_start(&state, 0, "us".into()).unwrap();
    let error = finish(
        &state,
        0,
        &start.id,
        &landing_with(&start, "C"),
        &amazon.base,
    )
    .unwrap_err();
    assert!(
        error.starts_with("Amazon registered Shelfmark, but saving the sign-in failed"),
        "{error}"
    );
    assert_eq!(std::fs::read_to_string(&own).unwrap(), "{ broken");
}

#[test]
fn a_refusal_ends_the_login_but_an_unreachable_amazon_does_not() {
    let (_dir, state) = state();
    let refusing = amazon(
        "400 Bad Request",
        json!({"response": {"error": {"message": "Authorization code is invalid"}}}),
    );
    let start = audible_login_start(&state, 0, "us".into()).unwrap();
    let redirect = landing_with(&start, "C");
    assert_eq!(
        finish(&state, 0, &start.id, &redirect, &refusing.base).unwrap_err(),
        "Amazon refused the sign-in: Authorization code is invalid"
    );
    assert_eq!(
        finish(&state, 0, &start.id, &redirect, &refusing.base).unwrap_err(),
        EXPIRED
    );
    assert!(!state.audible_file(0).exists());

    let hangup = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", hangup.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in hangup.incoming() {
            drop(stream);
        }
    });
    let start = audible_login_start(&state, 0, "us".into()).unwrap();
    let redirect = landing_with(&start, "C");
    assert!(
        finish(&state, 0, &start.id, &redirect, &base)
            .unwrap_err()
            .contains("Could not reach Amazon")
    );
    assert!(lock(&state.logins).contains_key(&start.id));
    let working = amazon("200 OK", answer("A1", "Ann"));
    assert_eq!(
        names(&finish(&state, 0, &start.id, &redirect, &working.base).unwrap()),
        ["Ann"]
    );
}

#[test]
fn forgetting_a_user_drops_their_open_logins() {
    let (_dir, state) = state();
    audible_login_start(&state, 1, "us".into()).unwrap();
    let kept = audible_login_start(&state, 2, "us".into()).unwrap();
    state.forget_user(1).unwrap();
    let logins = lock(&state.logins);
    assert_eq!(logins.len(), 1);
    assert!(logins.contains_key(&kept.id));
}

#[test]
fn removing_an_account_leaves_libations_file_alone_and_drops_only_its_titles() {
    let (dir, state) = state();
    let libation = dir.path().join("Libation").join("AccountsSettings.json");
    std::fs::create_dir_all(libation.parent().unwrap()).unwrap();
    let entry = |id: &str, name: &str| {
        json!({"AccountId": id, "AccountName": name,
            "IdentityTokens": {"LocaleName": "germany", "AdpToken": {"Value": "t"}, "PrivateKey": {"Value": "k"}}})
    };
    let original =
        json!({"Accounts": [entry("a@example.com", "Ann"), entry("b@example.com", "Bob")]})
            .to_string();
    std::fs::write(&libation, &original).unwrap();
    let open = state.current().unwrap();
    open.audio
        .set_setting(&setting(SOURCE, 1), Some(libation.to_str().unwrap()))
        .unwrap();
    let before = audible_status(&state, 1).unwrap();
    assert_eq!(names(&before), ["Ann", "Bob"]);
    let (ann, bob) = (
        before.accounts[0].key.clone(),
        before.accounts[1].key.clone(),
    );
    let book = |asin: &str| shelfmark_audio::RemoteBook {
        asin: asin.into(),
        title: asin.into(),
        ..Default::default()
    };
    open.audio
        .sync_remote(1, &ann, &[book("B000000001")])
        .unwrap();
    open.audio
        .sync_remote(1, &bob, &[book("B000000002")])
        .unwrap();
    open.audio
        .sync_remote(2, &ann, &[book("B000000003")])
        .unwrap();

    assert_eq!(
        audible_remove_account(&state, 2, ann.clone()).unwrap_err(),
        "Audible is not connected"
    );
    assert_eq!(
        audible_remove_account(&state, 1, "nope".into()).unwrap_err(),
        "This Audible account is not saved."
    );
    let status = audible_remove_account(&state, 1, ann.clone()).unwrap();

    let own = state.audible_file(1);
    assert_eq!(std::fs::read_to_string(&libation).unwrap(), original);
    assert_eq!(names(&status), ["Bob"]);
    assert_eq!(status.titles, 1);
    assert!(status.imported);
    assert_eq!(file_accounts(&own).len(), 1);
    assert_eq!(
        open.audio.remote_count(2).unwrap(),
        1,
        "another user keeps their titles"
    );
    assert_eq!(
        open.audio.remote_accounts(1, "B000000001").unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(open.audio.remote_accounts(1, "B000000002").unwrap(), [bob]);
}
