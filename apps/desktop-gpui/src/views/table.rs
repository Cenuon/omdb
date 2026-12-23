use gpui_kit::component::spinner::Spinner;

use crate::*;

impl Omdb {
    pub(crate) fn table_footer(&self, show_query: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let icon_size = px(16.);
        let dirty = self.has_pending_changes();
        let editable = self.edit_target().is_some();
        let running = self.loading && self.running_query.is_some();
        let save_color = if dirty { colors.success } else { muted };
        let cancel_color = if dirty { colors.danger } else { muted };

        // The controls only: their strip moved into the status bar, so nothing
        // here draws a bar of its own.
        h_flex()
            .gap_1()
            .items_center()
            .child(
                ui::button::action_button(
                    "row-add",
                    Icon::new(AssetIcon::Plus)
                        .with_size(icon_size)
                        .text_color(muted)
                        .into_any_element(),
                    editable,
                    colors,
                    cx.listener(|this, _, _, cx| this.add_row(cx)),
                )
                .omdb_tooltip(tr("添加一行")),
            )
            .child(
                ui::button::action_button(
                    "row-remove",
                    Icon::new(AssetIcon::Minus)
                        .with_size(icon_size)
                        .text_color(muted)
                        .into_any_element(),
                    editable,
                    colors,
                    cx.listener(|this, _, _, cx| this.delete_selected_row(cx)),
                )
                .omdb_tooltip(tr("删除选中行")),
            )
            .child(
                ui::button::action_button(
                    "row-save",
                    Icon::new(AssetIcon::Check)
                        .with_size(icon_size)
                        .text_color(save_color)
                        .into_any_element(),
                    dirty,
                    colors,
                    cx.listener(|this, _, window, cx| this.save_pending_edits(window, cx)),
                )
                .omdb_tooltip(tr("提交修改")),
            )
            .child(
                ui::button::action_button(
                    "row-cancel",
                    Icon::new(AssetIcon::X)
                        .with_size(px(16.))
                        .text_color(cancel_color)
                        .into_any_element(),
                    dirty,
                    colors,
                    cx.listener(|this, _, _, cx| this.cancel_pending_edits(cx)),
                )
                .omdb_tooltip(tr("放弃修改")),
            )
            // Reload belongs to the table browser, not to a query result.
            .when(!show_query, |this| {
                this.child(
                    ui::button::icon_button(
                        "table-reload",
                        Icon::new(AssetIcon::RotateCw)
                            .with_size(icon_size)
                            .text_color(muted)
                            .into_any_element(),
                        colors,
                        cx.listener(|this, _, window, cx| this.load_active(window, cx)),
                    )
                    .omdb_tooltip(tr("重新加载")),
                )
            })
            .child(
                ui::button::action_button(
                    "stop-query",
                    div()
                        .w(px(11.))
                        .h(px(11.))
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .bg(if running { colors.foreground } else { muted })
                        .into_any_element(),
                    running,
                    colors,
                    cx.listener(|this, _, _, cx| this.stop_query(cx)),
                )
                .omdb_tooltip(tr("停止查询")),
            )
    }

    /// The pager, drawn at the other end of the status bar from the row actions.
    pub(crate) fn table_pager(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let page = self.table_page;
        // Both surfaces offer a page size: the query's is how many rows the
        // next run asks for, the table's is how many rows this page fetches.
        let current_limit = if self.show_query {
            self.query_limit
        } else {
            self.table_page_size
        };
        let weak = cx.entity().downgrade();
        let show_query = self.show_query;
        let limit = Button::new("pager-limit")
            .ghost()
            .with_size(gpui_kit::component::Size::XSmall)
            .label(if show_query {
                trf("{current_limit} 行/次", &[("current_limit", current_limit.to_string())])
            } else {
                trf("{current_limit} 行/页", &[("current_limit", current_limit.to_string())])
            })
            .icon(
                Icon::new(IconName::ChevronDown)
                    .with_size(px(16.))
                    .text_color(muted),
            )
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = app_menu(menu, cx);
                for value in [100_usize, 500, 1000, 5000] {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(trf("{value} 行", &[("value", value.to_string())])).on_click(
                            move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if show_query {
                                        this.set_query_limit(value, cx);
                                    } else {
                                        this.set_table_page_size(value, window, cx);
                                    }
                                });
                            },
                        ),
                    );
                }
                menu
            })
            .into_any_element();
        let selected_count = self
            .grid
            .as_ref()
            .map(|grid| grid.read(cx).delegate().selected_row_count())
            .unwrap_or(0);
        let total_pages = self
            .table_total_rows
            .map(|total| total_pages_for_rows(total, self.table_page_size).max(page));
        let can_go_last = self.table_has_more && self.active_table_supports_last_page();
        let non_tabular_result = show_query
            && self.columns.is_empty()
            && self
                .query_info
                .as_ref()
                .is_some_and(|info| info.status == QueryStatus::Success);
        let affected_label = non_tabular_result.then(|| {
            let sql = self
                .query_info
                .as_ref()
                .map(|info| info.sql.as_str())
                .unwrap_or("");
            let value = reportable_affected_rows(sql, self.query_affected_rows)
                .map(|rows| rows.to_string())
                .unwrap_or_else(|| tr("未报告").to_string());
            format!("{}: {value}", tr("受影响行数"))
        });
        h_flex()
            .gap_2()
            .items_center()
            .text_xs()
            .text_color(muted)
            .when(selected_count > 1, |this| {
                this.child(div().text_color(colors.primary).child(trf(
                    "已选 {count} 行",
                    &[("count", selected_count.to_string())],
                )))
            })
            .when_some(affected_label, |this, label| {
                this.child(div().child(label))
            })
            .when(!non_tabular_result, |this| {
                this.child(div().child(trf("共 {} 行", &[("", self.rows.len().to_string())])))
            })
            // Query results are one bounded run, not a paged table. Paging
            // here used to reload the active table behind the query result.
            .when(!show_query, |this| {
                let page_label = match total_pages {
                    Some(total) => trf(
                        "第 {page} / {total} 页",
                        &[("page", page.to_string()), ("total", total.to_string())],
                    ),
                    None => trf("第 {page} 页", &[("page", page.to_string())]),
                };
                this.child(div().child(page_label)).child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            ui::button::action_button(
                                "page-first",
                                Icon::new(AssetIcon::ChevronFirst)
                                    .with_size(px(16.))
                                    .text_color(muted)
                                    .into_any_element(),
                                page > 1,
                                colors,
                                cx.listener(|this, _, window, cx| {
                                    this.go_first_page(window, cx);
                                }),
                            )
                            .omdb_tooltip(tr("首页")),
                        )
                        .child(
                            ui::button::action_button(
                                "page-prev",
                                Icon::new(AssetIcon::ChevronLeft)
                                    .with_size(px(16.))
                                    .text_color(muted)
                                    .into_any_element(),
                                page > 1,
                                colors,
                                cx.listener(|this, _, window, cx| {
                                    this.go_prev_page(window, cx);
                                }),
                            )
                            .omdb_tooltip(tr("上一页")),
                        )
                        .child(
                            ui::button::action_button(
                                "page-next",
                                Icon::new(AssetIcon::ChevronRight)
                                    .with_size(px(16.))
                                    .text_color(muted)
                                    .into_any_element(),
                                self.table_has_more,
                                colors,
                                cx.listener(|this, _, window, cx| {
                                    this.go_next_page(window, cx);
                                }),
                            )
                            .omdb_tooltip(tr("下一页")),
                        )
                        .child(
                            ui::button::action_button(
                                "page-last",
                                Icon::new(AssetIcon::ChevronLast)
                                    .with_size(px(16.))
                                    .text_color(muted)
                                    .into_any_element(),
                                can_go_last,
                                colors,
                                cx.listener(|this, _, window, cx| {
                                    this.go_last_page(window, cx);
                                }),
                            )
                            .omdb_tooltip(tr("尾页")),
                        ),
                )
            })
            .child(limit)
    }

    /// Table with an outer frame, a small gap, and a rounded content area.
    pub(crate) fn table_frame(
        &self,
        grid: &Entity<TableState<GridDelegate>>,
        colors: gpui_kit::component::ThemeColor,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let header_height = self.header_height(cx);
        let viewport = self.grid_viewport.clone();
        let app_id = cx.entity().entity_id();
        let grid_for_viewport = grid.clone();
        div().size_full().child(
            div()
                .relative()
                .size_full()
                .bg(crate::theme::grid_surface(cx))
                .overflow_hidden()
                .child({
                    let grid_for_mouse_up = grid.clone();
                    let grid_for_mouse_up_out = grid.clone();
                    div()
                        .size_full()
                        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                            grid_for_mouse_up.update(cx, |table, cx| {
                                if table.delegate_mut().selection.finish_drag() {
                                    cx.notify();
                                }
                            });
                        })
                        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                            grid_for_mouse_up_out.update(cx, |table, cx| {
                                if table.delegate_mut().selection.finish_drag() {
                                    cx.notify();
                                }
                            });
                        })
                        .on_prepaint(move |bounds, window, _| {
                            let width = f32::from(bounds.size.width);
                            if (viewport.get() - width).abs() > 0.5 {
                                viewport.set(width);
                                let grid = grid_for_viewport.clone();
                                window.on_next_frame(move |_, cx| {
                                    grid.update(cx, |state, cx| state.refresh(cx));
                                    cx.notify(app_id);
                                });
                            }
                        })
                        .child(
                            DataTable::new(grid)
                                .bordered(false)
                                // Keep component striping off so gpui-component does not paint
                                // bordered filler rows below the last record; GridDelegate::render_tr
                                // stripes real rows only, leaving unused space blank.
                                .stripe(false)
                                .with_size(gpui_kit::component::Size::Size(px(self
                                    .grid_row_height
                                    * crate::grid_density_multiplier(&self.grid_row_density)
                                    * self.grid_zoom)))
                                .header_row_height(header_height),
                        )
                }),
        )
    }

    /// Shown while a table's rows are being fetched, so a slow server does not
    /// look like an empty table.
    pub(crate) fn loading_state(
        label: &'static str,
        colors: gpui_kit::component::ThemeColor,
    ) -> impl IntoElement {
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_2()
            .child(Spinner::new().color(colors.muted_foreground))
            .child(
                div()
                    .text_sm()
                    .text_color(colors.muted_foreground)
                    .child(label),
            )
    }

    pub(crate) fn empty_state(
        title: impl Into<gpui_kit::SharedString>,
        hint: impl IntoElement,
        colors: gpui_kit::component::ThemeColor,
    ) -> impl IntoElement {
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                Icon::new(AssetIcon::Table2)
                    .with_size(px(28.))
                    .text_color(colors.muted_foreground),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title.into()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(hint),
            )
    }

    pub(crate) fn header_height(&self, cx: &App) -> gpui_kit::Pixels {
        // The header follows the data font, so a larger data font does not
        // clip the name or the type, while a deliberately short row does not
        // squeeze the header. A column comment is a second line under the
        // name, and the header grows to hold it only when one is shown.
        let base = self.grid_header_height * self.grid_zoom;
        let comments = self.show_comments
            && self
                .column_meta
                .iter()
                .any(|meta| !meta.comment.is_empty());
        let extra = match comments {
            true => (crate::fonts::active(cx).data_meta_size() + 4.) * self.grid_zoom,
            false => 0.,
        };
        px(base + extra)
    }
}
