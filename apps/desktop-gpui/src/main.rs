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
        FormatSql,
        ExplainQuery,
        OpenSchemaSync,
        OpenDataSync,
        OpenErDiagram,
        OpenDriversSettings,
        OpenMcpSettings,
        OpenMcpHistory,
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
    if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0 {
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
    #[serde(default, deserialize_with = "bool_or_default")]
    is_nullable: bool,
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

struct TableData {
    columns: Vec<String>,
    column_types: Vec<String>,
    rows: Vec<Vec<String>>,
    has_more: bool,
    total_rows: Option<u64>,
}

const OBJECT_LIST_LIMIT: usize = 5000;

/// MySQL-family servers expose table statistics through information_schema.
fn has_mysql_table_stats(db_type: &str) -> bool {
    matches!(
        db_type.to_ascii_lowercase().as_str(),
        "mysql" | "mariadb" | "goldendb"
    )
}

fn object_cell(row: &[String], index: usize) -> String {
    row.get(index)
        .filter(|value| value.as_str() != "NULL")
        .cloned()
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

fn sql_string_literal(value: &str) -> String {
    if value == "NULL" {
        return "NULL".to_string();
    }
    format!("'{}'", value.replace('\'', "''"))
}

/// Whole-database SQL dump used by the database context menu: table DDL, and
/// optionally INSERT statements capped at [`DUMP_ROW_LIMIT`] rows per table.
fn dump_database_sql(
    connection: &Connection,
    database: &str,
    schema: &str,
    with_data: bool,
) -> Result<String, String> {
    let tables = fetch_tables(&connection.id, database, schema)?;
    let mut sql = format!("-- omdb dump of {database}\n\n");
    for table in &tables {
        let ddl = fetch_ddl(&connection.id, database, schema, table)?;
        sql.push_str(&format!(
            "DROP TABLE IF EXISTS {};\n",
            connection.quote(table)
        ));
        sql.push_str(ddl.trim().trim_end_matches(';'));
        sql.push_str(";\n\n");
        if !with_data {
            continue;
        }
        let query = format!("SELECT * FROM {}", connection.quote(table));
        let data = run_sql(connection, database, schema, &query, DUMP_ROW_LIMIT, None)?;
        if data.rows.is_empty() {
            continue;
        }
        let columns = data
            .columns
            .iter()
            .map(|column| connection.quote(column))
            .collect::<Vec<_>>()
            .join(", ");
        for row in &data.rows {
            let values = row
                .iter()
                .map(|value| sql_string_literal(value))
                .collect::<Vec<_>>()
                .join(", ");
            sql.push_str(&format!(
                "INSERT INTO {} ({columns}) VALUES ({values});\n",
                connection.quote(table)
            ));
        }
        sql.push('\n');
    }
    Ok(sql)
}

fn dump_table_sql(
    connection: &Connection,
    database: &str,
    schema: &str,
    table: &str,
    with_data: bool,
) -> Result<String, String> {
    let mut sql = format!("-- omdb dump of {database}.{table}\n\n");
    let ddl = fetch_ddl(&connection.id, database, schema, table)?;
    sql.push_str(&format!(
        "DROP TABLE IF EXISTS {};\n",
        connection.quote(table)
    ));
    sql.push_str(ddl.trim().trim_end_matches(';'));
    sql.push_str(";\n\n");
    if with_data {
        let query = format!("SELECT * FROM {}", connection.quote(table));
        let data = run_sql(connection, database, schema, &query, DUMP_ROW_LIMIT, None)?;
        if !data.rows.is_empty() {
            let columns = data
                .columns
                .iter()
                .map(|column| connection.quote(column))
                .collect::<Vec<_>>()
                .join(", ");
            for row in &data.rows {
                let values = row
                    .iter()
                    .map(|value| sql_string_literal(value))
                    .collect::<Vec<_>>()
                    .join(", ");
                sql.push_str(&format!(
                    "INSERT INTO {} ({columns}) VALUES ({values});\n",
                    connection.quote(table)
                ));
            }
        }
    }
    Ok(sql)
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

fn parse_count_cell(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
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
        .and_then(|cell| parse_count_cell(cell))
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
    Truncate,
    DeleteWithoutWhere,
    UpdateWithoutWhere,
}

impl DangerousSqlKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Drop => tr("检测到 DROP 语句，可能永久删除对象或数据"),
            Self::Truncate => tr("检测到 TRUNCATE 语句，将清空整张表"),
            Self::DeleteWithoutWhere => tr("检测到无 WHERE 条件的 DELETE 语句，将删除全部行"),
            Self::UpdateWithoutWhere => tr("检测到无 WHERE 条件的 UPDATE 语句，将更新全部行"),
        }
    }
}

pub(crate) fn detect_dangerous_sql(sql: &str) -> Option<DangerousSqlKind> {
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

    for statement in sanitized.split(';') {
        let tokens: Vec<String> = statement
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|part| !part.is_empty())
            .map(|part| part.to_ascii_uppercase())
            .collect();
        let Some(first) = tokens.first().map(String::as_str) else {
            continue;
        };
        match first {
            "DROP" => return Some(DangerousSqlKind::Drop),
            "TRUNCATE" => return Some(DangerousSqlKind::Truncate),
            "DELETE" if !tokens.iter().any(|token| token == "WHERE") => {
                return Some(DangerousSqlKind::DeleteWithoutWhere);
            }
            "UPDATE" if !tokens.iter().any(|token| token == "WHERE") => {
                return Some(DangerousSqlKind::UpdateWithoutWhere);
            }
            _ => {}
        }
    }
    None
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
                        .map(|cells| cells.iter().map(cell_text).collect())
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
    })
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

fn cell_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "NULL".to_string(),
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Format a single database cell as a JSON value for the cell context menu.
fn json_cell_text(value: &str, data_type: &str) -> String {
    if value == "NULL" {
        return "null".to_string();
    }
    let ty = data_type.to_ascii_lowercase();
    if ty.contains("json") {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(value) {
            return serde_json::to_string(&parsed).unwrap_or_else(|_| value.to_string());
        }
    }
    if is_numeric_type(data_type) {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(value) {
            if parsed.is_number() {
                return parsed.to_string();
            }
        }
    }
    if matches!(ty.as_str(), "boolean" | "bool")
        && matches!(value.to_ascii_lowercase().as_str(), "true" | "false")
    {
        return value.to_ascii_lowercase();
    }
    serde_json::to_string(value).unwrap_or_default()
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
                    let text = if value == "NULL" {
                        options.null_text
                    } else {
                        value.as_str()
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
                    json!(row.get(index).cloned().unwrap_or_default()),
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
            out.push_str(&escape(value));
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
            out.push_str(&html_escape(value));
            out.push_str("</td>");
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>\n");
    out
}

fn sql_literal(value: &str, data_type: &str) -> String {
    if value == "NULL" {
        return "NULL".to_string();
    }
    if is_numeric_type(data_type) && value.parse::<f64>().is_ok() {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "''"))
    }
}

fn edit_sql_literal(value: &str, data_type: &str, db_type: &str) -> String {
    if value == "NULL" {
        return "NULL".to_string();
    }
    if is_numeric_type(data_type) && value.parse::<f64>().is_ok() {
        return value.to_string();
    }
    let mysql = matches!(
        db_type,
        "mysql" | "mariadb" | "tidb" | "oceanbase" | "goldendb" | "databend"
    );
    let escaped = if mysql {
        value.replace('\\', "\\\\").replace('\'', "''")
    } else {
        value.replace('\'', "''")
    };
    format!("'{escaped}'")
}

fn update_row_sql(
    connection: &Connection,
    table: &str,
    assignments: &[(String, String, String)],
    keys: &[(String, String, String)],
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
            if original == "NULL" {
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
    keys: &[(String, String, String)],
) -> Result<String, String> {
    if keys.is_empty() {
        return Err(tr("这张表没有主键，无法删除").to_string());
    }
    let predicates = keys
        .iter()
        .map(|(name, data_type, original)| {
            if original == "NULL" {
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

fn insert_row_sql(
    connection: &Connection,
    table: &str,
    columns: &[String],
    meta: &[ColumnMeta],
    values: &[String],
) -> Result<String, String> {
    let mut names = Vec::new();
    let mut literals = Vec::new();
    for (index, value) in values.iter().enumerate() {
        if value.is_empty() {
            continue;
        }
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
                .map(|value| clean(value))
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
                .write_string((row_index + 1) as u32, column_index as u16, value)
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
    original: String,
    value: String,
    /// Primary-key columns and the values that identify this row.
    keys: Vec<(String, String, String)>,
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

fn parse_datetime(value: &str) -> Option<NaiveDateTime> {
    let value = value.trim();
    if value.is_empty() || value == "NULL" {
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

fn parse_time(value: &str) -> Option<NaiveTime> {
    let value = value.trim();
    if value.is_empty() || value == "NULL" {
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
    /// The result this tab last showed. The shared grid/columns/rows fields are
    /// a single surface that every tab borrows while active, so switching away
    /// saves the snapshot here and switching back restores it.
    result: Option<QueryResultState>,
}

#[derive(Clone)]
struct QueryResultState {
    grid: Option<Entity<TableState<GridDelegate>>>,
    columns: Vec<String>,
    column_meta: Vec<ColumnMeta>,
    rows: Vec<Vec<String>>,
    error: Option<String>,
    query_ms: Option<u128>,
    query_info: Option<QueryInfo>,
    query_edit: Option<QueryEditTarget>,
    result_tab: ResultTab,
}

/// One table tab's loaded surface. Keeping the grid entity preserves rows,
/// sorting, column widths and selections; the surrounding fields preserve the
/// page, filters and pending edits the toolbar and status bar read.
#[derive(Clone)]
struct TableResultState {
    grid: Option<Entity<TableState<GridDelegate>>>,
    columns: Vec<String>,
    column_meta: Vec<ColumnMeta>,
    rows: Vec<Vec<String>>,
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
    pending_deletes: HashMap<usize, Vec<(String, String, String)>>,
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
}

#[derive(Clone, Copy)]
enum CloseTarget {
    Table(usize),
    Query(usize),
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
    FlushRedisDb(String, u32),
}

struct ConfirmDialog {
    title: String,
    message: String,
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

#[derive(Clone, Copy, PartialEq, Eq)]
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
    open_connections: HashSet<String>,
    databases: HashMap<String, Vec<String>>,
    open_databases: HashSet<String>,
    tables: HashMap<String, Vec<String>>,
    database_objects: HashMap<String, DatabaseObjects>,
    selected: Option<TreeSelection>,
    tabs: Vec<Tab>,
    active: Option<usize>,
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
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
    /// Last size seen by the resize observer and when it was persisted, so
    /// live resizing writes settings at most twice a second.
    last_window_size: (f32, f32),
    last_window_save: std::time::Instant,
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
    pending_deletes: HashMap<usize, Vec<(String, String, String)>>,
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
    quitting: bool,
}

impl gpui::Global for MainWindowState {}

fn main_window_state(cx: &mut App) -> &mut MainWindowState {
    if !cx.has_global::<MainWindowState>() {
        cx.set_global(MainWindowState::default());
    }
    cx.global_mut::<MainWindowState>()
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
            settings.window_width.clamp(980., 4096.),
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
                cx.on_window_closed(move |cx, closed| {
                    if closed == main_handle.window_id() {
                        let state = main_window_state(cx);
                        if state.handle == Some(main_handle) {
                            state.handle = None;
                        }
                    }
                })
                .detach();
                window.on_window_should_close(cx, move |window, cx| {
                    if !window.is_fullscreen() {
                        let bounds = window.bounds();
                        save_window_size(
                            f32::from(bounds.size.width),
                            f32::from(bounds.size.height),
                        );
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
                vec!["1".into(), "Ann, \"A\"".into(), "NULL".into()],
                vec!["2".into(), "Bob".into(), "line\nnext".into()],
            ],
            has_more: false,
            total_rows: None,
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
        let keys = vec![("id".to_string(), "int".to_string(), "1".to_string())];
        let assignments = vec![("name".to_string(), "varchar".to_string(), "O'Brien".to_string())];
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
                is_nullable: false,
                column_default: None,
                extra: None,
            },
            ColumnMeta {
                name: "name".to_string(),
                data_type: "varchar".to_string(),
                comment: String::new(),
                is_primary_key: false,
                is_nullable: true,
                column_default: None,
                extra: None,
            },
            ColumnMeta {
                name: "note".to_string(),
                data_type: "varchar".to_string(),
                comment: String::new(),
                is_primary_key: false,
                is_nullable: true,
                column_default: None,
                extra: None,
            },
        ];
        let columns = vec!["id".to_string(), "name".to_string(), "note".to_string()];
        let values = vec![String::new(), "A".to_string(), "NULL".to_string()];
        let sql = insert_row_sql(&connection(), "people", &columns, &meta, &values).unwrap();
        assert_eq!(
            sql,
            "INSERT INTO `people` (`name`, `note`) VALUES ('A', NULL)"
        );
        let values = vec![String::new(), String::new(), String::new()];
        let sql = insert_row_sql(&connection(), "people", &columns, &meta, &values).unwrap();
        assert_eq!(sql, "INSERT INTO `people` () VALUES ()");
        let keys = vec![("id".to_string(), "int".to_string(), "1".to_string())];
        assert_eq!(
            delete_row_sql(&connection(), "people", &keys).unwrap(),
            "DELETE FROM `people` WHERE `id` = 1"
        );
    }

    #[test]
    fn cell_copy_formats_respect_null_and_json_types() {
        assert_eq!(json_cell_text("NULL", "varchar"), "null");
        assert_eq!(json_cell_text("42", "int"), "42");
        assert_eq!(json_cell_text("{\"a\":1}", "json"), "{\"a\":1}");
        assert_eq!(json_cell_text("hello", "varchar"), "\"hello\"");
        assert_eq!(sql_literal("NULL", "int"), "NULL");
        assert_eq!(sql_literal("42", "int"), "42");
        assert_eq!(sql_literal("O'Reilly", "varchar"), "'O''Reilly'");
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
        let value = parse_datetime("2025-11-05 22:38:02").unwrap();
        assert_eq!(value.to_string(), "2025-11-05 22:38:02");
        assert_eq!(parse_datetime("2025-11-05").unwrap().to_string(), "2025-11-05 00:00:00");
        assert_eq!(parse_time("09:30:15").unwrap().to_string(), "09:30:15");
        assert!(parse_time("NULL").is_none());
    }

    #[test]
    fn update_row_groups_columns_into_one_statement() {
        let keys = vec![("id".to_string(), "int".to_string(), "3".to_string())];
        let assignments = vec![
            ("name".to_string(), "varchar".to_string(), "A".to_string()),
            ("note".to_string(), "varchar".to_string(), "NULL".to_string()),
        ];
        let sql = update_row_sql(&connection(), "people", &assignments, &keys).unwrap();
        assert_eq!(
            sql,
            "UPDATE `people` SET `name` = 'A', `note` = NULL WHERE `id` = 3"
        );
    }

    #[test]
    fn update_matches_a_null_key_and_rejects_keyless_tables() {
        let keys = vec![("id".to_string(), "int".to_string(), "NULL".to_string())];
        let assignments = vec![("name".to_string(), "varchar".to_string(), "x".to_string())];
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
        assert_eq!(parse_count_cell("0"), Some(0));
        assert_eq!(parse_count_cell(" 42 "), Some(42));
        assert_eq!(parse_count_cell("42.0"), Some(42));
        assert_eq!(parse_count_cell("100.00"), Some(100));
        assert_eq!(parse_count_cell("NULL"), None);
        assert_eq!(parse_count_cell("42.5"), None);
        assert_eq!(parse_count_cell(""), None);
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
                rows: vec![vec!["1".into()]],
                meta: vec![ColumnMeta {
                    name: "id".into(),
                    data_type: "int".into(),
                    is_nullable: false,
                    is_primary_key: true,
                    comment: String::new(),
                    column_default: None,
                    extra: None,
                }],
                show_comments: false,
                show_types: false,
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
                this.rows = vec![vec!["1".into()]];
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
                    rows: vec![vec!["1".into()]],
                    meta: vec![ColumnMeta {
                        name: "id".into(),
                        data_type: "int".into(),
                        is_nullable: false,
                        is_primary_key: true,
                        comment: String::new(),
                        column_default: None,
                        extra: None,
                    }],
                    show_comments: false,
                    show_types: false,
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
                rows: vec![vec!["1".into()]],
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
                this.rows = vec![vec!["1".into()]];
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
}
