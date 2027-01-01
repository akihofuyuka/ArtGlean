#[cfg(target_os = "android")]
pub mod android_plugin;
pub mod auth;
pub mod commands;
pub mod downloader;
pub mod error;
pub mod models;
pub mod net;
pub mod paths;
pub mod platforms;
pub mod proxy;
pub mod state;
pub mod storage;
pub mod sync;

use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

#[cfg(desktop)]
use crate::error::AppError;
use crate::error::AppResult;
use crate::paths::AppDirectories;
use crate::state::AppState;

/// Opens (or focuses) a standalone native "About" window on desktop.
/// Returns `false` on mobile so the frontend opens the full-screen About subpage instead.
#[tauri::command]
async fn open_about_window(app: tauri::AppHandle) -> AppResult<bool> {
    #[cfg(desktop)]
    {
        if let Some(existing) = app.get_webview_window("about") {
            let _ = existing.unminimize();
            let _ = existing.show();
            let _ = existing.set_focus();
            return Ok(true);
        }

        let dirs = AppDirectories::resolve(&app);
        let _ = std::fs::create_dir_all(&dirs.main_webview_dir);
        WebviewWindowBuilder::new(&app, "about", WebviewUrl::App("index.html?view=about".into()))
            .title("关于 ArtGlean")
            .inner_size(430.0, 620.0)
            .min_inner_size(360.0, 500.0)
            .center()
            .resizable(true)
            .data_directory(dirs.main_webview_dir)
            .build()
            .map_err(|e| AppError::Internal {
                detail: format!("打开关于窗口失败: {e}"),
            })?;
        Ok(true)
    }
    #[cfg(not(desktop))]
    {
        let _ = app;
        Ok(false)
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol(
            proxy::IMAGE_PROXY_SCHEME,
            proxy::handle_image_protocol_request,
        );

    #[cfg(target_os = "android")]
    let builder = builder.plugin(android_plugin::init());

    builder
        .setup(|app| {
            let dirs = AppDirectories::resolve(app.handle());
            #[cfg(desktop)]
            let main_webview_dir = dirs.main_webview_dir.clone();
            let state = AppState::initialize(dirs)?;

            // Silently refresh X GraphQL remote config on startup only when the user
            // explicitly configured a custom remote subscription URL.
            if let Some(remote_url) = state.x_config().current().remote_url {
                let http = state.http();
                let x_config = state.x_config().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = x_config.refresh_from_remote(&http, &remote_url).await;
                });
            }

            app.manage(state);

            // Create the main window programmatically with a portable WebView2 data directory
            // on desktop so nothing is written into Windows AppData / LocalAppData.
            #[cfg(desktop)]
            {
                let _ = std::fs::create_dir_all(&main_webview_dir);
                WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                    .title("ArtGlean")
                    .inner_size(1120.0, 760.0)
                    .min_inner_size(380.0, 640.0)
                    .resizable(true)
                    .data_directory(main_webview_dir)
                    .build()?;
            }
            #[cfg(not(desktop))]
            {
                WebviewWindowBuilder::new(app, "main", WebviewUrl::default()).build()?;
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Phase 1: protocol, X config, proxy
            commands::feed::fetch_bilibili_feed,
            commands::feed::fetch_x_feed,
            commands::feed::get_x_graphql_config,
            commands::feed::refresh_x_graphql_config,
            commands::feed::set_x_graphql_override,
            commands::feed::clear_x_graphql_override,
            commands::feed::get_proxy_config,
            commands::feed::set_proxy_config,
            // Phase 2: accounts, WebView login capture, verification, image proxy
            commands::auth::get_account_statuses,
            commands::auth::open_login_webview_cmd,
            commands::auth::capture_login_webview_cmd,
            commands::auth::save_manual_cookie,
            commands::auth::verify_account,
            commands::auth::logout_account,
            commands::auth::get_image_proxy_origin,
            commands::auth::generate_bilibili_qr_cmd,
            commands::auth::poll_bilibili_qr_cmd,
            commands::auth::open_bilibili_app_auth_cmd,
            // Phase 3: artist subscriptions, deduplication, concurrent original downloader
            commands::artists::list_artists,
            commands::artists::list_artist_groups,
            commands::artists::add_artist,
            commands::artists::update_artist,
            commands::artists::update_artist_filter_rules,
            commands::artists::delete_artist,
            commands::artists::export_artists_json,
            commands::artists::import_artists_json,
            commands::downloads::enqueue_downloads,
            commands::downloads::get_download_queue,
            commands::downloads::retry_failed_downloads,
            commands::downloads::clear_finished_downloads,
            commands::downloads::filter_downloaded_media_ids,
            commands::downloads::list_download_history,
            commands::downloads::remove_downloaded_media_record,
            commands::downloads::reconcile_downloaded_media,
            commands::downloads::get_data_root_dir,
            commands::downloads::get_download_location,
            commands::downloads::pick_download_folder_cmd,
            commands::downloads::reset_download_root_dir_cmd,
            // Soft non-artwork filter rules & manual ignore
            commands::filter::get_filter_rules,
            commands::filter::save_filter_rules,
            commands::filter::ignore_media,
            commands::filter::ignore_media_batch,
            commands::filter::unignore_media,
            commands::filter::filter_ignored_media_ids,
            commands::filter::list_ignored_media,
            // WebDAV metadata sync
            commands::sync::get_webdav_config,
            commands::sync::save_webdav_config_cmd,
            commands::sync::test_webdav_connection,
            commands::sync::webdav_push_sync,
            commands::sync::webdav_pull_sync,
            // Standalone windows
            open_about_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ArtGlean Tauri application");
}
