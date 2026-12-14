//! Per-user locations for settings, themes, keymaps, and application data.
//!
//! macOS keeps these under `~/Library/Application Support/Omdb`, Windows under
//! `%APPDATA%\Omdb`, and Linux under `$XDG_DATA_HOME/Omdb` (usually
//! `~/.local/share/Omdb`). `OMDB_DATA_DIR` still overrides the database state.

use std::path::PathBuf;

/// `.../Omdb` under the platform's per-user data directory.
pub(crate) fn app_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|directory| directory.join("Omdb"))
}

pub(crate) fn settings_file() -> Option<PathBuf> {
    app_dir().map(|directory| directory.join("settings.json"))
}

pub(crate) fn keymap_file() -> Option<PathBuf> {
    app_dir().map(|directory| directory.join("keymap.json"))
}

pub(crate) fn themes_dir() -> Option<PathBuf> {
    app_dir().map(|directory| directory.join("themes"))
}

/// Where connections, query history, and MCP state live.
pub(crate) fn data_dir() -> PathBuf {
    if let Some(directory) = std::env::var_os("OMDB_DATA_DIR") {
        return PathBuf::from(directory);
    }
    app_dir()
        .map(|directory| directory.join("omdb-web"))
        .unwrap_or_else(|| PathBuf::from("."))
}