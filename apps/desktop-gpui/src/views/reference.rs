//! The reference screenshot's four chrome surfaces: top bar, table toolbar,
//! row inspector and status bar. They are composed from gpui-kit elements but
//! follow the measured geometry and colour tokens of the reference UI.

use crate::*;
use gpui_kit::WeakEntity;
use gpui_kit::component::tab::{Tab, TabBar};

impl Omdb {
    /// Full-width strip under the window buttons. The left side stays empty;
    /// settings live at the far right as in the reference.
    pub(crate) fn reference_topbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        h_flex()
            .id("titlebar")
            .h(px(ui::tokens::TITLEBAR_HEIGHT))
            .flex_none()
            .items_center()
            .pl(px(ui::tokens::TITLEBAR_LEADING_INSET))
            .pr(px(ui::tokens::RAIL_WIDTH))
            .bg(colors.sidebar)
            .border_b_1()
            .border_color(colors.border)
            // The strip behaves like a native titlebar: drag to move the
            // window, double-click to zoom it.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .on_click(|event, window, _| {
                if event.click_count() >= 2 {
                    window.zoom_window();
                }
            })
            .child(
                // The sidebar switch belongs to the window chrome, next to the
                // traffic lights, and is always present whether the sidebar is
                // open or closed.
                div()
                    .id("sidebar-toggle-slot")
                    .relative()
                    .top(px(1.5))
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(self.sidebar_toggle(cx)),
            )
            .child(div().flex_1())
            .when_some(self.update.clone(), |this, update| {
                this.child(
                    div()
                        .id("update-indicator-slot")
                        .relative()
                        .top(px(1.5))
                        .flex_none()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(self.update_button(&update, cx)),
                )
            })
    }

    /// Conditional update indicator rendered beside the top-right settings
    /// button when a newer version is available.
    pub(crate) fn update_button(
        &self,
        update: &UpdateInfo,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
        let tooltip = trf(
            "发现新版本 v{latest}（当前 v{current}）",
            &[
                ("latest", update.version.clone()),
                ("current", env!("CARGO_PKG_VERSION").to_string()),
            ],
        );
        ui::tooltip::tipped(
            "update-indicator",
            tooltip.clone(),
            ui::button::icon_button(
                "update-button",
                crate::ui::icons::lucide(icondata_lu::LuCircleArrowUp, 16.)
                    .text_color(update.level.color(colors))
                    .into_any_element(),
                colors,
                cx.listener(|this, _, window, cx| this.open_available_update(window, cx)),
            )
            .accessibility_label(tooltip),
        )
    }

    /// Settings menu, anchored from the top-right corner of the window.
    /// The menu holds the three ways into the settings window; the click that
    /// opens it belongs to the dropdown, not to the button.
    pub(crate) fn settings_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let app = cx.entity().downgrade();
        // No hover tooltip: it would sit over the menu's first shortcut hint
        // while the pointer is still on the gear.
        ui::button::icon_button(
            "settings-button",
            Icon::new(AssetIcon::Settings)
                .with_size(px(16.))
                .text_color(colors.muted_foreground)
                .into_any_element(),
            colors,
            |_, _, _| {},
        )
        .accessibility_label(tr("设置"))
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
            settings_menu(menu, cx, app.clone())
        })
    }

    /// The rail's plus, as a button so its tooltip hangs below the glyph.
    pub(crate) fn new_query_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        ui::tooltip::tipped(
            "new-query",
            tr("新建查询"),
            ui::button::icon_button(
                "new-query-button",
                Icon::new(AssetIcon::Plus)
                    .with_size(px(16.))
                    .text_color(colors.muted_foreground)
                    .into_any_element(),
                colors,
                cx.listener(|this, _, window, cx| this.open_query(window, cx)),
            ),
        )
    }

    /// Right-hand inspector for the selected row. The value block follows the
    /// selected cell; every column gets a name/type row like the reference.
    /// The tabs in the strip above the inspector: the row's own fields, then the
    /// table's structure. The active one is underlined, the way the properties
    /// panel draws its own tabs.
    pub(crate) fn inspector_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let capabilities = self
            .active
            .and_then(|index| self.tabs.get(index))
            .and_then(|tab| {
                self.connections
                    .iter()
                    .find(|connection| connection.id == tab.connection_id)
            })
            .map(Connection::props_capabilities)
            .unwrap_or(PropsCapabilities::RELATIONAL);
        let tabs = capabilities.tabs();
        let selected = tabs
            .iter()
            .position(|tab| *tab == self.props_tab)
            .unwrap_or(0);
        let app = cx.entity().downgrade();
        let click_tabs = tabs.clone();
        let bar = TabBar::new("inspector-tabs")
            .underline()
            .with_size(gpui_kit::component::Size::Medium)
            .text_sm()
            .selected_index(selected)
            .on_click(move |index, window, cx| {
                let Some(kind) = click_tabs.get(*index).copied() else {
                    return;
                };
                let _ = app.update(cx, |this, cx| {
                    this.props_tab = kind;
                    this.load_props_for_inspector(window, cx);
                    cx.notify();
                });
            });
        let mut bar = bar;
        for tab in &tabs {
            bar = bar.child(Tab::new().label(capabilities.tab_label(*tab)));
        }
        h_flex().h_full().items_center().child(bar)
    }

    pub(crate) fn reference_row_panel(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        v_flex()
            .w_full()
            .min_w_0()
            .h_full()
            .bg(crate::theme::pane(cx))
            .child(self.table_props_panel(cx))
            .into_any_element()
    }

    /// Bottom status strip: sorting, counts, paging, timings and export.
    pub(crate) fn reference_statusbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        h_flex()
            .h_9()
            .flex_none()
            .items_center()
            .justify_between()
            .px_3()
            .bg(colors.sidebar)
            .border_t_1()
            .border_color(colors.border)
            // Row actions at the leading edge, the pager at the trailing one.
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(self.table_footer(self.show_query, cx)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    // How long the last run took, beside the pager it belongs
                    // to: a query's own strip was removed, and this is the one
                    // number it carried worth keeping.
                    .child(
                        div().text_xs().child(match self.loading {
                            true => tr("执行中…").to_string(),
                            false => self
                                .query_ms
                                .map(|ms| format!("{ms} ms"))
                                .unwrap_or_else(|| "—".to_string()),
                        }),
                    )
                    .child(self.table_pager(cx)),
            )
    }
}


/// The gear's menu: 设置, then the two pages of the settings window that are
/// worth a direct entry. The chord rows are custom because a two-stroke
/// binding must show both keycaps, and the menu's action-based hint only
/// prints the first stroke.
fn settings_menu(
    menu: PopupMenu,
    cx: &mut Context<PopupMenu>,
    app: WeakEntity<Omdb>,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx);

    let settings = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("设置"))
            .action(Box::new(OpenSettings))
            .on_click(move |_, window, cx| {
                open_settings_at(&settings, crate::views::settings::PAGE_GENERAL, window, cx);
            }),
    );

    let keymap = app.clone();
    menu = menu.item(
        PopupMenuItem::element(move |_, _| chord_row(tr("键位映射"), &["cmd-k", "cmd-s"]))
            .on_click(move |_, window, cx| {
                let Some(main) = keymap.upgrade() else {
                    return;
                };
                main.update(cx, |this, cx| this.open_keymap_tab(window, cx));
            }),
    );

    let theme = app.clone();
    menu = menu.item(
        PopupMenuItem::element(move |_, _| chord_row(tr("主题"), &["cmd-k", "cmd-t"]))
            .on_click(move |_, window, cx| {
                let Some(main) = theme.upgrade() else {
                    return;
                };
                main.update(cx, |this, cx| this.open_theme_picker(window, cx));
            }),
    );

    menu = menu.separator();

    let schema_sync = app.clone();
    menu = menu.item(PopupMenuItem::new(tr("结构同步")).on_click(move |_, window, cx| {
        let Some(main) = schema_sync.upgrade() else {
            return;
        };
        main.update(cx, |this, cx| this.open_schema_sync_tab(window, cx));
    }));

    let data_sync = app.clone();
    menu = menu.item(PopupMenuItem::new(tr("数据同步")).on_click(move |_, window, cx| {
        let Some(main) = data_sync.upgrade() else {
            return;
        };
        main.update(cx, |this, cx| this.open_data_sync_tab(window, cx));
    }));

    let er_diagram = app;
    menu.item(PopupMenuItem::new(tr("关系图 (ER)")).on_click(move |_, window, cx| {
        let Some(main) = er_diagram.upgrade() else {
            return;
        };
        main.update(cx, |this, cx| this.open_active_er_diagram_tab(window, cx));
    }))
}

fn open_settings_at(
    app: &WeakEntity<Omdb>,
    page_ix: usize,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(main) = app.upgrade() else {
        return;
    };
    let settings_window = main.read(cx).settings_window;
    crate::views::settings::open_settings(
        cx,
        app.clone(),
        window.window_handle().window_id(),
        settings_window,
        page_ix,
    );
}

/// A menu row with the label on the left and one keycap per chord stroke on
/// the right.
fn chord_row(label: &'static str, strokes: &'static [&'static str]) -> gpui_kit::AnyElement {
    h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .gap_2()
        .child(tr(label))
        .child(
            h_flex()
                .items_center()
                .gap(gpui_kit::rems(0.25))
                .children(strokes.iter().map(|stroke| {
                    gpui_kit::component::kbd::Kbd::new(
                        gpui_kit::Keystroke::parse(*stroke).expect("valid shortcut"),
                    )
                })),
        )
        .into_any_element()
}


impl Omdb {
    /// The theme picker popover, opened from the gear's 主题 item. It floats
    /// over the workspace instead of opening the settings window: a search
    /// field, the theme list, then docs and install actions.
    pub(crate) fn theme_picker_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let query = self.theme_search.read(cx).value().trim().to_lowercase();
        let active_name = theme::active().name.clone();
        let system_selected =
            self.theme == theme::ThemeChoice::System && self.theme_name.is_none();
        let mono = cx.theme().mono_font_family.clone();

        let mut rows = v_flex().w_full();
        let system_visible = query.is_empty() || tr("跟随系统").to_lowercase().contains(&query);
        if system_visible {
            rows = rows.child(
                div()
                    .id("theme-picker-system")
                    .h(px(30.))
                    .w_full()
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .text_sm()
                    .hover(|this| this.bg(colors.sidebar_accent))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_theme(theme::ThemeChoice::System, window, cx);
                        this.theme_picker_open = false;
                        cx.notify();
                    }))
                    .child(tr("跟随系统"))
                    .when(system_selected, |this| {
                        this.child(
                            Icon::new(AssetIcon::Check)
                                .with_size(px(14.))
                                .text_color(colors.foreground),
                        )
                    }),
            );
            rows = rows.child(div().w_full().h(px(1.)).bg(colors.border));
        }

        let mut any_theme = false;
        for named in theme::registry() {
            let name = named.name.clone();
            if !query.is_empty() && !name.to_lowercase().contains(&query) {
                continue;
            }
            any_theme = true;
            let selected = !system_selected && name == active_name;
            let click_name = name.clone();
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("theme-picker-{name}")))
                    .h(px(30.))
                    .w_full()
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .text_sm()
                    .font_family(mono.clone())
                    .when(selected, |this| this.bg(colors.sidebar_accent))
                    .hover(|this| this.bg(colors.sidebar_accent))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_theme_named(&click_name, window, cx);
                        this.theme_picker_open = false;
                        cx.notify();
                    }))
                    .child(name.clone())
                    .when(selected, |this| {
                        this.child(
                            Icon::new(AssetIcon::Check)
                                .with_size(px(14.))
                                .text_color(colors.foreground),
                        )
                    }),
            );
        }
        if !any_theme && !system_visible {
            rows = rows.child(
                div()
                    .w_full()
                    .px_3()
                    .py_4()
                    .text_sm()
                    .text_color(colors.muted_foreground)
                    .child(tr("没有匹配的主题")),
            );
        }

        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.theme_picker_open = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(gpui_kit::relative(0.14))
                    .flex()
                    .justify_center()
                    .child(v_flex()
                    .w(px(400.))
                    .h(px(520.))
                    .occlude()
                    // `popover_style` owns the card surface and the hairline
                    // edge that keeps it legible over the data behind it; the
                    // picker keeps the window's taller corner. An opaque theme
                    // keeps its own window plane, as before.
                    .popover_style(cx)
                    .when(cx.theme().popover.a >= 1.0, |this| {
                        this.bg(colors.background)
                    })
                    .text_color(colors.foreground)
                    .rounded(px(ui::tokens::WINDOW_RADIUS))
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .h_9()
                            .flex_none()
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_2()
                            .border_b_1()
                            .border_color(colors.border)
                            .child(
                                Icon::new(AssetIcon::Search)
                                    .with_size(px(16.))
                                    .text_color(colors.muted_foreground),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&self.theme_search)
                                        .appearance(false)
                                        .bordered(false)
                                        .text_sm()
                                        .cleanable(false),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .id("theme-picker-list")
                            .w_full()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(rows),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .h(px(40.))
                            .flex_none()
                            .px_2()
                            .items_center()
                            .justify_between()
                            .border_t_1()
                            .border_color(colors.border)
                            .child(
                                Button::new("theme-docs")
                                    .ghost()
                                    .small()
                                    .label(tr("查看主题文档"))
                                    .on_click(|_, _, cx| {
                                        cx.open_url("https://github.com/Cenuon/omdb")
                                    }),
                            )
                            .child(
                                Button::new("theme-install")
                                    .ghost()
                                    .small()
                                    .label(tr("安装主题"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.install_theme(window, cx)
                                    })),
                            ),
                    )),
            )
    }
}
