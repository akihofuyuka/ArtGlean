#[cfg(desktop)]
use std::path::Path;
use std::path::PathBuf;

use tauri::AppHandle;
#[cfg(mobile)]
use tauri::Manager;

use crate::models::Platform;

/// Unified local directory layout for ArtGlean.
///
/// - Desktop (Windows/macOS/Linux): fully portable `<app_root>/data/` directory —
///   never pollutes `%APPDATA%` or `%LOCALAPPDATA%` (including WebView2 user-data dirs).
/// - Mobile (Android): uses the OS-mandated private app sandbox directory.
#[derive(Debug, Clone)]
pub struct AppDirectories {
    pub root: PathBuf,
    pub db_path: PathBuf,
    pub config_dir: PathBuf,
    pub default_download_dir: PathBuf,
    pub main_webview_dir: PathBuf,
    pub login_webview_root: PathBuf,
}

impl AppDirectories {
    pub fn resolve(app: &AppHandle) -> Self {
        #[cfg(desktop)]
        {
            let _ = app;
            let root = resolve_desktop_portable_data_dir();
            let _ = std::fs::create_dir_all(&root);
            Self::from_root(root)
        }

        #[cfg(mobile)]
        {
            let root = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("data"));
            let _ = std::fs::create_dir_all(&root);
            Self::from_root(root)
        }
    }

    pub fn from_root(root: PathBuf) -> Self {
        let db_path = root.join("artglean.db");
        let config_dir = root.join("config");
        let default_download_dir = root.join("downloads");
        let webview_root = root.join("webview");
        let main_webview_dir = webview_root.join("main");
        let login_webview_root = webview_root;

        Self {
            root,
            db_path,
            config_dir,
            default_download_dir,
            main_webview_dir,
            login_webview_root,
        }
    }

    pub fn login_webview_dir(&self, platform: Platform) -> PathBuf {
        let name = match platform {
            Platform::Bilibili => "login-bilibili",
            Platform::X => "login-x",
        };
        self.login_webview_root.join(name)
    }
}

/// Resolves `<app_root>/data`:
/// - In dev (`<repo>/src-tauri/target/debug/artglean.exe`), places data in `<repo>/data`
///   so `cargo clean` never wipes user cookies/artists.
/// - In standalone/release builds, places data directly next to `artglean.exe` (`<exe_dir>/data`).
#[cfg(desktop)]
pub fn resolve_desktop_portable_data_dir() -> PathBuf {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let base = detect_dev_workspace_root(exe_dir).unwrap_or_else(|| exe_dir.to_path_buf());
            return base.join("data");
        }
    }

    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("data")
}

#[cfg(desktop)]
fn detect_dev_workspace_root(exe_dir: &Path) -> Option<PathBuf> {
    // Expected dev layout: <repo>/src-tauri/target/{debug|release}
    let target_dir = exe_dir.parent()?;
    if target_dir.file_name()?.to_str()? != "target" {
        return None;
    }
    let src_tauri_dir = target_dir.parent()?;
    if !src_tauri_dir.join("tauri.conf.json").exists() {
        return None;
    }
    Some(
        src_tauri_dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| src_tauri_dir.to_path_buf()),
    )
}
