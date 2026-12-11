mod commands;
mod protocols;

use shelfmark_app::Service;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("cover", protocols::cover)
        .register_asynchronous_uri_scheme_protocol("bookfile", protocols::bookfile)
        .register_asynchronous_uri_scheme_protocol("audiofile", protocols::audiofile)
        .setup(|app| {
            let service = Service::new(&app.path().app_config_dir()?, &app.path().app_cache_dir()?);
            app.manage(service);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::rpc,
            commands::rpc_job,
            commands::show_in_folder,
            commands::open_externally,
            commands::audio_issue_reveal,
            commands::audio_show_in_folder,
            commands::audio_open,
            commands::is_portable,
            commands::restart,
            commands::audible_sign_in_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
