use std::time::Duration;

use reqwest::{redirect::Policy, Client, Proxy};
use url::Url;

use crate::error::{AppError, AppResult};
use crate::models::ProxyConfig;

pub const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36";

/// Builds a cross-platform `reqwest::Client` (backed by `rustls-tls`) honoring proxy preferences.
pub fn build_http_client(proxy: &ProxyConfig, timeout: Duration) -> AppResult<Client> {
    build_http_client_with_redirect(proxy, timeout, Policy::limited(5))
}

/// Builds a `reqwest::Client` with a custom redirect policy while reusing unified proxy settings.
pub fn build_http_client_with_redirect(
    proxy: &ProxyConfig,
    timeout: Duration,
    redirect_policy: Policy,
) -> AppResult<Client> {
    let mut builder = Client::builder()
        .user_agent(DEFAULT_USER_AGENT)
        .connect_timeout(Duration::from_secs(12))
        .timeout(timeout)
        .pool_max_idle_per_host(8)
        .redirect(redirect_policy);

    match proxy {
        ProxyConfig::System => {
            // reqwest enables system/env proxy discovery by default.
        }
        ProxyConfig::Disabled => {
            builder = builder.no_proxy();
        }
        ProxyConfig::Manual { url } => {
            let trimmed = url.trim();
            validate_proxy_url(trimmed)?;
            // Prefer `socks5h://` over `socks5://` so DNS resolves through the proxy
            // (avoids local DNS pollution when accessing X).
            let effective = if let Some(rest) = trimmed.strip_prefix("socks5://") {
                format!("socks5h://{rest}")
            } else {
                trimmed.to_string()
            };
            let reqwest_proxy = Proxy::all(&effective).map_err(|e| AppError::InvalidInput {
                message: format!("代理地址无效 ({trimmed}): {e}"),
            })?;
            builder = builder.no_proxy().proxy(reqwest_proxy);
        }
    }

    builder.build().map_err(|e| AppError::NetworkProxy {
        detail: format!("初始化 HTTP 客户端失败: {e}"),
    })
}

fn validate_proxy_url(raw: &str) -> AppResult<()> {
    let parsed = Url::parse(raw).map_err(|_| AppError::InvalidInput {
        message: format!("代理地址格式不正确，示例：http://127.0.0.1:8080 或 socks5://127.0.0.1:1080（当前：{raw}）"),
    })?;

    match parsed.scheme() {
        "http" | "https" | "socks5" | "socks5h" => {}
        other => {
            return Err(AppError::InvalidInput {
                message: format!("不支持的代理协议 '{other}'，请使用 http / https / socks5。"),
            });
        }
    }

    if parsed.host_str().is_none() {
        return Err(AppError::InvalidInput {
            message: format!("代理地址缺少主机名：{raw}"),
        });
    }

    Ok(())
}

/// Formats a concise transport error description without dumping huge query strings (e.g. GraphQL features).
fn format_reqwest_brief(err: &reqwest::Error) -> String {
    let target = err.url().map(|u| {
        let host = u.host_str().unwrap_or("");
        let path = u.path();
        if path.is_empty() || path == "/" {
            host.to_string()
        } else {
            format!("{host}{path}")
        }
    });

    let mut root_msg = String::new();
    let mut source = std::error::Error::source(err);
    while let Some(s) = source {
        root_msg = s.to_string();
        source = s.source();
    }

    match (target, root_msg.is_empty()) {
        (Some(t), false) => format!("{t} ({root_msg})"),
        (Some(t), true) => t,
        (None, false) => root_msg,
        (None, true) => err.to_string(),
    }
}

/// Converts a transport-level `reqwest::Error` into a user-friendly `AppError::NetworkProxy`.
pub fn classify_reqwest_error(err: reqwest::Error) -> AppError {
    let brief = format_reqwest_brief(&err);
    let detail = if err.is_timeout() {
        format!("请求超时: {brief}")
    } else if err.is_connect() {
        format!("连接被拒绝或代理未启动: {brief}")
    } else if err.is_decode() {
        return AppError::ParseError {
            detail: format!("响应体解码失败: {brief}"),
        };
    } else {
        brief
    };

    AppError::NetworkProxy { detail }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_clients_for_all_proxy_modes() {
        assert!(build_http_client(&ProxyConfig::System, Duration::from_secs(15)).is_ok());
        assert!(build_http_client(&ProxyConfig::Disabled, Duration::from_secs(15)).is_ok());
        assert!(build_http_client(
            &ProxyConfig::Manual {
                url: "http://127.0.0.1:8080".into()
            },
            Duration::from_secs(15)
        )
        .is_ok());
        assert!(build_http_client(
            &ProxyConfig::Manual {
                url: "socks5://127.0.0.1:1080".into()
            },
            Duration::from_secs(15)
        )
        .is_ok());
    }

    #[test]
    fn rejects_invalid_proxy_urls() {
        assert!(build_http_client(
            &ProxyConfig::Manual {
                url: "not-a-url".into()
            },
            Duration::from_secs(15)
        )
        .is_err());
        assert!(build_http_client(
            &ProxyConfig::Manual {
                url: "ftp://127.0.0.1:21".into()
            },
            Duration::from_secs(15)
        )
        .is_err());
    }
}
