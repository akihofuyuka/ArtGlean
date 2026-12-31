use std::time::Duration;

use reqwest::{redirect::Policy, Client};
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{Manager, UriSchemeContext, UriSchemeResponder};
use url::{form_urlencoded, Host, Url};

use crate::error::{AppError, AppResult};
use crate::models::{Platform, ProxyConfig};
use crate::net::{build_http_client_with_redirect, classify_reqwest_error};
use crate::state::AppState;

pub const IMAGE_PROXY_SCHEME: &str = "artglean-img";
const IMAGE_PROXY_TIMEOUT: Duration = Duration::from_secs(25);
const MAX_PROXIED_IMAGE_BYTES: usize = 32 * 1024 * 1024;
const MAX_REDIRECT_HOPS: usize = 3;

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
/// - Domain must match Bilibili (`*.hdslb.com` / `hdslb.com`) or X (`pbs.twimg.com` / `abs.twimg.com`)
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
        message: format!("域名 '{domain}' 不在图片代理白名单中（仅允许 B 站 *.hdslb.com 与 X pbs.twimg.com）"),
    })?;

    Ok(AllowedImageTarget {
        url: parsed.clone(),
        platform,
    })
}

fn classify_allowlisted_domain(domain: &str) -> Option<Platform> {
    if domain == "hdslb.com" || domain.ends_with(".hdslb.com") {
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

/// Tauri 2 asynchronous URI scheme handler registered on `"artglean-img"`.
pub fn handle_image_protocol_request<R: tauri::Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let uri = request.uri().to_string();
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

    let client = ctx.app_handle().state::<AppState>().image_proxy_http();

    tauri::async_runtime::spawn(async move {
        let response = match fetch_allowed_image(&client, &target).await {
            Ok(img) => {
                let status = StatusCode::from_u16(img.status).unwrap_or(StatusCode::BAD_GATEWAY);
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
}
