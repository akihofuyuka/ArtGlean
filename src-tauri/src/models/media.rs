use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Bilibili,
    X,
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Platform::Bilibili => write!(f, "B站"),
            Platform::X => write!(f, "X"),
        }
    }
}

/// Normalized single-image entry emitted by any platform feed parser.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkItem {
    /// Stable deduplication key within a platform (e.g. `{post_id}_{index}` or X `media_key`).
    pub media_id: String,
    /// Platform post / dynamic / tweet identifier.
    pub post_id: String,
    pub platform: Platform,
    /// Platform artist identifier (Bilibili UID or X numeric rest_id).
    pub artist_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist_name: Option<String>,
    /// Lightweight preview image URL for masonry grid (`@...webp` or `name=small/medium`).
    pub thumb_url: String,
    /// Lossless original image URL for on-demand downloading (stripped `@...` or `name=orig`).
    pub original_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Post text / dynamic caption.
    pub caption: String,
    /// Unix timestamp in seconds when published.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at: Option<i64>,
    /// Link to the original post on the platform.
    pub source_url: String,
    /// 0-based index of this image within its parent post.
    pub page_index: usize,
    /// Total image count within its parent post.
    pub page_total: usize,
    /// Whether `<img src>` needs local anti-hotlink referer proxying (true for Bilibili).
    pub requires_referer: bool,
}

/// A batch of artwork items returned by one frontend "load next page" action.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FeedBatch {
    pub platform: Platform,
    pub artist_id: String,
    pub items: Vec<ArtworkItem>,
    /// Cursor (`offset` for Bilibili, `bottom` cursor for X) to fetch the next batch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub has_more: bool,
    /// True when Bilibili silent buffering paused due to >N consecutive empty pages.
    pub paused_by_circuit_breaker: bool,
    pub skipped_empty_pages: usize,
    pub fetched_pages: usize,
}
