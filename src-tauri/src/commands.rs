use serde_json::Value;
use serde_json::value::RawValue;
use shelfmark_app::jobs::JobEvent;
use shelfmark_app::{Caller, Service};
use shelfmark_model::{AudiobookId, BookId};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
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
