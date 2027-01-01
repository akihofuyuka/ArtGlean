//! Android native bridge plugin registered via Tauri 2 `register_android_plugin`.

use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime};

use crate::error::{AppError, AppResult};

pub struct AndroidBridgeHandle<R: Runtime>(pub PluginHandle<R>);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenLoginArgs<'a> {
    platform: &'a str,
    url: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenBilibiliAppArgs<'a> {
    url: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenBilibiliAppResponse {
    launched: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExtractCookiesArgs<'a> {
    urls: &'a [&'a str],
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExtractCookiesResponse {
    raw_cookie: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PickFolderResponse {
    pub cancelled: bool,
    pub tree_uri: Option<String>,
    pub display_path: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SaveMediaStoreArgs<'a> {
    relative_root: &'a str,
    artist_dir: &'a str,
    filename: &'a str,
    mime_type: &'a str,
    base64_data: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveMediaStoreResponse {
    saved_path: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckSavedFilesArgs<'a> {
    root_dir: &'a str,
    paths: &'a [String],
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckSavedFilesResponse {
    exists: Vec<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadSavedFileArgs<'a> {
    root_dir: &'a str,
    path: &'a str,
    max_edge: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadSavedFileResponse {
    found: bool,
    mime_type: Option<String>,
    base64_data: Option<String>,
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("artglean-android")
        .setup(|app, api| {
            let handle = api.register_android_plugin("com.artglean.app", "ArtGleanAndroidPlugin")?;
            app.manage(AndroidBridgeHandle(handle));
            Ok(())
        })
        .build()
}

pub fn open_bilibili_app_auth<R: Runtime>(app: &AppHandle<R>, url: &str) -> AppResult<bool> {
    let bridge = app.state::<AndroidBridgeHandle<R>>();
    let resp: OpenBilibiliAppResponse = bridge
        .0
        .run_mobile_plugin("openBilibiliAppAuth", OpenBilibiliAppArgs { url })
        .map_err(|e| AppError::Internal {
            detail: format!("唤起 B 站 App 失败: {e}"),
        })?;
    Ok(resp.launched)
}

pub fn open_login_webview<R: Runtime>(
    app: &AppHandle<R>,
    platform: &str,
    url: &str,
) -> AppResult<()> {
    let bridge = app.state::<AndroidBridgeHandle<R>>();
    bridge
        .0
        .run_mobile_plugin::<serde_json::Value>("openLoginWebview", OpenLoginArgs { platform, url })
        .map(|_| ())
        .map_err(|e| AppError::Internal {
            detail: format!("打开 Android 登录窗口失败: {e}"),
        })
}

pub fn extract_cookies<R: Runtime>(app: &AppHandle<R>, urls: &[&str]) -> AppResult<String> {
    let bridge = app.state::<AndroidBridgeHandle<R>>();
    let resp: ExtractCookiesResponse = bridge
        .0
        .run_mobile_plugin("extractCookies", ExtractCookiesArgs { urls })
        .map_err(|e| AppError::Internal {
            detail: format!("读取 Android CookieManager 失败: {e}"),
        })?;
    Ok(resp.raw_cookie)
}

pub fn close_login_webview<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    let bridge = app.state::<AndroidBridgeHandle<R>>();
    bridge
        .0
        .run_mobile_plugin::<serde_json::Value>("closeLoginWebview", serde_json::json!({}))
        .map(|_| ())
        .map_err(|e| AppError::Internal {
            detail: format!("关闭 Android 登录窗口失败: {e}"),
        })
}

pub fn pick_download_folder<R: Runtime>(app: &AppHandle<R>) -> AppResult<PickFolderResponse> {
    let bridge = app.state::<AndroidBridgeHandle<R>>();
    bridge
        .0
        .run_mobile_plugin("pickDownloadFolder", serde_json::json!({}))
        .map_err(|e| AppError::Internal {
            detail: format!("打开系统文件夹选择器失败: {e}"),
        })
}

pub fn save_image_to_mediastore<R: Runtime>(
    app: &AppHandle<R>,
    relative_root: &str,
    artist_dir: &str,
    filename: &str,
    mime_type: &str,
    base64_data: String,
) -> AppResult<String> {
    let bridge = app.state::<AndroidBridgeHandle<R>>();
    let resp: SaveMediaStoreResponse = bridge
        .0
        .run_mobile_plugin(
            "saveImageToMediaStore",
            SaveMediaStoreArgs {
                relative_root,
                artist_dir,
                filename,
                mime_type,
                base64_data,
            },
        )
        .map_err(|e| AppError::IoError {
            detail: format!("保存原图失败: {e}"),
        })?;
    Ok(resp.saved_path)
}

pub fn check_saved_files_exist<R: Runtime>(
    app: &AppHandle<R>,
    root_dir: &str,
    paths: &[String],
) -> AppResult<Vec<bool>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let bridge = app.state::<AndroidBridgeHandle<R>>();
    let resp: CheckSavedFilesResponse = bridge
        .0
        .run_mobile_plugin(
            "checkSavedFilesExist",
            CheckSavedFilesArgs { root_dir, paths },
        )
        .map_err(|e| AppError::Internal {
            detail: format!("校验 Android 本地已存文件失败: {e}"),
        })?;
    Ok(resp.exists)
}

pub fn read_saved_file<R: Runtime>(
    app: &AppHandle<R>,
    root_dir: &str,
    path: &str,
    max_edge: u32,
) -> AppResult<Option<(String, Vec<u8>)>> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};

    let bridge = app.state::<AndroidBridgeHandle<R>>();
    let resp: ReadSavedFileResponse = bridge
        .0
        .run_mobile_plugin(
            "readSavedFile",
            ReadSavedFileArgs {
                root_dir,
                path,
                max_edge,
            },
        )
        .map_err(|e| AppError::IoError {
            detail: format!("读取 Android 本地已存图片失败: {e}"),
        })?;

    if !resp.found {
        return Ok(None);
    }
    let Some(b64) = resp.base64_data else {
        return Ok(None);
    };
    let bytes = STANDARD.decode(b64.as_bytes()).map_err(|e| AppError::IoError {
        detail: format!("解码 Android 本地图片失败: {e}"),
    })?;
    let mime = resp
        .mime_type
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "image/jpeg".to_string());
    Ok(Some((mime, bytes)))
}
