//! Where Refect keeps its settings, presets and caches on each platform.

use std::path::{Path, PathBuf};

const FOLDER_UNKNOWN: &str = "Could not find user configuration folder.";

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn refect_dir(windows: &str, xdg: &str, home: &str) -> Result<PathBuf, String> {
    let base = if cfg!(windows) {
        env_dir(windows)
    } else {
        env_dir(xdg).or_else(|| env_dir("HOME").map(|dir| dir.join(home)))
    };
    base.map(|dir| dir.join("refect")).ok_or_else(|| FOLDER_UNKNOWN.into())
}

/// `%APPDATA%\refect` on Windows; `$XDG_CONFIG_HOME/refect` or `~/.config/refect` elsewhere.
pub fn config_dir() -> Result<PathBuf, String> {
    refect_dir("APPDATA", "XDG_CONFIG_HOME", ".config")
}

/// `%LOCALAPPDATA%\refect` on Windows; `$XDG_CACHE_HOME/refect` or `~/.cache/refect` elsewhere.
pub fn cache_dir() -> Result<PathBuf, String> {
    refect_dir("LOCALAPPDATA", "XDG_CACHE_HOME", ".cache")
}

/// Replaces `path` in one step, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}
