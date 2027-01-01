//! Cross-platform WebDAV metadata sync for ArtGlean (runs natively in Rust on Windows & Android).
//!
//! Syncs lightweight JSON snapshots (`artglean-sync.json`) containing:
//! - Artist subscriptions (with aliases, groups, and per-artist filter rules)
//! - Global soft filter rules
//! - Manually ignored media IDs
//! - Downloaded media deduplication history (NEVER uploads original image binaries)
//! - Optional account cookies (strictly OFF by default; requires explicit opt-in)

use chrono::Utc;
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::models::Platform;
use crate::net::classify_reqwest_error;
use crate::storage::{
    ArtistExportItem, ArtistExportPayload, Database, DownloadedMediaRecord, FilterRulesConfig,
    IgnoreMediaInput, IgnoredMediaRecord, StoredAccountRecord,
};

const SETTING_WEBDAV_CONFIG: &str = "webdav_config";
const SYNC_SNAPSHOT_FILENAME: &str = "artglean-sync.json";
const SYNC_SCHEMA_VERSION: u32 = 1;
const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WebDavConfig {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    /// Disabled by default: saving an artwork on one device does not mean the file exists on another.
    #[serde(default)]
    pub include_downloaded: bool,
    /// Strictly disabled by default so account cookies never leave the device unless opted in.
    #[serde(default)]
    pub include_cookies: bool,
}

impl WebDavConfig {
    pub fn normalized(&self) -> Self {
        Self {
            url: self.url.trim().trim_end_matches('/').to_string(),
            username: self.username.trim().to_string(),
            password: self.password.clone(),
            include_downloaded: self.include_downloaded,
            include_cookies: self.include_cookies,
        }
    }

    pub fn validate_for_request(&self) -> AppResult<Self> {
        let cfg = self.normalized();
        if !cfg.url.starts_with("http://") && !cfg.url.starts_with("https://") {
            return Err(AppError::InvalidInput {
                message: "WebDAV 地址必须以 http:// 或 https:// 开头".to_string(),
            });
        }
        if cfg.username.is_empty() || cfg.password.is_empty() {
            return Err(AppError::InvalidInput {
                message: "请填写完整的 WebDAV 用户名与密码（或应用密码）".to_string(),
            });
        }
        Ok(cfg)
    }

    fn dir_url(&self) -> String {
        format!("{}/", self.url.trim_end_matches('/'))
    }

    fn snapshot_url(&self) -> String {
        format!("{}/{SYNC_SNAPSHOT_FILENAME}", self.url.trim_end_matches('/'))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WebDavRemoteStatus {
    pub connected: bool,
    pub has_snapshot: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_modified: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WebDavSyncReport {
    pub direction: String,
    pub synced_at: i64,
    pub artists_count: usize,
    pub ignored_count: usize,
    pub downloaded_count: usize,
    pub accounts_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncSnapshot {
    schema_version: u32,
    exported_at: i64,
    #[serde(default)]
    includes_downloaded: bool,
    includes_cookies: bool,
    artists: Vec<ArtistExportItem>,
    filter_rules: FilterRulesConfig,
    ignored_media: Vec<IgnoredMediaRecord>,
    #[serde(default)]
    downloaded_media: Vec<DownloadedMediaRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accounts: Option<Vec<StoredAccountRecord>>,
}

pub fn load_webdav_config(db: &Database) -> AppResult<WebDavConfig> {
    Ok(db
        .get_setting::<WebDavConfig>(SETTING_WEBDAV_CONFIG)?
        .unwrap_or_default())
}

pub fn save_webdav_config(db: &Database, config: &WebDavConfig) -> AppResult<WebDavConfig> {
    let normalized = config.normalized();
    if !normalized.url.is_empty()
        && !normalized.url.starts_with("http://")
        && !normalized.url.starts_with("https://")
    {
        return Err(AppError::InvalidInput {
            message: "WebDAV 地址必须以 http:// 或 https:// 开头".to_string(),
        });
    }
    db.set_setting(SETTING_WEBDAV_CONFIG, &normalized)?;
    Ok(normalized)
}

/// Ensures the configured WebDAV directory exists (`PROPFIND` Depth:0 -> `MKCOL` on 404).
pub async fn ensure_remote_dir(http: &Client, config: &WebDavConfig) -> AppResult<()> {
    let cfg = config.validate_for_request()?;
    let target = cfg.dir_url();

    let propfind = Method::from_bytes(b"PROPFIND").expect("static HTTP method");
    let probe = http
        .request(propfind, &target)
        .basic_auth(&cfg.username, Some(&cfg.password))
        .header("Depth", "0")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(
            r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#,
        )
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    let status = probe.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(());
    }
    if status == 401 || status == 403 {
        return Err(AppError::InvalidInput {
            message: format!("WebDAV 认证失败（HTTP {status}），请检查用户名或应用密码"),
        });
    }
    if status != 404 {
        return Err(AppError::NetworkProxy {
            detail: format!("WebDAV 目录探测失败（HTTP {status}）"),
        });
    }

    let mkcol = Method::from_bytes(b"MKCOL").expect("static HTTP method");
    let created = http
        .request(mkcol, &target)
        .basic_auth(&cfg.username, Some(&cfg.password))
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    let cstatus = created.status().as_u16();
    if matches!(cstatus, 200 | 201 | 204 | 301 | 302 | 405 | 409) {
        return Ok(());
    }
    if cstatus == 401 || cstatus == 403 {
        return Err(AppError::InvalidInput {
            message: format!("WebDAV 无权限创建目录（HTTP {cstatus}）"),
        });
    }
    Err(AppError::NetworkProxy {
        detail: format!("WebDAV 创建目录失败（HTTP {cstatus}）"),
    })
}

/// Verifies WebDAV connectivity, ensures target directory exists, and probes remote snapshot metadata.
pub async fn check_webdav_remote(
    http: &Client,
    config: &WebDavConfig,
) -> AppResult<WebDavRemoteStatus> {
    let cfg = config.validate_for_request()?;
    ensure_remote_dir(http, &cfg).await?;

    let snapshot_url = cfg.snapshot_url();
    let head = http
        .head(&snapshot_url)
        .basic_auth(&cfg.username, Some(&cfg.password))
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    let code = head.status().as_u16();
    if (200..300).contains(&code) {
        let remote_size = head
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok());
        let remote_modified = head
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        return Ok(WebDavRemoteStatus {
            connected: true,
            has_snapshot: true,
            remote_modified,
            remote_size,
        });
    }

    if code == 404 {
        return Ok(WebDavRemoteStatus {
            connected: true,
            has_snapshot: false,
            remote_modified: None,
            remote_size: None,
        });
    }

    // Only fall back to Depth:0 PROPFIND when the server does not implement HEAD.
    if code == 405 || code == 501 {
        let propfind = Method::from_bytes(b"PROPFIND").expect("static HTTP method");
        let pf = http
            .request(propfind, &snapshot_url)
            .basic_auth(&cfg.username, Some(&cfg.password))
            .header("Depth", "0")
            .send()
            .await
            .map_err(classify_reqwest_error)?;

        let pf_code = pf.status().as_u16();
        if (200..300).contains(&pf_code) || pf_code == 404 {
            return Ok(WebDavRemoteStatus {
                connected: true,
                has_snapshot: (200..300).contains(&pf_code),
                remote_modified: None,
                remote_size: None,
            });
        }
        return Err(AppError::NetworkProxy {
            detail: format!("探测云端同步文件失败（HTTP {pf_code}）"),
        });
    }

    if code == 401 || code == 403 {
        return Err(AppError::InvalidInput {
            message: format!("WebDAV 认证失败（HTTP {code}），请检查用户名或应用密码"),
        });
    }

    Err(AppError::NetworkProxy {
        detail: format!("探测云端同步文件失败（HTTP {code}）"),
    })
}

/// Exports local SQLite metadata snapshot and uploads it via WebDAV `PUT`.
pub async fn push_webdav_sync(
    http: &Client,
    db: &Database,
    config: &WebDavConfig,
) -> AppResult<WebDavSyncReport> {
    let cfg = config.validate_for_request()?;
    ensure_remote_dir(http, &cfg).await?;

    let snapshot = build_local_snapshot(db, cfg.include_downloaded, cfg.include_cookies)?;
    let artists_count = snapshot.artists.len();
    let ignored_count = snapshot.ignored_media.len();
    let downloaded_count = snapshot.downloaded_media.len();
    let accounts_count = snapshot.accounts.as_ref().map_or(0, Vec::len);

    let body = serde_json::to_vec_pretty(&snapshot).map_err(|e| AppError::Internal {
        detail: format!("序列化同步快照失败: {e}"),
    })?;
    if body.len() > MAX_SNAPSHOT_BYTES {
        return Err(AppError::InvalidInput {
            message: "同步快照体积超过 32MB 上限".to_string(),
        });
    }

    let resp = http
        .put(cfg.snapshot_url())
        .basic_auth(&cfg.username, Some(&cfg.password))
        .header("Content-Type", "application/json; charset=utf-8")
        .body(body)
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    let code = resp.status().as_u16();
    if !(200..300).contains(&code) {
        if code == 401 || code == 403 {
            return Err(AppError::InvalidInput {
                message: format!("WebDAV 写入认证失败（HTTP {code}）"),
            });
        }
        return Err(AppError::NetworkProxy {
            detail: format!("上传 WebDAV 同步快照失败（HTTP {code}）"),
        });
    }

    Ok(WebDavSyncReport {
        direction: "push".to_string(),
        synced_at: snapshot.exported_at,
        artists_count,
        ignored_count,
        downloaded_count,
        accounts_count,
    })
}

/// Downloads `artglean-sync.json` from WebDAV and merges it non-destructively into local SQLite.
pub async fn pull_webdav_sync(
    http: &Client,
    db: &Database,
    config: &WebDavConfig,
) -> AppResult<WebDavSyncReport> {
    let cfg = config.validate_for_request()?;

    let resp = http
        .get(cfg.snapshot_url())
        .basic_auth(&cfg.username, Some(&cfg.password))
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    let code = resp.status().as_u16();
    if code == 404 {
        return Err(AppError::InvalidInput {
            message: "云端尚未找到同步文件，请先从另一台设备上传。".to_string(),
        });
    }
    if code == 401 || code == 403 {
        return Err(AppError::InvalidInput {
            message: format!("WebDAV 读取认证失败（HTTP {code}），请检查用户名或密码"),
        });
    }
    if !(200..300).contains(&code) {
        return Err(AppError::NetworkProxy {
            detail: format!("拉取 WebDAV 同步快照失败（HTTP {code}）"),
        });
    }

    let bytes = resp.bytes().await.map_err(classify_reqwest_error)?;
    if bytes.len() > MAX_SNAPSHOT_BYTES {
        return Err(AppError::InvalidInput {
            message: "云端同步文件过大（超过 32MB）".to_string(),
        });
    }

    let snapshot: SyncSnapshot = serde_json::from_slice(&bytes).map_err(|e| AppError::ParseError {
        detail: format!("解析云端同步快照失败: {e}"),
    })?;

    apply_snapshot_merge(db, &snapshot, cfg.include_downloaded, cfg.include_cookies)
}

fn build_local_snapshot(
    db: &Database,
    include_downloaded: bool,
    include_cookies: bool,
) -> AppResult<SyncSnapshot> {
    let exported_json = db.export_artists_json()?;
    let artist_payload: ArtistExportPayload =
        serde_json::from_str(&exported_json).map_err(|e| AppError::ParseError {
            detail: format!("读取画师列表失败: {e}"),
        })?;
    let filter_rules = db.load_filter_rules()?;
    let ignored_media = db.list_ignored_media(None)?;
    let downloaded_media = if include_downloaded {
        db.list_all_downloaded_media()?
    } else {
        Vec::new()
    };

    let accounts = if include_cookies {
        let mut list = Vec::new();
        for platform in [Platform::Bilibili, Platform::X] {
            if let Some(rec) = db.get_account(platform)? {
                list.push(rec);
            }
        }
        Some(list)
    } else {
        None
    };

    Ok(SyncSnapshot {
        schema_version: SYNC_SCHEMA_VERSION,
        exported_at: Utc::now().timestamp(),
        includes_downloaded: include_downloaded,
        includes_cookies: include_cookies,
        artists: artist_payload.artists,
        filter_rules,
        ignored_media,
        downloaded_media,
        accounts,
    })
}

fn apply_snapshot_merge(
    db: &Database,
    snapshot: &SyncSnapshot,
    allow_downloaded_import: bool,
    allow_cookie_import: bool,
) -> AppResult<WebDavSyncReport> {
    if snapshot.schema_version == 0 || snapshot.schema_version > SYNC_SCHEMA_VERSION {
        return Err(AppError::InvalidInput {
            message: format!(
                "不支持的云端同步版本 (v{})，请升级 ArtGlean 后重试",
                snapshot.schema_version
            ),
        });
    }

    // 1. Merge artists (upsert by platform + platform_id, preserves local-only artists)
    let artists_payload = ArtistExportPayload {
        version: 1,
        exported_at: snapshot.exported_at,
        artists: snapshot.artists.clone(),
    };
    let artists_json = serde_json::to_string(&artists_payload).map_err(|e| AppError::Internal {
        detail: format!("序列化画师合并数据失败: {e}"),
    })?;
    let import_res = db.import_artists_json(&artists_json)?;
    let artists_count = import_res.imported + import_res.updated;

    // 2. Apply global soft filter rules
    db.save_filter_rules(&snapshot.filter_rules)?;

    // 3. Merge ignored media IDs
    let ignore_inputs: Vec<IgnoreMediaInput> = snapshot
        .ignored_media
        .iter()
        .map(|rec| IgnoreMediaInput {
            platform: rec.platform,
            media_id: rec.media_id.clone(),
            artist_id: rec.artist_id.clone(),
        })
        .collect();
    if !ignore_inputs.is_empty() {
        db.ignore_media_batch(&ignore_inputs)?;
    }
    let ignored_count = ignore_inputs.len();

    // 4. Optional downloaded media deduplication records (disabled by default; metadata only)
    // Uses INSERT OR IGNORE + sanitized sentinel path so remote snapshots can never overwrite
    // local saved_path or inject arbitrary local filesystem paths.
    let mut downloaded_count = 0usize;
    if allow_downloaded_import {
        for rec in &snapshot.downloaded_media {
            let mut remote_rec = rec.clone();
            remote_rec.saved_path = crate::storage::REMOTE_SYNCED_SAVED_PATH.to_string();
            db.insert_downloaded_media_if_absent(&remote_rec)?;
            downloaded_count += 1;
        }
    }

    // 5. Optional account cookies (strictly requires BOTH remote payload AND local opt-in)
    let mut accounts_count = 0usize;
    if allow_cookie_import {
        if let Some(accounts) = &snapshot.accounts {
            for acc in accounts {
                db.upsert_account(acc)?;
                accounts_count += 1;
            }
        }
    }

    Ok(WebDavSyncReport {
        direction: "pull".to_string(),
        synced_at: Utc::now().timestamp(),
        artists_count,
        ignored_count,
        downloaded_count,
        accounts_count,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use wiremock::matchers::{header_exists, method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    use super::*;
    use crate::models::ProxyConfig;
    use crate::net::build_http_client;
    use crate::storage::{ArtistFilterOverride, NewArtistInput};

    struct InMemoryDavFile {
        bytes: Arc<Mutex<Option<Vec<u8>>>>,
    }

    impl Respond for InMemoryDavFile {
        fn respond(&self, req: &Request) -> ResponseTemplate {
            match req.method.as_str() {
                "PUT" => {
                    *self.bytes.lock().unwrap() = Some(req.body.clone());
                    ResponseTemplate::new(201)
                }
                "GET" => match self.bytes.lock().unwrap().clone() {
                    Some(data) => ResponseTemplate::new(200)
                        .insert_header("Content-Type", "application/json")
                        .set_body_bytes(data),
                    None => ResponseTemplate::new(404),
                },
                "HEAD" => match self.bytes.lock().unwrap().as_ref() {
                    Some(data) => ResponseTemplate::new(200)
                        .insert_header("Content-Length", data.len().to_string()),
                    None => ResponseTemplate::new(404),
                },
                _ => ResponseTemplate::new(405),
            }
        }
    }

    #[tokio::test]
    async fn creates_remote_dir_on_404_and_rejects_401() {
        let server = MockServer::start().await;
        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();

        Mock::given(method("PROPFIND"))
            .and(path("/dav/ArtGlean/"))
            .and(header_exists("authorization"))
            .respond_with(ResponseTemplate::new(404))
            .up_to_n_times(1)
            .mount(&server)
            .await;

        Mock::given(method("MKCOL"))
            .and(path("/dav/ArtGlean/"))
            .and(header_exists("authorization"))
            .respond_with(ResponseTemplate::new(201))
            .mount(&server)
            .await;

        let cfg = WebDavConfig {
            url: format!("{}/dav/ArtGlean", server.uri()),
            username: "demo_user".into(),
            password: "demo_app_password".into(),
            include_downloaded: false,
            include_cookies: false,
        };
        ensure_remote_dir(&http, &cfg).await.unwrap();

        Mock::given(method("PROPFIND"))
            .and(path("/dav/Locked/"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;

        let bad_cfg = WebDavConfig {
            url: format!("{}/dav/Locked", server.uri()),
            username: "demo_user".into(),
            password: "wrong".into(),
            include_downloaded: false,
            include_cookies: false,
        };
        assert!(ensure_remote_dir(&http, &bad_cfg).await.is_err());
    }

    #[tokio::test]
    async fn syncs_metadata_without_cookies_by_default_and_supports_cookie_opt_in() {
        let server = MockServer::start().await;
        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();
        let store = Arc::new(Mutex::new(None::<Vec<u8>>));

        Mock::given(method("PROPFIND"))
            .and(path("/dav/ArtGlean/"))
            .respond_with(ResponseTemplate::new(207))
            .mount(&server)
            .await;

        Mock::given(path("/dav/ArtGlean/artglean-sync.json"))
            .respond_with(InMemoryDavFile {
                bytes: store.clone(),
            })
            .mount(&server)
            .await;

        // Source DB with artist + custom rule + ignored media + downloaded record + account cookie
        let src_db = Database::open_in_memory().unwrap();
        let artist = src_db
            .upsert_artist(&NewArtistInput {
                platform: Platform::Bilibili,
                platform_id: "10001".into(),
                handle: None,
                display_name: "DemoPainter".into(),
                alias: Some("示例画师".into()),
                avatar_url: None,
                group_name: Some("厚涂".into()),
            })
            .unwrap();
        src_db
            .update_artist_filter_rules(
                artist.id,
                vec!["抽奖".into()],
                vec!["#插画".into()],
                Some(ArtistFilterOverride {
                    disable_rule_filter: false,
                    override_size_rules: true,
                    filter_aspect_ratio: Some(false),
                    max_aspect_ratio: Some(4.0),
                    filter_small_image: Some(true),
                    min_long_edge_px: Some(300),
                    ignore_global_keywords: true,
                }),
            )
            .unwrap();
        src_db
            .ignore_media(Platform::Bilibili, "9001_0", "10001")
            .unwrap();
        src_db
            .record_downloaded_media(&DownloadedMediaRecord {
                platform: Platform::Bilibili,
                media_id: "9002_0".into(),
                post_id: "9002".into(),
                artist_id: "10001".into(),
                original_url: "https://i0.hdslb.com/bfs/new_dyn/demo.jpg".into(),
                saved_path: "Pictures/ArtGlean/DemoPainter/9002_p01.jpg".into(),
                downloaded_at: 1798700100,
            })
            .unwrap();
        src_db
            .upsert_account(&StoredAccountRecord {
                platform: Platform::Bilibili,
                credentials_json: r#"{"sessdata":"secret_demo_sess"}"#.into(),
                account_id: Some("10086".into()),
                display_name: Some("DemoUser".into()),
                handle: None,
                avatar_url: None,
                is_valid: true,
                last_checked_at: Some(1798700100),
                updated_at: 1798700100,
            })
            .unwrap();

        // 1. Default mode: include_downloaded = false & include_cookies = false
        let default_cfg = WebDavConfig {
            url: format!("{}/dav/ArtGlean", server.uri()),
            username: "demo_user".into(),
            password: "demo_password".into(),
            include_downloaded: false,
            include_cookies: false,
        };
        let pushed = push_webdav_sync(&http, &src_db, &default_cfg)
            .await
            .unwrap();
        assert_eq!(pushed.artists_count, 1);
        assert_eq!(pushed.ignored_count, 1);
        assert_eq!(pushed.downloaded_count, 0);
        assert_eq!(pushed.accounts_count, 0);

        // Verify uploaded JSON contains ZERO cookie secret and ZERO downloaded records
        let raw_uploaded = String::from_utf8(store.lock().unwrap().clone().unwrap()).unwrap();
        assert!(!raw_uploaded.contains("secret_demo_sess"));
        assert!(!raw_uploaded.contains("9002_0"));

        let dst_db = Database::open_in_memory().unwrap();
        let pulled = pull_webdav_sync(&http, &dst_db, &default_cfg)
            .await
            .unwrap();
        assert_eq!(pulled.artists_count, 1);
        assert_eq!(pulled.ignored_count, 1);
        assert_eq!(pulled.downloaded_count, 0);
        assert_eq!(pulled.accounts_count, 0);
        assert!(dst_db.get_account(Platform::Bilibili).unwrap().is_none());
        assert!(!dst_db
            .is_media_downloaded(Platform::Bilibili, "9002_0")
            .unwrap());
        assert_eq!(
            dst_db
                .filter_ignored_media_ids(Platform::Bilibili, &["9001_0".into()])
                .unwrap(),
            vec!["9001_0"]
        );

        // 2. Opt-in mode: include_downloaded = true & include_cookies = true
        let opt_in_cfg = WebDavConfig {
            include_downloaded: true,
            include_cookies: true,
            ..default_cfg
        };
        let pushed_opt_in = push_webdav_sync(&http, &src_db, &opt_in_cfg)
            .await
            .unwrap();
        assert_eq!(pushed_opt_in.downloaded_count, 1);
        assert_eq!(pushed_opt_in.accounts_count, 1);

        let pulled_opt_in = pull_webdav_sync(&http, &dst_db, &opt_in_cfg)
            .await
            .unwrap();
        assert_eq!(pulled_opt_in.downloaded_count, 1);
        assert_eq!(pulled_opt_in.accounts_count, 1);
        assert!(dst_db.get_account(Platform::Bilibili).unwrap().is_some());
        assert!(dst_db
            .is_media_downloaded(Platform::Bilibili, "9002_0")
            .unwrap());
        let imported_remote = dst_db
            .get_downloaded_media(Platform::Bilibili, "9002_0")
            .unwrap()
            .unwrap();
        assert_eq!(
            imported_remote.saved_path,
            crate::storage::REMOTE_SYNCED_SAVED_PATH
        );

        // 3. Pulling again when destination already has its own local path must NOT overwrite local saved_path
        let local_db = Database::open_in_memory().unwrap();
        local_db
            .record_downloaded_media(&DownloadedMediaRecord {
                platform: Platform::Bilibili,
                media_id: "9002_0".into(),
                post_id: "9002".into(),
                artist_id: "10086".into(),
                original_url: "https://i0.hdslb.com/bfs/new_dyn/demo.jpg".into(),
                saved_path: "/local/device/path/9002_0.jpg".into(),
                downloaded_at: 1_700_000_099,
            })
            .unwrap();
        let pulled_preserve = pull_webdav_sync(&http, &local_db, &opt_in_cfg)
            .await
            .unwrap();
        assert_eq!(pulled_preserve.downloaded_count, 1);
        let preserved = local_db
            .get_downloaded_media(Platform::Bilibili, "9002_0")
            .unwrap()
            .unwrap();
        assert_eq!(preserved.saved_path, "/local/device/path/9002_0.jpg");
    }
}
