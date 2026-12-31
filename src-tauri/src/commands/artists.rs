use tauri::State;

use crate::error::AppResult;
use crate::models::{parse_artist_input, ArtistIdentifier, Platform};
use crate::state::AppState;
use crate::storage::{
    ArtistFilterOverride, ArtistRecord, ImportArtistsResult, NewArtistInput,
};

#[tauri::command]
pub fn list_artists(
    state: State<'_, AppState>,
    platform: Option<Platform>,
    group_name: Option<String>,
) -> AppResult<Vec<ArtistRecord>> {
    state.db().list_artists(platform, group_name.as_deref())
}

#[tauri::command]
pub fn list_artist_groups(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    state.db().list_artist_groups()
}

#[tauri::command]
pub async fn add_artist(
    state: State<'_, AppState>,
    input: String,
    platform_hint: Option<Platform>,
    alias: Option<String>,
    group_name: Option<String>,
) -> AppResult<ArtistRecord> {
    let parsed = parse_artist_input(&input, platform_hint)?;

    let new_artist = match parsed.identifier {
        ArtistIdentifier::BilibiliUid(uid) => {
            let creds = state.load_bilibili_credentials().unwrap_or_default();
            let card = state.bilibili().fetch_artist_card(&uid, &creds).await;
            let (display_name, avatar_url) = match card {
                Some((name, face)) => (name, face),
                None => (format!("UID {uid}"), None),
            };
            NewArtistInput {
                platform: Platform::Bilibili,
                platform_id: uid,
                handle: None,
                display_name,
                alias,
                avatar_url,
                group_name,
            }
        }
        ArtistIdentifier::XScreenName(handle) => {
            let creds = state.load_x_credentials()?;
            let profile = state
                .x_client()
                .resolve_user_by_screen_name(&handle, &creds)
                .await?;
            NewArtistInput {
                platform: Platform::X,
                platform_id: profile.platform_id,
                handle: profile.handle.or(Some(handle)),
                display_name: profile.display_name,
                alias,
                avatar_url: profile.avatar_url,
                group_name,
            }
        }
        ArtistIdentifier::XRestId(rest_id) => NewArtistInput {
            platform: Platform::X,
            platform_id: rest_id.clone(),
            handle: None,
            display_name: format!("X #{rest_id}"),
            alias,
            avatar_url: None,
            group_name,
        },
    };

    state.db().upsert_artist(&new_artist)
}

#[tauri::command]
pub fn update_artist(
    state: State<'_, AppState>,
    id: i64,
    alias: Option<String>,
    group_name: Option<String>,
    display_name: Option<String>,
    exclude_keywords: Option<Vec<String>>,
    include_keywords: Option<Vec<String>>,
) -> AppResult<ArtistRecord> {
    state.db().update_artist(
        id,
        alias,
        group_name,
        display_name,
        exclude_keywords,
        include_keywords,
    )
}

#[tauri::command]
pub fn update_artist_filter_rules(
    state: State<'_, AppState>,
    id: i64,
    exclude_keywords: Vec<String>,
    include_keywords: Vec<String>,
    filter_override: Option<ArtistFilterOverride>,
) -> AppResult<ArtistRecord> {
    state
        .db()
        .update_artist_filter_rules(id, exclude_keywords, include_keywords, filter_override)
}

#[tauri::command]
pub fn delete_artist(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.db().delete_artist(id)
}

#[tauri::command]
pub fn export_artists_json(state: State<'_, AppState>) -> AppResult<String> {
    state.db().export_artists_json()
}

#[tauri::command]
pub fn import_artists_json(
    state: State<'_, AppState>,
    raw_json: String,
) -> AppResult<ImportArtistsResult> {
    state.db().import_artists_json(&raw_json)
}
