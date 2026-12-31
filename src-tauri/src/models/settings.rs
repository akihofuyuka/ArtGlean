use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum ProxyConfig {
    /// Respect OS / environment proxy settings (default).
    #[default]
    System,
    /// Explicitly route traffic through a local HTTP/HTTPS/SOCKS5 proxy (e.g. Windows desktop).
    Manual { url: String },
    /// Bypass any system proxy.
    Disabled,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum XThumbSize {
    Small,
    #[default]
    Medium,
}

impl XThumbSize {
    pub fn as_query_value(self) -> &'static str {
        match self {
            XThumbSize::Small => "small",
            XThumbSize::Medium => "medium",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BilibiliFetchOptions {
    /// Target minimum number of images collected per batch before returning.
    pub target_image_count: usize,
    /// Circuit breaker limit: pause when consecutive empty pages exceed this threshold (default 5).
    pub max_consecutive_empty_pages: usize,
    /// Lower bound of inter-request throttle delay in milliseconds (default 400ms).
    pub min_delay_ms: u64,
    /// Upper bound of inter-request throttle delay in milliseconds (default 800ms).
    pub max_delay_ms: u64,
}

impl Default for BilibiliFetchOptions {
    fn default() -> Self {
        Self {
            target_image_count: 20,
            max_consecutive_empty_pages: 5,
            min_delay_ms: 400,
            max_delay_ms: 800,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct XFetchOptions {
    /// GraphQL `count` variable passed to `UserMedia`.
    pub count_per_page: u32,
    /// Preview thumbnail size (`small` or `medium`); original always uses `orig`.
    pub thumb_size: XThumbSize,
}

impl Default for XFetchOptions {
    fn default() -> Self {
        Self {
            count_per_page: 40,
            thumb_size: XThumbSize::Medium,
        }
    }
}
