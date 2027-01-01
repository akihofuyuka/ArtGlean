use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};
#[cfg(not(target_os = "android"))]
use std::time::UNIX_EPOCH;

use md5::{Digest, Md5};
use reqwest::{redirect::Policy, Client};
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder};
use tokio::sync::Semaphore;
use url::{form_urlencoded, Host, Url};

use crate::error::{AppError, AppResult};
use crate::models::{Platform, ProxyConfig};
use crate::net::{build_http_client_with_redirect, classify_reqwest_error};
use crate::state::AppState;

pub const IMAGE_PROXY_SCHEME: &str = "artglean-img";
const IMAGE_PROXY_TIMEOUT: Duration = Duration::from_secs(25);
const MAX_PROXIED_IMAGE_BYTES: usize = 32 * 1024 * 1024;
const MAX_AVATAR_CACHE_BYTES: usize = 512 * 1024;
const AVATAR_CACHE_TTL_SECS: u64 = 7 * 24 * 3600;
#[cfg(not(target_os = "android"))]
const DESKTOP_SAVED_THUMB_MAX_EDGE: u32 = 480;
const MAX_REDIRECT_HOPS: usize = 3;
const AVATAR_PACING_DELAY: Duration = Duration::from_millis(80);

static TMP_WRITE_SEQ: AtomicU64 = AtomicU64::new(1);
static AVATAR_CLEANUP_STARTED: AtomicBool = AtomicBool::new(false);

fn is_allowed_image_extension(path: &str) -> bool {
    let lower = path.trim().to_ascii_lowercase();
    lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
        || lower.ends_with(".webp")
        || lower.ends_with(".gif")
        || lower.ends_with(".avif")
}

/// Writes bytes atomically via a unique temp file + rename so concurrent readers never see partial files.
async fn atomic_write_bytes(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let seq = TMP_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.tmp.{}-{}",
        dest.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("cache"),
        std::process::id(),
        seq
    );
    let tmp_path = dest.with_file_name(tmp_name);
    tokio::fs::write(&tmp_path, bytes).await?;
    if let Err(err) = tokio::fs::rename(&tmp_path, dest).await {
        // On Windows rename fails if destination already exists; replace cleanly
        let _ = tokio::fs::remove_file(dest).await;
        if let Err(err2) = tokio::fs::rename(&tmp_path, dest).await {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(err2.kind().eq(&std::io::ErrorKind::NotFound).then_some(err).unwrap_or(err2));
        }
    }
    Ok(())
}

/// Spawns a one-shot background sweep per session to prune expired avatar cache & leftover `.tmp` files.
fn spawn_avatar_cache_cleanup_once(cache_dir: PathBuf) {
    if AVATAR_CLEANUP_STARTED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let Ok(mut entries) = tokio::fs::read_dir(&cache_dir).await else {
            return;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let Ok(meta) = entry.metadata().await else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let is_stale_tmp = name_str.contains(".tmp.")
                && meta
                    .modified()
                    .ok()
                    .and_then(|m| SystemTime::now().duration_since(m).ok())
                    .map(|age| age.as_secs() > 300)
                    .unwrap_or(false);
            let is_expired = meta
                .modified()
                .ok()
                .and_then(|m| SystemTime::now().duration_since(m).ok())
                .map(|age| age.as_secs() > AVATAR_CACHE_TTL_SECS)
                .unwrap_or(false);
            if is_stale_tmp || is_expired {
                let _ = tokio::fs::remove_file(&path).await;
            }
        }
    });
}

#[cfg(not(target_os = "android"))]
fn validate_desktop_saved_path(raw_path: &str, allowed_roots: &[PathBuf]) -> Option<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || !is_allowed_image_extension(trimmed) {
        return None;
    }
    let canonical = std::fs::canonicalize(trimmed).ok()?;
    if !canonical.is_file() {
        return None;
    }
    let in_allowed_root = allowed_roots.iter().any(|root| {
        std::fs::canonicalize(root)
            .map(|croot| canonical.starts_with(&croot))
            .unwrap_or(false)
    });
    if !in_allowed_root {
        return None;
    }
    Some(canonical)
}

#[cfg(not(target_os = "android"))]
async fn read_desktop_saved_image(
    raw_path: &str,
    allowed_roots: &[PathBuf],
    thumb_cache_dir: &Path,
    is_thumb: bool,
) -> Option<(String, Vec<u8>)> {
    let canonical = validate_desktop_saved_path(raw_path, allowed_roots)?;
    let meta = tokio::fs::metadata(&canonical).await.ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_PROXIED_IMAGE_BYTES as u64 {
        return None;
    }

    if is_thumb {
        let mtime_secs = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut hasher = Md5::new();
        hasher.update(canonical.to_string_lossy().as_bytes());
        hasher.update(mtime_secs.to_le_bytes());
        hasher.update(meta.len().to_le_bytes());
        let cache_key = format!("{:x}.jpg", hasher.finalize());
        let thumb_path = thumb_cache_dir.join(cache_key);

        if let Ok(cached_bytes) = tokio::fs::read(&thumb_path).await {
            if !cached_bytes.is_empty() {
                return Some(("image/jpeg".to_string(), cached_bytes));
            }
        }

        let src_path = canonical.clone();
        let encoded_thumb = tokio::task::spawn_blocking(move || -> Option<Vec<u8>> {
            let reader = image::ImageReader::open(&src_path).ok()?.with_guessed_format().ok()?;
            let img = reader.decode().ok()?;
            let resized = if img.width().max(img.height()) > DESKTOP_SAVED_THUMB_MAX_EDGE {
                img.thumbnail(DESKTOP_SAVED_THUMB_MAX_EDGE, DESKTOP_SAVED_THUMB_MAX_EDGE)
            } else {
                img
            };
            let mut out = Vec::new();
            let mut cursor = std::io::Cursor::new(&mut out);
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, 82);
            encoder.encode_image(&resized.to_rgb8()).ok()?;
            Some(out)
        })
        .await
        .ok()
        .flatten();

        if let Some(thumb_bytes) = encoded_thumb {
            let _ = atomic_write_bytes(&thumb_path, &thumb_bytes).await;
            return Some(("image/jpeg".to_string(), thumb_bytes));
        }
    }

    let bytes = tokio::fs::read(&canonical).await.ok()?;
    let mime = infer_image_mime(&canonical.to_string_lossy()).to_string();
    Some((mime, bytes))
}

/// Per-platform upstream concurrency limiters so burst avatar/thumbnail loads
/// never flood Bilibili or X CDNs and trigger risk-control / verification.
struct ProxyRateLimiters {
    bilibili_media: Arc<Semaphore>,
    x_media: Arc<Semaphore>,
    bilibili_avatar: Arc<Semaphore>,
    x_avatar: Arc<Semaphore>,
}

fn proxy_limiters() -> &'static ProxyRateLimiters {
    static LIMITERS: OnceLock<ProxyRateLimiters> = OnceLock::new();
    LIMITERS.get_or_init(|| ProxyRateLimiters {
        bilibili_media: Arc::new(Semaphore::new(4)),
        x_media: Arc::new(Semaphore::new(4)),
        bilibili_avatar: Arc::new(Semaphore::new(2)),
        x_avatar: Arc::new(Semaphore::new(2)),
    })
}

fn is_avatar_request(uri_str: &str, target_url: &Url) -> bool {
    if let Some((_, query)) = uri_str.split_once('?') {
        let query_no_frag = query.split('#').next().unwrap_or(query);
        for (k, v) in form_urlencoded::parse(query_no_frag.as_bytes()) {
            if k == "kind" && v.trim() == "avatar" {
                return true;
            }
        }
    }
    let path = target_url.path().to_ascii_lowercase();
    path.contains("/bfs/face/") || path.contains("/profile_images/")
}

fn avatar_cache_path(cache_dir: &Path, target_url: &Url) -> PathBuf {
    let mut hasher = Md5::new();
    hasher.update(target_url.as_str().as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    let ext = match infer_image_mime(target_url.path()) {
        "image/webp" => "webp",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/avif" => "avif",
        _ => "jpg",
    };
    cache_dir.join(format!("{hex}.{ext}"))
}

async fn read_cached_avatar(path: &Path) -> Option<(String, Vec<u8>)> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    if !meta.is_file() {
        return None;
    }
    if let Ok(modified) = meta.modified() {
        if let Ok(age) = SystemTime::now().duration_since(modified) {
            if age.as_secs() > AVATAR_CACHE_TTL_SECS {
                return None;
            }
        }
    }
    let bytes = tokio::fs::read(path).await.ok()?;
    if bytes.is_empty() || bytes.len() > MAX_AVATAR_CACHE_BYTES {
        return None;
    }
    let mime = infer_image_mime(&path.to_string_lossy()).to_string();
    Some((mime, bytes))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedImageTarget {
    pub url: Url,
    pub platform: Platform,
}

#[derive(Debug, Clone)]
pub struct ProxiedImageResponse {
    pub status: u16,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Returns the platform-appropriate origin for Tauri 2 custom URI scheme requests.
pub fn image_proxy_origin() -> &'static str {
    #[cfg(any(windows, target_os = "android"))]
    {
        "http://artglean-img.localhost"
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        "artglean-img://localhost"
    }
}

/// Formats a raw upstream image URL into an `artglean-img` proxied URL.
pub fn build_proxied_image_url(raw_url: &str) -> String {
    let encoded: String = form_urlencoded::byte_serialize(raw_url.as_bytes()).collect();
    format!("{}/proxy?url={encoded}", image_proxy_origin())
}

/// Strictly validates whether `raw_url` belongs to an allowlisted Bilibili or X image CDN host.
///
/// Security guards:
/// - Scheme must be `https` or `http` (no `file://`, `ftp://`, `data:`, etc.)
/// - No URL userinfo (`user:pass@host`)
/// - Host must be a DNS domain (rejects raw IPv4/IPv6 literals and `localhost`)
/// - Port must be standard (`None`, `80`, or `443`)
/// - Domain must match Bilibili (`*.hdslb.com` / `hdslb.com` / `*.biliimg.com` / `biliimg.com`) or X (`pbs.twimg.com` / `abs.twimg.com`)
pub fn validate_allowed_image_url(raw_url: &str) -> AppResult<AllowedImageTarget> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput {
            message: "图片代理请求缺少目标 URL".to_string(),
        });
    }

    let parsed = Url::parse(trimmed).map_err(|_| AppError::InvalidInput {
        message: format!("图片 URL 格式无效: {trimmed}"),
    })?;

    validate_parsed_url(&parsed)
}

fn validate_parsed_url(parsed: &Url) -> AppResult<AllowedImageTarget> {
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(AppError::InvalidInput {
            message: format!("仅允许转发 http/https 图片协议，已拒绝: {}", parsed.scheme()),
        });
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::InvalidInput {
            message: "拒绝包含认证信息的图片 URL".to_string(),
        });
    }

    if let Some(port) = parsed.port() {
        if port != 80 && port != 443 {
            return Err(AppError::InvalidInput {
                message: format!("拒绝非标准端口 ({port}) 的图片转发请求"),
            });
        }
    }

    let domain = match parsed.host() {
        Some(Host::Domain(d)) => d.trim_end_matches('.').to_ascii_lowercase(),
        _ => {
            return Err(AppError::InvalidInput {
                message: "图片代理仅允许白名单域名，禁止访问 IP 地址或本地回环地址".to_string(),
            });
        }
    };

    let platform = classify_allowlisted_domain(&domain).ok_or_else(|| AppError::InvalidInput {
        message: format!("域名 '{domain}' 不在图片代理白名单中（仅允许 B 站 *.hdslb.com / *.biliimg.com 与 X pbs.twimg.com）"),
    })?;

    Ok(AllowedImageTarget {
        url: parsed.clone(),
        platform,
    })
}

fn classify_allowlisted_domain(domain: &str) -> Option<Platform> {
    if domain == "hdslb.com"
        || domain.ends_with(".hdslb.com")
        || domain == "biliimg.com"
        || domain.ends_with(".biliimg.com")
    {
        return Some(Platform::Bilibili);
    }
    if domain == "pbs.twimg.com" || domain == "abs.twimg.com" {
        return Some(Platform::X);
    }
    None
}

/// Builds a dedicated image-proxy HTTP client that:
/// 1. Reuses the user's configured `ProxyConfig` (so X `pbs.twimg.com` traffic uses manual/system proxy)
/// 2. Re-validates every HTTP redirect hop against the exact same image domain allowlist
pub fn build_image_proxy_client(proxy: &ProxyConfig) -> AppResult<Client> {
    let redirect_policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_REDIRECT_HOPS {
            return attempt.error("image proxy exceeded max redirect hops");
        }
        if validate_parsed_url(attempt.url()).is_err() {
            return attempt.error("image proxy blocked redirect to non-allowlisted host");
        }
        attempt.follow()
    });

    build_http_client_with_redirect(proxy, IMAGE_PROXY_TIMEOUT, redirect_policy)
}

/// Extracts the `url` query parameter from a custom-protocol request URI.
pub fn extract_target_url_from_uri(uri_str: &str) -> Option<String> {
    let query = uri_str.split_once('?')?.1;
    let query_no_frag = query.split('#').next().unwrap_or(query);
    for (k, v) in form_urlencoded::parse(query_no_frag.as_bytes()) {
        if k == "url" {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Fetches an already-allowlisted image target, injecting platform anti-hotlink headers.
pub async fn fetch_allowed_image(
    client: &Client,
    target: &AllowedImageTarget,
) -> AppResult<ProxiedImageResponse> {
    fetch_image_bytes(client, &target.url, target.platform).await
}

async fn fetch_image_bytes(
    client: &Client,
    url: &Url,
    platform: Platform,
) -> AppResult<ProxiedImageResponse> {
    let mut req = client
        .get(url.clone())
        .header("Accept", "image/avif,image/webp,image/apng,image/*,*/*;q=0.8");

    match platform {
        Platform::Bilibili => {
            req = req
                .header("Referer", "https://www.bilibili.com/")
                .header("Origin", "https://www.bilibili.com");
        }
        Platform::X => {
            req = req.header("Referer", "https://x.com/");
        }
    }

    let resp = req.send().await.map_err(classify_reqwest_error)?;
    let status = resp.status().as_u16();

    if let Some(len) = resp.content_length() {
        if len as usize > MAX_PROXIED_IMAGE_BYTES {
            return Err(AppError::InvalidInput {
                message: "图片体积超出本地预览代理上限 (32MB)".to_string(),
            });
        }
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| infer_image_mime(url.path()).to_string());

    let bytes = resp.bytes().await.map_err(classify_reqwest_error)?;
    if bytes.len() > MAX_PROXIED_IMAGE_BYTES {
        return Err(AppError::InvalidInput {
            message: "图片体积超出本地预览代理上限 (32MB)".to_string(),
        });
    }

    Ok(ProxiedImageResponse {
        status,
        content_type,
        bytes: bytes.to_vec(),
    })
}

fn infer_image_mime(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".avif") {
        "image/avif"
    } else {
        "image/jpeg"
    }
}

/// Extracts `(platform, media_id, is_thumb)` from a `/saved?...` URI.
fn extract_saved_media_params(uri_str: &str) -> Option<(Platform, String, bool)> {
    let query = uri_str.split_once('?')?.1;
    let query_no_frag = query.split('#').next().unwrap_or(query);
    let mut platform: Option<Platform> = None;
    let mut media_id: Option<String> = None;
    let mut is_thumb = false;

    for (k, v) in form_urlencoded::parse(query_no_frag.as_bytes()) {
        match k.as_ref() {
            "platform" => {
                platform = match v.trim().to_ascii_lowercase().as_str() {
                    "bilibili" => Some(Platform::Bilibili),
                    "x" => Some(Platform::X),
                    _ => None,
                };
            }
            "media_id" => {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    media_id = Some(trimmed.to_string());
                }
            }
            "thumb" => {
                is_thumb = matches!(v.trim(), "1" | "true" | "yes");
            }
            _ => {}
        }
    }

    Some((platform?, media_id?, is_thumb))
}

/// Builds a lightweight cloud fallback URL ONLY when a saved record's local file does not exist
/// on this device (e.g. synced over WebDAV from another device).
fn build_saved_cloud_fallback_url(platform: Platform, original_url: &str, is_thumb: bool) -> String {
    let trimmed = original_url.trim();
    if !is_thumb || trimmed.is_empty() {
        return trimmed.to_string();
    }
    match platform {
        Platform::Bilibili => {
            let base = trimmed.split('@').next().unwrap_or(trimmed);
            format!("{base}@480w.webp")
        }
        Platform::X => {
            if let Ok(mut parsed) = Url::parse(trimmed) {
                let pairs: Vec<(String, String)> = parsed
                    .query_pairs()
                    .filter(|(k, _)| k != "format" && k != "name")
                    .map(|(k, v)| (k.into_owned(), v.into_owned()))
                    .collect();
                {
                    let mut qp = parsed.query_pairs_mut();
                    qp.clear();
                    for (k, v) in pairs {
                        qp.append_pair(&k, &v);
                    }
                    qp.append_pair("format", "webp");
                    qp.append_pair("name", "small");
                }
                parsed.to_string()
            } else {
                trimmed.to_string()
            }
        }
    }
}

/// Tauri 2 asynchronous URI scheme handler registered on `"artglean-img"`.
///
/// Routes:
/// - `/saved?platform=<bilibili|x>&media_id=<id>[&thumb=1]`:
///   Reads the downloaded image directly from local storage (Windows filesystem or Android MediaStore/SAF)
///   with zero network traffic; falls back to allowlisted cloud preview only if the local file is absent.
/// - `/proxy?url=<allowlisted_url>`:
///   Allowlisted anti-hotlink proxy for Bilibili and X preview images.
pub fn handle_image_protocol_request<R: tauri::Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let uri = request.uri().to_string();
    let req_path = request.uri().path();

    if req_path == "/saved" {
        handle_saved_media_request(ctx, &uri, responder);
        return;
    }

    let Some(raw_target) = extract_target_url_from_uri(&uri) else {
        responder.respond(text_response(
            StatusCode::BAD_REQUEST,
            "missing `url` query parameter",
        ));
        return;
    };

    let target = match validate_allowed_image_url(&raw_target) {
        Ok(t) => t,
        Err(err) => {
            responder.respond(text_response(
                StatusCode::FORBIDDEN,
                &err.to_payload().message,
            ));
            return;
        }
    };

    let state = ctx.app_handle().state::<AppState>();
    let client = state.image_proxy_http();
    let avatar_cache_dir = state.data_root_dir().join("avatar_cache");
    let is_avatar = is_avatar_request(&uri, &target.url);
    if is_avatar {
        spawn_avatar_cache_cleanup_once(avatar_cache_dir.clone());
    }

    tauri::async_runtime::spawn(async move {
        // 1. For avatars, serve from persistent local disk cache first (zero upstream traffic)
        let cache_file = if is_avatar {
            Some(avatar_cache_path(&avatar_cache_dir, &target.url))
        } else {
            None
        };
        if let Some(ref cp) = cache_file {
            if let Some((mime, bytes)) = read_cached_avatar(cp).await {
                let resp = Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, mime)
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .header(header::CACHE_CONTROL, "public, max-age=604800")
                    .header("X-Content-Type-Options", "nosniff")
                    .header("X-ArtGlean-Source", "avatar-cache")
                    .body(bytes)
                    .unwrap_or_else(|_| {
                        text_response(StatusCode::INTERNAL_SERVER_ERROR, "build response failed")
                    });
                responder.respond(resp);
                return;
            }
        }

        // 2. Throttle upstream concurrency per platform (gentle pacing for avatars so feed never gets risk-controlled)
        let limiters = proxy_limiters();
        let sem = match (target.platform, is_avatar) {
            (Platform::Bilibili, true) => limiters.bilibili_avatar.clone(),
            (Platform::X, true) => limiters.x_avatar.clone(),
            (Platform::Bilibili, false) => limiters.bilibili_media.clone(),
            (Platform::X, false) => limiters.x_media.clone(),
        };
        let _permit = match sem.acquire_owned().await {
            Ok(p) => p,
            Err(_) => {
                responder.respond(text_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "image proxy busy",
                ));
                return;
            }
        };

        let response = match fetch_allowed_image(&client, &target).await {
            Ok(img) => {
                let status = StatusCode::from_u16(img.status).unwrap_or(StatusCode::BAD_GATEWAY);
                if status.is_success() {
                    if let Some(ref cp) = cache_file {
                        if !img.bytes.is_empty() && img.bytes.len() <= MAX_AVATAR_CACHE_BYTES {
                            let _ = atomic_write_bytes(cp, &img.bytes).await;
                        }
                    }
                }

                let mut builder = Response::builder()
                    .status(status)
                    .header(header::CONTENT_TYPE, img.content_type)
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .header("X-Content-Type-Options", "nosniff");

                if status.is_success() {
                    builder = builder.header(header::CACHE_CONTROL, "public, max-age=86400");
                }

                builder
                    .body(img.bytes)
                    .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "build response failed"))
            }
            Err(err) => text_response(StatusCode::BAD_GATEWAY, &err.to_payload().message),
        };

        responder.respond(response);

        if is_avatar {
            tokio::time::sleep(AVATAR_PACING_DELAY).await;
        }
        drop(_permit);
    });
}

fn handle_saved_media_request<R: tauri::Runtime>(
    ctx: UriSchemeContext<'_, R>,
    uri: &str,
    responder: UriSchemeResponder,
) {
    let Some((platform, media_id, is_thumb)) = extract_saved_media_params(uri) else {
        responder.respond(text_response(
            StatusCode::BAD_REQUEST,
            "missing `platform` or `media_id` query parameter",
        ));
        return;
    };

    let app = ctx.app_handle().clone();
    let state = app.state::<AppState>();
    let record = match state.db().get_downloaded_media(platform, &media_id) {
        Ok(Some(rec)) => rec,
        Ok(None) => {
            responder.respond(text_response(StatusCode::NOT_FOUND, "saved media record not found"));
            return;
        }
        Err(err) => {
            responder.respond(text_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                &err.to_payload().message,
            ));
            return;
        }
    };

    let root_dir = state.download_root_dir();
    let default_root_dir = state.dirs().default_download_dir.clone();
    let historical_roots: Vec<PathBuf> = state
        .db()
        .load_download_root_history()
        .into_iter()
        .map(PathBuf::from)
        .collect();
    let saved_thumb_cache_dir = state.data_root_dir().join("saved_thumbs");
    let client = state.image_proxy_http();

    tauri::async_runtime::spawn(async move {
        // 1. Always attempt local disk / MediaStore / SAF read first (zero network traffic),
        //    except for remote-synced deduplication records which have no local file on this device.
        let local_result: Option<(String, Vec<u8>)> = if record.saved_path.trim().starts_with("synced://") {
            let _ = (&app, &root_dir, &default_root_dir, &historical_roots, &saved_thumb_cache_dir);
            None
        } else {
            #[cfg(target_os = "android")]
            {
                let _ = (&default_root_dir, &historical_roots, &saved_thumb_cache_dir);
                if !is_allowed_image_extension(&record.saved_path) {
                    None
                } else {
                    let app_for_read = app.clone();
                    let root_for_read = root_dir.to_string_lossy().to_string();
                    let path_for_read = record.saved_path.clone();
                    let max_edge = if is_thumb { 480 } else { 0 };
                    tokio::task::spawn_blocking(move || {
                        crate::android_plugin::read_saved_file(
                            &app_for_read,
                            &root_for_read,
                            &path_for_read,
                            max_edge,
                        )
                        .ok()
                        .flatten()
                    })
                    .await
                    .ok()
                    .flatten()
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                let _ = &app;
                let mut allowed_roots = Vec::with_capacity(2 + historical_roots.len());
                allowed_roots.push(root_dir);
                allowed_roots.push(default_root_dir);
                allowed_roots.extend(historical_roots);
                read_desktop_saved_image(
                    &record.saved_path,
                    &allowed_roots,
                    &saved_thumb_cache_dir,
                    is_thumb,
                )
                .await
            }
        };

        if let Some((mime, bytes)) = local_result {
            let resp = Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .header(header::CACHE_CONTROL, "public, max-age=3600")
                .header("X-Content-Type-Options", "nosniff")
                .header("X-ArtGlean-Source", "local")
                .body(bytes)
                .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "build response failed"));
            responder.respond(resp);
            return;
        }

        // 2. Graceful fallback for records synced from another device (file absent locally)
        let fallback_url =
            build_saved_cloud_fallback_url(record.platform, &record.original_url, is_thumb);
        let Ok(target) = validate_allowed_image_url(&fallback_url) else {
            responder.respond(text_response(StatusCode::NOT_FOUND, "local saved file not found"));
            return;
        };

        let response = match fetch_allowed_image(&client, &target).await {
            Ok(img) => {
                let status = StatusCode::from_u16(img.status).unwrap_or(StatusCode::BAD_GATEWAY);
                let mut builder = Response::builder()
                    .status(status)
                    .header(header::CONTENT_TYPE, img.content_type)
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .header("X-Content-Type-Options", "nosniff")
                    .header("X-ArtGlean-Source", "cloud-fallback");
                if status.is_success() {
                    builder = builder.header(header::CACHE_CONTROL, "public, max-age=86400");
                }
                builder
                    .body(img.bytes)
                    .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "build response failed"))
            }
            Err(err) => text_response(StatusCode::BAD_GATEWAY, &err.to_payload().message),
        };

        responder.respond(response);
    });
}

fn text_response(status: StatusCode, body: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(body.as_bytes().to_vec())
        .expect("static error response builder must succeed")
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    #[test]
    fn allows_bilibili_hdslb_and_x_twimg_domains() {
        let bili = validate_allowed_image_url(
            "https://i0.hdslb.com/bfs/new_dyn/demo.jpg@640w.webp",
        )
        .unwrap();
        assert_eq!(bili.platform, Platform::Bilibili);

        let bili2 = validate_allowed_image_url("https://i2.hdslb.com/bfs/face/avatar.jpg").unwrap();
        assert_eq!(bili2.platform, Platform::Bilibili);

        let bili3 = validate_allowed_image_url(
            "https://album.biliimg.com/bfs/new_dyn/demo.jpg@1280w.webp",
        )
        .unwrap();
        assert_eq!(bili3.platform, Platform::Bilibili);

        let x = validate_allowed_image_url(
            "https://pbs.twimg.com/media/Demo01?format=jpg&name=medium",
        )
        .unwrap();
        assert_eq!(x.platform, Platform::X);

        let x_abs = validate_allowed_image_url(
            "https://abs.twimg.com/sticky/default_profile_images/default.png",
        )
        .unwrap();
        assert_eq!(x_abs.platform, Platform::X);
    }

    #[test]
    fn blocks_arbitrary_domains_ips_non_standard_ports_and_spoofed_suffixes() {
        assert!(validate_allowed_image_url("https://example.com/pic.jpg").is_err());
        assert!(validate_allowed_image_url("https://evil-hdslb.com/pic.jpg").is_err());
        assert!(validate_allowed_image_url("https://evil-biliimg.com/pic.jpg").is_err());
        assert!(validate_allowed_image_url("https://pbs.twimg.com.evil.net/pic.jpg").is_err());
        assert!(validate_allowed_image_url("http://127.0.0.1/secret").is_err());
        assert!(validate_allowed_image_url("http://[::1]/secret").is_err());
        assert!(validate_allowed_image_url("http://localhost:8080/admin").is_err());
        assert!(validate_allowed_image_url("https://i0.hdslb.com:8443/bfs/a.jpg").is_err());
        assert!(validate_allowed_image_url("file:///etc/passwd").is_err());
        assert!(validate_allowed_image_url("https://user:pass@i0.hdslb.com/bfs/a.jpg").is_err());
    }

    #[test]
    fn extracts_encoded_target_url_from_custom_scheme_uri() {
        let raw = "https://pbs.twimg.com/media/Demo01?format=jpg&name=medium";
        let proxied = build_proxied_image_url(raw);
        let extracted = extract_target_url_from_uri(&proxied).unwrap();
        assert_eq!(extracted, raw);
    }

    #[tokio::test]
    async fn injects_bilibili_referer_and_x_referer_on_proxy_fetch() {
        let server = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/bfs/new_dyn/demo.webp"))
            .and(header("Referer", "https://www.bilibili.com/"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Content-Type", "image/webp")
                    .set_body_bytes(b"RIFF_MOCK_WEBP".to_vec()),
            )
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/media/Demo01"))
            .and(header("Referer", "https://x.com/"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Content-Type", "image/jpeg")
                    .set_body_bytes(b"JPEG_MOCK".to_vec()),
            )
            .mount(&server)
            .await;

        let client = build_image_proxy_client(&ProxyConfig::Disabled).unwrap();

        let bili_url = Url::parse(&format!("{}/bfs/new_dyn/demo.webp", server.uri())).unwrap();
        let bili_resp = fetch_image_bytes(&client, &bili_url, Platform::Bilibili)
            .await
            .unwrap();
        assert_eq!(bili_resp.status, 200);
        assert_eq!(bili_resp.content_type, "image/webp");
        assert_eq!(bili_resp.bytes, b"RIFF_MOCK_WEBP");

        let x_url = Url::parse(&format!("{}/media/Demo01", server.uri())).unwrap();
        let x_resp = fetch_image_bytes(&client, &x_url, Platform::X)
            .await
            .unwrap();
        assert_eq!(x_resp.status, 200);
        assert_eq!(x_resp.content_type, "image/jpeg");
        assert_eq!(x_resp.bytes, b"JPEG_MOCK");
    }

    #[test]
    fn saved_path_validation_blocks_non_images_and_outside_roots() {
        let tmp = tempfile::tempdir().unwrap();
        let allowed = tmp.path().join("downloads");
        let outside = tmp.path().join("secrets");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let good_img = allowed.join("art.png");
        let bad_ext = allowed.join("artglean.db");
        let outside_img = outside.join("private.png");
        std::fs::write(&good_img, b"fake").unwrap();
        std::fs::write(&bad_ext, b"sqlite").unwrap();
        std::fs::write(&outside_img, b"secret").unwrap();

        assert!(validate_desktop_saved_path(&good_img.to_string_lossy(), &[allowed.clone()]).is_some());
        assert!(validate_desktop_saved_path(&bad_ext.to_string_lossy(), &[allowed.clone()]).is_none());
        assert!(validate_desktop_saved_path(&outside_img.to_string_lossy(), &[allowed]).is_none());
    }
}
