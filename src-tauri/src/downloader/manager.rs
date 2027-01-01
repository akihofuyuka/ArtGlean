use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::sync::Semaphore;

#[cfg(not(target_os = "android"))]
use crate::commands::downloads::is_android_style_path;
#[cfg(target_os = "android")]
use crate::commands::downloads::is_windows_style_path;
#[cfg(any(desktop, test))]
use crate::downloader::paths::build_windows_archive_path;
use crate::downloader::paths::{build_artwork_filename, infer_image_extension};
use crate::error::AppResult;
use crate::models::Platform;
use crate::net::classify_reqwest_error;
use crate::storage::{Database, DownloadedMediaRecord};
use crate::sync::load_webdav_config;

pub const DOWNLOAD_PROGRESS_EVENT: &str = "artglean://download-progress";
const MAX_CONCURRENT_DOWNLOADS: usize = 3;
const DEFAULT_MAX_ATTEMPTS: u8 = 3;
const DEFAULT_BASE_BACKOFF: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequestItem {
    pub media_id: String,
    pub post_id: String,
    pub platform: Platform,
    pub artist_id: String,
    pub artist_name: String,
    pub original_url: String,
    pub thumb_url: String,
    pub page_index: usize,
    #[serde(default)]
    pub force_redownload: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DownloadTaskState {
    Queued,
    Downloading,
    Retrying,
    Completed,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTaskSnapshot {
    pub task_id: String,
    pub platform: Platform,
    pub media_id: String,
    pub post_id: String,
    pub artist_id: String,
    pub artist_name: String,
    pub original_url: String,
    pub thumb_url: String,
    pub page_index: usize,
    pub state: DownloadTaskState,
    pub attempt: u8,
    pub max_attempts: u8,
    pub bytes_downloaded: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub updated_at: i64,
}

#[derive(Clone)]
pub struct DownloadManager {
    semaphore: Arc<Semaphore>,
    tasks: Arc<Mutex<Vec<DownloadTaskSnapshot>>>,
    requests: Arc<Mutex<HashMap<String, DownloadRequestItem>>>,
}

impl Default for DownloadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_DOWNLOADS)),
            tasks: Arc::new(Mutex::new(Vec::new())),
            requests: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn list_tasks(&self) -> Vec<DownloadTaskSnapshot> {
        self.tasks.lock().expect("download tasks lock poisoned").clone()
    }

    pub fn clear_finished(&self) -> Vec<DownloadTaskSnapshot> {
        let mut tasks = self.tasks.lock().expect("download tasks lock poisoned");
        let mut reqs = self.requests.lock().expect("download requests lock poisoned");
        tasks.retain(|t| {
            let keep = matches!(
                t.state,
                DownloadTaskState::Queued
                    | DownloadTaskState::Downloading
                    | DownloadTaskState::Retrying
            );
            if !keep {
                reqs.remove(&t.task_id);
            }
            keep
        });
        tasks.clone()
    }

    /// Enqueues a batch of original artworks for asynchronous concurrent download.
    pub fn enqueue(
        &self,
        app: AppHandle,
        http: Client,
        db: Database,
        root_dir: PathBuf,
        items: Vec<DownloadRequestItem>,
    ) -> Vec<DownloadTaskSnapshot> {
        let mut enqueued = Vec::new();

        for item in items {
            let task_id = make_task_id(item.platform, &item.media_id);
            let now = Utc::now().timestamp();

            // Skip re-enqueuing if already actively running.
            {
                let mut tasks = self.tasks.lock().expect("download tasks lock poisoned");
                if let Some(existing) = tasks.iter_mut().find(|t| t.task_id == task_id) {
                    if matches!(
                        existing.state,
                        DownloadTaskState::Queued
                            | DownloadTaskState::Downloading
                            | DownloadTaskState::Retrying
                    ) {
                        enqueued.push(existing.clone());
                        continue;
                    }
                    existing.state = DownloadTaskState::Queued;
                    existing.attempt = 0;
                    existing.error = None;
                    existing.bytes_downloaded = 0;
                    existing.total_bytes = None;
                    existing.updated_at = now;
                    enqueued.push(existing.clone());
                } else {
                    let snap = DownloadTaskSnapshot {
                        task_id: task_id.clone(),
                        platform: item.platform,
                        media_id: item.media_id.clone(),
                        post_id: item.post_id.clone(),
                        artist_id: item.artist_id.clone(),
                        artist_name: item.artist_name.clone(),
                        original_url: item.original_url.clone(),
                        thumb_url: item.thumb_url.clone(),
                        page_index: item.page_index,
                        state: DownloadTaskState::Queued,
                        attempt: 0,
                        max_attempts: DEFAULT_MAX_ATTEMPTS,
                        bytes_downloaded: 0,
                        total_bytes: None,
                        saved_path: None,
                        error: None,
                        updated_at: now,
                    };
                    tasks.insert(0, snap.clone());
                    enqueued.push(snap);
                }
            }

            {
                let mut reqs = self.requests.lock().expect("download requests lock poisoned");
                reqs.insert(task_id.clone(), item.clone());
            }

            let manager = self.clone();
            let app_clone = app.clone();
            let http_clone = http.clone();
            let db_clone = db.clone();
            let root_clone = root_dir.clone();

            tauri::async_runtime::spawn(async move {
                let _permit = manager
                    .semaphore
                    .acquire()
                    .await
                    .expect("download semaphore closed");

                let result_snap = execute_single_download(
                    Some(&app_clone),
                    &http_clone,
                    &db_clone,
                    &root_clone,
                    &item,
                    DEFAULT_MAX_ATTEMPTS,
                    DEFAULT_BASE_BACKOFF,
                    |updated| {
                        manager.update_snapshot(updated.clone());
                        let _ = app_clone.emit(DOWNLOAD_PROGRESS_EVENT, &updated);
                    },
                )
                .await;

                if matches!(
                    result_snap.state,
                    DownloadTaskState::Completed | DownloadTaskState::Skipped
                ) {
                    manager.remove_task(&result_snap.task_id);
                } else {
                    manager.update_snapshot(result_snap.clone());
                }
                let _ = app_clone.emit(DOWNLOAD_PROGRESS_EVENT, &result_snap);
            });
        }

        enqueued
    }

    /// Re-enqueues every currently failed download task.
    pub fn retry_failed(
        &self,
        app: AppHandle,
        http: Client,
        db: Database,
        root_dir: PathBuf,
    ) -> Vec<DownloadTaskSnapshot> {
        let failed_items: Vec<DownloadRequestItem> = {
            let tasks = self.tasks.lock().expect("download tasks lock poisoned");
            let reqs = self.requests.lock().expect("download requests lock poisoned");
            tasks
                .iter()
                .filter(|t| t.state == DownloadTaskState::Failed)
                .filter_map(|t| reqs.get(&t.task_id).cloned())
                .collect()
        };

        self.enqueue(app, http, db, root_dir, failed_items)
    }

    fn update_snapshot(&self, updated: DownloadTaskSnapshot) {
        let mut tasks = self.tasks.lock().expect("download tasks lock poisoned");
        if let Some(slot) = tasks.iter_mut().find(|t| t.task_id == updated.task_id) {
            *slot = updated;
        } else {
            tasks.insert(0, updated);
        }
    }

    fn remove_task(&self, task_id: &str) {
        let mut tasks = self.tasks.lock().expect("download tasks lock poisoned");
        let mut reqs = self.requests.lock().expect("download requests lock poisoned");
        tasks.retain(|t| t.task_id != task_id);
        reqs.remove(task_id);
    }
}

fn make_task_id(platform: Platform, media_id: &str) -> String {
    let prefix = match platform {
        Platform::Bilibili => "bilibili",
        Platform::X => "x",
    };
    format!("{prefix}:{media_id}")
}

fn is_downloaded_record_still_present(
    app: Option<&AppHandle>,
    root_dir: &Path,
    saved_path: &str,
    keep_foreign: bool,
) -> bool {
    let p = saved_path.trim();
    if p.is_empty() {
        return false;
    }

    #[cfg(target_os = "android")]
    {
        if p.starts_with("synced://") || is_windows_style_path(p) {
            return keep_foreign;
        }
        if let Some(app_handle) = app {
            let root = root_dir.to_string_lossy().to_string();
            if let Ok(flags) = crate::android_plugin::check_saved_files_exist(
                app_handle,
                &root,
                &[p.to_string()],
            ) {
                return flags.first().copied().unwrap_or(true);
            }
        }
        return true;
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, root_dir);
        if p.starts_with("synced://") || is_android_style_path(p) {
            return keep_foreign;
        }
        Path::new(p).exists()
    }
}

/// Core testable download worker: deduplicates via SQLite, fetches original image with retry
/// backoff and platform anti-hotlink headers, persists atomically, and records deduplication.
pub async fn execute_single_download<F>(
    app: Option<&AppHandle>,
    http: &Client,
    db: &Database,
    root_dir: &Path,
    item: &DownloadRequestItem,
    max_attempts: u8,
    base_backoff: Duration,
    mut on_progress: F,
) -> DownloadTaskSnapshot
where
    F: FnMut(DownloadTaskSnapshot),
{
    let task_id = make_task_id(item.platform, &item.media_id);
    let max_attempts = max_attempts.max(1);
    let mut snap = DownloadTaskSnapshot {
        task_id,
        platform: item.platform,
        media_id: item.media_id.clone(),
        post_id: item.post_id.clone(),
        artist_id: item.artist_id.clone(),
        artist_name: item.artist_name.clone(),
        original_url: item.original_url.clone(),
        thumb_url: item.thumb_url.clone(),
        page_index: item.page_index,
        state: DownloadTaskState::Queued,
        attempt: 0,
        max_attempts,
        bytes_downloaded: 0,
        total_bytes: None,
        saved_path: None,
        error: None,
        updated_at: Utc::now().timestamp(),
    };

    // 1. Deduplication check unless caller explicitly forces re-download.
    //    If a previously saved local file was deleted from disk/gallery, prune the stale record
    //    and proceed with downloading instead of skipping.
    if !item.force_redownload {
        if let Ok(Some(rec)) = db.get_downloaded_media(item.platform, &item.media_id) {
            let keep_foreign = load_webdav_config(db)
                .map(|c| c.include_downloaded)
                .unwrap_or(false);
            let still_valid = is_downloaded_record_still_present(
                app,
                root_dir,
                &rec.saved_path,
                keep_foreign,
            );
            if still_valid {
                snap.state = DownloadTaskState::Skipped;
                snap.updated_at = Utc::now().timestamp();
                return snap;
            }
            let _ = db.delete_downloaded_media(item.platform, &item.media_id);
        }
    }

    let mut last_error: Option<String> = None;

    for attempt in 1..=max_attempts {
        snap.attempt = attempt;
        snap.state = if attempt == 1 {
            DownloadTaskState::Downloading
        } else {
            DownloadTaskState::Retrying
        };
        snap.error = None;
        snap.updated_at = Utc::now().timestamp();
        on_progress(snap.clone());

        match download_once(http, item).await {
            Ok((bytes, content_type)) => {
                snap.bytes_downloaded = bytes.len() as u64;
                snap.total_bytes = Some(bytes.len() as u64);

                let ext = infer_image_extension(&item.original_url, content_type.as_deref());
                let filename = build_artwork_filename(
                    &item.post_id,
                    item.page_index,
                    &item.media_id,
                    ext,
                );

                match persist_image_bytes(
                    app,
                    root_dir,
                    item,
                    &filename,
                    content_type.as_deref().unwrap_or("image/jpeg"),
                    &bytes,
                )
                .await
                {
                    Ok(saved_path) => {
                        let now = Utc::now().timestamp();
                        if let Err(err) = db.record_downloaded_media(&DownloadedMediaRecord {
                            platform: item.platform,
                            media_id: item.media_id.clone(),
                            post_id: item.post_id.clone(),
                            artist_id: item.artist_id.clone(),
                            original_url: item.original_url.clone(),
                            saved_path: saved_path.clone(),
                            downloaded_at: now,
                        }) {
                            tracing::warn!(media_id = %item.media_id, "failed to record downloaded media: {err}");
                        }

                        snap.state = DownloadTaskState::Completed;
                        snap.saved_path = Some(saved_path);
                        snap.updated_at = now;
                        return snap;
                    }
                    Err(err) => {
                        last_error = Some(err.to_payload().message);
                        break;
                    }
                }
            }
            Err((retryable, msg)) => {
                last_error = Some(msg);
                if !retryable || attempt == max_attempts {
                    break;
                }
                let backoff = base_backoff.saturating_mul(1u32 << (attempt - 1));
                if !backoff.is_zero() {
                    tokio::time::sleep(backoff).await;
                }
            }
        }
    }

    snap.state = DownloadTaskState::Failed;
    snap.error = last_error.or_else(|| Some("原图下载失败，请稍后重试。".to_string()));
    snap.updated_at = Utc::now().timestamp();
    snap
}

async fn download_once(
    http: &Client,
    item: &DownloadRequestItem,
) -> Result<(Vec<u8>, Option<String>), (bool, String)> {
    let mut req = http
        .get(&item.original_url)
        .header("Accept", "image/avif,image/webp,image/apng,image/*,*/*;q=0.8");

    match item.platform {
        Platform::Bilibili => {
            req = req
                .header("Referer", "https://www.bilibili.com/")
                .header("Origin", "https://www.bilibili.com");
        }
        Platform::X => {
            req = req.header("Referer", "https://x.com/");
        }
    }

    let resp = req
        .send()
        .await
        .map_err(|e| (true, classify_reqwest_error(e).to_payload().message))?;

    let status = resp.status();
    let code = status.as_u16();
    if !status.is_success() {
        let retryable = code == 429 || code >= 500;
        let msg = match code {
            403 => "原图服务器拒绝访问（HTTP 403）".to_string(),
            404 => "原图资源不存在或已被删除（HTTP 404）".to_string(),
            412 => "触发 B 站风控（HTTP 412），请稍后重试".to_string(),
            429 => "下载频率受限（HTTP 429），正在重试".to_string(),
            _ => format!("下载原图返回 HTTP {code}"),
        };
        return Err((retryable, msg));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| (true, classify_reqwest_error(e).to_payload().message))?;

    if bytes.is_empty() {
        return Err((true, "服务器返回了空图片数据".to_string()));
    }

    Ok((bytes.to_vec(), content_type))
}

#[cfg(desktop)]
async fn persist_image_bytes(
    _app: Option<&AppHandle>,
    root_dir: &Path,
    item: &DownloadRequestItem,
    filename: &str,
    _mime_type: &str,
    bytes: &[u8],
) -> AppResult<String> {
    let dest = build_windows_archive_path(
        root_dir,
        item.platform,
        &item.artist_name,
        &item.artist_id,
        filename,
    );

    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let tmp_path = dest.with_extension(format!(
        "{}.part",
        dest.extension().and_then(|s| s.to_str()).unwrap_or("img")
    ));
    tokio::fs::write(&tmp_path, bytes).await?;
    tokio::fs::rename(&tmp_path, &dest).await?;

    Ok(dest.to_string_lossy().to_string())
}

#[cfg(mobile)]
async fn persist_image_bytes(
    app: Option<&AppHandle>,
    root_dir: &Path,
    item: &DownloadRequestItem,
    filename: &str,
    mime_type: &str,
    bytes: &[u8],
) -> AppResult<String> {
    let relative_root = root_dir.to_string_lossy().replace('\\', "/");
    crate::downloader::android_store::save_bytes_to_android_mediastore(
        app,
        &relative_root,
        &item.artist_name,
        &item.artist_id,
        filename,
        mime_type,
        bytes,
    )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tempfile::tempdir;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    use super::*;
    use crate::models::ProxyConfig;
    use crate::net::build_http_client;

    struct FlakyOnceResponder {
        hits: AtomicUsize,
    }

    impl Respond for FlakyOnceResponder {
        fn respond(&self, _req: &Request) -> ResponseTemplate {
            let n = self.hits.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                ResponseTemplate::new(503)
            } else {
                ResponseTemplate::new(200)
                    .insert_header("Content-Type", "image/png")
                    .set_body_bytes(b"PNG_ORIGINAL_BYTES_OK".to_vec())
            }
        }
    }

    #[tokio::test]
    async fn downloads_with_retry_archives_by_platform_artist_and_deduplicates() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/bfs/new_dyn/demo_orig.png"))
            .and(header("Referer", "https://www.bilibili.com/"))
            .respond_with(FlakyOnceResponder {
                hits: AtomicUsize::new(0),
            })
            .mount(&server)
            .await;

        let dir = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let http = build_http_client(&ProxyConfig::Disabled, Duration::from_secs(10)).unwrap();

        let item = DownloadRequestItem {
            media_id: "9001_0".into(),
            post_id: "9001".into(),
            platform: Platform::Bilibili,
            artist_id: "12345".into(),
            artist_name: "Painter:Demo/01".into(),
            original_url: format!("{}/bfs/new_dyn/demo_orig.png", server.uri()),
            thumb_url: format!("{}/bfs/new_dyn/demo_orig.png@640w.webp", server.uri()),
            page_index: 0,
            force_redownload: false,
        };

        let mut states_seen = Vec::new();
        let done = execute_single_download(
            None,
            &http,
            &db,
            dir.path(),
            &item,
            3,
            Duration::from_millis(10),
            |s| states_seen.push(s.state),
        )
        .await;

        assert_eq!(done.state, DownloadTaskState::Completed);
        assert_eq!(done.attempt, 2);
        assert!(states_seen.contains(&DownloadTaskState::Downloading));
        assert!(states_seen.contains(&DownloadTaskState::Retrying));

        let saved_path = PathBuf::from(done.saved_path.as_deref().unwrap());
        assert!(saved_path.exists());
        assert_eq!(
            std::fs::read(&saved_path).unwrap(),
            b"PNG_ORIGINAL_BYTES_OK"
        );
        assert!(saved_path.ends_with(
            PathBuf::from("Bilibili")
                .join("Painter_Demo_01")
                .join("9001_p01.png")
        ));
        assert!(db.is_media_downloaded(Platform::Bilibili, "9001_0").unwrap());

        // Second call without force_redownload skips cleanly via SQLite deduplication.
        let skipped = execute_single_download(
            None,
            &http,
            &db,
            dir.path(),
            &item,
            3,
            Duration::from_millis(10),
            |_| {},
        )
        .await;
        assert_eq!(skipped.state, DownloadTaskState::Skipped);
    }
}
