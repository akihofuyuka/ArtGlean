use tauri::{AppHandle, State};

use crate::auth::{
    capture_login_webview_cookies, generate_bilibili_qr, open_login_webview, poll_bilibili_qr_raw,
    AccountStatus, BilibiliQrPollOutcome, BilibiliQrSession, BilibiliQrState, RawQrPollResult,
    BILIBILI_PASSPORT_BASE,
};
use crate::error::AppResult;
use crate::models::Platform;
use crate::proxy::image_proxy_origin;
use crate::state::AppState;

#[tauri::command]
pub fn get_account_statuses(state: State<'_, AppState>) -> AppResult<Vec<AccountStatus>> {
    Ok(vec![
        state.get_account_status(Platform::Bilibili)?,
        state.get_account_status(Platform::X)?,
    ])
}

#[tauri::command]
pub async fn open_login_webview_cmd(app: AppHandle, platform: Platform) -> AppResult<()> {
    open_login_webview(&app, platform)
}

#[tauri::command]
pub async fn capture_login_webview_cmd(
    app: AppHandle,
    platform: Platform,
) -> AppResult<AccountStatus> {
    capture_login_webview_cookies(&app, platform).await
}

#[tauri::command]
pub async fn save_manual_cookie(
    state: State<'_, AppState>,
    platform: Platform,
    raw_cookie: String,
    verify_now: Option<bool>,
) -> AppResult<AccountStatus> {
    state
        .save_manual_cookie(platform, &raw_cookie, verify_now.unwrap_or(true))
        .await
}

#[tauri::command]
pub async fn verify_account(
    state: State<'_, AppState>,
    platform: Platform,
) -> AppResult<AccountStatus> {
    state.verify_saved_account(platform).await
}

#[tauri::command]
pub fn logout_account(state: State<'_, AppState>, platform: Platform) -> AppResult<AccountStatus> {
    state.clear_account(platform)
}

#[tauri::command]
pub fn get_image_proxy_origin() -> String {
    image_proxy_origin().to_string()
}

#[tauri::command]
pub async fn generate_bilibili_qr_cmd(state: State<'_, AppState>) -> AppResult<BilibiliQrSession> {
    let http = state.http();
    generate_bilibili_qr(&http, BILIBILI_PASSPORT_BASE).await
}

#[tauri::command]
pub async fn poll_bilibili_qr_cmd(
    state: State<'_, AppState>,
    qrcode_key: String,
) -> AppResult<BilibiliQrPollOutcome> {
    let http = state.http();
    match poll_bilibili_qr_raw(&http, BILIBILI_PASSPORT_BASE, &qrcode_key).await? {
        RawQrPollResult::Waiting(message) => Ok(BilibiliQrPollOutcome {
            status: BilibiliQrState::Waiting,
            message,
            account: None,
        }),
        RawQrPollResult::Scanned(message) => Ok(BilibiliQrPollOutcome {
            status: BilibiliQrState::Scanned,
            message,
            account: None,
        }),
        RawQrPollResult::Expired(message) => Ok(BilibiliQrPollOutcome {
            status: BilibiliQrState::Expired,
            message,
            account: None,
        }),
        RawQrPollResult::Confirmed(creds) => {
            let account = state.save_and_verify_bilibili_credentials(creds).await?;
            Ok(BilibiliQrPollOutcome {
                status: BilibiliQrState::Confirmed,
                message: "B 站登录成功".to_string(),
                account: Some(account),
            })
        }
    }
}

#[tauri::command]
pub async fn open_bilibili_app_auth_cmd(app: AppHandle, url: String) -> AppResult<bool> {
    #[cfg(target_os = "android")]
    {
        crate::android_plugin::open_bilibili_app_auth(&app, &url)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, url);
        Ok(false)
    }
}
