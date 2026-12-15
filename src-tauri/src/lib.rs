mod account;
mod db;
#[cfg(desktop)]
pub mod mcp;
mod sync;
mod token_store;

use std::sync::Mutex;
use tauri::Manager;

/// Runs blocking ureq/SQLite work off Tauri's async worker threads.
pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(db::err)?
}

/// Fetch an iCalendar feed (e.g. Google Calendar's "secret address in iCal
/// format") server-side, since the WebView's CORS policy blocks it.
#[tauri::command]
async fn fetch_ics(url: String) -> Result<String, String> {
    if !url.starts_with("https://") {
        return Err("URL must start with https://".into());
    }
    blocking(move || {
        ureq::get(&url)
            .timeout(std::time::Duration::from_secs(30))
            .call()
            .map_err(db::err)?
            .into_string()
            .map_err(db::err)
    })
    .await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init());
    // The QR scanner for cross-device sign-in. The crate is `#![cfg(mobile)]`
    // — it has no desktop half at all — and its capability lives in
    // `capabilities/mobile.json` for the same reason.
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let conn = db::open(&dir.join("albas.db"))?;
            app.manage(db::Db(Mutex::new(conn)));
            app.manage(account::AuthFlow::default());
            // wry doesn't turn this on for WebKitGTK, so mouse-wheel scrolling
            // defaults to jumping by discrete steps instead of interpolating —
            // felt as jittery, "chunky" scrolling everywhere in the app.
            #[cfg(target_os = "linux")]
            if let Some(window) = app.get_webview_window("main") {
                use webkit2gtk::WebViewExt;
                let _ = window.with_webview(|webview| {
                    if let Some(settings) = webview.inner().settings() {
                        use webkit2gtk::SettingsExt;
                        settings.set_enable_smooth_scrolling(true);
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            db::load_state,
            db::external_changes,
            db::save_seed,
            db::delete_seed,
            db::set_done,
            db::save_list,
            db::delete_list,
            db::save_tag,
            db::delete_tag,
            db::delete_all,
            db::set_setting,
            sync::sync_now,
            sync::sync_status,
            db::load_shared,
            account::app_signin_start,
            account::app_signin_poll,
            account::app_signin_cancel,
            account::app_signin_attach,
            account::app_session_claim,
            account::app_session_offer,
            account::account_register_password,
            account::account_login_password,
            account::sync_api,
            account::sync_sign_out,
            account::sync_connect_token,
            account::account_export,
            fetch_ics,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
