use crate::*;
use gpui_kit::component::input::Editor;
use gpui_kit::component::tab::{Tab as NativeTab, TabBar};

impl Omdb {
    fn query_crumb_content(
        label: String,
        glyph: Option<gpui_kit::AnyElement>,
        colors: gpui_kit::component::ThemeColor,
    ) -> gpui_kit::AnyElement {
        h_flex()
            .gap_1()
            .items_center()
            .children(glyph)
            .child(div().max_w(px(160.)).truncate().child(label))
            .child(
                Icon::new(IconName::ChevronDown)
                    .with_size(px(16.))
                    .text_color(colors.muted_foreground),
            )
            .into_any_element()
    }

    pub(crate) fn query_pane(
        &self,
        _tab: &Option<Tab>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // The offers follow the live state: tables this session has listed,
        // columns already fetched for the active query, and the columns in
        // front. Rebuilt only when one of those sets (or the query) changes.
        let active_query_hash = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            self.active_query
                .and_then(|index| self.queries.get(index))
                .map(|query| query.key.as_str())
                .unwrap_or_default()
                .hash(&mut hasher);
            hasher.finish()
        };
        let signature = (
            self.tables.values().map(Vec::len).sum::<usize>(),
            self.columns.len(),
            self.table_columns.len(),
            active_query_hash,
        );
        if self.sql_suggestions_signature.get() != signature {
            self.sql_suggestions_signature.set(signature);
            *self.sql_suggestions.borrow_mut() = self.sql_suggestion_items(cx);
        }
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let query_fonts = crate::fonts::active(cx);
        let (connection_id, database, _table) = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .map(|query| {
                (
                    query.connection_id.clone(),
                    query.database.clone(),
                    query.table.clone(),
                )
            })
            .unwrap_or_default();
        let connection_name = self
            .connections
            .iter()
            .find(|item| item.id == connection_id)
            .map(|item| item.name.clone())
            .unwrap_or_else(|| tr("未连接").to_string());
        let databases = self
            .databases
            .get(&connection_id)
            .cloned()
            .unwrap_or_default();
        let weak = cx.entity().downgrade();
        let editor = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .map(|query| query.editor.clone());
        let running = self.loading && self.running_query.is_some();
        let query_bounds = self.query_bounds.clone();
        let query_split = self.query_split;

        let connection_menu = Button::new("query-connection-trigger")
            .ghost()
            .with_size(ui::tokens::CONTROL_SIZE)
            .h_8()
            .px_2()
            .rounded(px(ui::tokens::CONTROL_RADIUS))
            .child(Self::query_crumb_content(
                connection_name.clone(),
                Some(ui::icons::database(true, 16.).into_any_element()),
                colors,
            ))
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, {
                let weak = weak.clone();
                let connections = self.connections.clone();
                let selected_id = connection_id.clone();
                move |menu, _, cx| {
                    let mut menu = app_menu(menu, cx);
                    if connections.is_empty() {
                        menu = menu.item(PopupMenuItem::new(tr("暂无连接")).disabled(true));
                    }
                    for connection in &connections {
                        let id = connection.id.clone();
                        let selected = id == selected_id;
                        let weak = weak.clone();
                        menu = menu.item(
                            PopupMenuItem::new(connection.name.clone())
                                .checked(selected)
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.set_query_connection(&id, cx)
                                    });
                                }),
                        );
                    }
                    menu
                }
            });

        let database_menu = Button::new("query-database-trigger")
            .ghost()
            .with_size(ui::tokens::CONTROL_SIZE)
            .h_8()
            .px_2()
            .rounded(px(1.))
            .child(Self::query_crumb_content(
                if database.is_empty() {
                    tr("选择数据库").to_string()
                } else {
                    database.clone()
                },
                None,
                colors,
            ))
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, {
                let weak = weak.clone();
                let databases = databases.clone();
                let selected = database.clone();
                move |menu, _, cx| {
                    let mut menu = app_menu(menu, cx);
                    if databases.is_empty() {
                        menu = menu.item(PopupMenuItem::new(tr("暂无数据库")).disabled(true));
                    }
                    for name in &databases {
                        let value = name.clone();
                        let weak = weak.clone();
                        menu = menu.item(
                            PopupMenuItem::new(value.clone())
                                .checked(value == selected)
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.set_query_database(&value, cx)
                                    });
                                }),
                        );
                    }
                    menu
                }
            });

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .on_prepaint(move |bounds, _, _| query_bounds.set(bounds))
            // connection, database and table pickers, then the actions
            .child(
                h_flex()
                    .h_9()
                    .flex_none()
                    .px_2()
                    .gap_1()
                    .items_center()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(connection_menu)
                    .child(
                        // The separator needs room for its own glyph: at a
                        // two-pixel box the slash was clipped into a line.
                        div()
                            .px(px(4.))
                            .text_xs()
                            .text_color(muted.opacity(0.55))
                            .child("/"),
                    )
                    .child(database_menu)
                    .child(div().flex_1())
                    .child(
                        ui::button::icon_button(
                            "format-sql",
                            Icon::new(AssetIcon::Wand)
                                .with_size(px(16.))
                                .text_color(muted)
                                .into_any_element(),
                            colors,
                            cx.listener(|this, _, window, cx| this.format_query_sql(window, cx)),
                        )
                        .omdb_tooltip(tr("格式化 SQL")),
                    )
                    .child(ui::tooltip::tipped(
                        "explain-query",
                        tr("执行计划"),
                        ui::button::icon_button(
                            "explain-query-button",
                            Icon::new(AssetIcon::Workflow)
                                .with_size(px(16.))
                                .text_color(muted)
                                .into_any_element(),
                            colors,
                            cx.listener(|this, _, window, cx| this.explain_query(window, cx)),
                        ),
                    ))
                    .child(ui::tooltip::tipped(
                        "run-query",
                        tr("运行"),
                        ui::button::icon_button(
                            "run-query-button",
                            Icon::new(AssetIcon::Play)
                                .with_size(px(16.))
                                .text_color(muted)
                                .into_any_element(),
                            colors,
                            cx.listener(|this, _, window, cx| this.run_query(window, cx)),
                        ),
                    ))
                    .child(
                        ui::button::action_button(
                            "query-stop",
                            div()
                                .w(gpui_kit::rems(1.))
                                .h(gpui_kit::rems(1.))
                                .rounded(px(ui::tokens::CONTROL_RADIUS))
                                .bg(if running { colors.foreground } else { muted })
                                .into_any_element(),
                            running,
                            colors,
                            cx.listener(|this, _, _, cx| this.stop_query(cx)),
                        )
                        .omdb_tooltip(tr("停止查询")),
                    ),
            )
            // editor: the library's SQL editor on the toned-down plane. The
            // component owns the gutter, current line, selection, IME and the
            // completion popup; the outer padding only sets it off the pane edge.
            .child(
                v_flex()
                    .relative()
                    .h(gpui_kit::relative(query_split))
                    .flex_none()
                    .min_h_0()
                    .bg(crate::theme::editor_plane())
                    .p_2()
                    .child(match editor {
                        Some(state) => div()
                            .h(gpui_kit::relative(1.))
                            .w_full()
                            .child(
                                Editor::new(&state)
                                    .appearance(false)
                                    .bordered(false)
                                    .h(gpui_kit::relative(1.))
                                    .font_family(query_fonts.query_family.clone())
                                    .text_size(px(query_fonts.query_text_size()))
                                    .line_height(px(query_fonts.query_line_height()))
                                    .aria_label(tr("SQL 查询编辑器")),
                            )
                            .into_any_element(),
                        None => div().into_any_element(),
                    }),
            )
            // draggable divider between the editor and the result pane
            .child(
                div()
                    .id("query-split")
                    .relative()
                    .h(px(1.))
                    .w_full()
                    .flex_none()
                    .cursor_row_resize()
                    .bg(colors.border)
                    .occlude()
                    .on_drag(QueryDividerDrag, |drag, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| drag.clone())
                    })
                    .on_drag_move(cx.listener(
                        |this, e: &gpui_kit::DragMoveEvent<QueryDividerDrag>, _, cx| {
                            let bounds = this.query_bounds.get();
                            if bounds.size.height > px(0.) {
                                let ratio = ((e.event.position.y - bounds.origin.y)
                                    / bounds.size.height)
                                    .clamp(0.12, 0.82);
                                this.query_split = ratio;
                                cx.notify();
                            }
                        },
                    ))
                    // The grab area is an overlay: a visible six-pixel gutter
                    // above the result toolbar made that strip read as part of
                    // the toolbar, so it looked taller than the crumb bar.
                    .child(
                        div()
                            .absolute()
                            .top(px(-4.))
                            .bottom(px(-4.))
                            .left_0()
                            .right_0(),
                    ),
            )
            // result toolbar: what the run asks for on the right, one toggle on
            // the left, and the run itself at the far end
            .child(
                h_flex()
                    .h_9()
                    .flex_none()
                    .px_3()
                    .gap_1()
                    .items_center()
                    .border_b_1()
                    .border_color(colors.border)
                    // The three views of a run, kept from the old strip: the
                    // reference has no tabs here, but it has no summary either.
                    .child({
                        let selected = match self.result_tab {
                            ResultTab::Results => 0,
                            ResultTab::Summary => 1,
                            ResultTab::Info => 2,
                        };
                        let app = weak.clone();
                        TabBar::new("query-result-tabs")
                            .underline()
                            .with_size(gpui_kit::component::Size::Medium)
                            .text_sm()
                            .selected_index(selected)
                            .on_click(move |index, _, cx| {
                                let _ = app.update(cx, |this, cx| {
                                    this.result_tab = match *index {
                                        0 => ResultTab::Results,
                                        1 => ResultTab::Summary,
                                        _ => ResultTab::Info,
                                    };
                                    cx.notify();
                                });
                            })
                            .child(NativeTab::new().label(tr("结果")))
                            .child(NativeTab::new().label(tr("摘要")))
                            .child(NativeTab::new().label(tr("信息")))
                    })
                    .child(div().flex_1())
                    // Export stays: the result is the only copy of what the
                    // statement returned, and this is the same control the
                    // table toolbar uses (same glyph, size and menu).
                    .child(
                        div().id("query-export").omdb_tooltip(tr("导出到文件")).child(
                            ui::button::icon_button_control(
                                Button::new("query-export-button").icon(
                                    ui::icons::name::data_out()
                                        .with_size(px(16.))
                                        .text_color(colors.foreground),
                                ),
                                cx,
                                colors,
                            )
                            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, {
                                let weak = weak.clone();
                                move |menu, _, cx| {
                                    let mut menu = app_menu(menu, cx);
                                    for format in ExportFormat::ALL {
                                        let weak = weak.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new(format.label()).on_click(
                                                move |_, _, cx| {
                                                    let _ = weak.update(cx, |this, cx| {
                                                        this.export_query(format, cx)
                                                    });
                                                },
                                            ),
                                        );
                                    }
                                    menu
                                }
                            }),
                        ),
                    ),
            )
            // result body
            .child(match self.result_tab {
                ResultTab::Results => match self.grid.clone() {
                    Some(grid) => div()
                        .flex_1()
                        .min_h_0()
                        .child(self.table_frame(&grid, colors, cx))
                        .into_any_element(),
                    // A first run has no grid to keep on screen; say it is
                    // running instead of showing the empty-editor hint.
                    None if running => {
                        Self::loading_state(tr("正在执行查询…"), colors).into_any_element()
                    }
                    None => v_flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .child(match &self.error {
                            Some(message) => div()
                                .text_xs()
                                .text_color(crate::theme::danger_ink())
                                .child(message.clone()),
                            // The reference's hint: the key, then what it does.
                            None => h_flex()
                                .gap(px(10.))
                                .items_center()
                                .text_xs()
                                .text_color(muted)
                                .child(
                                    div()
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(1.))
                                        .border_1()
                                        .border_color(colors.border)
                                        .text_xs()
                                        .child("⌘↵"),
                                )
                                .child(tr("运行选中的语句，或光标所在的语句")),
                        })
                        .into_any_element(),
                },
                ResultTab::Summary => self.query_summary_panel(cx).into_any_element(),
                ResultTab::Info => self.query_info_panel(cx).into_any_element(),
            })
        // No status bar of its own: the window's status bar already carries
        // the pager and the timings, and two identical strips at the bottom
        // read as a rendering fault.
    }
}
