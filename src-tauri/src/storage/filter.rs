use std::collections::HashSet;

use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::models::Platform;
use crate::storage::db::{map_sql_err, parse_platform_key, platform_key, Database};

const SETTING_SOFT_FILTER_RULES: &str = "soft_filter_rules";

const DEFAULT_EXCLUDE_KEYWORDS: [&str; 6] = ["抽奖", "转抽", "公告", "通知", "拼团", "晒单"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FilterRulesConfig {
    pub enabled: bool,
    pub filter_aspect_ratio: bool,
    pub max_aspect_ratio: f64,
    pub filter_small_image: bool,
    pub min_long_edge_px: u32,
    #[serde(default)]
    pub global_exclude_keywords: Vec<String>,
}

impl Default for FilterRulesConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            filter_aspect_ratio: true,
            max_aspect_ratio: 3.0,
            filter_small_image: true,
            min_long_edge_px: 500,
            global_exclude_keywords: DEFAULT_EXCLUDE_KEYWORDS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }
}

impl FilterRulesConfig {
    pub fn sanitized(mut self) -> Self {
        if !self.max_aspect_ratio.is_finite() {
            self.max_aspect_ratio = 3.0;
        }
        self.max_aspect_ratio = self.max_aspect_ratio.clamp(1.2, 20.0);
        self.min_long_edge_px = self.min_long_edge_px.clamp(50, 4000);
        self.global_exclude_keywords = sanitize_keywords(&self.global_exclude_keywords);
        self
    }
}

/// Optional per-artist override for soft non-artwork filtering rules.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArtistFilterOverride {
    #[serde(default)]
    pub disable_rule_filter: bool,
    #[serde(default)]
    pub override_size_rules: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_aspect_ratio: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_aspect_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_small_image: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_long_edge_px: Option<u32>,
    #[serde(default)]
    pub ignore_global_keywords: bool,
}

impl ArtistFilterOverride {
    pub fn sanitized(mut self) -> Self {
        if let Some(ratio) = self.max_aspect_ratio {
            self.max_aspect_ratio = Some(if ratio.is_finite() {
                ratio.clamp(1.2, 20.0)
            } else {
                3.0
            });
        }
        if let Some(px) = self.min_long_edge_px {
            self.min_long_edge_px = Some(px.clamp(50, 4000));
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        !self.disable_rule_filter && !self.override_size_rules && !self.ignore_global_keywords
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IgnoredMediaRecord {
    pub platform: Platform,
    pub media_id: String,
    pub artist_id: String,
    pub ignored_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreMediaInput {
    pub platform: Platform,
    pub media_id: String,
    pub artist_id: String,
}

pub fn sanitize_keywords(raw: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if seen.insert(lower) {
            out.push(trimmed.to_string());
        }
    }
    out
}

impl Database {
    pub fn load_filter_rules(&self) -> AppResult<FilterRulesConfig> {
        Ok(self
            .get_setting::<FilterRulesConfig>(SETTING_SOFT_FILTER_RULES)?
            .unwrap_or_default()
            .sanitized())
    }

    pub fn save_filter_rules(&self, rules: &FilterRulesConfig) -> AppResult<FilterRulesConfig> {
        let cleaned = rules.clone().sanitized();
        self.set_setting(SETTING_SOFT_FILTER_RULES, &cleaned)?;
        Ok(cleaned)
    }

    pub fn ignore_media(
        &self,
        platform: Platform,
        media_id: &str,
        artist_id: &str,
    ) -> AppResult<()> {
        let media_id = media_id.trim();
        if media_id.is_empty() {
            return Ok(());
        }
        let now = Utc::now().timestamp();
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute(
            "INSERT INTO ignored_media (platform, media_id, artist_id, ignored_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(platform, media_id) DO UPDATE SET
                ignored_at = excluded.ignored_at",
            params![platform_key(platform), media_id, artist_id.trim(), now],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn ignore_media_batch(&self, items: &[IgnoreMediaInput]) -> AppResult<usize> {
        if items.is_empty() {
            return Ok(0);
        }
        let now = Utc::now().timestamp();
        let mut conn = self.conn.lock().expect("SQLite lock poisoned");
        let tx = conn.transaction().map_err(map_sql_err)?;
        let mut count = 0usize;
        for item in items {
            let media_id = item.media_id.trim();
            if media_id.is_empty() {
                continue;
            }
            tx.execute(
                "INSERT INTO ignored_media (platform, media_id, artist_id, ignored_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(platform, media_id) DO UPDATE SET
                    ignored_at = excluded.ignored_at",
                params![
                    platform_key(item.platform),
                    media_id,
                    item.artist_id.trim(),
                    now
                ],
            )
            .map_err(map_sql_err)?;
            count += 1;
        }
        tx.commit().map_err(map_sql_err)?;
        Ok(count)
    }

    pub fn unignore_media(&self, platform: Platform, media_id: &str) -> AppResult<()> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute(
            "DELETE FROM ignored_media WHERE platform = ?1 AND media_id = ?2",
            params![platform_key(platform), media_id.trim()],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn filter_ignored_media_ids(
        &self,
        platform: Platform,
        media_ids: &[String],
    ) -> AppResult<Vec<String>> {
        if media_ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let pkey = platform_key(platform);
        let mut stmt = conn
            .prepare("SELECT media_id FROM ignored_media WHERE platform = ?1 AND media_id = ?2")
            .map_err(map_sql_err)?;

        let mut seen = HashSet::new();
        let mut matched = Vec::new();
        for id in media_ids {
            if !seen.insert(id.as_str()) {
                continue;
            }
            let hit: Option<String> = stmt
                .query_row(params![pkey, id], |r| r.get(0))
                .optional()
                .map_err(map_sql_err)?;
            if let Some(m) = hit {
                matched.push(m);
            }
        }
        Ok(matched)
    }

    pub fn list_ignored_media(
        &self,
        platform: Option<Platform>,
    ) -> AppResult<Vec<IgnoredMediaRecord>> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let (sql, p_opt) = match platform {
            Some(p) => (
                "SELECT platform, media_id, artist_id, ignored_at
                 FROM ignored_media WHERE platform = ?1
                 ORDER BY ignored_at DESC",
                Some(platform_key(p)),
            ),
            None => (
                "SELECT platform, media_id, artist_id, ignored_at
                 FROM ignored_media
                 ORDER BY ignored_at DESC",
                None,
            ),
        };

        let mut stmt = conn.prepare(sql).map_err(map_sql_err)?;
        let rows = match p_opt {
            Some(p) => stmt.query_map(params![p], row_to_ignored),
            None => stmt.query_map([], row_to_ignored),
        }
        .map_err(map_sql_err)?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(map_sql_err)?);
        }
        Ok(out)
    }
}

fn row_to_ignored(row: &rusqlite::Row<'_>) -> rusqlite::Result<IgnoredMediaRecord> {
    let p_str: String = row.get(0)?;
    Ok(IgnoredMediaRecord {
        platform: parse_platform_key(&p_str),
        media_id: row.get(1)?,
        artist_id: row.get(2)?,
        ignored_at: row.get(3)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_filter_rules_and_ignored_media() {
        let db = Database::open_in_memory().unwrap();

        let defaults = db.load_filter_rules().unwrap();
        assert!(defaults.enabled);
        assert_eq!(defaults.max_aspect_ratio, 3.0);
        assert_eq!(defaults.min_long_edge_px, 500);
        assert!(defaults.global_exclude_keywords.contains(&"抽奖".to_string()));

        let custom = FilterRulesConfig {
            enabled: true,
            filter_aspect_ratio: true,
            max_aspect_ratio: 2.5,
            filter_small_image: false,
            min_long_edge_px: 400,
            global_exclude_keywords: vec![" 抽奖 ".into(), "抽奖".into(), "广告".into()],
        };
        let saved = db.save_filter_rules(&custom).unwrap();
        assert_eq!(saved.global_exclude_keywords, vec!["抽奖", "广告"]);
        assert_eq!(db.load_filter_rules().unwrap(), saved);

        db.ignore_media(Platform::Bilibili, "1004_0", "10001")
            .unwrap();
        db.ignore_media_batch(&[
            IgnoreMediaInput {
                platform: Platform::Bilibili,
                media_id: "1004_1".into(),
                artist_id: "10001".into(),
            },
            IgnoreMediaInput {
                platform: Platform::X,
                media_id: "3_9001".into(),
                artist_id: "20002".into(),
            },
        ])
        .unwrap();

        let matched = db
            .filter_ignored_media_ids(
                Platform::Bilibili,
                &["1004_0".into(), "1004_1".into(), "1004_2".into()],
            )
            .unwrap();
        assert_eq!(matched, vec!["1004_0", "1004_1"]);
        assert_eq!(db.list_ignored_media(None).unwrap().len(), 3);

        db.unignore_media(Platform::Bilibili, "1004_0").unwrap();
        let after_unignore = db
            .filter_ignored_media_ids(Platform::Bilibili, &["1004_0".into(), "1004_1".into()])
            .unwrap();
        assert_eq!(after_unignore, vec!["1004_1"]);
    }
}
