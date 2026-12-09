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

/// Page positions in `pages()`, named so a caller can land on the page it
/// means without knowing the sidebar order.
pub(crate) const PAGE_GENERAL: usize = 0;
pub(crate) const PAGE_APPEARANCE: usize = 1;
pub(crate) const PAGE_MCP: usize = 2;
pub(crate) const PAGE_DRIVERS: usize = 4;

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

        for input in [
            ui_family.clone(),
            ui_size.clone(),
            data_family.clone(),
            data_size.clone(),
            query_family.clone(),
            query_size.clone(),
            global_connect_timeout.clone(),
            global_query_timeout.clone(),
        ] {
            cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
                if matches!(
                    event,
                    InputEvent::Blur | InputEvent::PressEnter { .. }
                ) {
                    this.apply_fonts(cx);
                    this.apply_global_timeouts(cx);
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

    fn apply_global_timeouts(&mut self, cx: &mut Context<Self>) {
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
        crate::save_global_timeouts(connect, query);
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

    pub(super) fn open_mcp_history_and_close(&self, window: &mut Window, cx: &mut Context<Self>) {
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
                    let _ = main.update(cx, |app, cx| app.open_mcp_history_tab(window, cx));
                    window.activate_window();
                });
            }
            let _ = settings_handle.update(cx, |_, window, _| window.remove_window());
        });
    }

    fn pages(&mut self, cx: &mut Context<Self>) -> Vec<SettingPage> {
        // MCP plugin probes may start sidecars, so they wait until the page is
        // actually opened. History is cheap but loaded on the same visit.
        if self.page_ix == PAGE_MCP {
            self.load_mcp_extras_if_needed(cx);
        }
        let view = cx.entity().downgrade();
        let main = self.main.clone();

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
        let connection_page = SettingPage::new(tr("连接"))
            .description(tr("全局连接超时和查询超时；单个连接可以覆盖这些值。"))
            .group(
                SettingGroup::new()
                    .title(tr("超时"))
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
                    )),
            );
        let version = version_item();
        let about_folder = folder_item(
            main,
            view.clone(),
            tr("主题文件夹"),
            tr("用户主题文件所在位置。"),
            ["folder", "theme", "主题", "文件夹"],
        );

        vec![
            SettingPage::new(tr("通用"))
                .description(tr("语言和基础行为。"))
                .group(SettingGroup::new().title(tr("语言")).item(language))
                .group(
                    SettingGroup::new()
                        .title(tr("显示"))
                        .item(self.zoom_item(main_for_zoom.clone(), view.clone())),
                ),
            SettingPage::new(tr("外观"))
                .description(tr("主题、字体与窗口外观，改动立即应用到所有窗口。"))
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
                        .title(tr("数据表"))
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
                ),
            mcp,
            connection_page,
            drivers,
            SettingPage::new(tr("关于"))
                .description(tr("版本信息和主题文件位置。"))
                .group(
                    SettingGroup::new()
                        .title(tr("信息"))
                        .item(version)
                        .item(about_folder),
                ),
        ]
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
                Some(gpui_kit::rems(8.5)),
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
                Some(gpui_kit::rems(8.5)),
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
                Some(gpui_kit::rems(8.5)),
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
            .with_size(ui::tokens::CONTROL_SIZE)
            .w(gpui_kit::rems(13.75))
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
            .with_size(ui::tokens::CONTROL_SIZE)
            .w(gpui_kit::rems(4.75))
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
            .with_size(ui::tokens::CONTROL_SIZE)
            .w(gpui_kit::rems(6.))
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
            .with_size(ui::tokens::CONTROL_SIZE)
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

pub(crate) fn compact_select(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    ghost: bool,
    min_width: Option<gpui_kit::Rems>,
    cx: &App,
) -> Button {
    let label: SharedString = label.into();
    let colors = cx.theme().colors;
    let mut btn = Button::new(id.into()).accessibility_label(label.clone()).px_2();
    btn = if ghost {
        btn.ghost().xsmall()
    } else {
        btn.outline().small()
    };
    if let Some(width) = min_width {
        btn = btn.min_w(width);
    }
    btn.child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .child(div().min_w_0().truncate().child(label))
            .child(
                div().flex_none().flex().items_center().child(
                    Icon::new(AssetIcon::ChevronsUpDown)
                        .with_size(px(12.))
                        .text_color(colors.muted_foreground),
                ),
            ),
    )
}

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
            .child(
                Settings::new(SharedString::from(format!(
                    "settings-pages-{}",
                    self.page_generation
                )))
                    .default_selected_index(SelectIndex {
                        page_ix: self.page_ix,
                        group_ix: None,
                    })
                    .with_size(ui::tokens::CONTROL_SIZE)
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
