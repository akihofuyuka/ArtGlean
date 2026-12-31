use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{AppError, AppResult};
use crate::models::Platform;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtistProfile {
    pub platform: Platform,
    /// Canonical numeric ID (Bilibili UID or X rest_id).
    pub platform_id: String,
    /// Optional handle (e.g. X screen_name without leading `@`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(default)]
    pub group_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum ArtistIdentifier {
    BilibiliUid(String),
    XScreenName(String),
    XRestId(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedArtistInput {
    pub platform: Platform,
    pub identifier: ArtistIdentifier,
}

/// Parses a user-entered UID, `@handle`, or profile URL into a typed platform identifier.
pub fn parse_artist_input(
    raw: &str,
    platform_hint: Option<Platform>,
) -> AppResult<ParsedArtistInput> {
    let normalized = normalize_artist_input(raw);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput {
            message: "请输入画师 UID、@用户名或主页链接。".to_string(),
        });
    }

    // 1. Try URL parsing first (also supports pasted share text containing a URL or bare host URLs).
    let url_candidate = extract_url_candidate(trimmed);

    if let Some(candidate) = url_candidate {
        let parsed = Url::parse(&candidate).map_err(|_| AppError::InvalidInput {
            message: format!("无法解析画师主页链接：{trimmed}"),
        })?;

        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        let segments: Vec<&str> = parsed
            .path_segments()
            .map(|iter| iter.filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();

        if host.ends_with("bilibili.com") {
            let uid = if host.starts_with("space.") {
                segments.first().copied()
            } else if segments.first().copied() == Some("space") {
                segments.get(1).copied()
            } else {
                None
            };

            if let Some(uid) = uid.filter(|s| is_valid_numeric_id(s)) {
                return Ok(ParsedArtistInput {
                    platform: Platform::Bilibili,
                    identifier: ArtistIdentifier::BilibiliUid(uid.to_string()),
                });
            }

            return Err(AppError::InvalidInput {
                message: format!("B 站主页链接中未识别到有效的数字 UID：{trimmed}"),
            });
        }

        if host == "x.com"
            || host == "www.x.com"
            || host == "twitter.com"
            || host == "www.twitter.com"
            || host == "mobile.twitter.com"
            || host == "mobile.x.com"
        {
            if let Some(first) = segments.first().copied() {
                if first.eq_ignore_ascii_case("i")
                    && segments.get(1).copied() == Some("user")
                {
                    if let Some(rest_id) = segments.get(2).copied().filter(|s| is_valid_numeric_id(s))
                    {
                        return Ok(ParsedArtistInput {
                            platform: Platform::X,
                            identifier: ArtistIdentifier::XRestId(rest_id.to_string()),
                        });
                    }
                }

                let handle = first.trim_start_matches('@');
                if is_valid_x_screen_name(handle) && !is_reserved_x_path(handle) {
                    return Ok(ParsedArtistInput {
                        platform: Platform::X,
                        identifier: ArtistIdentifier::XScreenName(handle.to_string()),
                    });
                }
            }

            return Err(AppError::InvalidInput {
                message: format!("X 主页链接中未识别到有效的用户名：{trimmed}"),
            });
        }

        return Err(AppError::InvalidInput {
            message: format!("暂不支持该站点链接，仅支持 B 站与 X：{host}"),
        });
    }

    // 2. Explicit or embedded `UID:` prefix (e.g. `UID:123456`, `UID：123456`, `格式是：UID:123456`).
    let lower = trimmed.to_ascii_lowercase();
    if let Some(uid) = extract_prefixed_numeric_id(&lower, "uid") {
        return Ok(ParsedArtistInput {
            platform: Platform::Bilibili,
            identifier: ArtistIdentifier::BilibiliUid(uid),
        });
    }
    if lower.starts_with("uid:") || lower.starts_with("uid ") || lower.starts_with("uid=") {
        return Err(AppError::InvalidInput {
            message: format!("无效的 B 站 UID：{trimmed}"),
        });
    }

    // 3. Explicit X numeric rest_id prefix (`id:12345` / `id：12345`).
    if let Some(rest) = lower
        .strip_prefix("id:")
        .or_else(|| lower.strip_prefix("id="))
    {
        let rest_id = rest.trim();
        if is_valid_numeric_id(rest_id) {
            return Ok(ParsedArtistInput {
                platform: Platform::X,
                identifier: ArtistIdentifier::XRestId(rest_id.to_string()),
            });
        }
        return Err(AppError::InvalidInput {
            message: format!("无效的 X 用户 ID：{trimmed}"),
        });
    }

    // 4. Leading `@handle` -> X screen_name.
    if let Some(handle) = trimmed.strip_prefix('@') {
        if is_valid_x_screen_name(handle) {
            return Ok(ParsedArtistInput {
                platform: Platform::X,
                identifier: ArtistIdentifier::XScreenName(handle.to_string()),
            });
        }
        return Err(AppError::InvalidInput {
            message: format!("无效的 X 用户名（仅支持字母、数字与下划线，最长 15 位）：{trimmed}"),
        });
    }

    // 5. Pure digits: respect platform hint (defaults to Bilibili UID).
    if is_valid_numeric_id(trimmed) {
        return match platform_hint {
            Some(Platform::X) => Ok(ParsedArtistInput {
                platform: Platform::X,
                identifier: ArtistIdentifier::XRestId(trimmed.to_string()),
            }),
            _ => Ok(ParsedArtistInput {
                platform: Platform::Bilibili,
                identifier: ArtistIdentifier::BilibiliUid(trimmed.to_string()),
            }),
        };
    }

    // 6. Bare handle fallback when platform_hint is X (or valid X handle).
    if is_valid_x_screen_name(trimmed) && platform_hint != Some(Platform::Bilibili) {
        return Ok(ParsedArtistInput {
            platform: Platform::X,
            identifier: ArtistIdentifier::XScreenName(trimmed.to_string()),
        });
    }

    Err(AppError::InvalidInput {
        message: format!("无法识别的画师标识，请输入 B 站 UID/空间链接 或 X @用户名/主页链接：{trimmed}"),
    })
}

fn normalize_artist_input(raw: &str) -> String {
    raw.chars()
        .filter(|&c| {
            !matches!(
                c,
                '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{200E}' | '\u{200F}'
            )
        })
        .map(|c| match c {
            '：' => ':',
            '＠' => '@',
            '＝' => '=',
            '０'..='９' => char::from_u32('0' as u32 + (c as u32 - '０' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

fn extract_url_candidate(trimmed: &str) -> Option<String> {
    for scheme in ["https://", "http://"] {
        if let Some(idx) = trimmed.find(scheme) {
            let slice = &trimmed[idx..];
            let end = slice
                .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '）' | '】' | '》'))
                .unwrap_or(slice.len());
            let candidate = slice[..end].trim_end_matches(['.', ',', '。', '，']);
            if !candidate.is_empty() {
                return Some(candidate.to_string());
            }
        }
    }

    for bare in [
        "space.bilibili.com/",
        "m.bilibili.com/space/",
        "x.com/",
        "www.x.com/",
        "mobile.x.com/",
        "twitter.com/",
        "www.twitter.com/",
        "mobile.twitter.com/",
    ] {
        if let Some(idx) = trimmed.find(bare) {
            let slice = &trimmed[idx..];
            let end = slice
                .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '）' | '】' | '》'))
                .unwrap_or(slice.len());
            let candidate = slice[..end].trim_end_matches(['.', ',', '。', '，']);
            if !candidate.is_empty() {
                return Some(format!("https://{candidate}"));
            }
        }
    }
    None
}

fn extract_prefixed_numeric_id(lower: &str, label: &str) -> Option<String> {
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find(label) {
        let start = search_from + rel;
        let boundary_ok = start == 0
            || !lower[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let after = start + label.len();
        if boundary_ok && after < lower.len() {
            let rest = &lower[after..];
            let sep_rest = rest
                .strip_prefix(':')
                .or_else(|| rest.strip_prefix('='))
                .or_else(|| rest.strip_prefix(' '));
            if let Some(val_part) = sep_rest {
                let digits_start = val_part.trim_start();
                let digits_len = digits_start
                    .bytes()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                if digits_len > 0 {
                    let digits = &digits_start[..digits_len];
                    let tail = digits_start[digits_len..].trim_start();
                    // Allow standalone UID or trailing separator/non-alphanumeric punctuation.
                    let tail_ok = tail.is_empty()
                        || !tail
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
                    if tail_ok && is_valid_numeric_id(digits) {
                        return Some(digits.to_string());
                    }
                }
            }
        }
        search_from = after;
    }
    None
}

fn is_valid_numeric_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_x_screen_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 15
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn is_reserved_x_path(segment: &str) -> bool {
    matches!(
        segment.to_ascii_lowercase().as_str(),
        "home" | "explore" | "notifications" | "messages" | "search" | "settings" | "i" | "intent"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bilibili_uid_and_links() {
        assert_eq!(
            parse_artist_input("12345678", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::Bilibili,
                identifier: ArtistIdentifier::BilibiliUid("12345678".into()),
            }
        );
        assert_eq!(
            parse_artist_input("UID:987654", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::Bilibili,
                identifier: ArtistIdentifier::BilibiliUid("987654".into()),
            }
        );
        assert_eq!(
            parse_artist_input("https://space.bilibili.com/424242/dynamic?spm=1", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::Bilibili,
                identifier: ArtistIdentifier::BilibiliUid("424242".into()),
            }
        );
        assert_eq!(
            parse_artist_input("UID：987654", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::Bilibili,
                identifier: ArtistIdentifier::BilibiliUid("987654".into()),
            }
        );
        assert_eq!(
            parse_artist_input("画师名 UID:12345678", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::Bilibili,
                identifier: ArtistIdentifier::BilibiliUid("12345678".into()),
            }
        );
        assert_eq!(
            parse_artist_input("【示例画师】 https://space.bilibili.com/424242/dynamic", None)
                .unwrap(),
            ParsedArtistInput {
                platform: Platform::Bilibili,
                identifier: ArtistIdentifier::BilibiliUid("424242".into()),
            }
        );
        assert_eq!(
            parse_artist_input("https://m.bilibili.com/space/10086", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::Bilibili,
                identifier: ArtistIdentifier::BilibiliUid("10086".into()),
            }
        );
    }

    #[test]
    fn parses_x_handles_and_links() {
        assert_eq!(
            parse_artist_input("@Sample_Artist", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::X,
                identifier: ArtistIdentifier::XScreenName("Sample_Artist".into()),
            }
        );
        assert_eq!(
            parse_artist_input("https://x.com/artist_one/media", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::X,
                identifier: ArtistIdentifier::XScreenName("artist_one".into()),
            }
        );
        assert_eq!(
            parse_artist_input("https://twitter.com/artist_two", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::X,
                identifier: ArtistIdentifier::XScreenName("artist_two".into()),
            }
        );
        assert_eq!(
            parse_artist_input("https://x.com/i/user/999000111", None).unwrap(),
            ParsedArtistInput {
                platform: Platform::X,
                identifier: ArtistIdentifier::XRestId("999000111".into()),
            }
        );
        assert_eq!(
            parse_artist_input("999000111", Some(Platform::X)).unwrap(),
            ParsedArtistInput {
                platform: Platform::X,
                identifier: ArtistIdentifier::XRestId("999000111".into()),
            }
        );
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert!(parse_artist_input("   ", None).is_err());
        assert!(parse_artist_input("https://x.com/home", None).is_err());
        assert!(parse_artist_input("https://example.com/artist", None).is_err());
        assert!(parse_artist_input("not_a_uid", Some(Platform::Bilibili)).is_err());
    }
}
