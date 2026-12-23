//! Per-user locations for settings, themes, keymaps, and application data.
//!
//! macOS keeps these under `~/Library/Application Support/Omdb`, Windows under
//! `%APPDATA%\Omdb`, and Linux under `$XDG_DATA_HOME/Omdb` (usually
//! `~/.local/share/Omdb`). `OMDB_DATA_DIR` still overrides the database state.

use std::path::PathBuf;

#[cfg(test)]
thread_local! {
    static TEST_APP_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn set_test_app_dir(dir: Option<PathBuf>) {
    TEST_APP_DIR.with(|slot| *slot.borrow_mut() = dir);
}

/// `.../Omdb` under the platform's per-user data directory.
pub(crate) fn app_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = TEST_APP_DIR.with(|slot| slot.borrow().clone()) {
        return Some(dir);
    }
    if let Some(dir) = std::env::var_os("OMDB_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    // Keep existing #[gpui::test] tests that only set OMDB_DATA_DIR from
    // overwriting the real user settings.json.
    #[cfg(test)]
    if let Some(dir) = std::env::var_os("OMDB_DATA_DIR") {
        return Some(PathBuf::from(dir));
    }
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