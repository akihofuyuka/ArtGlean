use std::collections::BTreeMap;

use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::models::{Platform, XFetchOptions, XThumbSize};
use crate::net::classify_reqwest_error;
use crate::platforms::bilibili::BilibiliCredentials;
use crate::platforms::x::{XClient, XConfigManager, XCredentials};
use crate::storage::StoredAccountRecord;

/// Public account verification status exposed to the frontend (never leaks raw secret tokens).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AccountStatus {
    pub platform: Platform,
    pub configured: bool,
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
    pub message: String,
    pub present_keys: Vec<String>,
}

impl AccountStatus {
    pub fn unconfigured(platform: Platform) -> Self {
        let message = match platform {
            Platform::Bilibili => "尚未登录 B 站账号，可点击内置登录或手动粘贴 SESSDATA Cookie。".to_string(),
            Platform::X => "尚未登录 X 账号（建议使用小号），可点击内置登录或手动粘贴 Cookie。".to_string(),
        };
        Self {
            platform,
            configured: false,
            valid: false,
            account_id: None,
            display_name: None,
            handle: None,
            avatar_url: None,
            checked_at: None,
            message,
            present_keys: Vec::new(),
        }
    }

    pub fn from_stored(record: &StoredAccountRecord) -> Self {
        let present_keys = extract_present_keys_from_json(record.platform, &record.credentials_json);
        let configured = !present_keys.is_empty();
        let message = if !configured {
            Self::unconfigured(record.platform).message
        } else if record.is_valid {
            "登录态有效".to_string()
        } else if record.last_checked_at.is_some() {
            "上次校验未通过，Cookie 可能已过期，请重新校验或更新。".to_string()
        } else {
            "已保存本地 Cookie，点击“校验登录态”确认有效性。".to_string()
        };

        Self {
            platform: record.platform,
            configured,
            valid: record.is_valid,
            account_id: record.account_id.clone(),
            display_name: record.display_name.clone(),
            handle: record.handle.clone(),
            avatar_url: record.avatar_url.clone(),
            checked_at: record.last_checked_at,
            message,
            present_keys,
        }
    }
}

/// Parses a raw Cookie string (supports `;`-delimited header or multi-line `key=value` paste).
pub fn parse_cookie_pairs(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let trimmed = raw.trim();
    let body = trimmed
        .strip_prefix("Cookie:")
        .or_else(|| trimmed.strip_prefix("cookie:"))
        .unwrap_or(trimmed);

    for chunk in body.split([';', '\n', '\r']) {
        let item = chunk.trim();
        if item.is_empty() {
            continue;
        }
        if let Some((k, v)) = item.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"');
            if !key.is_empty() && !val.is_empty() {
                map.insert(key.to_string(), val.to_string());
            }
        }
    }
    map
}

pub fn parse_bilibili_cookie_string(raw: &str) -> AppResult<BilibiliCredentials> {
    let pairs = parse_cookie_pairs(raw);
    let sessdata = pairs.get("SESSDATA").cloned();
    if sessdata.is_none() {
        return Err(AppError::InvalidInput {
            message: "未在 Cookie 中识别到 SESSDATA 字段，请确认已复制完整 B 站 Cookie。".to_string(),
        });
    }

    Ok(BilibiliCredentials {
        sessdata,
        bili_jct: pairs.get("bili_jct").cloned(),
        buvid3: pairs.get("buvid3").cloned(),
        buvid4: pairs.get("buvid4").cloned(),
        raw_cookie: Some(rebuild_cookie_header(&pairs)),
    })
}

pub fn parse_x_cookie_string(raw: &str) -> AppResult<XCredentials> {
    let mut pairs = parse_cookie_pairs(raw);
    pairs.remove("gt");
    let auth_token = pairs.get("auth_token").cloned();
    let ct0 = pairs.get("ct0").cloned();

    if auth_token.is_none() || ct0.is_none() {
        return Err(AppError::InvalidInput {
            message: "X Cookie 必须同时包含 auth_token 和 ct0 字段，请检查后重试。".to_string(),
        });
    }

    Ok(XCredentials {
        auth_token,
        ct0,
        raw_cookie: Some(rebuild_cookie_header(&pairs)),
    })
}

fn rebuild_cookie_header(pairs: &BTreeMap<String, String>) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn bilibili_present_keys(creds: &BilibiliCredentials) -> Vec<String> {
    let mut keys = Vec::new();
    let from_raw = creds
        .raw_cookie
        .as_deref()
        .map(parse_cookie_pairs)
        .unwrap_or_default();

    for (name, field) in [
        ("SESSDATA", &creds.sessdata),
        ("bili_jct", &creds.bili_jct),
        ("buvid3", &creds.buvid3),
        ("buvid4", &creds.buvid4),
    ] {
        let has_field = field.as_deref().is_some_and(|s| !s.trim().is_empty());
        if has_field || from_raw.contains_key(name) {
            keys.push(name.to_string());
        }
    }
    keys
}

pub fn x_present_keys(creds: &XCredentials) -> Vec<String> {
    let mut keys = Vec::new();
    let from_raw = creds
        .raw_cookie
        .as_deref()
        .map(parse_cookie_pairs)
        .unwrap_or_default();

    for (name, field) in [("auth_token", &creds.auth_token), ("ct0", &creds.ct0)] {
        let has_field = field.as_deref().is_some_and(|s| !s.trim().is_empty());
        if has_field || from_raw.contains_key(name) {
            keys.push(name.to_string());
        }
    }
    keys
}

fn extract_present_keys_from_json(platform: Platform, raw_json: &str) -> Vec<String> {
    match platform {
        Platform::Bilibili => serde_json::from_str::<BilibiliCredentials>(raw_json)
            .map(|c| bilibili_present_keys(&c))
            .unwrap_or_default(),
        Platform::X => serde_json::from_str::<XCredentials>(raw_json)
            .map(|c| x_present_keys(&c))
            .unwrap_or_default(),
    }
}

/// Verifies Bilibili cookies via `/x/web-interface/nav`, inspecting `data.isLogin` and profile info.
pub async fn verify_bilibili_credentials(
    http: &Client,
    api_base: &str,
    creds: &BilibiliCredentials,
) -> AppResult<AccountStatus> {
    let present_keys = bilibili_present_keys(creds);
    let Some(cookie_header) = creds.to_cookie_header() else {
        return Ok(AccountStatus::unconfigured(Platform::Bilibili));
    };

    let url = format!("{}/x/web-interface/nav", api_base.trim_end_matches('/'));
    let resp = http
        .get(&url)
        .header("Referer", "https://www.bilibili.com/")
        .header("Origin", "https://www.bilibili.com")
        .header("Accept", "application/json, text/plain, */*")
        .header("Cookie", cookie_header)
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    let status = resp.status();
    if status.as_u16() == 412 {
        return Err(AppError::BilibiliRiskControl {
            api_code: Some(412),
            detail: "校验 B 站登录态时触发 HTTP 412 风控".to_string(),
        });
    }
    if !status.is_success() {
        return Err(AppError::NetworkProxy {
            detail: format!("校验 B 站登录态返回 HTTP {}", status.as_u16()),
        });
    }

    let root: Value = resp.json().await.map_err(|e| AppError::ParseError {
        detail: format!("解析 B 站 /x/web-interface/nav 响应失败: {e}"),
    })?;

    let checked_at = Some(Utc::now().timestamp());
    let code = root.get("code").and_then(Value::as_i64).unwrap_or(-1);
    let is_login = root
        .pointer("/data/isLogin")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if code == 0 && is_login {
        let data = root.get("data");
        let account_id = data
            .and_then(|d| d.get("mid"))
            .and_then(|v| {
                v.as_i64()
                    .map(|n| n.to_string())
                    .or_else(|| v.as_str().map(str::to_string))
            });
        let display_name = data
            .and_then(|d| d.get("uname"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let avatar_url = data
            .and_then(|d| d.get("face"))
            .and_then(Value::as_str)
            .map(normalize_https);

        return Ok(AccountStatus {
            platform: Platform::Bilibili,
            configured: true,
            valid: true,
            account_id,
            display_name,
            handle: None,
            avatar_url,
            checked_at,
            message: "B 站登录态有效".to_string(),
            present_keys,
        });
    }

    Ok(AccountStatus {
        platform: Platform::Bilibili,
        configured: true,
        valid: false,
        account_id: None,
        display_name: None,
        handle: None,
        avatar_url: None,
        checked_at,
        message: "B 站 Cookie 已失效或未登录（isLogin=false），请重新登录或更新 SESSDATA。"
            .to_string(),
        present_keys,
    })
}

/// Verifies X session cookies (`auth_token` + `ct0`) via `1.1/account/verify_credentials.json`,
/// with automatic fallback to `1.1/account/settings.json` + GraphQL `UserByScreenName`.
pub async fn verify_x_credentials(
    http: &Client,
    config_manager: &std::sync::Arc<XConfigManager>,
    api_base_override: Option<&str>,
    creds: &XCredentials,
) -> AppResult<AccountStatus> {
    let present_keys = x_present_keys(creds);
    let Ok((cookie_header, ct0)) = creds.resolve_auth() else {
        return Ok(AccountStatus {
            platform: Platform::X,
            configured: !present_keys.is_empty(),
            valid: false,
            account_id: None,
            display_name: None,
            handle: None,
            avatar_url: None,
            checked_at: Some(Utc::now().timestamp()),
            message: "X Cookie 不完整，必须同时具备 auth_token 和 ct0。".to_string(),
            present_keys,
        });
    };

    let cfg = config_manager.current().config;
    let base = api_base_override
        .unwrap_or(&cfg.api_base_url)
        .trim_end_matches('/');

    let auth_header = if cfg.bearer_token.starts_with("Bearer ") {
        cfg.bearer_token.clone()
    } else {
        format!("Bearer {}", cfg.bearer_token)
    };

    let checked_at = Some(Utc::now().timestamp());

    // 1. Primary lightweight check: 1.1/account/verify_credentials.json
    let verify_url =
        format!("{base}/1.1/account/verify_credentials.json?include_entities=false&skip_status=true&include_email=false");
    let mut req = http.get(&verify_url);
    for (k, v) in &cfg.headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let resp = req
        .header("authorization", &auth_header)
        .header("x-csrf-token", &ct0)
        .header("Cookie", &cookie_header)
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    let status_code = resp.status().as_u16();
    if status_code == 200 {
        let root: Value = resp.json().await.map_err(|e| AppError::ParseError {
            detail: format!("解析 X verify_credentials 响应失败: {e}"),
        })?;
        let account_id = root
            .get("id_str")
            .and_then(Value::as_str)
            .map(str::to_string);
        let display_name = root.get("name").and_then(Value::as_str).map(str::to_string);
        let handle = root
            .get("screen_name")
            .and_then(Value::as_str)
            .map(str::to_string);
        let avatar_url = root
            .get("profile_image_url_https")
            .and_then(Value::as_str)
            .map(normalize_https);

        return Ok(AccountStatus {
            platform: Platform::X,
            configured: true,
            valid: true,
            account_id,
            display_name,
            handle,
            avatar_url,
            checked_at,
            message: "X 登录态有效".to_string(),
            present_keys,
        });
    }

    if status_code == 429 {
        let reset_at = resp
            .headers()
            .get("x-rate-limit-reset")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<i64>().ok());
        return Err(AppError::XRateLimited {
            reset_at,
            detail: "校验 X 登录态时触发 HTTP 429 限流".to_string(),
        });
    }

    if status_code == 401 {
        return Ok(AccountStatus {
            platform: Platform::X,
            configured: true,
            valid: false,
            account_id: None,
            display_name: None,
            handle: None,
            avatar_url: None,
            checked_at,
            message: "X 登录态已失效（HTTP 401），请使用小号重新登录或更新 auth_token / ct0。"
                .to_string(),
            present_keys,
        });
    }

    // 2. Fallback check: 1.1/account/settings.json (+ optional GraphQL profile enrichment)
    let settings_url = format!("{base}/1.1/account/settings.json");
    let mut sreq = http.get(&settings_url);
    for (k, v) in &cfg.headers {
        sreq = sreq.header(k.as_str(), v.as_str());
    }
    let sresp = sreq
        .header("authorization", &auth_header)
        .header("x-csrf-token", &ct0)
        .header("Cookie", &cookie_header)
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    let scode = sresp.status().as_u16();
    if scode == 401 {
        return Ok(AccountStatus {
            platform: Platform::X,
            configured: true,
            valid: false,
            account_id: None,
            display_name: None,
            handle: None,
            avatar_url: None,
            checked_at,
            message: "X 登录态已失效（HTTP 401），请使用小号重新登录或更新 Cookie。".to_string(),
            present_keys,
        });
    }

    if matches!(scode, 429 | 403 | 404 | 400) {
        // Legacy `1.1/account/settings.json` is frequently rate-limited (429) or blocked (403/404)
        // on shared VPN IPs. Probe X's live GraphQL API so we only mark `valid = true` after a
        // genuine authenticated API response (prefer `UserByScreenName("X")` so brand-new/empty
        // alt accounts never fail on an empty timeline, falling back to `UserMedia(twid)`).
        let x_client = match api_base_override {
            Some(b) => XClient::with_base_override(http.clone(), config_manager.clone(), b),
            None => XClient::new(http.clone(), config_manager.clone()),
        };
        let twid_uid = extract_x_twid_user_id(&cookie_header);

        let probe_result = match x_client.resolve_user_by_screen_name("X", creds).await {
            Ok(_) => Ok(()),
            Err(AppError::CookieExpired { .. }) => {
                return Ok(AccountStatus {
                    platform: Platform::X,
                    configured: true,
                    valid: false,
                    account_id: None,
                    display_name: None,
                    handle: None,
                    avatar_url: None,
                    checked_at,
                    message: "X 登录态已失效，请使用小号重新登录或更新 Cookie。".to_string(),
                    present_keys,
                });
            }
            Err(err) => {
                if let Some(uid) = twid_uid.as_deref() {
                    let probe_opts = XFetchOptions {
                        count_per_page: 1,
                        thumb_size: XThumbSize::Small,
                    };
                    x_client
                        .fetch_user_media(uid, None, creds, &probe_opts)
                        .await
                        .map(|_| ())
                } else {
                    Err(err)
                }
            }
        };

        return match probe_result {
            Ok(()) => Ok(AccountStatus {
                platform: Platform::X,
                configured: true,
                valid: true,
                account_id: twid_uid.clone(),
                display_name: twid_uid.as_ref().map(|u| format!("X #{u}")),
                handle: None,
                avatar_url: None,
                checked_at,
                message: "X 登录态有效".to_string(),
                present_keys,
            }),
            Err(AppError::CookieExpired { .. }) => Ok(AccountStatus {
                platform: Platform::X,
                configured: true,
                valid: false,
                account_id: None,
                display_name: None,
                handle: None,
                avatar_url: None,
                checked_at,
                message: "X 登录态已失效，请使用小号重新登录或更新 Cookie。".to_string(),
                present_keys,
            }),
            Err(err) => Err(err),
        };
    }

    if scode == 200 {
        let root: Value = sresp.json().await.map_err(|e| AppError::ParseError {
            detail: format!("解析 X settings.json 响应失败: {e}"),
        })?;
        let screen_name = root
            .get("screen_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        if let Some(handle) = screen_name {
            let x_client = match api_base_override {
                Some(b) => XClient::with_base_override(http.clone(), config_manager.clone(), b),
                None => XClient::new(http.clone(), config_manager.clone()),
            };
            if let Ok(profile) = x_client.resolve_user_by_screen_name(&handle, creds).await {
                return Ok(AccountStatus {
                    platform: Platform::X,
                    configured: true,
                    valid: true,
                    account_id: Some(profile.platform_id),
                    display_name: Some(profile.display_name),
                    handle: profile.handle.or(Some(handle)),
                    avatar_url: profile.avatar_url.map(|u| normalize_https(&u)),
                    checked_at,
                    message: "X 登录态有效".to_string(),
                    present_keys,
                });
            }

            return Ok(AccountStatus {
                platform: Platform::X,
                configured: true,
                valid: true,
                account_id: None,
                display_name: Some(handle.clone()),
                handle: Some(handle),
                avatar_url: None,
                checked_at,
                message: "X 登录态有效".to_string(),
                present_keys,
            });
        }
    }

    Err(AppError::Internal {
        detail: format!("X 校验接口返回 HTTP {scode}"),
    })
}

fn extract_x_twid_user_id(cookie_header: &str) -> Option<String> {
    let pairs = parse_cookie_pairs(cookie_header);
    let raw = pairs.get("twid")?;
    let decoded = raw.replace("%3D", "=").replace("%3d", "=");
    let uid = decoded.strip_prefix("u=").unwrap_or(&decoded).trim();
    if !uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()) {
        Some(uid.to_string())
    } else {
        None
    }
}

fn normalize_https(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("https://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::models::ProxyConfig;
    use crate::net::build_http_client;

    #[test]
    fn parses_pasted_cookie_strings_for_bilibili_and_x() {
        let bili = parse_bilibili_cookie_string(
            "Cookie: buvid3=DEMO-B3; SESSDATA=demo_sess_123; bili_jct=csrf_456",
        )
        .unwrap();
        assert_eq!(bili.sessdata.as_deref(), Some("demo_sess_123"));
        assert_eq!(bili.bili_jct.as_deref(), Some("csrf_456"));
        assert_eq!(bili.buvid3.as_deref(), Some("DEMO-B3"));

        let x = parse_x_cookie_string("auth_token=tok_001\nct0=csrf_002").unwrap();
        assert_eq!(x.auth_token.as_deref(), Some("tok_001"));
        assert_eq!(x.ct0.as_deref(), Some("csrf_002"));

        assert!(parse_bilibili_cookie_string("buvid3=only").is_err());
        assert!(parse_x_cookie_string("auth_token=missing_ct0").is_err());
    }

    #[tokio::test]
    async fn verifies_bilibili_nav_logged_in_and_expired_states() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/x/web-interface/nav"))
            .and(header("Cookie", "SESSDATA=valid_sess"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{
                  "code": 0,
                  "data": {
                    "isLogin": true,
                    "mid": 2026001,
                    "uname": "ArtLover",
                    "face": "http://i0.hdslb.com/bfs/face/demo.jpg"
                  }
                }"#,
            ))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/x/web-interface/nav"))
            .and(header("Cookie", "SESSDATA=expired_sess"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"code": -101, "data": {"isLogin": false}}"#),
            )
            .mount(&server)
            .await;

        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();

        let ok_status = verify_bilibili_credentials(
            &http,
            &server.uri(),
            &BilibiliCredentials {
                sessdata: Some("valid_sess".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(ok_status.valid);
        assert_eq!(ok_status.account_id.as_deref(), Some("2026001"));
        assert_eq!(ok_status.display_name.as_deref(), Some("ArtLover"));
        assert_eq!(
            ok_status.avatar_url.as_deref(),
            Some("https://i0.hdslb.com/bfs/face/demo.jpg")
        );

        let expired = verify_bilibili_credentials(
            &http,
            &server.uri(),
            &BilibiliCredentials {
                sessdata: Some("expired_sess".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(expired.configured);
        assert!(!expired.valid);
    }

    #[tokio::test]
    async fn verifies_x_credentials_primary_and_settings_fallback() {
        let server = MockServer::start().await;
        let manager = Arc::new(XConfigManager::embedded_only());
        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();

        // Case 1: verify_credentials returns 200 directly.
        Mock::given(method("GET"))
            .and(path("/1.1/account/verify_credentials.json"))
            .and(header("x-csrf-token", "ct0_ok"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{
                  "id_str": "998877",
                  "name": "Alt Viewer",
                  "screen_name": "alt_viewer",
                  "profile_image_url_https": "https://pbs.twimg.com/profile_images/1/demo.jpg"
                }"#,
            ))
            .mount(&server)
            .await;

        let ok = verify_x_credentials(
            &http,
            &manager,
            Some(&server.uri()),
            &XCredentials {
                auth_token: Some("auth_ok".into()),
                ct0: Some("ct0_ok".into()),
                raw_cookie: None,
            },
        )
        .await
        .unwrap();
        assert!(ok.valid);
        assert_eq!(ok.handle.as_deref(), Some("alt_viewer"));
        assert_eq!(ok.display_name.as_deref(), Some("Alt Viewer"));

        // Case 2: verify_credentials returns 404 -> falls back to settings.json + UserByScreenName.
        Mock::given(method("GET"))
            .and(path("/1.1/account/verify_credentials.json"))
            .and(header("x-csrf-token", "ct0_fb"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/1.1/account/settings.json"))
            .and(header("x-csrf-token", "ct0_fb"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(r#"{"screen_name": "fallback_alt"}"#),
            )
            .mount(&server)
            .await;

        let qid = manager
            .current()
            .config
            .endpoints
            .user_by_screen_name
            .query_id;
        Mock::given(method("GET"))
            .and(path(format!("/graphql/{qid}/UserByScreenName")))
            .and(header("x-csrf-token", "ct0_fb"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{
                  "data": {
                    "user": {
                      "result": {
                        "__typename": "User",
                        "rest_id": "112233",
                        "core": { "name": "Fallback Alt", "screen_name": "fallback_alt" },
                        "avatar": { "image_url": "https://pbs.twimg.com/profile_images/2/fb.jpg" }
                      }
                    }
                  }
                }"#,
            ))
            .mount(&server)
            .await;

        let fb = verify_x_credentials(
            &http,
            &manager,
            Some(&server.uri()),
            &XCredentials {
                auth_token: Some("auth_fb".into()),
                ct0: Some("ct0_fb".into()),
                raw_cookie: None,
            },
        )
        .await
        .unwrap();
        assert!(fb.valid);
        assert_eq!(fb.account_id.as_deref(), Some("112233"));
        assert_eq!(fb.display_name.as_deref(), Some("Fallback Alt"));

        // Case 3: settings.json returns 429 on VPN IP -> genuinely probes GraphQL UserMedia.
        let media_qid = manager.current().config.endpoints.user_media.query_id;
        Mock::given(method("GET"))
            .and(path("/1.1/account/verify_credentials.json"))
            .and(header("x-csrf-token", "ct0_429"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/1.1/account/settings.json"))
            .and(header("x-csrf-token", "ct0_429"))
            .respond_with(ResponseTemplate::new(429))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path(format!("/graphql/{media_qid}/UserMedia")))
            .and(header("x-csrf-token", "ct0_429"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"data":{"user":{"result":{"timeline":{"timeline":{"instructions":[]}}}}}}"#,
            ))
            .mount(&server)
            .await;

        let rl = verify_x_credentials(
            &http,
            &manager,
            Some(&server.uri()),
            &XCredentials {
                auth_token: Some("auth_429".into()),
                ct0: Some("ct0_429".into()),
                raw_cookie: Some("auth_token=auth_429; ct0=ct0_429; twid=u%3D55667788".into()),
            },
        )
        .await
        .unwrap();
        assert!(rl.valid);
        assert_eq!(rl.account_id.as_deref(), Some("55667788"));

        // Case 4: settings.json returns 429 AND GraphQL rejects revoked token with 401 -> valid=false.
        Mock::given(method("GET"))
            .and(path("/1.1/account/verify_credentials.json"))
            .and(header("x-csrf-token", "ct0_revoked"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/1.1/account/settings.json"))
            .and(header("x-csrf-token", "ct0_revoked"))
            .respond_with(ResponseTemplate::new(429))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path(format!("/graphql/{media_qid}/UserMedia")))
            .and(header("x-csrf-token", "ct0_revoked"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;

        let revoked = verify_x_credentials(
            &http,
            &manager,
            Some(&server.uri()),
            &XCredentials {
                auth_token: Some("auth_revoked".into()),
                ct0: Some("ct0_revoked".into()),
                raw_cookie: Some("auth_token=auth_revoked; ct0=ct0_revoked; twid=u%3D55667788".into()),
            },
        )
        .await
        .unwrap();
        assert!(revoked.configured);
        assert!(!revoked.valid);
    }
}
