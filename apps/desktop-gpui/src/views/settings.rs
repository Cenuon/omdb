//! The settings window.
//!
//! The shell is gpui-component's `setting::Settings`: its own 226px sidebar,
//! search, page list and searchable groups. The rows are custom `SettingItem`s
//! because the values (language, theme swatches, the theme folder) are app
//! state, not settings-file fields.

use super::settings_drivers::DriverStoreState;
use super::settings_mcp::McpSettingsState;
use crate::*;
use gpui_kit::WeakEntity;
use gpui_kit::component::label::Label;
use gpui_kit::component::setting::{SelectIndex, SettingGroup, SettingItem, SettingPage, Settings};
use gpui_kit::component::Disableable as _;

/// Page positions in `pages()`, named so a caller can land on the page it
/// means without knowing the sidebar order.
pub(crate) const PAGE_GENERAL: usize = 0;
pub(crate) const PAGE_APPEARANCE: usize = 1;
#[allow(dead_code)]
pub(crate) const PAGE_DATA_EDITOR: usize = 2;
pub(crate) const PAGE_MCP: usize = 3;
#[allow(dead_code)]
pub(crate) const PAGE_CONNECTIONS: usize = 4;
pub(crate) const PAGE_DRIVERS: usize = 5;
pub(crate) const PAGE_ABOUT: usize = 6;

/// The one settings window's view. `open_window` wraps the view in
/// `base::Root`, so the window handle alone cannot reach the page state; the
/// weak view is kept here instead. It lives in an app global rather than on
/// `Omdb` because the gear menu's action listeners already hold `Omdb`
/// mutably — reading the entity again to find the view would double-lease
/// it and panic inside the key event handler.
#[derive(Default)]
pub(crate) struct SettingsWindowState {
    view: Option<WeakEntity<SettingsView>>,
}

impl gpui_kit::Global for SettingsWindowState {}

const WINDOW_HEIGHT: f32 = 660.;
const WINDOW_MIN_WIDTH: f32 = 760.;
const WINDOW_MIN_HEIGHT: f32 = 520.;
const SIDEBAR_WIDTH: f32 = 200.;
/// Unified control size across all Settings pages so inputs, buttons,
/// dropdowns (`compact_select`), and switches (`accent_switch`) share the
/// same `Size::Small` (`h_6`) height and `text_sm` baseline.
pub(super) const SETTING_CONTROL_SIZE: gpui_kit::component::Size =
    gpui_kit::component::Size::Small;
/// Shared width for standard single-value selects and text inputs in Settings rows.
pub(super) const SETTING_CONTROL_WIDTH: gpui_kit::Rems = gpui_kit::rems(9.);
/// Compact width for short numeric inputs (font size, timeout seconds).
const SETTING_COMPACT_INPUT_WIDTH: gpui_kit::Rems = gpui_kit::rems(6.);
/// Wide width for longer single-line inputs (font families, custom proxy URL).
const SETTING_WIDE_INPUT_WIDTH: gpui_kit::Rems = gpui_kit::rems(13.75);
/// The interface-zoom percentages offered in 通用, the same set the upstream
/// desktop app lists.
const UI_ZOOM_LEVELS: &[i32] = &[75, 90, 95, 100, 105, 110, 115, 120, 125, 150, 175];

pub(crate) struct SettingsView {
    pub(super) main: WeakEntity<Omdb>,
    main_window: gpui_kit::WindowId,
    pub(super) mcp: McpSettingsState,
    pub(super) drivers: DriverStoreState,
    /// The page to land on and the keyed-state generation that carries it.
    /// `Settings` keeps its selection in window-keyed state, so moving an
    /// already-open window to another page means starting that state afresh
    /// under a new key.
    page_ix: usize,
    page_generation: u64,
    ui_family: Entity<InputState>,
    ui_size: Entity<InputState>,
    data_family: Entity<InputState>,
    data_size: Entity<InputState>,
    query_family: Entity<InputState>,
    query_size: Entity<InputState>,
    global_connect_timeout: Entity<InputState>,
    global_query_timeout: Entity<InputState>,
    ssh_connect_timeout: Entity<InputState>,
    connection_keepalive_secs: Entity<InputState>,
    custom_proxy_url: Entity<InputState>,
    null_display_text: Entity<InputState>,
    export_max_rows: Entity<InputState>,
    csv_null_text: Entity<InputState>,
    update_checking: bool,
    update_status: Option<String>,
    update_download_url: Option<String>,
}

impl SettingsView {
    fn new(
        main: WeakEntity<Omdb>,
        main_window: gpui_kit::WindowId,
        page_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let fonts = crate::fonts::active(cx);
        let mut text = |value: String, placeholder: &'static str| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let ui_family = text(fonts.ui_family.to_string(), "IBM Plex Sans");
        let ui_size = text(fonts.ui_size.to_string(), "14");
        let data_family = text(fonts.data_family.to_string(), "Lilex");
        let data_size = text(fonts.data_size.to_string(), "14");
        let query_family = text(fonts.query_family.to_string(), "Lilex");
        let query_size = text(fonts.query_size.to_string(), "14");
        let saved = crate::load_settings();
        let global_connect_timeout = text(saved.global_connect_timeout_secs.to_string(), "10");
        let global_query_timeout = text(saved.global_query_timeout_secs.to_string(), "30");
        let ssh_connect_timeout = text(saved.ssh_connect_timeout_secs.to_string(), "15");
        let connection_keepalive_secs = text(saved.connection_keepalive_secs.to_string(), "60");
        let custom_proxy_url = text(saved.custom_proxy_url.clone(), "http://127.0.0.1:7890");
        let null_display_text = text(saved.null_display_text.clone(), "NULL");
        let export_max_rows = text(saved.export_max_rows.to_string(), "1000000");
        let csv_null_text = text(saved.csv_null_text.clone(), "");

        for input in [
            ui_family.clone(),
            ui_size.clone(),
            data_family.clone(),
            data_size.clone(),
            query_family.clone(),
            query_size.clone(),
            global_connect_timeout.clone(),
            global_query_timeout.clone(),
            ssh_connect_timeout.clone(),
            connection_keepalive_secs.clone(),
            custom_proxy_url.clone(),
            null_display_text.clone(),
            export_max_rows.clone(),
            csv_null_text.clone(),
        ] {
            cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
                if matches!(
                    event,
                    InputEvent::Blur | InputEvent::PressEnter { .. }
                ) {
                    this.apply_fonts(cx);
                    this.apply_input_preferences(cx);
                }
            })
            .detach();
        }

        let view = Self {
            main,
            main_window,
            mcp: McpSettingsState::new(window, cx),
            drivers: DriverStoreState::new(window, cx),
            page_ix,
            page_generation: 0,
            ui_family,
            ui_size,
            data_family,
            data_size,
            query_family,
            query_size,
            global_connect_timeout,
            global_query_timeout,
            ssh_connect_timeout,
            connection_keepalive_secs,
            custom_proxy_url,
            null_display_text,
            export_max_rows,
            csv_null_text,
            update_checking: false,
            update_status: None,
            update_download_url: None,
        };
        view
    }

    fn apply_fonts(&mut self, cx: &mut Context<Self>) {
        let fonts = crate::fonts::active(cx);
        let family = |input: &Entity<InputState>, fallback: SharedString| {
            let value = input.read(cx).value().trim().to_string();
            if value.is_empty() {
                fallback
            } else {
                value.into()
            }
        };
        let size = |input: &Entity<InputState>, fallback: f32, max: f32| {
            input
                .read(cx)
                .value()
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|size| (crate::fonts::MIN_SIZE..=max).contains(size))
                .unwrap_or(fallback)
        };
        let next = crate::fonts::Fonts {
            ui_family: family(&self.ui_family, fonts.ui_family.clone()),
            ui_size: size(&self.ui_size, fonts.ui_size, crate::fonts::UI_MAX_SIZE),
            data_family: family(&self.data_family, fonts.data_family.clone()),
            data_size: size(&self.data_size, fonts.data_size, crate::fonts::MAX_SIZE),
            query_family: family(&self.query_family, fonts.query_family.clone()),
            query_size: size(&self.query_size, fonts.query_size, crate::fonts::MAX_SIZE),
            ui_zoom: fonts.ui_zoom,
        }
        .sanitized();
        if next.ui_family == fonts.ui_family
            && next.ui_size == fonts.ui_size
            && next.data_family == fonts.data_family
            && next.data_size == fonts.data_size
            && next.query_family == fonts.query_family
            && next.query_size == fonts.query_size
        {
            return;
        }
        let _ = self.main.update(cx, |main, cx| main.set_fonts(next, cx));
    }

    fn apply_input_preferences(&mut self, cx: &mut Context<Self>) {
        let connect = self
            .global_connect_timeout
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .unwrap_or_else(|_| crate::default_global_connect_timeout_secs())
            .clamp(1, 3600);
        let query = self
            .global_query_timeout
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .unwrap_or_else(|_| crate::default_global_query_timeout_secs())
            .min(86_400);
        let ssh_timeout = self
            .ssh_connect_timeout
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .unwrap_or(15)
            .clamp(1, 3600);
        let keepalive_secs = self
            .connection_keepalive_secs
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .unwrap_or(60)
            .clamp(5, 3600);
        let proxy_url = self.custom_proxy_url.read(cx).value().trim().to_string();
        let null_display = {
            let value = self.null_display_text.read(cx).value().trim().to_string();
            if value.is_empty() {
                "NULL".to_string()
            } else {
                value
            }
        };
        let export_max_rows = self
            .export_max_rows
            .read(cx)
            .value()
            .trim()
            .parse::<usize>()
            .unwrap_or(EXPORT_MAX_ROWS)
            .clamp(100, 5_000_000);
        let csv_null = self.csv_null_text.read(cx).value().trim().to_string();

        let updated = crate::update_settings(|settings| {
            settings.global_connect_timeout_secs = connect;
            settings.global_query_timeout_secs = query;
            settings.ssh_connect_timeout_secs = ssh_timeout;
            settings.connection_keepalive_secs = keepalive_secs;
            settings.custom_proxy_url = proxy_url;
            settings.null_display_text = null_display;
            settings.export_max_rows = export_max_rows;
            settings.csv_null_text = csv_null;
        });
        let _ = self
            .main
            .update(cx, |main, cx| main.apply_preferences(&updated, cx));
    }

    fn run_on_main_and_close(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Omdb, &mut Window, &mut Context<Omdb>) + 'static,
    ) {
        let main = self.main.clone();
        let main_window = self.main_window;
        let settings_handle = window.window_handle();
        cx.defer(move |cx| {
            if let Some(handle) = cx
                .windows()
                .into_iter()
                .find(|handle| handle.window_id() == main_window)
            {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = main.update(cx, |app, cx| action(app, window, cx));
                    window.activate_window();
                });
            }
            let _ = settings_handle.update(cx, |_, window, _| window.remove_window());
        });
    }

    pub(super) fn open_mcp_history_and_close(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_on_main_and_close(window, cx, |app, window, cx| {
            app.open_mcp_history_tab(window, cx);
        });
    }

    fn check_for_updates_inline(&mut self, cx: &mut Context<Self>) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.update_status = Some(tr("正在检查更新…").to_string());
        self.update_download_url = None;
        cx.notify();
        let source = crate::configured_download_source();
        let channel = crate::configured_update_channel();
        let locale = crate::resolved_language(&crate::load_settings().language);
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::check_for_updates(&locale, source, channel) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |view, cx| {
                view.update_checking = false;
                match result {
                    Ok(info) => {
                        let _ = view
                            .main
                            .update(cx, |main, cx| main.apply_update_info(info.clone(), cx));
                        if info.update_available {
                            view.update_status = Some(trf(
                                "发现新版本 v{latest}（当前 v{current}）",
                                &[
                                    ("latest", info.latest_version.clone()),
                                    ("current", info.current_version.clone()),
                                ],
                            ));
                            view.update_download_url = (!info.release_url.is_empty())
                                .then(|| info.release_url.clone());
                        } else {
                            view.update_status = Some(trf(
                                "当前已是最新版本 v{current}。",
                                &[("current", info.current_version.clone())],
                            ));
                            view.update_download_url = None;
                        }
                    }
                    Err(error) => {
                        view.update_status =
                            Some(trf("检查更新失败: {error}", &[("error", error)]));
                        view.update_download_url = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Move the window to `page_ix`, rebuilding the shell's selection state so
    /// an open window follows the menu item that asked for it.
    pub(crate) fn show_page(&mut self, page_ix: usize, cx: &mut Context<Self>) {
        if self.page_ix == page_ix && self.page_generation > 0 {
            return;
        }
        self.page_ix = page_ix;
        self.page_generation = self.page_generation.wrapping_add(1);
        cx.notify();
    }

    fn pages(&mut self, cx: &mut Context<Self>) -> Vec<SettingPage> {
        // MCP plugin probes may start sidecars, so they wait until the page is
        // actually opened. History is cheap but loaded on the same visit.
        if self.page_ix == PAGE_MCP {
            self.load_mcp_extras_if_needed(cx);
        }
        let view = cx.entity().downgrade();
        let main = self.main.clone();
        let saved = crate::load_settings();

        let language = self.language_item(main.clone(), view.clone());
        let main_for_zoom = main.clone();
        let theme_picker = self.theme_picker_item(main.clone(), view.clone());
        let theme_folder = folder_item(
            main.clone(),
            view.clone(),
            tr("打开主题文件夹"),
            tr("把主题 JSON 放进去后，重新打开设置即可看到。"),
            ["folder", "theme", "主题", "文件夹"],
        );

        let mcp = self.mcp_page(view.clone());
        let drivers = self.driver_store_page(view.clone());

        let download_source_label = if saved.download_source == "cnb" {
            tr("CNB 国内镜像").to_string()
        } else {
            tr("官方源 (R2 / GitHub)").to_string()
        };
        let proxy_mode_label = match saved.proxy_mode.as_str() {
            "direct" => tr("直连（禁用代理）").to_string(),
            "custom" => tr("自定义代理").to_string(),
            _ => tr("跟随系统代理").to_string(),
        };
        let update_channel_label = if saved.update_channel == "beta" {
            tr("测试版 (Beta)").to_string()
        } else {
            tr("正式版 (Stable)").to_string()
        };
        let density_label = match saved.grid_row_density.as_str() {
            "compact" => tr("紧凑").to_string(),
            "comfortable" => tr("宽松").to_string(),
            _ => tr("标准").to_string(),
        };
        let run_mode_label = if saved.query_run_mode == "all" {
            tr("执行全部 SQL").to_string()
        } else {
            tr("执行当前语句").to_string()
        };
        let csv_delimiter_label = match saved.csv_delimiter.as_str() {
            "semicolon" | ";" => tr("分号 (;)").to_string(),
            "tab" | "\t" => tr("制表符 (Tab)").to_string(),
            _ => tr("逗号 (,)").to_string(),
        };

        let general_page = SettingPage::new(tr("通用"))
            .description(tr("语言、下载镜像、代理与基础行为。"))
            .group(
                SettingGroup::new()
                    .title(tr("语言与快捷键"))
                    .item(language)
                    .item(action_button_item(
                        "settings-open-keymap",
                        tr("快捷键与键位映射"),
                        tr("查看或自定义工作区、编辑器与菜单快捷键。"),
                        tr("打开键位映射"),
                        ["keymap", "shortcut", "hotkey", "快捷键", "键位"],
                        {
                            let view = view.clone();
                            move |_, window, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.run_on_main_and_close(window, cx, |app, window, cx| {
                                        app.open_keymap_tab(window, cx);
                                    });
                                });
                            }
                        },
                    )),
            )
            .group(
                SettingGroup::new()
                    .title(tr("显示与窗口"))
                    .item(self.zoom_item(main_for_zoom.clone(), view.clone()))
                    .item(switch_item(
                        "settings-confirm-close-dirty",
                        tr("关闭未保存修改标签页前确认"),
                        tr("当表格或查询有未提交的行内修改时弹出确认框。"),
                        saved.confirm_close_dirty_tab,
                        ["close", "tab", "confirm", "关闭", "确认", "未保存"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.confirm_close_dirty_tab = on;
                                });
                            }
                        },
                    )),
            )
            .group(
                SettingGroup::new()
                    .title(tr("网络与下载"))
                    .item(select_item(
                        "settings-download-source",
                        tr("下载镜像源"),
                        tr("用于驱动商店下载、插件拉取与版本更新检查。"),
                        download_source_label,
                        vec![
                            ("official".to_string(), tr("官方源 (R2 / GitHub)")),
                            ("cnb".to_string(), tr("CNB 国内镜像")),
                        ],
                        saved.download_source.clone(),
                        ["download", "mirror", "source", "cnb", "镜像", "下载源"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |val, _, cx| {
                                let val = val.to_string();
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.download_source = val;
                                });
                            }
                        },
                    ))
                    .item(select_item(
                        "settings-proxy-mode",
                        tr("代理模式"),
                        tr("作用于驱动、插件与更新请求；数据库连接保持直连。"),
                        proxy_mode_label,
                        vec![
                            ("system".to_string(), tr("跟随系统代理")),
                            ("direct".to_string(), tr("直连（禁用代理）")),
                            ("custom".to_string(), tr("自定义代理")),
                        ],
                        saved.proxy_mode.clone(),
                        ["proxy", "network", "代理", "网络"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |val, _, cx| {
                                let val = val.to_string();
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.proxy_mode = val;
                                });
                            }
                        },
                    ))
                    .item(text_input_item(
                        self.custom_proxy_url.clone(),
                        SETTING_WIDE_INPUT_WIDTH,
                        tr("自定义代理地址"),
                        tr("代理模式选“自定义代理”时生效，例如 http://127.0.0.1:7890。"),
                        ["proxy", "url", "http", "代理地址"],
                    )),
            )
            .group(
                SettingGroup::new()
                    .title(tr("更新与目录"))
                    .item(switch_item(
                        "settings-auto-check-updates",
                        tr("启动时自动检查更新"),
                        tr("在后台静默检查新版本并在有更新时通知。"),
                        saved.auto_check_updates,
                        ["update", "startup", "auto", "自动更新", "检查更新"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.auto_check_updates = on;
                                });
                            }
                        },
                    ))
                    .item(select_item(
                        "settings-update-channel",
                        tr("更新通道"),
                        tr("选择接收正式发布版或包含预览特性的测试版。"),
                        update_channel_label,
                        vec![
                            ("stable".to_string(), tr("正式版 (Stable)")),
                            ("beta".to_string(), tr("测试版 (Beta)")),
                        ],
                        saved.update_channel.clone(),
                        ["channel", "stable", "beta", "更新通道"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |val, _, cx| {
                                let val = val.to_string();
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.update_channel = val;
                                });
                            }
                        },
                    ))
                    .item(action_button_item(
                        "settings-open-data-dir",
                        tr("应用数据目录"),
                        tr("打开保存连接配置、历史记录与插件的目录。"),
                        tr("打开"),
                        ["data", "folder", "dir", "数据目录", "文件夹"],
                        |_, _, _| {
                            let dir = crate::paths::data_dir();
                            let _ = std::fs::create_dir_all(&dir);
                            let _ = crate::ui::platform::open_external(&dir);
                        },
                    )),
            );

        let appearance_page = SettingPage::new(tr("外观"))
            .description(tr("主题、字体与数据表视觉样式，改动立即生效。"))
            .group(
                SettingGroup::new()
                    .title(tr("主题"))
                    .item(theme_picker)
                    .item(theme_folder),
            )
            .group(
                SettingGroup::new()
                    .title(tr("界面"))
                    .item(font_family_item(
                        self.ui_family.clone(),
                        tr("界面字体"),
                        tr("窗口、侧栏、标签、按钮和设置页。例如 IBM Plex Sans。"),
                        ["ui", "interface", "font", "family", "界面", "字体"],
                    ))
                    .item(font_size_item(
                        self.ui_size.clone(),
                        crate::fonts::UI_MAX_SIZE,
                        tr("界面字号"),
                        tr("主窗口与副窗口的基础字号，9–16。"),
                        ["ui", "interface", "size", "font", "字号", "界面"],
                    )),
            )
            .group(
                SettingGroup::new()
                    .title(tr("数据表外观"))
                    .item(select_item(
                        "settings-grid-density",
                        tr("数据表行密度"),
                        tr("调整表格数据行的紧凑程度与垂直留白。"),
                        density_label,
                        vec![
                            ("compact".to_string(), tr("紧凑")),
                            ("normal".to_string(), tr("标准")),
                            ("comfortable".to_string(), tr("宽松")),
                        ],
                        saved.grid_row_density.clone(),
                        ["density", "compact", "row", "height", "行密度", "紧凑"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |val, _, cx| {
                                let val = val.to_string();
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.grid_row_density = val;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-grid-stripe",
                        tr("隔行斑马纹"),
                        tr("在数据表中启用奇偶行交替背景色。"),
                        saved.grid_stripe,
                        ["stripe", "zebra", "table", "斑马纹", "隔行"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.grid_stripe = on;
                                });
                            }
                        },
                    ))
                    .item(text_input_item(
                        self.null_display_text.clone(),
                        SETTING_CONTROL_WIDTH,
                        tr("NULL 值显示文本"),
                        tr("表格中 NULL 单元格的占位显示文案（默认 NULL）。"),
                        ["null", "display", "placeholder", "空值"],
                    ))
                    .item(font_family_item(
                        self.data_family.clone(),
                        tr("数据表字体"),
                        tr("表格表头、单元格和行号。例如 Lilex、Menlo。"),
                        ["data", "table", "grid", "font", "family", "数据表", "字体"],
                    ))
                    .item(font_size_item(
                        self.data_size.clone(),
                        crate::fonts::MAX_SIZE,
                        tr("数据表字号"),
                        tr("表格内容的字号，9–32。"),
                        ["data", "table", "grid", "size", "font", "字号", "数据表"],
                    )),
            )
            .group(
                SettingGroup::new()
                    .title(tr("查询编辑器"))
                    .item(font_family_item(
                        self.query_family.clone(),
                        tr("编辑器字体"),
                        tr("SQL 编辑器和查询摘要中的代码，建议使用等宽字体。例如 Lilex、Menlo。"),
                        ["query", "editor", "sql", "font", "family", "查询", "编辑器", "字体"],
                    ))
                    .item(font_size_item(
                        self.query_size.clone(),
                        crate::fonts::MAX_SIZE,
                        tr("编辑器字号"),
                        tr("SQL 编辑器的字号，9–32。"),
                        ["query", "editor", "sql", "size", "font", "字号", "查询", "编辑器"],
                    )),
            );

        let data_editor_page = SettingPage::new(tr("数据表与编辑器"))
            .description(tr("分页大小、SQL 编辑器习惯、安全护栏与导出默认配置。"))
            .group(
                SettingGroup::new()
                    .title(tr("数据表浏览"))
                    .item(select_item(
                        "settings-page-size",
                        tr("默认每页行数"),
                        tr("打开数据表时默认每页加载的数据条数。"),
                        saved.table_page_size.to_string(),
                        vec![
                            ("50".to_string(), "50"),
                            ("100".to_string(), "100"),
                            ("200".to_string(), "200"),
                            ("500".to_string(), "500"),
                            ("1000".to_string(), "1000"),
                        ],
                        saved.table_page_size.to_string(),
                        ["page", "limit", "rows", "分页", "行数"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |val, _, cx| {
                                let size = val.parse::<usize>().unwrap_or(TABLE_PAGE_SIZE);
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.table_page_size = size;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-grid-types",
                        tr("显示字段类型"),
                        tr("在数据表列头中展示字段的数据类型。"),
                        saved.grid_show_types,
                        ["type", "header", "column", "类型", "表头"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.grid_show_types = on;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-grid-comments",
                        tr("显示字段注释"),
                        tr("在数据表列头下方以第二行展示字段注释。"),
                        saved.show_comments,
                        ["comment", "header", "column", "注释", "表头"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.show_comments = on;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-show-empty-dbs",
                        tr("默认显示空数据库"),
                        tr("侧边栏默认显示不包含数据表的数据库或 Schema。"),
                        saved.show_empty_databases_default,
                        ["empty", "database", "sidebar", "空数据库", "侧边栏"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                crate::update_settings(|s| {
                                    s.show_empty_databases_default = on;
                                });
                                let _ = main.update(cx, |app, cx| {
                                    if app.show_empty_databases != on {
                                        app.toggle_empty_databases(cx);
                                    }
                                });
                                let _ = view.update(cx, |_, cx| cx.notify());
                            }
                        },
                    )),
            )
            .group(
                SettingGroup::new()
                    .title(tr("SQL 编辑器"))
                    .item(select_item(
                        "settings-editor-tab-size",
                        tr("Tab 缩进宽度"),
                        tr("新建查询编辑器使用的空格缩进宽度。"),
                        saved.editor_tab_size.to_string(),
                        vec![("2".to_string(), "2"), ("4".to_string(), "4")],
                        saved.editor_tab_size.to_string(),
                        ["tab", "indent", "spaces", "缩进"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |val, _, cx| {
                                let tab = val.parse::<usize>().unwrap_or(4);
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.editor_tab_size = tab;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-editor-soft-wrap",
                        tr("自动换行"),
                        tr("新打开的 SQL 编辑器默认启用长行自动换行。"),
                        saved.editor_soft_wrap,
                        ["wrap", "editor", "sql", "换行"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.editor_soft_wrap = on;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-editor-line-numbers",
                        tr("显示行号"),
                        tr("新打开的 SQL 编辑器左侧显示行号槽。"),
                        saved.editor_line_numbers,
                        ["line", "number", "gutter", "行号"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.editor_line_numbers = on;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-editor-autocomplete",
                        tr("SQL 自动补全"),
                        tr("输入关键字、表名与字段时弹出智能补全候选。"),
                        saved.editor_auto_complete,
                        ["completion", "autocomplete", "suggest", "补全"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.editor_auto_complete = on;
                                });
                            }
                        },
                    ))
                    .item(select_item(
                        "settings-query-run-mode",
                        tr("默认执行范围"),
                        tr("无选中内容时，“运行查询”默认执行光标所在语句或整段编辑器文本。"),
                        run_mode_label,
                        vec![
                            ("current".to_string(), tr("执行当前语句")),
                            ("all".to_string(), tr("执行全部 SQL")),
                        ],
                        saved.query_run_mode.clone(),
                        ["run", "execute", "statement", "all", "执行范围"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |val, _, cx| {
                                let val = val.to_string();
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.query_run_mode = val;
                                });
                            }
                        },
                    )),
            )
            .group(
                SettingGroup::new()
                    .title(tr("安全护栏"))
                    .item(switch_item(
                        "settings-confirm-dangerous-sql",
                        tr("危险 SQL 二次确认"),
                        tr("执行 DROP、TRUNCATE 及无 WHERE 条件的 DELETE/UPDATE 前弹窗确认。"),
                        saved.confirm_dangerous_sql,
                        ["danger", "drop", "truncate", "delete", "where", "安全", "确认"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.confirm_dangerous_sql = on;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-preview-sql-save",
                        tr("保存修改前预览 SQL"),
                        tr("提交表格行内编辑、插入或删除前展示生成的 SQL 语句。"),
                        saved.preview_sql_before_save,
                        ["preview", "save", "commit", "sql", "预览", "提交"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.preview_sql_before_save = on;
                                });
                            }
                        },
                    )),
            )
            .group(
                SettingGroup::new()
                    .title(tr("导出默认项"))
                    .item(text_input_item(
                        self.export_max_rows.clone(),
                        SETTING_CONTROL_WIDTH,
                        tr("全表导出行数上限"),
                        tr("导出“全部结果”时的最大行数上限（100–5,000,000）。"),
                        ["export", "max", "rows", "导出", "上限"],
                    ))
                    .item(select_item(
                        "settings-csv-delimiter",
                        tr("CSV 分隔符"),
                        tr("导出 CSV 文件时使用的字段分隔字符。"),
                        csv_delimiter_label,
                        vec![
                            (",".to_string(), tr("逗号 (,)")),
                            (";".to_string(), tr("分号 (;)")),
                            ("\t".to_string(), tr("制表符 (Tab)")),
                        ],
                        saved.csv_delimiter.clone(),
                        ["csv", "delimiter", "separator", "分隔符"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |val, _, cx| {
                                let val = val.to_string();
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.csv_delimiter = val;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-csv-bom",
                        tr("CSV 包含 UTF-8 BOM"),
                        tr("在文件开头写入 UTF-8 BOM，避免 Excel 打开中文乱码。"),
                        saved.csv_include_bom,
                        ["csv", "bom", "utf8", "excel", "乱码"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.csv_include_bom = on;
                                });
                            }
                        },
                    ))
                    .item(switch_item(
                        "settings-csv-headers",
                        tr("CSV 包含列标题"),
                        tr("在 CSV 第一行写入列名表头。"),
                        saved.csv_include_headers,
                        ["csv", "header", "columns", "表头", "列名"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.csv_include_headers = on;
                                });
                            }
                        },
                    ))
                    .item(text_input_item(
                        self.csv_null_text.clone(),
                        SETTING_CONTROL_WIDTH,
                        tr("CSV 中 NULL 导出文本"),
                        tr("导出 CSV 时 NULL 单元格的输出文本（留空表示输出空字符串；CSV 无法区分 SQL NULL 与空字符串，请设置非空文本以便区分）。"),
                        ["csv", "null", "export", "空值"],
                    )),
            );

        let connection_page = SettingPage::new(tr("连接"))
            .description(tr("全局连接超时、保活心跳与配置迁移；单个连接可以覆盖这些值。"))
            .group(
                SettingGroup::new()
                    .title(tr("超时与保活"))
                    .item(timeout_item(
                        self.global_connect_timeout.clone(),
                        tr("全局连接超时（秒）"),
                        tr("新连接默认使用该值；单个连接可改为自定义值。"),
                        ["connect", "timeout", "连接", "超时"],
                    ))
                    .item(timeout_item(
                        self.global_query_timeout.clone(),
                        tr("全局查询超时（秒）"),
                        tr("0 表示不限制；单个连接可以覆盖该值。"),
                        ["query", "timeout", "查询", "超时"],
                    ))
                    .item(timeout_item(
                        self.ssh_connect_timeout.clone(),
                        tr("SSH 隧道超时（秒）"),
                        tr("建立 SSH 跳板机隧道时的默认握手超时时间。"),
                        ["ssh", "tunnel", "timeout", "隧道", "超时"],
                    ))
                    .item(switch_item(
                        "settings-keepalive-enabled",
                        tr("启用空闲保活心跳"),
                        tr("定期探测长连接以防止中间防火墙或服务端断开闲置会话。"),
                        saved.connection_keepalive_enabled,
                        ["keepalive", "heartbeat", "idle", "保活", "心跳"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.connection_keepalive_enabled = on;
                                });
                            }
                        },
                    ))
                    .item(timeout_item(
                        self.connection_keepalive_secs.clone(),
                        tr("保活心跳间隔（秒）"),
                        tr("空闲连接发送保活心跳的时间间隔（5–3600 秒）。"),
                        ["keepalive", "interval", "心跳", "间隔"],
                    ))
                    .item(switch_item(
                        "settings-skip-non-sql-probe",
                        tr("非 SQL 连接跳过空库预探测"),
                        tr("激活 MQ、etcd、Nacos、Consul、MQTT 等连接时不预先扫描空库，加快展开速度。"),
                        saved.skip_empty_db_probe_non_sql,
                        ["probe", "mq", "etcd", "nacos", "consul", "探测", "非SQL"],
                        {
                            let main = main.clone();
                            let view = view.clone();
                            move |on, _, cx| {
                                apply_preference_update(&main, &view, cx, |s| {
                                    s.skip_empty_db_probe_non_sql = on;
                                });
                            }
                        },
                    )),
            )
            .group(
                SettingGroup::new()
                    .title(tr("配置备份与迁移"))
                    .item(action_button_item(
                        "settings-export-connections",
                        tr("导出连接配置（脱敏）"),
                        tr("导出全部连接结构与参数为 JSON，密码与令牌将自动留空。"),
                        tr("导出"),
                        ["export", "backup", "connections", "导出", "备份", "迁移"],
                        {
                            let view = view.clone();
                            move |_, window, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.run_on_main_and_close(window, cx, |app, _, cx| {
                                        app.export_connections_backup(cx);
                                    });
                                });
                            }
                        },
                    ))
                    .item(action_button_item(
                        "settings-import-connections",
                        tr("导入连接配置"),
                        tr("从导出的 JSON 文件批量恢复连接配置，同 ID 配置将被更新。"),
                        tr("导入"),
                        ["import", "restore", "connections", "导入", "恢复"],
                        {
                            let view = view.clone();
                            move |_, window, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.run_on_main_and_close(window, cx, |app, _, cx| {
                                        app.import_connections_backup(cx);
                                    });
                                });
                            }
                        },
                    )),
            );

        let version = version_item();
        let update_check_item = self.update_check_item(view.clone());
        let about_folder = folder_item(
            main.clone(),
            view.clone(),
            tr("主题文件夹"),
            tr("用户主题文件所在位置。"),
            ["folder", "theme", "主题", "文件夹"],
        );

        vec![
            general_page,
            appearance_page,
            data_editor_page,
            mcp,
            connection_page,
            drivers,
            SettingPage::new(tr("关于"))
                .description(tr("版本信息、更新检查、更新日志与相关目录。"))
                .group(
                    SettingGroup::new()
                        .title(tr("版本与更新"))
                        .item(version)
                        .item(update_check_item)
                        .item(action_button_item(
                            "settings-open-changelog",
                            tr("更新日志"),
                            tr("查看各版本的历史变更与发布说明。"),
                            tr("查看"),
                            ["changelog", "release", "notes", "更新日志"],
                            {
                                let view = view.clone();
                                move |_, window, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.run_on_main_and_close(window, cx, |app, window, cx| {
                                            app.open_changelog_dialog(window, cx);
                                        });
                                    });
                                }
                            },
                        )),
                )
                .group(
                    SettingGroup::new()
                        .title(tr("目录与链接"))
                        .item(action_button_item(
                            "settings-about-data-dir",
                            tr("应用数据目录"),
                            tr("保存连接配置、历史记录与插件的本地目录。"),
                            tr("打开"),
                            ["data", "folder", "dir", "数据目录"],
                            |_, _, _| {
                                let dir = crate::paths::data_dir();
                                let _ = std::fs::create_dir_all(&dir);
                                let _ = crate::ui::platform::open_external(&dir);
                            },
                        ))
                        .item(about_folder)
                        .item(action_button_item(
                            "settings-about-github",
                            tr("GitHub 仓库"),
                            "https://github.com/Cenuon/omdb",
                            tr("打开"),
                            ["github", "repo", "repository", "仓库"],
                            |_, _, _| {
                                let _ = crate::ui::platform::open_external(
                                    "https://github.com/Cenuon/omdb",
                                );
                            },
                        ))
                        .item(action_button_item(
                            "settings-about-issues",
                            tr("反馈问题"),
                            tr("在 GitHub Issues 提交缺陷报告或功能建议。"),
                            tr("打开"),
                            ["issue", "feedback", "bug", "反馈", "问题"],
                            |_, _, _| {
                                let _ = crate::ui::platform::open_external(
                                    "https://github.com/Cenuon/omdb/issues",
                                );
                            },
                        )),
                ),
        ]
    }

    fn update_check_item(&self, view: WeakEntity<SettingsView>) -> SettingItem {
        let checking = self.update_checking;
        let status = self.update_status.clone();
        let download_url = self.update_download_url.clone();
        SettingItem::render(move |_options, _window, cx| {
            let view = view.clone();
            let description: SharedString = status
                .clone()
                .map(SharedString::from)
                .unwrap_or_else(|| SharedString::from(tr("检查并获取最新的 Omdb 桌面端版本。")));
            let mut controls = h_flex().items_center().gap_2();
            if let Some(url) = download_url.clone() {
                controls = controls.child(
                    Button::new("settings-update-download")
                        .primary()
                        .with_size(SETTING_CONTROL_SIZE)
                        .label(tr("前往下载"))
                        .on_click(move |_, _, _| {
                            let _ = crate::ui::platform::open_external(&url);
                        }),
                );
            }
            controls = controls.child(
                Button::new("settings-check-updates")
                    .outline()
                    .with_size(SETTING_CONTROL_SIZE)
                    .loading(checking)
                    .disabled(checking)
                    .label(if checking {
                        tr("正在检查…")
                    } else {
                        tr("检查更新")
                    })
                    .on_click(move |_, _, cx| {
                        let _ = view.update(cx, |view, cx| view.check_for_updates_inline(cx));
                    }),
            );
            row(tr("检查更新"), description, controls.into_any_element(), cx)
        })
        .keywords(["update", "check", "version", "检查更新", "版本"])
    }

    fn language_item(
        &self,
        main: WeakEntity<Omdb>,
        view: WeakEntity<SettingsView>,
    ) -> SettingItem {
        SettingItem::render(move |_options, _window, cx| {
            let language = main
                .upgrade()
                .map(|main| main.read(cx).language_choice.clone())
                .unwrap_or_else(|| crate::load_settings().language);
            let current = SUPPORTED_LANGUAGES
                .iter()
                .find(|(code, _)| *code == language)
                .map(|(code, label)| {
                    if *code == "system" {
                        tr("系统默认").into()
                    } else {
                        (*label).into()
                    }
                })
                .unwrap_or_else(|| tr("系统默认"));
            let menu_app = main.clone();
            let menu_view = view.clone();
            let menu_language = language.clone();
            let control = compact_select(
                "settings-language",
                current,
                false,
                Some(SETTING_CONTROL_WIDTH),
                cx,
            )
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                    for (code, label) in SUPPORTED_LANGUAGES {
                        let app = menu_app.clone();
                        let view = menu_view.clone();
                        let checked = menu_language == code;
                        let text: gpui_kit::SharedString = if code == "system" {
                            tr("系统默认").into()
                        } else {
                            label.into()
                        };
                        menu = menu.item(
                            PopupMenuItem::new(text).checked(checked).on_click(
                                move |_, window, cx| {
                                    let _ = app.update(cx, |main, cx| {
                                        main.set_language(code, window, cx)
                                    });
                                    let _ = view.update(cx, |_, cx| cx.notify());
                                },
                            ),
                        );
                    }
                    menu
                });

            row(
                tr("语言"),
                tr("界面语言，立即生效。"),
                control.into_any_element(),
                cx,
            )
        })
        .keywords([
            "language",
            "locale",
            "语言",
            "中文",
            "english",
            "日本語",
            "한국어",
            "русский",
        ])
    }

    /// Interface zoom, a dropdown of the standard percentages. It scales the
    /// whole interface through the root rem, and the grid and editor through
    /// their own font sizes.
    fn zoom_item(&self, main: WeakEntity<Omdb>, view: WeakEntity<SettingsView>) -> SettingItem {
        SettingItem::render(move |_options, _window, cx| {
            let zoom = crate::fonts::active(cx).ui_zoom;
            let current: gpui_kit::SharedString = format!("{}%", (zoom * 100.).round() as i32).into();
            let menu_app = main.clone();
            let menu_view = view.clone();
            let control = compact_select(
                "settings-ui-zoom",
                current,
                false,
                Some(SETTING_CONTROL_WIDTH),
                cx,
            )
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                    for percent in UI_ZOOM_LEVELS {
                        let app = menu_app.clone();
                        let view = menu_view.clone();
                        let checked = (zoom * 100.).round() as i32 == *percent;
                        menu = menu.item(
                            PopupMenuItem::new(format!("{percent}%"))
                                .checked(checked)
                                .on_click(move |_, _, cx| {
                                    let _ = app.update(cx, |main, cx| {
                                        main.set_ui_zoom(*percent as f32 / 100., cx)
                                    });
                                    let _ = view.update(cx, |_, cx| cx.notify());
                                }),
                        );
                    }
                    menu
                });

            row(
                tr("界面缩放"),
                tr("调整整个界面的文字与尺寸，立即生效。"),
                control.into_any_element(),
                cx,
            )
        })
        .keywords(["zoom", "scale", "zoom interface", "界面", "缩放", "比例"])
    }

    /// The theme selection as one dropdown: 跟随系统 first, then every
    /// installed theme. The long list of rows is gone; the menu carries the
    /// names so the page stays short.
    fn theme_picker_item(
        &self,
        main: WeakEntity<Omdb>,
        view: WeakEntity<SettingsView>,
    ) -> SettingItem {
        SettingItem::render(move |_options, _window, cx| {
            let (label, system_selected, active_name) = match main.upgrade() {
                Some(main) => {
                    let main = main.read(cx);
                    let system =
                        main.theme == theme::ThemeChoice::System && main.theme_name.is_none();
                    let label: gpui_kit::SharedString = match &main.theme_name {
                        Some(name) => name.clone().into(),
                        None if system => tr("跟随系统").into(),
                        None => theme::active().name.clone().into(),
                    };
                    (label, system, theme::active().name.clone())
                }
                None => (tr("跟随系统").into(), true, String::new()),
            };
            let menu_app = main.clone();
            let menu_view = view.clone();
            let control = compact_select(
                "settings-theme-picker",
                label,
                false,
                Some(SETTING_CONTROL_WIDTH),
                cx,
            )
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                    let app = menu_app.clone();
                    let view = menu_view.clone();
                    menu = menu.item(
                        PopupMenuItem::new(tr("跟随系统"))
                            .checked(system_selected)
                            .on_click(move |_, window, cx| {
                                let _ = app.update(cx, |main, cx| {
                                    main.set_theme(theme::ThemeChoice::System, window, cx)
                                });
                                let _ = view.update(cx, |_, cx| cx.notify());
                            }),
                    );
                    menu = menu.separator();
                    for named in theme::registry() {
                        let app = menu_app.clone();
                        let view = menu_view.clone();
                        let checked = !system_selected && named.name == active_name;
                        let name = named.name.clone();
                        menu = menu.item(
                            PopupMenuItem::new(named.name.clone())
                                .checked(checked)
                                .on_click(move |_, window, cx| {
                                    let _ = app.update(cx, |main, cx| {
                                        main.set_theme_named(&name, window, cx)
                                    });
                                    let _ = view.update(cx, |_, cx| cx.notify());
                                }),
                        );
                    }
                    menu
                });

            row(
                tr("主题"),
                tr("选择后立即应用到所有窗口。"),
                control.into_any_element(),
                cx,
            )
        })
        .keywords(["theme", "主题", "跟随系统", "system", "glass", "玻璃"])
    }
}

fn apply_preference_update(
    main: &WeakEntity<Omdb>,
    view: &WeakEntity<SettingsView>,
    cx: &mut App,
    mutate: impl FnOnce(&mut AppSettings),
) {
    let updated = crate::update_settings(mutate);
    let _ = main.update(cx, |main, cx| main.apply_preferences(&updated, cx));
    let _ = view.update(cx, |_, cx| cx.notify());
}

fn switch_item<const N: usize>(
    id: &'static str,
    title: &'static str,
    description: &'static str,
    checked: bool,
    keywords: [&'static str; N],
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> SettingItem {
    let on_change = std::rc::Rc::new(on_change);
    SettingItem::render(move |_options, _window, cx| {
        let on_change = on_change.clone();
        let control = crate::ui::controls::accent_switch(id, title, checked)
            .on_change(move |value, window, cx| on_change(*value, window, cx))
            .into_any_element();
        row(title, description, control, cx)
    })
    .keywords(keywords)
}

fn select_item<const N: usize>(
    id: &'static str,
    title: &'static str,
    description: &'static str,
    current_label: String,
    options: Vec<(String, &'static str)>,
    current_value: String,
    keywords: [&'static str; N],
    on_pick: impl Fn(&str, &mut Window, &mut App) + 'static,
) -> SettingItem {
    let on_pick = std::rc::Rc::new(on_pick);
    SettingItem::render(move |_options, _window, cx| {
        let options = options.clone();
        let current_value = current_value.clone();
        let on_pick = on_pick.clone();
        let control = compact_select(
            id,
            current_label.clone(),
            false,
            Some(SETTING_CONTROL_WIDTH),
            cx,
        )
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for (value, label) in options.iter() {
                let checked = *value == current_value;
                let pick_val = value.clone();
                let on_pick = on_pick.clone();
                menu = menu.item(
                    PopupMenuItem::new(*label)
                        .checked(checked)
                        .on_click(move |_, window, cx| on_pick(&pick_val, window, cx)),
                );
            }
            menu
        })
        .into_any_element();
        row(title, description, control, cx)
    })
    .keywords(keywords)
}

fn action_button_item<const N: usize>(
    id: &'static str,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    button_label: &'static str,
    keywords: [&'static str; N],
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> SettingItem {
    let title: SharedString = title.into();
    let description: SharedString = description.into();
    let on_click = std::rc::Rc::new(on_click);
    SettingItem::render(move |_options, _window, cx| {
        let on_click = on_click.clone();
        let button = Button::new(id)
            .outline()
            .with_size(SETTING_CONTROL_SIZE)
            .label(button_label)
            .on_click(move |event, window, cx| on_click(event, window, cx));
        row(
            title.clone(),
            description.clone(),
            button.into_any_element(),
            cx,
        )
    })
    .keywords(keywords)
}

fn text_input_item<const N: usize>(
    input: Entity<InputState>,
    width: gpui_kit::Rems,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    keywords: [&'static str; N],
) -> SettingItem {
    let title: SharedString = title.into();
    let description: SharedString = description.into();
    SettingItem::render(move |_options, _window, cx| {
        let control = Input::new(&input)
            .cleanable(false)
            .with_size(SETTING_CONTROL_SIZE)
            .w(width)
            .into_any_element();
        row(title.clone(), description.clone(), control, cx)
    })
    .keywords(keywords)
}

fn font_family_item<const N: usize>(
    input: Entity<InputState>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    keywords: [&'static str; N],
) -> SettingItem {
    let title: SharedString = title.into();
    let description: SharedString = description.into();
    SettingItem::render(move |_options, _window, cx| {
        let control = Input::new(&input)
            .cleanable(false)
            .with_size(SETTING_CONTROL_SIZE)
            .w(SETTING_WIDE_INPUT_WIDTH)
            .into_any_element();
        row(title.clone(), description.clone(), control, cx)
    })
    .keywords(keywords)
}

fn font_size_item<const N: usize>(
    input: Entity<InputState>,
    _max: f32,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    keywords: [&'static str; N],
) -> SettingItem {
    let title: SharedString = title.into();
    let description: SharedString = description.into();
    SettingItem::render(move |_options, _window, cx| {
        let control = Input::new(&input)
            .cleanable(false)
            .with_size(SETTING_CONTROL_SIZE)
            .w(SETTING_COMPACT_INPUT_WIDTH)
            .into_any_element();
        row(title.clone(), description.clone(), control, cx)
    })
    .keywords(keywords)
}

fn timeout_item<const N: usize>(
    input: Entity<InputState>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    keywords: [&'static str; N],
) -> SettingItem {
    let title: SharedString = title.into();
    let description: SharedString = description.into();
    SettingItem::render(move |_options, _window, cx| {
        let control = Input::new(&input)
            .cleanable(false)
            .with_size(SETTING_CONTROL_SIZE)
            .w(SETTING_COMPACT_INPUT_WIDTH)
            .into_any_element();
        row(title.clone(), description.clone(), control, cx)
    })
    .keywords(keywords)
}

fn folder_item<const N: usize>(
    main: WeakEntity<Omdb>,
    view: WeakEntity<SettingsView>,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    keywords: [&'static str; N],
) -> SettingItem {
    let title: SharedString = title.into();
    let description: SharedString = description.into();
    SettingItem::render(move |_options, _window, cx| {
        let app = main.clone();
        let view = view.clone();
        let button = Button::new(format!("settings-folder-{title}"))
            .outline()
            .with_size(SETTING_CONTROL_SIZE)
            .label(tr("打开"))
            .on_click(move |_, _, cx| {
                let _ = app.update(cx, |main, cx| main.open_theme_folder(cx));
                let _ = view.update(cx, |_, cx| cx.notify());
            });
        row(title.clone(), description.clone(), button.into_any_element(), cx)
    })
    .keywords(keywords)
}

fn version_item() -> SettingItem {
    SettingItem::render(|_options, _window, cx| {
        let colors = cx.theme().colors;
        row(
            tr("版本"),
            "Omdb · Oh My Database",
            Label::new(env!("CARGO_PKG_VERSION"))
                .text_sm()
                .text_color(colors.muted_foreground)
                .into_any_element(),
            cx,
        )
    })
    .keywords(["version", "about", "版本", "关于"])
}

pub(crate) use crate::ui::controls::compact_select;

pub(super) fn row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: gpui_kit::AnyElement,
    cx: &App,
) -> gpui_kit::AnyElement {
    let colors = cx.theme().colors;
    h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .gap_3()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(Label::new(title.into()).text_sm())
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(description.into()),
                ),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Settings is one type step below the workspace; Root resets rem from
        // the global theme each frame, so re-apply the smaller window scale.
        window.set_rem_size(px(crate::fonts::active(cx).secondary_ui_rem()));
        let colors = cx.theme().colors;
        let pages = self.pages(cx);
        // The window is split left/right all the way to its top edge. The
        // traffic-light band stays as inset inside both panes, not as a
        // full-width title bar that would cut the split in two.
        // The settings shell uses the same titlebar band as the
        // new-connection window: an empty inset above the sidebar search.
        let top_inset = px(ui::tokens::TITLEBAR_HEIGHT);
        let header_style = gpui_kit::StyleRefinement::default().pt(top_inset);
        let content_style = gpui_kit::StyleRefinement::default().pt(top_inset);
        div()
            .relative()
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .text_sm()
            .on_action(cx.listener(|this, _: &OpenSettings, _window, cx| {
                this.show_page(PAGE_GENERAL, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenThemeSettings, _window, cx| {
                this.show_page(PAGE_APPEARANCE, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenMcpSettings, _window, cx| {
                this.show_page(PAGE_MCP, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenDriversSettings, _window, cx| {
                this.show_page(PAGE_DRIVERS, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenAbout, _window, cx| {
                this.show_page(PAGE_ABOUT, cx)
            }))
            .on_action(cx.listener(|_, _: &CloseTab, window, _| {
                window.remove_window();
            }))
            .child(
                Settings::new(SharedString::from(format!(
                    "settings-pages-{}",
                    self.page_generation
                )))
                    .default_selected_index(SelectIndex {
                        page_ix: self.page_ix,
                        group_ix: None,
                    })
                    .with_size(SETTING_CONTROL_SIZE)
                    .sidebar_width(px(SIDEBAR_WIDTH))
                    .resizable(false)
                    .header_style(&header_style)
                    .content_style(&content_style)
                    .pages(pages),
            )
            .child(
                div()
                    .id("settings-titlebar-drag")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(ui::tokens::TITLEBAR_HEIGHT))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.start_window_move()
                    })
                    .on_click(|event, window, _| {
                        if event.click_count() >= 2 {
                            window.zoom_window();
                        }
                    }),
            )
            // The titlebar band's bottom hairline continues across the whole
            // window, the way the new-connection window draws it above its
            // search row and page header.
            .child(
                div()
                    .absolute()
                    .top(px(ui::tokens::TITLEBAR_HEIGHT))
                    .left_0()
                    .right_0()
                    .h(px(1.))
                    .bg(colors.border),
            )
    }
}

/// Open the settings window, or focus the one already open.
///
/// The window is created in a deferred callback: `open_window` must not run
/// while the window that asked for it is still on the stack.
fn settings_window_state(cx: &mut App) -> &mut SettingsWindowState {
    if !cx.has_global::<SettingsWindowState>() {
        cx.set_global(SettingsWindowState::default());
    }
    cx.global_mut::<SettingsWindowState>()
}

pub(crate) fn open_settings(
    cx: &mut App,
    main: WeakEntity<Omdb>,
    main_window: gpui_kit::WindowId,
    existing: Option<gpui_kit::AnyWindowHandle>,
    page_ix: usize,
) {
    if let Some(handle) = existing {
        // An open window is moved to the requested page and focused, so the
        // gear menu's items behave the same whether the window was open.
        // `open_window` makes `base::Root` the window's root, so the page
        // state is reached through the stored weak view, not the root view.
        let view = settings_window_state(cx).view.clone();
        if let Some(view) = view {
            if view
                .update(cx, |this, cx| this.show_page(page_ix, cx))
                .is_ok()
            {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
                return;
            }
        }
        if handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            return;
        }
    }

    let saved = crate::load_settings();
    let glass = match saved.theme_name.as_deref().and_then(theme::find) {
        Some(named) => named.is_glass,
        None => saved.theme.is_glass(),
    };
    let theme_choice = saved.theme;
    let theme_name = saved.theme_name.clone();
    let main_for_window = main.clone();

    cx.defer(move |cx| {
        let system_is_light = matches!(
            cx.window_appearance(),
            gpui_kit::WindowAppearance::Light | gpui_kit::WindowAppearance::VibrantLight
        );
        gpui_kit::open_window(
            WindowOptions {
                titlebar: Some(gpui_kit::TitlebarOptions {
                    title: None,
                    appears_transparent: true,
                    traffic_light_position: Some(gpui_kit::point(px(9.), px(13.))),
                }),
                app_owns_titlebar_drag: true,
                focus: true,
                show: true,
                window_background: if glass {
                    gpui_kit::WindowBackgroundAppearance::Blurred
                } else {
                    gpui_kit::WindowBackgroundAppearance::Opaque
                },
                window_bounds: Some(gpui_kit::WindowBounds::Windowed(
                    gpui_kit::Bounds::centered(
                        None,
                        gpui_kit::size(px(WINDOW_MIN_WIDTH), px(WINDOW_HEIGHT)),
                        cx,
                    ),
                )),
                window_min_size: Some(gpui_kit::size(
                    px(WINDOW_MIN_WIDTH),
                    px(WINDOW_MIN_HEIGHT),
                )),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                if let Some(named) = theme_name.as_deref().and_then(theme::find) {
                    theme::glass_to_window(&named, window);
                } else {
                    theme::apply_to_window(theme_choice, system_is_light, window);
                }
                let view = cx.new(|cx| {
                    SettingsView::new(main_for_window.clone(), main_window, page_ix, window, cx)
                });
                view.update(cx, |view, cx| view.load_mcp_status(window, cx));
                view.update(cx, |view, cx| view.drivers.reload(cx));
                let handle = window.window_handle();
                let settings_id = handle.window_id();
                settings_window_state(cx).view = Some(view.downgrade());
                if let Some(entity) = main.upgrade() {
                    entity.update(cx, |this, _| this.settings_window = Some(handle));
                }
                let main_for_close = main.clone();
                cx.on_window_closed(move |cx, closed| {
                    if closed == settings_id {
                        if let Some(entity) = main_for_close.upgrade() {
                            entity.update(cx, |this, _| {
                                if this.settings_window == Some(handle) {
                                    this.settings_window = None;
                                }
                            });
                        }
                    } else if closed == main_window {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    }
                })
                .detach();
                view
            },
        )
        .detach_and_log_err(cx);
    });
}
