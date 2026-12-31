use tauri::{AppHandle, State};

use crate::downloader::{DownloadRequestItem, DownloadTaskSnapshot};
use crate::error::AppResult;
use crate::models::Platform;
use crate::state::{AppState, DownloadLocationInfo};
use crate::storage::DownloadedMediaRecord;

#[tauri::command]
pub fn enqueue_downloads(
    app: AppHandle,
    state: State<'_, AppState>,
    items: Vec<DownloadRequestItem>,
) -> AppResult<Vec<DownloadTaskSnapshot>> {
    let http = state.http();
    let db = state.db().clone();
    let root_dir = state.download_root_dir();
    Ok(state
        .download_manager()
        .enqueue(app, http, db, root_dir, items))
}

#[tauri::command]
pub fn get_download_queue(state: State<'_, AppState>) -> AppResult<Vec<DownloadTaskSnapshot>> {
    Ok(state.download_manager().list_tasks())
}

#[tauri::command]
pub fn retry_failed_downloads(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Vec<DownloadTaskSnapshot>> {
    let http = state.http();
    let db = state.db().clone();
    let root_dir = state.download_root_dir();
    Ok(state
        .download_manager()
        .retry_failed(app, http, db, root_dir))
}

#[tauri::command]
pub fn clear_finished_downloads(
    state: State<'_, AppState>,
) -> AppResult<Vec<DownloadTaskSnapshot>> {
    Ok(state.download_manager().clear_finished())
}

#[tauri::command]
pub fn filter_downloaded_media_ids(
    state: State<'_, AppState>,
    platform: Platform,
    media_ids: Vec<String>,
) -> AppResult<Vec<String>> {
    state.db().filter_downloaded_media_ids(platform, &media_ids)
}

#[tauri::command]
pub fn list_download_history(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> AppResult<Vec<DownloadedMediaRecord>> {
    state.db().list_download_history(limit.unwrap_or(100))
}

#[tauri::command]
pub fn get_data_root_dir(state: State<'_, AppState>) -> AppResult<String> {
    Ok(state.data_root_dir().to_string_lossy().to_string())
}

#[tauri::command]
pub fn get_download_location(state: State<'_, AppState>) -> AppResult<DownloadLocationInfo> {
    Ok(state.download_location_info())
}

#[tauri::command]
pub async fn pick_download_folder_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Option<DownloadLocationInfo>> {
    #[cfg(target_os = "android")]
    {
        let picked = crate::android_plugin::pick_download_folder(&app)?;
        if picked.cancelled {
            return Ok(None);
        }
        let Some(tree_uri) = picked.tree_uri.filter(|s| !s.trim().is_empty()) else {
            return Ok(None);
        };
        state.set_download_root_dir(&tree_uri)?;
        let mut info = state.download_location_info();
        if let Some(label) = picked.display_path.filter(|s| !s.trim().is_empty()) {
            info.display_path = label;
        }
        Ok(Some(info))
    }

    #[cfg(desktop)]
    {
        let _ = app;
        let current = state.download_root_dir();
        let mut dialog = rfd::AsyncFileDialog::new().set_title("选择原图保存文件夹");
        if current.exists() {
            dialog = dialog.set_directory(&current);
        }
        let Some(handle) = dialog.pick_folder().await else {
            return Ok(None);
        };
        let path_str = handle.path().to_string_lossy().to_string();
        state.set_download_root_dir(&path_str)?;
        Ok(Some(state.download_location_info()))
    }

    #[cfg(all(mobile, not(target_os = "android")))]
    {
        let _ = (app, state);
        Ok(None)
    }
}

#[tauri::command]
pub fn reset_download_root_dir_cmd(state: State<'_, AppState>) -> AppResult<DownloadLocationInfo> {
    state.reset_download_root_dir()
}
