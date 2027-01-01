use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::models::{Platform, ProxyConfig};

const SCHEMA_VERSION: i32 = 3;

const SETTING_PROXY_CONFIG: &str = "proxy_config";
const SETTING_X_REMOTE_URL: &str = "x_remote_config_url";

/// Persisted local account record (cookies live strictly on device in SQLite).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StoredAccountRecord {
    pub platform: Platform,
    pub credentials_json: String,
    pub account_id: Option<String>,
    pub display_name: Option<String>,
    pub handle: Option<String>,
    pub avatar_url: Option<String>,
    pub is_valid: bool,
    pub last_checked_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Clone)]
pub struct Database {
    pub(super) conn: Arc<Mutex<Connection>>,
}

impl Database {
    /// Opens or creates the local SQLite database file and runs schema migrations.
    pub fn open_file(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(map_sql_err)?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.configure_and_migrate()?;
        Ok(db)
    }

    /// Opens an isolated in-memory SQLite database (used in tests or degraded fallback).
    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory().map_err(map_sql_err)?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.configure_and_migrate()?;
        Ok(db)
    }

    fn configure_and_migrate(&self) -> AppResult<()> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA synchronous = NORMAL;",
        )
        .map_err(map_sql_err)?;

        let current_version: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(map_sql_err)?;

        if current_version < 1 {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS accounts (
                    platform TEXT PRIMARY KEY,
                    credentials_json TEXT NOT NULL,
                    account_id TEXT,
                    display_name TEXT,
                    handle TEXT,
                    avatar_url TEXT,
                    is_valid INTEGER NOT NULL DEFAULT 0,
                    last_checked_at INTEGER,
                    updated_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS app_settings (
                    key TEXT PRIMARY KEY,
                    value_json TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS artists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    platform TEXT NOT NULL,
                    platform_id TEXT NOT NULL,
                    handle TEXT,
                    display_name TEXT NOT NULL,
                    alias TEXT,
                    avatar_url TEXT,
                    group_name TEXT,
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL,
                    UNIQUE(platform, platform_id)
                );

                CREATE INDEX IF NOT EXISTS idx_artists_group
                    ON artists (group_name);

                CREATE TABLE IF NOT EXISTS downloaded_media (
                    platform TEXT NOT NULL,
                    media_id TEXT NOT NULL,
                    post_id TEXT NOT NULL,
                    artist_id TEXT NOT NULL,
                    original_url TEXT NOT NULL,
                    saved_path TEXT NOT NULL,
                    downloaded_at INTEGER NOT NULL,
                    PRIMARY KEY (platform, media_id)
                );

                CREATE INDEX IF NOT EXISTS idx_downloaded_media_artist
                    ON downloaded_media (platform, artist_id);",
            )
            .map_err(map_sql_err)?;
        }

        if current_version < 2 {
            // Add per-artist keyword rule columns safely if absent.
            let _ = conn.execute("ALTER TABLE artists ADD COLUMN exclude_keywords TEXT", []);
            let _ = conn.execute("ALTER TABLE artists ADD COLUMN include_keywords TEXT", []);

            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS ignored_media (
                    platform TEXT NOT NULL,
                    media_id TEXT NOT NULL,
                    artist_id TEXT NOT NULL,
                    ignored_at INTEGER NOT NULL,
                    PRIMARY KEY (platform, media_id)
                );

                CREATE INDEX IF NOT EXISTS idx_ignored_media_artist
                    ON ignored_media (platform, artist_id);",
            )
            .map_err(map_sql_err)?;
        }

        if current_version < 3 {
            let _ = conn.execute("ALTER TABLE artists ADD COLUMN filter_override_json TEXT", []);
        }

        if current_version < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(map_sql_err)?;
        }

        Ok(())
    }

    pub fn upsert_account(&self, record: &StoredAccountRecord) -> AppResult<()> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute(
            "INSERT INTO accounts (
                platform, credentials_json, account_id, display_name, handle,
                avatar_url, is_valid, last_checked_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(platform) DO UPDATE SET
                credentials_json = excluded.credentials_json,
                account_id = excluded.account_id,
                display_name = excluded.display_name,
                handle = excluded.handle,
                avatar_url = excluded.avatar_url,
                is_valid = excluded.is_valid,
                last_checked_at = excluded.last_checked_at,
                updated_at = excluded.updated_at",
            params![
                platform_key(record.platform),
                &record.credentials_json,
                &record.account_id,
                &record.display_name,
                &record.handle,
                &record.avatar_url,
                if record.is_valid { 1i64 } else { 0i64 },
                &record.last_checked_at,
                record.updated_at,
            ],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn get_account(&self, platform: Platform) -> AppResult<Option<StoredAccountRecord>> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.query_row(
            "SELECT credentials_json, account_id, display_name, handle,
                    avatar_url, is_valid, last_checked_at, updated_at
             FROM accounts WHERE platform = ?1",
            params![platform_key(platform)],
            |row| {
                Ok(StoredAccountRecord {
                    platform,
                    credentials_json: row.get(0)?,
                    account_id: row.get(1)?,
                    display_name: row.get(2)?,
                    handle: row.get(3)?,
                    avatar_url: row.get(4)?,
                    is_valid: row.get::<_, i64>(5)? != 0,
                    last_checked_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            },
        )
        .optional()
        .map_err(map_sql_err)
    }

    pub fn delete_account(&self, platform: Platform) -> AppResult<()> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute(
            "DELETE FROM accounts WHERE platform = ?1",
            params![platform_key(platform)],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> AppResult<()> {
        let json = serde_json::to_string(value).map_err(|e| AppError::Internal {
            detail: format!("序列化配置 '{key}' 失败: {e}"),
        })?;
        let now = Utc::now().timestamp();
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute(
            "INSERT INTO app_settings (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
                value_json = excluded.value_json,
                updated_at = excluded.updated_at",
            params![key, json, now],
        )
        .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> AppResult<Option<T>> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(map_sql_err)?;

        match raw {
            Some(s) => serde_json::from_str(&s)
                .map(Some)
                .map_err(|e| AppError::ParseError {
                    detail: format!("读取配置 '{key}' JSON 失败: {e}"),
                }),
            None => Ok(None),
        }
    }

    pub fn delete_setting(&self, key: &str) -> AppResult<()> {
        let conn = self.conn.lock().expect("SQLite lock poisoned");
        conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])
            .map_err(map_sql_err)?;
        Ok(())
    }

    pub fn load_proxy_config(&self) -> AppResult<ProxyConfig> {
        Ok(self
            .get_setting::<ProxyConfig>(SETTING_PROXY_CONFIG)?
            .unwrap_or_default())
    }

    pub fn save_proxy_config(&self, proxy: &ProxyConfig) -> AppResult<()> {
        self.set_setting(SETTING_PROXY_CONFIG, proxy)
    }

    pub fn load_x_remote_config_url(&self) -> AppResult<Option<String>> {
        Ok(self
            .get_setting::<String>(SETTING_X_REMOTE_URL)?
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()))
    }

    pub fn save_x_remote_config_url(&self, url: &str) -> AppResult<()> {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            self.delete_setting(SETTING_X_REMOTE_URL)
        } else {
            self.set_setting(SETTING_X_REMOTE_URL, &trimmed.to_string())
        }
    }
}

pub(super) fn platform_key(platform: Platform) -> &'static str {
    match platform {
        Platform::Bilibili => "bilibili",
        Platform::X => "x",
    }
}

pub(super) fn parse_platform_key(raw: &str) -> Platform {
    match raw {
        "x" => Platform::X,
        _ => Platform::Bilibili,
    }
}

pub(super) fn map_sql_err(err: rusqlite::Error) -> AppError {
    AppError::IoError {
        detail: format!("本地 SQLite 数据库错误: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn migrates_and_persists_accounts_and_settings_across_reopen() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("artglean_test.db");

        {
            let db = Database::open_file(&db_path).unwrap();
            let rec = StoredAccountRecord {
                platform: Platform::Bilibili,
                credentials_json: r#"{"sessdata":"demo_sess_001"}"#.into(),
                account_id: Some("10086".into()),
                display_name: Some("DemoUser".into()),
                handle: None,
                avatar_url: Some("https://i0.hdslb.com/bfs/face/demo.jpg".into()),
                is_valid: true,
                last_checked_at: Some(1798700000),
                updated_at: 1798700000,
            };
            db.upsert_account(&rec).unwrap();
            db.save_proxy_config(&ProxyConfig::Manual {
                url: "http://127.0.0.1:8080".into(),
            })
            .unwrap();
            db.save_x_remote_config_url("https://example.com/x_config.json")
                .unwrap();
        }

        // Reopen from disk to prove persistence.
        let reopened = Database::open_file(&db_path).unwrap();
        let loaded = reopened.get_account(Platform::Bilibili).unwrap().unwrap();
        assert_eq!(loaded.account_id.as_deref(), Some("10086"));
        assert_eq!(loaded.display_name.as_deref(), Some("DemoUser"));
        assert!(loaded.is_valid);

        let proxy = reopened.load_proxy_config().unwrap();
        assert_eq!(
            proxy,
            ProxyConfig::Manual {
                url: "http://127.0.0.1:8080".into()
            }
        );
        assert_eq!(
            reopened.load_x_remote_config_url().unwrap().as_deref(),
            Some("https://example.com/x_config.json")
        );

        reopened.save_x_remote_config_url("   ").unwrap();
        assert!(reopened.load_x_remote_config_url().unwrap().is_none());

        reopened.delete_account(Platform::Bilibili).unwrap();
        assert!(reopened.get_account(Platform::Bilibili).unwrap().is_none());
    }
}
