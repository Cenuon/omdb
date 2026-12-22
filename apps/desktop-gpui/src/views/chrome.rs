use crate::*;
use gpui_kit::component::FocusableExt as _;

impl Omdb {
    pub(crate) fn tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        h_flex()
            .h_9()
            .flex_none()
            .w_full()
            .min_w_0()
            .items_center()
            .gap_1()
            .pl_2()
            .pr(px(ui::tokens::RAIL_WIDTH))
            .border_b_1()
            .border_color(colors.border)
            .child(
                h_flex()
                    .id("tab-scroll")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .gap_1()
                    .overflow_x_scroll()
                    .track_scroll(&self.tab_scroll)
                    .children(self.tabs.iter().enumerate().map(|(index, item)| {
                        let is_active = Some(index) == self.active && !self.show_query;
                        let title = item.title.clone();
                        let close_index = index;
                        let icon = match item.kind {
                            TabKind::Table => {
                                crate::ui::icons::table(is_active, 16.).into_any_element()
                            }
                            TabKind::Database => {
                                // Inactive database tabs take the same gray as
                                // the tree's collapsed databases; only the tab
                                // in front carries the active blue.
                                crate::ui::icons::database(is_active, 16.).into_any_element()
                            }
                            TabKind::Keymap => Icon::new(AssetIcon::KeyRound)
                                .with_size(px(16.))
                                .text_color(if is_active {
                                    colors.blue
                                } else {
                                    colors.muted_foreground
                                })
                                .into_any_element(),
                            TabKind::McpHistory | TabKind::QueryHistory => {
                                crate::ui::icons::lucide(icondata_lu::LuHistory, 16.)
                                    .text_color(if is_active {
                                        colors.blue
                                    } else {
                                        colors.muted_foreground
                                    })
                                    .into_any_element()
                            }
                            TabKind::SchemaSync => {
                                crate::ui::icons::lucide(icondata_lu::LuArrowDownUp, 16.)
                                    .text_color(if is_active {
                                        colors.blue
                                    } else {
                                        colors.muted_foreground
                                    })
                                    .into_any_element()
                            }
                            TabKind::DataSync => {
                                crate::ui::icons::lucide(icondata_lu::LuArrowLeftRight, 16.)
                                    .text_color(if is_active {
                                        colors.blue
                                    } else {
                                        colors.muted_foreground
                                    })
                                    .into_any_element()
                            }
                            TabKind::ErDiagram => Icon::new(AssetIcon::Workflow)
                                .with_size(px(16.))
                                .text_color(if is_active {
                                    colors.blue
                                } else {
                                    colors.muted_foreground
                                })
                                .into_any_element(),
                            TabKind::Redis => crate::ui::icons::engine("redis", 16., is_active)
                                .unwrap_or_else(|| {
                                    Icon::new(AssetIcon::Database)
                                        .with_size(px(16.))
                                        .text_color(if is_active {
                                            colors.blue
                                        } else {
                                            colors.muted_foreground
                                        })
                                })
                                .into_any_element(),
                            TabKind::TableDesigner => Icon::new(AssetIcon::TableProperties)
                                .with_size(px(16.))
                                .text_color(if is_active {
                                    colors.blue
                                } else {
                                    colors.muted_foreground
                                })
                                .into_any_element(),
                            TabKind::UserAdmin => Icon::new(AssetIcon::UserGroup)
                                .with_size(px(16.))
                                .text_color(if is_active {
                                    // `accent` is the library's hover wash in
                                    // this palette, not the accent ink; the
                                    // theme's accent is pushed as `blue`.
                                    colors.blue
                                } else {
                                    colors.muted_foreground
                                })
                                .into_any_element(),
                        };
                        let connection = self
                            .connections
                            .iter()
                            .find(|connection| connection.id == item.connection_id);
                        let tint = connection.and_then(|connection| {
                            connection.color().and_then(connection_color_value)
                        });
                        let production = connection.is_some_and(|connection| {
                            connection.is_production_database(&item.database)
                        });
                        let read_only = connection.is_some_and(Connection::is_read_only);
                        let dirty = self.is_table_tab_dirty(index, cx);
                        self.tab_chip(
                            format!("tab-{}", item.key),
                            icon,
                            title,
                            is_active,
                            Some(CloseTarget::Table(close_index)),
                            tint,
                            dirty,
                            production,
                            read_only,
                            colors,
                            cx,
                        )
                    }))
                    .children(self.queries.iter().enumerate().map(|(index, query)| {
                        let is_active = self.show_query && self.active_query == Some(index);
                        let connection = self
                            .connections
                            .iter()
                            .find(|connection| connection.id == query.connection_id);
                        let tint = connection.and_then(|connection| {
                            connection.color().and_then(connection_color_value)
                        });
                        let production = connection.is_some_and(|connection| {
                            connection.is_production_database(&query.database)
                        });
                        let read_only = connection.is_some_and(Connection::is_read_only);
                        let dirty = self.is_query_tab_dirty(index, cx);
                        self.tab_chip(
                            format!("tab-{}", query.key),
                            crate::ui::icons::query(is_active, 16.),
                            query.title.clone(),
                            is_active,
                            Some(CloseTarget::Query(index)),
                            tint,
                            dirty,
                            production,
                            read_only,
                            colors,
                            cx,
                        )
                    }))
                    // the empty strip after the tabs drags the window, like a titlebar
                    .child(
                        div()
                            .id("titlebar-drag")
                            .flex_1()
                            .h_full()
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.start_window_move()
                            }),
                    ),
            )
            .when(!self.show_query && self.active.is_some(), |this| {
                let show_props = self
                    .active
                    .and_then(|index| self.tabs.get(index))
                    .is_some_and(|tab| tab.kind == TabKind::Table);
                if show_props {
                    this.child(
                        ui::button::icon_button(
                            "props-toggle-top",
                            Self::props_glyph(self.props_open, colors.muted_foreground)
                                .into_any_element(),
                            colors,
                            cx.listener(|this, _, window, cx| this.toggle_props(window, cx)),
                        )
                        .omdb_tooltip(if self.props_open {
                            tr("隐藏属性")
                        } else {
                            tr("显示属性")
                        }),
                    )
                } else {
                    this
                }
            })
    }

    pub(crate) fn main_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let tab = self.active.and_then(|index| self.tabs.get(index)).cloned();
        let is_database_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::Database);
        let is_user_admin_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::UserAdmin);
        let is_keymap_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::Keymap);
        let is_mcp_history_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::McpHistory);
        let is_query_history_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::QueryHistory);
        let is_schema_sync_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::SchemaSync);
        let is_data_sync_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::DataSync);
        let is_er_diagram_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::ErDiagram);
        let is_redis_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::Redis);
        let is_table_designer_tab = tab
            .as_ref()
            .is_some_and(|tab| tab.kind == TabKind::TableDesigner);

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let Some(grid) = this.grid.clone() else {
                        return;
                    };
                    let editor = grid
                        .read(cx)
                        .delegate()
                        .editing
                        .as_ref()
                        .map(|edit| edit.editor.clone());
                    match editor {
                        Some(CellEditor::Text(input)) => {
                            this.finish_edit(&grid, &input, cx);
                        }
                        Some(_) => {
                            grid.update(cx, |table, cx| {
                                table.delegate_mut().editing = None;
                                cx.notify();
                            });
                            cx.notify();
                        }
                        None => {}
                    }
                }),
            )
            // filter bar for table tabs; the query page has its own toolbar
            .when(
                !self.show_query
                    && self.filters_visible
                    && !is_database_tab
                    && !is_user_admin_tab
                    && !is_keymap_tab
                    && !is_mcp_history_tab
                    && !is_query_history_tab
                    && !is_schema_sync_tab
                    && !is_data_sync_tab
                    && !is_er_diagram_tab
                    && !is_redis_tab
                    && !is_table_designer_tab
                    && tab.is_some(),
                |this| this.child(self.table_filter_bar(cx)),
            )
            // body
            .child(if self.show_query {
                self.query_pane(&tab, cx).into_any_element()
            } else if is_user_admin_tab {
                match &tab {
                    Some(tab) => self.user_admin_pane(tab, cx),
                    None => div().into_any_element(),
                }
            } else if is_keymap_tab {
                match &tab {
                    Some(tab) => self.keymap_pane(tab, cx),
                    None => div().into_any_element(),
                }
            } else if is_mcp_history_tab {
                match &tab {
                    Some(tab) => self.mcp_history_pane(tab, cx),
                    None => div().into_any_element(),
                }
            } else if is_query_history_tab {
                match &tab {
                    Some(tab) => self.query_history_pane(tab, cx),
                    None => div().into_any_element(),
                }
            } else if is_schema_sync_tab {
                match &tab {
                    Some(tab) => self.schema_sync_pane(tab, cx),
                    None => div().into_any_element(),
                }
            } else if is_data_sync_tab {
                match &tab {
                    Some(tab) => self.data_sync_pane(tab, cx),
                    None => div().into_any_element(),
                }
            } else if is_er_diagram_tab {
                match &tab {
                    Some(tab) => self.er_diagram_pane(tab, cx),
                    None => div().into_any_element(),
                }
            } else if is_redis_tab {
                match &tab {
                    Some(tab) => self.redis_pane(tab, cx),
                    None => div().into_any_element(),
                }
            } else if is_table_designer_tab {
                match &tab {
                    Some(tab) => self.table_designer_pane(tab, cx),
                    None => div().into_any_element(),
                }
            } else if is_database_tab {
                match &tab {
                    Some(tab) => self.database_pane(tab, cx).into_any_element(),
                    None => div().into_any_element(),
                }
            } else {
                match &tab {
                    None => Self::empty_state(
                        tr("选择一张表"),
                        match &self.error {
                            Some(message) => format!("{message}"),
                            None => tr("展开左侧连接和库，点表名打开").to_string(),
                        },
                        colors,
                    )
                    .into_any_element(),
                    Some(_) if self.loading => {
                        Self::loading_state(tr("正在加载表数据…"), colors).into_any_element()
                    }
                    Some(_) if self.columns.is_empty() && self.rows.is_empty() => match &self.error
                    {
                        Some(message) => Self::empty_state(tr("查询失败"), message.clone(), colors),
                        None => {
                            Self::empty_state(tr("这张表是空的"), tr("再选一张表看看").to_string(), colors)
                        }
                    }
                    .into_any_element(),
                    Some(_) => match self.grid.clone() {
                        Some(grid) => div()
                            .flex_1()
                            .min_h_0()
                            .child(self.table_frame(&grid, colors, cx))
                            .into_any_element(),
                        None => match &self.error {
                            Some(message) => Self::empty_state(tr("查询失败"), message.clone(), colors),
                            None => Self::empty_state(
                                tr("这张表是空的"),
                                tr("再选一张表看看").to_string(),
                                colors,
                            ),
                        }
                        .into_any_element(),
                    },
                }
            })
    }

    pub(crate) fn user_admin_pane(
        &self,
        tab: &Tab,
        _cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match self.user_admin_tabs.get(&tab.key) {
            Some(view) => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(view.clone())
                .into_any_element(),
            None => div().into_any_element(),
        }
    }

    pub(crate) fn query_summary_panel(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let query_fonts = crate::fonts::active(cx);
        let mono = query_fonts.query_family.clone();
        let Some(info) = &self.query_info else {
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(muted)
                .child(tr("运行查询查看摘要"))
                .into_any_element();
        };
        let (status, status_color): (&str, Hsla) = match info.status {
            QueryStatus::Running => (tr("执行中"), colors.primary),
            QueryStatus::Success => (tr("成功"), colors.success),
            QueryStatus::Failed => (tr("失败"), colors.danger),
            QueryStatus::Cancelled => (tr("已取消"), muted),
        };
        let card = |label: &'static str, value: String| {
            v_flex()
                .flex_1()
                .p_3()
                .gap_1()
                .rounded(px(1.))
                .border_1()
                .border_color(colors.border)
                .bg(colors.secondary.opacity(0.35))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                )
                .child(div().text_xs().text_color(muted).child(label))
        };
        let detail = |label: &'static str, value: String, color: Hsla| {
            h_flex()
                .justify_between()
                .items_start()
                .py_1()
                .border_b_1()
                .border_color(colors.border.opacity(0.6))
                .child(div().text_xs().text_color(muted).child(label))
                .child(
                    div()
                        .max_w(px(520.))
                        .text_right()
                        .font_family(mono.clone())
                        .text_xs()
                        .text_color(color)
                        .child(value),
                )
        };

        let affected_text = reportable_affected_rows(&info.sql, info.affected_rows)
            .map(|rows| rows.to_string())
            .unwrap_or_else(|| tr("未报告").to_string());
        v_flex()
            .id("query-summary")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_4()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("查询摘要")),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(card(tr("返回行数"), info.rows.to_string()))
                    .child(card(tr("受影响行数"), affected_text))
                    .child(card(tr("列数"), info.columns.to_string()))
                    .child(card(
                        tr("耗时"),
                        info.elapsed_ms
                            .map(|ms| format!("{ms} ms"))
                            .unwrap_or_else(|| "—".to_string()),
                    )),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(detail(
                        tr("查询目标"),
                        format!("{} / {} / {}", info.connection, info.database, info.schema),
                        colors.foreground,
                    ))
                    .child(detail(tr("状态"), status.to_string(), status_color))
                    .when(info.truncated, |this| {
                        this.child(detail(
                            tr("结果已截断"),
                            trf(
                                "结果已截断（上限 {limit} 行）",
                                &[("limit", self.query_limit.to_string())],
                            ),
                            colors.warning,
                        ))
                    }),
            )
            .when(!info.messages.is_empty(), |this| {
                this.child(
                    v_flex()
                        .gap_1()
                        .p_3()
                        .rounded(px(1.))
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
                        .child(crate::views::common::query_messages_list(&info.messages, colors)),
                )
            })
            .when_some(info.error.clone(), |this, error| {
                this.child(
                    div()
                        .p_3()
                        .rounded(px(1.))
                        .border_1()
                        .border_color(colors.danger.opacity(0.35))
                        .bg(colors.danger.opacity(0.06))
                        .text_xs()
                        .text_color(colors.danger)
                        .child(error),
                )
            })
            .into_any_element()
    }

    pub(crate) fn query_info_panel(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let query_fonts = crate::fonts::active(cx);
        let mono = query_fonts.query_family.clone();
        let Some(info) = &self.query_info else {
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(muted)
                .child(tr("运行查询查看信息"))
                .into_any_element();
        };
        let (status, status_color): (&str, Hsla) = match info.status {
            QueryStatus::Running => (tr("执行中"), colors.primary),
            QueryStatus::Success => (tr("成功"), colors.success),
            QueryStatus::Failed => (tr("失败"), colors.danger),
            QueryStatus::Cancelled => (tr("已取消"), muted),
        };
        let _detail = |label: &'static str, value: String, color: Hsla| {
            h_flex()
                .justify_between()
                .items_start()
                .py_1()
                .border_b_1()
                .border_color(colors.border.opacity(0.6))
                .child(div().text_xs().text_color(muted).child(label))
                .child(
                    div()
                        .max_w(px(560.))
                        .text_right()
                        .font_family(mono.clone())
                        .text_xs()
                        .text_color(color)
                        .child(value),
                )
        };

        v_flex()
            .id("query-info")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(status_color)
                            .child(status),
                    )
                    .child(div().text_color(colors.border).child("·"))
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_color(colors.foreground)
                            .child(format!(
                                "{} / {} / {}",
                                info.connection, info.database, info.schema
                            )),
                    )
                    .child(div().text_color(colors.border).child("·"))
                    .child(
                        div().text_color(muted).child(
                            info.elapsed_ms
                                .map(|ms| format!("{ms} ms"))
                                .unwrap_or_else(|| "—".to_string()),
                        ),
                    )
                    .child(div().text_color(colors.border).child("·"))
                    .child(
                        div()
                            .text_color(muted)
                            .child(trf("{} 行 / {} 列", &[("", info.rows.to_string()), ("", info.columns.to_string())])),
                    )
                    .child(div().text_color(colors.border).child("·"))
                    .child(
                        div().text_color(muted).child(format!(
                            "{}: {}",
                            tr("受影响行数"),
                            reportable_affected_rows(&info.sql, info.affected_rows)
                                .map(|rows| rows.to_string())
                                .unwrap_or_else(|| tr("未报告").to_string())
                        )),
                    )
                    .when(info.truncated, |this| {
                        this.child(ui::controls::status_tag(
                            trf(
                                "结果已截断（上限 {limit} 行）",
                                &[("limit", self.query_limit.to_string())],
                            ),
                            colors.warning,
                            colors,
                        ))
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(muted)
                    .child(tr("执行的 SQL")),
            )
            .child(
                div()
                    .id("query-info-sql")
                    .w_full()
                    .min_w_0()
                    .p_3()
                    .rounded(px(1.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.secondary.opacity(0.3))
                    .overflow_x_scroll()
                    .font_family(mono)
                    .text_size(px(query_fonts.query_text_size()))
                    .line_height(px(query_fonts.query_line_height()))
                    .text_color(colors.foreground)
                    .child(info.sql.clone()),
            )
            .when(!info.messages.is_empty(), |this| {
                this.child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .p_3()
                        .rounded(px(1.))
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
                        .child(crate::views::common::query_messages_list(&info.messages, colors)),
                )
            })
            .when_some(info.error.clone(), |this, error| {
                this.child(
                    div()
                        .p_3()
                        .rounded(px(1.))
                        .border_1()
                        .border_color(colors.danger.opacity(0.35))
                        .bg(colors.danger.opacity(0.06))
                        .text_xs()
                        .text_color(colors.danger)
                        .child(error),
                )
            })
            .into_any_element()
    }

    /// One tab in the strip: icon, title, optional close button.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn tab_chip(
        &self,
        id: String,
        icon: gpui_kit::AnyElement,
        title: String,
        is_active: bool,
        close: Option<CloseTarget>,
        tint: Option<Hsla>,
        dirty: bool,
        production: bool,
        read_only: bool,
        colors: gpui_kit::component::ThemeColor,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let muted = colors.muted_foreground;
        let weak = cx.entity().downgrade();
        // Closing commands only mean something while there is a tab for them
        // to act on. The counts come from the same render as the chip, so a
        // tab strip that just changed cannot leave a stale command enabled.
        let tab_total = self.tabs.len() + self.queries.len();
        let has_others = tab_total > 1;
        let has_right = match close {
            Some(CloseTarget::Table(index)) => {
                index + 1 < self.tabs.len() || !self.queries.is_empty()
            }
            Some(CloseTarget::Query(index)) => index + 1 < self.queries.len(),
            None => false,
        };
        // The colour marks the tab in front; tabs behind it stay plain and
        // muted, so the eye lands on the one that is open.
        let foreground = if is_active {
            colors.foreground
        } else {
            muted
        };
        let label_variant = gpui_kit::component::button::ButtonCustomVariant::new(cx)
            .color(gpui_kit::transparent_black())
            .foreground(foreground)
            .hover(if is_active {
                gpui_kit::transparent_black()
            } else {
                colors.sidebar_accent
            })
            .active(colors.sidebar_accent)
            .shadow(false);
        let label = Button::new(SharedString::from(format!("tab-label-{id}")))
            .custom(label_variant)
            // A tab is not a form control: clicking it must not paint the
            // keyboard focus ring around the label.
            .focus_ring(false)
            .h_7()
            .px_2()
            .gap_1()
            .text_sm()
            .child(icon)
            .child(
                h_flex()
                    .gap(px(4.))
                    .items_center()
                    .min_w_0()
                    .child(
                        div()
                            .debug_selector({
                                let id = id.clone();
                                move || format!("tab-label-{id}")
                            })
                            .max_w(px(180.))
                            .truncate()
                            .child(title),
                    )
                    .when(production, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.danger)
                                .child("PROD"),
                        )
                    })
                    .when(read_only, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.warning)
                                .child(tr("只读")),
                        )
                    }),
            )
            .on_key_down(|event, window, cx| match event.keystroke.key.as_str() {
                "left" => window.focus_prev(cx),
                "right" => window.focus_next(cx),
                _ => {}
            })
            .on_click(cx.listener(move |this, _, window, cx| match close {
                Some(CloseTarget::Table(index)) => {
                    this.activate_table_tab(index, window, cx);
                }
                Some(CloseTarget::Query(index)) => {
                    this.activate_query_tab(index, window, cx);
                }
                None => {
                    this.close_query_menus();
                    this.show_query = true;
                    this.focus_workspace(window, cx);
                    cx.notify();
                }
            }));
        let mut chip = h_flex()
            .id(SharedString::from(id.clone()))
            .h_7()
            .gap_1()
            .items_center()
            .rounded(px(1.))
            .text_sm()
            // The tab in front wears its connection's colour: the wash is
            // what marks the open tab, and it sits a step past the sidebar
            // rows' effective 10%. A connection without a colour falls back
            // to the theme's active fill.
            .when(is_active, |this| {
                this.when_some(tint, |this, accent| {
                    this.bg(accent.opacity(0.18))
                        .text_color(colors.foreground)
                })
                .when(tint.is_none(), |this| {
                    this.bg(crate::theme::tab_active_fill(cx))
                        .text_color(colors.foreground)
                })
            })
            // The tabs behind it keep the strip's own surface. A connection
            // wash there would put the colour on the wrong tab: an inactive
            // tab is context, not a state of the window.
            .when(!is_active, |this| {
                this.text_color(muted)
                    .hover(|style| style.bg(colors.sidebar_accent))
            })
            .child(label);
        if dirty {
            chip = chip.child(
                div()
                    .flex_none()
                    .w(px(6.))
                    .h(px(6.))
                    .rounded_full()
                    .bg(colors.warning),
            );
        }
        if let Some(target) = close {
            let close_variant = gpui_kit::component::button::ButtonCustomVariant::new(cx)
                .color(gpui_kit::transparent_black())
                .foreground(muted)
                .hover(colors.sidebar_accent)
                .active(colors.sidebar_accent)
                .shadow(false);
            chip = chip.child(
                Button::new(SharedString::from(format!("tab-close-{id}")))
                    .custom(close_variant)
                    .focus_ring(false)
                    .w(gpui_kit::rems(1.375))
                    .h(gpui_kit::rems(1.375))
                    .p_0()
                    .justify_center()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .accessibility_label(tr("关闭标签页"))
                    .child(Icon::new(AssetIcon::X).with_size(px(16.)))
                    .on_key_down(|event, window, cx| match event.keystroke.key.as_str() {
                        "left" => window.focus_prev(cx),
                        "right" => window.focus_next(cx),
                        _ => {}
                    })
                    .on_click(cx.listener(move |this, _, window, cx| match target {
                        CloseTarget::Table(index) => this.close_tab(index, window, cx),
                        CloseTarget::Query(index) => this.close_query(index, window, cx),
                    })),
            );
        }
        chip.context_menu(move |menu, _, cx| {
            let mut menu = app_menu(menu, cx);
            if let Some(target) = close {
                let weak_close = weak.clone();
                menu = menu.item(PopupMenuItem::new(tr("关闭")).on_click(move |_, window, cx| {
                    let _ = weak_close.update(cx, |this, cx| match target {
                        CloseTarget::Table(index) => this.close_tab(index, window, cx),
                        CloseTarget::Query(index) => this.close_query(index, window, cx),
                    });
                }));
                let weak_others = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr("关闭其他选项卡"))
                        .disabled(!has_others)
                        .on_click(move |_, window, cx| {
                            let _ = weak_others
                                .update(cx, |this, cx| this.close_others(target, window, cx));
                        }),
                );
                let weak_right = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(tr("关闭右侧的选项卡"))
                        .disabled(!has_right)
                        .on_click(move |_, window, cx| {
                            let _ = weak_right
                                .update(cx, |this, cx| this.close_right(target, window, cx));
                        }),
                );
            }
            let weak_all = weak.clone();
            menu = menu
                .item(
                    PopupMenuItem::new(tr("全部关闭"))
                        .disabled(tab_total == 0)
                        .on_click(move |_, window, cx| {
                            let _ = weak_all.update(cx, |this, cx| this.close_all_tabs(window, cx));
                        }),
                )
                .separator();
            let weak_move = weak.clone();
            menu = menu.item(
                PopupMenuItem::new(tr("将选项卡移动到新窗口")).on_click(move |_, _, cx| {
                    let Some(target) = close else {
                        return;
                    };
                    let _ = weak_move.update(cx, |this, cx| {
                        this.move_tab_to_new_window(target, cx);
                    });
                }),
            );
            // Only objects that exist in the tree can be revealed. A query
            // tab has no row there, so the command would be a promise the
            // navigation pane cannot keep.
            if let Some(target @ CloseTarget::Table(_)) = close {
                let weak_reveal = weak.clone();
                menu = menu.separator().item(
                    PopupMenuItem::new(tr("在导航窗格中显示")).on_click(move |_, window, cx| {
                        let _ = weak_reveal
                            .update(cx, |this, cx| this.reveal_in_tree(target, window, cx));
                    }),
                );
            }
            menu
        })
    }
}
