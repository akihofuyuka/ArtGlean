use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::models::Platform;
use crate::storage::db::{map_sql_err, parse_platform_key, platform_key, Database};

const SETTING_DOWNLOAD_ROOT_DIR: &str = "download_root_dir";
const SETTING_DOWNLOAD_ROOT_HISTORY: &str = "download_root_history";
const MAX_DOWNLOAD_ROOT_HISTORY: usize = 20;

/// Marker stored as `saved_path` for deduplication records imported from WebDAV.
/// Ensures untrusted remote paths are never read from the local filesystem.
pub const REMOTE_SYNCED_SAVED_PATH: &str = "synced://remote";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadedMediaRecord {
    pub platform: Platform,
    pub media_id: String,
    pub post_id: String,
    pub artist_id: String,
    pub original_url: String,
    pub saved_path: String,
    pub downloaded_at: i64,
}

impl Database {
    pub fn record_downloaded_media(&self, rec: &DownloadedMediaRecord) -> AppResult<()> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute(
            "INSERT INTO downloaded_media (
                platform, media_id, post_id, artist_id, original_url, saved_path, downloaded_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(platform, media_id) DO UPDATE SET
                saved_path = excluded.saved_path,
                downloaded_at = excluded.downloaded_at",
            params![
                platform_key(rec.platform),
                &rec.media_id,
                &rec.post_id,
                &rec.artist_id,
                &rec.original_url,
                &rec.saved_path,
                rec.downloaded_at,
            ],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    /// Inserts a downloaded media record only when `(platform, media_id)` does not already exist.
    /// Used by WebDAV pull sync so remote paths from another device never overwrite local `saved_path`.
    pub fn insert_downloaded_media_if_absent(&self, rec: &DownloadedMediaRecord) -> AppResult<bool> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO downloaded_media (
                    platform, media_id, post_id, artist_id, original_url, saved_path, downloaded_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    platform_key(rec.platform),
                    &rec.media_id,
                    &rec.post_id,
                    &rec.artist_id,
                    &rec.original_url,
                    &rec.saved_path,
                    rec.downloaded_at,
                ],
            )
            .map_err(map_sql_err)?;
        Ok(changed > 0)
    }

    pub fn get_downloaded_media(
        &self,
        platform: Platform,
        media_id: &str,
    ) -> AppResult<Option<DownloadedMediaRecord>> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.query_row(
            "SELECT platform, media_id, post_id, artist_id, original_url, saved_path, downloaded_at
             FROM downloaded_media
             WHERE platform = ?1 AND media_id = ?2",
            params![platform_key(platform), media_id],
            |row| {
                let p_str: String = row.get(0)?;
                Ok(DownloadedMediaRecord {
                    platform: parse_platform_key(&p_str),
                    media_id: row.get(1)?,
                    post_id: row.get(2)?,
                    artist_id: row.get(3)?,
                    original_url: row.get(4)?,
                    saved_path: row.get(5)?,
                    downloaded_at: row.get(6)?,
                })
            },
        )
        .optional()
        .map_err(map_sql_err)
    }

    pub fn delete_downloaded_media(&self, platform: Platform, media_id: &str) -> AppResult<bool> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let changed = conn
            .execute(
                "DELETE FROM downloaded_media WHERE platform = ?1 AND media_id = ?2",
                params![platform_key(platform), media_id],
            )
            .map_err(map_sql_err)?;
        Ok(changed > 0)
    }

    pub fn delete_downloaded_media_batch(&self, keys: &[(Platform, String)]) -> AppResult<usize> {
        if keys.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().expect("SQLite lock poisoned");
        let tx = conn.transaction().map_err(map_sql_err)?;
        let mut removed = 0usize;
        {
            let mut stmt = tx
                .prepare("DELETE FROM downloaded_media WHERE platform = ?1 AND media_id = ?2")
                .map_err(map_sql_err)?;
            for (platform, media_id) in keys {
                removed += stmt
                    .execute(params![platform_key(*platform), media_id])
                    .map_err(map_sql_err)?;
            }
        }
        tx.commit().map_err(map_sql_err)?;
        Ok(removed)
    }

    pub fn is_media_downloaded(&self, platform: Platform, media_id: &str) -> AppResult<bool> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM downloaded_media WHERE platform = ?1 AND media_id = ?2",
                params![platform_key(platform), media_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;
        Ok(found.is_some())
    }

    /// Returns the subset of `media_ids` that already exist in `downloaded_media`.
    pub fn filter_downloaded_media_ids(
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
            .prepare("SELECT media_id FROM downloaded_media WHERE platform = ?1 AND media_id = ?2")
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

    pub fn list_download_history(&self, limit: usize) -> AppResult<Vec<DownloadedMediaRecord>> {
        self.query_downloaded_media(limit.clamp(1, 500) as i64)
    }

    pub fn list_all_downloaded_media(&self) -> AppResult<Vec<DownloadedMediaRecord>> {
        self.query_downloaded_media(20_000)
    }

    fn query_downloaded_media(&self, limit: i64) -> AppResult<Vec<DownloadedMediaRecord>> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT platform, media_id, post_id, artist_id, original_url, saved_path, downloaded_at
                 FROM downloaded_media
                 ORDER BY downloaded_at DESC
                 LIMIT ?1",
            )
            .map_err(map_sql_err)?;

        let rows = stmt
            .query_map(params![limit], |row| {
                let p_str: String = row.get(0)?;
                Ok(DownloadedMediaRecord {
                    platform: parse_platform_key(&p_str),
                    media_id: row.get(1)?,
                    post_id: row.get(2)?,
                    artist_id: row.get(3)?,
                    original_url: row.get(4)?,
                    saved_path: row.get(5)?,
                    downloaded_at: row.get(6)?,
                })
            })
            .map_err(map_sql_err)?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(map_sql_err)?);
        }
        Ok(out)
    }

    pub fn load_download_root_dir(&self) -> AppResult<Option<String>> {
        self.get_setting::<String>(SETTING_DOWNLOAD_ROOT_DIR)
    }

    pub fn load_download_root_history(&self) -> Vec<String> {
        self.get_setting::<Vec<String>>(SETTING_DOWNLOAD_ROOT_HISTORY)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn save_download_root_dir(&self, dir: &str) -> AppResult<()> {
        let trimmed = dir.trim().to_string();
        self.set_setting(SETTING_DOWNLOAD_ROOT_DIR, &trimmed)?;
        if !trimmed.is_empty() {
            let mut history = self.load_download_root_history();
            history.retain(|item| !item.eq_ignore_ascii_case(&trimmed));
            history.insert(0, trimmed);
            history.truncate(MAX_DOWNLOAD_ROOT_HISTORY);
            let _ = self.set_setting(SETTING_DOWNLOAD_ROOT_HISTORY, &history);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_deduplication_and_history() {
        let db = Database::open_in_memory().unwrap();
        let rec = DownloadedMediaRecord {
            platform: Platform::Bilibili,
            media_id: "1001_0".into(),
            post_id: "1001".into(),
            artist_id: "10001".into(),
            original_url: "https://i0.hdslb.com/bfs/new_dyn/demo.jpg".into(),
            saved_path: "/path/to/demo.jpg".into(),
            downloaded_at: 1798700100,
        };
        db.record_downloaded_media(&rec).unwrap();

        assert!(db.is_media_downloaded(Platform::Bilibili, "1001_0").unwrap());
        assert!(!db.is_media_downloaded(Platform::X, "1001_0").unwrap());

        let matched = db
            .filter_downloaded_media_ids(
                Platform::Bilibili,
                &["1001_0".into(), "1001_1".into(), "1001_0".into()],
            )
            .unwrap();
        assert_eq!(matched, vec!["1001_0".to_string()]);
        assert_eq!(db.list_download_history(20).unwrap().len(), 1);
        assert!(db
            .get_downloaded_media(Platform::Bilibili, "1001_0")
            .unwrap()
            .is_some());

        assert!(db
            .delete_downloaded_media(Platform::Bilibili, "1001_0")
            .unwrap());
        assert!(!db.is_media_downloaded(Platform::Bilibili, "1001_0").unwrap());
        assert_eq!(db.list_download_history(20).unwrap().len(), 0);
    }
}
