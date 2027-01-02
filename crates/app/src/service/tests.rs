use std::collections::BTreeSet;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{Args, Service, unknown};
use crate::audible_download::NO_FOLDER;
use crate::{Caller, Hosted, PrefsStore, Role};

#[allow(dead_code)]
#[path = "../../../audio/tests/common/audio_gen.rs"]
mod audio_gen;

const DESKTOP: &[&str] = &[
    "show_in_folder",
    "open_externally",
    "audio_issue_reveal",
    "audio_show_in_folder",
    "audio_open",
    "audible_sign_in_window",
    "is_portable",
    "restart",
];

const HOSTED: &[&str] = &["browse_dirs"];

fn service() -> (TempDir, Service) {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::new(&dir.path().join("config"), &dir.path().join("cache"));
    (dir, service)
}

fn hosted() -> (TempDir, Service) {
    hosted_with(None)
}

fn hosted_with(prefs: Option<Arc<dyn PrefsStore>>) -> (TempDir, Service) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("media").join("audiobooks")).unwrap();
    let service = Service::hosted(
        &dir.path().join("config"),
        &dir.path().join("cache"),
        Hosted {
            library: dir.path().join("library"),
            media_roots: vec![dir.path().join("media")],
            uploads: dir.path().join("uploads"),
        },
        prefs,
    )
    .unwrap();
    (dir, service)
}

fn call_as(caller: &Caller, service: &Service, op: &str, args: Value) -> Result<Value, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime
        .block_on(service.call(caller, op, args))
        .map(|raw| serde_json::from_str(raw.get()).unwrap())
}

fn call(service: &Service, op: &str, args: Value) -> Result<Value, String> {
    call_as(&Caller::local(), service, op, args)
}

fn member(user: i64) -> Caller {
    Caller {
        user,
        role: Role::Member,
    }
}

fn with_library() -> (TempDir, Service) {
    let (dir, service) = service();
    call(
        &service,
        "create_library",
        json!({"path": dir.path().join("library")}),
    )
    .unwrap();
    (dir, service)
}

fn source(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(path)).unwrap()
}

fn invoked(source: &str, name: &str) -> BTreeSet<String> {
    let mut ops = BTreeSet::new();
    for (at, _) in source.match_indices(name) {
        if source[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            continue;
        }
        let mut rest = &source[at + name.len()..];
        if rest.starts_with('<') {
            let mut depth = 0;
            let end = rest
                .char_indices()
                .find(|&(_, c)| {
                    depth += match c {
                        '<' => 1,
                        '>' => -1,
                        _ => 0,
                    };
                    depth == 0
                })
                .unwrap()
                .0;
            rest = &rest[end + 1..];
        }
        let Some(rest) = rest.strip_prefix('(') else {
            continue;
        };
        if let Some(rest) = rest.trim_start().strip_prefix('"') {
            ops.insert(rest[..rest.find('"').unwrap()].to_string());
        }
    }
    ops
}

fn quoted(list: &str) -> BTreeSet<String> {
    list.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

fn between<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
    let from = source.find(start).unwrap() + start.len();
    &source[from..from + source[from..].find(end).unwrap()]
}

fn called(service: &Service, op: &str) -> bool {
    call(service, op, json!({})).err() != Some(unknown(op))
}

fn started(service: &Service, op: &str) -> bool {
    service.start(&Caller::local(), op, json!({}), |_| {}).err() != Some(unknown(op))
}

#[test]
fn every_op_the_frontend_uses_is_served_by_the_service_or_the_desktop_shell() {
    let (_dir, service) = service();
    let api = source("src/lib/api.ts");
    let api_ops = invoked(&api, "invoke");
    let job_ops = invoked(&api, "runJob");
    let updater_ops = invoked(&source("src/lib/updater.svelte.ts"), "invoke");
    let desktop_in_api = quoted(between(&api, "const desktopOnly = new Set([", "]"));
    let registered: BTreeSet<String> =
        between(&source("src-tauri/src/lib.rs"), "generate_handler![", "]")
            .split(',')
            .map(|c| c.trim().trim_start_matches("commands::").to_string())
            .filter(|c| !c.is_empty())
            .collect();

    assert!(api_ops.len() > 55, "found only {api_ops:?}");
    for op in api_ops.iter().filter(|op| !HOSTED.contains(&op.as_str())) {
        let desktop = DESKTOP.contains(&op.as_str());
        assert_eq!(
            desktop,
            desktop_in_api.contains(op),
            "{op} is routed wrongly in api.ts"
        );
        assert_eq!(!desktop, called(&service, op), "{op} is not served by call");
        assert!(!started(&service, op), "{op} is also served by start");
    }
    assert!(job_ops.len() >= 4, "found only {job_ops:?}");
    for op in &job_ops {
        assert!(started(&service, op), "{op} is not served by start");
        assert!(!called(&service, op), "{op} is also served by call");
    }
    for op in &updater_ops {
        assert!(DESKTOP.contains(&op.as_str()), "{op} is invoked directly");
    }
    assert!(desktop_in_api.is_subset(&api_ops));
    let (_hosted_dir, hosted) = hosted();
    for op in HOSTED {
        assert!(!called(&service, op), "{op} is served by the desktop app");
        assert!(called(&hosted, op), "{op} is not served by a server");
        assert!(!started(&hosted, op), "{op} is also served by start");
    }
    let mut shell: BTreeSet<String> = DESKTOP.iter().map(|op| op.to_string()).collect();
    shell.extend(["rpc".to_string(), "rpc_job".to_string()]);
    assert_eq!(registered, shell);
}

#[test]
fn args_decode_the_way_tauri_decodes_command_args() {
    let mut a = Args::new(
        "op",
        json!({"id": 3, "name": null, "word": "x", "bad": "x"}),
    )
    .unwrap();
    assert_eq!(a.get::<i64>("id"), Ok(3));
    assert_eq!(a.get::<Option<String>>("name"), Ok(None));
    assert_eq!(a.get::<Option<String>>("absent"), Ok(None));
    assert_eq!(a.get::<Option<String>>("word"), Ok(Some("x".to_string())));
    assert_eq!(
        a.get::<String>("missing"),
        Err(
            "invalid args `missing` for command `op`: command op missing required key missing"
                .to_string()
        )
    );
    assert!(
        a.get::<i64>("bad")
            .unwrap_err()
            .starts_with("invalid args `bad` for command `op`: invalid type")
    );
    assert!(Args::new("op", json!([1])).is_err());
    assert!(
        Args::new("op", Value::Null)
            .unwrap()
            .get::<Option<i64>>("id")
            == Ok(None)
    );
}

#[test]
fn args_an_op_does_not_read_are_flagged_in_debug_builds() {
    let (_dir, service) = service();
    let result = call(&service, "current_library", json!({"typo": 1}));
    if cfg!(debug_assertions) {
        assert!(
            result
                .unwrap_err()
                .contains("unread args for command `current_library`")
        );
    } else {
        assert_eq!(result, Ok(Value::Null));
    }
    assert_eq!(
        call(&service, "nope", json!({"typo": 1})),
        Err("Command nope not found".to_string())
    );
}

#[test]
fn call_decodes_args_and_serialises_results() {
    let (dir, service) = service();
    assert_eq!(
        call(&service, "current_library", json!({})),
        Ok(Value::Null)
    );
    assert_eq!(
        call(&service, "audio_status", json!({})),
        Err("No library is open".to_string())
    );
    assert_eq!(
        call(&service, "get_book", json!({})),
        Err(
            "invalid args `id` for command `get_book`: command get_book missing required key id"
                .to_string()
        )
    );
    assert!(
        call(&service, "get_book", json!({"id": "seven"}))
            .unwrap_err()
            .starts_with("invalid args `id`")
    );
    assert_eq!(
        call(&service, "identify", json!({})).unwrap_err(),
        "invalid args `query` for command `identify`: command identify missing required key query"
    );
    assert_eq!(
        call(&service, "nope", json!({})),
        Err("Command nope not found".to_string())
    );
    assert_eq!(
        call(&service, "audio_scan", json!({})),
        Err("Command audio_scan not found".to_string())
    );

    let library = dir.path().join("library");
    let info = call(&service, "create_library", json!({"path": library})).unwrap();
    assert_eq!(info["bookCount"], json!(0));
    assert_eq!(
        call(&service, "current_library", Value::Null).unwrap(),
        info
    );
    let missing = call(&service, "get_categories", json!({})).unwrap();
    assert_eq!(
        call(
            &service,
            "get_categories",
            json!({"search": null, "scope": null})
        )
        .unwrap(),
        missing
    );
    assert_eq!(
        call(
            &service,
            "set_saved_searches",
            json!({"searches": [{"name": "a", "query": "b"}]})
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        call(&service, "saved_searches", json!({})),
        Ok(json!([{"name": "a", "query": "b"}]))
    );
    assert_eq!(call(&service, "reading_progress", json!({})), Ok(json!({})));
    assert_eq!(
        call(&service, "job_cancel", json!({"id": 99})),
        Ok(Value::Null)
    );
    assert_eq!(
        call(&service, "audio_add_root", json!({"inLibrary": false})),
        Err("No folder was chosen".to_string())
    );
}

#[test]
fn import_from_device_refuses_paths_that_climb_out_of_the_device() {
    let (dir, service) = with_library();
    let device_dir = dir.path().join("device");
    std::fs::create_dir_all(&device_dir).unwrap();
    std::fs::write(dir.path().join("outside.epub"), b"not a book").unwrap();
    let device = call(&service, "add_folder_device", json!({"path": device_dir})).unwrap();
    let escape = device_dir.join("..").join("outside.epub");
    let outcomes = call(
        &service,
        "import_from_device",
        json!({"deviceId": device["id"], "paths": [escape]}),
    )
    .unwrap();
    assert_eq!(
        outcomes,
        json!([{"path": escape, "bookId": null, "error": "File is not on this device"}])
    );
}

#[cfg(unix)]
#[test]
fn adding_a_folder_follows_linked_folders_but_not_link_loops() {
    let (dir, service) = with_library();
    let books = dir.path().join("books");
    let other = dir.path().join("other");
    std::fs::create_dir_all(&books).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(books.join("a.epub"), b"not a book").unwrap();
    std::fs::write(other.join("b.epub"), b"not a book").unwrap();
    std::os::unix::fs::symlink(&books, books.join("loop")).unwrap();
    std::os::unix::fs::symlink(&other, books.join("linked")).unwrap();
    let outcomes = call(&service, "add_books", json!({"paths": [books]})).unwrap();
    let paths: Vec<&str> = outcomes
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        vec![
            books.join("a.epub").to_str().unwrap(),
            books.join("linked").join("b.epub").to_str().unwrap()
        ]
    );
}

#[test]
fn adding_a_folder_stops_at_a_depth_no_library_reaches() {
    let (dir, service) = with_library();
    let books = dir.path().join("books");
    let mut deep = books.clone();
    for _ in 0..70 {
        deep.push("d");
    }
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(books.join("d").join("a.epub"), b"not a book").unwrap();
    std::fs::write(deep.join("b.epub"), b"not a book").unwrap();
    let outcomes = call(&service, "add_books", json!({"paths": [books]})).unwrap();
    assert_eq!(outcomes.as_array().unwrap().len(), 1);
    assert_eq!(outcomes[0]["path"], json!(books.join("d").join("a.epub")));
}

#[cfg(unix)]
#[test]
fn deleting_a_duplicate_through_a_link_out_of_the_location_is_refused() {
    let (dir, service) = with_library();
    let books = dir.path().join("audiobooks");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&books).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    for name in ["Dune [B002V1A0WE].mp3", "Dune - Book [B002V1A0WE].mp3"] {
        std::fs::write(outside.join(name), b"audio").unwrap();
    }
    std::os::unix::fs::symlink(&outside, books.join("link")).unwrap();
    let root = call(
        &service,
        "audio_add_root",
        json!({"path": books, "inLibrary": false}),
    )
    .unwrap();
    let deleted = call(
        &service,
        "audio_issue_delete",
        json!({"rootId": root["id"], "path": "link/Dune [B002V1A0WE].mp3"}),
    );
    assert_eq!(
        deleted,
        Err("not a path inside the location: link/Dune [B002V1A0WE].mp3".to_string())
    );
    assert!(outside.join("Dune [B002V1A0WE].mp3").exists());
}

#[test]
fn a_location_saved_on_another_computer_gets_its_own_folder_on_the_server() {
    let (dir, service) = hosted();
    let library = dir.path().join("library");
    let books = std::fs::canonicalize(dir.path().join("media").join("audiobooks")).unwrap();
    let empty = books.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::write(books.join("one.mp3"), b"x").unwrap();
    let store = shelfmark_audio::AudioStore::open(&library).unwrap();
    let stored = store
        .add_root(&shelfmark_audio::NewRoot {
            path: "T:\\".into(),
            managed: true,
            ..Default::default()
        })
        .unwrap();
    store
        .upsert_books(
            stored.id,
            1,
            &[shelfmark_audio::ScannedBook {
                key: "one".into(),
                title: "One".into(),
                format: "MP3".into(),
                meta_source: "tags".into(),
                files: vec![shelfmark_audio::ScannedFile {
                    rel_path: "one.mp3".into(),
                    kind: "audio".into(),
                    size: 1,
                    ..Default::default()
                }],
                ..Default::default()
            }],
        )
        .unwrap();

    let root = |service: &Service| {
        let status = call(service, "audio_status", json!({})).unwrap();
        let root = &status["roots"][0];
        (root["path"].clone(), root["available"].clone())
    };
    assert_eq!(root(&service), (json!("T:\\"), json!(false)));
    let target = call(&service, "audible_download_target", json!({})).unwrap();
    assert_eq!(target["choices"][0]["available"], json!(false));

    let locate = |path: &Path| call(&service, "audio_locate_root", json!({"id": stored.id, "path": path}));
    assert!(locate(&empty).unwrap_err().contains("None of this location's audiobooks"));
    assert!(locate(&dir.path().join("outside")).is_err());
    locate(&books).unwrap();

    assert_eq!(root(&service), (json!(books), json!(true)));
    let target = call(&service, "audible_download_target", json!({})).unwrap();
    assert_eq!(target["choices"][0]["available"], json!(true));
    assert_eq!(target["path"], json!(books));
    assert!(service.unavailable_locations().is_empty());
    assert_eq!(store.root(stored.id).unwrap().path, "T:\\");
    let twice = json!({"path": books, "inLibrary": false});
    assert!(call(&service, "audio_add_root", twice).unwrap_err().contains("already added"));
    let config = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.path().join("config.json"))
        .find(|p| p.is_file())
        .unwrap();
    assert!(std::fs::read_to_string(config).unwrap().contains("T:"));
}

#[test]
fn a_server_keeps_stored_audio_locations_outside_its_folders_but_refuses_to_use_them() {
    let (dir, service) = hosted();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let store = shelfmark_audio::AudioStore::open(&dir.path().join("library")).unwrap();
    let stored = store
        .add_root(&shelfmark_audio::NewRoot {
            path: outside.to_string_lossy().into_owned(),
            managed: true,
            ..Default::default()
        })
        .unwrap();
    let never = |_| panic!("no events for a refused job");
    let refusal = format!(
        "The audiobook location {} is outside the folders this server may use. Turn it off or remove it in Settings.",
        outside.display()
    );
    assert_eq!(service.unavailable_locations(), vec![refusal.clone()]);
    assert_eq!(
        service.start(&Caller::local(), "audio_scan", json!({}), never),
        Err(refusal.clone())
    );
    assert_eq!(
        service.start(
            &Caller::local(),
            "audio_scan",
            json!({"rootIds": [stored.id]}),
            never
        ),
        Err(refusal.clone())
    );
    assert_eq!(
        service.start(
            &Caller::local(),
            "audible_download",
            json!({"ids": [1]}),
            never
        ),
        Err(refusal.clone())
    );
    for (op, args) in [
        (
            "audio_issue_copies",
            json!({"rootId": stored.id, "path": "a.mp3"}),
        ),
        (
            "audio_issue_pick",
            json!({"rootId": stored.id, "path": "a.mp3"}),
        ),
        (
            "audio_issue_ignore",
            json!({"rootId": stored.id, "paths": ["a.mp3"]}),
        ),
        (
            "audio_issue_delete",
            json!({"rootId": stored.id, "path": "a.mp3"}),
        ),
        (
            "audio_transfer_plan",
            json!({"ids": [], "destRootId": stored.id}),
        ),
        ("audible_set_download_target", json!({"rootId": stored.id})),
    ] {
        assert_eq!(call(&service, op, args), Err(refusal.clone()), "{op}");
    }
    let status = call(&service, "audio_status", json!({})).unwrap();
    assert_eq!(status["roots"][0]["id"], stored.id, "the location is kept");

    call(
        &service,
        "audio_update_root",
        json!({"id": stored.id, "patch": {"enabled": false}}),
    )
    .unwrap();
    let media = call(
        &service,
        "audio_add_root",
        json!({"path": dir.path().join("media").join("audiobooks"), "inLibrary": false}),
    )
    .unwrap();
    assert!(
        service
            .start(&Caller::local(), "audio_scan", json!({}), |_| {})
            .is_ok()
    );
    assert!(
        service
            .start(
                &Caller::local(),
                "audio_scan",
                json!({"rootIds": [media["id"]]}),
                |_| {}
            )
            .is_ok()
    );
}

fn scan_root(service: &Service, dir: &TempDir) -> Value {
    let books = dir.path().join("audiobooks");
    std::fs::create_dir_all(&books).unwrap();
    let root = call(
        service,
        "audio_add_root",
        json!({"path": books, "inLibrary": false}),
    )
    .unwrap();
    root["id"].clone()
}

fn events(rx: &mpsc::Receiver<Value>) -> Vec<Value> {
    let mut events = Vec::new();
    loop {
        let event = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        let end = event["event"] != "progress";
        events.push(event);
        if end {
            return events;
        }
    }
}

#[test]
fn a_job_reports_its_progress_and_then_its_result() {
    let (dir, service) = with_library();
    scan_root(&service, &dir);
    let (tx, rx) = mpsc::channel();
    let id = service
        .start(&Caller::local(), "audio_scan", json!({}), move |event| {
            tx.send(serde_json::to_value(&event).unwrap()).unwrap();
        })
        .unwrap();
    let done = json!({"event": "done", "result": {
        "audiobooks": 0, "added": 0, "updated": 0, "unchanged": 0,
        "missing": 0, "issues": 0, "complete": true
    }});
    assert_eq!(
        events(&rx),
        vec![
            json!({"event": "progress", "phase": "walking", "done": 0, "total": 0, "current": null}),
            json!({"event": "progress", "phase": "done", "done": 0, "total": 0, "current": null}),
            done.clone(),
        ]
    );
    let snapshot = json!({"id": id, "op": "audio_scan", "event": done});
    assert_eq!(
        serde_json::to_value(service.job(&Caller::local(), id)).unwrap(),
        snapshot
    );
    assert_eq!(
        serde_json::to_value(service.jobs(&Caller::local())).unwrap(),
        json!([snapshot])
    );
}

#[test]
fn job_cancel_stops_a_running_job() {
    let (dir, service) = with_library();
    let root = scan_root(&service, &dir);
    let (tx, rx) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let id = service
        .start(
            &Caller::local(),
            "audio_scan",
            json!({"rootIds": [root]}),
            move |event| {
                let progress = matches!(event, crate::jobs::JobEvent::Progress { .. });
                tx.send(serde_json::to_value(&event).unwrap()).unwrap();
                if progress {
                    let _ = wait.lock().unwrap().recv();
                }
            },
        )
        .unwrap();
    let first = rx.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(first["phase"], "walking");
    assert_eq!(
        call(&service, "job_cancel", json!({"id": id})),
        Ok(Value::Null)
    );
    drop(go);
    assert_eq!(events(&rx), vec![json!({"event": "cancelled"})]);
}

#[test]
fn a_users_jobs_are_listed_and_cancelled_by_that_user_and_admins_only() {
    let (dir, service) = with_library();
    let root = scan_root(&service, &dir);
    let (ann, bob) = (member(1), member(2));
    let (tx, rx) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let id = service
        .start(
            &ann,
            "audio_scan",
            json!({"rootIds": [root]}),
            move |event| {
                let progress = matches!(event, crate::jobs::JobEvent::Progress { .. });
                tx.send(serde_json::to_value(&event).unwrap()).unwrap();
                if progress {
                    let _ = wait.lock().unwrap().recv();
                }
            },
        )
        .unwrap();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(30)).unwrap()["phase"],
        "walking"
    );
    assert_eq!(service.jobs(&ann).len(), 1);
    assert!(service.job(&ann, id).is_some());
    assert!(service.jobs(&bob).is_empty());
    assert!(service.job(&bob, id).is_none());
    assert_eq!(service.jobs(&Caller::local()).len(), 1);
    assert!(service.job(&Caller::local(), id).is_some());

    call_as(&bob, &service, "job_cancel", json!({"id": id})).unwrap();
    call_as(&ann, &service, "job_cancel", json!({"id": id})).unwrap();
    drop(go);
    assert_eq!(events(&rx), vec![json!({"event": "cancelled"})]);
    assert!(service.jobs(&bob).is_empty());
    assert_eq!(
        service
            .job(&ann, id)
            .unwrap()
            .event
            .map(|e| matches!(e, crate::jobs::JobEvent::Cancelled)),
        Some(true)
    );
}

#[test]
fn another_users_job_is_not_cancelled_by_a_member() {
    let (dir, service) = with_library();
    let root = scan_root(&service, &dir);
    let (ann, bob) = (member(1), member(2));
    let (tx, rx) = mpsc::channel();
    let (go, wait) = mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let id = service
        .start(
            &ann,
            "audio_scan",
            json!({"rootIds": [root]}),
            move |event| {
                let progress = matches!(event, crate::jobs::JobEvent::Progress { .. });
                tx.send(serde_json::to_value(&event).unwrap()).unwrap();
                if progress {
                    let _ = wait.lock().unwrap().recv();
                }
            },
        )
        .unwrap();
    rx.recv_timeout(Duration::from_secs(30)).unwrap();
    call_as(&bob, &service, "job_cancel", json!({"id": id})).unwrap();
    drop(go);
    let last = events(&rx).pop().unwrap();
    assert_eq!(last["event"], "done");
}

#[test]
fn a_panicking_job_fails_and_leaves_the_service_usable() {
    let (dir, service) = with_library();
    scan_root(&service, &dir);
    let (tx, rx) = mpsc::channel();
    service
        .start(&Caller::local(), "audio_scan", json!({}), move |event| {
            if matches!(event, crate::jobs::JobEvent::Progress { .. }) {
                panic!("sink failed");
            }
            tx.send(serde_json::to_value(&event).unwrap()).unwrap();
        })
        .unwrap();
    assert_eq!(
        events(&rx),
        vec![json!({"event": "failed", "message": "The job stopped unexpectedly"})]
    );
    assert!(call(&service, "audio_status", json!({})).is_ok());
    assert!(
        service
            .start(&Caller::local(), "audio_scan", json!({}), |_| {})
            .is_ok()
    );
}

#[test]
fn jobs_that_cannot_start_are_refused_before_they_run() {
    let (_dir, service) = service();
    let never = |_| panic!("no events for a refused job");
    assert_eq!(
        service.start(&Caller::local(), "audio_scan", json!({}), never),
        Err("No library is open".to_string())
    );
    assert_eq!(
        service.start(&Caller::local(), "nope", json!({}), never),
        Err("Command nope not found".to_string())
    );
    assert_eq!(
        service.start(&Caller::local(), "job_cancel", json!({"id": 1}), never),
        Err("Command job_cancel not found".to_string())
    );

    let (_dir, service) = with_library();
    assert_eq!(
        service.start(&Caller::local(), "audible_sync", json!({}), never),
        Err("Audible is not connected".to_string())
    );
    assert_eq!(
        service.start(
            &Caller::local(),
            "audible_download",
            json!({"ids": [1]}),
            never
        ),
        Err(NO_FOLDER.to_string())
    );
    assert_eq!(
        service.start(
            &Caller::local(),
            "audio_transfer",
            json!({"ids": [1], "mode": "copy", "verify": "quick"}),
            never
        ),
        Err("No destination was chosen".to_string())
    );
}

#[test]
fn a_server_opens_its_configured_library_and_refuses_desktop_only_ops() {
    let (dir, service) = hosted();
    let library = call(&service, "current_library", json!({})).unwrap();
    assert_eq!(
        library["path"],
        json!(std::fs::canonicalize(dir.path().join("library")).unwrap())
    );
    assert_eq!(
        call(&service, "recent_libraries", json!({})),
        Ok(json!([library]))
    );
    for (op, args) in [
        ("open_library", json!({"path": dir.path()})),
        ("create_library", json!({"path": dir.path().join("other")})),
        ("detect_devices", json!({})),
        ("add_folder_device", json!({"path": dir.path()})),
        ("device_books", json!({"deviceId": "x"})),
        ("send_to_device", json!({"deviceId": "x", "ids": [1]})),
        (
            "import_from_device",
            json!({"deviceId": "x", "paths": ["/etc/passwd"]}),
        ),
        (
            "delete_device_book",
            json!({"deviceId": "x", "path": "/etc/passwd"}),
        ),
    ] {
        assert_eq!(
            call(&service, op, args),
            Err(format!(
                "Command {op} is not available on a Shelfmark server"
            ))
        );
    }
    assert!(!dir.path().join("other").exists());
    assert_eq!(
        call(
            &service,
            "audio_add_root",
            json!({"path": "/", "inLibrary": false})
        ),
        Err("Not a folder this server may use: /".to_string())
    );
    assert_eq!(
        service
            .start(
                &Caller::local(),
                "audio_transfer",
                json!({"ids": [1], "destFolder": "/tmp", "mode": "copy", "verify": "quick"}),
                |_| {}
            )
            .err(),
        Some("Not a folder this server may use: /tmp".to_string())
    );
    let root = call(
        &service,
        "audio_add_root",
        json!({"path": dir.path().join("media").join("audiobooks"), "inLibrary": false}),
    )
    .unwrap();
    assert_eq!(
        root["path"],
        json!(std::fs::canonicalize(dir.path().join("media").join("audiobooks")).unwrap())
    );
    let listing = call(
        &service,
        "browse_dirs",
        json!({"path": dir.path().join("media")}),
    )
    .unwrap();
    assert_eq!(listing["dirs"][0]["name"], "audiobooks");
}

#[test]
fn a_server_imports_uploaded_files_only_and_removes_them_afterwards() {
    let (dir, service) = hosted();
    std::fs::write(dir.path().join("server.epub"), b"not a book").unwrap();
    assert_eq!(
        call(
            &service,
            "add_books",
            json!({"paths": [dir.path().join("server.epub")]})
        ),
        Err(format!(
            "Not a file uploaded to this server: {}",
            dir.path().join("server.epub").display()
        ))
    );
    let (token, file) = service.upload("../../Dune.epub").unwrap();
    assert_eq!(file.file_name().unwrap(), "Dune.epub");
    std::fs::write(&file, b"not a book").unwrap();
    let outcomes = call(&service, "add_books", json!({"paths": [token]})).unwrap();
    assert_eq!(outcomes[0]["path"], json!(file));
    assert_eq!(outcomes[0]["bookId"], json!(1));
    assert!(service.book_file(1, "EPUB").unwrap().0.exists());
    assert!(!file.parent().unwrap().exists());
    assert!(
        Service::new(&dir.path().join("c"), &dir.path().join("d"))
            .upload("x.epub")
            .is_err()
    );
}

#[test]
fn a_server_only_fetches_covers_from_public_addresses() {
    let (_dir, service) = hosted();
    for url in [
        "http://127.0.0.1:9/cover.jpg",
        "http://[::1]/cover.jpg",
        "http://169.254.169.254/latest/meta-data/",
    ] {
        let err = call(&service, "set_cover_from_url", json!({"id": 1, "url": url})).unwrap_err();
        assert!(err.contains("is not a public address"), "{url}: {err}");
    }
    assert!(
        call(
            &service,
            "set_cover_from_url",
            json!({"id": 1, "url": "file:///etc/passwd"})
        )
        .unwrap_err()
        .starts_with("Only http and https")
    );
}

#[test]
fn audible_connect_on_a_server_does_not_look_for_a_local_libation() {
    let (_dir, service) = hosted();
    let status = call(&service, "audible_status", json!({})).unwrap();
    assert_eq!(status["detected"], Value::Null);
    assert_eq!(
        call(&service, "audible_connect", json!({"path": null})),
        Err("No Libation accounts file was found".to_string())
    );
}

fn add_book(service: &Service, name: &str) -> Value {
    let (token, file) = service.upload(name).unwrap();
    std::fs::write(&file, b"not a book").unwrap();
    let outcomes = call(service, "add_books", json!({"paths": [token]})).unwrap();
    outcomes[0]["bookId"].clone()
}

fn list_row(caller: &Caller, service: &Service, id: &Value) -> Value {
    call_as(caller, service, "list_books", json!({"query": {}}))
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == *id)
        .unwrap()
        .clone()
}

#[test]
fn two_users_keep_their_own_reading_state_annotations_and_book_status() {
    let (_dir, service) = hosted();
    let book = add_book(&service, "Dune.epub");
    let other = add_book(&service, "Emma.epub");
    let (ann, bob) = (member(1), member(2));
    let local = Caller::local();

    let state = |position: &str, progress: f64| json!({"state": {"bookId": book, "format": "epub", "position": position, "progress": progress, "updated": ""}});
    let note = |id: &str, note: &str| {
        json!({"annotation": {"id": id, "bookId": book, "kind": "highlight", "position": "cfi",
            "text": "t", "note": note, "color": null, "chapter": null,
            "created": "2026-01-01T00:00:00Z", "updated": "2026-01-01T00:00:00Z"}})
    };
    call_as(&ann, &service, "set_reading_state", state("ann-at", 0.4)).unwrap();
    call_as(&bob, &service, "set_reading_state", state("bob-at", 0.9)).unwrap();
    call_as(&ann, &service, "save_annotation", note("a", "ann's")).unwrap();
    call_as(&bob, &service, "save_annotation", note("b", "bob's")).unwrap();

    let at = |caller: &Caller| call_as(caller, &service, "reading_state", json!({"id": book}));
    assert_eq!(at(&ann).unwrap()["position"], "ann-at");
    assert_eq!(at(&bob).unwrap()["position"], "bob-at");
    assert_eq!(at(&local), Ok(Value::Null));
    assert_eq!(
        call_as(&ann, &service, "reading_progress", json!({})),
        Ok(json!({book.to_string(): 0.4}))
    );
    assert_eq!(
        call_as(&local, &service, "reading_progress", json!({})),
        Ok(json!({}))
    );
    let notes =
        |caller: &Caller| call_as(caller, &service, "annotations", json!({"id": book})).unwrap();
    assert_eq!(notes(&ann)[0]["note"], "ann's");
    assert_eq!(notes(&bob)[0]["note"], "bob's");
    assert_eq!(notes(&local), json!([]));

    call_as(&bob, &service, "delete_annotation", json!({"id": "a"})).unwrap();
    assert_eq!(notes(&ann).as_array().unwrap().len(), 1);
    assert_eq!(
        call_as(&bob, &service, "save_annotation", note("a", "hijack")).unwrap_err(),
        "invalid data: annotation id belongs to another reader"
    );
    assert_eq!(notes(&ann)[0]["note"], "ann's");

    let empty = json!({"status": null, "rating": null});
    let status = |caller: &Caller| call_as(caller, &service, "book_status", json!({"id": book}));
    assert_eq!(status(&ann), Ok(empty.clone()));
    assert_eq!(
        call_as(
            &ann,
            &service,
            "set_book_status",
            json!({"id": book, "status": "reading", "rating": 7})
        ),
        Ok(json!({"status": "reading", "rating": 7}))
    );
    call_as(
        &bob,
        &service,
        "set_book_status",
        json!({"id": book, "status": "read", "rating": null}),
    )
    .unwrap();
    assert_eq!(status(&ann), Ok(json!({"status": "reading", "rating": 7})));
    assert_eq!(status(&bob), Ok(json!({"status": "read", "rating": null})));
    assert_eq!(status(&local), Ok(empty.clone()));

    let row = list_row(&ann, &service, &book);
    assert_eq!(
        (&row["status"], &row["myRating"]),
        (&json!("reading"), &json!(7))
    );
    let row = list_row(&bob, &service, &book);
    assert_eq!(
        (&row["status"], &row["myRating"]),
        (&json!("read"), &Value::Null)
    );
    let row = list_row(&local, &service, &book);
    assert_eq!(
        (&row["status"], &row["myRating"]),
        (&Value::Null, &Value::Null)
    );
    let row = list_row(&ann, &service, &other);
    assert_eq!(
        (&row["status"], &row["myRating"]),
        (&Value::Null, &Value::Null)
    );
    let detail = call_as(&ann, &service, "get_book", json!({"id": book})).unwrap();
    assert_eq!(detail["status"], "reading");
    assert_eq!(detail["myRating"], 7);

    call_as(
        &ann,
        &service,
        "set_book_status",
        json!({"id": book, "status": null, "rating": null}),
    )
    .unwrap();
    assert_eq!(status(&ann), Ok(empty));
    assert_eq!(status(&bob), Ok(json!({"status": "read", "rating": null})));
    assert!(
        call_as(
            &ann,
            &service,
            "set_book_status",
            json!({"id": book, "status": "finished", "rating": null})
        )
        .is_err()
    );
    assert!(
        call_as(
            &ann,
            &service,
            "set_book_status",
            json!({"id": book, "status": null, "rating": 11})
        )
        .is_err()
    );

    call(&service, "delete_books", json!({"ids": [book]})).unwrap();
    assert_eq!(at(&bob), Ok(Value::Null));
    assert_eq!(notes(&bob), json!([]));
    assert_eq!(status(&bob), Ok(json!({"status": null, "rating": null})));
}

#[test]
fn a_member_is_refused_admin_ops_and_allowed_reading_ones() {
    let (_dir, service) = hosted();
    let book = add_book(&service, "Dune.epub");
    let ann = member(1);
    let refusal = Err("This needs an admin account".to_string());
    for (op, args) in [
        (
            "update_book",
            json!({"id": book, "patch": {"title": "Hacked"}}),
        ),
        (
            "bulk_update",
            json!({"ids": [book], "patch": {"publisher": "x"}}),
        ),
        ("delete_books", json!({"ids": [book]})),
        ("remove_cover", json!({"id": book})),
        ("remove_format", json!({"id": book, "format": "EPUB"})),
        ("embed_metadata", json!({"ids": [book]})),
        ("set_saved_searches", json!({"searches": []})),
        ("add_books", json!({"paths": []})),
        ("audio_add_root", json!({"path": null, "inLibrary": true})),
        ("audio_remove_root", json!({"id": 1})),
        ("audio_link", json!({"audiobookId": 1, "bookId": book})),
        ("audible_set_download_target", json!({"rootId": 1})),
        ("browse_dirs", json!({})),
        (
            "set_cover_from_url",
            json!({"id": book, "url": "http://example.com/cover.jpg"}),
        ),
        ("identify", json!({"query": {}})),
        ("best_metadata", json!({"id": book})),
    ] {
        assert_eq!(call_as(&ann, &service, op, args), refusal, "{op}");
    }
    let never = |_| panic!("no events for a refused job");
    for op in ["audio_scan", "audio_transfer"] {
        assert_eq!(
            service.start(&ann, op, json!({}), never),
            Err("This needs an admin account".to_string()),
            "{op}"
        );
    }
    let unchanged = call(&service, "get_book", json!({"id": book})).unwrap();
    assert_eq!(unchanged["title"], "Dune");
    assert_eq!(
        call_as(&ann, &service, "get_book", json!({"id": book})).unwrap()["title"],
        "Dune"
    );

    for (op, args) in [
        ("current_library", json!({})),
        ("recent_libraries", json!({})),
        ("list_books", json!({"query": {}})),
        ("get_categories", json!({})),
        ("completions", json!({"field": "authors"})),
        ("saved_searches", json!({})),
        ("reading_progress", json!({})),
        ("reading_recent", json!({})),
        ("reading_state", json!({"id": book})),
        ("annotations", json!({"id": book})),
        ("book_status", json!({"id": book})),
        (
            "set_book_status",
            json!({"id": book, "status": "want", "rating": null}),
        ),
        ("audio_status", json!({})),
        ("audible_status", json!({})),
        ("audible_download_target", json!({})),
        ("audible_login_start", json!({"locale": "us"})),
        ("audible_login_cancel", json!({"id": "unknown"})),
        ("job_cancel", json!({"id": 1})),
    ] {
        let result = call_as(&ann, &service, op, args);
        assert!(result.is_ok(), "{op}: {result:?}");
    }
    assert_eq!(
        call_as(&ann, &service, "list_books", json!({"query": {}}))
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_ne!(
        call_as(&ann, &service, "audiobook", json!({"id": 1})),
        refusal
    );
    assert_ne!(
        service.start(&ann, "audible_sync", json!({}), never),
        Err("This needs an admin account".to_string())
    );
    assert_ne!(
        service.start(&ann, "audible_download", json!({"ids": []}), never),
        Err("This needs an admin account".to_string())
    );

    assert_eq!(
        call(&service, "delete_books", json!({"ids": [book]})),
        Ok(Value::Null)
    );
    assert_eq!(
        call_as(&ann, &service, "list_books", json!({"query": {}})),
        Ok(json!([]))
    );
}

#[test]
fn a_desktop_caller_is_never_checked_for_a_role() {
    let (dir, service) = with_library();
    let guest = member(5);
    assert!(
        call_as(
            &guest,
            &service,
            "audio_add_root",
            json!({"path": dir.path(), "inLibrary": false})
        )
        .is_ok()
    );
    assert!(
        call_as(
            &guest,
            &service,
            "set_saved_searches",
            json!({"searches": []})
        )
        .is_ok()
    );
}

fn libation(id: &str) -> String {
    json!({"Accounts": [{
        "AccountId": id,
        "AccountName": format!("{id} - us"),
        "IdentityTokens": {
            "LocaleName": "us",
            "AdpToken": {"Value": "{enc:x}"},
            "PrivateKey": {"Value": "PEM"},
            "DeviceType": "A10KISP2GWF0E4",
            "DeviceSerialNumber": "0123456789ABCDEF0123",
            "AmazonAccountId": "A1TESTCUSTOMER0001"
        }
    }]})
    .to_string()
}

fn connect(caller: &Caller, service: &Service, id: &str) -> Value {
    let (token, file) = service.upload("AccountsSettings.json").unwrap();
    std::fs::write(&file, libation(id)).unwrap();
    call_as(caller, service, "audible_connect", json!({"path": token})).unwrap()
}

fn audible_status(caller: &Caller, service: &Service) -> Value {
    call_as(caller, service, "audible_status", json!({})).unwrap()
}

fn remote(asin: &str, title: &str) -> shelfmark_audio::RemoteBook {
    shelfmark_audio::RemoteBook {
        asin: asin.into(),
        title: title.into(),
        ..Default::default()
    }
}

#[test]
fn every_user_connects_their_own_audible_account() {
    let (dir, service) = hosted();
    let (ann, bob) = (member(1), member(2));
    let config = dir.path().join("config");

    let status = connect(&ann, &service, "ann@example.com");
    assert_eq!(status["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(status["imported"], true);
    assert!(
        config
            .join("users")
            .join("1")
            .join("audible-accounts.json")
            .is_file()
    );
    assert!(!config.join("audible-accounts.json").exists());

    for other in [&bob, &Caller::local()] {
        let status = audible_status(other, &service);
        assert_eq!(status["accounts"], json!([]));
        assert_eq!(status["source"], Value::Null);
        assert_eq!(status["imported"], false);
        assert_eq!(
            call_as(other, &service, "audible_connect", json!({"path": null})),
            Err("No Libation accounts file was found".to_string())
        );
    }
    let never = |_| panic!("no events for a refused job");
    assert_eq!(
        service.start(&bob, "audible_sync", json!({}), never),
        Err("Audible is not connected".to_string())
    );

    connect(&bob, &service, "bob@example.com");
    assert!(
        config
            .join("users")
            .join("2")
            .join("audible-accounts.json")
            .is_file()
    );
    let (a, b) = (
        audible_status(&ann, &service),
        audible_status(&bob, &service),
    );
    assert_ne!(a["accounts"][0]["key"], b["accounts"][0]["key"]);

    let local = connect(&Caller::local(), &service, "admin@example.com");
    assert_eq!(local["accounts"].as_array().unwrap().len(), 1);
    assert!(config.join("audible-accounts.json").is_file());
}

#[test]
fn members_sign_in_to_audible_with_logins_of_their_own() {
    let (_dir, service) = hosted();
    let (ann, bob) = (member(1), member(2));
    let expired = Err("The sign-in expired. Start again.".to_string());
    let no_code = |result: Result<Value, String>| {
        assert!(
            result.unwrap_err().contains("doesn't contain a sign-in code"),
            "the login should still be open"
        )
    };

    let started = call_as(&ann, &service, "audible_login_start", json!({"locale": "us"})).unwrap();
    let id = started["id"].as_str().unwrap().to_string();
    assert_eq!(started["landing"], "https://www.audible.com/ap/maplanding");
    assert!(started["url"].as_str().unwrap().starts_with("https://www.amazon.com/ap/signin?"));
    assert!(call_as(&ann, &service, "audible_login_start", json!({"locale": "mars"})).is_err());

    let finish = |caller: &Caller| {
        call_as(caller, &service, "audible_login_finish", json!({"id": id, "redirect": "nonsense"}))
    };
    assert_eq!(finish(&bob), expired);
    assert_eq!(
        call_as(&bob, &service, "audible_login_cancel", json!({"id": id})),
        Ok(Value::Null)
    );
    no_code(finish(&ann));
    assert_eq!(
        call_as(&ann, &service, "audible_login_cancel", json!({"id": id})),
        Ok(Value::Null)
    );
    assert_eq!(finish(&ann), expired);
    assert_eq!(audible_status(&ann, &service)["accounts"], json!([]));
}

#[test]
fn forgetting_a_user_deletes_their_audible_file_only() {
    let (dir, service) = hosted();
    let (ann, bob) = (member(1), member(2));
    connect(&ann, &service, "ann@example.com");
    connect(&bob, &service, "bob@example.com");
    connect(&Caller::local(), &service, "admin@example.com");
    let config = dir.path().join("config");

    service.forget_user(1).unwrap();
    assert!(!config.join("users").join("1").exists());
    assert!(config.join("users").join("2").is_dir());
    assert!(config.join("audible-accounts.json").is_file());
    service.forget_user(1).unwrap();
    service.forget_user(99).unwrap();
    assert!(service.forget_user(0).is_err());
    assert!(config.join("audible-accounts.json").is_file());
}

fn titles(caller: &Caller, service: &Service) -> Vec<String> {
    call_as(
        caller,
        service,
        "list_books",
        json!({"query": {"scope": "audiobooks"}}),
    )
    .unwrap()
    .as_array()
    .unwrap()
    .iter()
    .map(|row| row["title"].as_str().unwrap().to_string())
    .collect()
}

fn remote_id(caller: &Caller, service: &Service, title: &str) -> i64 {
    let rows = call_as(
        caller,
        service,
        "list_books",
        json!({"query": {"scope": "audiobooks"}}),
    )
    .unwrap();
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["title"] == title)
        .unwrap();
    row["audiobookId"].as_i64().unwrap()
}

#[test]
fn disconnecting_audible_removes_only_that_users_synced_titles() {
    let (dir, service) = hosted();
    let (ann, bob) = (member(1), member(2));
    let key = |status: Value| status["accounts"][0]["key"].as_str().unwrap().to_string();
    let ann_key = key(connect(&ann, &service, "ann@example.com"));
    let bob_key = key(connect(&bob, &service, "bob@example.com"));
    let store = shelfmark_audio::AudioStore::open(&dir.path().join("library")).unwrap();
    store
        .sync_remote(1, &ann_key, &[remote("B000000001", "Dune")])
        .unwrap();
    store
        .sync_remote(2, &bob_key, &[remote("B000000002", "Emma")])
        .unwrap();
    assert_eq!(titles(&ann, &service), ["Dune"]);
    assert_eq!(titles(&bob, &service), ["Emma"]);

    let after = call_as(&bob, &service, "audible_disconnect", json!({})).unwrap();
    assert_eq!(after["accounts"], json!([]));
    assert_eq!(after["source"], Value::Null);
    assert_eq!(after["titles"], 0);
    assert_eq!(store.remote_count(1).unwrap(), 1);
    assert_eq!(store.remote_count(2).unwrap(), 0);
    let kept = audible_status(&ann, &service);
    assert_eq!(kept["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(kept["titles"], 1);

    let local = Caller::local();
    connect(&local, &service, "admin@example.com");
    store
        .sync_remote(0, "desktop", &[remote("B000000003", "Zed")])
        .unwrap();
    assert_eq!(audible_status(&local, &service)["titles"], 1);
    call_as(&local, &service, "audible_disconnect", json!({})).unwrap();
    assert_eq!(store.remote_count(0).unwrap(), 0);
    assert_eq!(store.remote_count(1).unwrap(), 1);
}

#[test]
fn synced_audible_titles_are_seen_and_counted_by_their_user_only() {
    let (dir, service) = hosted();
    let (ann, bob) = (member(1), member(2));
    let key = |status: Value| status["accounts"][0]["key"].as_str().unwrap().to_string();
    let shared = key(connect(&ann, &service, "family@example.com"));
    assert_eq!(key(connect(&bob, &service, "family@example.com")), shared);
    let store = shelfmark_audio::AudioStore::open(&dir.path().join("library")).unwrap();
    store
        .sync_remote(
            1,
            &shared,
            &[remote("B000000001", "Dune"), remote("B000000002", "Emma")],
        )
        .unwrap();
    store
        .sync_remote(
            2,
            &shared,
            &[remote("B000000002", "Emma"), remote("B000000003", "Zed")],
        )
        .unwrap();

    assert_eq!(titles(&ann, &service), ["Dune", "Emma"]);
    assert_eq!(titles(&bob, &service), ["Emma", "Zed"]);
    assert!(titles(&Caller::local(), &service).is_empty());
    for (caller, count) in [(&ann, 2), (&bob, 2), (&Caller::local(), 0)] {
        let status = audible_status(caller, &service);
        assert_eq!(
            (&status["titles"], &status["notDownloaded"]),
            (&json!(count), &json!(count))
        );
    }

    let dune = remote_id(&ann, &service, "Dune");
    let zed = remote_id(&bob, &service, "Zed");
    assert_eq!(
        call_as(&ann, &service, "audiobook", json!({"id": dune})).unwrap()["title"],
        "Dune"
    );
    for (caller, id) in [(&bob, dune), (&ann, zed), (&Caller::local(), dune)] {
        let seen = call_as(caller, &service, "audiobook", json!({"id": id}));
        assert_eq!(seen, Err(format!("not found: audiobook {id}")));
    }
    assert!(service.audiobook_cover(&ann, dune, None).is_none());
    store.set_cover(dune, &[0], "audible", 0).unwrap();
    assert!(store.visible(1, dune).unwrap() && !store.visible(2, dune).unwrap());
    assert!(service.audiobook_cover(&bob, dune, None).is_none());
    assert_eq!(
        service.audiobook_file(&bob, dune, 0),
        Err(format!("No such audiobook: {dune}"))
    );
    assert_eq!(
        service.audiobook_file(&ann, dune, 0),
        Err("This audiobook has not been downloaded".to_string())
    );

    let forged = call_as(&bob, &service, "audible_disconnect", json!({})).unwrap();
    assert_eq!(forged["titles"], 0);
    assert_eq!(titles(&ann, &service), ["Dune", "Emma"]);
    store.sync_remote(2, &shared, &[]).unwrap();
    assert_eq!(titles(&ann, &service), ["Dune", "Emma"]);
    assert_eq!(audible_status(&ann, &service)["titles"], 2);

    let admin = Caller::local();
    call_as(&admin, &service, "audible_disconnect", json!({})).unwrap();
    assert_eq!(titles(&ann, &service), ["Dune", "Emma"]);
}

fn audio_row(caller: &Caller, service: &Service, aid: i64) -> Value {
    call_as(
        caller,
        service,
        "list_books",
        json!({"query": {"scope": "audiobooks"}}),
    )
    .unwrap()
    .as_array()
    .unwrap()
    .iter()
    .find(|row| row["id"] == -aid)
    .unwrap()
    .clone()
}

#[test]
fn a_paired_audiobook_reads_and_writes_the_status_of_its_ebook() {
    let (dir, service) = hosted();
    let (ann, bob) = (member(1), member(2));
    let book = add_book(&service, "Dune.epub");
    let key = connect(&ann, &service, "ann@example.com")["accounts"][0]["key"]
        .as_str()
        .unwrap()
        .to_string();
    let store = shelfmark_audio::AudioStore::open(&dir.path().join("library")).unwrap();
    store
        .sync_remote(
            1,
            &key,
            &[remote("B000000001", "Dune"), remote("B000000002", "Emma")],
        )
        .unwrap();
    let (dune, emma) = (
        remote_id(&ann, &service, "Dune"),
        remote_id(&ann, &service, "Emma"),
    );
    let set = |caller: &Caller, id: i64, status: &str, rating: i64| {
        call_as(
            caller,
            &service,
            "set_book_status",
            json!({"id": id, "status": status, "rating": rating}),
        )
    };
    let status =
        |caller: &Caller, id: i64| call_as(caller, &service, "book_status", json!({"id": id}));

    assert_eq!(
        set(&ann, -emma, "reading", 6),
        Ok(json!({"status": "reading", "rating": 6}))
    );
    assert_eq!(audio_row(&ann, &service, emma)["status"], "reading");
    assert_eq!(
        status(&ann, -emma),
        Ok(json!({"status": "reading", "rating": 6}))
    );

    call_as(
        &Caller::local(),
        &service,
        "audio_link",
        json!({"audiobookId": dune, "bookId": book}),
    )
    .unwrap();
    assert_eq!(
        audio_row(&ann, &service, dune)["pairedBookId"],
        book,
        "the audiobook is paired"
    );
    assert_eq!(
        set(&ann, -dune, "read", 9),
        Ok(json!({"status": "read", "rating": 9}))
    );
    assert_eq!(
        status(&ann, book.as_i64().unwrap()),
        Ok(json!({"status": "read", "rating": 9}))
    );
    assert_eq!(
        status(&ann, -dune),
        Ok(json!({"status": "read", "rating": 9}))
    );
    let row = audio_row(&ann, &service, dune);
    assert_eq!(
        (&row["status"], &row["myRating"]),
        (&json!("read"), &json!(9))
    );
    assert_eq!(list_row(&ann, &service, &book)["status"], "read");

    set(&ann, book.as_i64().unwrap(), "reading", 4).unwrap();
    assert_eq!(audio_row(&ann, &service, dune)["status"], "reading");
    assert_eq!(
        status(&bob, book.as_i64().unwrap()),
        Ok(json!({"status": null, "rating": null}))
    );
    assert_eq!(
        status(&Caller::local(), book.as_i64().unwrap()),
        Ok(json!({"status": null, "rating": null}))
    );
}

#[test]
fn reading_data_is_refused_for_books_that_do_not_exist() {
    let (dir, service) = hosted();
    let (ann, bob) = (member(1), member(2));
    let book = add_book(&service, "Dune.epub");
    let key = connect(&ann, &service, "ann@example.com")["accounts"][0]["key"]
        .as_str()
        .unwrap()
        .to_string();
    let store = shelfmark_audio::AudioStore::open(&dir.path().join("library")).unwrap();
    store
        .sync_remote(1, &key, &[remote("B000000001", "Emma")])
        .unwrap();
    let emma = remote_id(&ann, &service, "Emma");
    let state = |id: i64, format: &str| json!({"state": {"bookId": id, "format": format, "position": "p", "progress": 0.5, "updated": ""}});
    let note = |id: i64| {
        json!({"annotation": {"id": "n", "bookId": id, "kind": "highlight", "position": "cfi",
            "text": "t", "note": "", "color": null, "chapter": null,
            "created": "2026-01-01T00:00:00Z", "updated": "2026-01-01T00:00:00Z"}})
    };
    let status = |id: i64| json!({"id": id, "status": "read", "rating": null});

    call_as(
        &ann,
        &service,
        "set_reading_state",
        state(book.as_i64().unwrap(), "epub"),
    )
    .unwrap();
    call_as(&ann, &service, "set_reading_state", state(-emma, "audio")).unwrap();
    call_as(&ann, &service, "save_annotation", note(-emma)).unwrap();
    call_as(&ann, &service, "set_book_status", status(-emma)).unwrap();

    let none = |id: i64| {
        format!(
            "No such {}: {}",
            if id < 0 { "audiobook" } else { "book" },
            id.abs()
        )
    };
    for id in [9999, -9999] {
        assert_eq!(
            call_as(&ann, &service, "set_reading_state", state(id, "epub")),
            Err(none(id))
        );
        assert_eq!(
            call_as(&ann, &service, "save_annotation", note(id)),
            Err(none(id))
        );
        assert_eq!(
            call_as(&ann, &service, "set_book_status", status(id)),
            Err(none(id))
        );
    }
    assert_eq!(
        call_as(&bob, &service, "set_reading_state", state(-emma, "audio")),
        Err(none(-emma))
    );
    assert_eq!(
        call_as(&bob, &service, "save_annotation", note(-emma)),
        Err(none(-emma))
    );
    assert_eq!(
        call_as(&bob, &service, "set_book_status", status(-emma)),
        Err(none(-emma))
    );
    assert!(call_as(&Caller::local(), &service, "set_book_status", status(-emma)).is_err());

    let long = "x".repeat(33);
    assert!(
        call_as(
            &ann,
            &service,
            "set_reading_state",
            state(book.as_i64().unwrap(), &long)
        )
        .unwrap_err()
        .contains("at most 32")
    );
    for args in [
        json!({"id": book, "status": "read"}),
        json!({"id": book, "rating": 5}),
        json!({"id": book}),
    ] {
        assert!(
            call_as(&ann, &service, "set_book_status", args)
                .unwrap_err()
                .contains("missing required key")
        );
    }
}

#[test]
fn removing_audiobooks_drops_the_reading_data_kept_under_their_ids() {
    let (dir, service) = hosted();
    let ann = member(1);
    let key = connect(&ann, &service, "ann@example.com")["accounts"][0]["key"]
        .as_str()
        .unwrap()
        .to_string();
    let store = shelfmark_audio::AudioStore::open(&dir.path().join("library")).unwrap();
    store
        .sync_remote(
            1,
            &key,
            &[remote("B000000001", "Dune"), remote("B000000002", "Emma")],
        )
        .unwrap();
    let (dune, emma) = (
        remote_id(&ann, &service, "Dune"),
        remote_id(&ann, &service, "Emma"),
    );
    for id in [dune, emma] {
        call_as(
            &ann,
            &service,
            "set_book_status",
            json!({"id": -id, "status": "read", "rating": 5}),
        )
        .unwrap();
        call_as(
            &ann,
            &service,
            "set_reading_state",
            json!({"state": {"bookId": -id, "format": "audio", "position": "1", "progress": 0.1, "updated": ""}}),
        )
        .unwrap();
    }
    assert_eq!(
        call_as(&ann, &service, "reading_progress", json!({}))
            .unwrap()
            .as_object()
            .unwrap()
            .len(),
        2
    );

    store
        .sync_remote(1, &key, &[remote("B000000002", "Emma")])
        .unwrap();
    call_as(&ann, &service, "audible_disconnect", json!({})).unwrap();
    assert_eq!(
        call_as(&ann, &service, "reading_progress", json!({})),
        Ok(json!({}))
    );
    assert_eq!(
        call_as(&ann, &service, "book_status", json!({"id": -emma})),
        Ok(json!({"status": null, "rating": null}))
    );
}

#[test]
fn forgetting_a_user_purges_their_synced_titles_reading_data_and_jobs() {
    let (dir, service) = hosted();
    let book = add_book(&service, "Dune.epub");
    let (ann, bob) = (member(1), member(2));
    let key = |status: Value| status["accounts"][0]["key"].as_str().unwrap().to_string();
    let ann_key = key(connect(&ann, &service, "ann@example.com"));
    let bob_key = key(connect(&bob, &service, "bob@example.com"));
    let store = shelfmark_audio::AudioStore::open(&dir.path().join("library")).unwrap();
    store
        .sync_remote(1, &ann_key, &[remote("B000000001", "Dune")])
        .unwrap();
    store
        .sync_remote(2, &bob_key, &[remote("B000000002", "Emma")])
        .unwrap();
    store
        .set_setting("audible_last_sync:1", Some("2026-01-01T00:00:00Z"))
        .unwrap();
    store
        .set_setting("audible_last_sync:2", Some("2026-01-02T00:00:00Z"))
        .unwrap();
    let dune = remote_id(&ann, &service, "Dune");
    let emma = remote_id(&bob, &service, "Emma");
    for (caller, id) in [
        (&ann, book.as_i64().unwrap()),
        (&ann, -dune),
        (&bob, book.as_i64().unwrap()),
        (&bob, -emma),
    ] {
        call_as(
            caller,
            &service,
            "set_book_status",
            json!({"id": id, "status": "read", "rating": 3}),
        )
        .unwrap();
        call_as(
            caller,
            &service,
            "set_reading_state",
            json!({"state": {"bookId": id, "format": "epub", "position": "p", "progress": 0.5, "updated": ""}}),
        )
        .unwrap();
        call_as(
            caller,
            &service,
            "save_annotation",
            json!({"annotation": {"id": format!("{}-{id}", caller.user), "bookId": id, "kind": "highlight",
                "position": "cfi", "text": "t", "note": "", "color": null, "chapter": null,
                "created": "2026-01-01T00:00:00Z", "updated": "2026-01-01T00:00:00Z"}}),
        )
        .unwrap();
    }

    service.forget_user(1).unwrap();

    assert_eq!(store.remote_count(1).unwrap(), 0);
    assert_eq!(store.remote_count(2).unwrap(), 1);
    assert_eq!(store.setting("audible_source:1").unwrap(), None);
    assert_eq!(store.setting("audible_last_sync:1").unwrap(), None);
    assert!(store.setting("audible_last_sync:2").unwrap().is_some());
    let ids = |caller: &Caller| {
        call_as(caller, &service, "reading_progress", json!({}))
            .unwrap()
            .as_object()
            .unwrap()
            .len()
    };
    assert_eq!(ids(&ann), 0);
    assert_eq!(ids(&bob), 2);
    assert_eq!(
        call_as(&ann, &service, "annotations", json!({"id": book})),
        Ok(json!([]))
    );
    assert_eq!(
        call_as(&ann, &service, "book_status", json!({"id": book})),
        Ok(json!({"status": null, "rating": null}))
    );
    assert_eq!(
        call_as(&bob, &service, "annotations", json!({"id": -emma}))
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        call_as(&bob, &service, "book_status", json!({"id": book})),
        Ok(json!({"status": "read", "rating": 3}))
    );
}

#[test]
fn cancelling_a_users_jobs_leaves_other_users_jobs_running() {
    let (dir, service) = with_library();
    let root = scan_root(&service, &dir);
    let (ann, bob) = (member(1), member(2));
    let start = |caller: &Caller| {
        let (tx, rx) = mpsc::channel();
        let (go, wait) = mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let id = service
            .start(
                caller,
                "audio_scan",
                json!({"rootIds": [root]}),
                move |event| {
                    let progress = matches!(event, crate::jobs::JobEvent::Progress { .. });
                    tx.send(serde_json::to_value(&event).unwrap()).unwrap();
                    if progress {
                        let _ = wait.lock().unwrap().recv();
                    }
                },
            )
            .unwrap();
        rx.recv_timeout(Duration::from_secs(30)).unwrap();
        (id, rx, go)
    };
    let (_, ann_rx, ann_go) = start(&ann);
    let (_, bob_rx, bob_go) = start(&bob);
    service.cancel_jobs(1);
    drop(ann_go);
    drop(bob_go);
    assert_eq!(events(&ann_rx), vec![json!({"event": "cancelled"})]);
    assert_eq!(events(&bob_rx).pop().unwrap()["event"], "done");
}

#[test]
fn reassigning_a_user_moves_their_reading_and_audible_state() {
    let (dir, service) = hosted();
    let book = add_book(&service, "Dune.epub");
    let local = Caller::local();
    let (admin, other) = (member(5), member(6));
    call_as(
        &local,
        &service,
        "set_reading_state",
        json!({"state": {"bookId": book, "format": "EPUB", "position": "p", "progress": 0.5, "updated": ""}}),
    )
    .unwrap();
    call_as(
        &local,
        &service,
        "set_book_status",
        json!({"id": book, "status": "read", "rating": 9}),
    )
    .unwrap();
    connect(&local, &service, "admin@example.com");
    let store = shelfmark_audio::AudioStore::open(&dir.path().join("library")).unwrap();
    store
        .set_setting("audible_last_sync", Some("2026-01-01T00:00:00Z"))
        .unwrap();

    service.reassign(0, admin.user).unwrap();

    let status = audible_status(&admin, &service);
    assert_eq!(status["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(status["imported"], true);
    assert_eq!(status["lastSync"], "2026-01-01T00:00:00Z");
    let config = dir.path().join("config");
    assert!(
        config
            .join("users")
            .join("5")
            .join("audible-accounts.json")
            .is_file()
    );
    assert!(!config.join("audible-accounts.json").exists());
    assert_eq!(audible_status(&local, &service)["accounts"], json!([]));
    assert_eq!(audible_status(&local, &service)["lastSync"], Value::Null);

    let state = call_as(&admin, &service, "reading_state", json!({"id": book})).unwrap();
    assert_eq!(state["progress"], 0.5);
    assert_eq!(
        call_as(&admin, &service, "book_status", json!({"id": book})),
        Ok(json!({"status": "read", "rating": 9}))
    );
    assert_eq!(
        call_as(&local, &service, "reading_state", json!({"id": book})),
        Ok(Value::Null)
    );

    let kept = audible_status(&admin, &service)["accounts"][0]["key"].clone();
    let theirs = connect(&other, &service, "other@example.com")["accounts"][0]["key"].clone();
    assert_ne!(kept, theirs);
    service.reassign(admin.user, other.user).unwrap();
    assert_eq!(
        audible_status(&other, &service)["accounts"][0]["key"],
        theirs
    );
    assert_eq!(audible_status(&admin, &service)["accounts"][0]["key"], kept);
    assert_eq!(
        call_as(&other, &service, "reading_state", json!({"id": book})).unwrap()["progress"],
        0.5
    );
    assert_eq!(
        call_as(&admin, &service, "reading_state", json!({"id": book})),
        Ok(Value::Null)
    );
}

#[derive(Default)]
struct Memory(Mutex<HashMap<i64, serde_json::Map<String, Value>>>);

impl PrefsStore for Memory {
    fn get(&self, user: i64) -> Result<Value, String> {
        let all = self.0.lock().unwrap();
        Ok(Value::Object(all.get(&user).cloned().unwrap_or_default()))
    }

    fn set(&self, user: i64, key: &str, value: Value) -> Result<(), String> {
        if key.is_empty() {
            return Err("A preference needs a name".into());
        }
        self.0
            .lock()
            .unwrap()
            .entry(user)
            .or_default()
            .insert(key.to_string(), value);
        Ok(())
    }
}

#[test]
fn preferences_need_a_store_and_belong_to_the_calling_user() {
    let unavailable = Err("Preferences are only available on a Shelfmark server".to_string());
    let (_dir, desktop) = service();
    assert_eq!(call(&desktop, "get_prefs", json!({})), unavailable);
    assert_eq!(
        call(
            &desktop,
            "set_prefs",
            json!({"key": "theme", "value": "dark"})
        ),
        unavailable
    );
    let (_dir, bare) = hosted();
    assert_eq!(
        call_as(&member(1), &bare, "get_prefs", json!({})),
        unavailable
    );
    assert_eq!(
        call_as(
            &member(1),
            &bare,
            "set_prefs",
            json!({"key": "a", "value": 1})
        ),
        unavailable
    );

    let (_dir, service) = hosted_with(Some(Arc::new(Memory::default())));
    let (ann, bob) = (member(1), member(2));
    assert_eq!(
        call_as(&ann, &service, "get_prefs", json!({})),
        Ok(json!({}))
    );
    assert_eq!(
        call_as(
            &ann,
            &service,
            "set_prefs",
            json!({"key": "theme", "value": {"mode": "dark"}})
        ),
        Ok(Value::Null)
    );
    call_as(
        &bob,
        &service,
        "set_prefs",
        json!({"key": "theme", "value": "light"}),
    )
    .unwrap();
    assert_eq!(
        call_as(&ann, &service, "get_prefs", json!({})),
        Ok(json!({"theme": {"mode": "dark"}}))
    );
    assert_eq!(
        call_as(&bob, &service, "get_prefs", json!({})),
        Ok(json!({"theme": "light"}))
    );
    assert_eq!(call(&service, "get_prefs", json!({})), Ok(json!({})));
    assert_eq!(
        call_as(&ann, &service, "set_prefs", json!({"key": "", "value": 1})),
        Err("A preference needs a name".to_string())
    );
    assert!(call_as(&ann, &service, "set_prefs", json!({"value": 1})).is_err());
}

fn found(key: &str, title: &str, author: &str) -> shelfmark_model::DiscoverItem {
    shelfmark_model::DiscoverItem {
        key: key.into(),
        title: title.into(),
        authors: vec![author.into()],
        ..Default::default()
    }
}

fn found_titles(items: &Value) -> Vec<&str> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect()
}

#[test]
fn a_discover_shelf_leaves_out_owned_and_hidden_books_and_shows_saved_ones() {
    let (_dir, service) = hosted();
    let book = add_book(&service, "Dune.epub");
    call(
        &service,
        "update_book",
        json!({"id": book, "patch": {"title": "Dune", "authors": ["Frank Herbert"]}}),
    )
    .unwrap();
    let shelf = [
        found("ol:OL1W", "Dune", "Frank Herbert"),
        found("ol:OL2W", "Dune Messiah", "Frank Herbert"),
        found("ol:OL3W", "Emma", "Jane Austen"),
        found("ol:OL4W", "Persuasion", "Jane Austen"),
        found("ol:OL2W", "Dune Messiah", "Frank Herbert"),
    ];
    crate::discover::seed(&service.state, "ol-trending", &shelf, Duration::from_secs(60));
    let ann = member(1);
    let ben = member(2);
    let load = |caller: &Caller| {
        call_as(caller, &service, "discover_shelf", json!({"id": "trending", "country": "ch"})).unwrap()
    };

    let fresh = load(&ann);
    assert_eq!(found_titles(&fresh), ["Dune Messiah", "Emma", "Persuasion"]);
    assert_eq!(fresh[0]["mark"], Value::Null);
    assert_eq!(fresh[0]["links"][0]["url"], "https://openlibrary.org/works/OL2W");
    assert_eq!(fresh[0]["links"][1]["label"], "Audible");
    assert!(fresh[0]["links"][1]["url"].as_str().unwrap().starts_with("https://www.audible.de/"));

    let mark = |caller: &Caller, item: &Value, mark: Value| {
        call_as(caller, &service, "wishlist_set", json!({"item": item, "mark": mark}))
    };
    mark(&ann, &fresh[0], json!("want")).unwrap();
    mark(&ann, &fresh[1], json!("hidden")).unwrap();
    let marked = load(&ann);
    assert_eq!(found_titles(&marked), ["Dune Messiah", "Persuasion"]);
    assert_eq!(marked[0]["mark"], "want");
    assert_eq!(found_titles(&load(&ben)), ["Dune Messiah", "Emma", "Persuasion"]);

    let list = call_as(&ann, &service, "wishlist", json!({"country": "us"})).unwrap();
    assert_eq!(found_titles(&list), ["Emma", "Dune Messiah"]);
    assert_eq!((&list[0]["mark"], &list[1]["mark"]), (&json!("hidden"), &json!("want")));
    assert_eq!(list[1]["links"][0]["url"], "https://openlibrary.org/works/OL2W");
    assert_eq!(list[1]["owned"], Value::Null);
    assert_eq!(call_as(&ben, &service, "wishlist", json!({})).unwrap(), json!([]));

    mark(&ann, &fresh[1], Value::Null).unwrap();
    assert_eq!(found_titles(&load(&ann)), ["Dune Messiah", "Emma", "Persuasion"]);
    assert!(mark(&ann, &fresh[1], json!("someday")).is_err());
    assert!(
        call_as(&ann, &service, "wishlist_set", json!({"item": fresh[1]}))
            .unwrap_err()
            .contains("missing required key mark")
    );

    mark(&ann, &json!(found("ol:OL1W", "Dune", "Frank Herbert")), json!("want")).unwrap();
    let list = call_as(&ann, &service, "wishlist", json!({})).unwrap();
    assert_eq!(list[0]["owned"], book);

    let unknown = call_as(&ann, &service, "discover_shelf", json!({"id": "nope", "country": null}));
    assert_eq!(unknown, Err("Unknown list: nope".to_string()));
}

#[test]
fn discover_lists_and_countries_need_no_library_but_shelves_do() {
    let (_dir, service) = service();
    let shelves = call(&service, "discover_shelves", json!({"scope": "audiobooks", "country": "gb"})).unwrap();
    assert_eq!(shelves[0]["id"], "audible-best");
    assert_eq!(shelves[0]["reason"], "Bestsellers on audible.co.uk");
    assert_eq!(shelves[0]["group"], "popular");
    assert_eq!(call(&service, "discover_shelves", json!({})).unwrap().as_array().unwrap().len(), 6);
    let countries = call(&service, "discover_countries", json!({})).unwrap();
    assert!(countries.as_array().unwrap().contains(&json!({"code": "ch", "name": "Switzerland"})));

    let no_library = Err("No library is open".to_string());
    assert_eq!(call(&service, "discover_shelf", json!({"id": "trending"})), no_library);
    assert_eq!(call(&service, "wishlist", json!({})), no_library);
    assert_eq!(call(&service, "discover_description", json!({"key": "apple:1"})), Ok(Value::Null));
    assert_eq!(call(&service, "discover_description", json!({"key": "ol:../x"})), Ok(Value::Null));
}

fn shelf_ids(caller: &Caller, service: &Service, scope: &str) -> Vec<String> {
    call_as(caller, service, "discover_shelves", json!({"scope": scope, "country": "ch"}))
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn personal_shelves_come_from_the_callers_books_and_leave_out_what_they_own() {
    use shelfmark_model::DiscoverItem;

    let (_dir, service) = hosted();
    let state = &service.state;
    let patch = |name: &str, patch: Value| {
        let id = add_book(&service, name);
        call(&service, "update_book", json!({"id": id, "patch": patch})).unwrap();
        id
    };
    let author = json!(["Ann Author"]);
    let one = patch(
        "one.epub",
        json!({"title": "Saga One", "authors": author, "series": "Saga", "seriesIndex": 1.0, "tags": ["Fantasy", "Thin"]}),
    );
    patch(
        "two.epub",
        json!({"title": "Saga Two: The Middle", "authors": author, "series": "Saga", "seriesIndex": 2.0, "tags": ["Fantasy"]}),
    );
    let ann = member(1);
    let ben = member(2);
    call_as(&ann, &service, "set_book_status", json!({"id": one, "status": "read", "rating": 10})).unwrap();

    let liked = format!("liked:{one}");
    assert_eq!(
        shelf_ids(&ann, &service, "ebooks"),
        [
            "series", liked.as_str(), "authors", "new-releases", "tag:Fantasy", "tag:Thin", "trending", "apple-ebooks",
            "awards", "free-classics"
        ]
    );
    assert_eq!(
        shelf_ids(&ben, &service, "ebooks"),
        ["series", "authors", "new-releases", "tag:Fantasy", "tag:Thin", "trending", "apple-ebooks", "awards", "free-classics"]
    );
    assert_eq!(shelf_ids(&ann, &service, "audiobooks"), ["audible-best", "apple-audiobooks"]);
    let shelves = call_as(&ann, &service, "discover_shelves", json!({"scope": "ebooks"})).unwrap();
    assert_eq!(shelves[1]["title"], "Because you liked Saga One");
    assert_eq!(shelves[1]["group"], "forYou");
    assert_eq!(shelves[2]["reason"], "Ann Author");

    let heard = |asin: &str, title: &str| DiscoverItem {
        kind: shelfmark_model::EntryKind::Audiobook,
        asin: Some(asin.into()),
        ..found(&format!("audible:{asin}"), title, "Ann Author")
    };
    let dated = |asin: &str, title: &str, year: i32, author: &str, language: &str| DiscoverItem {
        year: Some(year),
        authors: vec![author.into()],
        language: Some(language.into()),
        ..heard(asin, title)
    };
    let week = Duration::from_secs(60);
    let seed = crate::discover::seed::<Vec<DiscoverItem>>;
    crate::discover::seed(state, "audible-find-de-saga two-ann author", &Some("B00SAGA002"), week);
    seed(
        state,
        "audible-sims-de-B00SAGA002-next",
        &vec![heard("B00SAGA002", "Saga Two"), heard("B00SAGA003", "Saga Three"), heard("B00SAGA004", "Saga Four")],
        week,
    );
    crate::discover::seed(state, "audible-find-de-saga one-ann author", &Some("B00SAGA001"), week);
    seed(
        state,
        "audible-sims-de-B00SAGA001-alike",
        &vec![heard("B00SAGA002", "Saga Two"), heard("B00OTHER01", "Another Tale")],
        week,
    );
    let by_ann = r#"author:"Ann Author" language:(ger OR eng)"#;
    seed(
        state,
        &format!("ol-search-most-read-{by_ann}"),
        &vec![found("ol:OL1W", "Saga One", "Ann Author"), found("ol:OL5W", "Standalone", "Ann Author")],
        week,
    );
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() / 86_400;
    let year = 1970 + (days as f64 / 365.2425) as i32;
    seed(
        state,
        "audible-new-de-ann author",
        &vec![
            dated("B00NEW0001", "Out Next Year", year + 1, "Ann Author", "german"),
            dated("B00NEW0002", "Brand New", year, "Ann Author, Tom Translator", "english"),
            dated("B00NEW0003", "Brand New (Dramatized)", year, "Ann Author", "english"),
            dated("B00NEW0004", "Nueva", year, "Ann Author", "spanish"),
            dated("B00NEW0005", "By Someone Else", year, "Ann Other", "english"),
            dated("B00NEW0006", "Last Year", year - 1, "Ann Author", "english"),
            dated("B00NEW0007", "Long Ago", year - 2, "Ann Author", "english"),
        ],
        week,
    );
    let fantasy: Vec<DiscoverItem> = (20..26)
        .map(|n| found(&format!("ol:OL{n}W"), &format!("Fantasy {n}"), "Someone"))
        .collect();
    seed(state, r#"ol-search-most-read-subject:"Fantasy" language:(ger OR eng)"#, &fantasy, week);
    seed(state, r#"ol-search-most-read-subject:"Thin" language:(ger OR eng)"#, &fantasy[..4].to_vec(), week);

    let load = |caller: &Caller, id: &str| {
        call_as(caller, &service, "discover_shelf", json!({"id": id, "scope": "ebooks", "country": "ch"}))
    };
    let next = load(&ann, "series").unwrap();
    assert_eq!(found_titles(&next), ["Saga Three"]);
    assert_eq!(next[0]["links"][1]["url"], "https://www.audible.de/pd/B00SAGA003");
    assert_eq!(found_titles(&load(&ann, &liked).unwrap()), ["Another Tale"]);
    assert_eq!(found_titles(&load(&ann, "authors").unwrap()), ["Standalone"]);
    assert_eq!(
        found_titles(&load(&ann, "new-releases").unwrap()),
        ["Out Next Year", "Brand New", "Last Year"]
    );
    assert_eq!(load(&ann, "tag:Fantasy").unwrap().as_array().unwrap().len(), 6);
    assert_eq!(load(&ann, "tag:Thin").unwrap(), json!([]));

    call_as(&ann, &service, "wishlist_set", json!({"item": next[0], "mark": "hidden"})).unwrap();
    assert_eq!(load(&ann, "series").unwrap(), json!([]));
    assert_eq!(found_titles(&load(&ben, "series").unwrap()), ["Saga Three"]);

    assert_eq!(load(&ann, "tag:Elsewhere"), Err("Unknown list: tag:Elsewhere".to_string()));
    assert_eq!(load(&ann, "liked:999"), Err("Unknown list: liked:999".to_string()));
    assert_eq!(load(&ann, "liked:x"), Err("Unknown list: liked:x".to_string()));
}

#[test]
fn the_catalog_is_searched_and_free_books_are_added_by_admins_only() {
    use shelfmark_model::DiscoverItem;

    let (_dir, service) = hosted();
    let state = &service.state;
    let book = add_book(&service, "Dune.epub");
    call(&service, "update_book", json!({"id": book, "patch": {"title": "Dune", "authors": ["Frank Herbert"]}})).unwrap();
    let ann = member(1);
    let fresh = Duration::from_secs(60);
    let free = DiscoverItem {
        gutenberg_id: Some(158),
        ..found("gutenberg:158", "Emma", "Jane Austen")
    };
    let heard = DiscoverItem {
        kind: shelfmark_model::EntryKind::Audiobook,
        asin: Some("B00DUNE001".into()),
        ..found("audible:B00DUNE001", "Dune", "Frank Herbert")
    };
    let works = vec![found("ol:OL1W", "Dune", "Frank Herbert"), found("ol:OL2W", "Dune Messiah", "Frank Herbert")];
    crate::discover::seed(state, "ol-find-dune herbert", &works, fresh);
    crate::discover::seed(state, "gutenberg-find-dune herbert", &vec![free.clone()], fresh);
    crate::discover::seed(state, "audible-keywords-de-dune herbert", &vec![heard], fresh);

    let search = |scope: &str| {
        call_as(&ann, &service, "discover_search", json!({"text": "  Dune   HERBERT ", "scope": scope, "country": "ch"})).unwrap()
    };
    let all = search("all");
    assert_eq!(found_titles(&all), ["Dune", "Emma", "Dune Messiah"]);
    assert_eq!(all[0]["key"], "ol:OL1W");
    assert_eq!(all[0]["owned"], book);
    assert_eq!(all[2]["owned"], Value::Null);
    assert_eq!(all[1]["gutenbergId"], 158);
    assert_eq!(all[1]["links"][0]["url"], "https://www.gutenberg.org/ebooks/158");
    assert_eq!(found_titles(&search("ebooks")), ["Dune", "Emma", "Dune Messiah"]);
    let audio = search("audiobooks");
    assert_eq!(found_titles(&audio), ["Dune"]);
    assert_eq!(audio[0]["owned"], Value::Null);

    call_as(&ann, &service, "wishlist_set", json!({"item": all[2], "mark": "hidden"})).unwrap();
    call_as(&ann, &service, "wishlist_set", json!({"item": all[1], "mark": "want"})).unwrap();
    let again = search("ebooks");
    assert_eq!((&again[2]["mark"], &again[1]["mark"]), (&json!("hidden"), &json!("want")));
    let saved = call_as(&ann, &service, "wishlist", json!({})).unwrap();
    assert_eq!(saved[0]["gutenbergId"], 158);

    let short = call_as(&ann, &service, "discover_search", json!({"text": " d ", "scope": "all"}));
    assert_eq!(short, Ok(json!([])));

    let faust = DiscoverItem {
        gutenberg_id: Some(2229),
        ..found("gutenberg:2229", "Faust", "Johann Wolfgang von Goethe")
    };
    crate::discover::seed(state, "gutenberg-popular-de", &vec![faust], fresh);
    crate::discover::seed(state, "gutenberg-popular-en", &vec![free], fresh);
    let mut winners = vec![works[0].clone()];
    winners.extend((0..50).map(|n| found(&format!("ol:OL9{n}W"), &format!("Winner {n}"), "A Writer")));
    crate::discover::seed(state, "wikidata-awards", &winners, fresh);
    let shelf = |id: &str| call_as(&ann, &service, "discover_shelf", json!({"id": id, "country": "ch"})).unwrap();
    assert_eq!(found_titles(&shelf("free-classics")), ["Faust", "Emma"]);
    let awards = shelf("awards");
    assert_eq!(awards.as_array().unwrap().len(), 40);
    assert_eq!(awards[0]["title"], "Winner 0");

    let refused = call_as(&ann, &service, "discover_add", json!({"gutenbergId": 1342}));
    assert_eq!(refused, Err(crate::policy::NEEDS_ADMIN.to_string()));
    assert!(call(&service, "discover_add", json!({"gutenbergId": "https://example.org/x.epub"})).is_err());
    assert!(call(&service, "discover_add", json!({"gutenbergId": -1})).is_err());
    assert!(call(&service, "discover_add", json!({})).is_err());
}

fn rename_files(service: &Service, kind: &str, check: bool) -> Value {
    let (tx, rx) = mpsc::channel();
    service
        .start(
            &Caller::local(),
            "rename_files",
            json!({"kind": kind, "check": check}),
            move |event| tx.send(serde_json::to_value(&event).unwrap()).unwrap(),
        )
        .unwrap();
    events(&rx).pop().unwrap()["result"].clone()
}

#[test]
fn ebook_names_follow_the_template_and_old_files_are_renamed_on_request() {
    let (dir, service) = hosted();
    add_book(&service, "Dune - Frank Herbert.epub");
    let library = dir.path().join("library");
    let old = service.book_file(1, "EPUB").unwrap().0;
    let naming = |kind: &str, template: Value| {
        call(&service, "naming_set", json!({"kind": kind, "template": template}))
    };
    let none = json!({"ebooks": null, "audiobooks": null});
    assert_eq!(call(&service, "naming", json!({})), Ok(none.clone()));

    let template = "{author_sort}/{title} ({id})/{title}";
    let preview = |template: &str| {
        call(&service, "naming_preview", json!({"kind": "ebooks", "template": template})).unwrap()
    };
    let shown = preview(template);
    assert_eq!(shown["problem"], Value::Null);
    let to = shown["samples"][0]["to"].as_str().unwrap().to_string();
    assert!(old.ends_with(shown["samples"][0]["from"].as_str().unwrap()));
    assert!(preview("{author}/{title}")["problem"].as_str().unwrap().contains("calibre"));
    assert!(naming("ebooks", json!("{author}/{title}")).is_err());
    assert!(call(&service, "naming_set", json!({"kind": "ebooks"})).is_err());

    let saved = naming("ebooks", json!(template)).unwrap();
    assert_eq!(saved["ebooks"], template);
    let check = rename_files(&service, "ebooks", true);
    assert_eq!((&check["total"], &check["renamed"]), (&json!(1), &json!(1)));
    assert!(old.is_file());
    let done = rename_files(&service, "ebooks", false);
    assert_eq!((&done["renamed"], &done["skipped"]), (&json!(1), &json!(0)));
    assert!(!old.exists());
    assert_eq!(service.book_file(1, "EPUB").unwrap().0, library.join(&to));

    add_book(&service, "Emma - Jane Austen.epub");
    let emma = service.book_file(2, "EPUB").unwrap().0;
    assert_eq!(rename_files(&service, "ebooks", true)["renamed"], 0, "{emma:?}");

    assert_eq!(naming("ebooks", Value::Null), Ok(none));
    rename_files(&service, "ebooks", false);
    assert_eq!(service.book_file(1, "EPUB").unwrap().0, old);
}

#[test]
fn ebook_names_are_still_used_after_a_restart() {
    let (dir, service) = with_library();
    let set = json!({"kind": "ebooks", "template": "{title}/{title} ({id})/{title}"});
    call(&service, "naming_set", set).unwrap();
    let again = Service::new(&dir.path().join("config2"), &dir.path().join("cache2"));
    let library = dir.path().join("library");
    call(&again, "open_library", json!({"path": library})).unwrap();
    let book = dir.path().join("Dune - Frank Herbert.epub");
    std::fs::write(&book, b"not a book").unwrap();
    call(&again, "add_books", json!({"paths": [book]})).unwrap();
    let path = again.book_file(1, "EPUB").unwrap().0;
    let path = path.strip_prefix(&library).unwrap().to_str().unwrap().replace('\\', "/");
    let parts: Vec<&str> = path.split('/').collect();
    assert_eq!(parts[1], format!("{} (1)", parts[0]));
    assert_eq!(parts[2], format!("{}.epub", parts[0]));
}

#[test]
fn audiobook_names_are_used_where_a_location_asks_for_them() {
    let (dir, service) = hosted();
    let books = dir.path().join("media").join("audiobooks");
    let write = |folder: &str, title: &str| {
        let file = books.join(folder).join("file.mp3");
        std::fs::create_dir_all(books.join(folder)).unwrap();
        let bytes = audio_gen::Mp3::new(10)
            .text(b"TIT2", title)
            .text(b"TPE1", "Jane Austen")
            .build();
        std::fs::write(&file, bytes).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(600);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(old)
            .unwrap();
        std::fs::File::open(books.join(folder)).unwrap().set_modified(old).unwrap();
    };
    write("a", "Emma");
    let root = call(
        &service,
        "audio_add_root",
        json!({"path": books, "inLibrary": false}),
    )
    .unwrap();
    assert_eq!(root.get("rename"), None);
    let scan = || {
        let (tx, rx) = mpsc::channel();
        service
            .start(&Caller::local(), "audio_scan", json!({}), move |event| {
                tx.send(serde_json::to_value(&event).unwrap()).unwrap();
            })
            .unwrap();
        events(&rx).pop().unwrap()["result"].clone()
    };
    assert_eq!(scan().get("renamed"), None);

    let set = json!({"kind": "audiobooks", "template": "{author}/{title}/{title}"});
    call(&service, "naming_set", set).unwrap();
    let start = |check: bool| {
        let args = json!({"kind": "audiobooks", "check": check});
        service.start(&Caller::local(), "rename_files", args, |_| {})
    };
    assert!(start(true).unwrap_err().contains("No audiobook location"));
    assert_eq!(scan().get("renamed"), None);

    let on = json!({"id": root["id"], "patch": {"rename": true}});
    assert_eq!(call(&service, "audio_update_root", on).unwrap()["rename"], true);
    let check = rename_files(&service, "audiobooks", true);
    assert_eq!(
        check["files"],
        json!([{"title": "Emma", "from": "a/file.mp3", "to": "Jane Austen/Emma/Emma.mp3"}])
    );
    assert!(books.join("a/file.mp3").is_file());
    assert_eq!(rename_files(&service, "audiobooks", false)["renamed"], 1);
    assert!(books.join("Jane Austen/Emma/Emma.mp3").is_file());

    write("b", "Persuasion");
    let scanned = scan();
    assert_eq!((&scanned["added"], &scanned["renamed"]), (&json!(1), &json!(1)));
    assert!(books.join("Jane Austen/Persuasion/Persuasion.mp3").is_file());
    assert_eq!(scan()["missing"], 0);
}
