#[cfg(any(desktop, test))]
use std::collections::BTreeMap;
#[cfg(desktop)]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use tauri::AppHandle;
#[cfg(desktop)]
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use url::Url;

use crate::auth::verify::AccountStatus;
#[cfg(desktop)]
use crate::error::AppError;
use crate::error::AppResult;
use crate::models::Platform;
#[cfg(desktop)]
use crate::models::ProxyConfig;
#[cfg(desktop)]
use crate::platforms::bilibili::BilibiliCredentials;
#[cfg(desktop)]
use crate::platforms::x::XCredentials;
#[cfg(desktop)]
use crate::state::AppState;

pub const AUTH_LOGIN_CAPTURED_EVENT: &str = "artglean://auth-login-captured";

pub const BILIBILI_LOGIN_WINDOW_LABEL: &str = "artglean-login-bilibili";
pub const X_LOGIN_WINDOW_LABEL: &str = "artglean-login-x";

pub const BILIBILI_LOGIN_URL: &str = "https://passport.bilibili.com/login";
pub const X_LOGIN_URL: &str = "https://x.com/i/flow/login";

#[cfg(desktop)]
fn window_label(platform: Platform) -> &'static str {
    match platform {
        Platform::Bilibili => BILIBILI_LOGIN_WINDOW_LABEL,
        Platform::X => X_LOGIN_WINDOW_LABEL,
    }
}

/// Determines whether a WebView navigation URL indicates the user completed platform sign-in.
pub fn is_post_login_url(platform: Platform, url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = url.path();

    match platform {
        Platform::Bilibili => {
            (host == "www.bilibili.com"
                || host == "m.bilibili.com"
                || host == "space.bilibili.com")
                && !path.starts_with("/login")
        }
        Platform::X => {
            (host == "x.com" || host == "twitter.com" || host == "mobile.x.com")
                && (path == "/home"
                    || path.starts_with("/home/")
                    || path == "/explore"
                    || path == "/notifications"
                    || path == "/messages")
        }
    }
}

/// Opens the built-in login WebView window (desktop implementation using Tauri 2 WebviewWindow).
#[cfg(desktop)]
pub fn open_login_webview(app: &AppHandle, platform: Platform) -> AppResult<()> {
    let label = window_label(platform);

    if let Some(existing) = app.get_webview_window(label) {
        let _ = existing.unminimize();
        let _ = existing.set_focus();
        return Ok(());
    }

    let (login_url, title) = match platform {
        Platform::Bilibili => (
            BILIBILI_LOGIN_URL,
            "登录 B 站 — ArtGlean（Cookie 仅存本机）",
        ),
        Platform::X => (
            X_LOGIN_URL,
            "登录 X — ArtGlean（建议使用小号 · Cookie 仅存本机）",
        ),
    };

    let parsed_url = Url::parse(login_url).map_err(|e| AppError::Internal {
        detail: format!("内置登录链接无效: {e}"),
    })?;

    let app_handle = app.clone();
    let capture_in_flight = Arc::new(AtomicBool::new(false));
    let captured_done = Arc::new(AtomicBool::new(false));
    let nav_flag = capture_in_flight.clone();
    let nav_done = captured_done.clone();

    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::External(parsed_url))
        .title(title)
        .inner_size(460.0, 720.0)
        .resizable(true)
        .center()
        .on_navigation(move |nav_url| {
            if !nav_done.load(Ordering::SeqCst)
                && is_post_login_url(platform, nav_url)
                && nav_flag
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                let handle = app_handle.clone();
                let flag = nav_flag.clone();
                let done = nav_done.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(750)).await;
                    if let Ok(status) = capture_login_webview_cookies(&handle, platform).await {
                        let _ = handle.emit(AUTH_LOGIN_CAPTURED_EVENT, &status);
                        if status.configured {
                            done.store(true, Ordering::SeqCst);
                        }
                    }
                    flag.store(false, Ordering::SeqCst);
                });
            }
            true
        });

    // Store login WebView2 user-data inside our portable `data/webview/login-*` directory
    // (never touches %LOCALAPPDATA% and stays isolated from the main window's WebView2 environment).
    let login_data_dir = app.state::<AppState>().dirs().login_webview_dir(platform);
    let _ = std::fs::create_dir_all(&login_data_dir);
    builder = builder.data_directory(login_data_dir);

    // Honor manual proxy for the login WebView as well (essential for X login on Windows).
    if let ProxyConfig::Manual { url } = app.state::<AppState>().proxy_config() {
        if let Ok(proxy_url) = Url::parse(&url) {
            builder = builder.proxy_url(proxy_url);
        }
    }

    builder.build().map_err(|e| AppError::Internal {
        detail: format!("打开内置登录窗口失败: {e}"),
    })?;

    // SPA-aware URL watcher (essential for X, which uses React Router `history.pushState('/home')`
    // without triggering WebView2's `on_navigation`). Only reads `window.url()` — never polls
    // `cookies_for_url()` in a loop, avoiding Windows WebView2 input-freeze issues.
    let watcher_handle = app.clone();
    let watcher_flag = capture_in_flight;
    let watcher_done = captured_done;
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(1200));
        loop {
            interval.tick().await;
            if watcher_done.load(Ordering::SeqCst) {
                break;
            }
            let Some(win) = watcher_handle.get_webview_window(label) else {
                break;
            };
            let Ok(current_url) = win.url() else {
                continue;
            };
            if is_post_login_url(platform, &current_url)
                && watcher_flag
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                tokio::time::sleep(std::time::Duration::from_millis(650)).await;
                match capture_login_webview_cookies(&watcher_handle, platform).await {
                    Ok(status) => {
                        let _ = watcher_handle.emit(AUTH_LOGIN_CAPTURED_EVENT, &status);
                        if status.configured {
                            watcher_done.store(true, Ordering::SeqCst);
                            watcher_flag.store(false, Ordering::SeqCst);
                            break;
                        }
                    }
                    Err(_) => {
                        // Cookies may still be flushing right after SPA transition; retry next tick.
                    }
                }
                watcher_flag.store(false, Ordering::SeqCst);
            }
        }
    });

    Ok(())
}

/// Mobile entry point delegates to the Android Kotlin CookieManager bridge (isolated via `#[cfg(mobile)]`).
#[cfg(mobile)]
pub fn open_login_webview(app: &AppHandle, platform: Platform) -> AppResult<()> {
    crate::auth::android_bridge::open_android_login_webview(app, platform)
}

/// Extracts cookies from the active desktop login WebView window, stores them locally in SQLite,
/// verifies login status, and closes the login window if valid.
///
/// NOTE: Always invoked asynchronously off the main UI thread to avoid Windows WebView2 deadlocks.
#[cfg(desktop)]
pub async fn capture_login_webview_cookies(
    app: &AppHandle,
    platform: Platform,
) -> AppResult<AccountStatus> {
    let label = window_label(platform);
    let window = app
        .get_webview_window(label)
        .ok_or_else(|| AppError::InvalidInput {
            message: "内置登录窗口尚未打开，请先点击“打开内置登录”。".to_string(),
        })?;

    let target_urls: &[&str] = match platform {
        Platform::Bilibili => &["https://www.bilibili.com/", "https://api.bilibili.com/"],
        Platform::X => &[
            "https://x.com/",
            "https://api.x.com/",
            "https://twitter.com/",
            "https://api.twitter.com/",
        ],
    };

    let mut cookie_map: BTreeMap<String, String> = BTreeMap::new();
    for raw_url in target_urls {
        let parsed = Url::parse(raw_url).expect("static cookie probe URL must be valid");
        if let Ok(cookies) = window.cookies_for_url(parsed) {
            for c in cookies {
                let name = c.name().trim();
                let val = c.value().trim();
                if !name.is_empty() && !val.is_empty() {
                    cookie_map.insert(name.to_string(), val.to_string());
                }
            }
        }
    }

    // Fallback: inspect the isolated login WebView's full cookie store if key tokens are missing
    // (covers subdomain / apex domain quirks such as `.x.com` or `.twitter.com`).
    let missing_required = match platform {
        Platform::Bilibili => !cookie_map.contains_key("SESSDATA"),
        Platform::X => !cookie_map.contains_key("auth_token") || !cookie_map.contains_key("ct0"),
    };
    if missing_required {
        if let Ok(all_cookies) = window.cookies() {
            for c in all_cookies {
                let domain = c.domain().unwrap_or_default().to_ascii_lowercase();
                let domain_matches = match platform {
                    Platform::Bilibili => domain.is_empty() || domain.contains("bilibili.com"),
                    Platform::X => {
                        domain.is_empty()
                            || domain.contains("x.com")
                            || domain.contains("twitter.com")
                    }
                };
                if !domain_matches {
                    continue;
                }
                let name = c.name().trim();
                let val = c.value().trim();
                if !name.is_empty() && !val.is_empty() {
                    cookie_map.entry(name.to_string()).or_insert_with(|| val.to_string());
                }
            }
        }
    }

    let state = app.state::<AppState>();
    let status = match platform {
        Platform::Bilibili => {
            let Some(sessdata) = cookie_map.get("SESSDATA").cloned() else {
                return Err(AppError::CookieExpired {
                    platform: Platform::Bilibili,
                    detail: "暂未在登录窗口中检测到 SESSDATA，请先完成 B 站登录再提取。".to_string(),
                });
            };
            let raw_cookie = cookie_map
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ");
            let creds = BilibiliCredentials {
                sessdata: Some(sessdata),
                bili_jct: cookie_map.get("bili_jct").cloned(),
                buvid3: cookie_map.get("buvid3").cloned(),
                buvid4: cookie_map.get("buvid4").cloned(),
                raw_cookie: Some(raw_cookie),
            };
            state.save_and_verify_bilibili_credentials(creds).await?
        }
        Platform::X => {
            let (Some(auth_token), Some(ct0)) = (
                cookie_map.get("auth_token").cloned(),
                cookie_map.get("ct0").cloned(),
            ) else {
                return Err(AppError::CookieExpired {
                    platform: Platform::X,
                    detail: "暂未在登录窗口中检测到 auth_token 与 ct0，请先完成 X 登录（建议使用小号）再提取。".to_string(),
                });
            };
            let raw_cookie = cookie_map
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ");
            let creds = XCredentials {
                auth_token: Some(auth_token),
                ct0: Some(ct0),
                raw_cookie: Some(raw_cookie),
            };
            state.save_and_verify_x_credentials(creds).await?
        }
    };

    if status.configured {
        let _ = window.close();
    }

    Ok(status)
}

#[cfg(mobile)]
pub async fn capture_login_webview_cookies(
    app: &AppHandle,
    platform: Platform,
) -> AppResult<AccountStatus> {
    crate::auth::android_bridge::capture_android_login_cookies(app, platform).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_post_login_landing_urls_accurately() {
        assert!(!is_post_login_url(
            Platform::Bilibili,
            &Url::parse("https://passport.bilibili.com/login").unwrap()
        ));
        assert!(is_post_login_url(
            Platform::Bilibili,
            &Url::parse("https://www.bilibili.com/").unwrap()
        ));
        assert!(is_post_login_url(
            Platform::Bilibili,
            &Url::parse("https://space.bilibili.com/12345").unwrap()
        ));

        assert!(!is_post_login_url(
            Platform::X,
            &Url::parse("https://x.com/i/flow/login").unwrap()
        ));
        assert!(is_post_login_url(
            Platform::X,
            &Url::parse("https://x.com/home").unwrap()
        ));
    }
}
