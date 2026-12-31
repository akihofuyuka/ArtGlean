//! Android-only MediaStore saving bridge isolated behind `#[cfg(mobile)]`.
//!
//! Saves original images into public gallery `Pictures/ArtGlean/<artist>/` via
//! `com.artglean.app.ArtGleanAndroidPlugin` (`saveImageToMediaStore`).

use base64::{engine::general_purpose::STANDARD, Engine as _};
use tauri::AppHandle;

use crate::downloader::paths::sanitize_folder_name;
use crate::error::{AppError, AppResult};

pub fn save_bytes_to_android_mediastore(
    app: Option<&AppHandle>,
    relative_root: &str,
    artist_name: &str,
    artist_id: &str,
    filename: &str,
    mime_type: &str,
    bytes: &[u8],
) -> AppResult<String> {
    #[cfg(target_os = "android")]
    {
        let app = app.ok_or_else(|| AppError::Internal {
            detail: "缺少 Android 应用句柄，无法写入 MediaStore".to_string(),
        })?;
        let artist_dir = sanitize_folder_name(artist_name, artist_id);
        let b64 = STANDARD.encode(bytes);
        crate::android_plugin::save_image_to_mediastore(
            app,
            relative_root,
            &artist_dir,
            filename,
            mime_type,
            b64,
        )
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (
            app,
            relative_root,
            artist_name,
            artist_id,
            filename,
            mime_type,
            bytes,
        );
        Err(AppError::Internal {
            detail: "当前移动平台暂不支持 MediaStore 写入".to_string(),
        })
    }
}
