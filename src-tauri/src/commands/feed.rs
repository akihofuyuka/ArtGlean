use tauri::State;

use crate::error::AppResult;
use crate::models::{BilibiliFetchOptions, FeedBatch, ProxyConfig, XFetchOptions};
use crate::platforms::bilibili::BilibiliCredentials;
use crate::platforms::x::{XConfigSnapshot, XCredentials};
use crate::state::AppState;

#[tauri::command]
pub async fn fetch_bilibili_feed(
    state: State<'_, AppState>,
    host_mid: String,
    cursor: Option<String>,
    credentials: Option<BilibiliCredentials>,
    options: Option<BilibiliFetchOptions>,
) -> AppResult<FeedBatch> {
    let client = state.bilibili();
    let creds = match credentials {
        Some(c) => c,
        None => state.load_bilibili_credentials()?,
    };
    let opts = options.unwrap_or_default();
    client
        .fetch_artist_feed(&host_mid, cursor.as_deref(), &creds, &opts)
        .await
}

#[tauri::command]
pub async fn fetch_x_feed(
    state: State<'_, AppState>,
    user_id: String,
    cursor: Option<String>,
    credentials: Option<XCredentials>,
    options: Option<XFetchOptions>,
) -> AppResult<FeedBatch> {
    let client = state.x_client();
    let creds = match credentials {
        Some(c) => c,
        None => state.load_x_credentials()?,
    };
    let opts = options.unwrap_or_default();
    client
        .fetch_user_media(&user_id, cursor.as_deref(), &creds, &opts)
        .await
}

#[tauri::command]
pub fn get_x_graphql_config(state: State<'_, AppState>) -> AppResult<XConfigSnapshot> {
    Ok(state.x_config().current())
}

#[tauri::command]
pub async fn refresh_x_graphql_config(
    state: State<'_, AppState>,
    remote_url: String,
) -> AppResult<XConfigSnapshot> {
    let http = state.http();
    let snapshot = state
        .x_config()
        .refresh_from_remote(&http, &remote_url)
        .await?;
    state
        .db()
        .save_x_remote_config_url(snapshot.remote_url.as_deref().unwrap_or(""))?;
    Ok(snapshot)
}

#[tauri::command]
pub fn set_x_graphql_override(
    state: State<'_, AppState>,
    raw_json: String,
) -> AppResult<XConfigSnapshot> {
    state.x_config().set_manual_override(&raw_json)
}

#[tauri::command]
pub fn clear_x_graphql_override(state: State<'_, AppState>) -> AppResult<XConfigSnapshot> {
    state.x_config().clear_manual_override()
}

#[tauri::command]
pub fn get_proxy_config(state: State<'_, AppState>) -> AppResult<ProxyConfig> {
    Ok(state.proxy_config())
}

#[tauri::command]
pub fn set_proxy_config(
    state: State<'_, AppState>,
    proxy: ProxyConfig,
) -> AppResult<ProxyConfig> {
    state.update_proxy(proxy)
}
