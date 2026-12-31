use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;
use crate::sync::{
    check_webdav_remote, load_webdav_config, pull_webdav_sync, push_webdav_sync,
    save_webdav_config, WebDavConfig, WebDavRemoteStatus, WebDavSyncReport,
};

#[tauri::command]
pub fn get_webdav_config(state: State<'_, AppState>) -> AppResult<WebDavConfig> {
    load_webdav_config(state.db())
}

#[tauri::command]
pub fn save_webdav_config_cmd(
    state: State<'_, AppState>,
    config: WebDavConfig,
) -> AppResult<WebDavConfig> {
    save_webdav_config(state.db(), &config)
}

#[tauri::command]
pub async fn test_webdav_connection(
    state: State<'_, AppState>,
    config: WebDavConfig,
) -> AppResult<WebDavRemoteStatus> {
    let http = state.http();
    check_webdav_remote(&http, &config).await
}

#[tauri::command]
pub async fn webdav_push_sync(
    state: State<'_, AppState>,
    config: Option<WebDavConfig>,
) -> AppResult<WebDavSyncReport> {
    let effective = match config {
        Some(c) => save_webdav_config(state.db(), &c)?,
        None => load_webdav_config(state.db())?,
    };
    let http = state.http();
    push_webdav_sync(&http, state.db(), &effective).await
}

#[tauri::command]
pub async fn webdav_pull_sync(
    state: State<'_, AppState>,
    config: Option<WebDavConfig>,
) -> AppResult<WebDavSyncReport> {
    let effective = match config {
        Some(c) => save_webdav_config(state.db(), &c)?,
        None => load_webdav_config(state.db())?,
    };
    let http = state.http();
    pull_webdav_sync(&http, state.db(), &effective).await
}
