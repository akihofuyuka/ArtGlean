use tauri::State;

use crate::error::AppResult;
use crate::models::Platform;
use crate::state::AppState;
use crate::storage::{FilterRulesConfig, IgnoreMediaInput, IgnoredMediaRecord};

#[tauri::command]
pub fn get_filter_rules(state: State<'_, AppState>) -> AppResult<FilterRulesConfig> {
    state.db().load_filter_rules()
}

#[tauri::command]
pub fn save_filter_rules(
    state: State<'_, AppState>,
    rules: FilterRulesConfig,
) -> AppResult<FilterRulesConfig> {
    state.db().save_filter_rules(&rules)
}

#[tauri::command]
pub fn ignore_media(
    state: State<'_, AppState>,
    platform: Platform,
    media_id: String,
    artist_id: String,
) -> AppResult<()> {
    state.db().ignore_media(platform, &media_id, &artist_id)
}

#[tauri::command]
pub fn ignore_media_batch(
    state: State<'_, AppState>,
    items: Vec<IgnoreMediaInput>,
) -> AppResult<usize> {
    state.db().ignore_media_batch(&items)
}

#[tauri::command]
pub fn unignore_media(
    state: State<'_, AppState>,
    platform: Platform,
    media_id: String,
) -> AppResult<()> {
    state.db().unignore_media(platform, &media_id)
}

#[tauri::command]
pub fn filter_ignored_media_ids(
    state: State<'_, AppState>,
    platform: Platform,
    media_ids: Vec<String>,
) -> AppResult<Vec<String>> {
    state.db().filter_ignored_media_ids(platform, &media_ids)
}

#[tauri::command]
pub fn list_ignored_media(
    state: State<'_, AppState>,
    platform: Option<Platform>,
) -> AppResult<Vec<IgnoredMediaRecord>> {
    state.db().list_ignored_media(platform)
}
