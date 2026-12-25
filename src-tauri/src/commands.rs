use serde_json::Value;
use serde_json::value::RawValue;
use shelfmark_app::jobs::JobEvent;
use shelfmark_app::{Caller, Service};
use shelfmark_model::{AudiobookId, BookId};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tauri::webview::{NewWindowResponse, WebviewWindowBuilder};
use tauri::{AppHandle, Manager, State, Url, WebviewUrl, WindowEvent};
use tauri_plugin_opener::OpenerExt;

type R<T> = Result<T, String>;

fn e(err: impl std::fmt::Display) -> String {
    err.to_string()
}

#[tauri::command]
pub async fn rpc(service: State<'_, Service>, op: String, args: Value) -> R<Box<RawValue>> {
    service.call(&Caller::local(), &op, args).await
}

#[tauri::command(async)]
pub fn rpc_job(
    service: State<Service>,
    op: String,
    args: Value,
    on_event: Channel<JobEvent>,
) -> R<u64> {
    service.start(&Caller::local(), &op, args, move |event| {
        let _ = on_event.send(event);
    })
}

#[tauri::command(async)]
pub fn show_in_folder(app: AppHandle, service: State<Service>, id: BookId) -> R<()> {
    let target = service.book_location(id)?;
    app.opener().reveal_item_in_dir(target).map_err(e)
}

#[tauri::command(async)]
pub fn open_externally(
    app: AppHandle,
    service: State<Service>,
    id: BookId,
    format: String,
) -> R<()> {
    let (path, _) = service.book_file(id, &format)?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(e)
}

#[tauri::command(async)]
pub fn audio_issue_reveal(
    app: AppHandle,
    service: State<Service>,
    root_id: i64,
    path: String,
) -> R<()> {
    let full = service.audio_issue_file(root_id, &path)?;
    app.opener().reveal_item_in_dir(full).map_err(e)
}

#[tauri::command(async)]
pub fn audio_show_in_folder(app: AppHandle, service: State<Service>, id: AudiobookId) -> R<()> {
    let paths = service.audiobook_files(id)?;
    app.opener().reveal_item_in_dir(&paths[0]).map_err(e)
}

#[tauri::command(async)]
pub fn audio_open(app: AppHandle, service: State<Service>, id: AudiobookId) -> R<()> {
    let paths = service.audiobook_files(id)?;
    let target = if paths.len() == 1 {
        paths[0].clone()
    } else {
        let dir = service.cache_dir().join("playlists");
        std::fs::create_dir_all(&dir).map_err(e)?;
        let list = dir.join(format!("audiobook-{id}.m3u8"));
        let body: String = paths.iter().map(|p| format!("{}\n", p.display())).collect();
        std::fs::write(&list, format!("#EXTM3U\n{body}")).map_err(e)?;
        list
    };
    app.opener()
        .open_path(target.to_string_lossy(), None::<&str>)
        .map_err(e)
}

#[tauri::command]
pub fn is_portable() -> bool {
    option_env!("SHELFMARK_PORTABLE").is_some()
}

#[tauri::command]
pub fn restart(app: AppHandle) {
    app.restart()
}

const SIGN_IN_LABEL: &str = "audible-login";
const MARKET_TLDS: [&str; 11] = [
    "com", "co.uk", "de", "fr", "ca", "com.au", "it", "es", "in", "co.jp", "com.br",
];
const SIGN_IN_USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Mobile Safari/537.36";

fn site_url(raw: &str, site: &str) -> R<(Url, String)> {
    let url = Url::parse(raw).map_err(|_| "That is not a valid sign-in address".to_string())?;
    let host = url.host_str().unwrap_or_default();
    let tld = host
        .strip_prefix(&format!("www.{site}."))
        .unwrap_or_default()
        .to_string();
    if url.scheme() != "https" || !MARKET_TLDS.contains(&tld.as_str()) || url.port().is_some() {
        return Err("The sign-in address is not an Amazon address".into());
    }
    Ok((url, tld))
}

#[tauri::command]
pub async fn audible_sign_in_window(
    app: AppHandle,
    url: String,
    landing: String,
) -> R<Option<String>> {
    let (start, market) = site_url(&url, "amazon")?;
    let (landing, landing_market) = site_url(&landing, "audible")?;
    if market != landing_market {
        return Err("The sign-in address does not match the return address".into());
    }
    if let Some(open) = app.get_webview_window(SIGN_IN_LABEL) {
        if open.is_visible().unwrap_or(false) {
            let _ = open.set_focus();
            return Err("A sign-in window is already open".into());
        }
        let _ = open.destroy();
    }

    let (tx, rx) = channel::<Option<String>>();
    let tx: Arc<Mutex<Option<Sender<Option<String>>>>> = Arc::new(Mutex::new(Some(tx)));
    let finish = {
        let tx = tx.clone();
        move |result: Option<String>| {
            if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
                let _ = tx.send(result);
            }
        }
    };

    let hit = {
        let finish = finish.clone();
        move |next: &Url| {
            let reached = next.scheme() == landing.scheme()
                && next.host_str() == landing.host_str()
                && next.path() == landing.path();
            if reached {
                finish(Some(next.to_string()));
            }
            !reached
        }
    };

    let mut builder = WebviewWindowBuilder::new(&app, SIGN_IN_LABEL, WebviewUrl::External(start))
        .title("Sign in to Audible")
        .inner_size(480.0, 760.0)
        .min_inner_size(380.0, 560.0)
        .center()
        .incognito(true)
        .user_agent(SIGN_IN_USER_AGENT)
        .on_navigation(hit)
        .on_new_window(|_, _| NewWindowResponse::Deny);
    if let Some(main) = app.get_webview_window("main") {
        builder = builder.parent(&main).map_err(e)?;
    }
    let window = builder.build().map_err(|_| {
        "The sign-in window could not be opened. Close any open sign-in window and try again."
            .to_string()
    })?;
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            finish(None);
        }
    });

    let result = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .map_err(e)?;
    let _ = window.destroy();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::site_url;

    #[test]
    fn only_known_marketplaces_are_accepted() {
        for tld in ["com", "co.uk", "de", "co.jp", "com.br"] {
            let url = format!("https://www.amazon.{tld}/ap/signin");
            assert_eq!(site_url(&url, "amazon").unwrap().1, tld);
        }
        for bad in [
            "https://www.amazon.evil.com/ap/signin",
            "https://www.amazon.com.evil.com/ap/signin",
            "https://www.amazon./ap/signin",
            "http://www.amazon.com/ap/signin",
            "https://www.amazon.com:8443/ap/signin",
        ] {
            assert!(site_url(bad, "amazon").is_err(), "{bad}");
        }
        assert!(site_url("https://www.audible.de/ap/maplanding", "audible").is_ok());
    }
}
