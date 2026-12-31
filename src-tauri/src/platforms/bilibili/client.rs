use std::sync::Arc;

use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::models::{BilibiliFetchOptions, FeedBatch, Platform};
use crate::net::classify_reqwest_error;
use crate::platforms::bilibili::parser::parse_space_feed_page;
use crate::platforms::bilibili::wbi::{fetch_wbi_keys, sign_wbi_query, WbiKeyCache};
use crate::platforms::{random_jitter_duration, Sleeper, TokioSleeper};

pub const BILIBILI_API_BASE: &str = "https://api.bilibili.com";

const BILIBILI_DYNAMIC_FEATURES: &str = "itemOpusStyle,listOnlyfans,opusBigCover,onlyfansVote,\
decorationCard,onlyfansAssetsV2,forwardListHidden,ugcDelete,onlyfansQaCard,commentsNewHidden";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BilibiliCredentials {
    #[serde(default)]
    pub sessdata: Option<String>,
    #[serde(default)]
    pub bili_jct: Option<String>,
    #[serde(default)]
    pub buvid3: Option<String>,
    #[serde(default)]
    pub buvid4: Option<String>,
    /// Optional raw cookie string pasted manually by the user.
    #[serde(default)]
    pub raw_cookie: Option<String>,
}

impl BilibiliCredentials {
    /// Builds a clean `Cookie` header from either structured fields or raw pasted cookies.
    pub fn to_cookie_header(&self) -> Option<String> {
        if let Some(raw) = self
            .raw_cookie
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(raw.to_string());
        }

        let mut parts = Vec::new();
        if let Some(v) = clean_opt(&self.sessdata) {
            parts.push(format!("SESSDATA={v}"));
        }
        if let Some(v) = clean_opt(&self.bili_jct) {
            parts.push(format!("bili_jct={v}"));
        }
        if let Some(v) = clean_opt(&self.buvid3) {
            parts.push(format!("buvid3={v}"));
        }
        if let Some(v) = clean_opt(&self.buvid4) {
            parts.push(format!("buvid4={v}"));
        }

        if parts.is_empty() {
            None
        } else {
            Some(parts.join("; "))
        }
    }
}

fn clean_opt(opt: &Option<String>) -> Option<&str> {
    opt.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

#[derive(Clone)]
pub struct BilibiliClient {
    http: Client,
    api_base: String,
    wbi_cache: Arc<WbiKeyCache>,
    sleeper: Arc<dyn Sleeper>,
}

impl BilibiliClient {
    pub fn new(http: Client) -> Self {
        Self {
            http,
            api_base: BILIBILI_API_BASE.to_string(),
            wbi_cache: Arc::new(WbiKeyCache::new()),
            sleeper: Arc::new(TokioSleeper),
        }
    }

    pub fn with_base_and_sleeper(
        http: Client,
        api_base: impl Into<String>,
        sleeper: Arc<dyn Sleeper>,
    ) -> Self {
        Self {
            http,
            api_base: api_base.into(),
            wbi_cache: Arc::new(WbiKeyCache::new()),
            sleeper,
        }
    }

    async fn ensure_mixin_key(&self, cookie_header: Option<&str>) -> AppResult<String> {
        if let Some(cached) = self.wbi_cache.get_valid().await {
            return Ok(cached.mixin_key);
        }
        let fresh = fetch_wbi_keys(&self.http, &self.api_base, cookie_header).await?;
        let mixin_key = fresh.mixin_key.clone();
        self.wbi_cache.set(fresh).await;
        Ok(mixin_key)
    }

    /// Fetches one visual batch of images for a Bilibili artist (`host_mid`).
    ///
    /// Implements:
    /// - WBI signing (`wts` + `w_rid`)
    /// - Silent filtering (`DYNAMIC_TYPE_DRAW` only) and multi-page buffering until
    ///   `options.target_image_count` images are collected
    /// - Mandatory randomized throttling (`400ms–800ms` by default) between buffered requests
    /// - Circuit breaker pausing once consecutive empty pages reach `max_consecutive_empty_pages`
    pub async fn fetch_artist_feed(
        &self,
        host_mid: &str,
        initial_offset: Option<&str>,
        creds: &BilibiliCredentials,
        options: &BilibiliFetchOptions,
    ) -> AppResult<FeedBatch> {
        let host_mid = host_mid.trim();
        if host_mid.is_empty() || !host_mid.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AppError::InvalidInput {
                message: format!("B 站 UID 必须为纯数字：{host_mid}"),
            });
        }

        let target_count = options.target_image_count.max(1);
        let max_empty_pages = options.max_consecutive_empty_pages.max(1);
        let cookie_header = creds.to_cookie_header();

        let mut current_offset = initial_offset
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut collected = Vec::new();
        let mut fetched_pages = 0usize;
        let mut skipped_empty_pages = 0usize;
        let mut consecutive_empty = 0usize;
        let mut has_more;
        let mut paused_by_circuit_breaker = false;
        let mut retried_wbi_refresh = false;

        loop {
            if fetched_pages > 0 {
                let delay = random_jitter_duration(options.min_delay_ms, options.max_delay_ms);
                self.sleeper.sleep(delay).await;
            }

            let mixin_key = self.ensure_mixin_key(cookie_header.as_deref()).await?;
            let offset_value = current_offset.as_deref().unwrap_or("");
            let wts = Utc::now().timestamp();

            let signed = sign_wbi_query(
                &[
                    ("host_mid", host_mid),
                    ("offset", offset_value),
                    ("timezone_offset", "-480"),
                    ("platform", "web"),
                    ("features", BILIBILI_DYNAMIC_FEATURES),
                    ("web_location", "333.999"),
                ],
                &mixin_key,
                wts,
            );

            let url = format!(
                "{}/x/polymer/web-dynamic/v1/feed/space?{}",
                self.api_base.trim_end_matches('/'),
                signed.query_string
            );

            let mut req = self
                .http
                .get(&url)
                .header(
                    "Referer",
                    format!("https://space.bilibili.com/{host_mid}/dynamic"),
                )
                .header("Origin", "https://space.bilibili.com")
                .header("Accept", "application/json, text/plain, */*");

            if let Some(ref cookie) = cookie_header {
                req = req.header("Cookie", cookie);
            }

            let resp = req.send().await.map_err(classify_reqwest_error)?;
            let status = resp.status();

            if status.as_u16() == 412 {
                self.wbi_cache.invalidate().await;
                return Err(AppError::BilibiliRiskControl {
                    api_code: Some(412),
                    detail: "空间动态接口返回 HTTP 412 Precondition Failed".to_string(),
                });
            }
            if status.as_u16() == 401 || status.as_u16() == 403 {
                return Err(AppError::CookieExpired {
                    platform: Platform::Bilibili,
                    detail: format!("空间动态接口返回 HTTP {}", status.as_u16()),
                });
            }
            if status.as_u16() == 429 {
                return Err(AppError::BilibiliRiskControl {
                    api_code: Some(429),
                    detail: "请求过于频繁（HTTP 429）".to_string(),
                });
            }
            if !status.is_success() {
                return Err(AppError::Internal {
                    detail: format!("B 站接口返回 HTTP {}", status.as_u16()),
                });
            }

            let body = resp.text().await.map_err(classify_reqwest_error)?;
            let page = match parse_space_feed_page(&body, host_mid) {
                Ok(p) => p,
                Err(AppError::BilibiliRiskControl {
                    api_code: Some(-352),
                    detail,
                }) if !retried_wbi_refresh => {
                    // Refresh WBI key once in case daily mixin_key rotated.
                    retried_wbi_refresh = true;
                    self.wbi_cache.invalidate().await;
                    let delay = random_jitter_duration(options.min_delay_ms, options.max_delay_ms);
                    self.sleeper.sleep(delay).await;
                    let _ = detail;
                    continue;
                }
                Err(err) => return Err(err),
            };

            fetched_pages += 1;

            let next_offset = page.next_offset;
            let cursor_advanced = next_offset.as_deref() != current_offset.as_deref();
            has_more = page.has_more && next_offset.is_some() && cursor_advanced;
            current_offset = next_offset;

            if page.items.is_empty() {
                consecutive_empty += 1;
                skipped_empty_pages += 1;

                if consecutive_empty >= max_empty_pages && has_more {
                    paused_by_circuit_breaker = true;
                    break;
                }
            } else {
                consecutive_empty = 0;
                collected.extend(page.items);
            }

            if collected.len() >= target_count || !has_more {
                break;
            }
        }

        Ok(FeedBatch {
            platform: Platform::Bilibili,
            artist_id: host_mid.to_string(),
            items: collected,
            next_cursor: current_offset,
            has_more,
            paused_by_circuit_breaker,
            skipped_empty_pages,
            fetched_pages,
        })
    }

    /// Lightweight best-effort artist profile lookup via `/x/web-interface/card`.
    /// Returns `(display_name, avatar_url)` when available.
    pub async fn fetch_artist_card(
        &self,
        host_mid: &str,
        creds: &BilibiliCredentials,
    ) -> Option<(String, Option<String>)> {
        let url = format!(
            "{}/x/web-interface/card?mid={}&photo=false",
            self.api_base.trim_end_matches('/'),
            host_mid.trim()
        );
        let mut req = self
            .http
            .get(&url)
            .header("Referer", "https://www.bilibili.com/")
            .header("Accept", "application/json, text/plain, */*");
        if let Some(cookie) = creds.to_cookie_header() {
            req = req.header("Cookie", cookie);
        }

        let resp = req.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let val: serde_json::Value = resp.json().await.ok()?;
        if val.get("code").and_then(serde_json::Value::as_i64) != Some(0) {
            return None;
        }
        let card = val.pointer("/data/card")?;
        let name = card
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())?
            .to_string();
        let face = card
            .get("face")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                if let Some(rest) = s.strip_prefix("http://") {
                    format!("https://{rest}")
                } else {
                    s.to_string()
                }
            });
        Some((name, face))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Duration;

    use async_trait::async_trait;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::models::ProxyConfig;
    use crate::net::build_http_client;

    #[derive(Default)]
    struct RecordingSleeper {
        recorded: Mutex<Vec<Duration>>,
    }

    impl RecordingSleeper {
        fn durations(&self) -> Vec<Duration> {
            self.recorded.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl Sleeper for RecordingSleeper {
        async fn sleep(&self, duration: Duration) {
            self.recorded.lock().unwrap().push(duration);
        }
    }

    async fn mount_nav(server: &MockServer) {
        let nav_body = r#"{
          "code": 0,
          "data": {
            "wbi_img": {
              "img_url": "https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png",
              "sub_url": "https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png"
            }
          }
        }"#;
        Mock::given(method("GET"))
            .and(path("/x/web-interface/nav"))
            .respond_with(ResponseTemplate::new(200).set_body_string(nav_body))
            .mount(server)
            .await;
    }

    fn make_draw_page(offset: &str, has_more: bool, post_id: &str, pic_count: usize) -> String {
        let pics = (0..pic_count)
            .map(|i| {
                format!(
                    r#"{{"src":"https://i0.hdslb.com/bfs/new_dyn/{post_id}_{i}.jpg@720w.webp","width":1200,"height":1600}}"#
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        format!(
            r#"{{
              "code": 0,
              "data": {{
                "has_more": {has_more},
                "offset": "{offset}",
                "items": [
                  {{
                    "id_str": "fwd_{post_id}",
                    "type": "DYNAMIC_TYPE_FORWARD",
                    "modules": {{}}
                  }},
                  {{
                    "id_str": "{post_id}",
                    "type": "DYNAMIC_TYPE_DRAW",
                    "modules": {{
                      "module_author": {{"name": "SampleArtist", "pub_ts": 1735000000}},
                      "module_dynamic": {{
                        "desc": {{"text": "Artwork batch {post_id}"}},
                        "major": {{
                          "type": "MAJOR_TYPE_DRAW",
                          "draw": {{"items": [{pics}]}}
                        }}
                      }}
                    }}
                  }}
                ]
              }}
            }}"#
        )
    }

    fn make_empty_page(offset: &str, has_more: bool, idx: usize) -> String {
        format!(
            r#"{{
              "code": 0,
              "data": {{
                "has_more": {has_more},
                "offset": "{offset}",
                "items": [
                  {{"id_str": "word_{idx}", "type": "DYNAMIC_TYPE_WORD", "modules": {{}}}},
                  {{"id_str": "av_{idx}", "type": "DYNAMIC_TYPE_AV", "modules": {{}}}}
                ]
              }}
            }}"#
        )
    }

    #[tokio::test]
    async fn buffers_pages_with_throttling_until_target_count_met() {
        let server = MockServer::start().await;
        mount_nav(&server).await;

        // Page 1 (empty offset): 2 images
        Mock::given(method("GET"))
            .and(path("/x/polymer/web-dynamic/v1/feed/space"))
            .and(query_param("host_mid", "10001"))
            .and(query_param("offset", ""))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(make_draw_page("off_2", true, "p1", 2)),
            )
            .mount(&server)
            .await;

        // Page 2: 0 images (only text + video) -> silently skipped
        Mock::given(method("GET"))
            .and(path("/x/polymer/web-dynamic/v1/feed/space"))
            .and(query_param("offset", "off_2"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(make_empty_page("off_3", true, 2)),
            )
            .mount(&server)
            .await;

        // Page 3: 3 images -> total 5 >= target 4 -> stops buffering
        Mock::given(method("GET"))
            .and(path("/x/polymer/web-dynamic/v1/feed/space"))
            .and(query_param("offset", "off_3"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(make_draw_page("off_4", true, "p3", 3)),
            )
            .mount(&server)
            .await;

        let sleeper = Arc::new(RecordingSleeper::default());
        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();
        let client = BilibiliClient::with_base_and_sleeper(http, server.uri(), sleeper.clone());

        let opts = BilibiliFetchOptions {
            target_image_count: 4,
            max_consecutive_empty_pages: 5,
            min_delay_ms: 400,
            max_delay_ms: 800,
        };

        let batch = client
            .fetch_artist_feed("10001", None, &BilibiliCredentials::default(), &opts)
            .await
            .unwrap();

        assert_eq!(batch.items.len(), 5);
        assert_eq!(batch.fetched_pages, 3);
        assert_eq!(batch.skipped_empty_pages, 1);
        assert!(!batch.paused_by_circuit_breaker);
        assert!(batch.has_more);
        assert_eq!(batch.next_cursor.as_deref(), Some("off_4"));

        // Verify original URL stripped `@720w.webp` and thumb appended `@640w.webp`.
        assert_eq!(
            batch.items[0].original_url,
            "https://i0.hdslb.com/bfs/new_dyn/p1_0.jpg"
        );
        assert_eq!(
            batch.items[0].thumb_url,
            "https://i0.hdslb.com/bfs/new_dyn/p1_0.jpg@640w.webp"
        );

        // Two inter-page sleeps happened between 3 pages, each within 400..=800ms.
        let sleeps = sleeper.durations();
        assert_eq!(sleeps.len(), 2);
        for d in sleeps {
            assert!(d >= Duration::from_millis(400) && d <= Duration::from_millis(800));
        }
    }

    #[tokio::test]
    async fn triggers_circuit_breaker_after_five_consecutive_empty_pages() {
        let server = MockServer::start().await;
        mount_nav(&server).await;

        let offsets = ["", "e1", "e2", "e3", "e4", "e5"];
        for idx in 0..5 {
            Mock::given(method("GET"))
                .and(path("/x/polymer/web-dynamic/v1/feed/space"))
                .and(query_param("offset", offsets[idx]))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_string(make_empty_page(offsets[idx + 1], true, idx)),
                )
                .mount(&server)
                .await;
        }

        // Page 6 has images, reachable when user manually clicks "continue" with `e5`.
        Mock::given(method("GET"))
            .and(path("/x/polymer/web-dynamic/v1/feed/space"))
            .and(query_param("offset", "e5"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(make_draw_page("e6", false, "p6", 2)),
            )
            .mount(&server)
            .await;

        let sleeper = Arc::new(RecordingSleeper::default());
        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();
        let client = BilibiliClient::with_base_and_sleeper(http, server.uri(), sleeper.clone());

        let opts = BilibiliFetchOptions::default();

        // First call: hits 5 empty pages and pauses with circuit breaker flag.
        let paused = client
            .fetch_artist_feed("10002", None, &BilibiliCredentials::default(), &opts)
            .await
            .unwrap();
        assert!(paused.paused_by_circuit_breaker);
        assert!(paused.items.is_empty());
        assert_eq!(paused.skipped_empty_pages, 5);
        assert!(paused.has_more);
        assert_eq!(paused.next_cursor.as_deref(), Some("e5"));

        // Second call: user manually continues from cursor `e5` and gets the images on page 6.
        let resumed = client
            .fetch_artist_feed(
                "10002",
                paused.next_cursor.as_deref(),
                &BilibiliCredentials::default(),
                &opts,
            )
            .await
            .unwrap();
        assert!(!resumed.paused_by_circuit_breaker);
        assert_eq!(resumed.items.len(), 2);
        assert!(!resumed.has_more);
    }

    #[tokio::test]
    async fn returns_risk_control_on_http_412() {
        let server = MockServer::start().await;
        mount_nav(&server).await;

        Mock::given(method("GET"))
            .and(path("/x/polymer/web-dynamic/v1/feed/space"))
            .respond_with(ResponseTemplate::new(412))
            .mount(&server)
            .await;

        let sleeper = Arc::new(RecordingSleeper::default());
        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();
        let client = BilibiliClient::with_base_and_sleeper(http, server.uri(), sleeper);

        let err = client
            .fetch_artist_feed(
                "10003",
                None,
                &BilibiliCredentials::default(),
                &BilibiliFetchOptions::default(),
            )
            .await
            .unwrap_err();

        assert!(matches!(
            err,
            AppError::BilibiliRiskControl {
                api_code: Some(412),
                ..
            }
        ));
    }
}
