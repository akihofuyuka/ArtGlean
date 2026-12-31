use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::models::Platform;
use crate::storage::db::{map_sql_err, parse_platform_key, platform_key, Database};
use crate::storage::filter::{sanitize_keywords, ArtistFilterOverride};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArtistRecord {
    pub id: i64,
    pub platform: Platform,
    pub platform_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    #[serde(default)]
    pub exclude_keywords: Vec<String>,
    #[serde(default)]
    pub include_keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_override: Option<ArtistFilterOverride>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewArtistInput {
    pub platform: Platform,
    pub platform_id: String,
    pub handle: Option<String>,
    pub display_name: String,
    pub alias: Option<String>,
    pub avatar_url: Option<String>,
    pub group_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArtistExportItem {
    pub platform: Platform,
    pub platform_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_override: Option<ArtistFilterOverride>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArtistExportPayload {
    pub version: u32,
    pub exported_at: i64,
    pub artists: Vec<ArtistExportItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportArtistsResult {
    pub imported: usize,
    pub updated: usize,
    pub skipped: usize,
}

impl Database {
    pub fn upsert_artist(&self, input: &NewArtistInput) -> AppResult<ArtistRecord> {
        let platform_id = input.platform_id.trim();
        if platform_id.is_empty() {
            return Err(AppError::InvalidInput {
                message: "画师平台 ID 不能为空".to_string(),
            });
        }
        let display_name = if input.display_name.trim().is_empty() {
            platform_id.to_string()
        } else {
            input.display_name.trim().to_string()
        };
        let handle = clean_opt(&input.handle);
        let alias = clean_opt(&input.alias);
        let avatar_url = clean_opt(&input.avatar_url);
        let group_name = clean_opt(&input.group_name);
        let now = Utc::now().timestamp();
        let pkey = platform_key(input.platform);

        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute(
            "INSERT INTO artists (
                platform, platform_id, handle, display_name, alias, avatar_url,
                group_name, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(platform, platform_id) DO UPDATE SET
                handle = COALESCE(excluded.handle, artists.handle),
                display_name = excluded.display_name,
                alias = COALESCE(excluded.alias, artists.alias),
                avatar_url = COALESCE(excluded.avatar_url, artists.avatar_url),
                group_name = COALESCE(excluded.group_name, artists.group_name),
                updated_at = excluded.updated_at",
            params![
                pkey,
                platform_id,
                handle,
                display_name,
                alias,
                avatar_url,
                group_name,
                now,
                now,
            ],
        )
        .map_err(map_sql_err)?;

        conn.query_row(
            "SELECT id, platform, platform_id, handle, display_name, alias,
                    avatar_url, group_name, exclude_keywords, include_keywords,
                    filter_override_json, created_at, updated_at
             FROM artists WHERE platform = ?1 AND platform_id = ?2",
            params![pkey, platform_id],
            row_to_artist,
        )
        .map_err(map_sql_err)
    }

    pub fn get_artist_by_id(&self, id: i64) -> AppResult<Option<ArtistRecord>> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.query_row(
            "SELECT id, platform, platform_id, handle, display_name, alias,
                    avatar_url, group_name, exclude_keywords, include_keywords,
                    filter_override_json, created_at, updated_at
             FROM artists WHERE id = ?1",
            params![id],
            row_to_artist,
        )
        .optional()
        .map_err(map_sql_err)
    }

    pub fn list_artists(
        &self,
        platform: Option<Platform>,
        group_name: Option<&str>,
    ) -> AppResult<Vec<ArtistRecord>> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let group_filter = group_name.map(str::trim).filter(|s| !s.is_empty());

        let (sql, p_opt, g_opt) = match (platform, group_filter) {
            (Some(p), Some(g)) => (
                "SELECT id, platform, platform_id, handle, display_name, alias,
                        avatar_url, group_name, exclude_keywords, include_keywords,
                        filter_override_json, created_at, updated_at
                 FROM artists WHERE platform = ?1 AND group_name = ?2
                 ORDER BY updated_at DESC, id DESC",
                Some(platform_key(p)),
                Some(g),
            ),
            (Some(p), None) => (
                "SELECT id, platform, platform_id, handle, display_name, alias,
                        avatar_url, group_name, exclude_keywords, include_keywords,
                        filter_override_json, created_at, updated_at
                 FROM artists WHERE platform = ?1
                 ORDER BY updated_at DESC, id DESC",
                Some(platform_key(p)),
                None,
            ),
            (None, Some(g)) => (
                "SELECT id, platform, platform_id, handle, display_name, alias,
                        avatar_url, group_name, exclude_keywords, include_keywords,
                        filter_override_json, created_at, updated_at
                 FROM artists WHERE group_name = ?1
                 ORDER BY updated_at DESC, id DESC",
                None,
                Some(g),
            ),
            (None, None) => (
                "SELECT id, platform, platform_id, handle, display_name, alias,
                        avatar_url, group_name, exclude_keywords, include_keywords,
                        filter_override_json, created_at, updated_at
                 FROM artists
                 ORDER BY updated_at DESC, id DESC",
                None,
                None,
            ),
        };

        let mut stmt = conn.prepare(sql).map_err(map_sql_err)?;
        let rows = match (p_opt, g_opt) {
            (Some(p), Some(g)) => stmt.query_map(params![p, g], row_to_artist),
            (Some(p), None) => stmt.query_map(params![p], row_to_artist),
            (None, Some(g)) => stmt.query_map(params![g], row_to_artist),
            (None, None) => stmt.query_map([], row_to_artist),
        }
        .map_err(map_sql_err)?;

        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(map_sql_err)?);
        }
        Ok(result)
    }

    pub fn list_artist_groups(&self) -> AppResult<Vec<String>> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT group_name FROM artists
                 WHERE group_name IS NOT NULL AND TRIM(group_name) != ''
                 ORDER BY group_name ASC",
            )
            .map_err(map_sql_err)?;

        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(map_sql_err)?;
        let mut groups = Vec::new();
        for row in rows {
            groups.push(row.map_err(map_sql_err)?);
        }
        Ok(groups)
    }

    pub fn update_artist(
        &self,
        id: i64,
        alias: Option<String>,
        group_name: Option<String>,
        display_name: Option<String>,
        exclude_keywords: Option<Vec<String>>,
        include_keywords: Option<Vec<String>>,
    ) -> AppResult<ArtistRecord> {
        let now = Utc::now().timestamp();
        let alias = clean_opt(&alias);
        let group_name = clean_opt(&group_name);
        let display_name = clean_opt(&display_name);
        let exclude_json = exclude_keywords.map(|v| encode_keywords(&v));
        let include_json = include_keywords.map(|v| encode_keywords(&v));

        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let affected = conn
            .execute(
                "UPDATE artists
                 SET alias = ?1,
                     group_name = ?2,
                     display_name = COALESCE(?3, display_name),
                     exclude_keywords = COALESCE(?4, exclude_keywords),
                     include_keywords = COALESCE(?5, include_keywords),
                     updated_at = ?6
                 WHERE id = ?7",
                params![
                    alias,
                    group_name,
                    display_name,
                    exclude_json,
                    include_json,
                    now,
                    id
                ],
            )
            .map_err(map_sql_err)?;

        if affected == 0 {
            return Err(AppError::InvalidInput {
                message: format!("未找到 ID 为 {id} 的画师记录"),
            });
        }

        conn.query_row(
            "SELECT id, platform, platform_id, handle, display_name, alias,
                    avatar_url, group_name, exclude_keywords, include_keywords,
                    filter_override_json, created_at, updated_at
             FROM artists WHERE id = ?1",
            params![id],
            row_to_artist,
        )
        .map_err(map_sql_err)
    }

    pub fn update_artist_filter_rules(
        &self,
        id: i64,
        exclude_keywords: Vec<String>,
        include_keywords: Vec<String>,
        filter_override: Option<ArtistFilterOverride>,
    ) -> AppResult<ArtistRecord> {
        let now = Utc::now().timestamp();
        let exclude_json = encode_keywords(&exclude_keywords);
        let include_json = encode_keywords(&include_keywords);
        let override_json = encode_filter_override(filter_override);

        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let affected = conn
            .execute(
                "UPDATE artists
                 SET exclude_keywords = ?1,
                     include_keywords = ?2,
                     filter_override_json = ?3,
                     updated_at = ?4
                 WHERE id = ?5",
                params![exclude_json, include_json, override_json, now, id],
            )
            .map_err(map_sql_err)?;

        if affected == 0 {
            return Err(AppError::InvalidInput {
                message: format!("未找到 ID 为 {id} 的画师记录"),
            });
        }

        conn.query_row(
            "SELECT id, platform, platform_id, handle, display_name, alias,
                    avatar_url, group_name, exclude_keywords, include_keywords,
                    filter_override_json, created_at, updated_at
             FROM artists WHERE id = ?1",
            params![id],
            row_to_artist,
        )
        .map_err(map_sql_err)
    }

    pub fn delete_artist(&self, id: i64) -> AppResult<()> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute("DELETE FROM artists WHERE id = ?1", params![id])
            .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn export_artists_json(&self) -> AppResult<String> {
        let list = self.list_artists(None, None)?;
        let payload = ArtistExportPayload {
            version: 1,
            exported_at: Utc::now().timestamp(),
            artists: list
                .into_iter()
                .map(|a| ArtistExportItem {
                    platform: a.platform,
                    platform_id: a.platform_id,
                    handle: a.handle,
                    display_name: a.display_name,
                    alias: a.alias,
                    avatar_url: a.avatar_url,
                    group_name: a.group_name,
                    exclude_keywords: a.exclude_keywords,
                    include_keywords: a.include_keywords,
                    filter_override: a.filter_override,
                })
                .collect(),
        };

        serde_json::to_string_pretty(&payload).map_err(|e| AppError::Internal {
            detail: format!("导出画师 JSON 失败: {e}"),
        })
    }

    pub fn import_artists_json(&self, raw_json: &str) -> AppResult<ImportArtistsResult> {
        // Support both wrapped `{ version, artists: [...] }` and bare array `[...]` formats.
        let items: Vec<ArtistExportItem> =
            if let Ok(payload) = serde_json::from_str::<ArtistExportPayload>(raw_json) {
                payload.artists
            } else if let Ok(arr) = serde_json::from_str::<Vec<ArtistExportItem>>(raw_json) {
                arr
            } else {
                return Err(AppError::InvalidInput {
                    message: "导入失败：JSON 格式不正确，请选择 ArtGlean 导出的画师列表文件。"
                        .to_string(),
                });
            };

        let mut conn = self.conn.lock().expect("SQLite lock poisoned");
        let tx = conn.transaction().map_err(map_sql_err)?;
        let now = Utc::now().timestamp();

        let mut imported = 0usize;
        let mut updated = 0usize;
        let mut skipped = 0usize;

        for item in items {
            let pid = item.platform_id.trim();
            if pid.is_empty() {
                skipped += 1;
                continue;
            }
            let pkey = platform_key(item.platform);
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM artists WHERE platform = ?1 AND platform_id = ?2)",
                    params![pkey, pid],
                    |r| r.get::<_, i64>(0),
                )
                .map_err(map_sql_err)?
                != 0;

            let display_name = if item.display_name.trim().is_empty() {
                pid.to_string()
            } else {
                item.display_name.trim().to_string()
            };

            let exclude_json = encode_keywords(&item.exclude_keywords);
            let include_json = encode_keywords(&item.include_keywords);
            let override_json = encode_filter_override(item.filter_override);

            tx.execute(
                "INSERT INTO artists (
                    platform, platform_id, handle, display_name, alias, avatar_url,
                    group_name, exclude_keywords, include_keywords, filter_override_json,
                    created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(platform, platform_id) DO UPDATE SET
                    handle = COALESCE(excluded.handle, artists.handle),
                    display_name = excluded.display_name,
                    alias = COALESCE(excluded.alias, artists.alias),
                    avatar_url = COALESCE(excluded.avatar_url, artists.avatar_url),
                    group_name = COALESCE(excluded.group_name, artists.group_name),
                    exclude_keywords = COALESCE(excluded.exclude_keywords, artists.exclude_keywords),
                    include_keywords = COALESCE(excluded.include_keywords, artists.include_keywords),
                    filter_override_json = COALESCE(excluded.filter_override_json, artists.filter_override_json),
                    updated_at = excluded.updated_at",
                params![
                    pkey,
                    pid,
                    clean_opt(&item.handle),
                    display_name,
                    clean_opt(&item.alias),
                    clean_opt(&item.avatar_url),
                    clean_opt(&item.group_name),
                    exclude_json,
                    include_json,
                    override_json,
                    now,
                    now,
                ],
            )
            .map_err(map_sql_err)?;

            if exists {
                updated += 1;
            } else {
                imported += 1;
            }
        }

        tx.commit().map_err(map_sql_err)?;

        Ok(ImportArtistsResult {
            imported,
            updated,
            skipped,
        })
    }
}

fn clean_opt(opt: &Option<String>) -> Option<String> {
    opt.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn encode_keywords(list: &[String]) -> String {
    serde_json::to_string(&sanitize_keywords(list)).unwrap_or_else(|_| "[]".to_string())
}

fn decode_keywords(raw: Option<String>) -> Vec<String> {
    raw.and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
}

fn encode_filter_override(override_cfg: Option<ArtistFilterOverride>) -> Option<String> {
    let cleaned = override_cfg?.sanitized();
    if cleaned.is_empty() {
        return None;
    }
    serde_json::to_string(&cleaned).ok()
}

fn decode_filter_override(raw: Option<String>) -> Option<ArtistFilterOverride> {
    raw.and_then(|s| serde_json::from_str::<ArtistFilterOverride>(&s).ok())
        .map(ArtistFilterOverride::sanitized)
        .filter(|o| !o.is_empty())
}

fn row_to_artist(row: &rusqlite::Row<'_>) -> rusqlite::Result<ArtistRecord> {
    let platform_str: String = row.get(1)?;
    Ok(ArtistRecord {
        id: row.get(0)?,
        platform: parse_platform_key(&platform_str),
        platform_id: row.get(2)?,
        handle: row.get(3)?,
        display_name: row.get(4)?,
        alias: row.get(5)?,
        avatar_url: row.get(6)?,
        group_name: row.get(7)?,
        exclude_keywords: decode_keywords(row.get(8)?),
        include_keywords: decode_keywords(row.get(9)?),
        filter_override: decode_filter_override(row.get(10)?),
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_crud_groups_and_json_roundtrip() {
        let db = Database::open_in_memory().unwrap();

        let a1 = db
            .upsert_artist(&NewArtistInput {
                platform: Platform::Bilibili,
                platform_id: "10001".into(),
                handle: None,
                display_name: "DemoPainterA".into(),
                alias: Some("画师甲".into()),
                avatar_url: Some("https://i0.hdslb.com/bfs/face/a.jpg".into()),
                group_name: Some("日系厚涂".into()),
            })
            .unwrap();
        let a2 = db
            .upsert_artist(&NewArtistInput {
                platform: Platform::X,
                platform_id: "20002".into(),
                handle: Some("painter_b".into()),
                display_name: "DemoPainterB".into(),
                alias: None,
                avatar_url: None,
                group_name: Some("场景概念".into()),
            })
            .unwrap();

        assert_eq!(db.list_artists(None, None).unwrap().len(), 2);
        assert_eq!(db.list_artists(Some(Platform::X), None).unwrap().len(), 1);
        assert_eq!(
            db.list_artist_groups().unwrap(),
            vec!["场景概念".to_string(), "日系厚涂".to_string()]
        );

        let updated = db
            .update_artist(
                a2.id,
                Some("概念大师".into()),
                Some("日系厚涂".into()),
                None,
                Some(vec!["抽奖".into()]),
                Some(vec!["#插画".into()]),
            )
            .unwrap();
        assert_eq!(updated.alias.as_deref(), Some("概念大师"));
        assert_eq!(updated.group_name.as_deref(), Some("日系厚涂"));
        assert_eq!(updated.exclude_keywords, vec!["抽奖"]);
        assert_eq!(updated.include_keywords, vec!["#插画"]);

        let with_override = db
            .update_artist_filter_rules(
                a2.id,
                vec!["抽奖".into()],
                vec!["#插画".into()],
                Some(ArtistFilterOverride {
                    disable_rule_filter: false,
                    override_size_rules: true,
                    filter_aspect_ratio: Some(false),
                    max_aspect_ratio: Some(4.5),
                    filter_small_image: Some(true),
                    min_long_edge_px: Some(300),
                    ignore_global_keywords: true,
                }),
            )
            .unwrap();
        assert!(with_override.filter_override.as_ref().unwrap().override_size_rules);
        assert!(with_override.filter_override.as_ref().unwrap().ignore_global_keywords);

        // Export JSON and import into a brand new DB.
        let exported = db.export_artists_json().unwrap();
        let db2 = Database::open_in_memory().unwrap();
        let res1 = db2.import_artists_json(&exported).unwrap();
        assert_eq!(
            res1,
            ImportArtistsResult {
                imported: 2,
                updated: 0,
                skipped: 0
            }
        );

        // Re-importing same JSON updates existing rows cleanly without duplicating.
        let res2 = db2.import_artists_json(&exported).unwrap();
        assert_eq!(
            res2,
            ImportArtistsResult {
                imported: 0,
                updated: 2,
                skipped: 0
            }
        );

        db.delete_artist(a1.id).unwrap();
        assert_eq!(db.list_artists(None, None).unwrap().len(), 1);
    }
}
