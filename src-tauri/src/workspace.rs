//! The directory the injector works in: imported mods, overlay, config, log.

use crate::console_user::ConsoleUser;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

#[derive(Clone)]
pub struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    /// Kept in the console user's Application Support rather than root's.
    /// Root's is mode `0750` and the game runs as the console user, so its
    /// redirected `fopen` would fail there and silently fall back to the stock
    /// WAD: the skin would never appear.
    pub fn open(app: &AppHandle) -> Self {
        let dir = ConsoleUser::current()
            .map(|user| {
                user.home
                    .join("Library")
                    .join("Application Support")
                    .join(&app.config().identifier)
            })
            .filter(|dir| dir.parent().is_some_and(|parent| parent.is_dir()))
            .or_else(|| app.path().app_data_dir().ok())
            .unwrap_or_else(std::env::temp_dir);
        Self::at(dir)
    }

    pub fn at(dir: PathBuf) -> Self {
        fs::create_dir_all(&dir).ok();
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn installed(&self) -> PathBuf {
        self.dir.join("installed")
    }

    pub fn overlay(&self) -> PathBuf {
        self.dir.join("overlay")
    }

    pub fn config(&self) -> PathBuf {
        self.dir.join("config")
    }

    pub fn clear(&self) {
        let _ = fs::remove_dir_all(self.installed());
        let _ = fs::remove_dir_all(self.overlay());
        let _ = fs::remove_file(self.config());
    }

    /// Append a line to the diagnostic log. Never fails: logging must not stop
    /// an apply.
    pub fn log(&self, message: impl AsRef<str>) {
        self.append("patcher-diagnostic.log", message.as_ref());
    }

    /// Append a line to the download log. Never fails, like `log`.
    pub fn log_download(&self, message: impl AsRef<str>) {
        self.append("download.log", message.as_ref());
    }

    fn append(&self, file_name: &str, message: &str) {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join(file_name))
        {
            writeln!(file, "{} {}", timestamp, message).ok();
        }
    }
}
