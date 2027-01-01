#[cfg(not(target_os = "android"))]
use std::path::Path;

use tauri::{AppHandle, State};

use crate::downloader::{DownloadRequestItem, DownloadTaskSnapshot};
use crate::error::{AppError, AppResult};
use crate::models::Platform;
use crate::state::{AppState, DownloadLocationInfo};
use crate::storage::DownloadedMediaRecord;
use crate::sync::load_webdav_config;

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn is_windows_style_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/'))
        || path.starts_with("\\\\")
}

#[cfg_attr(target_os = "android", allow(dead_code))]
pub(crate) fn is_android_style_path(path: &str) -> bool {
    path.starts_with("Pictures/")
        || path.starts_with("DCIM/")
        || path.starts_with("内部存储")
        || path.starts_with("外部存储")
        || path.starts_with("content://")
        || path.starts_with("/storage/")
}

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
pub fn remove_downloaded_media_record(
    state: State<'_, AppState>,
    platform: Platform,
    media_id: String,
) -> AppResult<bool> {
    state.db().delete_downloaded_media(platform, &media_id)
}

/// Checks recorded downloaded files against actual local files and prunes entries whose
/// files have been deleted (or belong to another OS when cross-device downloaded sync is off).
///
/// Runs asynchronously off the main UI thread so Android MediaStore/SAF queries never cause jank.
#[tauri::command]
pub async fn reconcile_downloaded_media(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<usize> {
    let db = state.db().clone();
    let keep_foreign = load_webdav_config(&db)
        .map(|c| c.include_downloaded)
        .unwrap_or(false);
    let records = db.list_all_downloaded_media()?;
    if records.is_empty() {
        return Ok(0);
    }

    let root_dir = state.download_root_dir().to_string_lossy().to_string();

    let missing: Vec<(Platform, String)> = tokio::task::spawn_blocking(move || {
        let mut missing: Vec<(Platform, String)> = Vec::new();

        #[cfg(target_os = "android")]
        {
            let mut android_check_indices: Vec<usize> = Vec::new();
            let mut android_paths: Vec<String> = Vec::new();

            for (idx, rec) in records.iter().enumerate() {
                let p = rec.saved_path.trim();
                if p.is_empty() {
                    missing.push((rec.platform, rec.media_id.clone()));
                } else if p.starts_with("synced://") || is_windows_style_path(p) {
                    if !keep_foreign {
                        missing.push((rec.platform, rec.media_id.clone()));
                    }
                } else {
                    android_check_indices.push(idx);
                    android_paths.push(p.to_string());
                }
            }

            if !android_paths.is_empty() {
                if let Ok(exists_flags) =
                    crate::android_plugin::check_saved_files_exist(&app, &root_dir, &android_paths)
                {
                    for (slot, exists) in android_check_indices.into_iter().zip(exists_flags) {
                        if !exists {
                            let rec = &records[slot];
                            missing.push((rec.platform, rec.media_id.clone()));
                        }
                    }
                }
            }
        }

        #[cfg(not(target_os = "android"))]
        {
            let _ = (&app, &root_dir);
            for rec in &records {
                let p = rec.saved_path.trim();
                if p.is_empty() {
                    missing.push((rec.platform, rec.media_id.clone()));
                    continue;
                }
                if p.starts_with("synced://") || is_android_style_path(p) {
                    if !keep_foreign {
                        missing.push((rec.platform, rec.media_id.clone()));
                    }
                    continue;
                }
                if !Path::new(p).exists() {
                    missing.push((rec.platform, rec.media_id.clone()));
                }
            }
        }

        missing
    })
    .await
    .map_err(|e| AppError::Internal {
        detail: format!("校验已存记录后台任务异常: {e}"),
    })?;

    db.delete_downloaded_media_batch(&missing)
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
