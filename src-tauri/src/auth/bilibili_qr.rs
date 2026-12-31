//! Bilibili official QR / App deep-link authorization flow.
//!
//! - Desktop: renders `url` as a QR code for Bilibili mobile scan.
//! - Android: launches `bilibili://browser/?url=<encoded>` directly into the official Bilibili App
//!   native confirmation screen, then polls `qrcode/poll` to extract `SESSDATA` & `bili_jct`.

use std::collections::BTreeMap;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::auth::AccountStatus;
use crate::error::{AppError, AppResult};
use crate::net::classify_reqwest_error;
use crate::platforms::bilibili::BilibiliCredentials;

pub const BILIBILI_PASSPORT_BASE: &str = "https://passport.bilibili.com";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BilibiliQrSession {
    pub url: String,
    pub qrcode_key: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BilibiliQrState {
    Waiting,
    Scanned,
    Expired,
    Confirmed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BilibiliQrPollOutcome {
    pub status: BilibiliQrState,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountStatus>,
}

pub enum RawQrPollResult {
    Waiting(String),
    Scanned(String),
    Expired(String),
    Confirmed(BilibiliCredentials),
}

pub async fn generate_bilibili_qr(
    http: &Client,
    passport_base: &str,
) -> AppResult<BilibiliQrSession> {
    let endpoint = format!(
        "{}/x/passport-login/web/qrcode/generate",
        passport_base.trim_end_matches('/')
    );
    let resp = http
        .get(&endpoint)
        .header("Referer", "https://passport.bilibili.com/login")
        .header("Origin", "https://passport.bilibili.com")
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    if !resp.status().is_success() {
        return Err(AppError::Internal {
            detail: format!("获取 B 站登录二维码失败（HTTP {}）", resp.status().as_u16()),
        });
    }

    let root: Value = resp.json().await.map_err(|e| AppError::ParseError {
        detail: format!("解析 B 站二维码响应失败: {e}"),
    })?;

    let code = root.get("code").and_then(Value::as_i64).unwrap_or(-1);
    if code != 0 {
        let msg = root
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("未知错误");
        return Err(AppError::Internal {
            detail: format!("生成 B 站登录二维码失败 (code={code}): {msg}"),
        });
    }

    let url = root
        .pointer("/data/url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::ParseError {
            detail: "B 站二维码接口未返回 url".to_string(),
        })?
        .to_string();

    let qrcode_key = root
        .pointer("/data/qrcode_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::ParseError {
            detail: "B 站二维码接口未返回 qrcode_key".to_string(),
        })?
        .to_string();

    Ok(BilibiliQrSession { url, qrcode_key })
}

pub async fn poll_bilibili_qr_raw(
    http: &Client,
    passport_base: &str,
    qrcode_key: &str,
) -> AppResult<RawQrPollResult> {
    let key = qrcode_key.trim();
    if key.is_empty() {
        return Err(AppError::InvalidInput {
            message: "缺少二维码会话参数".to_string(),
        });
    }

    let mut url = Url::parse(&format!(
        "{}/x/passport-login/web/qrcode/poll",
        passport_base.trim_end_matches('/')
    ))
    .map_err(|e| AppError::Internal {
        detail: format!("构造轮询地址失败: {e}"),
    })?;
    url.query_pairs_mut().append_pair("qrcode_key", key);

    let resp = http
        .get(url)
        .header("Referer", "https://passport.bilibili.com/login")
        .header("Origin", "https://passport.bilibili.com")
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    if !resp.status().is_success() {
        return Err(AppError::Internal {
            detail: format!("查询 B 站授权状态失败（HTTP {}）", resp.status().as_u16()),
        });
    }

    // Collect cookies from `Set-Cookie` response headers first.
    let mut cookies = BTreeMap::new();
    for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
        if let Ok(raw) = val.to_str() {
            if let Some(first_pair) = raw.split(';').next() {
                if let Some((k, v)) = first_pair.split_once('=') {
                    let ck = k.trim();
                    let cv = v.trim();
                    if !ck.is_empty() && !cv.is_empty() {
                        cookies.insert(ck.to_string(), cv.to_string());
                    }
                }
            }
        }
    }

    let root: Value = resp.json().await.map_err(|e| AppError::ParseError {
        detail: format!("解析 B 站授权轮询响应失败: {e}"),
    })?;

    let data_code = root
        .pointer("/data/code")
        .and_then(Value::as_i64)
        .unwrap_or(-1);

    match data_code {
        86101 => Ok(RawQrPollResult::Waiting("等待扫码或授权确认".to_string())),
        86090 => Ok(RawQrPollResult::Scanned("已扫码，请在 B 站中点击确认登录".to_string())),
        86038 => Ok(RawQrPollResult::Expired("授权二维码已过期，请刷新重试".to_string())),
        0 => {
            // Bilibili also embeds auth cookies in `data.url` query parameters.
            if let Some(callback_url) = root.pointer("/data/url").and_then(Value::as_str) {
                if let Ok(parsed) = Url::parse(callback_url) {
                    for (k, v) in parsed.query_pairs() {
                        let key_str = k.trim();
                        let val_str = v.trim();
                        if matches!(
                            key_str,
                            "SESSDATA" | "bili_jct" | "DedeUserID" | "DedeUserID__ckMd5" | "sid"
                        ) && !val_str.is_empty()
                        {
                            cookies
                                .entry(key_str.to_string())
                                .or_insert_with(|| val_str.to_string());
                        }
                    }
                }
            }

            let Some(sessdata) = cookies.get("SESSDATA").cloned() else {
                return Err(AppError::ParseError {
                    detail: "B 站已确认授权，但未在响应中拿到 SESSDATA".to_string(),
                });
            };

            let raw_cookie = cookies
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ");

            Ok(RawQrPollResult::Confirmed(BilibiliCredentials {
                sessdata: Some(sessdata),
                bili_jct: cookies.get("bili_jct").cloned(),
                buvid3: cookies.get("buvid3").cloned(),
                buvid4: cookies.get("buvid4").cloned(),
                raw_cookie: Some(raw_cookie),
            }))
        }
        other => {
            let msg = root
                .pointer("/data/message")
                .and_then(Value::as_str)
                .unwrap_or("授权状态异常");
            Err(AppError::Internal {
                detail: format!("B 站授权失败 (code={other}): {msg}"),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::models::ProxyConfig;
    use crate::net::build_http_client;

    #[tokio::test]
    async fn generates_and_polls_bilibili_qr_until_confirmed() {
        let server = MockServer::start().await;
        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();

        Mock::given(method("GET"))
            .and(path("/x/passport-login/web/qrcode/generate"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{
                  "code": 0,
                  "data": {
                    "url": "https://passport.bilibili.com/h5-app/passport/login/scan?navhide=1&qrcode_key=qr_demo_001",
                    "qrcode_key": "qr_demo_001"
                  }
                }"#,
            ))
            .mount(&server)
            .await;

        let session = generate_bilibili_qr(&http, &server.uri()).await.unwrap();
        assert_eq!(session.qrcode_key, "qr_demo_001");
        assert!(session.url.contains("qrcode_key=qr_demo_001"));

        // Waiting -> Scanned -> Confirmed
        Mock::given(method("GET"))
            .and(path("/x/passport-login/web/qrcode/poll"))
            .and(query_param("qrcode_key", "qr_demo_001"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"code":0,"data":{"code":86101,"message":"未扫码"}}"#),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/x/passport-login/web/qrcode/poll"))
            .and(query_param("qrcode_key", "qr_demo_001"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"code":0,"data":{"code":86090,"message":"已扫码未确认"}}"#),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/x/passport-login/web/qrcode/poll"))
            .and(query_param("qrcode_key", "qr_demo_001"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Set-Cookie", "SESSDATA=qr_sess_ok; Path=/; HttpOnly")
                    .insert_header("Set-Cookie", "bili_jct=qr_csrf_ok; Path=/")
                    .set_body_string(
                        r#"{"code":0,"data":{"code":0,"url":"https://passport.biligame.com/x/passport-login/web/crossDomain?DedeUserID=10086&SESSDATA=qr_sess_ok&bili_jct=qr_csrf_ok"}}"#,
                    ),
            )
            .mount(&server)
            .await;

        assert!(matches!(
            poll_bilibili_qr_raw(&http, &server.uri(), "qr_demo_001")
                .await
                .unwrap(),
            RawQrPollResult::Waiting(_)
        ));
        assert!(matches!(
            poll_bilibili_qr_raw(&http, &server.uri(), "qr_demo_001")
                .await
                .unwrap(),
            RawQrPollResult::Scanned(_)
        ));
        match poll_bilibili_qr_raw(&http, &server.uri(), "qr_demo_001")
            .await
            .unwrap()
        {
            RawQrPollResult::Confirmed(creds) => {
                assert_eq!(creds.sessdata.as_deref(), Some("qr_sess_ok"));
                assert_eq!(creds.bili_jct.as_deref(), Some("qr_csrf_ok"));
            }
            _ => panic!("expected confirmed QR result"),
        }
    }
}
