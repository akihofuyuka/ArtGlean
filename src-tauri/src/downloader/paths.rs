use std::path::{Path, PathBuf};

use url::Url;

use crate::models::Platform;

const WINDOWS_RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Sanitizes an artist display name / alias into a safe cross-platform directory segment.
pub fn sanitize_folder_name(raw: &str, fallback_id: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            other => other,
        })
        .collect();

    let collapsed = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = collapsed.trim_matches(|c| c == '.' || c == ' ' || c == '_');

    let truncated: String = trimmed.chars().take(64).collect();
    let final_trim = truncated.trim_matches(|c| c == '.' || c == ' ');

    if final_trim.is_empty()
        || final_trim == "."
        || final_trim == ".."
        || WINDOWS_RESERVED_NAMES
            .iter()
            .any(|res| res.eq_ignore_ascii_case(final_trim))
    {
        let safe_id: String = fallback_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(32)
            .collect();
        if safe_id.is_empty() {
            "unknown_artist".to_string()
        } else {
            format!("artist_{safe_id}")
        }
    } else {
        final_trim.to_string()
    }
}

/// Infers lossless image extension from HTTP Content-Type, X `format=` query, or URL path.
pub fn infer_image_extension(original_url: &str, content_type: Option<&str>) -> &'static str {
    if let Some(ct) = content_type {
        let mime = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        match mime.as_str() {
            "image/png" => return "png",
            "image/webp" => return "webp",
            "image/gif" => return "gif",
            "image/avif" => return "avif",
            "image/jpeg" | "image/jpg" => return "jpg",
            _ => {}
        }
    }

    if let Ok(parsed) = Url::parse(original_url) {
        if let Some((_, fmt)) = parsed.query_pairs().find(|(k, _)| k == "format") {
            match fmt.to_ascii_lowercase().as_str() {
                "png" => return "png",
                "webp" => return "webp",
                "gif" => return "gif",
                "avif" => return "avif",
                "jpg" | "jpeg" => return "jpg",
                _ => {}
            }
        }
        let lower_path = parsed.path().to_ascii_lowercase();
        if lower_path.ends_with(".png") {
            return "png";
        } else if lower_path.ends_with(".webp") {
            return "webp";
        } else if lower_path.ends_with(".gif") {
            return "gif";
        } else if lower_path.ends_with(".avif") {
            return "avif";
        } else if lower_path.ends_with(".jpg") || lower_path.ends_with(".jpeg") {
            return "jpg";
        }
    }

    "jpg"
}

/// Builds a deterministic, collision-safe filename for an artwork image.
pub fn build_artwork_filename(
    post_id: &str,
    page_index: usize,
    media_id: &str,
    ext: &str,
) -> String {
    let safe_post = sanitize_token(post_id, "post");
    let safe_media = sanitize_token(media_id, "img");
    let page_num = page_index + 1;

    if safe_media == format!("{safe_post}_{page_index}") || safe_media == safe_post {
        format!("{safe_post}_p{page_num:02}.{ext}")
    } else {
        format!("{safe_post}_p{page_num:02}_{safe_media}.{ext}")
    }
}

fn sanitize_token(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(40)
        .collect();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

/// Windows archiving convention: `<root_dir>/<Bilibili|X>/<sanitized_artist_name>/<filename>`.
pub fn build_windows_archive_path(
    root_dir: &Path,
    platform: Platform,
    artist_name: &str,
    artist_id: &str,
    filename: &str,
) -> PathBuf {
    let platform_dir = match platform {
        Platform::Bilibili => "Bilibili",
        Platform::X => "X",
    };
    let artist_dir = sanitize_folder_name(artist_name, artist_id);
    root_dir.join(platform_dir).join(artist_dir).join(filename)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_unsafe_windows_and_android_folder_names() {
        assert_eq!(sanitize_folder_name("画师:Demo/Art*01 ", "123"), "画师_Demo_Art_01");
        assert_eq!(sanitize_folder_name("CON", "456"), "artist_456");
        assert_eq!(sanitize_folder_name("...", "789"), "artist_789");
    }

    #[test]
    fn infers_extensions_and_archive_paths() {
        assert_eq!(
            infer_image_extension("https://pbs.twimg.com/media/A?format=png&name=orig", None),
            "png"
        );
        assert_eq!(
            infer_image_extension(
                "https://i0.hdslb.com/bfs/new_dyn/demo.jpg",
                Some("image/webp; charset=binary")
            ),
            "webp"
        );

        let filename = build_artwork_filename("1004", 0, "1004_0", "png");
        assert_eq!(filename, "1004_p01.png");

        let win_path = build_windows_archive_path(
            Path::new("/archive"),
            Platform::Bilibili,
            "Sample Artist",
            "10001",
            &filename,
        );
        assert_eq!(
            win_path,
            PathBuf::from("/archive")
                .join("Bilibili")
                .join("Sample Artist")
                .join("1004_p01.png")
        );
    }
}
