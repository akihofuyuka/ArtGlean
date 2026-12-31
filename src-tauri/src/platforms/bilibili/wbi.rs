use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use md5::{Digest, Md5};
use reqwest::Client;
use serde::Deserialize;
use tokio::sync::RwLock;

use crate::error::{AppError, AppResult};
use crate::net::classify_reqwest_error;

/// Standard 64-byte WBI mixin permutation table (per SocialSisterYi/bilibili-API-collect).
pub const MIXIN_KEY_ENC_TAB: [usize; 64] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19, 29,
    28, 14, 39, 12, 38, 41, 13, 37, 48, 7, 16, 24, 55, 40, 61, 26, 17, 0, 1, 60, 51, 30, 4, 22,
    25, 54, 21, 56, 59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52,
];

const WBI_FILTER_CHARS: [char; 5] = ['!', '\'', '(', ')', '*'];
const WBI_CACHE_TTL: Duration = Duration::from_secs(6 * 3600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WbiKeys {
    pub img_key: String,
    pub sub_key: String,
    pub mixin_key: String,
}

#[derive(Debug)]
struct CachedWbi {
    keys: WbiKeys,
    fetched_at: Instant,
}

#[derive(Debug, Default)]
pub struct WbiKeyCache {
    inner: RwLock<Option<CachedWbi>>,
}

impl WbiKeyCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get_valid(&self) -> Option<WbiKeys> {
        let guard = self.inner.read().await;
        guard
            .as_ref()
            .filter(|entry| entry.fetched_at.elapsed() < WBI_CACHE_TTL)
            .map(|entry| entry.keys.clone())
    }

    pub async fn set(&self, keys: WbiKeys) {
        let mut guard = self.inner.write().await;
        *guard = Some(CachedWbi {
            keys,
            fetched_at: Instant::now(),
        });
    }

    pub async fn invalidate(&self) {
        let mut guard = self.inner.write().await;
        *guard = None;
    }
}

/// Extracts the filename stem (without extension) from a Bilibili WBI `img_url` or `sub_url`.
pub fn extract_wbi_key(url: &str) -> AppResult<String> {
    let without_query = url.split('?').next().unwrap_or(url);
    let filename = without_query
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .trim();
    let stem = filename
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(filename);

    if stem.is_empty() {
        return Err(AppError::ParseError {
            detail: format!("无法从 WBI 图片链接中提取密钥: {url}"),
        });
    }

    Ok(stem.to_string())
}

/// Derives the 32-character WBI `mixin_key` from `img_key` and `sub_key`.
pub fn derive_mixin_key(img_key: &str, sub_key: &str) -> AppResult<String> {
    let combined = format!("{img_key}{sub_key}");
    let bytes = combined.as_bytes();
    if bytes.len() < 64 {
        return Err(AppError::ParseError {
            detail: format!(
                "WBI 密钥拼接长度不足 64 字节（当前 {} 字节）",
                bytes.len()
            ),
        });
    }

    let mut out = String::with_capacity(32);
    for &idx in MIXIN_KEY_ENC_TAB.iter().take(32) {
        out.push(bytes[idx] as char);
    }
    Ok(out)
}

/// Strips `!'()*` per Bilibili WBI rules.
pub fn filter_wbi_value(value: &str) -> String {
    value
        .chars()
        .filter(|c| !WBI_FILTER_CHARS.contains(c))
        .collect()
}

/// RFC 3986 percent-encoding matching JS `encodeURIComponent` (`%20` for space, uppercase hex).
pub fn encode_wbi_component(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            other => {
                encoded.push('%');
                encoded.push(hex_upper(other >> 4));
                encoded.push(hex_upper(other & 0x0F));
            }
        }
    }
    encoded
}

fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedWbiQuery {
    /// Complete URL-encoded query string ready to append after `?` (includes `wts` and `w_rid`).
    pub query_string: String,
    pub wts: i64,
    pub w_rid: String,
}

/// Sorts parameters by ASCII key order, filters `!'()*`, adds `wts`, and computes MD5 `w_rid`.
pub fn sign_wbi_query(params: &[(&str, &str)], mixin_key: &str, wts: i64) -> SignedWbiQuery {
    let mut sorted: BTreeMap<String, String> = BTreeMap::new();
    for &(k, v) in params {
        sorted.insert(k.to_string(), filter_wbi_value(v));
    }
    sorted.insert("wts".to_string(), wts.to_string());

    let canonical_query = sorted
        .iter()
        .map(|(k, v)| format!("{}={}", encode_wbi_component(k), encode_wbi_component(v)))
        .collect::<Vec<_>>()
        .join("&");

    let mut hasher = Md5::new();
    hasher.update(canonical_query.as_bytes());
    hasher.update(mixin_key.as_bytes());
    let digest = hasher.finalize();
    let w_rid = format!("{digest:x}");

    let query_string = format!("{canonical_query}&w_rid={w_rid}");

    SignedWbiQuery {
        query_string,
        wts,
        w_rid,
    }
}

#[derive(Debug, Deserialize)]
struct NavResponse {
    data: Option<NavData>,
}

#[derive(Debug, Deserialize)]
struct NavData {
    wbi_img: Option<NavWbiImg>,
}

#[derive(Debug, Deserialize)]
struct NavWbiImg {
    img_url: String,
    sub_url: String,
}

/// Fetches fresh WBI keys from `/x/web-interface/nav`.
/// Note: Bilibili returns valid `data.wbi_img` even when `code == -101` (unauthenticated).
pub async fn fetch_wbi_keys(
    client: &Client,
    api_base: &str,
    cookie_header: Option<&str>,
) -> AppResult<WbiKeys> {
    let url = format!("{}/x/web-interface/nav", api_base.trim_end_matches('/'));
    let mut req = client
        .get(&url)
        .header("Referer", "https://www.bilibili.com/")
        .header("Origin", "https://www.bilibili.com")
        .header("Accept", "application/json, text/plain, */*");

    if let Some(cookie) = cookie_header.filter(|c| !c.trim().is_empty()) {
        req = req.header("Cookie", cookie);
    }

    let resp = req.send().await.map_err(classify_reqwest_error)?;
    let status = resp.status();
    if status.as_u16() == 412 {
        return Err(AppError::BilibiliRiskControl {
            api_code: Some(412),
            detail: "获取 WBI 签名密钥时触发 HTTP 412 风控".to_string(),
        });
    }
    if !status.is_success() {
        return Err(AppError::NetworkProxy {
            detail: format!("获取 WBI 密钥返回 HTTP {}", status.as_u16()),
        });
    }

    let parsed: NavResponse = resp.json().await.map_err(|e| AppError::ParseError {
        detail: format!("解析 /x/web-interface/nav 失败: {e}"),
    })?;

    let wbi_img = parsed
        .data
        .and_then(|d| d.wbi_img)
        .ok_or_else(|| AppError::ParseError {
            detail: "nav 接口未返回 wbi_img 字段".to_string(),
        })?;

    let img_key = extract_wbi_key(&wbi_img.img_url)?;
    let sub_key = extract_wbi_key(&wbi_img.sub_url)?;
    let mixin_key = derive_mixin_key(&img_key, &sub_key)?;

    Ok(WbiKeys {
        img_key,
        sub_key,
        mixin_key,
    })
}

#[derive(Debug, Deserialize)]
struct SpiResponse {
    code: i64,
    data: Option<SpiData>,
}

#[derive(Debug, Deserialize)]
struct SpiData {
    b_3: Option<String>,
    b_4: Option<String>,
}

/// Optional helper to fetch anonymous `buvid3` / `buvid4` device tokens from `/x/frontend/finger/spi`.
pub async fn fetch_buvid_spi(client: &Client, api_base: &str) -> AppResult<(String, String)> {
    let url = format!("{}/x/frontend/finger/spi", api_base.trim_end_matches('/'));
    let resp = client
        .get(&url)
        .header("Referer", "https://www.bilibili.com/")
        .send()
        .await
        .map_err(classify_reqwest_error)?;

    if !resp.status().is_success() {
        return Err(AppError::NetworkProxy {
            detail: format!("获取 buvid 失败: HTTP {}", resp.status().as_u16()),
        });
    }

    let parsed: SpiResponse = resp.json().await.map_err(|e| AppError::ParseError {
        detail: format!("解析 finger/spi 失败: {e}"),
    })?;

    if parsed.code != 0 {
        return Err(AppError::ParseError {
            detail: format!("finger/spi 返回异常码 {}", parsed.code),
        });
    }

    let data = parsed.data.ok_or_else(|| AppError::ParseError {
        detail: "finger/spi 缺少 data".to_string(),
    })?;

    Ok((data.b_3.unwrap_or_default(), data.b_4.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_known_mixin_key_vector_from_bilibili_api_collect() {
        // Canonical test vector from SocialSisterYi/bilibili-API-collect wbi.md
        let img_url =
            "https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png";
        let sub_url =
            "https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png";

        let img_key = extract_wbi_key(img_url).unwrap();
        let sub_key = extract_wbi_key(sub_url).unwrap();
        assert_eq!(img_key, "7cd084941338484aae1ad9425b84077c");
        assert_eq!(sub_key, "4932caff0ff746eab6f01bf08b70ac45");

        let mixin_key = derive_mixin_key(&img_key, &sub_key).unwrap();
        assert_eq!(mixin_key, "ea1db124af3c7062474693fa704f4ff8");
    }

    #[test]
    fn signs_wbi_params_with_filtering_sorting_and_percent20() {
        let mixin_key = "ea1db124af3c7062474693fa704f4ff8";
        let signed = sign_wbi_query(
            &[
                ("foo", "114"),
                ("bar", "514"),
                ("zab", "1919810!()*' a"),
            ],
            mixin_key,
            1702204169,
        );

        // Keys must be sorted: bar, foo, wts, zab; filtered `!'()*`; space encoded as `%20`.
        let expected_canonical = "bar=514&foo=114&wts=1702204169&zab=1919810%20a";
        let mut expected_hasher = Md5::new();
        expected_hasher.update(format!("{expected_canonical}{mixin_key}").as_bytes());
        let expected_rid = format!("{:x}", expected_hasher.finalize());

        assert_eq!(signed.w_rid, expected_rid);
        assert_eq!(
            signed.query_string,
            format!("{expected_canonical}&w_rid={expected_rid}")
        );
    }
}
