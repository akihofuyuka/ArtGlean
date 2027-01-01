use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::error::{AppError, AppResult};
use crate::net::classify_reqwest_error;

/// Compiled-in fallback X GraphQL configuration so the app always works offline or on first boot.
pub const EMBEDDED_X_GRAPHQL_CONFIG: &str =
    include_str!("../../../resources/x_graphql_config.json");

/// Official repository raw URL used when checking for X interface config updates without a custom URL.
pub const DEFAULT_X_REMOTE_CONFIG_URL: &str =
    "https://raw.githubusercontent.com/akihofuyuka/ArtGlean/main/src-tauri/resources/x_graphql_config.json";

/// Maximum accepted remote X GraphQL config response size (1 MiB).
const MAX_REMOTE_CONFIG_BYTES: usize = 1024 * 1024;

const REMOTE_CACHE_FILENAME: &str = "x_graphql_remote_cache.json";
const MANUAL_OVERRIDE_FILENAME: &str = "x_graphql_manual_override.json";

/// Resolves a user-supplied remote config URL into `(fetch_url, custom_url_to_persist)`.
/// Blank input or the built-in official URL resolves to `DEFAULT_X_REMOTE_CONFIG_URL`
/// with `custom_url_to_persist = None`, so using the official one-click update does not
/// register a background startup remote subscription.
pub fn resolve_remote_config_url(input: &str) -> (String, Option<String>) {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == DEFAULT_X_REMOTE_CONFIG_URL {
        (DEFAULT_X_REMOTE_CONFIG_URL.to_string(), None)
    } else {
        (trimmed.to_string(), Some(trimmed.to_string()))
    }
}

fn normalize_custom_remote_url(remote_url: Option<String>) -> Option<String> {
    remote_url.and_then(|s| resolve_remote_config_url(&s).1)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct XGraphqlConfig {
    pub version: String,
    #[serde(default)]
    pub updated_at: Option<String>,
    pub api_base_url: String,
    pub bearer_token: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    pub endpoints: XEndpointsConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct XEndpointsConfig {
    pub user_media: XEndpointSpec,
    pub user_by_screen_name: XEndpointSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct XEndpointSpec {
    pub query_id: String,
    pub operation_name: String,
    #[serde(default)]
    pub default_variables: BTreeMap<String, Value>,
    #[serde(default)]
    pub features: BTreeMap<String, bool>,
    #[serde(default)]
    pub field_toggles: BTreeMap<String, bool>,
}

impl XGraphqlConfig {
    pub fn embedded_default() -> Self {
        serde_json::from_str(EMBEDDED_X_GRAPHQL_CONFIG)
            .expect("bundled resources/x_graphql_config.json must be valid JSON")
    }

    pub fn from_json_str(raw: &str) -> AppResult<Self> {
        let cleaned = raw.trim_start_matches('\u{feff}');
        let parsed: Self = serde_json::from_str(cleaned).map_err(|e| AppError::InvalidInput {
            message: format!("X GraphQL 配置 JSON 格式不正确: {e}"),
        })?;
        parsed.validate()?;
        Ok(parsed)
    }

    pub fn validate(&self) -> AppResult<()> {
        if self.version.trim().is_empty() {
            return Err(AppError::InvalidInput {
                message: "X 配置缺少 version 字段".to_string(),
            });
        }
        validate_api_base_url(&self.api_base_url)?;
        if self.bearer_token.trim().is_empty() {
            return Err(AppError::InvalidInput {
                message: "X 配置缺少 bearer_token".to_string(),
            });
        }
        validate_endpoint("user_media", &self.endpoints.user_media)?;
        validate_endpoint("user_by_screen_name", &self.endpoints.user_by_screen_name)?;
        Ok(())
    }
}

fn validate_api_base_url(raw: &str) -> AppResult<()> {
    let parsed = Url::parse(raw.trim()).map_err(|_| AppError::InvalidInput {
        message: format!("X 配置 api_base_url 无效: {raw}"),
    })?;
    if parsed.scheme() != "https" {
        return Err(AppError::InvalidInput {
            message: format!("X 配置 api_base_url 必须使用 https://: {raw}"),
        });
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::InvalidInput {
            message: format!("X 配置 api_base_url 不允许包含凭据信息: {raw}"),
        });
    }
    if let Some(port) = parsed.port() {
        if port != 443 {
            return Err(AppError::InvalidInput {
                message: format!("X 配置 api_base_url 不允许使用非标准端口: {raw}"),
            });
        }
    }
    let host = parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_default();
    let allowed = host == "x.com"
        || host.ends_with(".x.com")
        || host == "twitter.com"
        || host.ends_with(".twitter.com");
    if !allowed {
        return Err(AppError::InvalidInput {
            message: format!("X 配置 api_base_url 仅允许官方域名（x.com / twitter.com）: {raw}"),
        });
    }
    Ok(())
}

fn validate_endpoint(label: &str, spec: &XEndpointSpec) -> AppResult<()> {
    if spec.query_id.trim().is_empty() {
        return Err(AppError::InvalidInput {
            message: format!("X 配置 endpoints.{label}.query_id 不能为空"),
        });
    }
    if spec.operation_name.trim().is_empty() {
        return Err(AppError::InvalidInput {
            message: format!("X 配置 endpoints.{label}.operation_name 不能为空"),
        });
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum XConfigSource {
    ManualOverride,
    RemoteCache,
    EmbeddedFallback,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct XConfigSnapshot {
    pub config: XGraphqlConfig,
    pub source: XConfigSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_version: Option<String>,
}

#[derive(Debug)]
struct ConfigLayers {
    embedded: XGraphqlConfig,
    remote_cache: Option<XGraphqlConfig>,
    manual_override: Option<XGraphqlConfig>,
    remote_url: Option<String>,
}

impl ConfigLayers {
    fn snapshot(&self) -> XConfigSnapshot {
        let remote_version = self.remote_cache.as_ref().map(|c| c.version.clone());
        if let Some(ref manual) = self.manual_override {
            return XConfigSnapshot {
                config: manual.clone(),
                source: XConfigSource::ManualOverride,
                remote_url: self.remote_url.clone(),
                remote_version,
            };
        }
        if let Some(ref remote) = self.remote_cache {
            return XConfigSnapshot {
                config: remote.clone(),
                source: XConfigSource::RemoteCache,
                remote_url: self.remote_url.clone(),
                remote_version,
            };
        }
        XConfigSnapshot {
            config: self.embedded.clone(),
            source: XConfigSource::EmbeddedFallback,
            remote_url: self.remote_url.clone(),
            remote_version,
        }
    }
}

/// Manages X GraphQL hot-updatable configuration with strict precedence:
/// `ManualOverride` > `RemoteCache` > `EmbeddedFallback`.
pub struct XConfigManager {
    storage_dir: Option<PathBuf>,
    layers: RwLock<ConfigLayers>,
    refresh_seq: AtomicU64,
}

impl XConfigManager {
    /// Creates an in-memory manager initialized with the compiled-in fallback config.
    pub fn embedded_only() -> Self {
        let embedded = XGraphqlConfig::embedded_default();
        Self {
            storage_dir: None,
            layers: RwLock::new(ConfigLayers {
                embedded,
                remote_cache: None,
                manual_override: None,
                remote_url: None,
            }),
            refresh_seq: AtomicU64::new(0),
        }
    }

    /// Loads cached remote config and manual override from `storage_dir`,
    /// safely falling back to the embedded JSON if any file is absent or malformed.
    pub fn load_from_dir(storage_dir: PathBuf, remote_url: Option<String>) -> Self {
        let embedded = XGraphqlConfig::embedded_default();
        let remote_cache = read_valid_config_file(&storage_dir.join(REMOTE_CACHE_FILENAME));
        let manual_override = read_valid_config_file(&storage_dir.join(MANUAL_OVERRIDE_FILENAME));

        Self {
            storage_dir: Some(storage_dir),
            layers: RwLock::new(ConfigLayers {
                embedded,
                remote_cache,
                manual_override,
                remote_url: normalize_custom_remote_url(remote_url),
            }),
            refresh_seq: AtomicU64::new(0),
        }
    }

    pub fn current(&self) -> XConfigSnapshot {
        self.layers
            .read()
            .expect("XConfigManager lock poisoned")
            .snapshot()
    }

    /// Silently fetches and validates an updated X GraphQL JSON config from `remote_url`.
    /// Blank input falls back to `DEFAULT_X_REMOTE_CONFIG_URL`.
    /// On network, size-limit, or schema errors, keeps the existing working config untouched.
    pub async fn refresh_from_remote(
        &self,
        http: &Client,
        remote_url: &str,
    ) -> AppResult<XConfigSnapshot> {
        let (fetch_url, custom_url) = resolve_remote_config_url(remote_url);
        if !fetch_url.starts_with("http://") && !fetch_url.starts_with("https://") {
            return Err(AppError::InvalidInput {
                message: format!("远端配置地址必须以 http:// 或 https:// 开头：{fetch_url}"),
            });
        }

        let seq = self.refresh_seq.fetch_add(1, Ordering::SeqCst) + 1;

        let mut resp = http
            .get(&fetch_url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(classify_reqwest_error)?;

        if !resp.status().is_success() {
            return Err(AppError::NetworkProxy {
                detail: format!("拉取远端 X 配置失败：HTTP {}", resp.status().as_u16()),
            });
        }

        if let Some(content_len) = resp.content_length() {
            if content_len > MAX_REMOTE_CONFIG_BYTES as u64 {
                return Err(AppError::InvalidInput {
                    message: format!(
                        "远端 X 配置文件过大（超过 {} MB）",
                        MAX_REMOTE_CONFIG_BYTES / (1024 * 1024)
                    ),
                });
            }
        }

        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(classify_reqwest_error)? {
            if bytes.len().saturating_add(chunk.len()) > MAX_REMOTE_CONFIG_BYTES {
                return Err(AppError::InvalidInput {
                    message: format!(
                        "远端 X 配置文件过大（超过 {} MB）",
                        MAX_REMOTE_CONFIG_BYTES / (1024 * 1024)
                    ),
                });
            }
            bytes.extend_from_slice(&chunk);
        }

        let body = String::from_utf8(bytes).map_err(|_| AppError::InvalidInput {
            message: "远端 X 配置不是有效的 UTF-8 文本".to_string(),
        })?;
        let validated = XGraphqlConfig::from_json_str(&body)?;

        let mut guard = self.layers.write().expect("XConfigManager lock poisoned");
        if self.refresh_seq.load(Ordering::SeqCst) != seq {
            // A newer refresh was initiated while this request was in flight; discard stale result.
            return Ok(guard.snapshot());
        }

        if let Some(ref dir) = self.storage_dir {
            write_config_file(&dir.join(REMOTE_CACHE_FILENAME), &validated)?;
        }

        guard.remote_cache = Some(validated);
        guard.remote_url = custom_url;
        Ok(guard.snapshot())
    }

    /// Applies a user-supplied JSON override (highest priority) and persists it locally.
    pub fn set_manual_override(&self, raw_json: &str) -> AppResult<XConfigSnapshot> {
        let validated = XGraphqlConfig::from_json_str(raw_json)?;

        if let Some(ref dir) = self.storage_dir {
            write_config_file(&dir.join(MANUAL_OVERRIDE_FILENAME), &validated)?;
        }

        let mut guard = self.layers.write().expect("XConfigManager lock poisoned");
        guard.manual_override = Some(validated);
        Ok(guard.snapshot())
    }

    /// Removes any user manual override and falls back to remote cache or embedded config.
    pub fn clear_manual_override(&self) -> AppResult<XConfigSnapshot> {
        if let Some(ref dir) = self.storage_dir {
            let path = dir.join(MANUAL_OVERRIDE_FILENAME);
            if path.exists() {
                std::fs::remove_file(path)?;
            }
        }

        let mut guard = self.layers.write().expect("XConfigManager lock poisoned");
        guard.manual_override = None;
        Ok(guard.snapshot())
    }
}

fn read_valid_config_file(path: &Path) -> Option<XGraphqlConfig> {
    let raw = std::fs::read_to_string(path).ok()?;
    XGraphqlConfig::from_json_str(&raw).ok()
}

fn write_config_file(path: &Path, config: &XGraphqlConfig) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let pretty = serde_json::to_string_pretty(config).map_err(|e| AppError::Internal {
        detail: format!("序列化 X 配置失败: {e}"),
    })?;
    let tmp_path = path.with_extension("json.tmp");
    std::fs::write(&tmp_path, pretty)?;
    std::fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tempfile::tempdir;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::models::ProxyConfig;
    use crate::net::build_http_client;

    #[test]
    fn embedded_fallback_config_is_valid() {
        let cfg = XGraphqlConfig::embedded_default();
        assert!(cfg.validate().is_ok());
        assert_eq!(cfg.endpoints.user_media.operation_name, "UserMedia");
        assert_eq!(
            cfg.endpoints.user_by_screen_name.operation_name,
            "UserByScreenName"
        );
        assert!(!cfg.endpoints.user_media.features.is_empty());
    }

    #[tokio::test]
    async fn hot_update_precedence_and_corrupt_remote_rollback() {
        let dir = tempdir().unwrap();
        let manager = XConfigManager::load_from_dir(dir.path().to_path_buf(), None);

        // 1. Starts with embedded fallback.
        let initial = manager.current();
        assert_eq!(initial.source, XConfigSource::EmbeddedFallback);
        let original_qid = initial.config.endpoints.user_media.query_id.clone();

        // 2. Fetch valid remote update -> switches to RemoteCache and persists to disk.
        let mut remote_cfg = initial.config.clone();
        remote_cfg.version = "2027.01.remote".into();
        remote_cfg.endpoints.user_media.query_id = "REMOTE_NEW_QUERY_ID".into();

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/x_config_valid.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&remote_cfg))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/x_config_bad.json"))
            .respond_with(ResponseTemplate::new(200).set_body_string("{not valid json"))
            .mount(&server)
            .await;

        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();
        let updated = manager
            .refresh_from_remote(&http, &format!("{}/x_config_valid.json", server.uri()))
            .await
            .unwrap();
        assert_eq!(updated.source, XConfigSource::RemoteCache);
        assert_eq!(
            updated.config.endpoints.user_media.query_id,
            "REMOTE_NEW_QUERY_ID"
        );

        // 3. Invalid remote response fails cleanly without overwriting cached working config.
        assert!(manager
            .refresh_from_remote(&http, &format!("{}/x_config_bad.json", server.uri()))
            .await
            .is_err());
        assert_eq!(
            manager.current().config.endpoints.user_media.query_id,
            "REMOTE_NEW_QUERY_ID"
        );

        // 4. Manual override takes highest priority over remote cache while preserving remote_version.
        let mut manual_cfg = remote_cfg.clone();
        manual_cfg.version = "2027.01.manual".into();
        manual_cfg.endpoints.user_media.query_id = "MANUAL_OVERRIDE_ID".into();
        let manual_json = serde_json::to_string(&manual_cfg).unwrap();
        let after_manual = manager.set_manual_override(&manual_json).unwrap();
        assert_eq!(after_manual.source, XConfigSource::ManualOverride);
        assert_eq!(after_manual.remote_version.as_deref(), Some("2027.01.remote"));
        assert_eq!(
            after_manual.config.endpoints.user_media.query_id,
            "MANUAL_OVERRIDE_ID"
        );

        // 5. Reloading from disk restores manual override; clearing drops back to remote cache.
        let reloaded = XConfigManager::load_from_dir(dir.path().to_path_buf(), None);
        assert_eq!(reloaded.current().source, XConfigSource::ManualOverride);

        let cleared = reloaded.clear_manual_override().unwrap();
        assert_eq!(cleared.source, XConfigSource::RemoteCache);
        assert_eq!(
            cleared.config.endpoints.user_media.query_id,
            "REMOTE_NEW_QUERY_ID"
        );
        assert_ne!(original_qid, "REMOTE_NEW_QUERY_ID");
    }

    #[test]
    fn resolve_remote_config_url_falls_back_to_default_without_persisting_custom() {
        let (url, custom) = resolve_remote_config_url("   ");
        assert_eq!(url, DEFAULT_X_REMOTE_CONFIG_URL);
        assert!(custom.is_none());

        let (url, custom) = resolve_remote_config_url(DEFAULT_X_REMOTE_CONFIG_URL);
        assert_eq!(url, DEFAULT_X_REMOTE_CONFIG_URL);
        assert!(custom.is_none());

        let (url, custom) = resolve_remote_config_url("  https://example.com/custom.json  ");
        assert_eq!(url, "https://example.com/custom.json");
        assert_eq!(custom.as_deref(), Some("https://example.com/custom.json"));

        // Loading a manager with the built-in default URL stored in old DB normalizes it away.
        let dir = tempdir().unwrap();
        let mgr = XConfigManager::load_from_dir(
            dir.path().to_path_buf(),
            Some(DEFAULT_X_REMOTE_CONFIG_URL.to_string()),
        );
        assert!(mgr.current().remote_url.is_none());
    }

    #[test]
    fn validate_api_base_url_blocks_untrusted_hosts_and_schemes() {
        assert!(validate_api_base_url("https://x.com/i/api").is_ok());
        assert!(validate_api_base_url("https://api.x.com/i/api").is_ok());
        assert!(validate_api_base_url("https://twitter.com/i/api").is_ok());
        assert!(validate_api_base_url("https://api.twitter.com/i/api").is_ok());

        assert!(validate_api_base_url("http://x.com/i/api").is_err());
        assert!(validate_api_base_url("https://evil.com/i/api").is_err());
        assert!(validate_api_base_url("https://x.com.evil.com/i/api").is_err());
        assert!(validate_api_base_url("https://x.com:8443/i/api").is_err());
        assert!(validate_api_base_url("https://user@x.com/i/api").is_err());
    }

    #[tokio::test]
    async fn refresh_from_remote_rejects_oversized_response_with_and_without_content_length() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let dir = tempdir().unwrap();
        let manager = XConfigManager::load_from_dir(dir.path().to_path_buf(), None);
        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();

        // 1. With Content-Length header (wiremock).
        let server = MockServer::start().await;
        let huge_body = "x".repeat(MAX_REMOTE_CONFIG_BYTES + 128);
        Mock::given(method("GET"))
            .and(path("/too_big.json"))
            .respond_with(ResponseTemplate::new(200).set_body_string(huge_body))
            .mount(&server)
            .await;

        let err = manager
            .refresh_from_remote(&http, &format!("{}/too_big.json", server.uri()))
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput { .. }));
        assert_eq!(manager.current().source, XConfigSource::EmbeddedFallback);

        // 2. Chunked streaming response WITHOUT Content-Length header.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut req_buf = [0u8; 1024];
                let _ = stream.read(&mut req_buf).await;
                let _ = stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n",
                    )
                    .await;
                let chunk = vec![b'a'; 64 * 1024];
                let chunk_header = format!("{:x}\r\n", chunk.len());
                // Send > 1 MiB in 64 KiB chunks.
                for _ in 0..18 {
                    if stream.write_all(chunk_header.as_bytes()).await.is_err()
                        || stream.write_all(&chunk).await.is_err()
                        || stream.write_all(b"\r\n").await.is_err()
                    {
                        break;
                    }
                }
                let _ = stream.write_all(b"0\r\n\r\n").await;
            }
        });

        let err = manager
            .refresh_from_remote(&http, &format!("http://{addr}/chunked_too_big.json"))
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput { .. }));
        assert_eq!(manager.current().source, XConfigSource::EmbeddedFallback);
        let _ = server_task.await;
    }
}
