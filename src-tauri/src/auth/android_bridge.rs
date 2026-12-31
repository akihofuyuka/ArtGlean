//! Android-only login WebView & CookieManager bridge isolated behind `#[cfg(mobile)]`.

use tauri::{AppHandle, Manager};

use crate::auth::verify::AccountStatus;
use crate::auth::webview::{BILIBILI_LOGIN_URL, X_LOGIN_URL};
use crate::error::{AppError, AppResult};
use crate::models::Platform;
use crate::state::AppState;

pub fn open_android_login_webview(app: &AppHandle, platform: Platform) -> AppResult<()> {
    #[cfg(target_os = "android")]
    {
        let (key, url) = match platform {
            Platform::Bilibili => ("bilibili", BILIBILI_LOGIN_URL),
            Platform::X => ("x", X_LOGIN_URL),
        };
        crate::android_plugin::open_login_webview(app, key, url)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, platform);
        Err(AppError::Internal {
            detail: "当前移动平台暂不支持内置登录，请使用粘贴 Cookie".to_string(),
        })
    }
}

pub async fn capture_android_login_cookies(
    app: &AppHandle,
    platform: Platform,
) -> AppResult<AccountStatus> {
    #[cfg(target_os = "android")]
    {
        let urls: &[&str] = match platform {
            Platform::Bilibili => &[
                "https://www.bilibili.com/",
                "https://m.bilibili.com/",
                "https://api.bilibili.com/",
            ],
            Platform::X => &[
                "https://x.com/",
                "https://api.x.com/",
                "https://mobile.x.com/",
                "https://twitter.com/",
            ],
        };
        let raw_cookie = crate::android_plugin::extract_cookies(app, urls)?;
        if raw_cookie.trim().is_empty() {
            return Err(AppError::CookieExpired {
                platform,
                detail: "尚未检测到登录 Cookie，请先完成登录后再点“完成登录”。".to_string(),
            });
        }
        let state = app.state::<AppState>();
        let status = state.save_manual_cookie(platform, &raw_cookie, true).await?;
        if status.configured {
            let _ = crate::android_plugin::close_login_webview(app);
        }
        Ok(status)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, platform);
        Err(AppError::Internal {
            detail: "当前移动平台暂不支持自动提取 Cookie".to_string(),
        })
    }
}
