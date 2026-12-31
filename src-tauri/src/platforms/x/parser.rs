use std::collections::HashSet;

use chrono::DateTime;
use serde_json::Value;
use url::Url;

use crate::error::{AppError, AppResult};
use crate::models::{ArtistProfile, ArtworkItem, Platform, XThumbSize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XRawPage {
    pub items: Vec<ArtworkItem>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
    pub total_tweet_count: usize,
}

/// Normalizes an X (`pbs.twimg.com`) image URL into `(thumb_url, original_url)`.
///
/// Handles both extension form (`https://pbs.twimg.com/media/Abc123.jpg`) and query form
/// (`https://pbs.twimg.com/media/Abc123?format=png&name=large`), producing:
/// - `thumb_url`: `?format=webp&name=small` or `name=medium` (lightweight WebP preview)
/// - `original_url`: `?format=<ext>&name=orig` (lossless original format)
pub fn split_x_media_urls(raw_url: &str, thumb_size: XThumbSize) -> (String, String) {
    let trimmed = raw_url.trim();
    let normalized = if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("https://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        trimmed.to_string()
    };

    if let Ok(mut parsed) = Url::parse(&normalized) {
        let existing_format = parsed
            .query_pairs()
            .find(|(k, _)| k == "format")
            .map(|(_, v)| v.into_owned());

        let (base_path, path_ext) = split_media_extension(parsed.path());
        let format = normalize_format(
            existing_format
                .as_deref()
                .or(path_ext.as_deref())
                .unwrap_or("jpg"),
        );

        parsed.set_path(&base_path);
        parsed.set_fragment(None);

        let mut thumb_url = parsed.clone();
        thumb_url
            .query_pairs_mut()
            .clear()
            .append_pair("format", "webp")
            .append_pair("name", thumb_size.as_query_value());

        let mut orig_url = parsed;
        orig_url
            .query_pairs_mut()
            .clear()
            .append_pair("format", &format)
            .append_pair("name", "orig");

        return (thumb_url.to_string(), orig_url.to_string());
    }

    (normalized.clone(), normalized)
}

fn split_media_extension(path: &str) -> (String, Option<String>) {
    if let Some((prefix, ext)) = path.rsplit_once('.') {
        let lower = ext.to_ascii_lowercase();
        if matches!(lower.as_str(), "jpg" | "jpeg" | "png" | "webp") {
            return (prefix.to_string(), Some(lower));
        }
    }
    (path.to_string(), None)
}

fn normalize_format(ext: &str) -> String {
    match ext.to_ascii_lowercase().as_str() {
        "jpeg" => "jpg".to_string(),
        "png" => "png".to_string(),
        "webp" => "webp".to_string(),
        _ => "jpg".to_string(),
    }
}

/// Parses X GraphQL `UserByScreenName` response into an `ArtistProfile`.
pub fn parse_user_by_screen_name(body: &str, query_screen_name: &str) -> AppResult<ArtistProfile> {
    let root: Value = serde_json::from_str(body).map_err(|e| AppError::ParseError {
        detail: format!("X UserByScreenName 响应不是有效 JSON: {e}"),
    })?;

    check_graphql_errors(&root)?;

    let result = root
        .pointer("/data/user/result")
        .ok_or_else(|| AppError::ArtistNotFound {
            platform: Platform::X,
            query: query_screen_name.to_string(),
        })?;

    if result.get("__typename").and_then(Value::as_str) == Some("UserUnavailable") {
        return Err(AppError::ArtistNotFound {
            platform: Platform::X,
            query: query_screen_name.to_string(),
        });
    }

    let rest_id = result
        .get("rest_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::ArtistNotFound {
            platform: Platform::X,
            query: query_screen_name.to_string(),
        })?
        .to_string();

    let core = result.get("core");
    let legacy = result.get("legacy");

    let handle = core
        .and_then(|c| c.get("screen_name"))
        .or_else(|| legacy.and_then(|l| l.get("screen_name")))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| Some(query_screen_name.to_string()));

    let display_name = core
        .and_then(|c| c.get("name"))
        .or_else(|| legacy.and_then(|l| l.get("name")))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| handle.clone())
        .unwrap_or_else(|| rest_id.clone());

    let avatar_url = result
        .pointer("/avatar/image_url")
        .or_else(|| legacy.and_then(|l| l.get("profile_image_url_https")))
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(ArtistProfile {
        platform: Platform::X,
        platform_id: rest_id,
        handle,
        display_name,
        avatar_url,
        alias: None,
        group_name: None,
    })
}

/// Parses a single X GraphQL `UserMedia` response page.
///
/// Supports both `timeline` and `timeline_v2`, unpacks `profile-grid-*` modules as well as
/// `TimelineAddToModule` / `TimelineReplaceEntry` cursor updates, and strictly extracts only
/// static `photo` media (skipping videos and animated GIFs).
pub fn parse_user_media_page(
    body: &str,
    artist_id: &str,
    thumb_size: XThumbSize,
) -> AppResult<XRawPage> {
    let root: Value = serde_json::from_str(body).map_err(|e| AppError::ParseError {
        detail: format!("X UserMedia 响应不是有效 JSON: {e}"),
    })?;

    let instructions = root
        .pointer("/data/user/result/timeline/timeline/instructions")
        .or_else(|| root.pointer("/data/user/result/timeline_v2/timeline/instructions"))
        .and_then(Value::as_array);

    let Some(instructions) = instructions else {
        check_graphql_errors(&root)?;
        let typename = root
            .pointer("/data/user/result/__typename")
            .and_then(Value::as_str);
        if typename == Some("UserUnavailable") {
            return Err(AppError::ArtistNotFound {
                platform: Platform::X,
                query: artist_id.to_string(),
            });
        }
        // Empty/protected accounts can return a valid `User` object with an empty timeline object.
        if typename == Some("User") {
            return Ok(XRawPage {
                items: Vec::new(),
                next_cursor: None,
                has_more: false,
                total_tweet_count: 0,
            });
        }
        return Err(AppError::XConfigOutdated {
            detail: "UserMedia 响应中未找到 timeline instructions，可能是 GraphQL 结构或 queryId 已变更".to_string(),
        });
    };

    let mut raw_entries: Vec<&Value> = Vec::new();
    let mut bottom_cursor: Option<String> = None;

    for instr in instructions {
        match instr.get("type").and_then(Value::as_str).unwrap_or("") {
            "TimelineAddEntries" => {
                if let Some(entries) = instr.get("entries").and_then(Value::as_array) {
                    raw_entries.extend(entries.iter());
                }
            }
            "TimelineAddToModule" => {
                if let Some(module_items) = instr.get("moduleItems").and_then(Value::as_array) {
                    raw_entries.extend(module_items.iter());
                }
            }
            "TimelineReplaceEntry" => {
                if let Some(entry) = instr.get("entry") {
                    if let Some(cursor) = extract_bottom_cursor(entry) {
                        bottom_cursor = Some(cursor);
                    }
                }
            }
            _ => {}
        }
    }

    let mut artworks = Vec::new();
    let mut seen_media_ids: HashSet<String> = HashSet::new();
    let mut total_tweet_count = 0usize;

    for entry in raw_entries {
        if let Some(cursor) = extract_bottom_cursor(entry) {
            bottom_cursor = Some(cursor);
            continue;
        }

        // Case 1: Grid module (`profile-grid-*` -> `entry.content.items[]`).
        if let Some(module_items) = entry.pointer("/content/items").and_then(Value::as_array) {
            for sub in module_items {
                if let Some(tweet) = extract_tweet_result(sub) {
                    total_tweet_count += 1;
                    collect_photo_media(
                        tweet,
                        artist_id,
                        thumb_size,
                        &mut seen_media_ids,
                        &mut artworks,
                    );
                }
            }
            continue;
        }

        // Case 2: Direct timeline item or module item from `TimelineAddToModule`.
        if let Some(tweet) = extract_tweet_result(entry) {
            total_tweet_count += 1;
            collect_photo_media(
                tweet,
                artist_id,
                thumb_size,
                &mut seen_media_ids,
                &mut artworks,
            );
        }
    }

    let has_more = bottom_cursor.is_some() && total_tweet_count > 0;

    Ok(XRawPage {
        items: artworks,
        next_cursor: bottom_cursor,
        has_more,
        total_tweet_count,
    })
}

fn check_graphql_errors(root: &Value) -> AppResult<()> {
    let Some(errors) = root.get("errors").and_then(Value::as_array) else {
        return Ok(());
    };
    if errors.is_empty() {
        return Ok(());
    }

    let messages: Vec<String> = errors
        .iter()
        .filter_map(|e| e.get("message").and_then(Value::as_str).map(str::to_string))
        .collect();
    let joined = messages.join("; ");

    let has_auth_error = errors.iter().any(|e| {
        matches!(e.get("code").and_then(Value::as_i64), Some(32 | 64 | 89 | 239))
            || e.get("name").and_then(Value::as_str) == Some("AuthorizationError")
            || joined.to_ascii_lowercase().contains("authenticate")
    });
    if has_auth_error {
        return Err(AppError::CookieExpired {
            platform: Platform::X,
            detail: joined,
        });
    }

    let has_rate_limit = errors
        .iter()
        .any(|e| e.get("code").and_then(Value::as_i64) == Some(88));
    if has_rate_limit {
        return Err(AppError::XRateLimited {
            reset_at: None,
            detail: joined,
        });
    }

    Err(AppError::XConfigOutdated {
        detail: if joined.is_empty() {
            "X GraphQL 返回错误".to_string()
        } else {
            joined
        },
    })
}

fn extract_bottom_cursor(entry: &Value) -> Option<String> {
    let entry_id = entry.get("entryId").and_then(Value::as_str).unwrap_or("");
    let content = entry.get("content")?;
    let cursor_type = content
        .get("cursorType")
        .and_then(Value::as_str)
        .unwrap_or("");

    if cursor_type.eq_ignore_ascii_case("Bottom") || entry_id.starts_with("cursor-bottom-") {
        return content
            .get("value")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }

    None
}

fn extract_tweet_result(node: &Value) -> Option<&Value> {
    let raw = node
        .pointer("/content/itemContent/tweet_results/result")
        .or_else(|| node.pointer("/item/itemContent/tweet_results/result"))?;

    if raw.get("__typename").and_then(Value::as_str) == Some("TweetWithVisibilityResults") {
        raw.get("tweet")
    } else if raw.get("__typename").and_then(Value::as_str) == Some("TweetTombstone") {
        None
    } else {
        Some(raw)
    }
}

fn collect_photo_media(
    tweet: &Value,
    artist_id: &str,
    thumb_size: XThumbSize,
    seen_media_ids: &mut HashSet<String>,
    out: &mut Vec<ArtworkItem>,
) {
    let Some(legacy) = tweet.get("legacy") else {
        return;
    };

    let tweet_id = tweet
        .get("rest_id")
        .and_then(Value::as_str)
        .or_else(|| legacy.get("id_str").and_then(Value::as_str))
        .unwrap_or("");
    if tweet_id.is_empty() {
        return;
    }

    let user_result = tweet.pointer("/core/user_results/result");
    let screen_name = user_result
        .and_then(|u| u.pointer("/core/screen_name").or_else(|| u.pointer("/legacy/screen_name")))
        .and_then(Value::as_str);
    let artist_name = user_result
        .and_then(|u| u.pointer("/core/name").or_else(|| u.pointer("/legacy/name")))
        .and_then(Value::as_str)
        .map(str::to_string);

    let caption = tweet
        .pointer("/note_tweet/note_tweet_results/result/text")
        .or_else(|| legacy.get("full_text"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let published_at = legacy
        .get("created_at")
        .and_then(Value::as_str)
        .and_then(parse_x_timestamp);

    let media_list = legacy
        .pointer("/extended_entities/media")
        .or_else(|| legacy.pointer("/entities/media"))
        .and_then(Value::as_array);

    let Some(media_list) = media_list else {
        return;
    };

    // Only keep static photos (`type == "photo"`), skipping videos and animated GIFs.
    let photos: Vec<&Value> = media_list
        .iter()
        .filter(|m| m.get("type").and_then(Value::as_str) == Some("photo"))
        .collect();

    if photos.is_empty() {
        return;
    }

    let page_total = photos.len();
    let source_url = match screen_name {
        Some(handle) if !handle.is_empty() => format!("https://x.com/{handle}/status/{tweet_id}"),
        _ => format!("https://x.com/i/web/status/{tweet_id}"),
    };

    for (idx, photo) in photos.into_iter().enumerate() {
        let Some(raw_url) = photo
            .get("media_url_https")
            .or_else(|| photo.get("media_url"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            continue;
        };

        let media_id = photo
            .get("media_key")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                photo
                    .get("id_str")
                    .and_then(Value::as_str)
                    .map(|id| format!("{tweet_id}_{id}"))
            })
            .unwrap_or_else(|| format!("{tweet_id}_{idx}"));

        if !seen_media_ids.insert(media_id.clone()) {
            continue;
        }

        let width = photo
            .pointer("/original_info/width")
            .or_else(|| photo.pointer("/sizes/large/w"))
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n > 0);

        let height = photo
            .pointer("/original_info/height")
            .or_else(|| photo.pointer("/sizes/large/h"))
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n > 0);

        let (thumb_url, original_url) = split_x_media_urls(raw_url, thumb_size);

        out.push(ArtworkItem {
            media_id,
            post_id: tweet_id.to_string(),
            platform: Platform::X,
            artist_id: artist_id.to_string(),
            artist_name: artist_name.clone(),
            thumb_url,
            original_url,
            width,
            height,
            caption: caption.clone(),
            published_at,
            source_url: source_url.clone(),
            page_index: idx,
            page_total,
            requires_referer: false,
        });
    }
}

fn parse_x_timestamp(raw: &str) -> Option<i64> {
    DateTime::parse_from_str(raw, "%a %b %d %H:%M:%S %z %Y")
        .ok()
        .map(|dt| dt.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_x_media_urls_to_small_medium_and_orig() {
        let (small, orig) = split_x_media_urls(
            "https://pbs.twimg.com/media/SampleKey001.jpg",
            XThumbSize::Small,
        );
        assert_eq!(
            small,
            "https://pbs.twimg.com/media/SampleKey001?format=webp&name=small"
        );
        assert_eq!(
            orig,
            "https://pbs.twimg.com/media/SampleKey001?format=jpg&name=orig"
        );

        let (medium, orig_png) = split_x_media_urls(
            "https://pbs.twimg.com/media/SampleKey002?format=png&name=large",
            XThumbSize::Medium,
        );
        assert_eq!(
            medium,
            "https://pbs.twimg.com/media/SampleKey002?format=webp&name=medium"
        );
        assert_eq!(
            orig_png,
            "https://pbs.twimg.com/media/SampleKey002?format=png&name=orig"
        );
    }

    #[test]
    fn parses_profile_grid_photos_skips_video_and_extracts_bottom_cursor() {
        let fixture = r#"{
          "data": {
            "user": {
              "result": {
                "timeline": {
                  "timeline": {
                    "instructions": [
                      {
                        "type": "TimelineAddEntries",
                        "entries": [
                          {
                            "entryId": "profile-grid-0",
                            "content": {
                              "entryType": "TimelineTimelineModule",
                              "items": [
                                {
                                  "entryId": "profile-grid-0-tweet-2001",
                                  "item": {
                                    "itemContent": {
                                      "tweet_results": {
                                        "result": {
                                          "__typename": "Tweet",
                                          "rest_id": "2001",
                                          "core": {
                                            "user_results": {
                                              "result": {
                                                "core": { "name": "Demo Illustrator", "screen_name": "demo_art" }
                                              }
                                            }
                                          },
                                          "legacy": {
                                            "id_str": "2001",
                                            "full_text": "Summer sketch https://t.co/demo",
                                            "created_at": "Thu Dec 31 10:00:00 +0000 2026",
                                            "extended_entities": {
                                              "media": [
                                                {
                                                  "media_key": "3_9001",
                                                  "type": "photo",
                                                  "media_url_https": "https://pbs.twimg.com/media/DemoImgA.png",
                                                  "original_info": { "width": 2480, "height": 3508 }
                                                },
                                                {
                                                  "media_key": "3_9002",
                                                  "type": "photo",
                                                  "media_url_https": "https://pbs.twimg.com/media/DemoImgB.jpg",
                                                  "original_info": { "width": 1920, "height": 1080 }
                                                }
                                              ]
                                            }
                                          }
                                        }
                                      }
                                    }
                                  }
                                },
                                {
                                  "entryId": "profile-grid-0-tweet-2002",
                                  "item": {
                                    "itemContent": {
                                      "tweet_results": {
                                        "result": {
                                          "__typename": "TweetWithVisibilityResults",
                                          "tweet": {
                                            "rest_id": "2002",
                                            "legacy": {
                                              "id_str": "2002",
                                              "full_text": "Timelapse clip",
                                              "extended_entities": {
                                                "media": [
                                                  {
                                                    "media_key": "7_9003",
                                                    "type": "video",
                                                    "media_url_https": "https://pbs.twimg.com/ext_tw_video_thumb/9003/pu/img/thumb.jpg"
                                                  },
                                                  {
                                                    "media_key": "16_9004",
                                                    "type": "animated_gif",
                                                    "media_url_https": "https://pbs.twimg.com/tweet_video_thumb/9004.jpg"
                                                  }
                                                ]
                                              }
                                            }
                                          }
                                        }
                                      }
                                    }
                                  }
                                }
                              ]
                            }
                          },
                          {
                            "entryId": "cursor-bottom-1",
                            "content": {
                              "cursorType": "Bottom",
                              "value": "DAABCgABGcursorNextPage001"
                            }
                          }
                        ]
                      }
                    ]
                  }
                }
              }
            }
          }
        }"#;

        let page = parse_user_media_page(fixture, "55555", XThumbSize::Medium).unwrap();
        assert!(page.has_more);
        assert_eq!(page.total_tweet_count, 2);
        assert_eq!(
            page.next_cursor.as_deref(),
            Some("DAABCgABGcursorNextPage001")
        );
        // Video and animated_gif are skipped; only the 2 photos remain.
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].media_id, "3_9001");
        assert_eq!(
            page.items[0].thumb_url,
            "https://pbs.twimg.com/media/DemoImgA?format=webp&name=medium"
        );
        assert_eq!(
            page.items[0].original_url,
            "https://pbs.twimg.com/media/DemoImgA?format=png&name=orig"
        );
        assert_eq!(page.items[0].width, Some(2480));
        assert_eq!(page.items[0].height, Some(3508));
        assert_eq!(page.items[0].source_url, "https://x.com/demo_art/status/2001");
        assert!(!page.items[0].requires_referer);
        assert_eq!(page.items[0].published_at, Some(1798711200));
    }

    #[test]
    fn handles_timeline_add_to_module_and_replace_entry_cursor() {
        let fixture = r#"{
          "data": {
            "user": {
              "result": {
                "timeline": {
                  "timeline": {
                    "instructions": [
                      {
                        "type": "TimelineAddToModule",
                        "moduleItems": [
                          {
                            "entryId": "profile-grid-0-tweet-3001",
                            "item": {
                              "itemContent": {
                                "tweet_results": {
                                  "result": {
                                    "rest_id": "3001",
                                    "legacy": {
                                      "id_str": "3001",
                                      "full_text": "Page 2 art",
                                      "extended_entities": {
                                        "media": [
                                          {
                                            "media_key": "3_3001",
                                            "type": "photo",
                                            "media_url_https": "https://pbs.twimg.com/media/Page2Art.jpg"
                                          }
                                        ]
                                      }
                                    }
                                  }
                                }
                              }
                            }
                          }
                        ]
                      },
                      {
                        "type": "TimelineReplaceEntry",
                        "entry": {
                          "entryId": "cursor-bottom-2",
                          "content": {
                            "cursorType": "Bottom",
                            "value": "CURSOR_PAGE_3"
                          }
                        }
                      }
                    ]
                  }
                }
              }
            }
          }
        }"#;

        let page = parse_user_media_page(fixture, "55555", XThumbSize::Small).unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.next_cursor.as_deref(), Some("CURSOR_PAGE_3"));
        assert!(page.has_more);
        assert_eq!(
            page.items[0].thumb_url,
            "https://pbs.twimg.com/media/Page2Art?format=webp&name=small"
        );
    }

    #[test]
    fn parses_user_by_screen_name_modern_core_and_legacy() {
        let fixture = r#"{
          "data": {
            "user": {
              "result": {
                "__typename": "User",
                "rest_id": "777888999",
                "core": {
                  "name": "Canvas Master",
                  "screen_name": "canvas_master"
                },
                "avatar": {
                  "image_url": "https://pbs.twimg.com/profile_images/1/avatar_normal.jpg"
                }
              }
            }
          }
        }"#;

        let profile = parse_user_by_screen_name(fixture, "canvas_master").unwrap();
        assert_eq!(profile.platform, Platform::X);
        assert_eq!(profile.platform_id, "777888999");
        assert_eq!(profile.handle.as_deref(), Some("canvas_master"));
        assert_eq!(profile.display_name, "Canvas Master");
    }
}
