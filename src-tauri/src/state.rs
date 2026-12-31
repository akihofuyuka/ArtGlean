use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use chrono::Utc;
use reqwest::Client;

use crate::auth::{
    parse_bilibili_cookie_string, parse_x_cookie_string, verify_bilibili_credentials,
    verify_x_credentials, AccountStatus,
};
use crate::downloader::DownloadManager;
use crate::error::{AppError, AppResult};
use crate::models::{Platform, ProxyConfig};
use crate::net::build_http_client;
use crate::paths::AppDirectories;
use crate::platforms::bilibili::{BilibiliClient, BilibiliCredentials, BILIBILI_API_BASE};
use crate::platforms::x::{XClient, XConfigManager, XCredentials};
use crate::proxy::build_image_proxy_client;
use crate::storage::{Database, StoredAccountRecord};

const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(20);
#[cfg(mobile)]
const DEFAULT_ANDROID_GALLERY_ROOT: &str = "Pictures/ArtGlean";

/// User-facing download directory descriptor shared across desktop and Android.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadLocationInfo {
    pub raw_path: String,
    pub display_path: String,
    pub is_default: bool,
    pub is_mobile: bool,
}

/// Normalizes a user-configured Android gallery path or SAF `content://` tree URI.
#[cfg(any(mobile, test))]
pub fn normalize_android_gallery_root(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput {
            message: "保存位置不能为空".to_string(),
        });
    }
    if trimmed.starts_with("content://") {
        return Ok(trimmed.to_string());
    }

    let cleaned = trimmed.replace('\\', "/");
    let segments: Vec<&str> = cleaned
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    if segments.is_empty() {
        return Err(AppError::InvalidInput {
            message: "保存位置不能为空".to_string(),
        });
    }

    for seg in &segments {
        if *seg == "."
            || *seg == ".."
            || seg.contains([':', '*', '?', '"', '<', '>', '|'])
        {
            return Err(AppError::InvalidInput {
                message: "保存位置包含无效路径字符，请填写如 Pictures/ArtGlean 或 DCIM/ArtGlean".to_string(),
            });
        }
    }

    let first_lower = segments[0].to_ascii_lowercase();
    let normalized = if first_lower == "pictures" {
        if segments.len() == 1 {
            "Pictures".to_string()
        } else {
            format!("Pictures/{}", segments[1..].join("/"))
        }
    } else if first_lower == "dcim" {
        if segments.len() == 1 {
            "DCIM".to_string()
        } else {
            format!("DCIM/{}", segments[1..].join("/"))
        }
    } else {
        format!("Pictures/{}", segments.join("/"))
    };

    Ok(normalized)
}

#[cfg(any(mobile, test))]
pub fn format_android_location_display(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("content://") {
        let decoded = url::form_urlencoded::parse(format!("v={trimmed}").as_bytes())
            .next()
            .map(|(_, v)| v.into_owned())
            .unwrap_or_else(|| trimmed.to_string());
        if let Some((_, after_tree)) = decoded.split_once("/tree/") {
            let clean = after_tree.split("/document/").next().unwrap_or(after_tree);
            if let Some(sub) = clean
                .strip_prefix("primary:")
                .or_else(|| clean.strip_prefix("PRIMARY:"))
            {
                let sub = sub.trim_matches('/');
                return if sub.is_empty() {
                    "内部存储".to_string()
                } else {
                    format!("内部存储 / {}", sub.replace('/', " / "))
                };
            }
            if let Some((_, sub)) = clean.split_once(':') {
                let sub = sub.trim_matches('/');
                return if sub.is_empty() {
                    "外部存储".to_string()
                } else {
                    format!("外部存储 / {}", sub.replace('/', " / "))
                };
            }
            return clean.to_string();
        }
        return "已选系统目录".to_string();
    }
    format!("系统相册 · {trimmed}")
}

pub struct AppState {
    dirs: AppDirectories,
    db: Database,
    proxy_config: RwLock<ProxyConfig>,
    http_client: RwLock<Client>,
    image_proxy_client: RwLock<Client>,
    bilibili_client: RwLock<BilibiliClient>,
    x_config: Arc<XConfigManager>,
    x_client: RwLock<XClient>,
    download_manager: DownloadManager,
}

impl AppState {
    pub fn initialize(dirs: AppDirectories) -> AppResult<Self> {
        let _ = std::fs::create_dir_all(&dirs.root);
        let _ = std::fs::create_dir_all(&dirs.config_dir);

        let db = Database::open_file(&dirs.db_path)?;
        let proxy = db.load_proxy_config().unwrap_or_default();
        let saved_remote_url = db.load_x_remote_config_url().ok().flatten();

        let http = build_http_client(&proxy, DEFAULT_HTTP_TIMEOUT)?;
        let image_proxy_client = build_image_proxy_client(&proxy)?;
        let x_config = Arc::new(XConfigManager::load_from_dir(
            dirs.config_dir.clone(),
            saved_remote_url,
        ));

        let bilibili_client = BilibiliClient::new(http.clone());
        let x_client = XClient::new(http.clone(), x_config.clone());

        Ok(Self {
            dirs,
            db,
            proxy_config: RwLock::new(proxy),
            http_client: RwLock::new(http),
            image_proxy_client: RwLock::new(image_proxy_client),
            bilibili_client: RwLock::new(bilibili_client),
            x_config,
            x_client: RwLock::new(x_client),
            download_manager: DownloadManager::new(),
        })
    }

    pub fn dirs(&self) -> &AppDirectories {
        &self.dirs
    }

    pub fn data_root_dir(&self) -> PathBuf {
        self.dirs.root.clone()
    }

    pub fn download_manager(&self) -> &DownloadManager {
        &self.download_manager
    }

    pub fn download_root_dir(&self) -> PathBuf {
        let saved = self
            .db
            .load_download_root_dir()
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        #[cfg(mobile)]
        {
            let dir = saved
                .and_then(|s| normalize_android_gallery_root(&s).ok())
                .unwrap_or_else(|| DEFAULT_ANDROID_GALLERY_ROOT.to_string());
            PathBuf::from(dir)
        }

        #[cfg(desktop)]
        {
            saved
                .map(PathBuf::from)
                .unwrap_or_else(|| self.dirs.default_download_dir.clone())
        }
    }

    pub fn set_download_root_dir(&self, dir: &str) -> AppResult<String> {
        #[cfg(mobile)]
        {
            let normalized = normalize_android_gallery_root(dir)?;
            self.db.save_download_root_dir(&normalized)?;
            Ok(normalized)
        }

        #[cfg(desktop)]
        {
            let trimmed = dir.trim();
            if trimmed.is_empty() {
                return Err(AppError::InvalidInput {
                    message: "保存根目录不能为空".to_string(),
                });
            }
            let path = PathBuf::from(trimmed);
            std::fs::create_dir_all(&path)?;
            let normalized = path.to_string_lossy().to_string();
            self.db.save_download_root_dir(&normalized)?;
            Ok(normalized)
        }
    }

    pub fn download_location_info(&self) -> DownloadLocationInfo {
        let saved = self
            .db
            .load_download_root_dir()
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        #[cfg(mobile)]
        {
            let is_default = saved.is_none();
            let raw_path = saved
                .and_then(|s| normalize_android_gallery_root(&s).ok())
                .unwrap_or_else(|| DEFAULT_ANDROID_GALLERY_ROOT.to_string());
            let display_path = format_android_location_display(&raw_path);
            DownloadLocationInfo {
                raw_path,
                display_path,
                is_default,
                is_mobile: true,
            }
        }

        #[cfg(desktop)]
        {
            let is_default = saved.is_none();
            let raw_path = saved.unwrap_or_else(|| {
                self.dirs
                    .default_download_dir
                    .to_string_lossy()
                    .to_string()
            });
            DownloadLocationInfo {
                display_path: raw_path.clone(),
                raw_path,
                is_default,
                is_mobile: false,
            }
        }
    }

    pub fn reset_download_root_dir(&self) -> AppResult<DownloadLocationInfo> {
        self.db.save_download_root_dir("")?;
        Ok(self.download_location_info())
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn http(&self) -> Client {
        self.http_client
            .read()
            .expect("http_client lock poisoned")
            .clone()
    }

    pub fn image_proxy_http(&self) -> Client {
        self.image_proxy_client
            .read()
            .expect("image_proxy_client lock poisoned")
            .clone()
    }

    pub fn bilibili(&self) -> BilibiliClient {
        self.bilibili_client
            .read()
            .expect("bilibili_client lock poisoned")
            .clone()
    }

    pub fn x_client(&self) -> XClient {
        self.x_client
            .read()
            .expect("x_client lock poisoned")
            .clone()
    }

    pub fn x_config(&self) -> &Arc<XConfigManager> {
        &self.x_config
    }

    pub fn proxy_config(&self) -> ProxyConfig {
        self.proxy_config
            .read()
            .expect("proxy_config lock poisoned")
            .clone()
    }

    /// Rebuilds the shared HTTP, image proxy, Bilibili, and X clients with an updated proxy setting
    /// and persists the setting in local SQLite.
    pub fn update_proxy(&self, new_proxy: ProxyConfig) -> AppResult<ProxyConfig> {
        let new_http = build_http_client(&new_proxy, DEFAULT_HTTP_TIMEOUT)?;
        let new_img_http = build_image_proxy_client(&new_proxy)?;
        let new_bili = BilibiliClient::new(new_http.clone());
        let new_x = XClient::new(new_http.clone(), self.x_config.clone());

        self.db.save_proxy_config(&new_proxy)?;

        *self
            .http_client
            .write()
            .expect("http_client lock poisoned") = new_http;
        *self
            .image_proxy_client
            .write()
            .expect("image_proxy_client lock poisoned") = new_img_http;
        *self
            .bilibili_client
            .write()
            .expect("bilibili_client lock poisoned") = new_bili;
        *self.x_client.write().expect("x_client lock poisoned") = new_x;
        *self
            .proxy_config
            .write()
            .expect("proxy_config lock poisoned") = new_proxy.clone();

        Ok(new_proxy)
    }

    pub fn get_account_status(&self, platform: Platform) -> AppResult<AccountStatus> {
        match self.db.get_account(platform)? {
            Some(rec) => Ok(AccountStatus::from_stored(&rec)),
            None => Ok(AccountStatus::unconfigured(platform)),
        }
    }

    pub fn load_bilibili_credentials(&self) -> AppResult<BilibiliCredentials> {
        let Some(rec) = self.db.get_account(Platform::Bilibili)? else {
            return Ok(BilibiliCredentials::default());
        };
        serde_json::from_str(&rec.credentials_json).map_err(|e| AppError::ParseError {
            detail: format!("读取本地 B 站 Cookie 记录失败: {e}"),
        })
    }

    pub fn load_x_credentials(&self) -> AppResult<XCredentials> {
        let Some(rec) = self.db.get_account(Platform::X)? else {
            return Ok(XCredentials::default());
        };
        serde_json::from_str(&rec.credentials_json).map_err(|e| AppError::ParseError {
            detail: format!("读取本地 X Cookie 记录失败: {e}"),
        })
    }

    pub async fn save_manual_cookie(
        &self,
        platform: Platform,
        raw_cookie: &str,
        verify_now: bool,
    ) -> AppResult<AccountStatus> {
        match platform {
            Platform::Bilibili => {
                let creds = parse_bilibili_cookie_string(raw_cookie)?;
                if verify_now {
                    self.save_and_verify_bilibili_credentials(creds).await
                } else {
                    self.store_unverified_account(Platform::Bilibili, &creds)
                }
            }
            Platform::X => {
                let creds = parse_x_cookie_string(raw_cookie)?;
                if verify_now {
                    self.save_and_verify_x_credentials(creds).await
                } else {
                    self.store_unverified_account(Platform::X, &creds)
                }
            }
        }
    }

    pub async fn save_and_verify_bilibili_credentials(
        &self,
        creds: BilibiliCredentials,
    ) -> AppResult<AccountStatus> {
        let creds_json = serde_json::to_string(&creds).map_err(|e| AppError::Internal {
            detail: format!("序列化 B 站 Cookie 失败: {e}"),
        })?;
        // Persist first so cookies are never lost even if verification encounters transient network issues.
        let now = Utc::now().timestamp();
        self.db.upsert_account(&StoredAccountRecord {
            platform: Platform::Bilibili,
            credentials_json: creds_json.clone(),
            account_id: None,
            display_name: None,
            handle: None,
            avatar_url: None,
            is_valid: false,
            last_checked_at: None,
            updated_at: now,
        })?;

        let http = self.http();
        let status = verify_bilibili_credentials(&http, BILIBILI_API_BASE, &creds).await?;
        self.persist_verified_status(&creds_json, &status)?;
        Ok(status)
    }

    pub async fn save_and_verify_x_credentials(
        &self,
        creds: XCredentials,
    ) -> AppResult<AccountStatus> {
        let creds_json = serde_json::to_string(&creds).map_err(|e| AppError::Internal {
            detail: format!("序列化 X Cookie 失败: {e}"),
        })?;
        let now = Utc::now().timestamp();
        self.db.upsert_account(&StoredAccountRecord {
            platform: Platform::X,
            credentials_json: creds_json.clone(),
            account_id: None,
            display_name: None,
            handle: None,
            avatar_url: None,
            is_valid: false,
            last_checked_at: None,
            updated_at: now,
        })?;

        let http = self.http();
        let status = verify_x_credentials(&http, &self.x_config, None, &creds).await?;
        self.persist_verified_status(&creds_json, &status)?;
        Ok(status)
    }

    pub async fn verify_saved_account(&self, platform: Platform) -> AppResult<AccountStatus> {
        let Some(rec) = self.db.get_account(platform)? else {
            return Ok(AccountStatus::unconfigured(platform));
        };
        let http = self.http();
        let status = match platform {
            Platform::Bilibili => {
                let creds: BilibiliCredentials =
                    serde_json::from_str(&rec.credentials_json).map_err(|e| {
                        AppError::ParseError {
                            detail: format!("本地 B 站 Cookie 记录损坏: {e}"),
                        }
                    })?;
                verify_bilibili_credentials(&http, BILIBILI_API_BASE, &creds).await?
            }
            Platform::X => {
                let creds: XCredentials =
                    serde_json::from_str(&rec.credentials_json).map_err(|e| {
                        AppError::ParseError {
                            detail: format!("本地 X Cookie 记录损坏: {e}"),
                        }
                    })?;
                verify_x_credentials(&http, &self.x_config, None, &creds).await?
            }
        };
        self.persist_verified_status(&rec.credentials_json, &status)?;
        Ok(status)
    }

    pub fn clear_account(&self, platform: Platform) -> AppResult<AccountStatus> {
        self.db.delete_account(platform)?;
        Ok(AccountStatus::unconfigured(platform))
    }

    fn store_unverified_account<T: serde::Serialize>(
        &self,
        platform: Platform,
        creds: &T,
    ) -> AppResult<AccountStatus> {
        let creds_json = serde_json::to_string(creds).map_err(|e| AppError::Internal {
            detail: format!("序列化 Cookie 失败: {e}"),
        })?;
        let now = Utc::now().timestamp();
        let rec = StoredAccountRecord {
            platform,
            credentials_json: creds_json,
            account_id: None,
            display_name: None,
            handle: None,
            avatar_url: None,
            is_valid: false,
            last_checked_at: None,
            updated_at: now,
        };
        self.db.upsert_account(&rec)?;
        Ok(AccountStatus::from_stored(&rec))
    }

    fn persist_verified_status(
        &self,
        creds_json: &str,
        status: &AccountStatus,
    ) -> AppResult<()> {
        let now = Utc::now().timestamp();
        self.db.upsert_account(&StoredAccountRecord {
            platform: status.platform,
            credentials_json: creds_json.to_string(),
            account_id: status.account_id.clone(),
            display_name: status.display_name.clone(),
            handle: status.handle.clone(),
            avatar_url: status.avatar_url.clone(),
            is_valid: status.valid,
            last_checked_at: status.checked_at.or(Some(now)),
            updated_at: now,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_android_gallery_root_and_rejects_traversal() {
        assert_eq!(
            normalize_android_gallery_root("Pictures/ArtGlean/").unwrap(),
            "Pictures/ArtGlean"
        );
        assert_eq!(
            normalize_android_gallery_root("dcim\\MyArt").unwrap(),
            "DCIM/MyArt"
        );
        assert_eq!(
            normalize_android_gallery_root("收藏原图").unwrap(),
            "Pictures/收藏原图"
        );
        let saf = "content://com.android.externalstorage.documents/tree/primary%3ADownload%2FArt";
        assert_eq!(normalize_android_gallery_root(saf).unwrap(), saf);
        assert_eq!(
            format_android_location_display(saf),
            "内部存储 / Download / Art"
        );
        assert!(normalize_android_gallery_root("Pictures/../Secret").is_err());
        assert!(normalize_android_gallery_root("   ").is_err());
    }
}
