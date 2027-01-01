use serde_json::Value;
use url::Url;

use crate::error::{AppError, AppResult};
use crate::models::{ArtworkItem, Platform};

/// Default Bilibili preview suffix: 640px wide WebP preserving original aspect ratio.
pub const BILIBILI_THUMB_SUFFIX: &str = "@640w.webp";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BilibiliRawPage {
    pub items: Vec<ArtworkItem>,
    pub next_offset: Option<String>,
    pub has_more: bool,
    pub total_dynamic_count: usize,
}

/// Normalizes a Bilibili image URL into `(thumb_url, original_url)`.
///
/// - Converts protocol-relative `//...` and `http://...` to `https://...`
/// - Strips any `@...` Bilibili CDN processing suffix to guarantee lossless `original_url`
/// - Appends `@640w.webp` to produce a lightweight masonry preview URL
pub fn split_bilibili_image_urls(raw_url: &str) -> (String, String) {
    let trimmed = raw_url.trim();
    let normalized = if let Some(rest) = trimmed.strip_prefix("//") {
        format!("https://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        trimmed.to_string()
    };

    // Strip any `@...` suffix in the URL path while preserving base path cleanly.
    let original_url = if let Ok(mut parsed) = Url::parse(&normalized) {
        let clean_path = parsed
            .path()
            .split_once('@')
            .map(|(base, _)| base.to_string())
            .unwrap_or_else(|| parsed.path().to_string());
        parsed.set_path(&clean_path);
        parsed.set_query(None);
        parsed.set_fragment(None);
        parsed.to_string()
    } else {
        normalized
            .split_once('@')
            .map(|(base, _)| base.to_string())
            .unwrap_or(normalized)
    };

    let thumb_url = format!("{original_url}{BILIBILI_THUMB_SUFFIX}");
    (thumb_url, original_url)
}

/// Parses a single response from `https://api.bilibili.com/x/polymer/web-dynamic/v1/feed/space`.
///
/// Only retains `DYNAMIC_TYPE_DRAW` posts (supporting both legacy `MAJOR_TYPE_DRAW` and
/// modern `MAJOR_TYPE_OPUS` layouts inside draw dynamics) and silently discards reposts,
/// plain text, videos, live cards, and other non-image dynamics.
pub fn parse_space_feed_page(body: &str, host_mid: &str) -> AppResult<BilibiliRawPage> {
    let root: Value = serde_json::from_str(body).map_err(|e| AppError::ParseError {
        detail: format!("B 站动态响应不是有效 JSON: {e}"),
    })?;

    let api_code = root.get("code").and_then(Value::as_i64).unwrap_or(-1);
    let api_message = root
        .get("message")
        .or_else(|| root.get("msg"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    match api_code {
        0 => {}
        -352 | -412 | -401 | -403 => {
            return Err(AppError::BilibiliRiskControl {
                api_code: Some(api_code),
                detail: if api_message.is_empty() {
                    "风控校验未通过".to_string()
                } else {
                    api_message
                },
            });
        }
        -101 => {
            return Err(AppError::CookieExpired {
                platform: Platform::Bilibili,
                detail: if api_message.is_empty() {
                    "账号未登录或 SESSDATA 已过期".to_string()
                } else {
                    api_message
                },
            });
        }
        other => {
            if api_message.contains("风控") || api_message.contains("校验") {
                return Err(AppError::BilibiliRiskControl {
                    api_code: Some(other),
                    detail: api_message,
                });
            }
            return Err(AppError::ParseError {
                detail: format!("B 站接口返回异常 (code={other}): {api_message}"),
            });
        }
    }

    let data = root.get("data").ok_or_else(|| AppError::ParseError {
        detail: "B 站动态响应缺少 data 字段".to_string(),
    })?;

    let has_more = data
        .get("has_more")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let next_offset = data
        .get("offset")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let raw_items = data
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut artworks = Vec::new();

    for item in raw_items {
        let dyn_type = item.get("type").and_then(Value::as_str).unwrap_or("");
        if dyn_type != "DYNAMIC_TYPE_DRAW" {
            continue;
        }

        let post_id = item
            .get("id_str")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| item.get("id_str").and_then(Value::as_i64).map(|n| n.to_string()));

        let Some(post_id) = post_id else {
            continue;
        };

        let modules = match item.get("modules") {
            Some(m) => m,
            None => continue,
        };

        let author = modules.get("module_author");
        let artist_name = author
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let published_at = author
            .and_then(|a| a.get("pub_ts"))
            .and_then(Value::as_i64)
            .filter(|&ts| ts > 0);

        let module_dynamic = match modules.get("module_dynamic") {
            Some(md) => md,
            None => continue,
        };

        let major = match module_dynamic.get("major") {
            Some(m) => m,
            None => continue,
        };

        let desc_text = module_dynamic
            .get("desc")
            .and_then(|d| d.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("");

        let (raw_pics, opus_caption) = extract_draw_pics(major);
        if raw_pics.is_empty() {
            continue;
        }

        let caption = if !opus_caption.is_empty() {
            opus_caption
        } else {
            desc_text.trim().to_string()
        };

        let page_total = raw_pics.len();
        let source_url = format!("https://t.bilibili.com/{post_id}");

        for (idx, pic) in raw_pics.into_iter().enumerate() {
            let (thumb_url, original_url) = split_bilibili_image_urls(&pic.url);
            artworks.push(ArtworkItem {
                media_id: format!("{post_id}_{idx}"),
                post_id: post_id.clone(),
                platform: Platform::Bilibili,
                artist_id: host_mid.to_string(),
                artist_name: artist_name.clone(),
                thumb_url,
                original_url,
                width: pic.width,
                height: pic.height,
                caption: caption.clone(),
                published_at,
                source_url: source_url.clone(),
                page_index: idx,
                page_total,
                requires_referer: true,
            });
        }
    }

    Ok(BilibiliRawPage {
        items: artworks,
        next_offset,
        has_more,
        total_dynamic_count: raw_items.len(),
    })
}

struct ExtractedPic {
    url: String,
    width: Option<u32>,
    height: Option<u32>,
}

/// Supports both `MAJOR_TYPE_DRAW` (`major.draw.items`) and `MAJOR_TYPE_OPUS` (`major.opus.pics`).
fn extract_draw_pics(major: &Value) -> (Vec<ExtractedPic>, String) {
    let mut pics = Vec::new();
    let mut caption = String::new();

    if let Some(opus) = major.get("opus") {
        let title = opus
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let summary = opus
            .get("summary")
            .and_then(|s| s.get("text"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");

        caption = match (title.is_empty(), summary.is_empty()) {
            (false, false) => format!("{title}\n{summary}"),
            (false, true) => title.to_string(),
            (true, false) => summary.to_string(),
            (true, true) => String::new(),
        };

        if let Some(arr) = opus.get("pics").and_then(Value::as_array) {
            for pic in arr {
                if let Some(url) = pic
                    .get("url")
                    .or_else(|| pic.get("src"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    pics.push(ExtractedPic {
                        url: url.to_string(),
                        width: parse_u32(pic.get("width")),
                        height: parse_u32(pic.get("height")),
                    });
                }
            }
        }
    }

    if pics.is_empty() {
        if let Some(arr) = major
            .get("draw")
            .and_then(|d| d.get("items"))
            .and_then(Value::as_array)
        {
            for pic in arr {
                if let Some(url) = pic
                    .get("src")
                    .or_else(|| pic.get("url"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    pics.push(ExtractedPic {
                        url: url.to_string(),
                        width: parse_u32(pic.get("width")),
                        height: parse_u32(pic.get("height")),
                    });
                }
            }
        }
    }

    (pics, caption)
}

fn parse_u32(v: Option<&Value>) -> Option<u32> {
    v.and_then(|val| {
        val.as_u64()
            .or_else(|| val.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
    })
    .and_then(|n| u32::try_from(n).ok())
    .filter(|&n| n > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_thumbnail_and_lossless_original_urls() {
        let (thumb, orig) = split_bilibili_image_urls(
            "http://i0.hdslb.com/bfs/new_dyn/sample_image_01.jpg@1036w_1e_1c.webp",
        );
        assert_eq!(orig, "https://i0.hdslb.com/bfs/new_dyn/sample_image_01.jpg");
        assert_eq!(
            thumb,
            "https://i0.hdslb.com/bfs/new_dyn/sample_image_01.jpg@640w.webp"
        );

        let (thumb2, orig2) =
            split_bilibili_image_urls("//i1.hdslb.com/bfs/album/sample_image_02.png");
        assert_eq!(orig2, "https://i1.hdslb.com/bfs/album/sample_image_02.png");
        assert_eq!(
            thumb2,
            "https://i1.hdslb.com/bfs/album/sample_image_02.png@640w.webp"
        );
    }

    #[test]
    fn filters_non_draw_dynamics_and_parses_both_draw_and_opus() {
        let fixture = r#"{
          "code": 0,
          "message": "0",
          "data": {
            "has_more": true,
            "offset": "900000000000000001",
            "items": [
              {
                "id_str": "1001",
                "type": "DYNAMIC_TYPE_FORWARD",
                "modules": {}
              },
              {
                "id_str": "1002",
                "type": "DYNAMIC_TYPE_WORD",
                "modules": {}
              },
              {
                "id_str": "1003",
                "type": "DYNAMIC_TYPE_AV",
                "modules": {}
              },
              {
                "id_str": "1004",
                "type": "DYNAMIC_TYPE_DRAW",
                "modules": {
                  "module_author": { "name": "TestArtist", "pub_ts": 1730000000 },
                  "module_dynamic": {
                    "desc": { "text": "Legacy draw post" },
                    "major": {
                      "type": "MAJOR_TYPE_DRAW",
                      "draw": {
                        "items": [
                          { "src": "http://i0.hdslb.com/bfs/new_dyn/a.jpg@500w.webp", "width": 2000, "height": 3000 },
                          { "src": "https://i0.hdslb.com/bfs/new_dyn/b.png", "width": 1600, "height": 2400 }
                        ]
                      }
                    }
                  }
                }
              },
              {
                "id_str": "1005",
                "type": "DYNAMIC_TYPE_DRAW",
                "modules": {
                  "module_author": { "name": "TestArtist", "pub_ts": 1730000500 },
                  "module_dynamic": {
                    "major": {
                      "type": "MAJOR_TYPE_OPUS",
                      "opus": {
                        "title": "New Sketch",
                        "summary": { "text": "Opus layout artwork" },
                        "pics": [
                          { "url": "https://i0.hdslb.com/bfs/new_dyn/c.jpg@800w.webp", "width": 1920, "height": 1080 }
                        ]
                      }
                    }
                  }
                }
              }
            ]
          }
        }"#;

        let page = parse_space_feed_page(fixture, "123456").unwrap();
        assert!(page.has_more);
        assert_eq!(page.next_offset.as_deref(), Some("900000000000000001"));
        assert_eq!(page.total_dynamic_count, 5);
        assert_eq!(page.items.len(), 3);

        assert_eq!(page.items[0].media_id, "1004_0");
        assert_eq!(
            page.items[0].original_url,
            "https://i0.hdslb.com/bfs/new_dyn/a.jpg"
        );
        assert_eq!(
            page.items[0].thumb_url,
            "https://i0.hdslb.com/bfs/new_dyn/a.jpg@640w.webp"
        );
        assert_eq!(page.items[0].page_index, 0);
        assert_eq!(page.items[0].page_total, 2);
        assert!(page.items[0].requires_referer);

        assert_eq!(page.items[2].media_id, "1005_0");
        assert_eq!(page.items[2].caption, "New Sketch\nOpus layout artwork");
        assert_eq!(
            page.items[2].original_url,
            "https://i0.hdslb.com/bfs/new_dyn/c.jpg"
        );
    }

    #[test]
    fn maps_bilibili_risk_control_and_expired_cookie_codes() {
        let err_352 =
            parse_space_feed_page(r#"{"code":-352,"message":"风控校验失败"}"#, "1").unwrap_err();
        assert!(matches!(err_352, AppError::BilibiliRiskControl { .. }));

        let err_101 =
            parse_space_feed_page(r#"{"code":-101,"message":"账号未登录"}"#, "1").unwrap_err();
        assert!(matches!(
            err_101,
            AppError::CookieExpired {
                platform: Platform::Bilibili,
                ..
            }
        ));
    }
}
