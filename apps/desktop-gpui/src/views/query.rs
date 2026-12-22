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
        let selected_connection = self
            .connections
            .iter()
            .find(|item| item.id == connection_id);
        let connection_name = selected_connection
            .map(|item| item.name.clone())
            .unwrap_or_else(|| tr("未连接").to_string());
        let show_production = selected_connection
            .is_some_and(|connection| connection.is_production_database(&database));
        let read_only = selected_connection.is_some_and(Connection::is_read_only);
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
                    .when(show_production, |this| {
                        this.child(ui::controls::status_tag("PROD", colors.danger, colors))
                    })
                    .when(read_only, |this| {
                        this.child(ui::controls::status_tag(tr("只读"), colors.warning, colors))
                    })
                    .child(div().flex_1())
                    .child(ui::tooltip::tipped(
                        "query-save",
                        self.active_query
                            .and_then(|index| self.queries.get(index))
                            .map(|query| {
                                if query.file_path.is_some() {
                                    tr("保存")
                                } else {
                                    tr("保存 SQL 文件…")
                                }
                            })
                            .unwrap_or(tr("保存")),
                        ui::button::icon_button(
                            "query-save-button",
                            Icon::new(AssetIcon::Save)
                                .with_size(px(16.))
                                .text_color(muted)
                                .into_any_element(),
                            colors,
                            cx.listener(|this, _, window, cx| {
                                this.save_active_context(window, cx)
                            }),
                        ),
                    ))
                    .child(ui::tooltip::tipped(
                        "query-history",
                        tr("历史记录"),
                        ui::button::icon_button(
                            "query-history-button",
                            crate::ui::icons::lucide(icondata_lu::LuHistory, 16.)
                                .text_color(muted)
                                .into_any_element(),
                            colors,
                            cx.listener(|this, _, window, cx| {
                                this.open_query_history_tab(window, cx)
                            }),
                        ),
                    ))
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
            // Multi-statement runs show one compact selector per statement.
            // Single-statement runs keep the exact pre-existing layout.
            .when(self.query_results.len() > 1, |this| {
                this.child(self.query_result_selector(colors, cx))
            })
            // result body
            .child(match self.result_tab {
                ResultTab::Results => {
                    let successful_no_result = self
                        .query_info
                        .as_ref()
                        .is_some_and(|info| info.status == QueryStatus::Success)
                        && self.columns.is_empty();
                    if successful_no_result {
                        // DML / DDL returns no columns. Show the execution
                        // result card instead of an empty grid or the
                        // empty-editor hint.
                        self.query_execution_result_card(colors, cx).into_any_element()
                    } else {
                        match self.grid.clone() {
                            Some(grid) => v_flex()
                                .flex_1()
                                .min_h_0()
                                .when(self.query_truncated, |this| {
                                    this.child(self.query_truncated_banner(colors))
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .child(self.table_frame(&grid, colors, cx)),
                                )
                                .into_any_element(),
                            // A first run has no grid to keep on screen; say it
                            // is running instead of showing the empty-editor hint.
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
                        }
                    }
                }
                ResultTab::Summary => self.query_summary_panel(cx).into_any_element(),
                ResultTab::Info => self.query_info_panel(cx).into_any_element(),
            })
        // No status bar of its own: the window's status bar already carries
        // the pager and the timings, and two identical strips at the bottom
        // read as a rendering fault.
    }

    /// Compact horizontal selector for the result sets of a multi-statement
    /// run: `结果 1`, `结果 2`, ... each with a row / affected / error cue.
    fn query_result_selector(
        &self,
        colors: gpui_kit::component::ThemeColor,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        h_flex()
            .id("query-result-selector")
            .flex_none()
            .w_full()
            .h_8()
            .px_3()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .overflow_x_scroll()
            .children(self.query_results.iter().enumerate().map(|(index, result)| {
                let selected = index == self.query_selected_result;
                let id = SharedString::from(format!(
                    "query-result-tab-{}-{index}",
                    result.statement_index
                ));
                let label = trf("结果 {index}", &[("index", (index + 1).to_string())]);
                let indicator = if result.error.is_some() {
                    div()
                        .text_xs()
                        .text_color(colors.danger)
                        .child(tr("错误"))
                        .into_any_element()
                } else {
                    let text = result
                        .affected_rows
                        .and_then(|rows| {
                            reportable_affected_rows(&result.statement_sql, Some(rows))
                        })
                        .map(|rows| trf("{n} 行受影响", &[("n", rows.to_string())]))
                        .unwrap_or_else(|| {
                            trf("{n} 行", &[("n", result.rows.len().to_string())])
                        });
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(text)
                        .into_any_element()
                };
                let button = if selected {
                    Button::new(id).outline().small()
                } else {
                    Button::new(id).ghost().small()
                };
                let weak = weak.clone();
                button
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| this.select_query_result(index, cx));
                    })
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .child(label),
                            )
                            .child(indicator),
                    )
            }))
    }

    /// Restrained notice shown only when the server reported `truncated`.
    /// Table pagination's `has_more` is unrelated and never rendered here.
    fn query_truncated_banner(
        &self,
        colors: gpui_kit::component::ThemeColor,
    ) -> impl IntoElement {
        h_flex()
            .flex_none()
            .w_full()
            .px_3()
            .py_1()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(colors.warning.opacity(0.35))
            .bg(colors.warning.opacity(0.08))
            .child(
                div()
                    .text_xs()
                    .text_color(colors.warning)
                    .child(trf(
                        "结果已截断（上限 {limit} 行）",
                        &[("limit", self.query_limit.to_string())],
                    )),
            )
    }

    /// Execution result view for a successful statement that returned no
    /// columns (DML / DDL). `/api/query/execute` executes one statement, so the
    /// count is its own single-statement `affected_rows`, never an aggregate.
    fn query_execution_result_card(
        &self,
        colors: gpui_kit::component::ThemeColor,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let muted = colors.muted_foreground;
        let mono = crate::fonts::active(cx).query_family;
        let Some(info) = &self.query_info else {
            return div().into_any_element();
        };
        let status = match info.status {
            QueryStatus::Running => tr("执行中"),
            QueryStatus::Success => tr("成功"),
            QueryStatus::Failed => tr("失败"),
            QueryStatus::Cancelled => tr("已取消"),
        };
        let status_color = match info.status {
            QueryStatus::Running => colors.primary,
            QueryStatus::Success => colors.success,
            QueryStatus::Failed => colors.danger,
            QueryStatus::Cancelled => muted,
        };
        let affected = reportable_affected_rows(
            &info.sql,
            self.query_affected_rows.or(info.affected_rows),
        );
        let affected_text = affected
            .map(|rows| rows.to_string())
            .unwrap_or_else(|| tr("未报告").to_string());
        let elapsed_text = info
            .elapsed_ms
            .map(|ms| format!("{ms} ms"))
            .unwrap_or_else(|| "—".to_string());
        let target = if info.database.is_empty() {
            info.connection.clone()
        } else {
            format!("{} / {}", info.connection, info.database)
        };
        let card = |label: &str, value: String| {
            v_flex()
                .flex_1()
                .p_3()
                .gap_1()
                .rounded(px(ui::tokens::CONTROL_RADIUS))
                .border_1()
                .border_color(colors.border)
                .bg(colors.secondary.opacity(0.35))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .font_family(mono.clone())
                        .child(value),
                )
                .child(div().text_xs().text_color(muted).child(label.to_string()))
        };
        let messages = &self.query_messages;
        v_flex()
            .id("query-execution-result")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(ui::controls::status_tag(status, status_color, colors))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("执行结果")),
                    )
                    .child(div().text_xs().text_color(muted).child(target))
                    .child(div().text_xs().text_color(muted).child(elapsed_text.clone()))
                    .when(self.query_truncated, |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(colors.warning)
                                .child(trf(
                                    "结果已截断（上限 {limit} 行）",
                                    &[("limit", self.query_limit.to_string())],
                                )),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(card(tr("受影响行数"), affected_text))
                    .child(card(tr("耗时"), elapsed_text))
                    .child(card(
                        tr("返回行数"),
                        info.rows.to_string(),
                    )),
            )
            .when(!messages.is_empty(), |this| {
                this.child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .p_3()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.secondary.opacity(0.25))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(muted)
                                .child(tr("服务器消息")),
                        )
                        .child(crate::views::common::query_messages_list(messages, colors)),
                )
            })
            .into_any_element()
    }
}
