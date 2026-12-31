use std::sync::Arc;

use reqwest::{Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use url::Url;

use crate::error::{AppError, AppResult};
use crate::models::{ArtistProfile, FeedBatch, Platform, XFetchOptions};
use crate::net::classify_reqwest_error;
use crate::platforms::x::config::{XConfigManager, XEndpointSpec, XGraphqlConfig};
use crate::platforms::x::parser::{parse_user_by_screen_name, parse_user_media_page};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct XCredentials {
    #[serde(default)]
    pub auth_token: Option<String>,
    #[serde(default)]
    pub ct0: Option<String>,
    /// Optional raw Cookie string pasted manually by the user; `auth_token` and `ct0` are auto-parsed.
    #[serde(default)]
    pub raw_cookie: Option<String>,
}

impl XCredentials {
    /// Extracts `(cookie_header, ct0)` or returns `AppError::CookieExpired` if required tokens are absent.
    pub fn resolve_auth(&self) -> AppResult<(String, String)> {
        let mut auth_token = clean_opt(&self.auth_token).map(str::to_string);
        let mut ct0 = clean_opt(&self.ct0).map(str::to_string);

        if let Some(raw) = clean_opt(&self.raw_cookie) {
            for part in raw.split(';') {
                if let Some((k, v)) = part.trim().split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    if key == "auth_token" && auth_token.is_none() && !val.is_empty() {
                        auth_token = Some(val.to_string());
                    } else if key == "ct0" && ct0.is_none() && !val.is_empty() {
                        ct0 = Some(val.to_string());
                    }
                }
            }
        }

        let auth_token = auth_token.ok_or_else(|| AppError::CookieExpired {
            platform: Platform::X,
            detail: "缺少 auth_token，请先登录 X 账号（建议使用小号）或手动粘贴 Cookie。".to_string(),
        })?;
        let ct0 = ct0.ok_or_else(|| AppError::CookieExpired {
            platform: Platform::X,
            detail: "缺少 ct0 (CSRF Token)，请先登录 X 账号或手动粘贴完整 Cookie。".to_string(),
        })?;

        // Build a clean, deduplicated Cookie header so `ct0` always matches `x-csrf-token`
        // and stale mobile guest tokens (`gt`) never interfere with OAuth2Session requests.
        let mut pairs = std::collections::BTreeMap::new();
        if let Some(raw) = clean_opt(&self.raw_cookie) {
            for part in raw.split([';', '\n', '\r']) {
                if let Some((k, v)) = part.trim().split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    if !key.is_empty() && !val.is_empty() && key != "gt" {
                        pairs.entry(key.to_string()).or_insert_with(|| val.to_string());
                    }
                }
            }
        }
        pairs.insert("auth_token".to_string(), auth_token);
        pairs.insert("ct0".to_string(), ct0.clone());

        let cookie_header = pairs
            .into_iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");

        Ok((cookie_header, ct0))
    }
}

fn clean_opt(opt: &Option<String>) -> Option<&str> {
    opt.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

#[derive(Clone)]
pub struct XClient {
    http: Client,
    config_manager: Arc<XConfigManager>,
    api_base_override: Option<String>,
}

impl XClient {
    pub fn new(http: Client, config_manager: Arc<XConfigManager>) -> Self {
        Self {
            http,
            config_manager,
            api_base_override: None,
        }
    }

    pub fn with_base_override(
        http: Client,
        config_manager: Arc<XConfigManager>,
        api_base_override: impl Into<String>,
    ) -> Self {
        Self {
            http,
            config_manager,
            api_base_override: Some(api_base_override.into()),
        }
    }

    pub fn config_manager(&self) -> &Arc<XConfigManager> {
        &self.config_manager
    }

    /// Resolves an X `@screen_name` to numeric `rest_id` and basic artist metadata.
    pub async fn resolve_user_by_screen_name(
        &self,
        screen_name: &str,
        creds: &XCredentials,
    ) -> AppResult<ArtistProfile> {
        let handle = screen_name.trim().trim_start_matches('@');
        if handle.is_empty() {
            return Err(AppError::InvalidInput {
                message: "X 用户名不能为空".to_string(),
            });
        }

        let cfg = self.config_manager.current().config;
        let spec = &cfg.endpoints.user_by_screen_name;

        let mut variables = Map::new();
        for (k, v) in &spec.default_variables {
            variables.insert(k.clone(), v.clone());
        }
        variables.insert("screen_name".to_string(), Value::String(handle.to_string()));

        let body = self
            .execute_graphql(&cfg, spec, Value::Object(variables), creds)
            .await?;

        parse_user_by_screen_name(&body, handle)
    }

    /// Fetches one cursor-paginated batch of photos from X GraphQL `UserMedia`.
    pub async fn fetch_user_media(
        &self,
        user_id: &str,
        cursor: Option<&str>,
        creds: &XCredentials,
        options: &XFetchOptions,
    ) -> AppResult<FeedBatch> {
        let user_id = user_id.trim();
        if user_id.is_empty() || !user_id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AppError::InvalidInput {
                message: format!("X userId (rest_id) 必须为纯数字：{user_id}"),
            });
        }

        let cfg = self.config_manager.current().config;
        let spec = &cfg.endpoints.user_media;

        let mut variables = Map::new();
        for (k, v) in &spec.default_variables {
            variables.insert(k.clone(), v.clone());
        }
        variables.insert("userId".to_string(), Value::String(user_id.to_string()));
        variables.insert(
            "count".to_string(),
            Value::Number(serde_json::Number::from(options.count_per_page.clamp(1, 100))),
        );
        if let Some(c) = cursor.map(str::trim).filter(|s| !s.is_empty()) {
            variables.insert("cursor".to_string(), Value::String(c.to_string()));
        }

        let body = self
            .execute_graphql(&cfg, spec, Value::Object(variables), creds)
            .await?;

        let page = parse_user_media_page(&body, user_id, options.thumb_size)?;

        let cursor_advanced = page.next_cursor.as_deref() != cursor.map(str::trim);
        let has_more = page.has_more && cursor_advanced;

        Ok(FeedBatch {
            platform: Platform::X,
            artist_id: user_id.to_string(),
            items: page.items,
            next_cursor: page.next_cursor,
            has_more,
            paused_by_circuit_breaker: false,
            skipped_empty_pages: 0,
            fetched_pages: 1,
        })
    }

    async fn execute_graphql(
        &self,
        cfg: &XGraphqlConfig,
        spec: &XEndpointSpec,
        variables: Value,
        creds: &XCredentials,
    ) -> AppResult<String> {
        let (cookie_header, ct0) = creds.resolve_auth()?;

        let base = self
            .api_base_override
            .as_deref()
            .unwrap_or(&cfg.api_base_url)
            .trim_end_matches('/');
        let endpoint_url = format!("{base}/graphql/{}/{}", spec.query_id, spec.operation_name);

        let mut url = Url::parse(&endpoint_url).map_err(|e| AppError::InvalidInput {
            message: format!("构造 X GraphQL 请求地址失败 ({endpoint_url}): {e}"),
        })?;

        let variables_json = serde_json::to_string(&variables).map_err(|e| AppError::Internal {
            detail: format!("序列化 GraphQL variables 失败: {e}"),
        })?;

        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("variables", &variables_json);
            if !spec.features.is_empty() {
                let features_json =
                    serde_json::to_string(&spec.features).map_err(|e| AppError::Internal {
                        detail: format!("序列化 GraphQL features 失败: {e}"),
                    })?;
                pairs.append_pair("features", &features_json);
            }
            if !spec.field_toggles.is_empty() {
                let toggles_json =
                    serde_json::to_string(&spec.field_toggles).map_err(|e| AppError::Internal {
                        detail: format!("序列化 GraphQL fieldToggles 失败: {e}"),
                    })?;
                pairs.append_pair("fieldToggles", &toggles_json);
            }
        }

        let mut req = self.http.get(url);
        for (k, v) in &cfg.headers {
            req = req.header(k.as_str(), v.as_str());
        }

        let auth_header = if cfg.bearer_token.starts_with("Bearer ") {
            cfg.bearer_token.clone()
        } else {
            format!("Bearer {}", cfg.bearer_token)
        };

        req = req
            .header("authorization", auth_header)
            .header("x-csrf-token", ct0)
            .header("Cookie", cookie_header);

        let resp = req.send().await.map_err(classify_reqwest_error)?;
        check_x_http_status(resp).await
    }
}

async fn check_x_http_status(resp: Response) -> AppResult<String> {
    let status = resp.status();
    let code = status.as_u16();

    if code == 429 {
        let reset_at = resp
            .headers()
            .get("x-rate-limit-reset")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<i64>().ok());
        return Err(AppError::XRateLimited {
            reset_at,
            detail: "X GraphQL 接口返回 HTTP 429 Too Many Requests".to_string(),
        });
    }

    if code == 401 || code == 403 {
        let snippet = resp.text().await.unwrap_or_default();
        return Err(AppError::CookieExpired {
            platform: Platform::X,
            detail: format!(
                "HTTP {code}: {}",
                snippet.chars().take(180).collect::<String>()
            ),
        });
    }

    if code == 404 || code == 400 {
        let snippet = resp.text().await.unwrap_or_default();
        let lower = snippet.to_ascii_lowercase();
        if code == 400
            && (lower.contains("csrf")
                || lower.contains("authenticate")
                || lower.contains("unauthorized")
                || lower.contains("bad guest")
                || lower.contains("cookie"))
        {
            return Err(AppError::CookieExpired {
                platform: Platform::X,
                detail: format!(
                    "HTTP 400: {}",
                    snippet.chars().take(180).collect::<String>()
                ),
            });
        }
        return Err(AppError::XConfigOutdated {
            detail: format!(
                "X GraphQL 返回 HTTP {code}，queryId 或 features 可能已变更: {}",
                snippet.chars().take(180).collect::<String>()
            ),
        });
    }

    if !status.is_success() {
        return Err(AppError::Internal {
            detail: format!("X 接口返回 HTTP {code}"),
        });
    }

    resp.text().await.map_err(classify_reqwest_error)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::models::{ProxyConfig, XThumbSize};
    use crate::net::build_http_client;

    fn sample_creds() -> XCredentials {
        XCredentials {
            auth_token: Some("dummy_auth_token_001".into()),
            ct0: Some("dummy_ct0_token_001".into()),
            raw_cookie: None,
        }
    }

    #[test]
    fn parses_raw_cookie_string_into_auth_token_and_ct0() {
        let creds = XCredentials {
            raw_cookie: Some("lang=en; auth_token=tok_abc; ct0=csrf_xyz; guest_id=1".into()),
            ..Default::default()
        };
        let (cookie, ct0) = creds.resolve_auth().unwrap();
        assert_eq!(ct0, "csrf_xyz");
        assert!(cookie.contains("auth_token=tok_abc"));
        assert!(cookie.contains("ct0=csrf_xyz"));
    }

    #[tokio::test]
    async fn fetches_paginated_user_media_with_headers_and_orig_urls() {
        let server = MockServer::start().await;
        let manager = Arc::new(XConfigManager::embedded_only());
        let qid = manager.current().config.endpoints.user_media.query_id;
        let expected_path = format!("/graphql/{qid}/UserMedia");

        let page1_body = r#"{
          "data": {
            "user": {
              "result": {
                "timeline": {
                  "timeline": {
                    "instructions": [
                      {
                        "type": "TimelineAddEntries",
                        "entries": [
                          {
                            "entryId": "profile-grid-0",
                            "content": {
                              "items": [
                                {
                                  "item": {
                                    "itemContent": {
                                      "tweet_results": {
                                        "result": {
                                          "rest_id": "4001",
                                          "core": {
                                            "user_results": {
                                              "result": {
                                                "core": { "name": "Art Sample", "screen_name": "art_sample" }
                                              }
                                            }
                                          },
                                          "legacy": {
                                            "id_str": "4001",
                                            "full_text": "First page illustration",
                                            "extended_entities": {
                                              "media": [
                                                {
                                                  "media_key": "3_4001",
                                                  "type": "photo",
                                                  "media_url_https": "https://pbs.twimg.com/media/FirstPage01.jpg",
                                                  "original_info": { "width": 1600, "height": 2200 }
                                                }
                                              ]
                                            }
                                          }
                                        }
                                      }
                                    }
                                  }
                                }
                              ]
                            }
                          },
                          {
                            "entryId": "cursor-bottom-0",
                            "content": { "cursorType": "Bottom", "value": "NEXT_CUR_2" }
                          }
                        ]
                      }
                    ]
                  }
                }
              }
            }
          }
        }"#;

        Mock::given(method("GET"))
            .and(path(&expected_path))
            .and(header("x-csrf-token", "dummy_ct0_token_001"))
            .respond_with(ResponseTemplate::new(200).set_body_string(page1_body))
            .mount(&server)
            .await;

        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();
        let client = XClient::with_base_override(http, manager, server.uri());

        let batch = client
            .fetch_user_media(
                "123456789",
                None,
                &sample_creds(),
                &XFetchOptions {
                    count_per_page: 40,
                    thumb_size: XThumbSize::Small,
                },
            )
            .await
            .unwrap();

        assert_eq!(batch.items.len(), 1);
        assert!(batch.has_more);
        assert_eq!(batch.next_cursor.as_deref(), Some("NEXT_CUR_2"));
        assert_eq!(
            batch.items[0].thumb_url,
            "https://pbs.twimg.com/media/FirstPage01?format=webp&name=small"
        );
        assert_eq!(
            batch.items[0].original_url,
            "https://pbs.twimg.com/media/FirstPage01?format=jpg&name=orig"
        );
    }

    #[tokio::test]
    async fn maps_429_rate_limit_and_404_outdated_config() {
        let server = MockServer::start().await;
        let manager = Arc::new(XConfigManager::embedded_only());
        let qid = manager.current().config.endpoints.user_media.query_id;
        let expected_path = format!("/graphql/{qid}/UserMedia");

        Mock::given(method("GET"))
            .and(path(&expected_path))
            .respond_with(
                ResponseTemplate::new(429).insert_header("x-rate-limit-reset", "1800000000"),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path(&expected_path))
            .respond_with(ResponseTemplate::new(404).set_body_string("Not Found"))
            .mount(&server)
            .await;

        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();
        let client = XClient::with_base_override(http, manager, server.uri());

        let err_429 = client
            .fetch_user_media("12345", None, &sample_creds(), &XFetchOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(
            err_429,
            AppError::XRateLimited {
                reset_at: Some(1800000000),
                ..
            }
        ));

        let err_404 = client
            .fetch_user_media("12345", None, &sample_creds(), &XFetchOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(err_404, AppError::XConfigOutdated { .. }));
    }
}
