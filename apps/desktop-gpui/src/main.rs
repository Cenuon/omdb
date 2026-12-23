#![recursion_limit = "512"]
// Release builds on Windows are GUI applications: without this the linker
// leaves the console subsystem in place and a terminal window trails the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! omdb (Oh My Database) desktop, Rust + GPUI, styled with GPUI Kit.
//! Runs `omdb-core` inside this process; the same storage and connection
//! machinery as the Tauri build, without a localhost sidecar.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use rust_xlsxwriter::Workbook;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::date_picker::{
    DatePicker, DatePickerEvent, DatePickerState, DateTime,
};
use gpui_kit::component::color_picker::ColorPickerState;
use gpui_kit::component::time_field::{
    TimeField, TimeFieldEvent, TimeFieldState, TimePrecision,
};
use gpui_kit::component::input::{EditorState, Input, InputEditsEvent, InputEvent, InputState, Enter, IndentInline, MoveDown, MoveUp};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::Selectable;
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableEvent, TableState};
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, Icon, IconName, Sizable, TitleBar,
};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{resizable_panel, ElementExt, InteractiveElementExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnimationExt as _, Focusable};
use gpui_kit::{
    deferred, div, px, App, Context, Entity, FocusHandle, FontFeatures, FontWeight, Hsla,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, ScrollHandle,
    SharedString, Styled, Window, WindowOptions,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

gpui_kit::actions!(
    omdb,
    [
        RefreshConnections,
        CloseTab,
        Quit,
        NewQuery,
        RunQuery,
        OpenSettings,
        OpenKeymap,
        OpenThemeSettings,
        ConfirmTab,
        ConfirmEnter,
        SuggestUp,
        SuggestDown,
        UserAdminEdit,
        UserAdminCreate,
        UserAdminDuplicate,
        ToggleSidebar,
        NewConnection,
        OpenSqlFile,
        OpenImportWizard,
        ExportCsvAction,
        ExportJsonAction,
        ExportXlsxAction,
        ExportSqlAction,
        ExportMarkdownAction,
        StopQuery,
        NextTab,
        PrevTab,
        FocusSidebarSearch,
        Save,
        SaveSqlFileAs,
        FormatSql,
        ExplainQuery,
        OpenSchemaSync,
        OpenDataSync,
        OpenErDiagram,
        OpenDriversSettings,
        OpenMcpSettings,
        OpenMcpHistory,
        OpenQueryHistory,
        OpenQuickPalette,
        TogglePropsPanel,
        ToggleGridTypes,
        ToggleGridComments,
        ToggleEmptyDatabases,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        OpenAbout,
        CheckForUpdates,
        OpenChangelog,
        OpenDataFolder,
        OpenThemesFolder,
        OpenGitHubRepo,
        OpenGitHubIssues,
        HideApp,
        HideOtherApps,
        ShowAllApps,
        MinimizeWindow,
        ZoomWindow,
        ToggleFullscreen,
        BringAllToFront,
    ]
);

#[macro_use]
mod actions;
mod api;
mod approval;
mod backend;
mod connection_form;
mod connections;
mod dialect_ops;
mod er_model;
mod fonts;
mod grid;
mod keymap;
mod mcp;
mod menu;
mod paths;
mod redis_backend;
mod sql_completion;
mod sync_backend;
mod table_design;
mod theme;
mod ui;
mod views;

// One tooltip style, reachable from every module that does `use crate::*`.
pub(crate) use ui::strings::{tr, trf};
pub(crate) use ui::tooltip::{WithNativeTooltip as _, WithTooltip};

use grid::GridDelegate;
use ui::menu::app_menu;

use backend::API;
const ROW_LIMIT: usize = 1000;
/// Tables open one page at a time. A page of a wide table (large JSON/TEXT
/// columns) can be tens of megabytes even though the row count is small, so the
/// browser starts at 100 and lets the pager raise it deliberately.
const TABLE_PAGE_SIZE: usize = 100;

const GRID_ZOOM_LEVELS: &[(&str, f32)] = &[
    ("50%", 0.5),
    ("75%", 0.75),
    ("100%", 1.0),
    ("125%", 1.25),
    ("150%", 1.5),
    ("175%", 1.75),
    ("200%", 2.0),
    ("250%", 2.5),
    ("300%", 3.0),
    ("400%", 4.0),
    ("500%", 5.0),
];

const SUPPORTED_LANGUAGES: [(&str, &str); 6] = [
    ("system", "系统默认"),
    ("zh-CN", "简体中文"),
    ("en", "English"),
    ("ja", "日本語"),
    ("ru", "Русский"),
    ("ko", "한국어"),
];

/// The language to start in when nothing has been chosen: the system's own,
/// mapped onto the locales this app ships. Reading `AppleLanguages` is the only
/// answer that is right for a GUI process, whose `LANG` is whatever the shell
/// that launched it happened to export.
fn system_language() -> String {
    let raw = std::process::Command::new("defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .unwrap_or_default();
    let preferred = raw
        .lines()
        .map(|line| line.trim().trim_matches(|c| c == '"' || c == ',' || c == '(' || c == ')'))
        .find(|line| !line.is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var("LANG").ok());
    match preferred {
        Some(tag) => match_language(&tag),
        None => "en".to_string(),
    }
}

/// Map a BCP-47-ish tag onto a locale the app has strings for.
fn match_language(tag: &str) -> String {
    let tag = tag.replace('_', "-");
    let lower = tag.to_lowercase();
    let exact = SUPPORTED_LANGUAGES
        .iter()
        .find(|(code, _)| *code != "system" && code.eq_ignore_ascii_case(&tag));
    if let Some((code, _)) = exact {
        return (*code).to_string();
    }
    if lower.starts_with("zh") {
        return "zh-CN".to_string();
    }
    for code in ["en", "ja", "ru", "ko"] {
        if lower.starts_with(code) {
            return code.to_string();
        }
    }
    "en".to_string()
}

fn default_language() -> String {
    "system".to_string()
}

/// Turn the stored choice into the concrete locale the UI runs in.
fn resolved_language(choice: &str) -> String {
    if choice == "system" {
        system_language()
    } else if SUPPORTED_LANGUAGES.iter().any(|(code, _)| *code == choice) {
        choice.to_string()
    } else {
        system_language()
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct AppSettings {
    #[serde(default = "default_language")]
    language: String,
    #[serde(default)]
    theme: theme::ThemeChoice,
    /// The name of an imported theme, when the user picked one of those instead
    /// of one of the four built-in choices. Both are kept, so switching back to
    /// a choice does not forget which theme file they were using.
    #[serde(default)]
    theme_name: Option<String>,
    #[serde(default = "default_ui_font_family")]
    ui_font_family: String,
    #[serde(default = "default_ui_font_size")]
    ui_font_size: f32,
    #[serde(default = "default_data_font_family")]
    data_font_family: String,
    #[serde(default = "default_data_font_size")]
    data_font_size: f32,
    #[serde(default = "default_query_font_family")]
    query_font_family: String,
    #[serde(default = "default_query_font_size")]
    query_font_size: f32,
    /// Interface zoom, 1.0 = 100%. The three font sizes above stay as typed;
    /// this scales them and every rem-derived dimension together.
    #[serde(default = "default_ui_zoom")]
    ui_zoom: f32,
    /// Whether the data grid draws each column's type under its name.
    #[serde(default = "default_true")]
    grid_show_types: bool,
    /// Whether the data grid draws the column comment as a second line.
    #[serde(default = "default_true")]
    show_comments: bool,
    /// Data grid zoom, shared by every table and kept across restarts.
    #[serde(default = "default_grid_zoom")]
    grid_zoom: f32,
    /// Default connect timeout for new connections that inherit the global value.
    #[serde(default = "default_global_connect_timeout_secs")]
    global_connect_timeout_secs: u64,
    /// Default query timeout for new connections that inherit the global value.
    #[serde(default = "default_global_query_timeout_secs")]
    global_query_timeout_secs: u64,
    /// Last size of the main shell window, in logical pixels. Restored on the
    /// next launch; detached and auxiliary windows keep their own sizes.
    #[serde(default = "default_window_width")]
    window_width: f32,
    #[serde(default = "default_window_height")]
    window_height: f32,
    // ---- Extended preferences ----
    #[serde(default = "default_download_source")]
    pub(crate) download_source: String,
    #[serde(default = "default_proxy_mode")]
    pub(crate) proxy_mode: String,
    #[serde(default)]
    pub(crate) custom_proxy_url: String,
    #[serde(default = "default_true")]
    pub(crate) auto_check_updates: bool,
    #[serde(default = "default_update_channel")]
    pub(crate) update_channel: String,
    #[serde(default = "default_true")]
    pub(crate) confirm_close_dirty_tab: bool,
    #[serde(default = "default_table_page_size")]
    pub(crate) table_page_size: usize,
    #[serde(default = "default_grid_row_density")]
    pub(crate) grid_row_density: String,
    #[serde(default)]
    pub(crate) grid_stripe: bool,
    #[serde(default = "default_null_display_text")]
    pub(crate) null_display_text: String,
    #[serde(default)]
    pub(crate) show_empty_databases_default: bool,
    #[serde(default = "default_editor_tab_size")]
    pub(crate) editor_tab_size: usize,
    #[serde(default)]
    pub(crate) editor_soft_wrap: bool,
    #[serde(default = "default_true")]
    pub(crate) editor_line_numbers: bool,
    #[serde(default = "default_true")]
    pub(crate) editor_auto_complete: bool,
    #[serde(default = "default_query_run_mode")]
    pub(crate) query_run_mode: String,
    #[serde(default = "default_true")]
    pub(crate) confirm_dangerous_sql: bool,
    #[serde(default)]
    pub(crate) preview_sql_before_save: bool,
    #[serde(default = "default_export_max_rows")]
    pub(crate) export_max_rows: usize,
    #[serde(default = "default_csv_delimiter")]
    pub(crate) csv_delimiter: String,
    #[serde(default = "default_true")]
    pub(crate) csv_include_bom: bool,
    #[serde(default = "default_true")]
    pub(crate) csv_include_headers: bool,
    #[serde(default)]
    pub(crate) csv_null_text: String,
    #[serde(default = "default_true")]
    pub(crate) connection_keepalive_enabled: bool,
    #[serde(default = "default_connection_keepalive_secs")]
    pub(crate) connection_keepalive_secs: u64,
    #[serde(default = "default_ssh_connect_timeout_secs")]
    pub(crate) ssh_connect_timeout_secs: u64,
    #[serde(default = "default_true")]
    pub(crate) skip_empty_db_probe_non_sql: bool,
}

fn default_download_source() -> String {
    "official".to_string()
}

fn default_proxy_mode() -> String {
    "system".to_string()
}

fn default_update_channel() -> String {
    "stable".to_string()
}

fn default_table_page_size() -> usize {
    TABLE_PAGE_SIZE
}

fn default_grid_row_density() -> String {
    "normal".to_string()
}

fn default_null_display_text() -> String {
    "NULL".to_string()
}

fn default_editor_tab_size() -> usize {
    4
}

fn default_query_run_mode() -> String {
    "current".to_string()
}

fn default_export_max_rows() -> usize {
    EXPORT_MAX_ROWS
}

fn default_csv_delimiter() -> String {
    ",".to_string()
}

fn default_connection_keepalive_secs() -> u64 {
    60
}

fn default_ssh_connect_timeout_secs() -> u64 {
    15
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: default_language(),
            theme: theme::ThemeChoice::default(),
            theme_name: None,
            ui_font_family: default_ui_font_family(),
            ui_font_size: default_ui_font_size(),
            data_font_family: default_data_font_family(),
            data_font_size: default_data_font_size(),
            query_font_family: default_query_font_family(),
            query_font_size: default_query_font_size(),
            ui_zoom: default_ui_zoom(),
            grid_show_types: true,
            show_comments: true,
            grid_zoom: 1.0,
            global_connect_timeout_secs: default_global_connect_timeout_secs(),
            global_query_timeout_secs: default_global_query_timeout_secs(),
            window_width: default_window_width(),
            window_height: default_window_height(),
            download_source: default_download_source(),
            proxy_mode: default_proxy_mode(),
            custom_proxy_url: String::new(),
            auto_check_updates: true,
            update_channel: default_update_channel(),
            confirm_close_dirty_tab: true,
            table_page_size: default_table_page_size(),
            grid_row_density: default_grid_row_density(),
            grid_stripe: false,
            null_display_text: default_null_display_text(),
            show_empty_databases_default: false,
            editor_tab_size: default_editor_tab_size(),
            editor_soft_wrap: false,
            editor_line_numbers: true,
            editor_auto_complete: true,
            query_run_mode: default_query_run_mode(),
            confirm_dangerous_sql: true,
            preview_sql_before_save: false,
            export_max_rows: default_export_max_rows(),
            csv_delimiter: default_csv_delimiter(),
            csv_include_bom: true,
            csv_include_headers: true,
            csv_null_text: String::new(),
            connection_keepalive_enabled: true,
            connection_keepalive_secs: default_connection_keepalive_secs(),
            ssh_connect_timeout_secs: default_ssh_connect_timeout_secs(),
            skip_empty_db_probe_non_sql: true,
        }
    }
}

fn default_global_connect_timeout_secs() -> u64 {
    10
}

fn default_global_query_timeout_secs() -> u64 {
    30
}

fn default_window_width() -> f32 {
    1440.0
}

fn default_window_height() -> f32 {
    900.0
}

fn default_true() -> bool {
    true
}

fn default_grid_zoom() -> f32 {
    1.0
}

fn default_ui_zoom() -> f32 {
    1.0
}

fn default_ui_font_family() -> String {
    fonts::DEFAULT_UI_FAMILY.to_string()
}

fn default_data_font_family() -> String {
    fonts::DEFAULT_DATA_FAMILY.to_string()
}

fn default_query_font_family() -> String {
    fonts::DEFAULT_QUERY_FAMILY.to_string()
}

fn default_ui_font_size() -> f32 {
    fonts::DEFAULT_UI_SIZE
}

fn default_data_font_size() -> f32 {
    fonts::DEFAULT_DATA_SIZE
}

fn default_query_font_size() -> f32 {
    fonts::DEFAULT_QUERY_SIZE
}

impl AppSettings {
    fn fonts(&self) -> fonts::Fonts {
        fonts::Fonts {
            ui_family: self.ui_font_family.clone().into(),
            ui_size: self.ui_font_size,
            data_family: self.data_font_family.clone().into(),
            data_size: self.data_font_size,
            query_family: self.query_font_family.clone().into(),
            query_size: self.query_font_size,
            ui_zoom: self.ui_zoom,
        }
        .sanitized()
    }
}

fn settings_path() -> Option<PathBuf> {
    crate::paths::settings_file()
}

pub(crate) fn load_settings() -> AppSettings {
    let fallback = AppSettings::default();
    let Some(text) = settings_path().and_then(|path| std::fs::read_to_string(path).ok()) else {
        return fallback;
    };
    let mut settings: AppSettings = serde_json::from_str(&text).unwrap_or(fallback);
    // The built-in palettes used to be called "DBDelve …"; a saved name from
    // then is rewritten now that lookups use the Omdb spelling.
    if let Some(name) = settings.theme_name.as_deref() {
        if theme::find(name).is_none() {
            let renamed = theme::canonical_name(name);
            if theme::find(&renamed).is_some() {
                settings.theme_name = Some(renamed);
            }
        }
    }
    if SUPPORTED_LANGUAGES
        .iter()
        .any(|(code, _)| *code == settings.language)
    {
        settings
    } else {
        AppSettings {
            language: "system".to_string(),
            ..settings
        }
    }
}

fn load_language() -> String {
    resolved_language(&load_settings().language)
}

pub(crate) fn apply_network_settings(settings: &AppSettings) {
    let mode = match settings.proxy_mode.as_str() {
        "direct" => omdb_core::ProxyMode::Direct,
        "custom" => omdb_core::ProxyMode::Custom,
        _ => omdb_core::ProxyMode::System,
    };
    let custom = (!settings.custom_proxy_url.trim().is_empty())
        .then(|| settings.custom_proxy_url.trim().to_string());
    omdb_core::set_proxy_override(mode, custom);
}

pub(crate) fn configured_download_source() -> omdb_core::DownloadSource {
    if load_settings().download_source == "cnb" {
        omdb_core::DownloadSource::Cnb
    } else {
        omdb_core::DownloadSource::Official
    }
}

pub(crate) fn configured_update_channel() -> omdb_core::update::UpdateChannel {
    if load_settings().update_channel == "beta" {
        omdb_core::update::UpdateChannel::Beta
    } else {
        omdb_core::update::UpdateChannel::Stable
    }
}

pub(crate) fn grid_density_multiplier(density: &str) -> f32 {
    match density {
        "compact" => 0.85,
        "comfortable" => 1.22,
        _ => 1.0,
    }
}

pub(crate) fn update_settings(mutate: impl FnOnce(&mut AppSettings)) -> AppSettings {
    let mut settings = load_settings();
    mutate(&mut settings);
    apply_network_settings(&settings);
    if let Some(path) = settings_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, serde_json::to_string_pretty(&settings).unwrap_or_default());
    }
    settings
}

fn save_settings(
    language: &str,
    theme: theme::ThemeChoice,
    theme_name: Option<&str>,
    fonts: &fonts::Fonts,
    grid_show_types: bool,
    show_comments: bool,
    grid_zoom: f32,
) {
    update_settings(|settings| {
        settings.language = language.to_string();
        settings.theme = theme;
        settings.theme_name = theme_name.map(str::to_string);
        settings.ui_font_family = fonts.ui_family.to_string();
        settings.ui_font_size = fonts.ui_size;
        settings.data_font_family = fonts.data_family.to_string();
        settings.data_font_size = fonts.data_size;
        settings.query_font_family = fonts.query_family.to_string();
        settings.query_font_size = fonts.query_size;
        settings.ui_zoom = fonts.ui_zoom;
        settings.grid_show_types = grid_show_types;
        settings.show_comments = show_comments;
        settings.grid_zoom = grid_zoom;
    });
}

fn save_global_timeouts(connect_timeout_secs: u64, query_timeout_secs: u64) {
    update_settings(|settings| {
        settings.global_connect_timeout_secs = connect_timeout_secs;
        settings.global_query_timeout_secs = query_timeout_secs;
    });
}

/// Persist the main window's size without touching the rest of the settings.
/// Resize and close handlers call this, so it updates the existing JSON in
/// place instead of writing a full settings document.
pub(crate) fn save_window_size(width: f32, height: f32) {
    if valid_window_size(width, height).is_none() {
        return;
    }
    let Some(path) = settings_path() else {
        return;
    };
    let mut value: serde_json::Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}));
    value["window_width"] = json!(width);
    value["window_height"] = json!(height);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, serde_json::to_string_pretty(&value).unwrap_or_default());
}

fn date_picker_format(language: &str, with_time: bool) -> String {
    let date = match language {
        "en" => "%m/%d/%Y",
        "pt-BR" | "it" => "%d/%m/%Y",
        "ru" => "%d.%m.%Y",
        _ => "%Y-%m-%d",
    };
    if with_time {
        format!("{date} %H:%M:%S")
    } else {
        date.to_string()
    }
}

/// Upper bound for a whole-table export; the backend keeps the rest of the
/// table out of the response.
const EXPORT_MAX_ROWS: usize = 1_000_000;

// ---------------------------------------------------------------- backend

fn get_json(url: &str) -> Result<serde_json::Value, String> {
    crate::backend::get(url)
}

fn post_json(url: &str, payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    crate::backend::post(url, payload)
}

/// A connection cleanup can outlive the request that triggered it: while the
/// previous transport is being retired, the next preparation is rejected with
/// "the connection is being cleaned up". That window closes by itself, so a
/// freshly opened tab retries instead of freezing the one-off error into its
/// empty state.
const TRANSIENT_RETRY_DELAYS_MS: [u64; 5] = [80, 160, 320, 640, 1000];

fn is_transient_transport_error(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    [
        "is being cleaned up",
        "wait before preparing its transport",
        "cleanup is still in progress",
        "transport operation is still in progress",
        "superseded before pool publication",
    ]
    .iter()
    .any(|needle| message.contains(needle))
}

/// Retries only the cleanup races above. Reads are safe to repeat; callers must
/// not wrap statements that mutate data.
fn retry_transient<T>(mut call: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    for delay in TRANSIENT_RETRY_DELAYS_MS {
        match call() {
            Ok(value) => return Ok(value),
            Err(error) if is_transient_transport_error(&error) => {
                std::thread::sleep(Duration::from_millis(delay));
            }
            Err(error) => return Err(error),
        }
    }
    call()
}

fn test_connection_config(config: &serde_json::Value) -> Result<String, String> {
    let value = post_json(
        &format!("{API}/api/connection/test"),
        &json!({ "config": config }),
    )?;
    Ok(value
        .as_str()
        .map(str::to_string)
        .or_else(|| value.get("message").and_then(|message| message.as_str()).map(str::to_string))
        .unwrap_or_else(|| tr("连接成功").to_string()))
}

fn save_connection_config(config: &serde_json::Value) -> Result<(), String> {
    post_json(
        &format!("{API}/api/connection/save"),
        &json!({ "configs": [config], "removedIds": [] }),
    )?;
    Ok(())
}

#[derive(Clone)]
struct FilterDividerDrag;

impl Render for FilterDividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[derive(Clone)]
struct PropsDividerDrag;

impl Render for PropsDividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The users drawer's resize handle, kept apart from the inspector's so a
/// drag started on one is never answered by the other.
#[derive(Clone)]
struct UserAdminDividerDrag;

impl Render for UserAdminDividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[derive(Clone)]
struct QueryDividerDrag;

impl Render for QueryDividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[derive(Clone)]
struct SidebarDividerDrag;

impl Render for SidebarDividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Normalized database name used by the conservative fallback checks. Mirrors
/// `omdb_core::production_safety`'s normalization (trim, strip identifier
/// quoting, lowercase) so a fallback never widens another path's match.
pub(crate) fn normalize_production_database_name(value: &str) -> String {
    value
        .trim()
        .trim_matches(|ch| matches!(ch, '`' | '"' | '[' | ']'))
        .to_ascii_lowercase()
}

/// Connection-wide or selected-database production semantics shared by the
/// fallback paths (desktop `Connection` and sync connection items).
pub(crate) fn production_database_matches(
    is_production: bool,
    production_databases: &[String],
    database: &str,
) -> bool {
    is_production
        || (!database.trim().is_empty()
            && production_databases.iter().any(|name| {
                normalize_production_database_name(name)
                    == normalize_production_database_name(database)
            }))
}

/// Resolve the connection form's production triad into the canonical stored
/// contract. `selected` with an empty list is a validation error: neither
/// broadening to all databases nor silently disabling protection is safe.
pub(crate) fn resolve_production_settings(
    enabled: bool,
    scope: &str,
    databases_value: &str,
) -> Result<(bool, Vec<String>), &'static str> {
    if !enabled {
        return Ok((false, Vec::new()));
    }
    if scope == "selected" {
        let databases: Vec<String> = databases_value
            .split([',', '\n'])
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect();
        if databases.is_empty() {
            return Err("请至少选择一个生产数据库，或将保护范围改为全部数据库");
        }
        Ok((false, databases))
    } else {
        Ok((true, Vec::new()))
    }
}

/// Heightened warning copy for destructive confirmations that target a
/// production database (uses the shared canonical production check).
pub(crate) fn production_confirm_warning(connection: &Connection, database: &str) -> Option<String> {
    connection.is_production_database(database).then(|| {
        trf(
            "警告：目标数据库「{database}」位于生产环境（连接「{connection}」）。此操作会立即影响生产数据，请确认后再继续。",
            &[
                ("database", database.to_string()),
                ("connection", connection.name.clone()),
            ],
        )
    })
}

#[derive(Debug, Clone, Deserialize)]
struct Connection {
    id: String,
    name: String,
    db_type: String,
    #[serde(default)]
    driver_profile: Option<String>,
    #[serde(default)]
    default_schema: Option<String>,
    /// The complete backend config, flattened so edits, colors and duplicated
    /// connections round-trip every field the generic dialog does not edit.
    #[serde(flatten)]
    config: serde_json::Value,
}

impl Connection {
    fn full_config(&self) -> serde_json::Value {
        let mut config = self.config.clone();
        if !config.is_object() {
            config = json!({});
        }
        config["id"] = json!(self.id);
        config["name"] = json!(self.name);
        config["db_type"] = json!(self.db_type);
        if let Some(profile) = &self.driver_profile {
            config["driver_profile"] = json!(profile);
        }
        if let Some(schema) = &self.default_schema {
            config["default_schema"] = json!(schema);
        }
        config
    }

    /// The connection as the typed core config, when the stored JSON is complete.
    /// Helpers below delegate to `omdb_core::production_safety` so the desktop
    /// and the shared core cannot disagree about what "production" means.
    fn core_config(&self) -> Option<omdb_core::models::connection::ConnectionConfig> {
        serde_json::from_value(self.full_config()).ok()
    }

    fn raw_production_flags(&self) -> (bool, Vec<String>) {
        let is_production = self
            .config
            .get("is_production")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let production_databases = self
            .config
            .get("production_databases")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        (is_production, production_databases)
    }

    pub(crate) fn is_read_only(&self) -> bool {
        self.config
            .get("read_only")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    /// Whether the connection carries any production marker (connection-wide or
    /// for selected databases).
    pub(crate) fn has_production_protection(&self) -> bool {
        let (is_production, production_databases) = self.raw_production_flags();
        is_production || !production_databases.is_empty()
    }

    /// Canonical production check. Falls back to the raw flags only when the
    /// typed config cannot be deserialized, matching the core's normalization
    /// and its connection-wide semantics conservatively.
    pub(crate) fn is_production_database(&self, database: &str) -> bool {
        if let Some(config) = self.core_config() {
            return omdb_core::production_safety::is_production_database(&config, database);
        }
        let (is_production, production_databases) = self.raw_production_flags();
        production_database_matches(is_production, &production_databases, database)
    }

    /// Canonical check for a non-read SQL statement, including cross-database
    /// references and conservative uncertainty.
    pub(crate) fn targets_production_sql(&self, active_database: &str, sql: &str) -> bool {
        if let Some(config) = self.core_config() {
            return omdb_core::production_safety::targets_production_database(
                &config,
                active_database,
                sql,
            );
        }
        let (is_production, production_databases) = self.raw_production_flags();
        if is_production {
            return true;
        }
        if production_databases.is_empty() {
            return false;
        }
        // The core cannot classify the target without a typed config, so an
        // existing selected-database protection stays conservative.
        true
    }

    /// Presentation-only scope for the sidebar `PROD` badge. Never affects
    /// production safety enforcement.
    pub(crate) fn production_badge_scope(&self) -> &'static str {
        match self
            .config
            .get("production_badge_scope")
            .and_then(serde_json::Value::as_str)
        {
            Some("connection") => "connection",
            Some("table") => "table",
            _ => "database",
        }
    }

    fn color(&self) -> Option<&str> {
        self.config
            .get("color")
            .and_then(serde_json::Value::as_str)
            .filter(|color| !color.trim().is_empty())
    }

    /// Dialect identifier quoting (the server has an endpoint for this, but the
    /// convention below matches it for every backend we support).
    fn quote(&self, name: &str) -> String {
        match self.db_type.as_str() {
            "mysql" | "goldendb" | "databend" => format!("`{}`", name.replace('`', "``")),
            "sqlserver" => format!("[{}]", name.replace(']', "]]")),
            _ => format!("\"{}\"", name.replace('"', "\"\"")),
        }
    }

    fn database_type(&self) -> Option<omdb_core::models::connection::DatabaseType> {
        omdb_core::models::connection::DatabaseType::ALL
            .iter()
            .copied()
            .find(|kind| kind.as_str().eq_ignore_ascii_case(&self.db_type))
    }

    fn server_version(&self) -> Option<String> {
        self.config
            .get("database_info")
            .and_then(|info| info.get("product_version"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    }

    fn props_capabilities(&self) -> PropsCapabilities {
        let spec = connection_type_for_config(&self.full_config());
        match spec.key {
            "elasticsearch" | "easysearch" => PropsCapabilities::search(PropsDefinitionLabel::MappingAndSettings),
            "meilisearch" | "solr" => PropsCapabilities::search(PropsDefinitionLabel::IndexSettings),
            "mongodb" => PropsCapabilities::indexed_definition(
                PropsDefinitionLabel::CollectionInfo,
                true,
            ),
            "dynamodb" => PropsCapabilities::indexed_definition(
                PropsDefinitionLabel::TableDetails,
                true,
            ),
            "cassandra" => PropsCapabilities::indexed_definition(
                PropsDefinitionLabel::Ddl,
                false,
            ),
            "couchdb" => PropsCapabilities::FIELDS_ONLY,
            "hbase" => PropsCapabilities {
                ddl: true,
                columns: true,
                indexes: false,
                foreign_keys: false,
                triggers: false,
                definition_is_json: true,
                definition_label: PropsDefinitionLabel::ColumnFamilyLayout,
                fields_label: PropsFieldsLabel::ColumnFamilies,
            },
            "qdrant" | "milvus" | "weaviate" | "chromadb" => PropsCapabilities {
                ddl: true,
                columns: true,
                indexes: false,
                foreign_keys: false,
                triggers: false,
                definition_is_json: true,
                definition_label: PropsDefinitionLabel::CollectionInfo,
                fields_label: PropsFieldsLabel::Fields,
            },
            "neo4j" | "nebula" => PropsCapabilities {
                ddl: false,
                columns: true,
                indexes: false,
                foreign_keys: false,
                triggers: false,
                definition_is_json: false,
                definition_label: PropsDefinitionLabel::Ddl,
                fields_label: PropsFieldsLabel::Attributes,
            },
            "salesforce" => PropsCapabilities {
                ddl: true,
                columns: true,
                indexes: false,
                foreign_keys: false,
                triggers: false,
                definition_is_json: true,
                definition_label: PropsDefinitionLabel::ObjectDefinition,
                fields_label: PropsFieldsLabel::Fields,
            },
            "mq" | "kafka" | "rocketmq" | "rabbitmq" | "mqtt" => PropsCapabilities {
                ddl: true,
                columns: true,
                indexes: false,
                foreign_keys: false,
                triggers: false,
                definition_is_json: true,
                definition_label: PropsDefinitionLabel::TopicStats,
                fields_label: PropsFieldsLabel::Attributes,
            },
            "etcd" | "zookeeper" | "nacos" | "consul" => PropsCapabilities {
                ddl: true,
                columns: true,
                indexes: false,
                foreign_keys: false,
                triggers: false,
                definition_is_json: true,
                definition_label: PropsDefinitionLabel::ObjectOverview,
                fields_label: PropsFieldsLabel::Attributes,
            },
            "manticoresearch" => PropsCapabilities::DEFINITION_AND_FIELDS,
            _ => match spec.category {
                DatabaseCategory::Sql | DatabaseCategory::Domestic | DatabaseCategory::Lightweight => {
                    PropsCapabilities::RELATIONAL
                }
                DatabaseCategory::Analytics => match spec.key {
                    "saphana" | "teradata" | "vertica" | "exasol" | "cloudberry" => {
                        PropsCapabilities::RELATIONAL
                    }
                    _ => PropsCapabilities::ANALYTICS,
                },
                DatabaseCategory::Timeseries => PropsCapabilities::DEFINITION_AND_FIELDS,
                _ => PropsCapabilities::FIELDS_ONLY,
            },
        }
    }

    fn uses_structured_table_data(&self) -> bool {
        matches!(
            self.db_type.to_ascii_lowercase().as_str(),
            "mongodb"
                | "dynamodb"
                | "elasticsearch"
                | "easysearch"
                | "solr"
                | "couchdb"
                | "meilisearch"
                | "hbase"
                | "qdrant"
                | "milvus"
                | "weaviate"
                | "chromadb"
                | "mq"
                | "nacos"
                | "consul"
                | "mqtt"
                | "etcd"
                | "zookeeper"
        )
    }

    fn supports_table_last_page(&self, database: &str) -> bool {
        if self.uses_structured_table_data() {
            return match self.db_type.to_ascii_lowercase().as_str() {
                "mongodb" | "elasticsearch" | "easysearch" | "solr" | "couchdb"
                | "meilisearch" | "nacos" => true,
                "consul" => database == "services",
                _ => false,
            };
        }
        let db_type = self.database_type();
        if matches!(
            db_type,
            Some(
                omdb_core::models::connection::DatabaseType::VictoriaMetrics
                    | omdb_core::models::connection::DatabaseType::InfluxDb
            )
        ) {
            return false;
        }
        !matches!(
            omdb_core::sql_dialect::table_pagination_strategy(db_type),
            omdb_core::sql_dialect::TablePaginationStrategy::AgentMaxRows
                | omdb_core::sql_dialect::TablePaginationStrategy::Unbounded
        )
    }

    fn supports_inline_table_edit(&self) -> bool {
        if self.is_read_only() {
            return false;
        }
        let spec = connection_type_for_config(&self.full_config());
        !self.uses_structured_table_data()
            && !matches!(
                spec.category,
                DatabaseCategory::Document
                    | DatabaseCategory::GraphAi
                    | DatabaseCategory::MessageQueue
                    | DatabaseCategory::RegistryConfig
            )
            && spec.key != "salesforce"
            && !matches!(spec.key, "victoriametrics" | "influxdb" | "influxdb3")
    }

    fn skip_empty_database_probe(&self) -> bool {
        if self.db_type.eq_ignore_ascii_case("redis") {
            return true;
        }
        load_settings().skip_empty_db_probe_non_sql
            && matches!(
                self.db_type.to_ascii_lowercase().as_str(),
                "mq" | "mqtt"
                    | "etcd"
                    | "zookeeper"
                    | "nacos"
                    | "consul"
                    | "victoriametrics"
                    | "salesforce"
            )
    }

    fn sidebar_object_group_label(&self) -> &'static str {
        let spec = connection_type_for_config(&self.full_config());
        match spec.key {
            "mq" | "kafka" | "rocketmq" | "rabbitmq" | "mqtt" => "TOPICS",
            "mongodb" | "couchdb" | "qdrant" | "milvus" | "weaviate" | "chromadb" => "COLLECTIONS",
            "elasticsearch" | "easysearch" | "meilisearch" | "solr" => "INDEXES",
            "etcd" | "zookeeper" => "KEYS",
            "nacos" | "consul" | "salesforce" => "OBJECTS",
            "neo4j" | "nebula" => "LABELS",
            _ => "TABLES",
        }
    }
}

fn preferred_schema_candidates(connection: &Connection) -> &'static [&'static str] {
    match connection.db_type.to_ascii_lowercase().as_str() {
        "postgres" | "cockroachdb" | "redshift" | "kingbase" | "opengauss" | "gaussdb"
        | "highgo" | "vastbase" | "uxdb" => &["public"],
        "sqlserver" => &["dbo"],
        "sqlite" | "duckdb" | "turso" | "rqlite" | "cloudflare-d1" | "access" | "h2" => &["main"],
        "mq" | "mqtt" | "etcd" | "zookeeper" | "nacos" | "consul" => &["default", "public"],
        _ => &[],
    }
}

fn is_system_schema(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "information_schema" | "pg_catalog" | "pg_toast" | "sys" | "performance_schema" | "mysql"
    )
}

fn pick_preferred_schema(connection: &Connection, schemas: &[String]) -> Option<String> {
    if let Some(default) = connection
        .default_schema
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if let Some(found) = schemas.iter().find(|item| item.eq_ignore_ascii_case(default)) {
            return Some(found.clone());
        }
        return Some(default.to_string());
    }
    for candidate in preferred_schema_candidates(connection) {
        if let Some(found) = schemas.iter().find(|item| item.eq_ignore_ascii_case(candidate)) {
            return Some(found.clone());
        }
    }
    schemas
        .iter()
        .find(|item| !is_system_schema(item))
        .or_else(|| schemas.first())
        .cloned()
}

fn order_schemas_with_preferred(connection: &Connection, mut schemas: Vec<String>) -> Vec<String> {
    if let Some(preferred) = pick_preferred_schema(connection, &schemas) {
        if let Some(position) = schemas.iter().position(|item| item == &preferred) {
            let item = schemas.remove(position);
            schemas.insert(0, item);
        } else {
            schemas.insert(0, preferred);
        }
    }
    schemas
}

fn connection_color_value(value: &str) -> Option<Hsla> {
    if value.eq_ignore_ascii_case("rainbow") {
        return None;
    }
    let hex = value.trim().trim_start_matches('#');
    if hex.len() != 6 && hex.len() != 8 {
        return None;
    }
    let rgb = u32::from_str_radix(&hex[..6], 16).ok()?;
    Some(gpui_kit::rgb(rgb).into())
}

fn connection_type_for_config(config: &serde_json::Value) -> DatabaseTypeSpec {
    let profile = config
        .get("driver_profile")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let db_type = config
        .get("db_type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if db_type == "oceanbase-oracle" {
        return database_type("oceanbase");
    }
    if matches!(db_type, "gbase8s" | "gbase8c") {
        return database_type("gbase");
    }
    if db_type == "transwarp" {
        return database_type("transwarp-inceptor");
    }
    if db_type == "dameng" && profile == "dameng-custom" {
        return database_type("dm");
    }
    if db_type == "gaussdb" && profile == "gaussdb-m" {
        return database_type("gaussdb");
    }
    if db_type == "mq" {
        let system_kind = config
            .get("external_config")
            .and_then(|ext| ext.get("systemKind"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or(profile);
        return match system_kind {
            "kafka" => database_type("kafka"),
            "rocketmq" => database_type("rocketmq"),
            "rabbitmq" => database_type("rabbitmq"),
            _ => database_type("mq"),
        };
    }
    DATABASE_TYPES
        .iter()
        .find(|spec| !profile.is_empty() && spec.key == profile)
        .or_else(|| DATABASE_TYPES.iter().find(|spec| spec.key == db_type))
        .or_else(|| DATABASE_TYPES.iter().find(|spec| spec.db_type == db_type))
        .copied()
        .unwrap_or(DATABASE_TYPES[0])
}

fn fetch_connections() -> Result<Vec<Connection>, String> {
    let value = get_json(&format!("{API}/api/connection/list"))?;
    serde_json::from_value(value).map_err(|error| error.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpdateLevel {
    Patch,
    Minor,
    Major,
}

#[derive(Clone)]
pub(crate) struct UpdateInfo {
    pub(crate) version: String,
    pub(crate) level: UpdateLevel,
}

impl UpdateLevel {
    pub(crate) fn color(self, colors: gpui_kit::component::ThemeColor) -> Hsla {
        match self {
            UpdateLevel::Patch => colors.info,
            UpdateLevel::Minor => colors.warning,
            UpdateLevel::Major => colors.danger,
        }
    }
}

fn parse_version(text: &str) -> (u32, u32, u32) {
    let Some(start) = text.find(|c: char| c.is_ascii_digit()) else {
        return (0, 0, 0);
    };
    let digits: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let mut parts = digits.split('.').filter_map(|part| part.parse::<u32>().ok());
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub(crate) fn compare_versions(current: &str, latest: &str) -> Option<UpdateLevel> {
    let (current_major, current_minor, current_patch) = parse_version(current);
    let (latest_major, latest_minor, latest_patch) = parse_version(latest);
    if latest_major > current_major {
        Some(UpdateLevel::Major)
    } else if latest_major == current_major && latest_minor > current_minor {
        Some(UpdateLevel::Minor)
    } else if latest_major == current_major
        && latest_minor == current_minor
        && latest_patch > current_patch
    {
        Some(UpdateLevel::Patch)
    } else {
        None
    }
}

/// JSON `null` is not a missing field: the server can report an absent name,
/// type, comment or flag as null, and the schema structs must treat that as
/// the empty value instead of failing the whole column list.
fn string_or_default<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

fn bool_or_default<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<bool>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ColumnMeta {
    #[serde(default, deserialize_with = "string_or_default")]
    name: String,
    #[serde(default, deserialize_with = "string_or_default")]
    data_type: String,
    #[serde(default, deserialize_with = "string_or_default")]
    comment: String,
    #[serde(default, deserialize_with = "bool_or_default")]
    is_primary_key: bool,
    /// `None` when the server did not report nullability (metadata unknown);
    /// `Some(false)` is a known `NOT NULL` column.
    #[serde(default)]
    is_nullable: Option<bool>,
    #[serde(default)]
    column_default: Option<String>,
    #[serde(default)]
    extra: Option<String>,
}

fn fetch_columns(
    connection_id: &str,
    database: &str,
    schema: &str,
    table: &str,
) -> Result<Vec<ColumnMeta>, String> {
    let value = get_json(&format!(
        "{API}/api/schema/columns?connection_id={}&database={}&schema={}&table={}",
        encode(connection_id),
        encode(database),
        encode(schema),
        encode(table)
    ))?;
    serde_json::from_value(value).map_err(|error| error.to_string())
}

fn fetch_table_props(
    connection_id: &str,
    database: &str,
    schema: &str,
    table: &str,
    capabilities: PropsCapabilities,
) -> Result<TableProps, String> {
    let query = format!(
        "connection_id={}&database={}&schema={}&table={}",
        encode(connection_id),
        encode(database),
        encode(schema),
        encode(table)
    );
    let mut props = TableProps::default();
    if capabilities.ddl {
        let endpoint = if capabilities.definition_is_json {
            "object-definition"
        } else {
            "ddl"
        };
        match get_json(&format!("{API}/api/schema/{endpoint}?{query}")) {
            Ok(value) => props.ddl = value.as_str().unwrap_or_default().to_string(),
            Err(error) => props.ddl_error = Some(error),
        }
    }
    if capabilities.columns {
        match fetch_columns(connection_id, database, schema, table) {
            Ok(columns) => props.columns = columns,
            Err(error) => props.columns_error = Some(error),
        }
    }
    if capabilities.indexes {
        match get_json(&format!("{API}/api/schema/indexes?{query}")) {
            Ok(value) => props.indexes = serde_json::from_value(value).unwrap_or_default(),
            Err(error) => props.indexes_error = Some(error),
        }
    }
    if capabilities.foreign_keys {
        match get_json(&format!("{API}/api/schema/foreign-keys?{query}")) {
            Ok(value) => props.foreign_keys = serde_json::from_value(value).unwrap_or_default(),
            Err(error) => props.foreign_keys_error = Some(error),
        }
    }
    if capabilities.triggers {
        match get_json(&format!("{API}/api/schema/triggers?{query}")) {
            Ok(value) => props.triggers = serde_json::from_value(value).unwrap_or_default(),
            Err(error) => props.triggers_error = Some(error),
        }
    }
    Ok(props)
}

fn parse_database_names(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").and_then(|name| name.as_str()))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_databases_with_counts(value: &serde_json::Value) -> (Vec<String>, Vec<(String, Option<u64>)>) {
    let mut names = Vec::new();
    let mut counts = Vec::new();
    if let Some(items) = value.as_array() {
        for item in items {
            let Some(name) = item.get("name").and_then(|name| name.as_str()) else {
                continue;
            };
            let keys = item.get("keys").and_then(|value| value.as_u64());
            names.push(name.to_string());
            counts.push((name.to_string(), keys));
        }
    }
    (names, counts)
}

fn fetch_databases(connection_id: &str) -> Result<Vec<String>, String> {
    let value = retry_transient(|| {
        get_json(&format!(
            "{API}/api/schema/databases?connection_id={}",
            encode(connection_id)
        ))
    })?;
    Ok(parse_database_names(&value))
}

fn fetch_databases_with_counts(
    connection_id: &str,
) -> Result<(Vec<String>, Vec<(String, Option<u64>)>), String> {
    let value = retry_transient(|| {
        get_json(&format!(
            "{API}/api/schema/databases?connection_id={}",
            encode(connection_id)
        ))
    })?;
    Ok(parse_databases_with_counts(&value))
}

/// Lists databases for a connection that has not been saved yet, by probing
/// the form's current config in the backend under a temporary id.
fn fetch_draft_databases(config: serde_json::Value) -> Result<Vec<String>, String> {
    let value = retry_transient(|| {
        post_json(
            &format!("{API}/api/schema/databases/draft"),
            &json!({ "config": config.clone() }),
        )
    })?;
    Ok(parse_database_names(&value))
}

fn fetch_schemas(connection_id: &str, database: &str) -> Result<Vec<String>, String> {
    let value = retry_transient(|| {
        get_json(&format!(
            "{API}/api/schema/schemas?connection_id={}&database={}",
            encode(connection_id),
            encode(database)
        ))
    })?;
    Ok(value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default())
}

fn fetch_tables(connection_id: &str, database: &str, schema: &str) -> Result<Vec<String>, String> {
    let value = retry_transient(|| {
        get_json(&format!(
            "{API}/api/schema/tables?connection_id={}&database={}&schema={}",
            encode(connection_id),
            encode(database),
            encode(schema)
        ))
    })?;
    Ok(value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").and_then(|name| name.as_str()))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default())
}

/// The value of one database cell.
///
/// SQL `NULL` is an explicit variant instead of the three-character string
/// `"NULL"`, so a real `NULL` stays distinct from literal text `"NULL"` and
/// from the empty string `""` through parsing, rendering, editing, copying,
/// SQL generation and export.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum CellValue {
    Null,
    Text(String),
}

impl Default for CellValue {
    /// An unspecified cell is empty text, never SQL `NULL`.
    fn default() -> Self {
        Self::Text(String::new())
    }
}

impl CellValue {
    pub(crate) fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    pub(crate) fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub(crate) fn as_text(&self) -> Option<&str> {
        match self {
            Self::Null => None,
            Self::Text(text) => Some(text),
        }
    }

    /// The stored text of this cell; `NULL` has no text and reads as empty.
    pub(crate) fn text_or_empty(&self) -> &str {
        self.as_text().unwrap_or_default()
    }

    /// Text prepared for display or clipboard copy. Only `Null` uses
    /// `null_display_text`; literal text `"NULL"` and `""` stay exactly as
    /// stored. An empty configured placeholder falls back to `"NULL"` so a
    /// NULL cell never turns into a visually blank cell by accident.
    pub(crate) fn display_text<'a>(&'a self, null_display_text: &'a str) -> &'a str {
        match self {
            Self::Null => {
                if null_display_text.is_empty() {
                    "NULL"
                } else {
                    null_display_text
                }
            }
            Self::Text(text) => text.as_str(),
        }
    }

    /// Parse a cell from a JSON result row. JSON `null` is SQL `NULL`; a JSON
    /// string `"NULL"` stays literal text.
    pub(crate) fn from_json(value: &serde_json::Value) -> Self {
        match value {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::String(text) => Self::Text(text.clone()),
            other => Self::Text(other.to_string()),
        }
    }

    /// JSON value for export: `Null` becomes JSON `null`, text stays a JSON
    /// string even when it reads `"NULL"` or is empty.
    pub(crate) fn to_json_value(&self) -> serde_json::Value {
        match self {
            Self::Null => serde_json::Value::Null,
            Self::Text(text) => serde_json::Value::String(text.clone()),
        }
    }
}

struct TableData {
    columns: Vec<String>,
    column_types: Vec<String>,
    rows: Vec<Vec<CellValue>>,
    has_more: bool,
    total_rows: Option<u64>,
    /// Server-reported write count. `None` when the response omitted it; the
    /// UI additionally hides `0` for DDL because no meaningful count exists.
    /// `/api/query/execute` runs one statement with
    /// `execute_sql_statement_with_options_typed`, so this is single-statement
    /// metadata, never a fabricated multi-statement aggregate.
    affected_rows: Option<u64>,
    /// The result set was cut off by the server/result byte limit. Distinct
    /// from `has_more`, which is table-browser pagination.
    truncated: bool,
    /// Server notices/warnings/PRINT messages emitted while executing.
    messages: Vec<omdb_core::types::QueryMessage>,
}

const OBJECT_LIST_LIMIT: usize = 5000;

/// MySQL-family servers expose table statistics through information_schema.
fn has_mysql_table_stats(db_type: &str) -> bool {
    matches!(
        db_type.to_ascii_lowercase().as_str(),
        "mysql" | "mariadb" | "goldendb"
    )
}

fn object_cell(row: &[CellValue], index: usize) -> String {
    row.get(index)
        .map(|value| value.text_or_empty().to_string())
        .unwrap_or_default()
}

fn format_row_count(text: &str) -> String {
    let Ok(value) = text.trim().parse::<u64>() else {
        return text.to_string();
    };
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_storage_size(bytes: i64) -> String {
    const KB: f64 = 1024.;
    const MB: f64 = KB * 1024.;
    const GB: f64 = MB * 1024.;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

fn format_byte_size(text: &str) -> String {
    let Ok(bytes) = text.trim().parse::<f64>() else {
        return text.to_string();
    };
    const KB: f64 = 1024.;
    const MB: f64 = KB * 1024.;
    const GB: f64 = MB * 1024.;
    if bytes >= GB {
        format!("{:.1} GB", bytes / GB)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{:.0} KB", bytes / KB)
    } else {
        format!("{:.0} B", bytes)
    }
}

/// The object list shown in a database tab. MySQL-family servers give the full
/// metadata; every other driver falls back to the table names the schema API
/// already returns.
fn fetch_database_objects(
    connection: &Connection,
    database: &str,
    schema: &str,
) -> Result<Vec<ObjectRow>, String> {
    if !has_mysql_table_stats(&connection.db_type) {
        return Ok(fetch_tables(&connection.id, database, schema)?
            .into_iter()
            .map(|name| ObjectRow {
                name,
                ..Default::default()
            })
            .collect());
    }
    let escaped = database.replace('\'', "''");
    let sql = format!(
        "SELECT TABLE_NAME, TABLE_ROWS, DATA_LENGTH, ENGINE, CREATE_TIME, UPDATE_TIME, \
         TABLE_COLLATION, TABLE_COMMENT FROM information_schema.TABLES \
         WHERE TABLE_SCHEMA = '{escaped}' AND TABLE_TYPE = 'BASE TABLE' ORDER BY TABLE_NAME"
    );
    let data = retry_transient(|| run_sql(connection, database, schema, &sql, OBJECT_LIST_LIMIT, None))?;
    Ok(data
        .rows
        .iter()
        .map(|row| ObjectRow {
            name: object_cell(row, 0),
            rows: format_row_count(&object_cell(row, 1)),
            data_length: format_byte_size(&object_cell(row, 2)),
            engine: object_cell(row, 3),
            created_at: object_cell(row, 4),
            updated_at: object_cell(row, 5),
            collation: object_cell(row, 6),
            comment: object_cell(row, 7),
        })
        .collect())
}

fn fetch_ddl(
    connection_id: &str,
    database: &str,
    schema: &str,
    table: &str,
) -> Result<String, String> {
    let value = retry_transient(|| {
        get_json(&format!(
            "{API}/api/schema/ddl?connection_id={}&database={}&schema={}&table={}",
            encode(connection_id),
            encode(database),
            encode(schema),
            encode(table)
        ))
    })?;
    Ok(value.as_str().unwrap_or_default().to_string())
}

const DUMP_ROW_LIMIT: usize = 10_000;

/// Raw JSON rows fetched for a SQL dump, before display formatting can lose
/// the difference between SQL `NULL` and the literal string `"NULL"`.
struct DumpRows {
    columns: Vec<String>,
    column_types: Vec<String>,
    rows: Vec<Vec<serde_json::Value>>,
    truncated: bool,
}

/// A finished dump plus the tables whose data hit [`DUMP_ROW_LIMIT`], so the
/// caller can warn in the completion notice as well as in the file.
struct DumpResult {
    sql: String,
    truncated_tables: Vec<String>,
}

fn parse_dump_rows_response(
    value: &serde_json::Value,
    limit: usize,
) -> Result<DumpRows, String> {
    if let Some(error) = value.get("error").and_then(|error| error.as_object()) {
        let message = error
            .get("detail")
            .or_else(|| error.get("message"))
            .and_then(|message| message.as_str())
            .unwrap_or(tr("查询失败"));
        return Err(message.to_string());
    }
    let columns = value
        .get("columns")
        .and_then(serde_json::Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let column_types = value
        .get("column_types")
        .and_then(serde_json::Value::as_array)
        .map(|types| {
            types
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let mut rows: Vec<Vec<serde_json::Value>> = value
        .get("rows")
        .and_then(serde_json::Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row.as_array()
                        .map(|cells| cells.to_vec())
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    let server_truncated = value
        .get("truncated")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let truncated = dialect_ops::dump_rows_truncated(rows.len(), limit, server_truncated);
    rows.truncate(limit);
    Ok(DumpRows {
        columns,
        column_types,
        rows,
        truncated,
    })
}

/// Fetch `SELECT *` as raw JSON so `Value::Null` and `Value::String("NULL")`
/// stay distinguishable when literals are rendered. Asking for `limit + 1`
/// rows detects truncation without relying solely on the server flag.
fn fetch_dump_rows(
    connection: &Connection,
    database: &str,
    schema: &str,
    table: &str,
) -> Result<DumpRows, String> {
    let query = format!(
        "SELECT * FROM {}",
        dialect_ops::qualify_table(&connection.db_type, schema, table)
    );
    let payload = json!({
        "connectionId": connection.id,
        "database": database,
        "schema": schema,
        "sql": query,
        "maxRows": DUMP_ROW_LIMIT + 1,
    });
    let value = post_json(&format!("{API}/api/query/execute"), &payload)?;
    parse_dump_rows_response(&value, DUMP_ROW_LIMIT)
}

/// Whole-database SQL dump used by the database context menu: table DDL, and
/// optionally INSERT statements capped at [`DUMP_ROW_LIMIT`] rows per table.
fn dump_database_sql(
    connection: &Connection,
    database: &str,
    schema: &str,
    with_data: bool,
) -> Result<DumpResult, String> {
    let tables = fetch_tables(&connection.id, database, schema)?;
    let mut sql = format!("-- omdb dump of {database}\n\n");
    let mut truncated_tables = Vec::new();
    for table in &tables {
        let ddl = fetch_ddl(&connection.id, database, schema, table)?;
        sql.push_str(&dialect_ops::dump_drop_table_sql(
            &connection.db_type,
            schema,
            table,
        ));
        sql.push_str(ddl.trim().trim_end_matches(';'));
        sql.push_str(";\n\n");
        if !with_data {
            continue;
        }
        let data = fetch_dump_rows(connection, database, schema, table)?;
        if data.truncated {
            sql.push_str(&format!(
                "-- WARNING: table {table} truncated at {} rows\n",
                DUMP_ROW_LIMIT
            ));
            truncated_tables.push(table.clone());
        }
        for row in &data.rows {
            sql.push_str(&dialect_ops::dump_insert_sql(
                &connection.db_type,
                schema,
                table,
                &data.columns,
                &data.column_types,
                row,
            ));
            sql.push('\n');
        }
        if !data.rows.is_empty() {
            sql.push('\n');
        }
    }
    Ok(DumpResult {
        sql,
        truncated_tables,
    })
}

fn dump_table_sql(
    connection: &Connection,
    database: &str,
    schema: &str,
    table: &str,
    with_data: bool,
) -> Result<DumpResult, String> {
    let mut sql = format!("-- omdb dump of {database}.{table}\n\n");
    let ddl = fetch_ddl(&connection.id, database, schema, table)?;
    sql.push_str(&dialect_ops::dump_drop_table_sql(
        &connection.db_type,
        schema,
        table,
    ));
    sql.push_str(ddl.trim().trim_end_matches(';'));
    sql.push_str(";\n\n");
    let mut truncated_tables = Vec::new();
    if with_data {
        let data = fetch_dump_rows(connection, database, schema, table)?;
        if data.truncated {
            sql.push_str(&format!(
                "-- WARNING: table {table} truncated at {} rows\n",
                DUMP_ROW_LIMIT
            ));
            truncated_tables.push(table.to_string());
        }
        for row in &data.rows {
            sql.push_str(&dialect_ops::dump_insert_sql(
                &connection.db_type,
                schema,
                table,
                &data.columns,
                &data.column_types,
                row,
            ));
            sql.push('\n');
        }
        if !data.rows.is_empty() {
            sql.push('\n');
        }
    }
    Ok(DumpResult {
        sql,
        truncated_tables,
    })
}

fn fetch_rows(
    connection: &Connection,
    database: &str,
    schema: &str,
    table: &str,
    columns: &[String],
    where_clause: &str,
    order_clause: &str,
    row_offset: usize,
    limit: usize,
    execution_id: Option<&str>,
) -> Result<TableData, String> {
    if connection.uses_structured_table_data() {
        return retry_transient(|| {
            fetch_structured_table_data(
                connection,
                database,
                schema,
                table,
                where_clause,
                order_clause,
                row_offset,
                limit,
            )
        });
    }
    let fetch = limit + 1;
    let sql = table_data_select_sql(
        connection,
        database,
        schema,
        table,
        columns,
        where_clause,
        order_clause,
        fetch,
        row_offset,
    );
    let mut data = retry_transient(|| run_sql(connection, database, schema, &sql, fetch, execution_id))?;
    let has_more = data.rows.len() > limit;
    data.rows.truncate(limit);
    data.has_more = has_more;
    Ok(data)
}

fn fetch_structured_table_data(
    connection: &Connection,
    database: &str,
    schema: &str,
    table: &str,
    where_clause: &str,
    order_clause: &str,
    offset: usize,
    limit: usize,
) -> Result<TableData, String> {
    let payload = json!({
        "connectionId": connection.id,
        "database": database,
        "schema": schema,
        "table": table,
        "whereClause": where_clause,
        "orderClause": order_clause,
        "offset": offset,
        "limit": limit,
    });
    let value = post_json(&format!("{API}/api/table/data"), &payload)?;
    parse_table_data_response(&value)
}

fn table_data_select_sql(
    connection: &Connection,
    database: &str,
    schema: &str,
    table: &str,
    columns: &[String],
    where_clause: &str,
    order_clause: &str,
    limit: usize,
    offset: usize,
) -> String {
    let non_empty = |value: &str| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    };
    let mut columns = columns.to_vec();
    if connection.db_type.eq_ignore_ascii_case("neo4j") {
        columns.retain(|column| column != omdb_core::sql_dialect::OMDB_NEO4J_ELEMENT_ID_COLUMN);
    }
    omdb_core::sql_dialect::build_table_data_select_sql_with_database(
        omdb_core::sql_dialect::TableDataSelectSqlOptions {
            database_type: connection.database_type(),
            driver_profile: connection.driver_profile.clone(),
            server_version: connection.server_version(),
            database: non_empty(database),
            schema: non_empty(schema),
            table_name: table.to_string(),
            columns,
            where_input: non_empty(where_clause),
            order_by: non_empty(order_clause),
            limit: Some(limit),
            offset: (offset > 0).then_some(offset),
            ..Default::default()
        },
        false,
    )
}

fn total_pages_for_rows(total_rows: u64, page_size: usize) -> usize {
    let page_size = (page_size.max(1)) as u64;
    usize::try_from(total_rows.div_ceil(page_size).max(1)).unwrap_or(usize::MAX)
}

fn parse_count_cell(raw: &CellValue) -> Option<u64> {
    let trimmed = raw.as_text()?.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(value) = trimmed.parse::<u64>() {
        return Some(value);
    }
    let (int_part, frac_part) = trimmed.split_once('.')?;
    if !int_part.is_empty() && !frac_part.is_empty() && frac_part.chars().all(|ch| ch == '0') {
        return int_part.parse::<u64>().ok();
    }
    None
}

fn table_data_count_sql(
    connection: &Connection,
    database: &str,
    schema: &str,
    table: &str,
    where_clause: &str,
) -> String {
    let non_empty = |value: &str| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    };
    let database_type = connection.database_type();
    if database_type == Some(omdb_core::models::connection::DatabaseType::Nebula) {
        let label = omdb_core::sql_dialect::quote_table_identifier(database_type, table);
        let predicate =
            omdb_core::sql_dialect::normalize_where_input(non_empty(where_clause).as_deref());
        let where_part = if predicate.is_empty() {
            String::new()
        } else {
            format!(" WHERE {predicate}")
        };
        return format!("MATCH (v:{label}){where_part} RETURN count(v) AS cnt;");
    }
    if database_type == Some(omdb_core::models::connection::DatabaseType::Salesforce) {
        let object = table.trim();
        let predicate =
            omdb_core::sql_dialect::normalize_where_input(non_empty(where_clause).as_deref());
        let where_part = if predicate.is_empty() {
            String::new()
        } else {
            format!(" WHERE ({predicate})")
        };
        return format!("SELECT COUNT(Id) cnt FROM {object}{where_part}");
    }
    let schema = non_empty(schema);
    let effective_schema = omdb_core::sql_dialect::table_data_schema(
        database_type,
        connection.driver_profile.as_deref(),
        schema.as_deref(),
    )
    .map(str::to_string);
    omdb_core::data_grid_sql::build_data_grid_count_sql(
        omdb_core::data_grid_sql::DataGridCountSqlOptions {
            database_type,
            identifier_quote: None,
            catalog: None,
            database: non_empty(database),
            schema: effective_schema,
            table_name: table.to_string(),
            where_input: non_empty(where_clause),
            count_hint: None,
        },
    )
}

fn fetch_table_total_rows(
    connection: &Connection,
    database: &str,
    schema: &str,
    table: &str,
    where_clause: &str,
    execution_id: Option<&str>,
) -> Result<u64, String> {
    if connection.uses_structured_table_data() {
        let payload = json!({
            "connectionId": connection.id,
            "database": database,
            "schema": schema,
            "table": table,
            "whereClause": where_clause,
        });
        let value = retry_transient(|| post_json(&format!("{API}/api/table/count"), &payload))?;
        return value
            .get("total_count")
            .and_then(|count| count.as_u64())
            .ok_or_else(|| tr("无法获取表总行数").to_string());
    }
    let sql = table_data_count_sql(connection, database, schema, table, where_clause);
    let data = retry_transient(|| run_sql(connection, database, schema, &sql, 1, execution_id))?;
    if data.rows.is_empty() {
        return Ok(0);
    }
    data.rows[0]
        .first()
        .and_then(parse_count_cell)
        .ok_or_else(|| tr("无法获取表总行数").to_string())
}

/// Whole-table export: one query without paging so every row is consistent
/// with the filter and order currently in the toolbar.
fn fetch_all_rows(
    connection: &Connection,
    database: &str,
    schema: &str,
    table: &str,
    columns: &[String],
    where_clause: &str,
    order_clause: &str,
) -> Result<TableData, String> {
    let max_rows = load_settings().export_max_rows.clamp(1, 5_000_000);
    if connection.uses_structured_table_data() {
        return fetch_structured_table_data(
            connection,
            database,
            schema,
            table,
            where_clause,
            order_clause,
            0,
            max_rows,
        );
    }
    let sql = table_data_select_sql(
        connection,
        database,
        schema,
        table,
        columns,
        where_clause,
        order_clause,
        max_rows + 1,
        0,
    );
    let mut data = run_sql(connection, database, schema, &sql, max_rows + 1, None)?;
    if data.rows.len() > max_rows {
        data.rows.truncate(max_rows);
    }
    Ok(data)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DangerousSqlKind {
    Drop,
    AlterDrop,
    Truncate,
    DeleteWithoutWhere,
    UpdateWithoutWhere,
}

impl DangerousSqlKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Drop => tr("检测到 DROP 语句，可能永久删除对象或数据"),
            Self::AlterDrop => tr("检测到 ALTER ... DROP 语句，可能删除列、索引或约束"),
            Self::Truncate => tr("检测到 TRUNCATE 语句，将清空整张表"),
            Self::DeleteWithoutWhere => tr("检测到无 WHERE 条件的 DELETE 语句，将删除全部行"),
            Self::UpdateWithoutWhere => tr("检测到无 WHERE 条件的 UPDATE 语句，将更新全部行"),
        }
    }
}

/// Replace string literals and comments with spaces, keeping the statement
/// structure intact for keyword inspection.
fn sanitized_sql_text(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let mut sanitized = String::with_capacity(sql.len());
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    let mut line_comment = false;
    let mut block_comment = false;
    while i < bytes.len() {
        let ch = bytes[i];
        if line_comment {
            if ch == b'\n' {
                line_comment = false;
                sanitized.push('\n');
            }
            i += 1;
            continue;
        }
        if block_comment {
            if ch == b'*' && bytes.get(i + 1) == Some(&b'/') {
                block_comment = false;
                sanitized.push(' ');
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(delim) = quote {
            if ch == b'\\' {
                i = (i + 2).min(bytes.len());
                continue;
            }
            if ch == delim {
                if bytes.get(i + 1) == Some(&delim) {
                    i += 2;
                    continue;
                }
                quote = None;
            }
            i += 1;
            continue;
        }
        match ch {
            b'\'' | b'"' | b'`' => {
                quote = Some(ch);
                sanitized.push(' ');
                i += 1;
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                line_comment = true;
                i += 2;
            }
            b'#' => {
                line_comment = true;
                i += 1;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                block_comment = true;
                i += 2;
            }
            _ => {
                sanitized.push(ch as char);
                i += 1;
            }
        }
    }
    sanitized
}

/// Uppercase word tokens of a sanitized statement together with their
/// parenthesis depth. Depth lets a CTE-prefixed mutation find its top-level
/// verb without mistaking a column or CTE body for it.
fn sql_word_tokens_with_depth(statement: &str) -> Vec<(String, usize)> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    for ch in statement.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            current.push(ch.to_ascii_uppercase());
        } else {
            if !current.is_empty() {
                tokens.push((std::mem::take(&mut current), depth));
            }
            match ch {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    if !current.is_empty() {
        tokens.push((current, depth));
    }
    tokens
}

/// Keyword tokens outside string literals and comments, in order.
pub(crate) fn sanitized_sql_word_tokens(sql: &str) -> Vec<String> {
    sql_word_tokens_with_depth(&sanitized_sql_text(sql))
        .into_iter()
        .map(|(token, _)| token)
        .collect()
}

pub(crate) fn detect_dangerous_sql(sql: &str) -> Option<DangerousSqlKind> {
    let sanitized = sanitized_sql_text(sql);
    for statement in sanitized.split(';') {
        let tokens = sql_word_tokens_with_depth(statement);
        let Some((first, _)) = tokens.first() else {
            continue;
        };
        let has = |word: &str| tokens.iter().any(|(token, _)| token == word);
        let top_level = |word: &str| {
            tokens
                .iter()
                .any(|(token, depth)| *depth == 0 && token == word)
        };
        match first.as_str() {
            "DROP" => return Some(DangerousSqlKind::Drop),
            "TRUNCATE" => return Some(DangerousSqlKind::Truncate),
            "ALTER" if has("DROP") => return Some(DangerousSqlKind::AlterDrop),
            "DELETE" if !top_level("WHERE") => {
                return Some(DangerousSqlKind::DeleteWithoutWhere)
            }
            "UPDATE" if !top_level("WHERE") => {
                return Some(DangerousSqlKind::UpdateWithoutWhere)
            }
            "WITH" => {
                let mutation = tokens
                    .iter()
                    .find(|(token, depth)| {
                        *depth == 0
                            && matches!(
                                token.as_str(),
                                "DELETE" | "UPDATE" | "INSERT" | "MERGE" | "SELECT"
                            )
                    })
                    .map(|(token, _)| token.as_str());
                match mutation {
                    Some("DELETE") if !top_level("WHERE") => {
                        return Some(DangerousSqlKind::DeleteWithoutWhere)
                    }
                    Some("UPDATE") if !top_level("WHERE") => {
                        return Some(DangerousSqlKind::UpdateWithoutWhere)
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether a generated DDL plan contains destructive operations (any DROP or
/// TRUNCATE keyword outside literals and comments).
pub(crate) fn ddl_statements_destructive(statements: &[String]) -> bool {
    statements.iter().any(|statement| {
        sanitized_sql_word_tokens(statement)
            .iter()
            .any(|token| matches!(token.as_str(), "DROP" | "TRUNCATE"))
    })
}

pub(crate) fn sql_proof_supported(db_type: omdb_core::models::connection::DatabaseType) -> bool {
    use omdb_core::models::connection::DatabaseType;
    matches!(
        db_type,
        DatabaseType::Mysql
            | DatabaseType::Postgres
            | DatabaseType::Gaussdb
            | DatabaseType::OpenGauss
            | DatabaseType::Kingbase
            | DatabaseType::Oracle
            | DatabaseType::OceanbaseOracle
            | DatabaseType::Dameng
    )
}

/// Conservative read-only classification used by the production confirmation:
/// the shared AST classifier must say `ReadOnly`, and for dialects with a
/// strict single-statement proof that proof must also pass. Anything else is
/// unproven and therefore confirms on a production target.
pub(crate) fn sql_is_proven_read_only(connection: &Connection, sql: &str) -> bool {
    let Some(db_type) = connection.database_type() else {
        return false;
    };
    let risk = omdb_core::sql_risk::classify_sql_risk_for_database(sql, db_type);
    if !matches!(risk, Ok(omdb_core::sql_risk::SqlRisk::ReadOnly)) {
        return false;
    }
    if !sql_proof_supported(db_type) {
        return true;
    }
    matches!(
        omdb_core::sql_risk::prove_read_only_for_database(sql, db_type),
        omdb_core::sql_risk::ReadProof::ProvenReadOnly
    )
}

/// Readable reason label for the confirmation dialog when a statement is
/// dangerous, combining the local readable labels with the shared classifier.
pub(crate) fn dangerous_sql_reason(connection: &Connection, sql: &str) -> Option<&'static str> {
    if let Some(kind) = detect_dangerous_sql(sql) {
        return Some(kind.label());
    }
    let Some(db_type) = connection.database_type() else {
        return None;
    };
    omdb_core::sql_risk::is_dangerous_sql_for_database(sql, db_type)
        .then(|| tr("检测到高风险 SQL 语句，可能修改或删除数据"))
}

fn explain_sql(connection: &Connection, sql: &str) -> String {
    let sql = sql.trim().trim_end_matches(';');
    if sql.to_ascii_uppercase().starts_with("EXPLAIN") {
        return sql.to_string();
    }
    let prefix = match connection.db_type.to_ascii_lowercase().as_str() {
        "sqlite" | "turso" | "rqlite" | "cloudflare-d1" => "EXPLAIN QUERY PLAN ",
        _ => "EXPLAIN ",
    };
    format!("{prefix}{sql}")
}

fn run_sql(
    connection: &Connection,
    database: &str,
    schema: &str,
    sql: &str,
    max_rows: usize,
    execution_id: Option<&str>,
) -> Result<TableData, String> {
    let mut payload = json!({
        "connectionId": connection.id,
        "database": database,
        "schema": schema,
        "sql": sql,
        "maxRows": max_rows,
    });
    if let Some(execution_id) = execution_id {
        payload["executionId"] = json!(execution_id);
    }
    let value = post_json(&format!("{API}/api/query/execute"), &payload)?;
    parse_table_data_response(&value)
}

/// One statement result as returned by `/api/query/execute-multi`.
#[derive(Debug, Clone, Default)]
pub(crate) struct ExecuteMultiStatement {
    pub columns: Vec<String>,
    pub column_types: Vec<String>,
    pub rows: Vec<Vec<CellValue>>,
    pub affected_rows: Option<u64>,
    pub truncated: bool,
    pub messages: Vec<omdb_core::types::QueryMessage>,
    pub elapsed_ms: Option<u128>,
    pub execution_error: bool,
    pub error: Option<String>,
    pub statement_index: Option<usize>,
    /// Source SQL matched to `statement_index` after parsing.
    pub sql: String,
}

/// What the background query worker produced: one result, or a batch result.
enum QueryRunOutcome {
    Single {
        data: TableData,
        schema_columns: Vec<ColumnMeta>,
        edit_table: Option<String>,
    },
    Multi {
        statements: Vec<ExecuteMultiStatement>,
        schema_columns: Vec<ColumnMeta>,
    },
}

/// Statement splitter for the connection's dialect, shared by routing and
/// EXPLAIN's single-statement guard. Unknown engines fall back to the generic
/// splitter.
pub(crate) fn split_sql_statements_for_connection(
    connection: &Connection,
    sql: &str,
) -> Vec<String> {
    match connection.database_type() {
        Some(db_type) => omdb_core::sql::split_sql_statements_for_database(sql, db_type),
        None => omdb_core::sql::split_sql_statements(sql),
    }
}

pub(crate) fn sql_statement_count(connection: &Connection, sql: &str) -> usize {
    split_sql_statements_for_connection(connection, sql).len()
}

/// EXPLAIN only supports one statement at a time.
pub(crate) fn explain_requires_single_statement(connection: &Connection, sql: &str) -> bool {
    sql_statement_count(connection, sql) > 1
}

fn statement_error_detail(item: &serde_json::Value) -> Option<String> {
    match item.get("error") {
        Some(serde_json::Value::String(message)) if !message.trim().is_empty() => {
            Some(message.clone())
        }
        Some(serde_json::Value::Object(error)) => error
            .get("detail")
            .or_else(|| error.get("message"))
            .and_then(serde_json::Value::as_str)
            .filter(|message| !message.trim().is_empty())
            .map(str::to_string)
            .or_else(|| {
                error
                    .get("messageKey")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            }),
        _ => None,
    }
}

fn parse_execute_multi_statement(item: &serde_json::Value) -> ExecuteMultiStatement {
    let columns = item
        .get("columns")
        .and_then(|columns| columns.as_array())
        .map(|columns| {
            columns
                .iter()
                .filter_map(|name| name.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let column_types = item
        .get("column_types")
        .and_then(|types| types.as_array())
        .map(|types| {
            types
                .iter()
                .filter_map(|name| name.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let rows = item
        .get("rows")
        .and_then(|rows| rows.as_array())
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row.as_array()
                        .map(|cells| cells.iter().map(CellValue::from_json).collect())
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    let messages = item
        .get("messages")
        .and_then(|messages| messages.as_array())
        .map(|messages| {
            messages
                .iter()
                .filter_map(|message| {
                    serde_json::from_value::<omdb_core::types::QueryMessage>(message.clone()).ok()
                })
                .collect()
        })
        .unwrap_or_default();
    let execution_error = item
        .get("execution_error")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let error = statement_error_detail(item).or_else(|| {
        execution_error.then(|| tr("语句执行失败").to_string())
    });
    ExecuteMultiStatement {
        columns,
        column_types,
        rows,
        affected_rows: item.get("affected_rows").and_then(serde_json::Value::as_u64),
        truncated: item
            .get("truncated")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        messages,
        elapsed_ms: item
            .get("execution_time_ms")
            .and_then(serde_json::Value::as_u64)
            .map(u128::from),
        execution_error,
        error,
        statement_index: item
            .get("statement_index")
            .and_then(serde_json::Value::as_u64)
            .map(|index| index as usize),
        sql: String::new(),
    }
}

pub(crate) fn parse_execute_multi_response(
    value: &serde_json::Value,
) -> Result<Vec<ExecuteMultiStatement>, String> {
    let Some(items) = value.as_array() else {
        return Err(tr("多语句执行返回格式无效").to_string());
    };
    Ok(items.iter().map(parse_execute_multi_statement).collect())
}

fn run_sql_multi(
    connection: &Connection,
    database: &str,
    schema: &str,
    sql: &str,
    max_rows: usize,
    execution_id: Option<&str>,
) -> Result<Vec<ExecuteMultiStatement>, String> {
    let mut payload = json!({
        "connectionId": connection.id,
        "database": database,
        "schema": schema,
        "sql": sql,
        "maxRows": max_rows,
    });
    if let Some(execution_id) = execution_id {
        payload["executionId"] = json!(execution_id);
    }
    let value = post_json(&format!("{API}/api/query/execute-multi"), &payload)?;
    let mut statements = parse_execute_multi_response(&value)?;
    let sql_statements = split_sql_statements_for_connection(connection, sql);
    for (position, statement) in statements.iter_mut().enumerate() {
        let index = statement.statement_index.unwrap_or(position);
        statement.sql = sql_statements.get(index).cloned().unwrap_or_default();
    }
    Ok(statements)
}

/// History fields aggregated for one submitted multi-statement batch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BatchHistorySummary {
    pub success: bool,
    pub error: Option<String>,
    pub affected_rows: Option<i64>,
}

pub(crate) fn summarize_batch_history(
    statements: &[ExecuteMultiStatement],
) -> BatchHistorySummary {
    let mut first_error: Option<String> = None;
    let mut total_affected: u64 = 0;
    let mut any_affected = false;
    for statement in statements {
        let error = statement
            .error
            .clone()
            .or_else(|| statement.execution_error.then(|| tr("语句执行失败").to_string()));
        if first_error.is_none() {
            first_error = error;
        }
        if let Some(affected) = statement.affected_rows {
            total_affected = total_affected.saturating_add(affected);
            any_affected = true;
        }
    }
    BatchHistorySummary {
        success: first_error.is_none(),
        error: first_error,
        affected_rows: any_affected
            .then(|| i64::try_from(total_affected).unwrap_or(i64::MAX)),
    }
}

fn parse_table_data_response(value: &serde_json::Value) -> Result<TableData, String> {
    let columns = value
        .get("columns")
        .and_then(|columns| columns.as_array())
        .map(|columns| {
            columns
                .iter()
                .filter_map(|name| name.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let column_types = value
        .get("column_types")
        .and_then(|types| types.as_array())
        .map(|types| {
            types
                .iter()
                .filter_map(|name| name.as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let rows = value
        .get("rows")
        .and_then(|rows| rows.as_array())
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row.as_array()
                        .map(|cells| cells.iter().map(CellValue::from_json).collect())
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    let has_more = value
        .get("has_more")
        .and_then(|flag| flag.as_bool())
        .unwrap_or(false);
    let total_rows = value.get("total_count").and_then(|count| count.as_u64());
    let affected_rows = value.get("affected_rows").and_then(|rows| rows.as_u64());
    // `truncated` is the server's result-set cut-off flag. Pagination's
    // `has_more` is a separate concept and must never stand in for it.
    let truncated = value
        .get("truncated")
        .and_then(|flag| flag.as_bool())
        .unwrap_or(false);
    let messages = value
        .get("messages")
        .and_then(|messages| messages.as_array())
        .map(|messages| {
            messages
                .iter()
                .filter_map(|message| {
                    serde_json::from_value::<omdb_core::types::QueryMessage>(message.clone()).ok()
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(error) = value.get("error").and_then(|error| error.as_object()) {
        let message = error
            .get("detail")
            .or_else(|| error.get("message"))
            .and_then(|message| message.as_str())
            .unwrap_or(tr("查询失败"));
        return Err(message.to_string());
    }
    Ok(TableData {
        columns,
        column_types,
        rows,
        has_more,
        total_rows,
        affected_rows,
        truncated,
        messages,
    })
}

/// First SQL keyword of the buffer, ignoring comments and string literals.
fn first_sql_keyword(sql: &str) -> String {
    sanitized_sql_word_tokens(sql)
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// Whether the leading statement is DML whose `affected_rows` count is
/// meaningful even when it is zero (a `DELETE` that matched nothing reported
/// `0`, which must not read as "not reported").
pub(crate) fn sql_is_dml_statement(sql: &str) -> bool {
    matches!(
        first_sql_keyword(sql).as_str(),
        "INSERT" | "UPDATE" | "DELETE" | "MERGE" | "REPLACE" | "UPSERT" | "COPY" | "LOAD"
    )
}

/// The `affected_rows` value worth showing for a statement. DDL (where the
/// server reports 0 because no row count exists) returns `None`, rendered as
/// `未报告` instead of a misleading `0`.
pub(crate) fn reportable_affected_rows(sql: &str, affected_rows: Option<u64>) -> Option<u64> {
    let rows = affected_rows?;
    if rows > 0 || sql_is_dml_statement(sql) {
        Some(rows)
    } else {
        None
    }
}

fn sql_tables(sql: &str) -> Vec<String> {
    let tokens: Vec<&str> = sql.split_whitespace().collect();
    let mut tables: Vec<String> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let keyword = token
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '_')
            .to_ascii_uppercase();
        if keyword != "FROM" && keyword != "JOIN" {
            continue;
        }
        let Some(next) = tokens.get(index + 1) else {
            continue;
        };
        let next = next.trim_matches(|c: char| {
            matches!(c, ',' | ';' | '(' | ')' | '\'' | '"' | '`' | '[' | ']')
        });
        let table = next
            .rsplit('.')
            .next()
            .unwrap_or(next)
            .trim_matches(|c| matches!(c, '`' | '"' | '[' | ']'))
            .to_string();
        if !table.is_empty() && !tables.contains(&table) {
            tables.push(table);
        }
    }
    tables
}

fn last_word(value: &str) -> String {
    value
        .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next()
        .unwrap_or_default()
        .to_string()
}

fn format_sql_text(sql: &str, db_type: &str) -> String {
    let dialect = match db_type {
        "postgres" | "postgresql" => sqlformat::Dialect::PostgreSql,
        "sqlserver" | "mssql" => sqlformat::Dialect::SQLServer,
        _ => sqlformat::Dialect::Generic,
    };
    let options = sqlformat::FormatOptions {
        uppercase: Some(true),
        indent: sqlformat::Indent::Spaces(2),
        max_inline_top_level: Some(80),
        max_inline_arguments: Some(60),
        dialect,
        ..Default::default()
    };
    sqlformat::format(sql, &sqlformat::QueryParams::None, &options)
}

/// What a line of SQL carries into the next one: a block comment that has not
/// been closed. Everything else is decided within a line.
#[derive(Clone, Copy, Default)]
pub(crate) struct SqlLex {
    pub in_block_comment: bool,
}

pub(crate) fn sql_spans(value: &str) -> Vec<gpui_kit::AnyElement> {
    let mut lex = SqlLex::default();
    sql_spans_lex(value, &mut lex)
}

/// Colour a line of SQL: strings, numbers, comments, keywords, operators, and
/// the name of a function when a call follows it.
pub(crate) fn sql_spans_lex(value: &str, lex: &mut SqlLex) -> Vec<gpui_kit::AnyElement> {
    use crate::theme::SyntaxRole;

    let chars: Vec<char> = value.chars().collect();
    let mut tokens: Vec<(String, Option<SyntaxRole>)> = Vec::new();
    let mut index = 0;

    while index < chars.len() {
        let ch = chars[index];

        // Inside a block comment that the previous line opened.
        if lex.in_block_comment {
            let mut text = String::new();
            while index < chars.len() {
                let c = chars[index];
                text.push(c);
                index += 1;
                if c == '*' && chars.get(index) == Some(&'/') {
                    text.push('/');
                    index += 1;
                    lex.in_block_comment = false;
                    break;
                }
            }
            tokens.push((text, Some(SyntaxRole::Comment)));
            continue;
        }

        // A line comment runs to the end of the line.
        if ch == '-' && chars.get(index + 1) == Some(&'-') {
            tokens.push((chars[index..].iter().collect(), Some(SyntaxRole::Comment)));
            break;
        }

        // A block comment, which may be closed here or on a later line.
        if ch == '/' && chars.get(index + 1) == Some(&'*') {
            let mut text = String::from("/*");
            index += 2;
            let mut closed = false;
            while index < chars.len() {
                let c = chars[index];
                text.push(c);
                index += 1;
                if c == '*' && chars.get(index) == Some(&'/') {
                    text.push('/');
                    index += 1;
                    closed = true;
                    break;
                }
            }
            lex.in_block_comment = !closed;
            tokens.push((text, Some(SyntaxRole::Comment)));
            continue;
        }

        // Quoted text: a string, or an identifier in "..." or `...`.
        if ch == '\'' || ch == '"' || ch == '`' {
            let quote = ch;
            let mut text = String::new();
            while index < chars.len() {
                let c = chars[index];
                text.push(c);
                index += 1;
                if c == quote {
                    // A doubled quote is an escaped one, not the end.
                    if chars.get(index) == Some(&quote) {
                        text.push(quote);
                        index += 1;
                        continue;
                    }
                    break;
                }
            }
            let role = match quote {
                '\'' => Some(SyntaxRole::String),
                _ => None,
            };
            tokens.push((text, role));
            continue;
        }

        // Numbers.
        if ch.is_ascii_digit() {
            let mut text = String::new();
            while index < chars.len() {
                let c = chars[index];
                if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
                    text.push(c);
                    index += 1;
                } else {
                    break;
                }
            }
            tokens.push((text, Some(SyntaxRole::Number)));
            continue;
        }

        // Words: a keyword, the name of a function, or a plain identifier.
        if ch.is_alphabetic() || ch == '_' {
            let mut word = String::new();
            while index < chars.len() {
                let c = chars[index];
                if c.is_alphanumeric() || c == '_' {
                    word.push(c);
                    index += 1;
                } else {
                    break;
                }
            }
            let upper = word.to_uppercase();
            let is_keyword = SQL_KEYWORDS.iter().any(|keyword| *keyword == upper);
            // A call: the next thing that is not a space is a parenthesis.
            let calls = chars[index..]
                .iter()
                .find(|c| !c.is_whitespace())
                .map(|c| *c == '(')
                .unwrap_or(false);
            let role = match (is_keyword, calls) {
                (true, _) => Some(SyntaxRole::Keyword),
                (false, true) => Some(SyntaxRole::Function),
                _ => None,
            };
            tokens.push((word, role));
            continue;
        }

        // Operators, and punctuation and whitespace as they were written.
        let role = match ch {
            '+' | '-' | '*' | '/' | '%' | '=' | '<' | '>' | '!' | '|' | '&' => {
                Some(SyntaxRole::Operator)
            }
            _ => None,
        };
        tokens.push((ch.to_string(), role));
        index += 1;
    }

    // One element per run, so a word is not one element per character.
    let mut runs: Vec<(String, Option<SyntaxRole>)> = Vec::new();
    for (text, role) in tokens {
        match runs.last_mut() {
            Some((last, last_role)) if *last_role == role => last.push_str(&text),
            _ => runs.push((text, role)),
        }
    }

    runs.into_iter()
        .map(|(text, role)| {
            let ink = role.map(crate::theme::syntax_ink);
            div()
                .when_some(ink, |this, ink| this.text_color(ink))
                .child(text)
                .into_any_element()
        })
        .collect()
}

/// Format a single database cell as a JSON value for the cell context menu.
fn json_cell_text(value: &CellValue, data_type: &str) -> String {
    let text = match value {
        CellValue::Null => return "null".to_string(),
        CellValue::Text(text) => text.as_str(),
    };
    let ty = data_type.to_ascii_lowercase();
    if ty.contains("json") {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(text) {
            return serde_json::to_string(&parsed).unwrap_or_else(|_| text.to_string());
        }
    }
    if is_numeric_type(data_type) {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(text) {
            if parsed.is_number() {
                return parsed.to_string();
            }
        }
    }
    if matches!(ty.as_str(), "boolean" | "bool")
        && matches!(text.to_ascii_lowercase().as_str(), "true" | "false")
    {
        return text.to_ascii_lowercase();
    }
    serde_json::to_string(text).unwrap_or_default()
}

struct CsvExportOptions<'a> {
    delimiter: &'a str,
    include_bom: bool,
    include_headers: bool,
    null_text: &'a str,
}

fn csv_field(value: &str) -> String {
    csv_field_with_delimiter(value, ",")
}

fn csv_field_with_delimiter(value: &str, delimiter: &str) -> String {
    if value.contains(['"', '\n', '\r']) || value.contains(delimiter) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn export_csv_with_options(data: &TableData, options: &CsvExportOptions<'_>) -> String {
    let mut out = if options.include_bom {
        String::from("\u{feff}")
    } else {
        String::new()
    };
    if options.include_headers {
        out.push_str(
            &data
                .columns
                .iter()
                .map(|value| csv_field_with_delimiter(value, options.delimiter))
                .collect::<Vec<_>>()
                .join(options.delimiter),
        );
        out.push('\n');
    }
    for row in &data.rows {
        out.push_str(
            &row.iter()
                .map(|value| {
                    let text = match value {
                        // Only a real SQL NULL uses the configured marker;
                        // literal "NULL" and "" stay exactly as stored. With
                        // the default empty `csv_null_text`, CSV cannot tell
                        // SQL NULL from "" apart — set a non-empty marker to
                        // keep them distinct.
                        CellValue::Null => options.null_text,
                        CellValue::Text(text) => text.as_str(),
                    };
                    csv_field_with_delimiter(text, options.delimiter)
                })
                .collect::<Vec<_>>()
                .join(options.delimiter),
        );
        out.push('\n');
    }
    out
}

#[cfg(test)]
fn export_csv(data: &TableData) -> String {
    export_csv_with_options(
        data,
        &CsvExportOptions {
            delimiter: ",",
            include_bom: true,
            include_headers: true,
            null_text: "NULL",
        },
    )
}

fn export_json(data: &TableData) -> Result<String, String> {
    let rows: Vec<serde_json::Value> = data
        .rows
        .iter()
        .map(|row| {
            let mut object = serde_json::Map::new();
            for (index, column) in data.columns.iter().enumerate() {
                object.insert(
                    column.clone(),
                    row.get(index)
                        .map(CellValue::to_json_value)
                        .unwrap_or(serde_json::Value::Null),
                );
            }
            serde_json::Value::Object(object)
        })
        .collect();
    serde_json::to_string_pretty(&rows).map_err(|error| error.to_string())
}

fn export_markdown(data: &TableData) -> String {
    let escape = |value: &str| value.replace('|', "\\|").replace('\n', "<br>");
    let mut out = String::new();
    out.push('|');
    for column in &data.columns {
        out.push(' ');
        out.push_str(&escape(column));
        out.push_str(" |");
    }
    out.push('\n');
    out.push('|');
    for _ in &data.columns {
        out.push_str(" --- |");
    }
    out.push('\n');
    for row in &data.rows {
        out.push('|');
        for value in row {
            out.push(' ');
            out.push_str(&escape(value.display_text("NULL")));
            out.push_str(" |");
        }
        out.push('\n');
    }
    out
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn export_html(data: &TableData) -> String {
    let mut out = String::from(
        "<!doctype html>\n<meta charset=\"utf-8\">\n<table border=\"1\" cellspacing=\"0\" cellpadding=\"6\">\n<thead><tr>",
    );
    for column in &data.columns {
        out.push_str("<th>");
        out.push_str(&html_escape(column));
        out.push_str("</th>");
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for row in &data.rows {
        out.push_str("<tr>");
        for value in row {
            out.push_str("<td>");
            out.push_str(&html_escape(value.display_text("NULL")));
            out.push_str("</td>");
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>\n");
    out
}

fn sql_literal(value: &CellValue, data_type: &str) -> String {
    match value {
        CellValue::Null => "NULL".to_string(),
        CellValue::Text(text) => {
            if is_numeric_type(data_type) && text.parse::<f64>().is_ok() {
                text.clone()
            } else {
                format!("'{}'", text.replace('\'', "''"))
            }
        }
    }
}

fn edit_sql_literal(value: &CellValue, data_type: &str, db_type: &str) -> String {
    let text = match value {
        CellValue::Null => return "NULL".to_string(),
        CellValue::Text(text) => text,
    };
    if is_numeric_type(data_type) && text.parse::<f64>().is_ok() {
        return text.clone();
    }
    let mysql = matches!(
        db_type,
        "mysql" | "mariadb" | "tidb" | "oceanbase" | "goldendb" | "databend"
    );
    let escaped = if mysql {
        text.replace('\\', "\\\\").replace('\'', "''")
    } else {
        text.replace('\'', "''")
    };
    format!("'{escaped}'")
}

/// WHERE predicate for "filter by cell": real SQL NULL matches with
/// `IS NULL`, while literal text `"NULL"` and the empty string compare as
/// quoted literals.
fn filter_by_cell_clause(
    connection: &Connection,
    column: &str,
    column_type: &str,
    value: &CellValue,
) -> String {
    if value.is_null() {
        format!("{} IS NULL", connection.quote(column))
    } else {
        format!(
            "{} = {}",
            connection.quote(column),
            edit_sql_literal(value, column_type, &connection.db_type)
        )
    }
}

fn update_row_sql(
    connection: &Connection,
    table: &str,
    assignments: &[(String, String, CellValue)],
    keys: &[(String, String, CellValue)],
) -> Result<String, String> {
    if assignments.is_empty() {
        return Err(tr("没有需要保存的修改").to_string());
    }
    if keys.is_empty() {
        return Err(tr("这张表没有主键，暂不支持编辑").to_string());
    }
    let assignments = assignments
        .iter()
        .map(|(column, column_type, value)| {
            format!(
                "{} = {}",
                connection.quote(column),
                edit_sql_literal(value, column_type, &connection.db_type)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let predicates = keys
        .iter()
        .map(|(name, data_type, original)| {
            if original.is_null() {
                format!("{} IS NULL", connection.quote(name))
            } else {
                format!(
                    "{} = {}",
                    connection.quote(name),
                    edit_sql_literal(original, data_type, &connection.db_type)
                )
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ");
    Ok(format!(
        "UPDATE {} SET {assignments} WHERE {predicates}",
        connection.quote(table)
    ))
}

fn delete_row_sql(
    connection: &Connection,
    table: &str,
    keys: &[(String, String, CellValue)],
) -> Result<String, String> {
    if keys.is_empty() {
        return Err(tr("这张表没有主键，无法删除").to_string());
    }
    let predicates = keys
        .iter()
        .map(|(name, data_type, original)| {
            if original.is_null() {
                format!("{} IS NULL", connection.quote(name))
            } else {
                format!(
                    "{} = {}",
                    connection.quote(name),
                    edit_sql_literal(original, data_type, &connection.db_type)
                )
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ");
    Ok(format!(
        "DELETE FROM {} WHERE {predicates}",
        connection.quote(table)
    ))
}

/// INSERT for a row whose values are all supplied (for example copying an
/// existing grid row): SQL NULL, literal `"NULL"`, and `""` are written as
/// `NULL`, `'NULL'`, and `''` respectively.
fn insert_row_sql(
    connection: &Connection,
    table: &str,
    columns: &[String],
    meta: &[ColumnMeta],
    values: &[CellValue],
) -> Result<String, String> {
    let supplied: Vec<Option<CellValue>> = values.iter().cloned().map(Some).collect();
    insert_row_sql_from_columns(connection, table, columns, meta, &supplied)
}

/// INSERT where `None` means the cell was never supplied (a new row's
/// untouched cell), so the column is omitted and the database default
/// applies. `Some(CellValue::Text(""))` is an explicit empty string and is
/// written as `''`.
fn insert_row_sql_from_columns(
    connection: &Connection,
    table: &str,
    columns: &[String],
    meta: &[ColumnMeta],
    values: &[Option<CellValue>],
) -> Result<String, String> {
    let mut names = Vec::new();
    let mut literals = Vec::new();
    for (index, value) in values.iter().enumerate() {
        let Some(value) = value else {
            continue;
        };
        let Some(column) = columns.get(index) else {
            continue;
        };
        let data_type = meta
            .get(index)
            .map(|meta| meta.data_type.as_str())
            .unwrap_or_default();
        names.push(connection.quote(column));
        literals.push(edit_sql_literal(value, data_type, &connection.db_type));
    }
    if names.is_empty() {
        let db_type = connection.db_type.to_ascii_lowercase();
        if matches!(
            db_type.as_str(),
            "mysql" | "mariadb" | "tidb" | "oceanbase" | "goldendb" | "databend"
        ) {
            Ok(format!(
                "INSERT INTO {} () VALUES ()",
                connection.quote(table)
            ))
        } else if db_type == "oracle" {
            Err(tr("Oracle 新增行需要至少填写一个字段").to_string())
        } else {
            Ok(format!(
                "INSERT INTO {} DEFAULT VALUES",
                connection.quote(table)
            ))
        }
    } else {
        Ok(format!(
            "INSERT INTO {} ({}) VALUES ({})",
            connection.quote(table),
            names.join(", "),
            literals.join(", ")
        ))
    }
}

fn export_sql_insert(data: &TableData, table: &str, connection: &Connection) -> String {
    let columns = data
        .columns
        .iter()
        .map(|column| connection.quote(column))
        .collect::<Vec<_>>()
        .join(", ");
    let table = connection.quote(table);
    let mut out = String::new();
    for row in &data.rows {
        let values = row
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let data_type = data
                    .column_types
                    .get(index)
                    .map(String::as_str)
                    .unwrap_or_default();
                sql_literal(value, data_type)
            })
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("INSERT INTO {table} ({columns}) VALUES ({values});\n"));
    }
    out
}

fn export_txt(data: &TableData) -> String {
    let clean = |value: &str| value.replace(['\t', '\n', '\r'], " ");
    let mut out = String::new();
    out.push_str(
        &data
            .columns
            .iter()
            .map(|value| clean(value))
            .collect::<Vec<_>>()
            .join("\t"),
    );
    out.push('\n');
    for row in &data.rows {
        out.push_str(
            &row.iter()
                .map(|value| clean(value.display_text("NULL")))
                .collect::<Vec<_>>()
                .join("\t"),
        );
        out.push('\n');
    }
    out
}

fn write_xlsx(path: &Path, data: &TableData, table: &str) -> Result<(), String> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    let name: String = table
        .chars()
        .map(|ch| match ch {
            '[' | ']' | ':' | '*' | '?' | '/' | '\\' => '_',
            other => other,
        })
        .take(31)
        .collect();
    let _ = sheet.set_name(if name.is_empty() {
        "Sheet1".to_string()
    } else {
        name
    });
    for (index, column) in data.columns.iter().enumerate() {
        sheet
            .write_string(0, index as u16, column)
            .map_err(|error| error.to_string())?;
    }
    for (row_index, row) in data.rows.iter().enumerate() {
        for (column_index, value) in row.iter().enumerate() {
            sheet
                .write_string(
                    (row_index + 1) as u32,
                    column_index as u16,
                    value.display_text("NULL"),
                )
                .map_err(|error| error.to_string())?;
        }
    }
    workbook.save(path).map_err(|error| error.to_string())
}

fn write_export(
    path: &Path,
    format: ExportFormat,
    data: &TableData,
    table: &str,
    connection: &Connection,
) -> Result<(), String> {
    if format == ExportFormat::Xlsx {
        return write_xlsx(path, data, table);
    }
    let settings = load_settings();
    let delimiter = match settings.csv_delimiter.as_str() {
        "semicolon" | ";" => ";",
        "tab" | "\t" => "\t",
        _ => ",",
    };
    let text = match format {
        ExportFormat::Csv => export_csv_with_options(
            data,
            &CsvExportOptions {
                delimiter,
                include_bom: settings.csv_include_bom,
                include_headers: settings.csv_include_headers,
                null_text: &settings.csv_null_text,
            },
        ),
        ExportFormat::Json => export_json(data)?,
        ExportFormat::Markdown => export_markdown(data),
        ExportFormat::Html => export_html(data),
        ExportFormat::SqlInsert => export_sql_insert(data, table, connection),
        ExportFormat::Txt => export_txt(data),
        ExportFormat::Xlsx => unreachable!(),
    };
    std::fs::write(path, text).map_err(|error| error.to_string())
}

fn export_directory() -> PathBuf {
    dirs::download_dir()
        .filter(|path| path.is_dir())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

fn safe_export_stem(value: &str) -> String {
    let stem: String = value
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let stem = stem.trim_matches(|ch| ch == ' ' || ch == '.').to_string();
    if stem.is_empty() {
        "export".to_string()
    } else {
        stem
    }
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}


// ---------------------------------------------------------------- grid

/// Backing store handed to gpui-kit"s DataTable: virtual scrolling, resizable
/// columns, sorting, row/cell selection all come from the component.
#[derive(Clone)]
enum CellEditor {
    Text(Entity<InputState>),
    Date(Entity<DatePickerState>),
    Time(Entity<TimeFieldState>),
}

#[derive(Clone)]
struct EditingCell {
    /// Row index in the loaded page, and data-column index (without `#`).
    row: usize,
    col: usize,
    editor: CellEditor,
}

#[derive(Clone)]
struct PendingEdit {
    tab_key: String,
    page: usize,
    column: String,
    column_type: String,
    original: CellValue,
    value: CellValue,
    /// Primary-key columns and the values that identify this row.
    keys: Vec<(String, String, CellValue)>,
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TemporalKind {
    Text,
    Date,
    DateTime,
    Time,
}

fn temporal_kind(data_type: &str) -> TemporalKind {
    let ty = data_type.to_ascii_lowercase();
    if ty.contains("timestamp") || ty.contains("datetime") {
        TemporalKind::DateTime
    } else if ty.contains("date") {
        TemporalKind::Date
    } else if ty.contains("time") {
        TemporalKind::Time
    } else {
        TemporalKind::Text
    }
}

fn parse_datetime(value: &CellValue) -> Option<NaiveDateTime> {
    let value = value.as_text()?.trim();
    if value.is_empty() {
        return None;
    }
    for format in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%dT%H:%M:%S",
    ] {
        if let Ok(value) = NaiveDateTime::parse_from_str(value, format) {
            return Some(value);
        }
    }
    for format in ["%Y-%m-%d", "%Y/%m/%d"] {
        if let Ok(date) = NaiveDate::parse_from_str(value, format) {
            return date.and_hms_opt(0, 0, 0);
        }
    }
    None
}

fn parse_time(value: &CellValue) -> Option<NaiveTime> {
    let value = value.as_text()?.trim();
    if value.is_empty() {
        return None;
    }
    for format in ["%H:%M:%S%.f", "%H:%M:%S", "%H:%M"] {
        if let Ok(value) = NaiveTime::parse_from_str(value, format) {
            return Some(value);
        }
    }
    None
}

fn is_numeric_type(data_type: &str) -> bool {
    let ty = data_type.to_ascii_lowercase();
    ["int", "decimal", "numeric", "float", "double", "real", "bit"]
        .iter()
        .any(|needle| ty.contains(needle))
}

fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

// ---------------------------------------------------------------- state

#[derive(Clone)]
struct QueryTab {
    key: String,
    title: String,
    editor: Entity<EditorState>,
    connection_id: String,
    database: String,
    schema: String,
    table: String,
    /// The SQL file this tab was opened from / saved to, if any.
    file_path: Option<PathBuf>,
    /// The last SQL known to be on disk (or the initial untouched template for
    /// scratch tabs). `current_sql != saved_sql` marks the tab dirty.
    saved_sql: String,
    /// The result this tab last showed. The shared grid/columns/rows fields are
    /// a single surface that every tab borrows while active, so switching away
    /// saves the snapshot here and switching back restores it.
    result: Option<QueryResultState>,
}

/// One statement's result inside a multi-statement query run.
#[derive(Clone)]
pub(crate) struct StatementResult {
    pub(crate) grid: Option<Entity<TableState<GridDelegate>>>,
    pub(crate) columns: Vec<String>,
    pub(crate) column_meta: Vec<ColumnMeta>,
    pub(crate) rows: Vec<Vec<CellValue>>,
    pub(crate) affected_rows: Option<u64>,
    pub(crate) truncated: bool,
    pub(crate) messages: Vec<omdb_core::types::QueryMessage>,
    pub(crate) error: Option<String>,
    pub(crate) elapsed_ms: Option<u128>,
    pub(crate) statement_index: usize,
    /// Source SQL of this statement, used for DML detection and the info panel.
    pub(crate) statement_sql: String,
    pub(crate) status: QueryStatus,
}

#[derive(Clone)]
struct QueryResultState {
    grid: Option<Entity<TableState<GridDelegate>>>,
    columns: Vec<String>,
    column_meta: Vec<ColumnMeta>,
    rows: Vec<Vec<CellValue>>,
    error: Option<String>,
    query_ms: Option<u128>,
    query_info: Option<QueryInfo>,
    query_edit: Option<QueryEditTarget>,
    result_tab: ResultTab,
    affected_rows: Option<u64>,
    truncated: bool,
    messages: Vec<omdb_core::types::QueryMessage>,
    /// Per-statement results for a multi-statement run (empty for single).
    results: Vec<StatementResult>,
    selected_result: usize,
}

/// One table tab's loaded surface. Keeping the grid entity preserves rows,
/// sorting, column widths and selections; the surrounding fields preserve the
/// page, filters and pending edits the toolbar and status bar read.
#[derive(Clone)]
struct TableResultState {
    grid: Option<Entity<TableState<GridDelegate>>>,
    columns: Vec<String>,
    column_meta: Vec<ColumnMeta>,
    rows: Vec<Vec<CellValue>>,
    table_has_more: bool,
    table_page: usize,
    table_total_rows: Option<u64>,
    selected_row: usize,
    selected_column: usize,
    where_value: String,
    order_value: String,
    filters_visible: bool,
    query_ms: Option<u128>,
    pending_edits: HashMap<(usize, usize), PendingEdit>,
    new_rows: HashSet<usize>,
    /// Cells of pending new rows that were explicitly staged, so an untouched
    /// cell (`None`, column omitted) stays distinct from explicit `""`.
    new_row_staged: HashSet<(usize, usize)>,
    pending_deletes: HashMap<usize, Vec<(String, String, CellValue)>>,
}

/// Whether a saved background table result carries uncommitted changes.
pub(crate) fn table_result_state_dirty(state: &TableResultState) -> bool {
    !state.pending_edits.is_empty()
        || !state.new_rows.is_empty()
        || !state.pending_deletes.is_empty()
}

/// Dirty resolution shared by the tab dot and close prompts: the active table
/// surface owns the shared pending-edit fields, while a background table tab's
/// dirty state comes from its saved `TableResultState`.
pub(crate) fn table_tab_dirty_from_flags(
    active_table_surface: bool,
    active_has_pending_changes: bool,
    background_state_dirty: bool,
) -> bool {
    if active_table_surface {
        active_has_pending_changes
    } else {
        background_state_dirty
    }
}

#[derive(Clone)]
struct QueryEditTarget {
    query_key: String,
    connection: Connection,
    database: String,
    schema: String,
    table: String,
}

struct EditTarget {
    tab_key: String,
    page: usize,
    connection: Connection,
    database: String,
    schema: String,
    table: String,
    is_query: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResultTab {
    Results,
    Summary,
    Info,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QueryStatus {
    Running,
    Success,
    Failed,
    Cancelled,
}

#[derive(Clone)]
struct QueryInfo {
    sql: String,
    connection: String,
    database: String,
    schema: String,
    elapsed_ms: Option<u128>,
    rows: usize,
    columns: usize,
    status: QueryStatus,
    error: Option<String>,
    affected_rows: Option<u64>,
    truncated: bool,
    messages: Vec<omdb_core::types::QueryMessage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloseTarget {
    Table(usize),
    Query(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BulkCloseAction {
    Others(CloseTarget),
    Right(CloseTarget),
    All,
}

/// Unified SQL-tab dirty rule: pending grid edits OR editor text diverging
/// from the last saved/initial SQL (both file-backed and scratch tabs).
pub(crate) fn query_tab_dirty_flags(
    has_pending_edits: bool,
    current_sql: &str,
    saved_sql: &str,
) -> bool {
    has_pending_edits || current_sql != saved_sql
}

/// What context-aware Save (Cmd+S) should do for the active surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaveDispatch {
    SaveQueryFile,
    SaveQueryFileAs,
    SaveTableEdits,
    NoticeNoPendingEdits,
    SaveTableDesigner,
    NoticeNothingToSave,
}

pub(crate) fn save_dispatch_plan(
    is_query_tab: bool,
    query_file_backed: bool,
    active_tab_kind: Option<TabKind>,
    has_pending_edits: bool,
) -> SaveDispatch {
    if is_query_tab {
        return if query_file_backed {
            SaveDispatch::SaveQueryFile
        } else {
            SaveDispatch::SaveQueryFileAs
        };
    }
    match active_tab_kind {
        Some(TabKind::Table) => {
            if has_pending_edits {
                SaveDispatch::SaveTableEdits
            } else {
                SaveDispatch::NoticeNoPendingEdits
            }
        }
        Some(TabKind::TableDesigner) => SaveDispatch::SaveTableDesigner,
        _ => SaveDispatch::NoticeNothingToSave,
    }
}

/// One entry in the unified tab order `[table tabs..., query tabs...]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnifiedTab {
    Table(usize),
    Query(usize),
}

/// Cycles across the unified `[tabs..., queries...]` order with wrap-around.
/// `None` means there are no tabs to cycle through.
pub(crate) fn cycle_unified_tab(
    tab_count: usize,
    query_count: usize,
    current: Option<UnifiedTab>,
    forward: bool,
) -> Option<UnifiedTab> {
    let total = tab_count + query_count;
    if total == 0 {
        return None;
    }
    let current_index = match current {
        Some(UnifiedTab::Table(index)) if index < tab_count => Some(index),
        Some(UnifiedTab::Query(index)) if index < query_count => Some(tab_count + index),
        _ => None,
    };
    let next_index = match current_index {
        Some(index) if forward => (index + 1) % total,
        Some(index) => (index + total - 1) % total,
        None if forward => 0,
        None => total - 1,
    };
    if next_index < tab_count {
        Some(UnifiedTab::Table(next_index))
    } else {
        Some(UnifiedTab::Query(next_index - tab_count))
    }
}

/// Locate a tab or query by its stable key instead of a captured numeric
/// index, so an asynchronous confirmation dialog cannot close a different tab
/// after the strip reordered.
pub(crate) fn find_index_by_key<'a, I>(keys: I, key: &str) -> Option<usize>
where
    I: IntoIterator<Item = &'a str>,
{
    keys.into_iter().position(|candidate| candidate == key)
}

/// What a bulk close asked for, stored by stable key across confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BulkCloseAnchor {
    All,
    OthersTable(String),
    OthersQuery(String),
    RightTable(String),
    RightQuery(String),
}

/// Resolve a [`BulkCloseAnchor`] against the current tab/query key order.
pub(crate) fn bulk_close_anchor_target(
    anchor: &BulkCloseAnchor,
    tab_keys: &[String],
    query_keys: &[String],
) -> Option<BulkCloseAction> {
    match anchor {
        BulkCloseAnchor::All => Some(BulkCloseAction::All),
        BulkCloseAnchor::OthersTable(key) => {
            let index = find_index_by_key(tab_keys.iter().map(String::as_str), key)?;
            Some(BulkCloseAction::Others(CloseTarget::Table(index)))
        }
        BulkCloseAnchor::OthersQuery(key) => {
            let index = find_index_by_key(query_keys.iter().map(String::as_str), key)?;
            Some(BulkCloseAction::Others(CloseTarget::Query(index)))
        }
        BulkCloseAnchor::RightTable(key) => {
            let index = find_index_by_key(tab_keys.iter().map(String::as_str), key)?;
            Some(BulkCloseAction::Right(CloseTarget::Table(index)))
        }
        BulkCloseAnchor::RightQuery(key) => {
            let index = find_index_by_key(query_keys.iter().map(String::as_str), key)?;
            Some(BulkCloseAction::Right(CloseTarget::Query(index)))
        }
    }
}

/// Exact table-tab and query-tab indices removed by a bulk close action. A
/// single source of truth keeps the dirty prompt and the performed close in
/// agreement.
pub(crate) fn bulk_close_targets(
    action: BulkCloseAction,
    tab_count: usize,
    query_count: usize,
) -> (Vec<usize>, Vec<usize>) {
    let mut tabs = Vec::new();
    let mut queries = Vec::new();
    match action {
        BulkCloseAction::Others(CloseTarget::Table(index)) => {
            for i in 0..tab_count {
                if i != index {
                    tabs.push(i);
                }
            }
            for i in 0..query_count {
                queries.push(i);
            }
        }
        BulkCloseAction::Others(CloseTarget::Query(index)) => {
            for i in 0..tab_count {
                tabs.push(i);
            }
            for i in 0..query_count {
                if i != index {
                    queries.push(i);
                }
            }
        }
        BulkCloseAction::Right(CloseTarget::Table(index)) => {
            for i in (index + 1)..tab_count {
                tabs.push(i);
            }
            for i in 0..query_count {
                queries.push(i);
            }
        }
        BulkCloseAction::Right(CloseTarget::Query(index)) => {
            for i in (index + 1)..query_count {
                queries.push(i);
            }
        }
        BulkCloseAction::All => {
            for i in 0..tab_count {
                tabs.push(i);
            }
            for i in 0..query_count {
                queries.push(i);
            }
        }
    }
    (tabs, queries)
}

/// Dirty titles among the exact target set of a bulk close.
pub(crate) fn dirty_titles_for_bulk_close(
    action: BulkCloseAction,
    tab_titles: &[String],
    query_titles: &[String],
    is_table_dirty: impl Fn(usize) -> bool,
    is_query_dirty: impl Fn(usize) -> bool,
) -> Vec<String> {
    let (tabs, queries) = bulk_close_targets(action, tab_titles.len(), query_titles.len());
    let mut titles = Vec::new();
    for index in tabs {
        if is_table_dirty(index) {
            titles.push(tab_titles[index].clone());
        }
    }
    for index in queries {
        if is_query_dirty(index) {
            titles.push(query_titles[index].clone());
        }
    }
    titles
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct SidebarFolder {
    id: String,
    name: String,
    #[serde(default)]
    connections: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ConnectionProfile {
    id: String,
    name: String,
    config: serde_json::Value,
}

fn default_show_empty_databases() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct OmdbSidebarSettings {
    #[serde(default)]
    folders: Vec<SidebarFolder>,
    #[serde(default)]
    connection_order: Vec<String>,
    #[serde(default)]
    stars: Vec<String>,
    #[serde(default)]
    profiles: HashMap<String, Vec<ConnectionProfile>>,
    #[serde(default)]
    active_profiles: HashMap<String, String>,
    #[serde(default = "default_show_empty_databases")]
    show_empty_databases: bool,
}

impl Default for OmdbSidebarSettings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            connection_order: Vec::new(),
            stars: Vec::new(),
            profiles: HashMap::new(),
            active_profiles: HashMap::new(),
            show_empty_databases: true,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct DragConnection {
    pub(crate) id: String,
    pub(crate) label: String,
}

#[derive(Clone, Debug)]
pub(crate) struct DragFolder {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) index: usize,
}

enum PromptAction {
    NewFolder,
    RenameFolder(String),
    NewProfile(String),
    NewDatabase(String),
    FindInDatabase(String, String),
    RenameTable(String, String, String),
}

struct TextPromptDialog {
    title: String,
    subtitle: String,
    input: Entity<InputState>,
    action: PromptAction,
    error: Option<String>,
}

#[derive(Clone)]
enum ConfirmAction {
    DeleteConnection(String),
    DeleteFolder(String),
    DeleteDatabase(String, String),
    DeleteTable(String, String, String),
    ClearTable(String, String, String),
    TruncateTable(String, String, String),
    FlushRedisDb(String, u32),
}

struct ConfirmDialog {
    title: String,
    message: String,
    /// Heightened warning shown in the danger tone above the message when the
    /// target is a production database.
    warning: Option<String>,
    confirm_label: String,
    action: ConfirmAction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabKind {
    Table,
    Database,
    UserAdmin,
    Keymap,
    McpHistory,
    QueryHistory,
    SchemaSync,
    DataSync,
    ErDiagram,
    Redis,
    TableDesigner,
}

/// What a newly opened shell window should show once its connection list has
/// arrived. Used by "move tab to new window": the tab contents travel as data
/// because the two windows are separate views with separate state.
#[derive(Clone)]
pub(crate) enum InitialTab {
    Table {
        connection_id: String,
        database: String,
        table: String,
    },
    Database {
        connection_id: String,
        database: String,
    },
    Query {
        connection_id: String,
        database: String,
        schema: String,
        title: String,
        sql: String,
    },
}

impl InitialTab {
    /// The window title this content should carry. The detached window has no
    /// tab strip, so the title is the only thing naming what is on screen.
    fn window_title(&self) -> String {
        match self {
            InitialTab::Table { table, .. } => table.clone(),
            InitialTab::Database { database, .. } => database.clone(),
            InitialTab::Query { title, .. } => title.clone(),
        }
    }
}

#[derive(Clone)]
struct Tab {
    kind: TabKind,
    key: String,
    title: String,
    connection_id: String,
    database: String,
    schema: String,
    table: String,
}

/// Which table tabs must refresh after CLEAR/TRUNCATE:
/// - the active table tab on screen (when a table is in front), to be reloaded;
/// - every other matching table tab's saved result key, to be invalidated so
///   switching to it fetches fresh rows.
///
/// Matching uses the stable tab identity fields rather than list position, so
/// duplicate/profile tabs for the same table are all handled and an unrelated
/// active tab is never touched.
pub(crate) fn table_tab_refresh_targets(
    tabs: &[Tab],
    connection_id: &str,
    database: &str,
    table: &str,
    active: Option<usize>,
    show_query: bool,
) -> (Option<usize>, Vec<String>) {
    let mut active_reload = None;
    let mut invalidate = Vec::new();
    for (index, tab) in tabs.iter().enumerate() {
        if tab.kind != TabKind::Table
            || tab.connection_id != connection_id
            || tab.database != database
            || tab.table != table
        {
            continue;
        }
        if !show_query && active == Some(index) {
            active_reload = Some(index);
        } else {
            invalidate.push(tab.key.clone());
        }
    }
    (active_reload, invalidate)
}

/// One row of a database's object list (the tab opened by double-clicking a
/// database in the sidebar).
#[derive(Clone, Default)]
struct ObjectRow {
    name: String,
    rows: String,
    data_length: String,
    engine: String,
    created_at: String,
    updated_at: String,
    collation: String,
    comment: String,
}

#[derive(Clone, Default)]
struct DatabaseObjects {
    loaded: bool,
    error: Option<String>,
    rows: Vec<ObjectRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PropsDefinitionLabel {
    Ddl,
    MappingAndSettings,
    IndexSettings,
    CollectionInfo,
    TableDetails,
    ColumnFamilyLayout,
    ObjectDefinition,
    TopicStats,
    ObjectOverview,
}

impl PropsDefinitionLabel {
    fn text(self) -> &'static str {
        match self {
            Self::Ddl => "DDL",
            Self::MappingAndSettings => tr("映射与配置"),
            Self::IndexSettings => tr("索引配置"),
            Self::CollectionInfo => tr("集合信息"),
            Self::TableDetails => tr("表详情"),
            Self::ColumnFamilyLayout => tr("列族结构"),
            Self::ObjectDefinition => tr("对象定义"),
            Self::TopicStats => tr("Topic 统计"),
            Self::ObjectOverview => tr("对象概览"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PropsFieldsLabel {
    Fields,
    Attributes,
    ColumnFamilies,
}

impl PropsFieldsLabel {
    fn text(self) -> &'static str {
        match self {
            Self::Fields => tr("字段"),
            Self::Attributes => tr("属性"),
            Self::ColumnFamilies => tr("列族"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PropsTab {
    Ddl,
    Fields,
    Indexes,
    ForeignKeys,
    Triggers,
}

impl PropsTab {
    fn label(self) -> &'static str {
        match self {
            Self::Ddl => "DDL",
            Self::Fields => tr("字段"),
            Self::Indexes => tr("索引"),
            Self::ForeignKeys => tr("外键"),
            Self::Triggers => tr("触发器"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PropsCapabilities {
    ddl: bool,
    columns: bool,
    indexes: bool,
    foreign_keys: bool,
    triggers: bool,
    definition_is_json: bool,
    definition_label: PropsDefinitionLabel,
    fields_label: PropsFieldsLabel,
}

impl PropsCapabilities {
    const RELATIONAL: Self = Self {
        ddl: true,
        columns: true,
        indexes: true,
        foreign_keys: true,
        triggers: true,
        definition_is_json: false,
        definition_label: PropsDefinitionLabel::Ddl,
        fields_label: PropsFieldsLabel::Fields,
    };
    const ANALYTICS: Self = Self {
        ddl: true,
        columns: true,
        indexes: true,
        foreign_keys: false,
        triggers: false,
        definition_is_json: false,
        definition_label: PropsDefinitionLabel::Ddl,
        fields_label: PropsFieldsLabel::Fields,
    };
    const DEFINITION_AND_FIELDS: Self = Self {
        ddl: true,
        columns: true,
        indexes: false,
        foreign_keys: false,
        triggers: false,
        definition_is_json: false,
        definition_label: PropsDefinitionLabel::Ddl,
        fields_label: PropsFieldsLabel::Fields,
    };
    const FIELDS_ONLY: Self = Self {
        ddl: false,
        columns: true,
        indexes: false,
        foreign_keys: false,
        triggers: false,
        definition_is_json: false,
        definition_label: PropsDefinitionLabel::Ddl,
        fields_label: PropsFieldsLabel::Fields,
    };

    const fn search(definition_label: PropsDefinitionLabel) -> Self {
        Self {
            ddl: true,
            columns: true,
            indexes: false,
            foreign_keys: false,
            triggers: false,
            definition_is_json: true,
            definition_label,
            fields_label: PropsFieldsLabel::Fields,
        }
    }

    const fn indexed_definition(
        definition_label: PropsDefinitionLabel,
        definition_is_json: bool,
    ) -> Self {
        Self {
            ddl: true,
            columns: true,
            indexes: true,
            foreign_keys: false,
            triggers: false,
            definition_is_json,
            definition_label,
            fields_label: PropsFieldsLabel::Fields,
        }
    }

    fn tab_label(self, tab: PropsTab) -> &'static str {
        match tab {
            PropsTab::Ddl => self.definition_label.text(),
            PropsTab::Fields => self.fields_label.text(),
            _ => tab.label(),
        }
    }

    fn tabs(self) -> Vec<PropsTab> {
        let mut tabs = Vec::new();
        if self.ddl {
            tabs.push(PropsTab::Ddl);
        }
        if self.columns {
            tabs.push(PropsTab::Fields);
        }
        if self.indexes {
            tabs.push(PropsTab::Indexes);
        }
        if self.foreign_keys {
            tabs.push(PropsTab::ForeignKeys);
        }
        if self.triggers {
            tabs.push(PropsTab::Triggers);
        }
        tabs
    }

    fn default_tab(self) -> PropsTab {
        self.tabs().first().copied().unwrap_or(PropsTab::Fields)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
struct IndexInfo {
    #[serde(default)]
    name: String,
    #[serde(default)]
    columns: Vec<String>,
    #[serde(default)]
    is_unique: bool,
    #[serde(default)]
    is_primary: bool,
    #[serde(default)]
    index_type: Option<String>,
    #[serde(default)]
    included_columns: Option<Vec<String>>,
    #[serde(default)]
    comment: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ForeignKeyInfo {
    #[serde(default)]
    name: String,
    #[serde(default)]
    column: String,
    #[serde(default)]
    ref_schema: Option<String>,
    #[serde(default)]
    ref_table: String,
    #[serde(default)]
    ref_column: String,
    #[serde(default)]
    on_update: Option<String>,
    #[serde(default)]
    on_delete: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct TriggerInfo {
    #[serde(default)]
    name: String,
    #[serde(default)]
    event: String,
    #[serde(default)]
    timing: String,
    #[serde(default)]
    level: Option<String>,
    #[serde(default)]
    condition: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    statement: Option<String>,
    #[serde(default)]
    comment: Option<String>,
}

#[derive(Default)]
struct TableProps {
    ddl: String,
    columns: Vec<ColumnMeta>,
    indexes: Vec<IndexInfo>,
    foreign_keys: Vec<ForeignKeyInfo>,
    triggers: Vec<TriggerInfo>,
    ddl_error: Option<String>,
    columns_error: Option<String>,
    indexes_error: Option<String>,
    foreign_keys_error: Option<String>,
    triggers_error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SuggestField {
    Where,
    Order,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExportFormat {
    Csv,
    Xlsx,
    Json,
    Markdown,
    Html,
    SqlInsert,
    Txt,
}

impl ExportFormat {
    const ALL: [ExportFormat; 7] = [
        ExportFormat::Csv,
        ExportFormat::Xlsx,
        ExportFormat::Json,
        ExportFormat::Markdown,
        ExportFormat::Html,
        ExportFormat::SqlInsert,
        ExportFormat::Txt,
    ];

    fn label(self) -> &'static str {
        match self {
            ExportFormat::Csv => "CSV",
            ExportFormat::Xlsx => "XLSX",
            ExportFormat::Json => "JSON",
            ExportFormat::Markdown => "Markdown",
            ExportFormat::Html => "HTML",
            ExportFormat::SqlInsert => "SQL INSERT",
            ExportFormat::Txt => "TXT",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            ExportFormat::Csv => "csv",
            ExportFormat::Xlsx => "xlsx",
            ExportFormat::Json => "json",
            ExportFormat::Markdown => "md",
            ExportFormat::Html => "html",
            ExportFormat::SqlInsert => "sql",
            ExportFormat::Txt => "txt",
        }
    }
}

/// Explicit parameters for a sidebar-initiated table export. It never reads
/// the active tab's columns, filter or order state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TableExportRequest {
    pub connection_id: String,
    pub database: String,
    pub schema: String,
    pub table: String,
    pub format: ExportFormat,
}

impl TableExportRequest {
    pub(crate) fn new(
        connection_id: &str,
        database: &str,
        schema: &str,
        table: &str,
        format: ExportFormat,
    ) -> Self {
        Self {
            connection_id: connection_id.to_string(),
            database: database.to_string(),
            schema: schema.to_string(),
            table: table.to_string(),
            format,
        }
    }

    pub(crate) fn file_name(&self) -> String {
        format!(
            "{}.{}",
            safe_export_stem(&self.table),
            self.format.extension()
        )
    }
}

struct Suggestion {
    text: String,
    detail: String,
}

/// The words of SQL this application colours and completes.
///
/// One list for both, so a word cannot be highlighted as a keyword and missing
/// from the offers — which is what a twenty-word list did to `SELECT`.
const SQL_KEYWORDS: [&str; 152] = [
    // Statements and clauses.
    "SELECT", "FROM", "WHERE", "GROUP", "BY", "HAVING", "ORDER", "LIMIT", "OFFSET",
    "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "REPLACE", "MERGE",
    "CREATE", "ALTER", "DROP", "TRUNCATE", "RENAME", "TABLE", "VIEW", "INDEX",
    "DATABASE", "SCHEMA", "TRIGGER", "PROCEDURE", "FUNCTION", "TEMPORARY", "TEMP",
    "IF", "EXISTS", "NOT", "AND", "OR", "XOR", "IS", "NULL", "LIKE", "IN", "BETWEEN",
    "EXISTS", "ANY", "ALL", "SOME", "AS", "ON", "USING", "JOIN", "INNER", "LEFT",
    "RIGHT", "FULL", "OUTER", "CROSS", "NATURAL", "UNION", "INTERSECT", "EXCEPT",
    "DISTINCT", "ALL", "CASE", "WHEN", "THEN", "ELSE", "END", "ASC", "DESC",
    "WITH", "RECURSIVE", "OVER", "PARTITION", "WINDOW", "ROWS", "RANGE", "PRECEDING",
    "FOLLOWING", "CURRENT", "ROW", "UNBOUNDED",
    // Transactions.
    "BEGIN", "COMMIT", "ROLLBACK", "SAVEPOINT", "TRANSACTION", "START",
    // Constraints and types.
    "PRIMARY", "KEY", "FOREIGN", "REFERENCES", "UNIQUE", "CHECK", "DEFAULT",
    "CONSTRAINT", "CASCADE", "RESTRICT", "AUTO_INCREMENT", "AUTOINCREMENT",
    "INT", "INTEGER", "BIGINT", "SMALLINT", "TINYINT", "DECIMAL", "NUMERIC",
    "FLOAT", "DOUBLE", "REAL", "CHAR", "VARCHAR", "TEXT", "BLOB", "DATE", "TIME",
    "DATETIME", "TIMESTAMP", "BOOLEAN", "BOOL", "JSON", "UUID", "ENUM",
    "UNSIGNED", "ZEROFILL", "CHARSET", "COLLATE", "ENGINE", "COMMENT",
    // Values and control.
    "TRUE", "FALSE", "UNKNOWN", "CAST", "CONVERT", "INTERVAL", "USING",
    "EXPLAIN", "ANALYZE", "DESCRIBE", "SHOW", "USE", "GRANT", "REVOKE", "LOCK",
    "UNLOCK", "SHARE", "MODE", "FOR", "OF", "NOWAIT", "SKIP", "LOCKED",
];

/// What each flat tree row represents, used to pin ancestors while scrolling.
enum TreeEntry {
    Folder(String),
    Connection(String),
    Database(String, String),
    Table(String, String),
    UserAdmin(String),
}

/// Which sidebar row is selected by a single click. Actions (expand, open)
/// only run on double click, so a single click just parks the selection here.
#[derive(Clone, PartialEq, Eq)]
enum TreeSelection {
    Folder(String),
    Connection(String),
    Database(String, String),
    Table(String, String, String),
}

#[derive(Clone, Copy)]
enum WidthTarget {
    Column(usize),
    All,
    RowHeight,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DatabaseCategory {
    Sql,
    Analytics,
    Domestic,
    Lightweight,
    Document,
    GraphAi,
    Timeseries,
    MessageQueue,
    RegistryConfig,
}

impl DatabaseCategory {
    fn label(self) -> &'static str {
        match self {
            Self::Sql => tr("关系型数据库"),
            Self::Analytics => tr("数仓分析"),
            Self::Domestic => tr("国产数据库"),
            Self::Lightweight => tr("轻量数据库"),
            Self::Document => tr("文档/缓存/检索"),
            Self::GraphAi => tr("图谱/向量"),
            Self::Timeseries => tr("时序数据库"),
            Self::MessageQueue => tr("消息队列"),
            Self::RegistryConfig => tr("注册与配置"),
        }
    }
}

const DATABASE_CATEGORIES: [DatabaseCategory; 9] = [
    DatabaseCategory::Sql,
    DatabaseCategory::Analytics,
    DatabaseCategory::Domestic,
    DatabaseCategory::Lightweight,
    DatabaseCategory::Document,
    DatabaseCategory::GraphAi,
    DatabaseCategory::Timeseries,
    DatabaseCategory::MessageQueue,
    DatabaseCategory::RegistryConfig,
];

#[derive(Clone, Copy)]
struct DatabaseTypeSpec {
    key: &'static str,
    label: &'static str,
    category: DatabaseCategory,
    db_type: &'static str,
    default_port: u16,
    default_user: &'static str,
    local_file: bool,
    icon: &'static str,
    driver_profile: Option<&'static str>,
}

const DATABASE_TYPES: &[DatabaseTypeSpec] = &[
    DatabaseTypeSpec { key: "mysql", label: "MySQL", category: DatabaseCategory::Sql, db_type: "mysql", default_port: 3306, default_user: "root", local_file: false, icon: "mysql", driver_profile: None },
    DatabaseTypeSpec { key: "postgres", label: "PostgreSQL", category: DatabaseCategory::Sql, db_type: "postgres", default_port: 5432, default_user: "postgres", local_file: false, icon: "postgres", driver_profile: None },
    DatabaseTypeSpec { key: "sqlserver", label: "SQL Server", category: DatabaseCategory::Sql, db_type: "sqlserver", default_port: 1433, default_user: "sa", local_file: false, icon: "sqlserver", driver_profile: None },
    DatabaseTypeSpec { key: "oracle", label: "Oracle", category: DatabaseCategory::Sql, db_type: "oracle", default_port: 1521, default_user: "system", local_file: false, icon: "oracle", driver_profile: None },
    DatabaseTypeSpec { key: "mariadb", label: "MariaDB", category: DatabaseCategory::Sql, db_type: "mysql", default_port: 3306, default_user: "root", local_file: false, icon: "mariadb", driver_profile: Some("mariadb") },
    DatabaseTypeSpec { key: "firebird", label: "Firebird", category: DatabaseCategory::Sql, db_type: "firebird", default_port: 3050, default_user: "SYSDBA", local_file: false, icon: "firebird", driver_profile: None },
    DatabaseTypeSpec { key: "cockroachdb", label: "CockroachDB", category: DatabaseCategory::Sql, db_type: "postgres", default_port: 26257, default_user: "root", local_file: false, icon: "cockroachdb", driver_profile: Some("cockroachdb") },
    DatabaseTypeSpec { key: "db2", label: "DB2", category: DatabaseCategory::Sql, db_type: "db2", default_port: 50000, default_user: "db2inst1", local_file: false, icon: "db2", driver_profile: None },
    DatabaseTypeSpec { key: "informix", label: "Informix", category: DatabaseCategory::Sql, db_type: "informix", default_port: 9088, default_user: "informix", local_file: false, icon: "informix", driver_profile: None },
    DatabaseTypeSpec { key: "jdbcx", label: "JDBCX", category: DatabaseCategory::Sql, db_type: "jdbc", default_port: 0, default_user: "", local_file: true, icon: "jdbcx", driver_profile: None },
    DatabaseTypeSpec { key: "spanner", label: "Cloud Spanner", category: DatabaseCategory::Sql, db_type: "spanner", default_port: 443, default_user: "", local_file: false, icon: "spanner", driver_profile: None },
    DatabaseTypeSpec { key: "iris", label: "IRIS", category: DatabaseCategory::Sql, db_type: "iris", default_port: 1972, default_user: "_SYSTEM", local_file: false, icon: "iris", driver_profile: None },
    DatabaseTypeSpec { key: "cache", label: "InterSystems Caché", category: DatabaseCategory::Sql, db_type: "iris", default_port: 1972, default_user: "_SYSTEM", local_file: false, icon: "iris", driver_profile: None },
    DatabaseTypeSpec { key: "custom_mysql", label: "Custom (MySQL)", category: DatabaseCategory::Sql, db_type: "mysql", default_port: 3306, default_user: "root", local_file: false, icon: "mysql", driver_profile: None },
    DatabaseTypeSpec { key: "custom_postgres", label: "Custom (PostgreSQL)", category: DatabaseCategory::Sql, db_type: "postgres", default_port: 5432, default_user: "postgres", local_file: false, icon: "postgres", driver_profile: None },
    DatabaseTypeSpec { key: "dolt", label: "Dolt", category: DatabaseCategory::Sql, db_type: "mysql", default_port: 3306, default_user: "root", local_file: false, icon: "dolt", driver_profile: Some("dolt") },
    DatabaseTypeSpec { key: "clickhouse", label: "ClickHouse", category: DatabaseCategory::Analytics, db_type: "clickhouse", default_port: 8123, default_user: "default", local_file: false, icon: "clickhouse", driver_profile: None },
    DatabaseTypeSpec { key: "cloudberry", label: "Apache Cloudberry", category: DatabaseCategory::Analytics, db_type: "postgres", default_port: 5432, default_user: "postgres", local_file: false, icon: "cloudberry", driver_profile: Some("cloudberry") },
    DatabaseTypeSpec { key: "databend", label: "Databend", category: DatabaseCategory::Analytics, db_type: "databend", default_port: 8000, default_user: "databend", local_file: false, icon: "databend", driver_profile: None },
    DatabaseTypeSpec { key: "doris", label: "Doris", category: DatabaseCategory::Analytics, db_type: "mysql", default_port: 9030, default_user: "root", local_file: false, icon: "doris", driver_profile: Some("doris") },
    DatabaseTypeSpec { key: "selectdb", label: "SelectDB", category: DatabaseCategory::Analytics, db_type: "mysql", default_port: 9030, default_user: "root", local_file: false, icon: "selectdb", driver_profile: Some("selectdb") },
    DatabaseTypeSpec { key: "starrocks", label: "StarRocks", category: DatabaseCategory::Analytics, db_type: "mysql", default_port: 9030, default_user: "root", local_file: false, icon: "starrocks", driver_profile: Some("starrocks") },
    DatabaseTypeSpec { key: "saphana", label: "SAP HANA", category: DatabaseCategory::Analytics, db_type: "saphana", default_port: 30015, default_user: "SYSTEM", local_file: false, icon: "saphana", driver_profile: None },
    DatabaseTypeSpec { key: "teradata", label: "Teradata", category: DatabaseCategory::Analytics, db_type: "teradata", default_port: 1025, default_user: "", local_file: false, icon: "teradata", driver_profile: None },
    DatabaseTypeSpec { key: "vertica", label: "Vertica", category: DatabaseCategory::Analytics, db_type: "vertica", default_port: 5433, default_user: "dbadmin", local_file: false, icon: "vertica", driver_profile: None },
    DatabaseTypeSpec { key: "exasol", label: "Exasol", category: DatabaseCategory::Analytics, db_type: "exasol", default_port: 8563, default_user: "sys", local_file: false, icon: "exasol", driver_profile: None },
    DatabaseTypeSpec { key: "redshift", label: "Amazon Redshift", category: DatabaseCategory::Analytics, db_type: "redshift", default_port: 5439, default_user: "awsuser", local_file: false, icon: "redshift", driver_profile: None },
    DatabaseTypeSpec { key: "snowflake", label: "Snowflake", category: DatabaseCategory::Analytics, db_type: "snowflake", default_port: 443, default_user: "", local_file: false, icon: "snowflake", driver_profile: None },
    DatabaseTypeSpec { key: "trino", label: "Trino", category: DatabaseCategory::Analytics, db_type: "trino", default_port: 8080, default_user: "", local_file: false, icon: "trino", driver_profile: None },
    DatabaseTypeSpec { key: "prestosql", label: "PrestoSQL", category: DatabaseCategory::Analytics, db_type: "prestosql", default_port: 8080, default_user: "", local_file: false, icon: "prestosql", driver_profile: None },
    DatabaseTypeSpec { key: "hive", label: "Hive", category: DatabaseCategory::Analytics, db_type: "hive", default_port: 10000, default_user: "", local_file: false, icon: "hive", driver_profile: None },
    DatabaseTypeSpec { key: "kyuubi", label: "Apache Kyuubi", category: DatabaseCategory::Analytics, db_type: "kyuubi", default_port: 10009, default_user: "", local_file: false, icon: "kyuubi", driver_profile: None },
    DatabaseTypeSpec { key: "impala", label: "Apache Impala", category: DatabaseCategory::Analytics, db_type: "impala", default_port: 21050, default_user: "", local_file: false, icon: "impala", driver_profile: None },
    DatabaseTypeSpec { key: "spark", label: "Apache Spark", category: DatabaseCategory::Analytics, db_type: "spark", default_port: 10015, default_user: "", local_file: false, icon: "spark", driver_profile: None },
    DatabaseTypeSpec { key: "dremio", label: "Dremio", category: DatabaseCategory::Analytics, db_type: "jdbc", default_port: 31010, default_user: "", local_file: false, icon: "dremio", driver_profile: Some("dremio") },
    DatabaseTypeSpec { key: "kylin", label: "Kylin", category: DatabaseCategory::Analytics, db_type: "kylin", default_port: 7070, default_user: "ADMIN", local_file: false, icon: "kylin", driver_profile: None },
    DatabaseTypeSpec { key: "ignite", label: "Apache Ignite", category: DatabaseCategory::Analytics, db_type: "ignite", default_port: 10800, default_user: "", local_file: false, icon: "ignite", driver_profile: None },
    DatabaseTypeSpec { key: "ignite3", label: "Apache Ignite 3", category: DatabaseCategory::Analytics, db_type: "ignite3", default_port: 10800, default_user: "", local_file: false, icon: "ignite", driver_profile: None },
    DatabaseTypeSpec { key: "bigquery", label: "BigQuery", category: DatabaseCategory::Analytics, db_type: "bigquery", default_port: 443, default_user: "", local_file: false, icon: "bigquery", driver_profile: None },
    DatabaseTypeSpec { key: "databricks", label: "Databricks SQL", category: DatabaseCategory::Analytics, db_type: "databricks", default_port: 443, default_user: "token", local_file: false, icon: "databricks", driver_profile: None },
    DatabaseTypeSpec { key: "salesforce", label: "Salesforce", category: DatabaseCategory::Analytics, db_type: "salesforce", default_port: 443, default_user: "", local_file: false, icon: "salesforce", driver_profile: None },
    DatabaseTypeSpec { key: "tidb", label: "TiDB", category: DatabaseCategory::Domestic, db_type: "mysql", default_port: 4000, default_user: "root", local_file: false, icon: "tidb", driver_profile: Some("tidb") },
    DatabaseTypeSpec { key: "oceanbase", label: "OceanBase", category: DatabaseCategory::Domestic, db_type: "mysql", default_port: 2883, default_user: "root", local_file: false, icon: "oceanbase", driver_profile: Some("oceanbase") },
    DatabaseTypeSpec { key: "opentenbase", label: "OpenTenBase", category: DatabaseCategory::Domestic, db_type: "postgres", default_port: 11000, default_user: "opentenbase", local_file: false, icon: "opentenbase", driver_profile: Some("opentenbase") },
    DatabaseTypeSpec { key: "goldendb", label: "金篆 GoldenDB", category: DatabaseCategory::Domestic, db_type: "goldendb", default_port: 3306, default_user: "root", local_file: false, icon: "goldendb", driver_profile: None },
    DatabaseTypeSpec { key: "tdsql", label: "TDSQL", category: DatabaseCategory::Domestic, db_type: "mysql", default_port: 3306, default_user: "root", local_file: false, icon: "tdsql", driver_profile: Some("tdsql") },
    DatabaseTypeSpec { key: "polardb", label: "PolarDB (MySQL)", category: DatabaseCategory::Domestic, db_type: "mysql", default_port: 3306, default_user: "root", local_file: false, icon: "polardb", driver_profile: Some("polardb") },
    DatabaseTypeSpec { key: "greatsql", label: "GreatSQL", category: DatabaseCategory::Domestic, db_type: "mysql", default_port: 3306, default_user: "root", local_file: false, icon: "greatsql", driver_profile: Some("greatsql") },
    DatabaseTypeSpec { key: "dm", label: "达梦 Dameng", category: DatabaseCategory::Domestic, db_type: "dameng", default_port: 5236, default_user: "SYSDBA", local_file: false, icon: "dm", driver_profile: None },
    DatabaseTypeSpec { key: "kingbase", label: "金仓 KingbaseES", category: DatabaseCategory::Domestic, db_type: "kingbase", default_port: 54321, default_user: "system", local_file: false, icon: "kingbase", driver_profile: None },
    DatabaseTypeSpec { key: "opengauss", label: "openGauss", category: DatabaseCategory::Domestic, db_type: "opengauss", default_port: 5432, default_user: "gaussdb", local_file: false, icon: "opengauss", driver_profile: None },
    DatabaseTypeSpec { key: "gaussdb", label: "GaussDB", category: DatabaseCategory::Domestic, db_type: "gaussdb", default_port: 5432, default_user: "gaussdb", local_file: false, icon: "gaussdb", driver_profile: None },
    DatabaseTypeSpec { key: "gbase", label: "南大通用 GBase", category: DatabaseCategory::Domestic, db_type: "gbase", default_port: 5258, default_user: "gbasedbt", local_file: false, icon: "gbase", driver_profile: None },
    DatabaseTypeSpec { key: "highgo", label: "瀚高 HighGo", category: DatabaseCategory::Domestic, db_type: "highgo", default_port: 5866, default_user: "highgo", local_file: false, icon: "highgo", driver_profile: None },
    DatabaseTypeSpec { key: "kwdb", label: "KWDB", category: DatabaseCategory::Domestic, db_type: "kwdb", default_port: 26257, default_user: "root", local_file: false, icon: "kwdb", driver_profile: None },
    DatabaseTypeSpec { key: "uxdb", label: "优炫 UXDB", category: DatabaseCategory::Domestic, db_type: "uxdb", default_port: 52025, default_user: "uxdb", local_file: false, icon: "uxdb", driver_profile: None },
    DatabaseTypeSpec { key: "yashandb", label: "崖山 YashanDB", category: DatabaseCategory::Domestic, db_type: "yashandb", default_port: 1688, default_user: "sys", local_file: false, icon: "yashandb", driver_profile: None },
    DatabaseTypeSpec { key: "vastbase", label: "海量 Vastbase", category: DatabaseCategory::Domestic, db_type: "vastbase", default_port: 5432, default_user: "vastbase", local_file: false, icon: "vastbase", driver_profile: None },
    DatabaseTypeSpec { key: "transwarp-inceptor", label: "星环Inceptor", category: DatabaseCategory::Domestic, db_type: "transwarp", default_port: 10000, default_user: "", local_file: false, icon: "transwarp-inceptor", driver_profile: None },
    DatabaseTypeSpec { key: "argo", label: "ArgoDB", category: DatabaseCategory::Domestic, db_type: "argo", default_port: 10000, default_user: "", local_file: false, icon: "argo", driver_profile: None },
    DatabaseTypeSpec { key: "sundb", label: "科蓝 SUNDB", category: DatabaseCategory::Domestic, db_type: "sundb", default_port: 22000, default_user: "root", local_file: false, icon: "sundb", driver_profile: None },
    DatabaseTypeSpec { key: "oscar", label: "神通 OSCAR", category: DatabaseCategory::Domestic, db_type: "oscar", default_port: 2003, default_user: "SYSDBA", local_file: false, icon: "oscar", driver_profile: None },
    DatabaseTypeSpec { key: "xugu", label: "虚谷 XuguDB", category: DatabaseCategory::Domestic, db_type: "xugu", default_port: 5138, default_user: "", local_file: false, icon: "xugu", driver_profile: None },
    DatabaseTypeSpec { key: "sqlite", label: "SQLite", category: DatabaseCategory::Lightweight, db_type: "sqlite", default_port: 0, default_user: "", local_file: true, icon: "sqlite", driver_profile: None },
    DatabaseTypeSpec { key: "duckdb", label: "DuckDB", category: DatabaseCategory::Lightweight, db_type: "duckdb", default_port: 0, default_user: "", local_file: true, icon: "duckdb", driver_profile: None },
    DatabaseTypeSpec { key: "access", label: "Microsoft Access", category: DatabaseCategory::Lightweight, db_type: "access", default_port: 0, default_user: "", local_file: true, icon: "access", driver_profile: None },
    DatabaseTypeSpec { key: "h2", label: "H2", category: DatabaseCategory::Lightweight, db_type: "h2", default_port: 0, default_user: "sa", local_file: true, icon: "h2", driver_profile: None },
    DatabaseTypeSpec { key: "turso", label: "Turso", category: DatabaseCategory::Lightweight, db_type: "turso", default_port: 443, default_user: "", local_file: false, icon: "turso", driver_profile: None },
    DatabaseTypeSpec { key: "rqlite", label: "RQLite", category: DatabaseCategory::Lightweight, db_type: "rqlite", default_port: 4001, default_user: "", local_file: false, icon: "rqlite", driver_profile: None },
    DatabaseTypeSpec { key: "cloudflare-d1", label: "Cloudflare D1", category: DatabaseCategory::Lightweight, db_type: "cloudflare-d1", default_port: 443, default_user: "", local_file: false, icon: "cloudflare-d1", driver_profile: None },
    DatabaseTypeSpec { key: "mongodb", label: "MongoDB", category: DatabaseCategory::Document, db_type: "mongodb", default_port: 27017, default_user: "", local_file: false, icon: "mongodb", driver_profile: None },
    DatabaseTypeSpec { key: "dynamodb", label: "Amazon DynamoDB", category: DatabaseCategory::Document, db_type: "dynamodb", default_port: 443, default_user: "", local_file: false, icon: "dynamodb", driver_profile: None },
    DatabaseTypeSpec { key: "redis", label: "Redis", category: DatabaseCategory::Document, db_type: "redis", default_port: 6379, default_user: "", local_file: false, icon: "redis", driver_profile: None },
    DatabaseTypeSpec { key: "valkey", label: "Valkey", category: DatabaseCategory::Document, db_type: "redis", default_port: 6379, default_user: "", local_file: false, icon: "valkey", driver_profile: Some("valkey") },
    DatabaseTypeSpec { key: "elasticsearch", label: "Elasticsearch", category: DatabaseCategory::Document, db_type: "elasticsearch", default_port: 9200, default_user: "", local_file: false, icon: "elasticsearch", driver_profile: None },
    DatabaseTypeSpec { key: "easysearch", label: "Easysearch", category: DatabaseCategory::Document, db_type: "easysearch", default_port: 9200, default_user: "", local_file: false, icon: "easysearch", driver_profile: None },
    DatabaseTypeSpec { key: "meilisearch", label: "Meilisearch", category: DatabaseCategory::Document, db_type: "meilisearch", default_port: 7700, default_user: "", local_file: false, icon: "meilisearch", driver_profile: None },
    DatabaseTypeSpec { key: "solr", label: "Apache Solr", category: DatabaseCategory::Document, db_type: "solr", default_port: 8983, default_user: "", local_file: false, icon: "solr", driver_profile: None },
    DatabaseTypeSpec { key: "couchdb", label: "Apache CouchDB", category: DatabaseCategory::Document, db_type: "couchdb", default_port: 5984, default_user: "", local_file: false, icon: "couchdb", driver_profile: None },
    DatabaseTypeSpec { key: "cassandra", label: "Cassandra", category: DatabaseCategory::Document, db_type: "cassandra", default_port: 9042, default_user: "cassandra", local_file: false, icon: "cassandra", driver_profile: None },
    DatabaseTypeSpec { key: "hbase", label: "Apache HBase", category: DatabaseCategory::Document, db_type: "hbase", default_port: 8080, default_user: "", local_file: false, icon: "hbase", driver_profile: None },
    DatabaseTypeSpec { key: "manticoresearch", label: "Manticore Search", category: DatabaseCategory::Document, db_type: "manticoresearch", default_port: 9306, default_user: "root", local_file: false, icon: "manticoresearch", driver_profile: None },
    DatabaseTypeSpec { key: "neo4j", label: "Neo4j", category: DatabaseCategory::GraphAi, db_type: "neo4j", default_port: 7687, default_user: "neo4j", local_file: false, icon: "neo4j", driver_profile: None },
    DatabaseTypeSpec { key: "nebula", label: "NebulaGraph", category: DatabaseCategory::GraphAi, db_type: "nebula", default_port: 9669, default_user: "root", local_file: false, icon: "nebula", driver_profile: None },
    DatabaseTypeSpec { key: "qdrant", label: "Qdrant", category: DatabaseCategory::GraphAi, db_type: "qdrant", default_port: 6333, default_user: "", local_file: false, icon: "qdrant", driver_profile: None },
    DatabaseTypeSpec { key: "milvus", label: "Milvus", category: DatabaseCategory::GraphAi, db_type: "milvus", default_port: 19530, default_user: "root", local_file: false, icon: "milvus", driver_profile: None },
    DatabaseTypeSpec { key: "weaviate", label: "Weaviate", category: DatabaseCategory::GraphAi, db_type: "weaviate", default_port: 8080, default_user: "", local_file: false, icon: "weaviate", driver_profile: None },
    DatabaseTypeSpec { key: "chromadb", label: "ChromaDB", category: DatabaseCategory::GraphAi, db_type: "chromadb", default_port: 8000, default_user: "", local_file: false, icon: "chromadb", driver_profile: None },
    DatabaseTypeSpec { key: "influxdb", label: "InfluxDB", category: DatabaseCategory::Timeseries, db_type: "influxdb", default_port: 8086, default_user: "", local_file: false, icon: "influxdb", driver_profile: None },
    DatabaseTypeSpec { key: "influxdb3", label: "InfluxDB 3.x", category: DatabaseCategory::Timeseries, db_type: "influxdb3", default_port: 8181, default_user: "", local_file: false, icon: "influxdb", driver_profile: None },
    DatabaseTypeSpec { key: "tdengine", label: "TDengine", category: DatabaseCategory::Timeseries, db_type: "tdengine", default_port: 6041, default_user: "root", local_file: false, icon: "tdengine", driver_profile: None },
    DatabaseTypeSpec { key: "cnosdb", label: "CnosDB", category: DatabaseCategory::Timeseries, db_type: "cnosdb", default_port: 8902, default_user: "root", local_file: false, icon: "cnosdb", driver_profile: None },
    DatabaseTypeSpec { key: "questdb", label: "QuestDB", category: DatabaseCategory::Timeseries, db_type: "questdb", default_port: 8812, default_user: "questdb", local_file: false, icon: "questdb", driver_profile: None },
    DatabaseTypeSpec { key: "iotdb", label: "Apache IoTDB", category: DatabaseCategory::Timeseries, db_type: "iotdb", default_port: 6667, default_user: "root", local_file: false, icon: "iotdb", driver_profile: None },
    DatabaseTypeSpec { key: "victoriametrics", label: "VictoriaMetrics", category: DatabaseCategory::Timeseries, db_type: "victoriametrics", default_port: 8428, default_user: "", local_file: false, icon: "victoriametrics", driver_profile: None },
    DatabaseTypeSpec { key: "mq", label: "Apache Pulsar", category: DatabaseCategory::MessageQueue, db_type: "mq", default_port: 8080, default_user: "", local_file: false, icon: "pulsar", driver_profile: Some("pulsar") },
    DatabaseTypeSpec { key: "kafka", label: "Apache Kafka", category: DatabaseCategory::MessageQueue, db_type: "mq", default_port: 9092, default_user: "", local_file: false, icon: "kafka", driver_profile: Some("kafka") },
    DatabaseTypeSpec { key: "rocketmq", label: "Apache RocketMQ", category: DatabaseCategory::MessageQueue, db_type: "mq", default_port: 9876, default_user: "", local_file: false, icon: "rocketmq", driver_profile: Some("rocketmq") },
    DatabaseTypeSpec { key: "rabbitmq", label: "RabbitMQ", category: DatabaseCategory::MessageQueue, db_type: "mq", default_port: 5672, default_user: "", local_file: false, icon: "rabbitmq", driver_profile: Some("rabbitmq") },
    DatabaseTypeSpec { key: "mqtt", label: "MQTT", category: DatabaseCategory::MessageQueue, db_type: "mqtt", default_port: 1883, default_user: "", local_file: false, icon: "mqtt", driver_profile: None },
    DatabaseTypeSpec { key: "etcd", label: "etcd", category: DatabaseCategory::RegistryConfig, db_type: "etcd", default_port: 2379, default_user: "", local_file: false, icon: "etcd", driver_profile: None },
    DatabaseTypeSpec { key: "zookeeper", label: "Apache ZooKeeper", category: DatabaseCategory::RegistryConfig, db_type: "zookeeper", default_port: 2181, default_user: "", local_file: false, icon: "zookeeper", driver_profile: None },
    DatabaseTypeSpec { key: "nacos", label: "Nacos", category: DatabaseCategory::RegistryConfig, db_type: "nacos", default_port: 8848, default_user: "nacos", local_file: false, icon: "nacos", driver_profile: None },
    DatabaseTypeSpec { key: "consul", label: "Consul", category: DatabaseCategory::RegistryConfig, db_type: "consul", default_port: 8500, default_user: "", local_file: false, icon: "consul", driver_profile: None },
];

fn database_type(key: &str) -> DatabaseTypeSpec {
    DATABASE_TYPES
        .iter()
        .find(|spec| spec.key == key)
        .copied()
        .unwrap_or(DATABASE_TYPES[0])
}

struct ProductionDatabasePicker {
    databases: Vec<String>,
    selected: std::collections::HashSet<String>,
    loading: bool,
    error: Option<String>,
    search: Entity<InputState>,
}

struct WidthDialog {
    target: WidthTarget,
    input: Entity<InputState>,
    error: Option<String>,
}

struct ConnectionColorDialog {
    connection_id: String,
    picker: Entity<ColorPickerState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectionDialogStep {
    Pick,
    Form,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectionFormTab {
    Basic,
    Tls,
    Transport,
    Advanced,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectionDialogBusy {
    Test,
    Save,
    InstallDriver,
}

#[derive(Clone, PartialEq, Eq)]
struct ConnectionFormSnapshot {
    type_key: String,
    name: String,
    host: String,
    port: String,
    username: String,
    password: String,
    database: String,
    ssl: bool,
    save_password: bool,
    nacos_implementation: String,
    nacos_version: String,
    nacos_api_plane: String,
    nacos_server: String,
    nacos_auth: String,
    nacos_username: String,
    nacos_password: String,
    nacos_context_path: String,
    nacos_page_size: String,
    nacos_metrics_mode: String,
    nacos_metrics_url: String,
    nacos_tls_skip_verify: bool,
    nacos_history_enabled: bool,
    nacos_console_addr: String,
    nacos_console_auth: String,
    nacos_console_username: String,
    nacos_console_password: String,
    fields: Vec<(String, String)>,
    salesforce_access_token: String,
    salesforce_refresh_token: String,
}

struct NewConnectionDialog {
    id: String,
    editing_config: Option<serde_json::Value>,
    step: ConnectionDialogStep,
    form_tab: ConnectionFormTab,
    category: DatabaseCategory,
    selected: DatabaseTypeSpec,
    search: Entity<InputState>,
    name: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    database: Entity<InputState>,
    ssl: bool,
    save_password: bool,
    nacos_implementation: String,
    nacos_version: String,
    nacos_api_plane: String,
    nacos_server: Entity<InputState>,
    nacos_auth: String,
    nacos_username: Entity<InputState>,
    nacos_password: Entity<InputState>,
    nacos_context_path: Entity<InputState>,
    nacos_page_size: Entity<InputState>,
    nacos_metrics_mode: String,
    nacos_metrics_url: Entity<InputState>,
    nacos_tls_skip_verify: bool,
    nacos_history_enabled: bool,
    nacos_console_addr: Entity<InputState>,
    nacos_console_auth: String,
    nacos_console_username: Entity<InputState>,
    nacos_console_password: Entity<InputState>,
    fields: Vec<connection_form::FormFieldState>,
    salesforce_access_token: String,
    salesforce_refresh_token: String,
    salesforce_device_code: Option<String>,
    salesforce_user_code: Option<String>,
    salesforce_verification_uri: Option<String>,
    salesforce_status: Option<String>,
    salesforce_busy: bool,
    original: ConnectionFormSnapshot,
    busy: Option<ConnectionDialogBusy>,
    result: Option<(bool, String)>,
    driver_install_error: Option<String>,
}

struct Omdb {
    connections: Vec<Connection>,
    folders: Vec<SidebarFolder>,
    connection_order: Vec<String>,
    open_folders: HashSet<String>,
    stars: Vec<String>,
    connection_profiles: HashMap<String, Vec<ConnectionProfile>>,
    active_profiles: HashMap<String, String>,
    sidebar_layout_root: serde_json::Value,
    show_empty_databases: bool,
    database_has_tables: HashMap<String, bool>,
    /// Sizes returned by omdb-core, keyed as `connection|database|table`.
    table_sizes: HashMap<String, String>,
    error: Option<String>,
    quick_palette: Option<crate::views::quick_palette::QuickPaletteState>,
    open_connections: HashSet<String>,
    databases: HashMap<String, Vec<String>>,
    open_databases: HashSet<String>,
    tables: HashMap<String, Vec<String>>,
    database_objects: HashMap<String, DatabaseObjects>,
    selected: Option<TreeSelection>,
    tabs: Vec<Tab>,
    active: Option<usize>,
    columns: Vec<String>,
    rows: Vec<Vec<CellValue>>,
    loading: bool,
    /// Bumped whenever a new tree snapshot is requested; late responses from
    /// an older request are dropped instead of overwriting fresh state.
    load_epoch: u64,
    running_query: Option<String>,
    cancel_requested: Option<String>,
    grid: Option<Entity<TableState<GridDelegate>>>,
    /// Loaded table surfaces, keyed by tab. Switching tabs restores one of
    /// these instead of fetching the same page again.
    table_results: HashMap<String, TableResultState>,
    queries: Vec<QueryTab>,
    active_query: Option<usize>,
    next_query: u64,
    show_query: bool,
    /// The file import wizard, while its window is open.
    import_wizard: Option<crate::views::import_wizard::ImportWizard>,
    /// The import wizard's own window, when one is open.
    import_window: Option<gpui_kit::AnyWindowHandle>,
    /// Tab content a fresh window should open once its connections arrive.
    /// Taken on the first render that can act on it.
    pending_initial: Option<InitialTab>,
    /// A window created by "move tab to new window" shows the tab's page
    /// alone, without the sidebar, the tab strip or the window rails.
    detached: bool,
    /// Last main-window size observed during resize and the trailing debounce
    /// task that flushes it without dropping the final frame of a drag.
    last_window_size: (f32, f32),
    window_save_task: Option<gpui_kit::Task<()>>,
    schemas: HashMap<String, Vec<String>>,
    result_tab: ResultTab,
    query_info: Option<QueryInfo>,
    query_edit: Option<QueryEditTarget>,
    query_split: f32,
    query_bounds: Rc<Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    query_connection_open: bool,
    query_database_open: bool,
    query_table_open: bool,
    search: Entity<InputState>,
    /// The theme picker's search field and scroll position, plus whether the
    /// picker popover is showing.
    theme_search: Entity<InputState>,
    theme_picker_open: bool,
    /// In-process MCP confirmations waiting for the person's answer.
    pending_approvals: Vec<approval::PendingApproval>,
    filter: String,
    sidebar_open: bool,
    sidebar_mounted: bool,
    sidebar_anim_epoch: u64,
    sidebar_width: f32,
    sidebar_focus_handle: FocusHandle,
    shell_bounds: Rc<Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    notice: Option<String>,
    notice_id: u64,
    tools_open: bool,
    query_ms: Option<u128>,
    query_affected_rows: Option<u64>,
    query_truncated: bool,
    query_messages: Vec<omdb_core::types::QueryMessage>,
    /// Multi-statement run results, shared across tabs via `QueryResultState`.
    query_results: Vec<StatementResult>,
    query_selected_result: usize,
    column_meta: Vec<ColumnMeta>,
    show_comments: bool,
    grid_show_types: bool,
    grid_zoom: f32,
    grid_stripe: bool,
    grid_row_density: String,
    null_display_text: String,
    confirm_close_dirty_tab: bool,
    confirm_dangerous_sql: bool,
    preview_sql_before_save: bool,
    query_run_mode: String,
    grid_row_height: f32,
    /// Header height follows the data font, not the user's row-height choice.
    grid_header_height: f32,
    grid_viewport: Rc<Cell<f32>>,
    /// What the SQL editor can complete: keywords, tables and columns, as
    /// (text, detail) pairs. Shared with the editor rather than pushed into it,
    /// so a table opened in another tab is completable here without a message.
    sql_suggestions: std::rc::Rc<std::cell::RefCell<Vec<(String, String)>>>,
    /// Columns already fetched for tables named in a query, keyed by
    /// (connection, database, schema, table). The query editor asks for these
    /// as soon as a FROM/JOIN name appears, before the query ever runs.
    table_columns: HashMap<(String, String, String, String), Vec<ColumnMeta>>,
    /// The same keys currently being fetched, so typing a table name does not
    /// launch one request per keystroke.
    table_columns_loading: HashSet<(String, String, String, String)>,
    /// (tables known, columns known, cached query tables, active query), to
    /// rebuild the completion list only when one of those sets changed. The
    /// pane rebuilds a frame's list from the live state, so a database fetched
    /// by the sidebar is completable without any code path having to remember
    /// to say so.
    sql_suggestions_signature: std::cell::Cell<(usize, usize, usize, u64)>,
    /// How many rows a query run asks for. The results toolbar offers a few
    /// sizes, the way every database client does.
    query_limit: usize,
    /// Rows per page for table data, independent of the query limit.
    table_page_size: usize,
    /// The main workspace window, used to host the connection form dialog
    /// while the type-picker window is closed.
    main_window: Option<gpui_kit::AnyWindowHandle>,
    /// The open settings window, if any. Clicking the gear again focuses it.
    settings_window: Option<gpui_kit::AnyWindowHandle>,
    /// The open new/edit connection window, if any.
    connection_window: Option<gpui_kit::AnyWindowHandle>,
    width_dialog: Option<WidthDialog>,
    connection_color_dialog: Option<ConnectionColorDialog>,
    connection_dialog: Option<NewConnectionDialog>,
    production_database_picker: Option<ProductionDatabasePicker>,
    user_admin_tabs: HashMap<String, Entity<crate::views::user_admin::UserAdminView>>,
    keymap_tabs: HashMap<String, Entity<crate::views::keymap::KeymapView>>,
    mcp_history_tabs: HashMap<String, Entity<crate::views::mcp_history::McpHistoryView>>,
    query_history_tabs: HashMap<String, Entity<crate::views::query_history::QueryHistoryView>>,
    schema_sync_tabs: HashMap<String, Entity<crate::views::schema_sync::SchemaSyncView>>,
    data_sync_tabs: HashMap<String, Entity<crate::views::data_sync::DataSyncView>>,
    er_diagram_tabs: HashMap<String, Entity<crate::views::er_diagram::ErDiagramView>>,
    redis_tabs: HashMap<String, Entity<crate::views::redis_browser::RedisBrowserView>>,
    table_designer_tabs: HashMap<String, Entity<crate::views::table_designer::TableDesignerView>>,
    redis_db_key_counts: HashMap<String, Option<u64>>,
    /// Group that receives the next connection created from its “新建连接”.
    new_connection_folder: Option<String>,
    text_prompt: Option<TextPromptDialog>,
    confirm_dialog: Option<ConfirmDialog>,
    pending_edits: HashMap<(usize, usize), PendingEdit>,
    new_rows: HashSet<usize>,
    /// Cells of pending new rows that were explicitly staged.
    new_row_staged: HashSet<(usize, usize)>,
    pending_deletes: HashMap<usize, Vec<(String, String, CellValue)>>,
    saving: bool,
    update: Option<UpdateInfo>,
    latest_update: Option<omdb_core::update::UpdateInfo>,
    search_open: bool,
    filters_visible: bool,
    filter_split: f32,
    filter_bounds: Rc<Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    props_open: bool,
    /// Bumped by `hide_props_now` so the spring remounts at its resting value
    /// instead of animating a previous tab's open/closed state.
    props_instant_epoch: u64,
    props_split: f32,
    /// True once the user dragged the inspector split. Until then the split
    /// follows the 460pt default as the window resizes.
    props_split_custom: bool,
    content_bounds: Rc<Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    props_tab: PropsTab,
    /// The inspector strip's second half toggles between the selected row's
    /// fields and the table structure; true shows the structure tabs.
    props_loading: bool,
    props_error: Option<String>,
    props: TableProps,
    props_editor: Option<Entity<EditorState>>,
    props_target: Option<String>,
    /// The stored preference: `system` or one of the concrete locale codes.
    language_choice: String,
    /// The concrete locale the UI is running in, after resolving `system`.
    language: String,
    theme: theme::ThemeChoice,
    /// The imported theme in force, if any: set when the user picks one from the
    /// theme list, and cleared when they pick one of the built-in choices.
    theme_name: Option<String>,
    /// See [`PendingTheme`].
    pub(crate) pending_theme: Option<PendingTheme>,
    focus_handle: FocusHandle,
    tree_scroll: ScrollHandle,
    tab_scroll: ScrollHandle,
    tree_row_count: std::cell::Cell<usize>,
    table_where: Entity<InputState>,
    table_order: Entity<InputState>,
    table_page: usize,
    table_has_more: bool,
    table_total_rows: Option<u64>,
    /// Cell shown in the reference-style row inspector.
    selected_row: usize,
    selected_column: usize,
    where_value: String,
    where_open: bool,
    where_suppress_open: bool,
    where_selected: usize,
    order_value: String,
    order_open: bool,
    order_suppress_open: bool,
    order_selected: usize,
}

/// A theme picked from the menu, waiting to be applied.
///
/// The settings menu is a window of its own, and `WeakEntity::update_in` looks
/// up the window a view lives in (`entity_map.rs:819`): called from the menu's
/// window it finds no `Omdb` window and returns an error, which the menu had no
/// choice but to swallow. So the pick is recorded here and applied by the window
/// that owns the view, on its next frame.
#[derive(Clone, Debug)]
pub(crate) struct PendingTheme {
    pub(crate) choice: Option<theme::ThemeChoice>,
    pub(crate) name: Option<String>,
}

impl Omdb {
    pub(crate) fn is_redis_connection(&self, connection_id: &str) -> bool {
        self.connections
            .iter()
            .any(|connection| connection.id == connection_id && connection.db_type.eq_ignore_ascii_case("redis"))
    }

    /// Modal asking the person to allow one high-risk MCP call. The MCP server
    /// is blocked on this answer inside the process, so the modal always wins
    /// focus and never dismisses without an explicit choice.
    pub(crate) fn approval_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono = cx.theme().mono_font_family.clone();
        let Some(pending) = self.pending_approvals.first() else {
            return div().into_any_element();
        };
        let (title, meta, detail, is_sql) = match &pending.kind {
            approval::ApprovalKind::Sql {
                connection_id,
                database,
                sql,
            } => {
                let name = self
                    .connections
                    .iter()
                    .find(|connection| &connection.id == connection_id)
                    .map(|connection| connection.name.clone())
                    .unwrap_or_else(|| connection_id.clone());
                let meta = if database.is_empty() {
                    name
                } else {
                    format!("{name} · {database}")
                };
                (
                    tr("允许执行这段高风险 SQL？").to_string(),
                    meta,
                    sql.clone(),
                    true,
                )
            }
            approval::ApprovalKind::Tool { request } => {
                let name = request
                    .connection_id
                    .as_ref()
                    .and_then(|id| {
                        self.connections
                            .iter()
                            .find(|connection| &connection.id == id)
                            .map(|connection| connection.name.clone())
                    });
                let meta = match (name, request.database.clone(), request.plugin.clone()) {
                    (Some(connection), Some(database), _) => format!("{connection} · {database}"),
                    (Some(connection), None, _) => connection,
                    (None, _, Some(plugin)) => plugin,
                    _ => String::new(),
                };
                (
                    trf("允许 MCP 调用 {tool}？", &[("tool", request.tool.clone())]),
                    meta,
                    request.detail.clone(),
                    false,
                )
            }
        };
        let queue = self.pending_approvals.len();
        let deny = cx.entity().downgrade();
        let allow = cx.entity().downgrade();
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(gpui_kit::black().opacity(0.45))
                    .occlude(),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        v_flex()
                            .w(px(560.))
                            .max_h(px(600.))
                            .occlude()
                            .popover_style(cx)
                            .overflow_hidden()
                            .p_4()
                            .gap_3()
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title),
                                    ),
                            )
                            .when(!meta.is_empty(), |this| {
                                this.child(
                                    div()
                                        .w_full()
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child(meta),
                                )
                            })
                            .child(
                                div()
                                    .id("approval-detail")
                                    .w_full()
                                    .max_h(px(320.))
                                    .overflow_y_scroll()
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(colors.border)
                                    .p_2()
                                    .font_family(mono)
                                    .text_xs()
                                    .child(detail),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_end()
                                    .gap_3()
                                    .when(queue > 1, |this| {
                                        this.child(
                                            div()
                                                .flex_1()
                                                .text_xs()
                                                .text_color(colors.muted_foreground)
                                                .child(trf(
                                                    "还有 {count} 个请求",
                                                    &[("count", (queue - 1).to_string())],
                                                )),
                                        )
                                    })
                                    .child(
                                        Button::new("mcp-approval-deny")
                                            .outline()
                                            .with_size(ui::tokens::CONTROL_SIZE)
                                            .label(tr("拒绝"))
                                            .on_click(move |_, _, cx| {
                                                let _ = deny.update(cx, |view, cx| {
                                                    view.resolve_approval(false, cx)
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new("mcp-approval-allow")
                                            .primary()
                                            .with_size(ui::tokens::CONTROL_SIZE)
                                            .label(if is_sql {
                                                tr("允许执行")
                                            } else {
                                                tr("允许")
                                            })
                                            .on_click(move |_, _, cx| {
                                                let _ = allow.update(cx, |view, cx| {
                                                    view.resolve_approval(true, cx)
                                                });
                                            }),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn resolve_approval(&mut self, allow: bool, cx: &mut Context<Self>) {
        if self.pending_approvals.is_empty() {
            return;
        }
        let pending = self.pending_approvals.remove(0);
        pending.resolve(allow);
        cx.notify();
    }

    /// The whole window for a tab moved out of the shell: a title strip that
    /// keeps the traffic lights clear, then that tab's page and pager. No
    /// sidebar, no tab strip, no inspector.
    fn detached_window(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let title = self.detached_title();
        // The content card is the table page plus the inspector it toggles.
        // Without it the "table properties" button in the filter bar would
        // flip a flag nothing draws.
        let body: gpui_kit::AnyElement = if self.tabs.is_empty() && self.queries.is_empty() {
            Self::loading_state(tr("正在打开…"), colors).into_any_element()
        } else {
            self.content_card(cx).into_any_element()
        };
        v_flex()
            .size_full()
            .key_context("Workspace")
            .track_focus(&self.focus_handle)
            .text_sm()
            .bg(crate::theme::pane(cx))
            .text_color(colors.foreground)
            // The shell's root owns this shortcut; a query moved into its own
            // window still has to run from the editor.
            .on_action(cx.listener(|this, _: &RunQuery, window, cx| {
                if this.show_query {
                    this.run_query(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Save, window, cx| {
                this.save_active_context(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SaveSqlFileAs, _, cx| {
                this.save_sql_file_as(cx);
            }))
            .on_action(cx.listener(|this, _: &StopQuery, _, cx| this.stop_query(cx)))
            .on_action(
                cx.listener(|this, _: &CloseTab, window, cx| {
                    this.close_active_tab(window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &gpui_kit::component::input::Copy, window, cx| {
                if gpui_kit::component::WindowExt::focused_input(window, cx).is_none() {
                    let _ = this.copy_grid_selection(cx);
                }
            }))
            .child(
                h_flex()
                    .id("detached-titlebar")
                    .h(px(ui::tokens::TITLEBAR_HEIGHT))
                    .flex_none()
                    .w_full()
                    .items_center()
                    .pl(px(ui::tokens::TITLEBAR_LEADING_INSET))
                    .pr_2()
                    .gap_2()
                    .bg(colors.sidebar)
                    .border_b_1()
                    .border_color(colors.border)
                    // Same behaviour as the main titlebar: drag to move,
                    // double-click to zoom.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .on_click(|event, window, _| {
                        if event.click_count() >= 2 {
                            window.zoom_window();
                        }
                    })
                    .child(div().min_w_0().truncate().child(title)),
            )
            .child(body)
            .when(self.shows_table_statusbar(), |this| {
                this.child(self.reference_statusbar(cx))
            })
            .when(!self.pending_approvals.is_empty(), |this| {
                this.child(self.approval_overlay(cx))
            })
    }

    fn shows_table_statusbar(&self) -> bool {
        self.grid.is_some()
            && (self.show_query
                || self
                    .active
                    .and_then(|idx| self.tabs.get(idx))
                    .is_some_and(|tab| tab.kind == TabKind::Table))
    }

    fn detached_title(&self) -> String {
        if let Some(initial) = &self.pending_initial {
            return initial.window_title();
        }
        if self.show_query {
            self.active_query
                .and_then(|index| self.queries.get(index))
                .map(|query| query.title.clone())
        } else {
            self.active
                .and_then(|index| self.tabs.get(index))
                .map(|tab| tab.title.clone())
        }
        .unwrap_or_else(|| "Omdb".to_string())
    }
}

impl Render for Omdb {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A window opened by "move tab to new window" starts empty and learns
        // its tab here: the connection list arrives asynchronously, so the
        // content can only be opened once that list names the connection.
        let initial_ready = match &self.pending_initial {
            Some(InitialTab::Table { connection_id, .. })
            | Some(InitialTab::Database { connection_id, .. }) => self
                .connections
                .iter()
                .any(|connection| &connection.id == connection_id),
            Some(InitialTab::Query { connection_id, .. }) => {
                connection_id.is_empty()
                    || self
                        .connections
                        .iter()
                        .any(|connection| &connection.id == connection_id)
            }
            None => false,
        };
        if initial_ready {
            if let Some(initial) = self.pending_initial.take() {
                self.open_initial_tab(initial, window, cx);
            }
        }
        if let Some(pending) = self.pending_theme.take() {
            match (pending.choice, pending.name) {
                (_, Some(name)) => self.set_theme_named(&name, window, cx),
                (Some(choice), None) => self.set_theme(choice, window, cx),
                (None, None) => {}
            }
        }
        if self.detached {
            return self.detached_window(cx).into_any_element();
        }
        let colors = cx.theme().colors;
        let target_width = self.sidebar_width.clamp(
            ui::tokens::SIDEBAR_MIN_WIDTH,
            ui::tokens::SIDEBAR_MAX_WIDTH,
        );
        let sidebar_pane = div()
            .id("shell-sidebar-clip")
            .debug_selector(|| "shell-sidebar-clip".to_string())
            .relative()
            .flex()
            .justify_end()
            .h_full()
            .min_h_0()
            .flex_none()
            .overflow_hidden()
            .when(self.sidebar_mounted, |this| {
                let divider: gpui_kit::AnyElement = if self.sidebar_open {
                    gpui_kit::component::resize_handle::<SidebarDividerDrag, SidebarDividerDrag>(
                        "sidebar-resize-handle",
                        gpui_kit::Axis::Horizontal,
                    )
                    .inside(gpui_kit::component::resizable::HandleEdge::Trailing)
                    .on_drag(SidebarDividerDrag, |drag, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| drag.clone())
                    })
                    .on_double_click(cx.listener(|this, _, _, cx| {
                        this.sidebar_width = ui::tokens::SIDEBAR_DEFAULT_WIDTH;
                        cx.notify();
                    }))
                    .into_any_element()
                } else {
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .h_full()
                        .w(px(1.))
                        .bg(colors.border)
                        .into_any_element()
                };
                this.child(
                    div()
                        .relative()
                        .w(px(target_width))
                        .h_full()
                        .flex_none()
                        .track_focus(&self.sidebar_focus_handle)
                        .child(self.sidebar(cx))
                        .child(divider),
                )
            })
            .with_spring(
                "shell-sidebar-panel",
                gpui_kit::SpringAnimation::new(gpui_kit::SpringConfig::new(260., 30., 1.))
                    .to(if self.sidebar_open { 1. } else { 0. })
                    .with_epsilon(0.001),
                move |this, value| {
                    let progress = value.clamp(0., 1.);
                    this.w(px(target_width * progress)).opacity(progress)
                },
            );
        let shell_bounds = self.shell_bounds.clone();
        let shell = h_flex()
            .id("shell")
            // The titlebar sits above the shell. `size_full` here would
            // repeat the full window height below it and push the status
            // bar past the bottom edge, so the shell takes what is left.
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(colors.sidebar)
            .text_color(colors.foreground)
            .on_drag_move(cx.listener(
                |this, e: &gpui_kit::DragMoveEvent<SidebarDividerDrag>, _, cx| {
                    if !this.sidebar_open {
                        return;
                    }
                    let origin_x = this.shell_bounds.get().origin.x;
                    let width = f32::from(e.event.position.x - origin_x).clamp(
                        ui::tokens::SIDEBAR_MIN_WIDTH,
                        ui::tokens::SIDEBAR_MAX_WIDTH,
                    );
                    if (this.sidebar_width - width).abs() > 0.5 {
                        this.sidebar_width = width;
                        cx.notify();
                    }
                },
            ))
            .child(sidebar_pane)
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(self.tab_bar(cx))
                    .child(self.content_card(cx))
                    // No table, no table controls: the bar belongs to
                    // the grid, and on the empty state it is a row of
                    // buttons that do nothing.
                    .when(self.shows_table_statusbar(), |this| {
                        this.child(self.reference_statusbar(cx))
                    }),
            )
            .on_prepaint(move |value, _, _| shell_bounds.set(value));

        div()
            .relative()
            .size_full()
            .key_context("Workspace")
            .text_sm()
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &RefreshConnections, window, cx| {
                // On a users tab the shortcut refreshes the list in front of
                // the user, the same thing its context menu's 刷新 does.
                if let Some(view) = this.active_user_admin_view() {
                    view.update(cx, |view, cx| view.load_users(cx));
                } else {
                    // The tree and the open database lists come from reload;
                    // the visible table or database tab reloads separately.
                    this.reload(cx);
                    if !this.show_query {
                        this.load_active(window, cx);
                    }
                }
            }))
            .on_action(
                cx.listener(|this, _: &CloseTab, window, cx| {
                    this.close_active_tab(window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
                this.toggle_sidebar(window, cx);
            }))
            .on_action(cx.listener(|this, _: &UserAdminEdit, window, cx| {
                if let Some(view) = this.active_user_admin_view() {
                    view.update(cx, |view, cx| view.begin_edit(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &UserAdminCreate, window, cx| {
                if let Some(view) = this.active_user_admin_view() {
                    view.update(cx, |view, cx| view.begin_create(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &UserAdminDuplicate, window, cx| {
                if let Some(view) = this.active_user_admin_view() {
                    view.update(cx, |view, cx| view.duplicate_user(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &NewQuery, window, cx| this.open_query(window, cx)))
            .on_action(cx.listener(|this, _: &NewConnection, window, cx| {
                this.open_connection_dialog(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSqlFile, window, cx| {
                this.open_sql_file_from_menu(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenImportWizard, window, cx| {
                this.open_import_wizard(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ExportCsvAction, _, cx| {
                this.export_active(ExportFormat::Csv, cx);
            }))
            .on_action(cx.listener(|this, _: &ExportJsonAction, _, cx| {
                this.export_active(ExportFormat::Json, cx);
            }))
            .on_action(cx.listener(|this, _: &ExportXlsxAction, _, cx| {
                this.export_active(ExportFormat::Xlsx, cx);
            }))
            .on_action(cx.listener(|this, _: &ExportSqlAction, _, cx| {
                this.export_active(ExportFormat::SqlInsert, cx);
            }))
            .on_action(cx.listener(|this, _: &ExportMarkdownAction, _, cx| {
                this.export_active(ExportFormat::Markdown, cx);
            }))
            .on_action(cx.listener(|this, _: &RunQuery, window, cx| {
                if this.show_query {
                    this.run_query(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &StopQuery, _, cx| this.stop_query(cx)))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.cycle_tab(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                this.cycle_tab(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSidebarSearch, window, cx| {
                this.focus_sidebar_search(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Save, window, cx| {
                this.save_active_context(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SaveSqlFileAs, _, cx| {
                this.save_sql_file_as(cx);
            }))
            .on_action(cx.listener(|this, _: &FormatSql, window, cx| {
                this.format_query_sql(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ExplainQuery, window, cx| {
                if this.show_query {
                    this.explain_query(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSchemaSync, window, cx| {
                this.open_schema_sync_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenDataSync, window, cx| {
                this.open_data_sync_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenErDiagram, window, cx| {
                this.open_active_er_diagram_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings_page(crate::views::settings::PAGE_GENERAL, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenDriversSettings, window, cx| {
                this.open_settings_page(crate::views::settings::PAGE_DRIVERS, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenMcpSettings, window, cx| {
                this.open_settings_page(crate::views::settings::PAGE_MCP, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenAbout, window, cx| {
                this.open_settings_page(crate::views::settings::PAGE_ABOUT, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenMcpHistory, window, cx| {
                this.open_mcp_history_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenQueryHistory, window, cx| {
                this.open_query_history_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenQuickPalette, window, cx| {
                this.open_quick_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CheckForUpdates, window, cx| {
                this.check_for_updates_interactive(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenChangelog, window, cx| {
                this.open_changelog_dialog(window, cx);
            }))
            .on_action(cx.listener(|this, _: &TogglePropsPanel, window, cx| {
                this.toggle_props(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleGridTypes, _, cx| {
                this.toggle_grid_types(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleGridComments, _, cx| {
                this.toggle_grid_comments(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleEmptyDatabases, _, cx| {
                this.toggle_empty_databases(cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.step_ui_zoom(1, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.step_ui_zoom(-1, cx)))
            .on_action(cx.listener(|this, _: &ZoomReset, _, cx| this.reset_ui_zoom(cx)))
            .on_action(
                cx.listener(|this, _: &OpenKeymap, window, cx| this.open_keymap_tab(window, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenThemeSettings, window, cx| {
                this.open_theme_picker(window, cx);
            }))
            .on_action(cx.listener(|this, _: &gpui_kit::component::input::Copy, window, cx| {
                if gpui_kit::component::WindowExt::focused_input(window, cx).is_none() {
                    let _ = this.copy_grid_selection(cx);
                }
            }))
            .on_action(cx.listener(|_, _: &ConfirmEnter, window, cx| {
                window.dispatch_action(
                    Box::new(Enter {
                        secondary: false,
                        shift: false,
                    }),
                    cx,
                );
            }))
            .on_action(cx.listener(|_, _: &ConfirmTab, window, cx| {
                // Tab accepts an open completion the same way Enter does; with
                // no menu it keeps its usual indent role.
                let completion_open = gpui_kit::component::WindowExt::focused_input(window, cx)
                    .and_then(|input| input.as_editor().cloned())
                    .is_some_and(|editor| editor.read(cx).completion_menu_state().open);
                if completion_open {
                    window.dispatch_action(
                        Box::new(Enter {
                            secondary: false,
                            shift: false,
                        }),
                        cx,
                    );
                } else {
                    window.dispatch_action(Box::new(IndentInline), cx);
                }
            }))
            .on_action(cx.listener(|_, _: &SuggestUp, window, cx| {
                window.dispatch_action(Box::new(MoveUp), cx);
            }))
            .on_action(cx.listener(|_, _: &SuggestDown, window, cx| {
                window.dispatch_action(Box::new(MoveDown), cx);
            }))
            .child(
                v_flex()
                    .size_full()
                    .child(self.reference_topbar(cx))
                    .child(shell),
            )
            // One right-hand rail for the two window-level glyphs: they are
            // centred in the same 40px column, so their axes match by
            // construction rather than by matching paddings.
            .child(
                v_flex()
                    .absolute()
                    .top_0()
                    .right_0()
                    .w(px(ui::tokens::RAIL_WIDTH))
                    .child(
                        v_flex()
                            .relative()
                            .top(px(1.5))
                            .h(px(ui::tokens::TITLEBAR_HEIGHT))
                            .w_full()
                            .items_center()
                            .justify_center()
                            .child(self.settings_button(cx)),
                    )
                    .child(
                        div()
                            .h_9()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.new_query_button(cx)),
                    ),
            )
            .when_some(self.notice.clone(), |this, notice| {
                this.child(
                    div()
                        .absolute()
                        .bottom(px(24.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px(px(16.))
                                .py(px(8.))
                                .rounded(px(1.))
                                .bg(colors.foreground)
                                .text_color(colors.background)
                                .text_sm()
                                .child(notice),
                        ),
                )
            })
            .when(self.theme_picker_open, |this| {
                this.child(self.theme_picker_overlay(cx))
            })
            .when(!self.pending_approvals.is_empty(), |this| {
                this.child(self.approval_overlay(cx))
            })
            .into_any_element()
    }
}

#[derive(Default)]
struct MainWindowState {
    handle: Option<gpui_kit::AnyWindowHandle>,
    last_size: Option<(f32, f32)>,
    quitting: bool,
}

impl gpui::Global for MainWindowState {}

fn main_window_state(cx: &mut App) -> &mut MainWindowState {
    if !cx.has_global::<MainWindowState>() {
        cx.set_global(MainWindowState::default());
    }
    cx.global_mut::<MainWindowState>()
}

fn valid_window_size(width: f32, height: f32) -> Option<(f32, f32)> {
    (width.is_finite() && height.is_finite() && width >= 200.0 && height >= 200.0)
        .then_some((width, height))
}

pub(crate) fn window_persist_size(window: &Window) -> Option<(f32, f32)> {
    if window.is_fullscreen() || window.is_simple_fullscreen() {
        let size = window.window_bounds().get_bounds().size;
        return valid_window_size(f32::from(size.width), f32::from(size.height));
    }
    // Prefer content viewport_size: it matches MacWindow::open's content rect
    // and avoids macOS falling back to DEFAULT_WINDOW_SIZE when screen() is None.
    let viewport = window.viewport_size();
    if let Some(size) = valid_window_size(f32::from(viewport.width), f32::from(viewport.height)) {
        return Some(size);
    }
    let bounds = window.bounds().size;
    valid_window_size(f32::from(bounds.width), f32::from(bounds.height))
}

pub(crate) fn record_main_window_size(size: (f32, f32), cx: &mut App) {
    if let Some(valid) = valid_window_size(size.0, size.1) {
        main_window_state(cx).last_size = Some(valid);
    }
}

pub(crate) fn persist_main_window_size(cx: &mut App) {
    let tracked = cx.try_global::<MainWindowState>().and_then(|s| s.handle);
    if let Some(handle) = tracked {
        if cx.windows().contains(&handle) {
            if let Ok(Some(size)) = handle.update(cx, |_, window, _| window_persist_size(window)) {
                record_main_window_size(size, cx);
            }
        }
    }
    if let Some((width, height)) = cx.try_global::<MainWindowState>().and_then(|s| s.last_size) {
        save_window_size(width, height);
    }
}

fn should_hide_main_window_on_close(is_macos: bool, quitting: bool) -> bool {
    is_macos && !quitting
}

fn activate_or_reopen_main_window(cx: &mut App) {
    let tracked = cx.try_global::<MainWindowState>().and_then(|s| s.handle);
    let windows = cx.windows();
    let target = tracked
        .filter(|handle| windows.contains(handle))
        .or_else(|| windows.into_iter().next());
    match target {
        Some(handle) => {
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        }
        None => open_main_window(cx),
    }
    cx.activate(true);
}

fn open_main_window(cx: &mut App) {
    if !open_shell_window(cx, None, false) {
        panic!("failed to open window");
    }
}

/// Open one application window, optionally with a tab that should be opened
/// as soon as its connection is known. `detached` windows render that tab
/// alone instead of the full shell.
pub(crate) fn open_shell_window(
    cx: &mut App,
    initial: Option<InitialTab>,
    detached: bool,
) -> bool {
    // Decided before the window exists, not after: the platform applies this
    // while it builds the window, and a glass theme that arrives a frame later
    // leaves the window opaque for as long as it takes to be noticed.
    let settings = load_settings();
    let glass_requested = match settings.theme_name.as_deref().and_then(theme::find) {
        Some(named) => named.is_glass,
        None => settings.theme.is_glass(),
    };
    // The main shell opens at the size the user last left it at, centered on
    // the current display. Detached windows keep the default size.
    let (window_width, window_height) = match detached {
        true => (default_window_width(), default_window_height()),
        false => (
            settings.window_width.clamp(980., 8192.),
            settings.window_height.clamp(620., 4096.),
        ),
    };
    let mut options = WindowOptions {
        focus: true,
        window_background: if glass_requested {
            gpui::WindowBackgroundAppearance::Blurred
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        },
        window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(px(window_width), px(window_height)),
            cx,
        ))),
        window_min_size: Some(gpui_kit::size(px(980.), px(620.))),
        // transparent titlebar owned by the app, so the sidebar can run
        // to the top edge under the traffic lights
        ..TitleBar::window_options()
    };
    if detached {
        // A single table can live in a smaller window than the shell.
        options.window_min_size = Some(gpui_kit::size(px(720.), px(480.)));
        if let Some(titlebar) = options.titlebar.as_mut() {
            titlebar.title = Some(
                initial
                    .as_ref()
                    .map(|tab| tab.window_title())
                    .unwrap_or_else(|| "Omdb".to_string())
                    .into(),
            );
        }
    }
    gpui_kit::open_window(
        options,
        cx,
        move |window, cx| {
            // center the traffic lights on the 44px titlebar axis
            #[cfg(target_os = "macos")]
            window.set_traffic_light_position(gpui_kit::point(px(9.), px(16.)));
            let system_is_light = matches!(
                cx.window_appearance(),
                gpui_kit::WindowAppearance::Light | gpui_kit::WindowAppearance::VibrantLight
            );
            match load_settings().theme_name.as_deref().and_then(theme::find) {
                Some(named) => crate::theme::glass_to_window(&named, window),
                None => crate::theme::apply_to_window(load_settings().theme, system_is_light, window),
            }
            // Remember the size the window was left at. Only the shell saves;
            // detached windows have their own dimensions. On macOS, clicking
            // the red close button hides the main window instead of closing it
            // so open tabs and workspace state stay alive until Quit.
            if !detached {
                let main_handle = window.window_handle();
                main_window_state(cx).handle = Some(main_handle);
                main_window_state(cx).last_size = window_persist_size(window);
                cx.on_window_closed(move |cx, closed| {
                    if closed == main_handle.window_id() {
                        let state = main_window_state(cx);
                        if state.handle == Some(main_handle) {
                            let last_size = state.last_size;
                            state.handle = None;
                            if let Some((width, height)) = last_size {
                                save_window_size(width, height);
                            }
                        }
                    }
                })
                .detach();
                window.on_window_should_close(cx, move |window, cx| {
                    if !window.is_fullscreen() && !window.is_simple_fullscreen() {
                        if let Some(size) = window_persist_size(window) {
                            record_main_window_size(size, cx);
                            save_window_size(size.0, size.1);
                        }
                    }
                    let quitting = cx
                        .try_global::<MainWindowState>()
                        .is_some_and(|state| state.quitting);
                    if should_hide_main_window_on_close(cfg!(target_os = "macos"), quitting) {
                        let was_fullscreen = window.is_fullscreen();
                        if was_fullscreen {
                            window.toggle_fullscreen();
                        }
                        let handle = window.window_handle();
                        cx.spawn(async move |cx| {
                            if was_fullscreen {
                                // AppKit ignores NSApplication.hide while the
                                // key window lives in a native fullscreen Space.
                                for _ in 0..40 {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_millis(50))
                                        .await;
                                    let exited = handle
                                        .update(cx, |_, window, _| !window.is_fullscreen())
                                        .unwrap_or(true);
                                    if exited {
                                        break;
                                    }
                                }
                            }
                            let _ = cx.update(|cx| {
                                if !cx
                                    .try_global::<MainWindowState>()
                                    .is_some_and(|state| state.quitting)
                                {
                                    cx.hide();
                                }
                            });
                        })
                        .detach();
                        return false;
                    }
                    true
                });
            }
            cx.new(move |cx| {
                let mut app = Omdb::new(window, cx);
                app.pending_initial = initial;
                app.detached = detached;
                crate::approval::init(cx);
                app
            })
        },
    )
    .detach_and_log_err(cx);
    true
}

/// AppKit only reads a bundle icon from an `.app`; a binary launched straight
/// out of `target/debug` otherwise gets the generic executable tile. Point
/// NSApplication at the same artwork so the Dock and app switcher stay correct
/// in development.
#[cfg(target_os = "macos")]
fn install_app_icon() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{NSData, NSProcessInfo, NSString};

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../assets/AppIcon.png"));
    let Some(image) = NSImage::initWithData(mtm.alloc::<NSImage>(), &data) else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    // The executable is `omdb` for Cargo; the product name is `Omdb`. Set the
    // process name too, so the Dock tooltip and app switcher use the branded
    // spelling when the debug binary is launched outside a bundle.
    NSProcessInfo::processInfo().setProcessName(&NSString::from_str("Omdb"));
    // SAFETY: AppKit requires this on the main thread, which the marker proves.
    unsafe { app.setApplicationIconImage(Some(&image)) };
}

fn quit(_: &Quit, cx: &mut App) {
    persist_main_window_size(cx);
    main_window_state(cx).quitting = true;
    cx.quit();
}

fn hide_app(_: &HideApp, cx: &mut App) {
    cx.hide();
}

fn hide_other_apps(_: &HideOtherApps, cx: &mut App) {
    cx.hide_other_apps();
}

fn show_all_apps(_: &ShowAllApps, cx: &mut App) {
    cx.unhide_other_apps();
}

fn bring_all_to_front(_: &BringAllToFront, cx: &mut App) {
    activate_or_reopen_main_window(cx);
}

fn minimize_window(_: &MinimizeWindow, cx: &mut App) {
    if let Some(handle) = cx.active_window() {
        let _ = handle.update(cx, |_, window, _| window.minimize_window());
    }
}

fn zoom_window(_: &ZoomWindow, cx: &mut App) {
    if let Some(handle) = cx.active_window() {
        let _ = handle.update(cx, |_, window, _| window.zoom_window());
    }
}

fn toggle_fullscreen(_: &ToggleFullscreen, cx: &mut App) {
    if let Some(handle) = cx.active_window() {
        let _ = handle.update(cx, |_, window, _| window.toggle_fullscreen());
    }
}

fn open_data_folder(_: &OpenDataFolder, _: &mut App) {
    let dir = crate::paths::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = ui::platform::open_external(&dir);
}

fn open_themes_folder(_: &OpenThemesFolder, _: &mut App) {
    if let Some(dir) = crate::theme::user::themes_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = ui::platform::open_external(&dir);
    }
}

fn open_github_repo(_: &OpenGitHubRepo, _: &mut App) {
    let _ = ui::platform::open_external("https://github.com/Cenuon/omdb");
}

fn open_github_issues(_: &OpenGitHubIssues, _: &mut App) {
    let _ = ui::platform::open_external("https://github.com/Cenuon/omdb/issues");
}

fn main() {
    if std::env::args_os().nth(1).is_some_and(|argument| argument == "--mcp-stdio") {
        if let Err(error) = backend::run_mcp_stdio() {
            eprintln!("omdb MCP stdio server failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    let application = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    // Dock/Finder clicks on a running app arrive here when no window is
    // visible; reopen the shell instead of leaving an empty process.
    application.on_reopen(|cx| {
        activate_or_reopen_main_window(cx);
    });
    application
        .run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        install_app_icon();
        cx.text_system()
            .add_fonts(
                guic_gpui_assets::BUNDLED_FONTS
                    .iter()
                    .map(|font| Cow::Borrowed(*font))
                    .collect(),
            )
            .expect("bundled fonts must load");
        gpui_kit::init(cx);
        if let Err(error) = backend::init() {
            eprintln!("omdb local backend startup failed: {error}");
        } else if let Err(error) = mcp::init() {
            eprintln!("omdb MCP service startup failed: {error}");
        }
        cx.on_app_quit(|cx| {
            persist_main_window_size(cx);
            main_window_state(cx).quitting = true;
            mcp::shutdown();
            backend::shutdown();
            async {}
        })
        .detach();
        // The app's own bindings, with the user's keymap.json overrides on top.
        keymap::install(cx);
        cx.on_action(quit);
        cx.on_action(hide_app);
        cx.on_action(hide_other_apps);
        cx.on_action(show_all_apps);
        cx.on_action(bring_all_to_front);
        cx.on_action(minimize_window);
        cx.on_action(zoom_window);
        cx.on_action(toggle_fullscreen);
        cx.on_action(open_data_folder);
        cx.on_action(open_themes_folder);
        cx.on_action(open_github_repo);
        cx.on_action(open_github_issues);
        let settings = load_settings();
        apply_network_settings(&settings);
        gpui_kit::component::set_locale(&resolved_language(&settings.language));
        menu::install(cx, menu::MenuState::from_settings(&settings));
        fonts::set(cx, settings.fonts());
        let system_is_light = matches!(
            cx.window_appearance(),
            gpui_kit::WindowAppearance::Light | gpui_kit::WindowAppearance::VibrantLight
        );
        // A named theme wins over the choice it replaced, so a user who picked
        // an imported palette gets it back on launch. If the file has gone
        // since, the choice answers and the name is kept for when it returns.
        match settings.theme_name.as_deref().and_then(theme::find) {
            Some(named) => theme::apply_theme(named, cx),
            None => theme::apply(settings.theme, system_is_light, cx),
        }
        open_main_window(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod export_tests {
    use super::*;

    #[test]
    fn transient_cleanup_errors_are_the_only_ones_retried() {
        assert!(is_transient_transport_error(
            "The connection is being cleaned up; wait before preparing its transport\n\
             SQL text omitted from user-facing error; enable debug SQL diagnostics to inspect the original statement."
        ));
        assert!(is_transient_transport_error("The original transport operation is still in progress"));
        assert!(!is_transient_transport_error("No route to host"));
        assert!(!is_transient_transport_error("Connection config not found"));
    }

    #[test]
    fn retry_transient_recovers_from_cleanup_and_does_not_repeat_real_errors() {
        let mut attempts = 0;
        let recovered: Result<i32, String> = retry_transient(|| {
            attempts += 1;
            if attempts < 3 {
                Err("The connection is being cleaned up; wait before preparing its transport".into())
            } else {
                Ok(7)
            }
        });
        assert_eq!(recovered.unwrap(), 7);
        assert_eq!(attempts, 3);

        let mut attempts = 0;
        let failed: Result<i32, String> = retry_transient(|| {
            attempts += 1;
            Err("No route to host".into())
        });
        assert!(failed.is_err());
        assert_eq!(attempts, 1);
    }

    fn connection() -> Connection {
        Connection {
            id: "test".into(),
            name: "test".into(),
            db_type: "mysql".into(),
            driver_profile: None,
            default_schema: None,
            config: json!({}),
        }
    }

    fn data() -> TableData {
        TableData {
            columns: vec!["id".into(), "name".into(), "note".into()],
            column_types: vec!["int".into(), "varchar".into(), "text".into()],
            rows: vec![
                vec![
                    CellValue::text("1"),
                    CellValue::text("Ann, \"A\""),
                    CellValue::Null,
                ],
                vec![
                    CellValue::text("2"),
                    CellValue::text("Bob"),
                    CellValue::text("line\nnext"),
                ],
            ],
            has_more: false,
            total_rows: None,
            affected_rows: None,
            truncated: false,
            messages: Vec::new(),
        }
    }

    #[test]
    fn table_data_select_sql_uses_cypher_for_neo4j() {
        let mut connection = connection();
        connection.db_type = "neo4j".into();
        let sql = table_data_select_sql(
            &connection,
            "",
            "",
            "Person",
            &[
                omdb_core::sql_dialect::OMDB_NEO4J_ELEMENT_ID_COLUMN.to_string(),
                "name".to_string(),
            ],
            "n.name = 'Ann'",
            "n.name ASC",
            51,
            10,
        );
        assert_eq!(
            sql,
            "MATCH (n:`Person`) WHERE n.name = 'Ann' RETURN elementId(n) AS `__OMDB_ELEMENT_ID`, n.`name` AS `name` ORDER BY n.name ASC SKIP 10 LIMIT 51;"
        );
    }

    #[test]
    fn table_data_select_sql_keeps_sql_paging_for_relational_engines() {
        let connection = connection();
        assert_eq!(
            table_data_select_sql(&connection, "", "", "users", &[], "", "", 51, 100),
            "SELECT * FROM `users` LIMIT 51 OFFSET 100;"
        );
    }

    #[test]
    fn table_data_select_sql_passes_schema_when_provided() {
        let mut connection = connection();
        connection.db_type = "postgres".into();
        assert_eq!(
            table_data_select_sql(&connection, "app", "audit", "events", &[], "", "", 50, 0),
            "SELECT * FROM \"audit\".\"events\" LIMIT 50;"
        );
    }

    #[test]
    fn pick_preferred_schema_prefers_engine_default_before_system_schemas() {
        let mut connection = connection();
        connection.db_type = "postgres".into();
        let schemas = vec![
            "pg_catalog".into(),
            "analytics".into(),
            "public".into(),
        ];
        assert_eq!(
            pick_preferred_schema(&connection, &schemas).as_deref(),
            Some("public")
        );
        let ordered = order_schemas_with_preferred(&connection, schemas);
        assert_eq!(ordered.first().map(String::as_str), Some("public"));

        connection.db_type = "sqlserver".into();
        let mssql_schemas = vec!["sys".into(), "sales".into(), "dbo".into()];
        assert_eq!(
            pick_preferred_schema(&connection, &mssql_schemas).as_deref(),
            Some("dbo")
        );
    }

    #[test]
    fn props_tabs_follow_the_connection_type() {
        let mut connection = connection();
        assert_eq!(
            connection.props_capabilities().tabs(),
            vec![
                PropsTab::Ddl,
                PropsTab::Fields,
                PropsTab::Indexes,
                PropsTab::ForeignKeys,
                PropsTab::Triggers,
            ]
        );
        connection.db_type = "neo4j".into();
        let neo4j = connection.props_capabilities();
        assert_eq!(neo4j.tabs(), vec![PropsTab::Fields]);
        assert_eq!(neo4j.tab_label(PropsTab::Fields), tr("属性"));

        connection.db_type = "salesforce".into();
        let salesforce = connection.props_capabilities();
        assert_eq!(salesforce.tabs(), vec![PropsTab::Ddl, PropsTab::Fields]);
        assert!(salesforce.definition_is_json);
        assert_eq!(salesforce.tab_label(PropsTab::Ddl), tr("对象定义"));

        connection.db_type = "elasticsearch".into();
        let es = connection.props_capabilities();
        assert_eq!(es.tabs(), vec![PropsTab::Ddl, PropsTab::Fields]);
        assert!(es.definition_is_json);
        assert_eq!(es.tab_label(PropsTab::Ddl), tr("映射与配置"));

        connection.db_type = "mongodb".into();
        let mongo = connection.props_capabilities();
        assert_eq!(mongo.tabs(), vec![PropsTab::Ddl, PropsTab::Fields, PropsTab::Indexes]);
        assert_eq!(mongo.tab_label(PropsTab::Ddl), tr("集合信息"));

        connection.db_type = "hbase".into();
        let hbase = connection.props_capabilities();
        assert_eq!(hbase.tabs(), vec![PropsTab::Ddl, PropsTab::Fields]);
        assert_eq!(hbase.tab_label(PropsTab::Fields), tr("列族"));

        connection.db_type = "clickhouse".into();
        assert_eq!(
            connection.props_capabilities().tabs(),
            vec![PropsTab::Ddl, PropsTab::Fields, PropsTab::Indexes]
        );
    }

    #[test]
    fn system_languages_map_onto_the_bundled_locales() {
        for (tag, expected) in [
            ("zh-Hans-CN", "zh-CN"),
            ("zh-Hant-TW", "zh-CN"),
            ("zh-Hant-HK", "zh-CN"),
            ("en-US", "en"),
            ("ja-JP", "ja"),
            ("ko-KR", "ko"),
            ("ru-RU", "ru"),
            ("pt-BR", "en"),
            ("it-IT", "en"),
        ] {
            assert_eq!(match_language(tag), expected, "for {tag}");
        }
    }

    #[test]
    fn sqlformatter_keeps_short_clauses_inline() {
        let out = format_sql_text(
            "select id, name from customers where id > 10 order by id limit 50",
            "mysql",
        );
        assert_eq!(
            out,
            "SELECT id, name\nFROM customers\nWHERE id > 10\nORDER BY id\nLIMIT 50"
        );
    }

    #[test]
    fn explain_sql_dispatches_sqlite_query_plan() {
        let mut connection = connection();
        assert_eq!(
            explain_sql(&connection, "SELECT id FROM people;"),
            "EXPLAIN SELECT id FROM people"
        );
        connection.db_type = "sqlite".into();
        assert_eq!(
            explain_sql(&connection, "SELECT id FROM people;"),
            "EXPLAIN QUERY PLAN SELECT id FROM people"
        );
        assert_eq!(
            explain_sql(&connection, "EXPLAIN SELECT id FROM people"),
            "EXPLAIN SELECT id FROM people"
        );
    }

    #[test]
    fn export_file_stem_rejects_path_characters() {
        assert_eq!(safe_export_stem("reports/2026:11"), "reports_2026_11");
        assert_eq!(safe_export_stem(" .. "), "export");
    }

    #[test]
    fn csv_quotes_and_keeps_nulls() {
        let csv = export_csv(&data());
        assert!(csv.contains("\"Ann, \"\"A\"\"\""));
        assert!(csv.contains("\"line\nnext\""));
        assert!(csv.contains(",NULL\n"));
    }

    #[test]
    fn json_uses_column_names() {
        let value: serde_json::Value = serde_json::from_str(&export_json(&data()).unwrap()).unwrap();
        assert_eq!(value[0]["name"], "Ann, \"A\"");
        assert_eq!(value[1]["note"], "line\nnext");
    }

    #[test]
    fn sql_insert_quotes_strings_and_keeps_numbers() {
        let sql = export_sql_insert(&data(), "people", &connection());
        assert!(sql.contains("INSERT INTO `people` (`id`, `name`, `note`) VALUES (1, 'Ann, \"A\"', NULL);"));
        assert!(sql.contains("'line\nnext'"));
    }

    #[test]
    fn update_uses_primary_keys_and_escapes_strings() {
        let keys = vec![(
            "id".to_string(),
            "int".to_string(),
            CellValue::text("1"),
        )];
        let assignments = vec![(
            "name".to_string(),
            "varchar".to_string(),
            CellValue::text("O'Brien"),
        )];
        let sql = update_row_sql(&connection(), "people", &assignments, &keys).unwrap();
        assert_eq!(
            sql,
            "UPDATE `people` SET `name` = 'O''Brien' WHERE `id` = 1"
        );
    }

    #[test]
    fn insert_and_delete_sql_cover_pending_rows() {
        let meta = vec![
            ColumnMeta {
                name: "id".to_string(),
                data_type: "int".to_string(),
                comment: String::new(),
                is_primary_key: true,
                is_nullable: Some(false),
                column_default: None,
                extra: None,
            },
            ColumnMeta {
                name: "name".to_string(),
                data_type: "varchar".to_string(),
                comment: String::new(),
                is_primary_key: false,
                is_nullable: Some(true),
                column_default: None,
                extra: None,
            },
            ColumnMeta {
                name: "note".to_string(),
                data_type: "varchar".to_string(),
                comment: String::new(),
                is_primary_key: false,
                is_nullable: Some(true),
                column_default: None,
                extra: None,
            },
        ];
        let columns = vec!["id".to_string(), "name".to_string(), "note".to_string()];
        // Untouched new-row cells are omitted so column defaults apply.
        let supplied = vec![
            None,
            Some(CellValue::text("A")),
            Some(CellValue::Null),
        ];
        let sql =
            insert_row_sql_from_columns(&connection(), "people", &columns, &meta, &supplied)
                .unwrap();
        assert_eq!(
            sql,
            "INSERT INTO `people` (`name`, `note`) VALUES ('A', NULL)"
        );
        let supplied = vec![None, None, None];
        let sql =
            insert_row_sql_from_columns(&connection(), "people", &columns, &meta, &supplied)
                .unwrap();
        assert_eq!(sql, "INSERT INTO `people` () VALUES ()");
        // Staging an empty string on a new row is supplied text, distinct
        // from an untouched (omitted) cell and from SQL NULL.
        let supplied = vec![
            Some(CellValue::text("1")),
            Some(CellValue::text("")),
            Some(CellValue::Null),
        ];
        let sql =
            insert_row_sql_from_columns(&connection(), "people", &columns, &meta, &supplied)
                .unwrap();
        assert_eq!(
            sql,
            "INSERT INTO `people` (`id`, `name`, `note`) VALUES (1, '', NULL)"
        );

        // Supplied values keep SQL NULL, literal "NULL", and "" distinct.
        let values = vec![
            CellValue::text("1"),
            CellValue::text("NULL"),
            CellValue::text(""),
        ];
        let sql = insert_row_sql(&connection(), "people", &columns, &meta, &values).unwrap();
        assert_eq!(
            sql,
            "INSERT INTO `people` (`id`, `name`, `note`) VALUES (1, 'NULL', '')"
        );
        let values = vec![
            CellValue::text("1"),
            CellValue::Null,
            CellValue::Null,
        ];
        let sql = insert_row_sql(&connection(), "people", &columns, &meta, &values).unwrap();
        assert_eq!(
            sql,
            "INSERT INTO `people` (`id`, `name`, `note`) VALUES (1, NULL, NULL)"
        );
        let keys = vec![(
            "id".to_string(),
            "int".to_string(),
            CellValue::text("1"),
        )];
        assert_eq!(
            delete_row_sql(&connection(), "people", &keys).unwrap(),
            "DELETE FROM `people` WHERE `id` = 1"
        );
    }

    #[test]
    fn cell_copy_formats_respect_null_and_json_types() {
        assert_eq!(json_cell_text(&CellValue::Null, "varchar"), "null");
        assert_eq!(
            json_cell_text(&CellValue::text("NULL"), "varchar"),
            "\"NULL\""
        );
        assert_eq!(json_cell_text(&CellValue::text(""), "varchar"), "\"\"");
        assert_eq!(json_cell_text(&CellValue::text("42"), "int"), "42");
        assert_eq!(
            json_cell_text(&CellValue::text("{\"a\":1}"), "json"),
            "{\"a\":1}"
        );
        assert_eq!(
            json_cell_text(&CellValue::text("hello"), "varchar"),
            "\"hello\""
        );
        assert_eq!(sql_literal(&CellValue::Null, "int"), "NULL");
        assert_eq!(sql_literal(&CellValue::text("NULL"), "int"), "'NULL'");
        assert_eq!(sql_literal(&CellValue::text(""), "varchar"), "''");
        assert_eq!(sql_literal(&CellValue::text("42"), "int"), "42");
        assert_eq!(
            sql_literal(&CellValue::text("O'Reilly"), "varchar"),
            "'O''Reilly'"
        );
    }

    #[test]
    fn date_picker_formats_follow_the_language() {
        assert_eq!(date_picker_format("zh-CN", false), "%Y-%m-%d");
        assert_eq!(date_picker_format("en", false), "%m/%d/%Y");
        assert_eq!(date_picker_format("en", true), "%m/%d/%Y %H:%M:%S");
        assert_eq!(date_picker_format("ru", false), "%d.%m.%Y");
        assert_eq!(date_picker_format("pt-BR", false), "%d/%m/%Y");
    }

    #[test]
    fn temporal_editors_pick_the_right_widget() {
        assert_eq!(temporal_kind("date"), TemporalKind::Date);
        assert_eq!(temporal_kind("datetime"), TemporalKind::DateTime);
        assert_eq!(
            temporal_kind("timestamp without time zone"),
            TemporalKind::DateTime
        );
        assert_eq!(temporal_kind("time"), TemporalKind::Time);
        assert_eq!(temporal_kind("varchar(20)"), TemporalKind::Text);
        let stamp = CellValue::text("2025-11-05 22:38:02");
        let value = parse_datetime(&stamp).unwrap();
        assert_eq!(value.to_string(), "2025-11-05 22:38:02");
        assert_eq!(
            parse_datetime(&CellValue::text("2025-11-05"))
                .unwrap()
                .to_string(),
            "2025-11-05 00:00:00"
        );
        assert_eq!(
            parse_time(&CellValue::text("09:30:15")).unwrap().to_string(),
            "09:30:15"
        );
        assert!(parse_time(&CellValue::Null).is_none());
        // Literal text "NULL" is not a SQL NULL, but it is still not a time.
        assert!(parse_time(&CellValue::text("NULL")).is_none());
        assert!(parse_datetime(&CellValue::Null).is_none());
    }

    #[test]
    fn update_row_groups_columns_into_one_statement() {
        let keys = vec![(
            "id".to_string(),
            "int".to_string(),
            CellValue::text("3"),
        )];
        let assignments = vec![
            (
                "name".to_string(),
                "varchar".to_string(),
                CellValue::text("A"),
            ),
            ("note".to_string(), "varchar".to_string(), CellValue::Null),
        ];
        let sql = update_row_sql(&connection(), "people", &assignments, &keys).unwrap();
        assert_eq!(
            sql,
            "UPDATE `people` SET `name` = 'A', `note` = NULL WHERE `id` = 3"
        );
    }

    #[test]
    fn update_matches_a_null_key_and_rejects_keyless_tables() {
        let keys = vec![("id".to_string(), "int".to_string(), CellValue::Null)];
        let assignments = vec![(
            "name".to_string(),
            "varchar".to_string(),
            CellValue::text("x"),
        )];
        let sql = update_row_sql(&connection(), "people", &assignments, &keys).unwrap();
        assert!(sql.ends_with("WHERE `id` IS NULL"));
        assert!(update_row_sql(&connection(), "people", &assignments, &[]).is_err());
    }

    #[test]
    fn xlsx_is_a_zip_container() {
        let path = std::env::temp_dir().join("omdb-export-test.xlsx");
        write_export(&path, ExportFormat::Xlsx, &data(), "people", &connection()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..2], b"PK");
        std::fs::remove_file(path).ok();
    }

    #[gpui::test]
    fn sidebar_new_folder_menu_opens_dialog_and_creates_group(cx: &mut gpui::TestAppContext) {
        use gpui_kit::component::WindowExt as _;

        let dir = std::env::temp_dir().join(format!("omdb-gpui-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("OMDB_DATA_DIR", &dir);

        cx.update(|cx| {
            cx.text_system()
                .add_fonts(
                    guic_gpui_assets::BUNDLED_FONTS
                        .iter()
                        .map(|font| Cow::Borrowed(*font))
                        .collect(),
                )
                .expect("bundled fonts must load");
            gpui_kit::init(cx);
            keymap::install(cx);
            theme::apply(theme::ThemeChoice::GlassLight, true, cx);
        });
        let initial_settings = load_settings();
        save_settings(
            &initial_settings.language,
            theme::ThemeChoice::GlassLight,
            None,
            &initial_settings.fonts(),
            initial_settings.grid_show_types,
            initial_settings.show_comments,
            initial_settings.grid_zoom,
        );

        let opened = cx.update(|cx| open_shell_window(cx, None, false));
        assert!(opened, "open_shell_window should succeed");
        cx.run_until_parked();

        let win_handle = cx.windows()[0];
        let mut cx = gpui::VisualTestContext::from_window(win_handle, cx);
        cx.simulate_resize(gpui_kit::size(px(1200.), px(780.)));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();

        let app: Entity<Omdb> = cx
            .update(|window, cx| {
                window
                    .root::<gpui_kit::component::Root>()
                    .flatten()
                    .and_then(|r| r.read(cx).view().clone().downcast::<Omdb>().ok())
            })
            .expect("main window Root should wrap Omdb entity");

        // Populate 30 connections so sidebar-tree overflows and scrolls cleanly.
        app.update(&mut cx, |this, cx| {
            this.connections = (0..30)
                .map(|i| Connection {
                    id: format!("conn-{i}"),
                    name: format!("Connection {i}"),
                    db_type: "mysql".to_string(),
                    driver_profile: None,
                    default_schema: None,
                    config: json!({}),
                })
                .collect();
            cx.notify();
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();

        // Scroll sidebar down to the bottom empty space below rows.
        let (scroll_bounds, max_y) = app.update(&mut cx, |this, cx| {
            let max_y = this.tree_scroll.max_offset().y;
            let bounds = this.tree_scroll.bounds();
            this.tree_scroll.set_offset(gpui_kit::point(px(0.), -max_y));
            cx.notify();
            (bounds, max_y)
        });
        eprintln!("SCROLL INFO: bounds={scroll_bounds:?}, max_y={max_y:?}");
        assert!(max_y > px(0.), "expected sidebar-tree to overflow and scroll");
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();

        // Right-click on the bottom empty padding space of sidebar-tree.
        let press = gpui_kit::point(px(120.), scroll_bounds.bottom() - px(40.));
        cx.simulate_mouse_down(press, MouseButton::Right, Default::default());
        cx.simulate_mouse_up(press, MouseButton::Right, Default::default());
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        // Menu snaps to `viewport.height - 8px` (772px) at the bottom; "新建组" is ~58px above menu bottom.
        let target_click = gpui_kit::point(press.x + px(40.), px(714.));
        eprintln!("CLICKING 新建组 AT: {target_click:?}");

        // Realistic split events: move -> draw -> down -> draw -> up -> advance_clock -> draw
        cx.simulate_mouse_move(target_click, None, Default::default());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();

        cx.simulate_mouse_down(target_click, MouseButton::Left, Default::default());
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();

        cx.simulate_mouse_up(target_click, MouseButton::Left, Default::default());
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();

        let has_prompt = cx.read_entity(&app, |this, _| this.text_prompt.is_some());
        let has_dialog = cx.update(|window, cx| window.has_active_dialog(cx));
        let dialog_bounds = cx.debug_bounds("dialog-0");
        let layer_bounds = cx.debug_bounds("dialog-layer");
        eprintln!(
            "AFTER CLICK: has_prompt={has_prompt}, has_dialog={has_dialog}, dialog_bounds={dialog_bounds:?}, layer_bounds={layer_bounds:?}"
        );
        assert!(has_prompt, "expected text_prompt to be Some after clicking 新建组");
        assert!(has_dialog, "expected active dialog after clicking 新建组");
        assert!(layer_bounds.is_some(), "expected dialog-layer to paint");
        assert!(dialog_bounds.is_some(), "expected dialog-0 surface to paint");

        // Test Enter submission after typing a folder name.
        cx.simulate_input("测试分组");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        let folders_after_enter: Vec<String> =
            cx.read_entity(&app, |this, _| this.folders.iter().map(|f| f.name.clone()).collect());
        let dialog_after_enter = cx.update(|window, cx| window.has_active_dialog(cx));
        let prompt_after_enter = cx.read_entity(&app, |this, _| this.text_prompt.is_some());
        eprintln!(
            "AFTER ENTER: folders={folders_after_enter:?}, dialog_after_enter={dialog_after_enter}, prompt_after_enter={prompt_after_enter}"
        );
        assert!(
            folders_after_enter.iter().any(|name| name == "测试分组"),
            "expected Enter in TextPromptDialog to create folder '测试分组', got {folders_after_enter:?}"
        );
        assert!(!dialog_after_enter, "expected dialog to close after Enter submission");
        assert!(!prompt_after_enter, "expected text_prompt to clear after submission");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[gpui::test]
    fn sidebar_toggle_cmd_b_animates_and_preserves_focus(cx: &mut gpui::TestAppContext) {
        let dir = std::env::temp_dir().join(format!("omdb-gpui-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("OMDB_DATA_DIR", &dir);

        cx.update(|cx| {
            cx.text_system()
                .add_fonts(
                    guic_gpui_assets::BUNDLED_FONTS
                        .iter()
                        .map(|font| Cow::Borrowed(*font))
                        .collect(),
                )
                .expect("bundled fonts must load");
            gpui_kit::init(cx);
            keymap::install(cx);
            theme::apply(theme::ThemeChoice::GlassLight, true, cx);
        });
        let initial_settings = load_settings();
        save_settings(
            &initial_settings.language,
            theme::ThemeChoice::GlassLight,
            None,
            &initial_settings.fonts(),
            initial_settings.grid_show_types,
            initial_settings.show_comments,
            initial_settings.grid_zoom,
        );

        let opened = cx.update(|cx| open_shell_window(cx, None, false));
        assert!(opened, "open_shell_window should succeed");
        cx.run_until_parked();

        let win_handle = cx.windows()[0];
        let mut cx = gpui::VisualTestContext::from_window(win_handle, cx);
        cx.simulate_resize(gpui_kit::size(px(1200.), px(780.)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        };
        draw(&mut cx);

        let app: Entity<Omdb> = cx
            .update(|window, cx| {
                window
                    .root::<gpui_kit::component::Root>()
                    .flatten()
                    .and_then(|r| r.read(cx).view().clone().downcast::<Omdb>().ok())
            })
            .expect("main window Root should wrap Omdb entity");

        let default_width = px(ui::tokens::SIDEBAR_DEFAULT_WIDTH);
        assert!(cx.read_entity(&app, |this, _| this.sidebar_open));
        assert!(cx.read_entity(&app, |this, _| this.sidebar_mounted));
        let initial_bounds = cx
            .debug_bounds("shell-sidebar-clip")
            .expect("initial sidebar clip bounds");
        assert!((initial_bounds.size.width - default_width).abs() < px(0.5));

        // 1. Collapse via Cmd+B and verify mid-flight animation width, then settle + unmount.
        cx.simulate_keystrokes("cmd-b");
        draw(&mut cx);
        assert!(!cx.read_entity(&app, |this, _| this.sidebar_open));
        assert!(cx.read_entity(&app, |this, _| this.sidebar_mounted));

        cx.executor().advance_clock(Duration::from_millis(60));
        draw(&mut cx);
        let mid_close = cx
            .debug_bounds("shell-sidebar-clip")
            .expect("mid-close sidebar clip bounds");
        assert!(
            mid_close.size.width > px(0.) && mid_close.size.width < default_width,
            "expected mid-close width strictly between 0 and {default_width:?}, got {:?}",
            mid_close.size.width
        );

        cx.executor().advance_clock(Duration::from_millis(600));
        draw(&mut cx);
        let settled_close = cx
            .debug_bounds("shell-sidebar-clip")
            .expect("settled close sidebar clip bounds");
        assert!(settled_close.size.width <= px(0.5));
        assert!(!cx.read_entity(&app, |this, _| this.sidebar_mounted));

        // 2. Expand via Cmd+B and verify mid-flight animation width, then settle.
        cx.simulate_keystrokes("cmd-b");
        draw(&mut cx);
        assert!(cx.read_entity(&app, |this, _| this.sidebar_open));
        assert!(cx.read_entity(&app, |this, _| this.sidebar_mounted));

        cx.executor().advance_clock(Duration::from_millis(60));
        draw(&mut cx);
        let mid_open = cx
            .debug_bounds("shell-sidebar-clip")
            .expect("mid-open sidebar clip bounds");
        assert!(
            mid_open.size.width > px(0.) && mid_open.size.width < default_width,
            "expected mid-open width strictly between 0 and {default_width:?}, got {:?}",
            mid_open.size.width
        );

        cx.executor().advance_clock(Duration::from_millis(600));
        draw(&mut cx);
        let settled_open = cx
            .debug_bounds("shell-sidebar-clip")
            .expect("settled open sidebar clip bounds");
        assert!((settled_open.size.width - default_width).abs() < px(0.5));

        // 3. Focusing inside sidebar search before collapsing returns focus to workspace so Cmd+B still works.
        cx.update(|window, cx| {
            let search = app.read(cx).search.clone();
            search.update(cx, |state, cx| state.focus(window, cx));
        });
        draw(&mut cx);

        cx.simulate_keystrokes("cmd-b");
        draw(&mut cx);
        cx.executor().advance_clock(Duration::from_millis(600));
        draw(&mut cx);
        assert!(!cx.read_entity(&app, |this, _| this.sidebar_open));
        assert!(!cx.read_entity(&app, |this, _| this.sidebar_mounted));

        cx.simulate_keystrokes("cmd-b");
        draw(&mut cx);
        cx.executor().advance_clock(Duration::from_millis(600));
        draw(&mut cx);
        assert!(cx.read_entity(&app, |this, _| this.sidebar_open));
        assert!(cx.read_entity(&app, |this, _| this.sidebar_mounted));

        // 4. Reduced motion snaps immediately on collapse and expand.
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.simulate_keystrokes("cmd-b");
        draw(&mut cx);
        assert!(!cx.read_entity(&app, |this, _| this.sidebar_open));
        assert!(!cx.read_entity(&app, |this, _| this.sidebar_mounted));
        let reduced_closed = cx
            .debug_bounds("shell-sidebar-clip")
            .expect("reduced-motion close bounds");
        assert!(reduced_closed.size.width <= px(0.5));

        cx.simulate_keystrokes("cmd-b");
        draw(&mut cx);
        assert!(cx.read_entity(&app, |this, _| this.sidebar_open));
        assert!(cx.read_entity(&app, |this, _| this.sidebar_mounted));
        let reduced_open = cx
            .debug_bounds("shell-sidebar-clip")
            .expect("reduced-motion open bounds");
        assert!((reduced_open.size.width - default_width).abs() < px(0.5));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn detect_dangerous_sql_catches_unbounded_mutations_and_ignores_literals() {
        assert_eq!(
            detect_dangerous_sql("DROP TABLE users;"),
            Some(DangerousSqlKind::Drop)
        );
        assert_eq!(
            detect_dangerous_sql("-- header\nTRUNCATE TABLE audit_log"),
            Some(DangerousSqlKind::Truncate)
        );
        assert_eq!(
            detect_dangerous_sql("DELETE FROM orders"),
            Some(DangerousSqlKind::DeleteWithoutWhere)
        );
        assert_eq!(
            detect_dangerous_sql("UPDATE users SET active = 0"),
            Some(DangerousSqlKind::UpdateWithoutWhere)
        );
        assert_eq!(
            detect_dangerous_sql("DELETE FROM orders WHERE id = 1"),
            None
        );
        assert_eq!(
            detect_dangerous_sql("UPDATE users SET active = 0 WHERE id = 2"),
            None
        );
        assert_eq!(
            detect_dangerous_sql("SELECT 'DROP TABLE x; DELETE FROM y' AS msg"),
            None
        );
    }

    #[test]
    fn export_csv_with_options_applies_delimiter_bom_headers_and_null_text() {
        let custom = export_csv_with_options(
            &data(),
            &CsvExportOptions {
                delimiter: ";",
                include_bom: false,
                include_headers: false,
                null_text: "-",
            },
        );
        assert!(!custom.starts_with('\u{feff}'));
        assert!(!custom.contains("id;name;note"));
        assert!(custom.contains("1;\"Ann, \"\"A\"\"\";-\n"));
    }

    #[test]
    fn app_settings_deserializes_legacy_minimal_json_with_defaults() {
        let legacy: AppSettings = serde_json::from_str(r#"{"language":"en"}"#).unwrap();
        assert_eq!(legacy.language, "en");
        assert_eq!(legacy.table_page_size, TABLE_PAGE_SIZE);
        assert_eq!(legacy.proxy_mode, "system");
        assert_eq!(legacy.download_source, "official");
        assert!(legacy.confirm_dangerous_sql);
        assert!(legacy.confirm_close_dirty_tab);
        assert_eq!(legacy.csv_delimiter, ",");
    }

    #[test]
    fn compare_versions_distinguishes_patch_minor_major_and_non_updates() {
        assert_eq!(compare_versions("0.1.18", "0.1.19"), Some(UpdateLevel::Patch));
        assert_eq!(compare_versions("0.1.18", "0.2.0"), Some(UpdateLevel::Minor));
        assert_eq!(compare_versions("0.1.18", "1.0.0"), Some(UpdateLevel::Major));
        assert_eq!(compare_versions("0.1.18", "0.1.18"), None);
        assert_eq!(compare_versions("0.1.18", "0.1.17"), None);
        assert_eq!(
            compare_versions("0.1.18", "desktop-v0.2.0"),
            Some(UpdateLevel::Minor)
        );
    }

    #[test]
    fn main_window_close_policy_hides_only_on_macos_when_not_quitting() {
        assert!(should_hide_main_window_on_close(true, false));
        assert!(!should_hide_main_window_on_close(true, true));
        assert!(!should_hide_main_window_on_close(false, false));
        assert!(!should_hide_main_window_on_close(false, true));
    }

    #[gpui::test]
    fn reopen_preserves_existing_main_window_and_tabs(cx: &mut gpui::TestAppContext) {
        let dir = std::env::temp_dir().join(format!("omdb-gpui-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("OMDB_DATA_DIR", &dir);

        cx.update(|cx| {
            cx.text_system()
                .add_fonts(
                    guic_gpui_assets::BUNDLED_FONTS
                        .iter()
                        .map(|font| Cow::Borrowed(*font))
                        .collect(),
                )
                .expect("bundled fonts must load");
            gpui_kit::init(cx);
            keymap::install(cx);
            theme::apply(theme::ThemeChoice::GlassLight, true, cx);
        });
        let initial_settings = load_settings();
        save_settings(
            &initial_settings.language,
            theme::ThemeChoice::GlassLight,
            None,
            &initial_settings.fonts(),
            initial_settings.grid_show_types,
            initial_settings.show_comments,
            initial_settings.grid_zoom,
        );

        let opened = cx.update(|cx| open_shell_window(cx, None, false));
        assert!(opened, "open_shell_window should succeed");
        cx.run_until_parked();

        let main_handle = cx.windows()[0];
        let tracked = cx.update(|cx| cx.try_global::<MainWindowState>().and_then(|s| s.handle));
        assert_eq!(tracked, Some(main_handle));

        let mut visual_cx = gpui::VisualTestContext::from_window(main_handle, cx);
        let app: Entity<Omdb> = visual_cx
            .update(|window, cx| {
                window
                    .root::<gpui_kit::component::Root>()
                    .flatten()
                    .and_then(|r| r.read(cx).view().clone().downcast::<Omdb>().ok())
            })
            .expect("main window Root should wrap Omdb entity");

        visual_cx.update(|window, cx| {
            app.update(cx, |this, cx| {
                this.open_query(window, cx);
            });
        });
        visual_cx.run_until_parked();
        let query_count_before = visual_cx.read_entity(&app, |this, _| this.queries.len());
        assert!(query_count_before >= 1, "expected at least one open query tab");

        let detached_opened = visual_cx.update(|_, cx| open_shell_window(cx, None, true));
        assert!(detached_opened, "detached open_shell_window should succeed");
        visual_cx.run_until_parked();
        assert_eq!(visual_cx.windows().len(), 2);

        let tracked_after_detached =
            visual_cx.update(|_, cx| cx.try_global::<MainWindowState>().and_then(|s| s.handle));
        assert_eq!(tracked_after_detached, Some(main_handle));

        visual_cx.update(|_, cx| activate_or_reopen_main_window(cx));
        visual_cx.run_until_parked();

        assert_eq!(
            visual_cx.windows().len(),
            2,
            "reopen must activate the tracked main window instead of spawning a duplicate"
        );
        let query_count_after = visual_cx.read_entity(&app, |this, _| this.queries.len());
        assert_eq!(query_count_after, query_count_before);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn total_pages_for_rows_handles_boundaries() {
        assert_eq!(total_pages_for_rows(0, 100), 1);
        assert_eq!(total_pages_for_rows(1, 100), 1);
        assert_eq!(total_pages_for_rows(6, 100), 1);
        assert_eq!(total_pages_for_rows(100, 100), 1);
        assert_eq!(total_pages_for_rows(101, 100), 2);
        assert_eq!(total_pages_for_rows(200, 100), 2);
        assert_eq!(total_pages_for_rows(201, 100), 3);
        assert_eq!(total_pages_for_rows(5, 0), 5);
    }

    #[test]
    fn parse_count_cell_parses_integers_and_zero_decimals() {
        assert_eq!(parse_count_cell(&CellValue::text("0")), Some(0));
        assert_eq!(parse_count_cell(&CellValue::text(" 42 ")), Some(42));
        assert_eq!(parse_count_cell(&CellValue::text("42.0")), Some(42));
        assert_eq!(parse_count_cell(&CellValue::text("100.00")), Some(100));
        assert_eq!(parse_count_cell(&CellValue::Null), None);
        assert_eq!(parse_count_cell(&CellValue::text("NULL")), None);
        assert_eq!(parse_count_cell(&CellValue::text("42.5")), None);
        assert_eq!(parse_count_cell(&CellValue::text("")), None);
    }

    #[test]
    fn table_data_count_sql_covers_dialects() {
        let mysql = connection();
        assert_eq!(
            table_data_count_sql(&mysql, "app", "", "users", "active = 1"),
            "SELECT COUNT(*) AS cnt FROM `users` WHERE (active = 1)"
        );

        let mut pg = connection();
        pg.db_type = "postgres".into();
        assert_eq!(
            table_data_count_sql(&pg, "app", "public", "events", "status = 'ok'"),
            "SELECT COUNT(*) AS cnt FROM \"public\".\"events\" WHERE (status = 'ok')"
        );

        let mut neo4j = connection();
        neo4j.db_type = "neo4j".into();
        assert_eq!(
            table_data_count_sql(&neo4j, "", "", "Person", "n.age > 18"),
            "MATCH (n:`Person`) WHERE (n.age > 18) RETURN count(n) AS cnt"
        );

        let mut nebula = connection();
        nebula.db_type = "nebula".into();
        assert_eq!(
            table_data_count_sql(&nebula, "space", "", "person", "v.person.age > 18"),
            "MATCH (v:`person`) WHERE v.person.age > 18 RETURN count(v) AS cnt;"
        );

        let mut salesforce = connection();
        salesforce.db_type = "salesforce".into();
        assert_eq!(
            table_data_count_sql(&salesforce, "", "", "Account", "Name != null"),
            "SELECT COUNT(Id) cnt FROM Account WHERE (Name != null)"
        );

        let mut gbase8s = connection();
        gbase8s.db_type = "gbase8s".into();
        assert_eq!(
            table_data_count_sql(&gbase8s, "db", "gbasedbt", "orders", ""),
            "SELECT COUNT(*) AS cnt FROM orders"
        );
    }

    #[test]
    fn supports_table_last_page_covers_sql_structured_and_unbounded_engines() {
        for db_type in [
            "mysql",
            "postgres",
            "neo4j",
            "mongodb",
            "elasticsearch",
            "easysearch",
            "solr",
            "couchdb",
            "meilisearch",
            "nacos",
        ] {
            let mut conn = connection();
            conn.db_type = db_type.into();
            assert!(
                conn.supports_table_last_page("app"),
                "expected {db_type} to support last page"
            );
        }

        let mut consul = connection();
        consul.db_type = "consul".into();
        assert!(consul.supports_table_last_page("services"));
        assert!(!consul.supports_table_last_page("kv"));

        for db_type in [
            "milvus",
            "dynamodb",
            "hbase",
            "victoriametrics",
            "influxdb",
            "jdbc",
            "cassandra",
        ] {
            let mut conn = connection();
            conn.db_type = db_type.into();
            assert!(
                !conn.supports_table_last_page("app"),
                "expected {db_type} not to support last page"
            );
        }
    }

    #[test]
    fn parse_table_data_response_reads_optional_total_count() {
        let with_total = parse_table_data_response(&json!({
            "columns": ["id"],
            "column_types": ["INT"],
            "rows": [["1"]],
            "has_more": true,
            "total_count": 250
        }))
        .expect("valid table data with total_count");
        assert_eq!(with_total.total_rows, Some(250));
        assert!(with_total.has_more);

        let without_total = parse_table_data_response(&json!({
            "columns": ["id"],
            "column_types": ["INT"],
            "rows": [["1"]],
            "has_more": false
        }))
        .expect("valid table data without total_count");
        assert_eq!(without_total.total_rows, None);
        assert!(!without_total.has_more);
    }

    #[test]
    fn parse_table_data_response_reads_affected_rows_truncated_and_messages() {
        let parsed = parse_table_data_response(&json!({
            "columns": ["id"],
            "column_types": ["INT"],
            "rows": [["1"]],
            "has_more": true,
            "affected_rows": 7,
            "truncated": true,
            "messages": [
                { "severity": "Warning", "message": "value clipped", "code": "01000", "detail": "column", "hint": "widen" },
                { "severity": "NOTICE", "message": "ok" }
            ]
        }))
        .expect("table data with metadata");
        assert_eq!(parsed.affected_rows, Some(7));
        assert!(parsed.truncated);
        assert!(parsed.has_more, "pagination flag stays independent of truncated");
        assert_eq!(parsed.messages.len(), 2);
        assert_eq!(
            parsed.messages[0].format_line(),
            "WARNING: value clipped (code: 01000, detail: column, hint: widen)"
        );
        assert_eq!(parsed.messages[1].format_line(), "NOTICE: ok");

        // has_more alone must never be read as truncated, and truncated alone
        // never as pagination.
        let paginated_only = parse_table_data_response(&json!({
            "columns": ["id"],
            "rows": [["1"]],
            "has_more": true
        }))
        .expect("paginated data");
        assert!(paginated_only.has_more);
        assert!(!paginated_only.truncated);
        assert_eq!(paginated_only.affected_rows, None);
        assert!(paginated_only.messages.is_empty());

        let truncated_only = parse_table_data_response(&json!({
            "columns": [],
            "rows": [],
            "has_more": false,
            "affected_rows": 0,
            "truncated": true
        }))
        .expect("truncated data");
        assert!(truncated_only.truncated);
        assert!(!truncated_only.has_more);
    }

    #[test]
    fn affected_rows_dddl_vs_dml_distinction() {
        assert_eq!(
            reportable_affected_rows("INSERT INTO t VALUES (1)", Some(1)),
            Some(1)
        );
        assert_eq!(
            reportable_affected_rows("UPDATE t SET x = 1 WHERE id = 2", Some(0)),
            Some(0),
            "DML zero is a real count"
        );
        assert_eq!(
            reportable_affected_rows("DELETE FROM t WHERE id = 2", Some(0)),
            Some(0)
        );
        assert_eq!(
            reportable_affected_rows("CREATE TABLE t (id INT)", Some(0)),
            None,
            "DDL zero is not reported as a misleading count"
        );
        assert_eq!(
            reportable_affected_rows("ALTER TABLE t ADD COLUMN x INT", Some(0)),
            None
        );
        assert_eq!(
            reportable_affected_rows("CREATE TABLE t (id INT)", Some(4)),
            Some(4),
            "a positive server count is always shown"
        );
        assert_eq!(reportable_affected_rows("UPDATE t SET x = 1", None), None);
        assert!(sql_is_dml_statement("  -- note\n update t set x = 1"));
        assert!(!sql_is_dml_statement("CREATE INDEX i ON t (x)"));
    }

    #[test]
    fn parse_dump_rows_response_keeps_raw_values_and_truncates_at_limit() {
        let parsed = parse_dump_rows_response(
            &json!({
                "columns": ["id", "note"],
                "column_types": ["int", "varchar"],
                "rows": [
                    [1, null],
                    [2, "NULL"],
                    [3, "keep"]
                ],
                "truncated": false
            }),
            2,
        )
        .expect("dump rows");
        assert!(parsed.truncated, "limit + 1 rows means truncated");
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(parsed.rows[0][1], json!(null));
        assert_eq!(parsed.rows[1][1], json!("NULL"));
        let insert = dialect_ops::dump_insert_sql(
            "mysql",
            "shop",
            "t",
            &parsed.columns,
            &parsed.column_types,
            &parsed.rows[0],
        );
        assert_eq!(insert, "INSERT INTO `shop`.`t` (`id`, `note`) VALUES (1, NULL);");
        let insert_literal_null = dialect_ops::dump_insert_sql(
            "mysql",
            "shop",
            "t",
            &parsed.columns,
            &parsed.column_types,
            &parsed.rows[1],
        );
        assert_eq!(insert_literal_null, "INSERT INTO `shop`.`t` (`id`, `note`) VALUES (2, 'NULL');");

        let server_flag = parse_dump_rows_response(
            &json!({ "columns": ["id"], "rows": [[1]], "truncated": true }),
            100,
        )
        .expect("server-truncated dump rows");
        assert!(server_flag.truncated);
        assert_eq!(server_flag.rows.len(), 1);
    }

    #[gpui::test]
    fn table_pager_preserves_total_rows_across_tabs_and_resets_on_filter_clear(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = std::env::temp_dir().join(format!("omdb-gpui-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("OMDB_DATA_DIR", &dir);

        cx.update(|cx| {
            cx.text_system()
                .add_fonts(
                    guic_gpui_assets::BUNDLED_FONTS
                        .iter()
                        .map(|font| Cow::Borrowed(*font))
                        .collect(),
                )
                .expect("bundled fonts must load");
            gpui_kit::init(cx);
            keymap::install(cx);
            theme::apply(theme::ThemeChoice::GlassLight, true, cx);
        });
        let initial_settings = load_settings();
        save_settings(
            &initial_settings.language,
            theme::ThemeChoice::GlassLight,
            None,
            &initial_settings.fonts(),
            initial_settings.grid_show_types,
            initial_settings.show_comments,
            initial_settings.grid_zoom,
        );

        let opened = cx.update(|cx| open_shell_window(cx, None, false));
        assert!(opened, "open_shell_window should succeed");
        cx.run_until_parked();

        let win_handle = cx.windows()[0];
        let mut visual_cx = gpui::VisualTestContext::from_window(win_handle, cx);
        visual_cx.simulate_resize(gpui_kit::size(px(1200.), px(780.)));

        let app: Entity<Omdb> = visual_cx
            .update(|window, cx| {
                window
                    .root::<gpui_kit::component::Root>()
                    .flatten()
                    .and_then(|r| r.read(cx).view().clone().downcast::<Omdb>().ok())
            })
            .expect("main window Root should wrap Omdb entity");

        let mut mysql_conn = connection();
        mysql_conn.id = "conn-mysql".into();
        mysql_conn.db_type = "mysql".into();

        let mut milvus_conn = connection();
        milvus_conn.id = "conn-milvus".into();
        milvus_conn.db_type = "milvus".into();

        let make_delegate = |conn: Connection, table_name: &str, app_weak: gpui_kit::WeakEntity<Omdb>| {
            GridDelegate {
                columns: vec!["id".into()],
                rows: vec![vec![CellValue::text("1")]],
                meta: vec![ColumnMeta {
                    name: "id".into(),
                    data_type: "int".into(),
                    is_nullable: Some(false),
                    is_primary_key: true,
                    comment: String::new(),
                    column_default: None,
                    extra: None,
                }],
                show_comments: false,
                show_types: false,
                stripe: false,
                zoom: 1.0,
                null_display_text: "NULL".into(),
                hidden: HashSet::new(),
                widths: Rc::new(RefCell::new(HashMap::new())),
                viewport: Rc::new(Cell::new(600.0)),
                order: vec![0],
                frozen: 0,
                app: app_weak.clone(),
                connection: Some(conn),
                table_name: Some(table_name.to_string()),
                row_offset: 0,
                selected: 0,
                selection: crate::grid::GridSelection::default(),
                editing: None,
                dirty: HashSet::new(),
                new_rows: HashSet::new(),
                deleted_rows: HashSet::new(),
                weak: Some(app_weak),
                editable: true,
                sort_keys: Vec::new(),
                fit_widths: RefCell::new(HashMap::new()),
            }
        };

        visual_cx.update(|window, cx| {
            app.update(cx, |this, cx| {
                this.connections = vec![mysql_conn.clone(), milvus_conn.clone()];
                this.tabs = vec![
                    Tab {
                        kind: TabKind::Table,
                        key: "conn-mysql|app|users".into(),
                        title: "users".into(),
                        connection_id: "conn-mysql".into(),
                        database: "app".into(),
                        schema: String::new(),
                        table: "users".into(),
                    },
                    Tab {
                        kind: TabKind::Table,
                        key: "conn-milvus|default|vec".into(),
                        title: "vec".into(),
                        connection_id: "conn-milvus".into(),
                        database: "default".into(),
                        schema: String::new(),
                        table: "vec".into(),
                    },
                ];
                this.active = Some(0);
                this.columns = vec!["id".into()];
                this.rows = vec![
                    vec![CellValue::Null],
                    vec![CellValue::text("NULL")],
                    vec![CellValue::text("")],
                ];
                this.table_page = 2;
                this.table_has_more = true;
                this.table_total_rows = None;
                let delegate = make_delegate(mysql_conn.clone(), "users", cx.entity().downgrade());
                this.install_grid(delegate, window, cx);
                assert!(this.active_table_supports_last_page());
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            app.update(cx, |this, cx| {
                this.table_total_rows = Some(250);
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        visual_cx.run_until_parked();

        // Save MySQL tab (with table_total_rows = Some(250)), switch to Milvus tab, then back.
        visual_cx.update(|window, cx| {
            app.update(cx, |this, cx| {
                this.save_active_table_result();
                this.active = Some(1);
                this.table_page = 1;
                this.table_has_more = true;
                this.table_total_rows = None;
                let delegate = make_delegate(milvus_conn.clone(), "vec", cx.entity().downgrade());
                this.install_grid(delegate, window, cx);
                assert!(!this.active_table_supports_last_page());
                this.save_active_table_result();

                this.active = Some(0);
                let restored = this.restore_table_result("conn-mysql|app|users", window, cx);
                assert!(restored);
                assert_eq!(this.table_page, 2);
                assert_eq!(this.table_total_rows, Some(250));
                assert!(this.active_table_supports_last_page());
                // Cache restore keeps SQL NULL, literal "NULL", and "" apart.
                assert_eq!(
                    this.rows,
                    vec![
                        vec![CellValue::Null],
                        vec![CellValue::text("NULL")],
                        vec![CellValue::text("")],
                    ]
                );

                this.clear_table_filters(window, cx);
                assert_eq!(this.table_page, 1);
                assert!(!this.table_has_more);
                assert_eq!(this.table_total_rows, None);
            });
            window.draw(cx).clear(cx);
        });
        visual_cx.run_until_parked();

        std::fs::remove_dir_all(&dir).ok();
    }

    #[gpui::test]
    fn tab_click_and_close_preserve_workspace_close_shortcut(cx: &mut gpui::TestAppContext) {
        let dir = std::env::temp_dir().join(format!("omdb-gpui-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("OMDB_DATA_DIR", &dir);

        cx.update(|cx| {
            cx.text_system()
                .add_fonts(
                    guic_gpui_assets::BUNDLED_FONTS
                        .iter()
                        .map(|font| Cow::Borrowed(*font))
                        .collect(),
                )
                .expect("bundled fonts must load");
            gpui_kit::init(cx);
            keymap::install(cx);
            theme::apply(theme::ThemeChoice::GlassLight, true, cx);
        });
        let initial_settings = load_settings();
        save_settings(
            &initial_settings.language,
            theme::ThemeChoice::GlassLight,
            None,
            &initial_settings.fonts(),
            initial_settings.grid_show_types,
            initial_settings.show_comments,
            initial_settings.grid_zoom,
        );

        let opened = cx.update(|cx| open_shell_window(cx, None, false));
        assert!(opened, "open_shell_window should succeed");
        cx.run_until_parked();

        let win_handle = cx.windows()[0];
        let mut visual_cx = gpui::VisualTestContext::from_window(win_handle, cx);
        visual_cx.simulate_resize(gpui_kit::size(px(1200.), px(780.)));

        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        };
        let click_selector = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
            let bounds = cx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("expected debug_bounds for {selector}"));
            let center = bounds.center();
            cx.simulate_mouse_move(center, None, Default::default());
            draw(cx);
            cx.simulate_mouse_down(center, MouseButton::Left, Default::default());
            draw(cx);
            cx.simulate_mouse_up(center, MouseButton::Left, Default::default());
            draw(cx);
        };

        let app: Entity<Omdb> = visual_cx
            .update(|window, cx| {
                window
                    .root::<gpui_kit::component::Root>()
                    .flatten()
                    .and_then(|r| r.read(cx).view().clone().downcast::<Omdb>().ok())
            })
            .expect("main window Root should wrap Omdb entity");

        let mut mysql_conn = connection();
        mysql_conn.id = "conn-mysql".into();
        mysql_conn.db_type = "mysql".into();

        let make_delegate =
            |conn: Connection, table_name: &str, app_weak: gpui_kit::WeakEntity<Omdb>| {
                GridDelegate {
                    columns: vec!["id".into()],
                    rows: vec![vec![CellValue::text("1")]],
                    meta: vec![ColumnMeta {
                        name: "id".into(),
                        data_type: "int".into(),
                        is_nullable: Some(false),
                        is_primary_key: true,
                        comment: String::new(),
                        column_default: None,
                        extra: None,
                    }],
                    show_comments: false,
                    show_types: false,
                    stripe: false,
                    zoom: 1.0,
                    null_display_text: "NULL".into(),
                    hidden: HashSet::new(),
                    widths: Rc::new(RefCell::new(HashMap::new())),
                    viewport: Rc::new(Cell::new(600.0)),
                    order: vec![0],
                    frozen: 0,
                    app: app_weak.clone(),
                    connection: Some(conn),
                    table_name: Some(table_name.to_string()),
                    row_offset: 0,
                    selected: 0,
                    selection: crate::grid::GridSelection::default(),
                    editing: None,
                    dirty: HashSet::new(),
                    new_rows: HashSet::new(),
                    deleted_rows: HashSet::new(),
                    weak: Some(app_weak),
                    editable: true,
                    sort_keys: Vec::new(),
                    fit_widths: RefCell::new(HashMap::new()),
                }
            };

        let make_table_state = |conn: Connection,
                                table_name: &str,
                                app_weak: gpui_kit::WeakEntity<Omdb>,
                                window: &mut Window,
                                cx: &mut Context<Omdb>| {
            let delegate = make_delegate(conn, table_name, app_weak);
            let grid = cx.new(|cx| {
                TableState::new(delegate, window, cx)
                    .col_resizable(true)
                    .cell_selectable(true)
                    .row_header(false)
            });
            TableResultState {
                grid: Some(grid),
                columns: vec!["id".into()],
                column_meta: Vec::new(),
                rows: vec![vec![CellValue::text("1")]],
                table_has_more: false,
                table_page: 1,
                table_total_rows: Some(1),
                selected_row: 0,
                selected_column: 0,
                where_value: String::new(),
                order_value: String::new(),
                filters_visible: false,
                query_ms: None,
                pending_edits: HashMap::new(),
                new_rows: HashSet::new(),
                new_row_staged: HashSet::new(),
                pending_deletes: HashMap::new(),
            }
        };

        let mut query_key = String::new();
        let mut users_grid: Option<Entity<TableState<GridDelegate>>> = None;
        visual_cx.update(|window, cx| {
            app.update(cx, |this, cx| {
                this.connections = vec![mysql_conn.clone()];
                this.open_query(window, cx);
                query_key = this.queries[0].key.clone();

                let users_key = "conn-mysql|app|users".to_string();
                let orders_key = "conn-mysql|app|orders".to_string();
                let users_state = make_table_state(
                    mysql_conn.clone(),
                    "users",
                    cx.entity().downgrade(),
                    window,
                    cx,
                );
                let orders_state = make_table_state(
                    mysql_conn.clone(),
                    "orders",
                    cx.entity().downgrade(),
                    window,
                    cx,
                );
                this.table_results
                    .insert(users_key.clone(), users_state.clone());
                this.table_results.insert(orders_key.clone(), orders_state);
                this.tabs = vec![
                    Tab {
                        kind: TabKind::Table,
                        key: users_key,
                        title: "users".into(),
                        connection_id: "conn-mysql".into(),
                        database: "app".into(),
                        schema: String::new(),
                        table: "users".into(),
                    },
                    Tab {
                        kind: TabKind::Table,
                        key: orders_key,
                        title: "orders".into(),
                        connection_id: "conn-mysql".into(),
                        database: "app".into(),
                        schema: String::new(),
                        table: "orders".into(),
                    },
                ];
                this.show_query = false;
                this.active = Some(0);
                this.columns = vec!["id".into()];
                this.rows = vec![vec![CellValue::text("1")]];
                this.grid = users_state.grid.clone();
                users_grid = users_state.grid.clone();
                this.table_page = 1;
                this.table_has_more = false;
                this.table_total_rows = Some(1);
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        visual_cx.run_until_parked();

        // Scenario A: focus Tab 0 grid, click Tab 1 with the mouse, press Cmd+W.
        visual_cx.update(|window, cx| {
            let grid = users_grid.as_ref().expect("users grid");
            Focusable::focus_handle(&*grid.read(cx), cx).focus(window, cx);
        });
        draw(&mut visual_cx);

        click_selector(&mut visual_cx, "tab-label-tab-conn-mysql|app|orders");
        assert_eq!(visual_cx.read_entity(&app, |this, _| this.active), Some(1));
        assert!(visual_cx.update(|window, cx| window.is_action_available(&CloseTab, cx)));

        visual_cx.simulate_keystrokes("cmd-w");
        draw(&mut visual_cx);
        assert_eq!(
            visual_cx.read_entity(&app, |this, _| (this.tabs.len(), this.active)),
            (1, Some(0)),
            "Cmd+W after clicking Tab 1 should close orders"
        );

        // Scenario B: consecutive Cmd+W closes Tab 0 without clicking outside.
        visual_cx.simulate_keystrokes("cmd-w");
        draw(&mut visual_cx);
        assert!(
            visual_cx.read_entity(&app, |this, _| this.tabs.is_empty()),
            "consecutive Cmd+W should close users"
        );

        // Scenario C: clicking a Query tab from a focused Table grid, then Cmd+W.
        visual_cx.update(|window, cx| {
            app.update(cx, |this, cx| {
                let users_key = "conn-mysql|app|users".to_string();
                let users_state = make_table_state(
                    mysql_conn.clone(),
                    "users",
                    cx.entity().downgrade(),
                    window,
                    cx,
                );
                this.table_results
                    .insert(users_key.clone(), users_state.clone());
                this.tabs.push(Tab {
                    kind: TabKind::Table,
                    key: users_key,
                    title: "users".into(),
                    connection_id: "conn-mysql".into(),
                    database: "app".into(),
                    schema: String::new(),
                    table: "users".into(),
                });
                this.show_query = false;
                this.active = Some(0);
                this.grid = users_state.grid.clone();
                users_grid = users_state.grid.clone();
                cx.notify();
            });
            window.draw(cx).clear(cx);
        });
        visual_cx.run_until_parked();

        visual_cx.update(|window, cx| {
            let grid = users_grid.as_ref().expect("users grid");
            Focusable::focus_handle(&*grid.read(cx), cx).focus(window, cx);
        });
        draw(&mut visual_cx);

        let query_selector: &'static str =
            Box::leak(format!("tab-label-tab-{query_key}").into_boxed_str());
        click_selector(&mut visual_cx, query_selector);
        assert!(visual_cx.read_entity(&app, |this, _| this.show_query));
        assert!(visual_cx.update(|window, cx| window.is_action_available(&CloseTab, cx)));

        visual_cx.simulate_keystrokes("cmd-w");
        draw(&mut visual_cx);
        assert!(
            visual_cx.read_entity(&app, |this, _| this.queries.is_empty()),
            "Cmd+W after clicking Query tab should close the query tab"
        );

        // Scenario D: after focus blur, on_focus_lost and clicking the active tab keep Cmd+W working.
        visual_cx.update(|window, cx| {
            window.blur(cx);
        });
        draw(&mut visual_cx);
        assert!(
            visual_cx.update(|window, cx| window.is_action_available(&CloseTab, cx)),
            "on_focus_lost should keep CloseTab available after blur"
        );

        click_selector(&mut visual_cx, "tab-label-tab-conn-mysql|app|users");
        assert!(visual_cx.update(|window, cx| window.is_action_available(&CloseTab, cx)));
        visual_cx.simulate_keystrokes("cmd-w");
        draw(&mut visual_cx);
        assert!(
            visual_cx.read_entity(&app, |this, _| this.tabs.is_empty()),
            "Cmd+W after clicking already-active tab should close users"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[gpui::test]
    fn apply_preferences_propagates_grid_stripe_to_active_and_cached_grids(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = std::env::temp_dir().join(format!("omdb-gpui-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("OMDB_DATA_DIR", &dir);

        cx.update(|cx| {
            cx.text_system()
                .add_fonts(
                    guic_gpui_assets::BUNDLED_FONTS
                        .iter()
                        .map(|font| Cow::Borrowed(*font))
                        .collect(),
                )
                .expect("bundled fonts must load");
            gpui_kit::init(cx);
            keymap::install(cx);
            theme::apply(theme::ThemeChoice::GlassLight, true, cx);
        });
        let initial_settings = load_settings();
        save_settings(
            &initial_settings.language,
            theme::ThemeChoice::GlassLight,
            None,
            &initial_settings.fonts(),
            initial_settings.grid_show_types,
            initial_settings.show_comments,
            initial_settings.grid_zoom,
        );

        let opened = cx.update(|cx| open_shell_window(cx, None, false));
        assert!(opened, "open_shell_window should succeed");
        cx.run_until_parked();

        let win_handle = cx.windows()[0];
        let mut visual_cx = gpui::VisualTestContext::from_window(win_handle, cx);
        let app: Entity<Omdb> = visual_cx
            .update(|window, cx| {
                window
                    .root::<gpui_kit::component::Root>()
                    .flatten()
                    .and_then(|r| r.read(cx).view().clone().downcast::<Omdb>().ok())
            })
            .expect("main window Root should wrap Omdb entity");

        let make_grid =
            |app_weak: gpui_kit::WeakEntity<Omdb>, window: &mut Window, cx: &mut gpui::App| {
                let delegate = GridDelegate {
                    columns: vec!["id".into()],
                    rows: vec![vec![CellValue::text("1")]],
                    meta: vec![ColumnMeta {
                        name: "id".into(),
                        data_type: "int".into(),
                        is_nullable: Some(false),
                        is_primary_key: true,
                        comment: String::new(),
                        column_default: None,
                        extra: None,
                    }],
                    show_comments: false,
                    show_types: false,
                    stripe: false,
                    zoom: 1.0,
                    null_display_text: "NULL".into(),
                    hidden: HashSet::new(),
                    widths: Rc::new(RefCell::new(HashMap::new())),
                    viewport: Rc::new(Cell::new(600.0)),
                    order: vec![0],
                    frozen: 0,
                    row_offset: 0,
                    selected: 0,
                    selection: crate::grid::GridSelection::default(),
                    editing: None,
                    dirty: HashSet::new(),
                    new_rows: HashSet::new(),
                    deleted_rows: HashSet::new(),
                    weak: Some(app_weak.clone()),
                    app: app_weak,
                    connection: None,
                    table_name: None,
                    editable: false,
                    sort_keys: Vec::new(),
                    fit_widths: RefCell::new(HashMap::new()),
                };
                cx.new(|cx| TableState::new(delegate, window, cx))
            };

        let (active_grid, cached_grid) = visual_cx.update(|window, cx| {
            app.update(cx, |this, cx| {
                let active_grid = make_grid(cx.entity().downgrade(), window, cx);
                let cached_grid = make_grid(cx.entity().downgrade(), window, cx);
                this.grid = Some(active_grid.clone());
                this.table_results.insert(
                    "conn-mysql|app|cached".into(),
                    TableResultState {
                        grid: Some(cached_grid.clone()),
                        columns: vec!["id".into()],
                        column_meta: Vec::new(),
                        rows: vec![vec![CellValue::text("1")]],
                        table_has_more: false,
                        table_page: 1,
                        table_total_rows: Some(1),
                        selected_row: 0,
                        selected_column: 0,
                        where_value: String::new(),
                        order_value: String::new(),
                        filters_visible: false,
                        query_ms: None,
                        pending_edits: HashMap::new(),
                        new_rows: HashSet::new(),
                        new_row_staged: HashSet::new(),
                        pending_deletes: HashMap::new(),
                    },
                );
                let mut settings = load_settings();
                settings.grid_stripe = true;
                this.apply_preferences(&settings, cx);
                (active_grid, cached_grid)
            })
        });

        assert!(visual_cx.read_entity(&active_grid, |g, _| g.delegate().stripe));
        assert!(visual_cx.read_entity(&cached_grid, |g, _| g.delegate().stripe));

        visual_cx.update(|_, cx| {
            app.update(cx, |this, cx| {
                let mut settings = load_settings();
                settings.grid_stripe = false;
                this.apply_preferences(&settings, cx);
            });
        });

        assert!(!visual_cx.read_entity(&active_grid, |g, _| g.delegate().stripe));
        assert!(!visual_cx.read_entity(&cached_grid, |g, _| g.delegate().stripe));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn save_window_size_ignores_degenerate_and_non_finite_dimensions() {
        let dir = std::env::temp_dir().join(format!("omdb-window-size-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        paths::set_test_app_dir(Some(dir.clone()));

        save_window_size(1720.0, 1020.0);
        for (w, h) in [
            (0.0, 0.0),
            (150.0, 900.0),
            (1720.0, 199.0),
            (f32::NAN, 900.0),
            (1720.0, f32::INFINITY),
        ] {
            save_window_size(w, h);
        }
        let saved = load_settings();
        assert_eq!(saved.window_width, 1720.0);
        assert_eq!(saved.window_height, 1020.0);

        paths::set_test_app_dir(None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[gpui::test]
    fn window_size_persists_rapid_resize_on_quit_and_ignores_detached_windows(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = std::env::temp_dir().join(format!("omdb-window-quit-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        paths::set_test_app_dir(Some(dir.clone()));

        cx.update(|cx| {
            cx.text_system()
                .add_fonts(
                    guic_gpui_assets::BUNDLED_FONTS
                        .iter()
                        .map(|font| Cow::Borrowed(*font))
                        .collect(),
                )
                .expect("bundled fonts must load");
            gpui_kit::init(cx);
            keymap::install(cx);
            theme::apply(theme::ThemeChoice::GlassLight, true, cx);
        });

        let opened = cx.update(|cx| open_shell_window(cx, None, false));
        assert!(opened, "open_shell_window should succeed");
        cx.run_until_parked();

        let main_handle = cx.windows()[0];
        let mut main_cx = gpui::VisualTestContext::from_window(main_handle, cx);
        for (w, h) in [(1445.0, 905.0), (1680.0, 1020.0), (1760.0, 1040.0)] {
            main_cx.simulate_resize(gpui_kit::size(px(w), px(h)));
        }
        // Flush immediately before the 250ms debounce fires, matching Cmd+Q / on_app_quit.
        main_cx.update(|_, cx| persist_main_window_size(cx));
        let after_main = load_settings();
        assert_eq!(after_main.window_width, 1760.0);
        assert_eq!(after_main.window_height, 1040.0);

        let detached_opened = main_cx.update(|_, cx| open_shell_window(cx, None, true));
        assert!(detached_opened, "detached open_shell_window should succeed");
        main_cx.run_until_parked();
        let detached_handle = cx
            .windows()
            .into_iter()
            .find(|handle| *handle != main_handle)
            .expect("detached window handle");
        let mut detached_cx = gpui::VisualTestContext::from_window(detached_handle, cx);
        detached_cx.simulate_resize(gpui_kit::size(px(800.0), px(520.0)));
        detached_cx.update(|_, cx| persist_main_window_size(cx));
        let after_detached = load_settings();
        assert_eq!(after_detached.window_width, 1760.0);
        assert_eq!(after_detached.window_height, 1040.0);

        paths::set_test_app_dir(None);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod safety_tests {
    use super::*;

    fn mysql_config(extra: serde_json::Value) -> serde_json::Value {
        let mut base = json!({
            "host": "localhost",
            "port": 3306,
            "username": "root",
            "password": "",
            "database": "app",
        });
        if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                base.insert(key.clone(), value.clone());
            }
        }
        base
    }

    fn connection_with(config: serde_json::Value) -> Connection {
        Connection {
            id: "test".into(),
            name: "test".into(),
            db_type: "mysql".into(),
            driver_profile: None,
            default_schema: None,
            config,
        }
    }

    fn tab(kind: TabKind, key: &str, database: &str, table: &str) -> Tab {
        Tab {
            kind,
            key: key.to_string(),
            title: key.to_string(),
            connection_id: "c".into(),
            database: database.to_string(),
            schema: "s".into(),
            table: table.to_string(),
        }
    }

    #[test]
    fn connection_production_semantics_follow_core_contract() {
        let core_wide = connection_with(mysql_config(json!({"is_production": true})));
        assert!(core_wide.core_config().is_some(), "test config must use the core path");
        assert!(core_wide.has_production_protection());
        assert!(core_wide.is_production_database("anything"));
        assert!(core_wide.is_production_database(""));
        assert_eq!(core_wide.production_badge_scope(), "database");

        let selected = connection_with(mysql_config(json!({
            "is_production": false,
            "production_databases": ["Prod_App", "`billing`"],
            "production_badge_scope": "connection",
        })));
        assert!(selected.core_config().is_some(), "test config must use the core path");
        assert!(selected.has_production_protection());
        assert!(selected.is_production_database("prod_app"));
        assert!(selected.is_production_database("BILLING"));
        assert!(selected.is_production_database("`Prod_App`"));
        assert!(!selected.is_production_database("staging"));
        assert!(!selected.is_production_database(""));
        assert_eq!(selected.production_badge_scope(), "connection");

        let legacy = connection_with(mysql_config(json!({
            "is_production": true,
            "production_databases": ["app"],
        })));
        assert!(legacy.is_production_database("other_db"));
        assert_eq!(legacy.production_badge_scope(), "database");

        let none = connection_with(mysql_config(json!({})));
        assert!(!none.has_production_protection());
        assert!(!none.is_production_database("app"));

        assert!(production_database_matches(
            false,
            &["Prod_App".to_string()],
            "`prod_app`"
        ));
        assert!(!production_database_matches(
            false,
            &[],
            "prod_app"
        ));
    }

    #[test]
    fn production_form_load_recognizes_canonical_selected_and_legacy_configs() {
        let canonical_all = mysql_config(json!({"is_production": true}));
        assert!(crate::connection_form::production_toggle_value(Some(&canonical_all)));
        assert_eq!(
            crate::connection_form::production_scope_value(Some(&canonical_all)),
            "all"
        );

        let canonical_selected = mysql_config(json!({
            "is_production": false,
            "production_databases": ["app"],
        }));
        assert!(crate::connection_form::production_toggle_value(Some(&canonical_selected)));
        assert_eq!(
            crate::connection_form::production_scope_value(Some(&canonical_selected)),
            "selected"
        );

        // Legacy desktop configs stored both flags; the toggle must still load
        // as enabled and the scope as selected.
        let legacy = mysql_config(json!({
            "is_production": true,
            "production_databases": ["app"],
        }));
        assert!(crate::connection_form::production_toggle_value(Some(&legacy)));
        assert_eq!(
            crate::connection_form::production_scope_value(Some(&legacy)),
            "selected"
        );

        let off = mysql_config(json!({"is_production": false}));
        assert!(!crate::connection_form::production_toggle_value(Some(&off)));
        assert_eq!(
            crate::connection_form::production_scope_value(Some(&off)),
            "all"
        );
    }

    #[test]
    fn production_save_settings_validate_selected_scope_and_order() {
        assert_eq!(
            resolve_production_settings(false, "selected", "app"),
            Ok((false, Vec::new()))
        );
        assert_eq!(
            resolve_production_settings(true, "all", "app"),
            Ok((true, Vec::new()))
        );
        assert_eq!(
            resolve_production_settings(true, "selected", " app, billing \n"),
            Ok((false, vec!["app".to_string(), "billing".to_string()]))
        );
        assert!(resolve_production_settings(true, "selected", " , \n ").is_err());
        assert!(resolve_production_settings(true, "selected", "").is_err());
    }

    #[test]
    fn production_sql_target_detection_handles_cross_database_and_normalization() {
        let selected = connection_with(mysql_config(json!({
            "is_production": false,
            "production_databases": ["Prod_App"],
        })));
        assert!(selected.core_config().is_some());
        assert!(!selected.targets_production_sql("staging", "SELECT * FROM staging.users"));
        assert!(selected
            .targets_production_sql("staging", "DELETE FROM prod_app.users WHERE id = 1"));
        assert!(selected
            .targets_production_sql("staging", "UPDATE `PROD_APP`.`users` SET x = 1"));
        assert!(selected.targets_production_sql("prod_app", "SELECT 1"));

        let core_wide = connection_with(mysql_config(json!({"is_production": true})));
        assert!(core_wide.targets_production_sql("anything", "DELETE FROM t"));
    }

    #[test]
    fn read_only_connections_block_inline_editing() {
        let editable = connection_with(mysql_config(json!({"read_only": false})));
        assert!(!editable.is_read_only());
        assert!(editable.supports_inline_table_edit());

        let read_only = connection_with(mysql_config(json!({"read_only": true})));
        assert!(read_only.is_read_only());
        assert!(!read_only.supports_inline_table_edit());
    }

    #[test]
    fn sql_danger_classification_covers_cte_alter_and_multi_statement() {
        assert_eq!(detect_dangerous_sql("DELETE FROM orders WHERE id = 1"), None);
        assert_eq!(
            detect_dangerous_sql("DELETE FROM orders"),
            Some(DangerousSqlKind::DeleteWithoutWhere)
        );
        assert_eq!(
            detect_dangerous_sql(
                "WITH ids AS (SELECT id FROM orders WHERE id = 1) DELETE FROM orders"
            ),
            Some(DangerousSqlKind::DeleteWithoutWhere)
        );
        assert_eq!(
            detect_dangerous_sql(
                "WITH ids AS (SELECT id FROM orders) UPDATE orders SET status = 'x'"
            ),
            Some(DangerousSqlKind::UpdateWithoutWhere)
        );
        assert_eq!(
            detect_dangerous_sql(
                "WITH ids AS (SELECT id FROM orders) UPDATE orders SET status = 'x' WHERE id = 1"
            ),
            None
        );
        assert_eq!(
            detect_dangerous_sql("ALTER TABLE users DROP COLUMN email"),
            Some(DangerousSqlKind::AlterDrop)
        );
        assert_eq!(
            detect_dangerous_sql("SELECT 1; DROP TABLE users"),
            Some(DangerousSqlKind::Drop)
        );
        assert_eq!(
            detect_dangerous_sql("ALTER TABLE users COMMENT 'DROP COLUMN'"),
            None
        );
    }

    #[test]
    fn sql_read_only_proof_and_reason_are_conservative() {
        let mysql = connection_with(mysql_config(json!({"is_production": true})));
        assert!(sql_is_proven_read_only(
            &mysql,
            "SELECT * FROM users WHERE id = 1"
        ));
        assert!(!sql_is_proven_read_only(
            &mysql,
            "DELETE FROM users WHERE id = 1"
        ));
        assert!(!sql_is_proven_read_only(&mysql, "SELECT 1; SELECT 2"));
        assert!(!sql_is_proven_read_only(
            &mysql,
            "WITH x AS (SELECT 1) DELETE FROM users"
        ));
        assert!(!sql_is_proven_read_only(
            &mysql,
            "ALTER TABLE users DROP COLUMN email"
        ));
        assert!(dangerous_sql_reason(&mysql, "WITH x AS (SELECT 1) DELETE FROM users").is_some());
        assert!(dangerous_sql_reason(&mysql, "SELECT 1; DROP TABLE users").is_some());
        assert!(dangerous_sql_reason(&mysql, "UPDATE users SET a = 1 WHERE id = 3").is_none());
    }

    #[test]
    fn destructive_ddl_detection_covers_drops_and_ignores_literals() {
        assert!(!ddl_statements_destructive(&[
            "ALTER TABLE `u` ADD COLUMN `n` INT".to_string()
        ]));
        assert!(ddl_statements_destructive(&[
            "ALTER TABLE `u` DROP COLUMN `n`".to_string()
        ]));
        assert!(ddl_statements_destructive(&[
            "ALTER TABLE `u` DROP FOREIGN KEY `fk`".to_string()
        ]));
        assert!(!ddl_statements_destructive(&[
            "CREATE INDEX `i` ON `u` (`a`)".to_string()
        ]));
        assert!(ddl_statements_destructive(&["DROP TABLE `u`".to_string()]));
        assert!(ddl_statements_destructive(&[
            "TRUNCATE TABLE `u`".to_string()
        ]));
        assert!(!ddl_statements_destructive(&[
            "ALTER TABLE `u` COMMENT 'DROP COLUMN'".to_string()
        ]));
        assert!(ddl_statements_destructive(&[
            "ALTER TABLE `u` ADD COLUMN `n` INT".to_string(),
            "ALTER TABLE `u` DROP COLUMN `m`".to_string(),
        ]));
    }

    #[test]
    fn dirty_tab_detection_separates_active_and_background_state() {
        let clean = TableResultState {
            grid: None,
            columns: vec![],
            column_meta: vec![],
            rows: vec![],
            table_has_more: false,
            table_page: 1,
            table_total_rows: None,
            selected_row: 0,
            selected_column: 0,
            where_value: String::new(),
            order_value: String::new(),
            filters_visible: false,
            query_ms: None,
            pending_edits: HashMap::new(),
            new_rows: HashSet::new(),
            new_row_staged: HashSet::new(),
            pending_deletes: HashMap::new(),
        };
        assert!(!table_result_state_dirty(&clean));
        let mut dirty = clean.clone();
        dirty.new_rows.insert(0);
        assert!(table_result_state_dirty(&dirty));
        let mut deleted = clean;
        deleted.pending_deletes.insert(
            0,
            vec![(
                "id".to_string(),
                "int".to_string(),
                CellValue::text("1"),
            )],
        );
        assert!(table_result_state_dirty(&deleted));

        assert!(table_tab_dirty_from_flags(true, true, false));
        assert!(!table_tab_dirty_from_flags(true, false, true));
        assert!(!table_tab_dirty_from_flags(false, true, false));
        assert!(table_tab_dirty_from_flags(false, false, true));
    }

    #[test]
    fn bulk_close_targets_and_dirty_titles_match_exact_removed_set() {
        let tab_titles: Vec<String> = ["A", "B", "C"].iter().map(|s| s.to_string()).collect();
        let query_titles: Vec<String> = ["Q1", "Q2"].iter().map(|s| s.to_string()).collect();
        let all_dirty = |_: usize| true;

        let titles = dirty_titles_for_bulk_close(
            BulkCloseAction::Others(CloseTarget::Table(1)),
            &tab_titles,
            &query_titles,
            all_dirty,
            all_dirty,
        );
        assert_eq!(titles, vec!["A", "C", "Q1", "Q2"]);

        let titles = dirty_titles_for_bulk_close(
            BulkCloseAction::Others(CloseTarget::Query(0)),
            &tab_titles,
            &query_titles,
            all_dirty,
            all_dirty,
        );
        assert_eq!(titles, vec!["A", "B", "C", "Q2"]);

        let titles = dirty_titles_for_bulk_close(
            BulkCloseAction::Right(CloseTarget::Table(0)),
            &tab_titles,
            &query_titles,
            all_dirty,
            all_dirty,
        );
        assert_eq!(titles, vec!["B", "C", "Q1", "Q2"]);

        let titles = dirty_titles_for_bulk_close(
            BulkCloseAction::Right(CloseTarget::Query(0)),
            &tab_titles,
            &query_titles,
            all_dirty,
            all_dirty,
        );
        assert_eq!(titles, vec!["Q2"]);

        let titles = dirty_titles_for_bulk_close(
            BulkCloseAction::All,
            &tab_titles,
            &query_titles,
            all_dirty,
            all_dirty,
        );
        assert_eq!(titles, vec!["A", "B", "C", "Q1", "Q2"]);

        let titles = dirty_titles_for_bulk_close(
            BulkCloseAction::Right(CloseTarget::Table(0)),
            &tab_titles,
            &query_titles,
            |index| index == 1,
            |index| index == 0,
        );
        assert_eq!(titles, vec!["B", "Q1"]);
        assert_eq!(
            bulk_close_targets(BulkCloseAction::Right(CloseTarget::Query(1)), 3, 2),
            (vec![], vec![])
        );
    }

    #[test]
    fn clear_refresh_targets_active_and_background_table_tabs_without_touching_others() {
        let tabs = vec![
            tab(TabKind::Table, "t1", "app", "users"),
            tab(TabKind::Table, "t2", "app", "orders"),
            tab(TabKind::Table, "t3", "app", "users"),
            tab(TabKind::TableDesigner, "d1", "app", "users"),
        ];
        let (active, background) =
            table_tab_refresh_targets(&tabs, "c", "app", "users", Some(0), false);
        assert_eq!(active, Some(0));
        assert_eq!(background, vec!["t3"]);

        // The active tab is a different table: no reload, only the matching
        // background tab's saved result is invalidated.
        let (active, background) =
            table_tab_refresh_targets(&tabs, "c", "app", "users", Some(1), false);
        assert_eq!(active, None);
        assert_eq!(background, vec!["t1", "t3"]);

        // A query is in front: never reload a table behind it.
        let (active, background) =
            table_tab_refresh_targets(&tabs, "c", "app", "users", Some(0), true);
        assert_eq!(active, None);
        assert_eq!(background, vec!["t1", "t3"]);
    }

    #[test]
    fn quick_export_request_captures_explicit_target_and_format() {
        let request = TableExportRequest::new("c1", "app", "public", "users", ExportFormat::Json);
        assert_eq!(request.connection_id, "c1");
        assert_eq!(request.database, "app");
        assert_eq!(request.schema, "public");
        assert_eq!(request.table, "users");
        assert_eq!(request.format, ExportFormat::Json);
        assert_eq!(request.file_name(), "users.json");
        assert_eq!(
            TableExportRequest::new("c", "d", "s", "a/b", ExportFormat::SqlInsert).file_name(),
            "a_b.sql"
        );
        // Rows are fetched with explicit empty WHERE/ORDER, never the active
        // tab's filter or ordering.
        let connection = connection_with(mysql_config(json!({})));
        let sql = table_data_select_sql(
            &connection,
            "app",
            "public",
            "users",
            &["id".to_string()],
            "",
            "",
            11,
            0,
        );
        assert!(!sql.contains("WHERE"));
        assert!(!sql.contains("ORDER BY"));
        assert!(sql.contains("LIMIT 11"));
    }
}

#[cfg(test)]
mod batch3_query_tests {
    use super::*;

    fn connection(db_type: &str) -> Connection {
        Connection {
            id: "test".into(),
            name: "test".into(),
            db_type: db_type.into(),
            driver_profile: None,
            default_schema: None,
            config: json!({}),
        }
    }

    #[test]
    fn statement_count_distinguishes_single_multi_and_procedural_bodies() {
        let mysql = connection("mysql");
        assert_eq!(sql_statement_count(&mysql, "SELECT 1"), 1);
        assert_eq!(sql_statement_count(&mysql, "USE app; DELETE FROM users;"), 2);
        assert_eq!(
            sql_statement_count(&mysql, "SELECT 1; SELECT 2; SELECT 3"),
            3
        );
        // A procedural body's internal semicolons stay inside one statement.
        assert_eq!(
            sql_statement_count(
                &mysql,
                "CREATE PROCEDURE p() BEGIN SELECT 1; SELECT 2; END;"
            ),
            1
        );
        // Explain refuses only multi-statement input.
        assert!(explain_requires_single_statement(&mysql, "SELECT 1; SELECT 2"));
        assert!(!explain_requires_single_statement(&mysql, "SELECT 1"));
    }

    #[test]
    fn parse_execute_multi_response_preserves_statement_fields() {
        let value = json!([
            {
                "columns": ["id", "name"],
                "column_types": ["INT", "VARCHAR"],
                "rows": [[1, "Ann"]],
                "affected_rows": 0,
                "execution_time_ms": 12,
                "truncated": true,
                "messages": [{"severity": "WARNING", "message": "careful"}]
            },
            {
                "columns": [],
                "rows": [],
                "affected_rows": 3,
                "execution_time_ms": 5,
                "execution_error": false,
                "statement_index": 1
            },
            {
                "columns": [],
                "rows": [],
                "affected_rows": 0,
                "execution_error": true,
                "statement_index": 2,
                "error": {"detail": "constraint violated"}
            }
        ]);
        let statements = parse_execute_multi_response(&value).unwrap();
        assert_eq!(statements.len(), 3);
        assert_eq!(statements[0].columns, vec!["id", "name"]);
        assert_eq!(statements[0].column_types, vec!["INT", "VARCHAR"]);
        assert_eq!(
            statements[0].rows,
            vec![vec![CellValue::text("1"), CellValue::text("Ann")]]
        );
        assert!(statements[0].truncated);
        assert_eq!(statements[0].elapsed_ms, Some(12));
        assert_eq!(statements[0].messages.len(), 1);
        assert!(statements[0].error.is_none());

        assert_eq!(statements[1].affected_rows, Some(3));
        assert_eq!(statements[1].statement_index, Some(1));
        assert!(statements[1].error.is_none());

        assert!(statements[2].execution_error);
        assert_eq!(statements[2].error.as_deref(), Some("constraint violated"));
        assert_eq!(statements[2].statement_index, Some(2));

        assert!(parse_execute_multi_response(&json!({"not": "an array"})).is_err());
    }

    #[test]
    fn batch_history_aggregates_success_error_and_affected_rows() {
        let ok = parse_execute_multi_response(&json!([
            {"columns": ["id"], "rows": [[1]], "affected_rows": 0, "execution_time_ms": 1},
            {"columns": [], "rows": [], "affected_rows": 4, "execution_time_ms": 2}
        ]))
        .unwrap();
        let summary = summarize_batch_history(&ok);
        assert!(summary.success);
        assert!(summary.error.is_none());
        assert_eq!(summary.affected_rows, Some(4));

        let failed = parse_execute_multi_response(&json!([
            {"columns": [], "rows": [], "affected_rows": 4, "execution_time_ms": 2},
            {"execution_error": true, "statement_index": 1, "error": {"detail": "boom"}}
        ]))
        .unwrap();
        let summary = summarize_batch_history(&failed);
        assert!(!summary.success);
        assert_eq!(summary.error.as_deref(), Some("boom"));
        assert_eq!(summary.affected_rows, Some(4));
    }
}

#[cfg(test)]
mod batch3_tabs_tests {
    use super::*;

    #[test]
    fn query_tab_dirty_flags_cover_scratch_and_file_backed_tabs() {
        // Blank untouched scratch tab is clean.
        assert!(!query_tab_dirty_flags(false, "", ""));
        // Editing a scratch tab marks it dirty.
        assert!(query_tab_dirty_flags(false, "SELECT 1", ""));
        // A file-backed tab is clean until its text diverges from saved SQL.
        assert!(!query_tab_dirty_flags(false, "SELECT 1;", "SELECT 1;"));
        assert!(query_tab_dirty_flags(false, "SELECT 2;", "SELECT 1;"));
        // Saving clears the dirty state even for a previously edited tab.
        assert!(!query_tab_dirty_flags(false, "SELECT 2;", "SELECT 2;"));
        // Pending grid edits always count as dirty.
        assert!(query_tab_dirty_flags(true, "SELECT 1;", "SELECT 1;"));
    }

    #[test]
    fn close_resolution_uses_stable_keys_after_reordering() {
        let keys = ["tab-b", "tab-a", "tab-c"];
        assert_eq!(find_index_by_key(keys, "tab-a"), Some(1));
        assert_eq!(find_index_by_key(keys, "tab-c"), Some(2));
        assert_eq!(find_index_by_key(keys, "missing"), None);

        let tab_keys = vec!["tab-b".to_string(), "tab-a".to_string()];
        let query_keys = vec!["query-2".to_string(), "query-1".to_string()];
        // The target key resolves to its current position, not the captured one.
        assert_eq!(
            bulk_close_anchor_target(
                &BulkCloseAnchor::OthersQuery("query-1".into()),
                &tab_keys,
                &query_keys
            ),
            Some(BulkCloseAction::Others(CloseTarget::Query(1)))
        );
        assert_eq!(
            bulk_close_anchor_target(
                &BulkCloseAnchor::RightTable("tab-a".into()),
                &tab_keys,
                &query_keys
            ),
            Some(BulkCloseAction::Right(CloseTarget::Table(1)))
        );
        assert_eq!(
            bulk_close_anchor_target(
                &BulkCloseAnchor::OthersTable("gone".into()),
                &tab_keys,
                &query_keys
            ),
            None
        );
    }

    #[test]
    fn save_dispatch_routes_by_active_surface() {
        assert_eq!(
            save_dispatch_plan(true, true, None, false),
            SaveDispatch::SaveQueryFile
        );
        assert_eq!(
            save_dispatch_plan(true, false, Some(TabKind::Table), false),
            SaveDispatch::SaveQueryFileAs
        );
        assert_eq!(
            save_dispatch_plan(false, false, Some(TabKind::Table), true),
            SaveDispatch::SaveTableEdits
        );
        assert_eq!(
            save_dispatch_plan(false, false, Some(TabKind::Table), false),
            SaveDispatch::NoticeNoPendingEdits
        );
        assert_eq!(
            save_dispatch_plan(false, false, Some(TabKind::TableDesigner), false),
            SaveDispatch::SaveTableDesigner
        );
        assert_eq!(
            save_dispatch_plan(false, false, Some(TabKind::Database), false),
            SaveDispatch::NoticeNothingToSave
        );
        assert_eq!(
            save_dispatch_plan(false, false, None, false),
            SaveDispatch::NoticeNothingToSave
        );
    }

    #[test]
    fn unified_tab_cycle_wraps_across_tables_and_queries() {
        // Empty workspace.
        assert_eq!(cycle_unified_tab(0, 0, None, true), None);
        assert_eq!(cycle_unified_tab(0, 0, None, false), None);

        // Single tab stays put in both directions.
        assert_eq!(
            cycle_unified_tab(1, 0, Some(UnifiedTab::Table(0)), true),
            Some(UnifiedTab::Table(0))
        );
        assert_eq!(
            cycle_unified_tab(1, 0, Some(UnifiedTab::Table(0)), false),
            Some(UnifiedTab::Table(0))
        );
        assert_eq!(
            cycle_unified_tab(0, 1, Some(UnifiedTab::Query(0)), true),
            Some(UnifiedTab::Query(0))
        );

        // Mixed order [Table(0), Table(1), Query(0), Query(1)].
        assert_eq!(
            cycle_unified_tab(2, 2, Some(UnifiedTab::Table(1)), true),
            Some(UnifiedTab::Query(0))
        );
        assert_eq!(
            cycle_unified_tab(2, 2, Some(UnifiedTab::Query(1)), true),
            Some(UnifiedTab::Table(0))
        );
        assert_eq!(
            cycle_unified_tab(2, 2, Some(UnifiedTab::Table(0)), false),
            Some(UnifiedTab::Query(1))
        );
        assert_eq!(
            cycle_unified_tab(2, 2, Some(UnifiedTab::Query(0)), false),
            Some(UnifiedTab::Table(1))
        );
        // No active tab starts at the first (forward) or last (backward).
        assert_eq!(
            cycle_unified_tab(2, 2, None, true),
            Some(UnifiedTab::Table(0))
        );
        assert_eq!(
            cycle_unified_tab(2, 2, None, false),
            Some(UnifiedTab::Query(1))
        );
    }
}


#[cfg(test)]
mod cell_value_tests {
    use super::*;

    fn mysql() -> Connection {
        Connection {
            id: "test".into(),
            name: "test".into(),
            db_type: "mysql".into(),
            driver_profile: None,
            default_schema: None,
            config: json!({}),
        }
    }

    fn distinct_data() -> TableData {
        TableData {
            columns: vec!["id".into(), "note".into()],
            column_types: vec!["int".into(), "varchar".into()],
            rows: vec![
                vec![CellValue::text("1"), CellValue::Null],
                vec![CellValue::text("2"), CellValue::text("NULL")],
                vec![CellValue::text("3"), CellValue::text("")],
            ],
            has_more: false,
            total_rows: None,
            affected_rows: None,
            truncated: false,
            messages: Vec::new(),
        }
    }

    #[test]
    fn parse_table_data_response_distinguishes_null_literal_null_and_empty() {
        let parsed = parse_table_data_response(&json!({
            "columns": ["id", "note"],
            "column_types": ["int", "varchar"],
            "rows": [[1, null], [2, "NULL"], [3, ""], [4, 4]]
        }))
        .expect("parse table data");
        assert_eq!(
            parsed.rows,
            vec![
                vec![CellValue::text("1"), CellValue::Null],
                vec![CellValue::text("2"), CellValue::text("NULL")],
                vec![CellValue::text("3"), CellValue::text("")],
                vec![CellValue::text("4"), CellValue::text("4")],
            ]
        );
        assert!(parsed.rows[0][1].is_null());
        assert!(!parsed.rows[1][1].is_null());
        assert_eq!(parsed.rows[1][1].as_text(), Some("NULL"));
        assert_eq!(parsed.rows[2][1].as_text(), Some(""));
        assert_eq!(parsed.rows[0][1].text_or_empty(), "");
        // Only SQL NULL takes the display placeholder; literal "NULL" and ""
        // are unchanged even when the placeholder is custom.
        assert_eq!(parsed.rows[0][1].display_text("<null>"), "<null>");
        assert_eq!(parsed.rows[1][1].display_text("<null>"), "NULL");
        assert_eq!(parsed.rows[2][1].display_text("<null>"), "");
        assert_eq!(parsed.rows[0][1].display_text(""), "NULL");
    }

    #[test]
    fn parse_execute_multi_response_keeps_three_cell_states() {
        let statements = parse_execute_multi_response(&json!([{
            "columns": ["a", "b", "c"],
            "column_types": ["varchar", "varchar", "varchar"],
            "rows": [[null, "NULL", ""]]
        }]))
        .expect("parse multi");
        assert_eq!(
            statements[0].rows,
            vec![vec![
                CellValue::Null,
                CellValue::text("NULL"),
                CellValue::text(""),
            ]]
        );
    }

    #[test]
    fn sql_literals_and_row_predicates_keep_three_states_distinct() {
        let connection = mysql();
        assert_eq!(sql_literal(&CellValue::Null, "varchar"), "NULL");
        assert_eq!(sql_literal(&CellValue::text("NULL"), "varchar"), "'NULL'");
        assert_eq!(sql_literal(&CellValue::text(""), "varchar"), "''");
        assert_eq!(sql_literal(&CellValue::text("42"), "int"), "42");
        assert_eq!(sql_literal(&CellValue::text("NULL"), "int"), "'NULL'");
        assert_eq!(edit_sql_literal(&CellValue::Null, "varchar", "mysql"), "NULL");
        assert_eq!(
            edit_sql_literal(&CellValue::text("NULL"), "varchar", "mysql"),
            "'NULL'"
        );
        assert_eq!(
            edit_sql_literal(&CellValue::text(""), "varchar", "postgres"),
            "''"
        );

        let assignments = vec![
            ("note".to_string(), "varchar".to_string(), CellValue::Null),
            (
                "flag".to_string(),
                "varchar".to_string(),
                CellValue::text("NULL"),
            ),
            ("empty".to_string(), "varchar".to_string(), CellValue::text("")),
        ];
        let null_key = vec![("id".to_string(), "int".to_string(), CellValue::Null)];
        let sql = update_row_sql(&connection, "people", &assignments, &null_key).unwrap();
        assert_eq!(
            sql,
            "UPDATE `people` SET `note` = NULL, `flag` = 'NULL', `empty` = '' WHERE `id` IS NULL"
        );

        // Single primary key: literal "NULL" and "" compare as quoted values.
        let literal_key = vec![(
            "id".to_string(),
            "int".to_string(),
            CellValue::text("NULL"),
        )];
        let sql = update_row_sql(&connection, "people", &assignments, &literal_key).unwrap();
        assert!(sql.ends_with("WHERE `id` = 'NULL'"));
        let empty_key = vec![("id".to_string(), "int".to_string(), CellValue::text(""))];
        let sql = update_row_sql(&connection, "people", &assignments, &empty_key).unwrap();
        assert!(sql.ends_with("WHERE `id` = ''"));

        // Composite primary key mixes IS NULL with quoted literals.
        let composite = vec![
            ("a".to_string(), "int".to_string(), CellValue::Null),
            (
                "b".to_string(),
                "varchar".to_string(),
                CellValue::text("NULL"),
            ),
            ("c".to_string(), "varchar".to_string(), CellValue::text("")),
        ];
        let sql = update_row_sql(&connection, "people", &assignments, &composite).unwrap();
        assert!(sql.ends_with("WHERE `a` IS NULL AND `b` = 'NULL' AND `c` = ''"));
        assert_eq!(
            delete_row_sql(&connection, "people", &composite).unwrap(),
            "DELETE FROM `people` WHERE `a` IS NULL AND `b` = 'NULL' AND `c` = ''"
        );
        assert_eq!(
            delete_row_sql(&connection, "people", &null_key).unwrap(),
            "DELETE FROM `people` WHERE `id` IS NULL"
        );
        assert_eq!(
            delete_row_sql(&connection, "people", &literal_key).unwrap(),
            "DELETE FROM `people` WHERE `id` = 'NULL'"
        );
        assert_eq!(
            delete_row_sql(&connection, "people", &empty_key).unwrap(),
            "DELETE FROM `people` WHERE `id` = ''"
        );
    }

    #[test]
    fn quick_filter_predicate_keeps_three_states_distinct() {
        let connection = mysql();
        assert_eq!(
            filter_by_cell_clause(&connection, "note", "varchar", &CellValue::Null),
            "`note` IS NULL"
        );
        assert_eq!(
            filter_by_cell_clause(&connection, "note", "varchar", &CellValue::text("NULL")),
            "`note` = 'NULL'"
        );
        assert_eq!(
            filter_by_cell_clause(&connection, "note", "varchar", &CellValue::text("")),
            "`note` = ''"
        );
        assert_eq!(
            filter_by_cell_clause(&connection, "id", "int", &CellValue::text("42")),
            "`id` = 42"
        );
        let mut postgres = connection;
        postgres.db_type = "postgres".into();
        assert_eq!(
            filter_by_cell_clause(&postgres, "note", "text", &CellValue::text("NULL")),
            "\"note\" = 'NULL'"
        );
    }

    #[test]
    fn json_and_sql_exports_keep_three_states_distinct() {
        let data = distinct_data();
        let json_text = export_json(&data).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json_text).unwrap();
        assert_eq!(value[0]["note"], serde_json::Value::Null);
        assert_eq!(value[1]["note"], "NULL");
        assert_eq!(value[2]["note"], "");

        let sql = export_sql_insert(&data, "notes", &mysql());
        assert!(sql.contains("(1, NULL);"));
        assert!(sql.contains("(2, 'NULL');"));
        assert!(sql.contains("(3, '');"));
    }

    #[test]
    fn csv_export_uses_null_text_only_for_sql_null() {
        let data = distinct_data();
        // Default empty csv_null_text cannot distinguish SQL NULL from "".
        let empty_marker = export_csv_with_options(
            &data,
            &CsvExportOptions {
                delimiter: ",",
                include_bom: false,
                include_headers: false,
                null_text: "",
            },
        );
        assert_eq!(empty_marker, "1,\n2,NULL\n3,\n");
        let marker = export_csv_with_options(
            &data,
            &CsvExportOptions {
                delimiter: ",",
                include_bom: false,
                include_headers: false,
                null_text: "\\N",
            },
        );
        assert_eq!(marker, "1,\\N\n2,NULL\n3,\n");
        let legacy = export_csv(&data);
        assert!(legacy.contains("1,NULL\n"));
        assert!(legacy.contains("2,NULL\n"));
        assert!(legacy.contains("3,\n"));
    }

    #[test]
    fn text_format_exports_handle_null_explicitly() {
        let data = distinct_data();
        let markdown = export_markdown(&data);
        let lines: Vec<&str> = markdown.lines().collect();
        assert_eq!(lines[2], "| 1 | NULL |");
        assert_eq!(lines[3], "| 2 | NULL |");
        assert_eq!(lines[4], "| 3 |  |");

        let html = export_html(&data);
        assert!(html.contains("<tr><td>1</td><td>NULL</td></tr>"));
        assert!(html.contains("<tr><td>2</td><td>NULL</td></tr>"));
        assert!(html.contains("<tr><td>3</td><td></td></tr>"));

        let txt = export_txt(&data);
        assert_eq!(txt, "id\tnote\n1\tNULL\n2\tNULL\n3\t\n");

        let path = std::env::temp_dir().join(format!(
            "omdb-cell-value-{}.xlsx",
            uuid::Uuid::new_v4()
        ));
        write_export(&path, ExportFormat::Xlsx, &data, "notes", &mysql()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..2], b"PK");
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn column_meta_nullability_distinguishes_unknown_from_not_null() {
        // Missing is_nullable is unknown metadata (None), not a false NOT NULL.
        let unknown: ColumnMeta = serde_json::from_value(json!({
            "name": "note",
            "data_type": "varchar"
        }))
        .unwrap();
        assert_eq!(unknown.is_nullable, None);
        let not_null: ColumnMeta = serde_json::from_value(json!({
            "name": "note",
            "data_type": "varchar",
            "is_nullable": false
        }))
        .unwrap();
        assert_eq!(not_null.is_nullable, Some(false));
        let nullable: ColumnMeta = serde_json::from_value(json!({
            "name": "note",
            "data_type": "varchar",
            "is_nullable": true
        }))
        .unwrap();
        assert_eq!(nullable.is_nullable, Some(true));
    }

    #[test]
    fn pending_edit_keeps_original_for_revert_and_value_for_save() {
        let edit = PendingEdit {
            tab_key: "t".into(),
            page: 0,
            column: "note".into(),
            column_type: "varchar".into(),
            original: CellValue::Null,
            value: CellValue::text("NULL"),
            keys: vec![(
                "id".to_string(),
                "int".to_string(),
                CellValue::text("1"),
            )],
        };
        // Revert restores the original SQL NULL; save writes the literal text.
        assert_eq!(edit.original, CellValue::Null);
        let sql = update_row_sql(
            &mysql(),
            "notes",
            &[(
                edit.column.clone(),
                edit.column_type.clone(),
                edit.value.clone(),
            )],
            &edit.keys,
        )
        .unwrap();
        assert_eq!(
            sql,
            "UPDATE `notes` SET `note` = 'NULL' WHERE `id` = 1"
        );

        let mut empty = edit.clone();
        empty.value = CellValue::text("");
        let sql = update_row_sql(
            &mysql(),
            "notes",
            &[(
                empty.column.clone(),
                empty.column_type.clone(),
                empty.value.clone(),
            )],
            &empty.keys,
        )
        .unwrap();
        assert_eq!(sql, "UPDATE `notes` SET `note` = '' WHERE `id` = 1");

        let mut nulled = edit;
        nulled.value = CellValue::Null;
        let sql = update_row_sql(
            &mysql(),
            "notes",
            &[(
                nulled.column.clone(),
                nulled.column_type.clone(),
                nulled.value.clone(),
            )],
            &nulled.keys,
        )
        .unwrap();
        assert_eq!(sql, "UPDATE `notes` SET `note` = NULL WHERE `id` = 1");
    }
}
