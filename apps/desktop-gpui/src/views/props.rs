use crate::*;
use gpui_kit::component::description_list::DescriptionList;
use gpui_kit::component::input::Editor;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tag::Tag;

impl Omdb {
    pub(crate) fn filter_slot(
        &self,
        field: SuggestField,
        label: &'static str,
        color: Hsla,
        grow: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (state, value) = match field {
            SuggestField::Where => (&self.table_where, self.where_value.as_str()),
            SuggestField::Order => (&self.table_order, self.order_value.as_str()),
        };
        h_flex()
            .relative()
            .flex_basis(gpui_kit::relative(0.))
            .flex_grow(grow)
            .min_w_0()
            .child(Self::filter_field(
                state,
                value,
                label,
                color,
                crate::fonts::active(cx).query_family.clone(),
            ))
            .when_some(self.suggest_menu(field, cx), |this, menu| this.child(menu))
    }

    pub(crate) fn table_props_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let fonts = crate::fonts::active(cx);
        let mono = fonts.data_family.clone();
        let badge = |text: &'static str, color: Hsla| {
            // A translucent tint alone disappears on the frosted themes: the
            // ink and border carry the badge, the tint only hints at its kind.
            Tag::custom(color.opacity(0.18), colors.foreground, color.opacity(0.45))
                .with_size(gpui_kit::component::Size::XSmall)
                .rounded(px(ui::tokens::CONTROL_RADIUS))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text),
                )
        };

        let empty = |text: &'static str| {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(muted)
                .child(text)
        };

        let active_connection = self
            .active
            .and_then(|index| self.tabs.get(index))
            .and_then(|tab| {
                self.connections
                    .iter()
                    .find(|connection| connection.id == tab.connection_id)
            });
        let capabilities = active_connection
            .map(Connection::props_capabilities)
            .unwrap_or(PropsCapabilities::RELATIONAL);
        let render_error = |id: &'static str, error: String| {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .p_3()
                .text_xs()
                .text_color(colors.danger)
                .child(error)
                .child(
                    Button::new(id)
                        .outline()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(tr("重试"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.props_target = None;
                            this.props_error = None;
                            this.load_props_for_inspector(window, cx);
                        })),
                )
                .into_any_element()
        };

        let content = if self.props_loading {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .text_xs()
                .text_color(muted)
                .child(
                    Spinner::new()
                        .with_size(gpui_kit::component::Size::Small)
                        .color(muted),
                )
                .child(tr("正在读取表结构…"))
                .into_any_element()
        } else if let Some(error) = &self.props_error {
            render_error("props-retry", error.clone())
        } else {
            match self.props_tab {
                PropsTab::Ddl => {
                    if let Some(error) = &self.props.ddl_error {
                        render_error("props-ddl-retry", error.clone())
                    } else {
                        match &self.props_editor {
                            // The library's code editor, read-only. Wrapping is off, so
                            // the gutter, the rows and the text share one scroll; the
                            // pane keeps the gutter off its own edge.
                            Some(editor) => v_flex()
                                .flex_1()
                                .w_full()
                                .min_w_0()
                                .min_h_0()
                                .px_1()
                                .pb_1()
                                // The text column gets the panel's whole width, not the
                                // width of its longest line: anything narrower leaves a
                                // strip of nothing down the right-hand side.
                                .child(
                                    div()
                                        .w_full()
                                        .h_full()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(
                                            Editor::new(editor)
                                                .appearance(false)
                                                .bordered(false)
                                                .readonly(true)
                                                .h(gpui_kit::relative(1.))
                                                .font_family(fonts.query_family.clone())
                                                .text_size(px(fonts.query_text_size()))
                                                .line_height(px(fonts.query_line_height()))
                                                .aria_label(capabilities.tab_label(PropsTab::Ddl)),
                                        ),
                                )
                                .into_any_element(),
                            None => empty(
                                if capabilities.definition_label == PropsDefinitionLabel::Ddl {
                                    tr("暂无 DDL")
                                } else {
                                    tr("暂无内容")
                                },
                            )
                            .into_any_element(),
                        }
                    }
                }
                PropsTab::Fields => {
                    if let Some(error) = &self.props.columns_error {
                        render_error("props-fields-retry", error.clone())
                    } else if self.props.columns.is_empty() {
                        empty(tr("暂无字段")).into_any_element()
                    } else {
                        v_flex()
                            .id("props-fields")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_x_hidden()
                            .overflow_y_scroll()
                            .p_2()
                            .children(self.props.columns.iter().map(|column| {
                                let mut header = h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(column.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_xs()
                                            .text_color(muted)
                                            .child(column.data_type.clone()),
                                    );
                                if column.is_primary_key {
                                    header = header.child(badge("PK", crate::theme::key_ink()));
                                }
                                if column.is_nullable == Some(false) && !column.is_primary_key {
                                    header = header.child(badge("NOT NULL", muted));
                                }
                                let mut details = v_flex().gap(px(2.));
                                if let Some(value) = column.column_default.clone() {
                                    details = details.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(trf("默认值: {value}", &[("value", value.to_string())])),
                                    );
                                }
                                if let Some(value) =
                                    column.extra.clone().filter(|value| !value.is_empty())
                                {
                                    details = details.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(value),
                                    );
                                }
                                if !column.comment.is_empty() {
                                    details = details.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(column.comment.clone()),
                                    );
                                }
                                v_flex()
                                    .py_1()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.6))
                                    .child(
                                        DescriptionList::new()
                                            .layout(gpui_kit::Axis::Vertical)
                                            .with_size(gpui_kit::component::Size::Small)
                                            .bordered(false)
                                            .item(
                                                header.into_any_element(),
                                                details.into_any_element(),
                                                1,
                                            ),
                                    )
                            }))
                            .into_any_element()
                    }
                }
                PropsTab::Indexes => {
                    if let Some(error) = &self.props.indexes_error {
                        render_error("props-indexes-retry", error.clone())
                    } else if self.props.indexes.is_empty() {
                        empty(tr("暂无索引")).into_any_element()
                    } else {
                        v_flex()
                            .id("props-indexes")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_x_hidden()
                            .overflow_y_scroll()
                            .p_2()
                            .children(self.props.indexes.iter().map(|index| {
                                let mut header = h_flex()
                                    .w_full()
                                    .min_w_0()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(mono.clone())
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(index.name.clone()),
                                    );
                                if index.is_primary {
                                    header = header.child(badge("PRIMARY", crate::theme::key_ink()));
                                }
                                if index.is_unique && !index.is_primary {
                                    header = header.child(badge("UNIQUE", colors.success));
                                }
                                if let Some(value) = index.index_type.clone() {
                                    header = header.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(value),
                                    );
                                }
                                let mut details = v_flex().gap(px(2.)).child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_xs()
                                        .text_color(muted)
                                        .child(index.columns.join(", ")),
                                );
                                if let Some(columns) = index
                                    .included_columns
                                    .clone()
                                    .filter(|columns| !columns.is_empty())
                                {
                                    details = details.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(trf("包含: {}", &[("", columns.join(", ").to_string())])),
                                    );
                                }
                                if let Some(value) = index.comment.clone() {
                                    details = details.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(value),
                                    );
                                }
                                v_flex()
                                    .py_1()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.6))
                                    .child(
                                        DescriptionList::new()
                                            .layout(gpui_kit::Axis::Vertical)
                                            .with_size(gpui_kit::component::Size::Small)
                                            .bordered(false)
                                            .item(
                                                header.into_any_element(),
                                                details.into_any_element(),
                                                1,
                                            ),
                                    )
                            }))
                            .into_any_element()
                    }
                }
                PropsTab::ForeignKeys => {
                    if let Some(error) = &self.props.foreign_keys_error {
                        render_error("props-fk-retry", error.clone())
                    } else if self.props.foreign_keys.is_empty() {
                        empty(tr("暂无外键")).into_any_element()
                    } else {
                        v_flex()
                            .id("props-foreign-keys")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_x_hidden()
                            .overflow_y_scroll()
                            .p_2()
                            .children(self.props.foreign_keys.iter().map(|key| {
                                let target = match &key.ref_schema {
                                    Some(schema) => {
                                        format!("{}.{}.{}", schema, key.ref_table, key.ref_column)
                                    }
                                    None => format!("{}.{}", key.ref_table, key.ref_column),
                                };
                                let header = div()
                                    .font_family(mono.clone())
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(key.name.clone());
                                let mut details = v_flex().gap(px(2.)).child(
                                    h_flex()
                                        .gap_1()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(key.column.clone())
                                        .child("→")
                                        .child(target),
                                );
                                if let Some(value) = key.on_update.clone() {
                                    details = details.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(format!("ON UPDATE {value}")),
                                    );
                                }
                                if let Some(value) = key.on_delete.clone() {
                                    details = details.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(format!("ON DELETE {value}")),
                                    );
                                }
                                v_flex()
                                    .py_1()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.6))
                                    .child(
                                        DescriptionList::new()
                                            .layout(gpui_kit::Axis::Vertical)
                                            .with_size(gpui_kit::component::Size::Small)
                                            .bordered(false)
                                            .item(
                                                header.into_any_element(),
                                                details.into_any_element(),
                                                1,
                                            ),
                                    )
                            }))
                            .into_any_element()
                    }
                }
                PropsTab::Triggers => {
                    if let Some(error) = &self.props.triggers_error {
                        render_error("props-triggers-retry", error.clone())
                    } else if self.props.triggers.is_empty() {
                        empty(tr("暂无触发器")).into_any_element()
                    } else {
                        v_flex()
                            .id("props-triggers")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_x_hidden()
                            .overflow_y_scroll()
                            .p_2()
                            .children(self.props.triggers.iter().map(|trigger| {
                                let header = div()
                                    .font_family(mono.clone())
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(trigger.name.clone());
                                let mut details = v_flex().gap(px(2.)).child(
                                    h_flex()
                                        .gap_2()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(format!("{} {}", trigger.timing, trigger.event))
                                        .when_some(trigger.level.clone(), |this, value| {
                                            this.child(value)
                                        })
                                        .when_some(trigger.enabled, |this, enabled| {
                                            this.child(if enabled { tr("已启用") } else { tr("已停用") })
                                        })
                                        .when_some(trigger.language.clone(), |this, value| {
                                            this.child(format!("LANGUAGE {value}"))
                                        }),
                                );
                                if let Some(value) = trigger.condition.clone() {
                                    details = details.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(format!("WHEN {value}")),
                                    );
                                }
                                if let Some(statement) = trigger
                                    .statement
                                    .clone()
                                    .filter(|value| !value.trim().is_empty())
                                {
                                    details = details.child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "trigger-statement-{}",
                                                trigger.name
                                            )))
                                            .mt_1()
                                            .w_full()
                                            .min_w_0()
                                            .p_1()
                                            .rounded(px(ui::tokens::CONTROL_RADIUS))
                                            .bg(crate::theme::raised())
                                            .overflow_x_scroll()
                                            .font_family(mono.clone())
                                            .text_xs()
                                            .text_color(colors.foreground)
                                            .child(statement),
                                    );
                                }
                                if !trigger.comment.clone().unwrap_or_default().is_empty() {
                                    details = details.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(trigger.comment.clone().unwrap_or_default()),
                                    );
                                }
                                v_flex()
                                    .py_1()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.6))
                                    .child(
                                        DescriptionList::new()
                                            .layout(gpui_kit::Axis::Vertical)
                                            .with_size(gpui_kit::component::Size::Small)
                                            .bordered(false)
                                            .item(
                                                header.into_any_element(),
                                                details.into_any_element(),
                                                1,
                                            ),
                                    )
                            }))
                            .into_any_element()
                    }
                }
            }
        };

        v_flex().size_full().min_w_0().child(content)
    }

    /// WHERE / ORDER BY input above a table tab, plus copy and refresh.
    pub(crate) fn table_filter_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let divider = || div().w(px(1.)).h(px(16.)).flex_none().bg(colors.border);

        h_flex()
            .h_9()
            .flex_none()
            .px_2()
            .gap_2()
            .items_center()
            .bg(crate::theme::raised())
            .border_b_1()
            .border_color(colors.border)
            .on_action(cx.listener(|this, _: &ConfirmTab, window, cx| {
                if !this.handle_suggestion_key("tab", window, cx) {
                    window.focus_next(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ConfirmEnter, window, cx| {
                this.handle_suggestion_key("enter", window, cx);
            }))
            .on_action(cx.listener(|this, _: &SuggestUp, window, cx| {
                if !this.handle_suggestion_key("up", window, cx) {
                    window.dispatch_action(Box::new(MoveUp), cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SuggestDown, window, cx| {
                if !this.handle_suggestion_key("down", window, cx) {
                    window.dispatch_action(Box::new(MoveDown), cx);
                }
            }))
            .child({
                let bounds = self.filter_bounds.clone();
                let split = self.filter_split;
                h_flex()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .on_prepaint(move |value, _, _| bounds.set(value))
                    .child(self.filter_slot(
                        SuggestField::Where,
                        "WHERE",
                        crate::theme::keyword_ink(),
                        split,
                        cx,
                    ))
                    .child(
                        div()
                            .id("filter-split")
                            .w(px(9.))
                            .h_full()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_col_resize()
                            .occlude()
                            .on_drag(FilterDividerDrag, |drag, _, _, cx| {
                                cx.stop_propagation();
                                cx.new(|_| drag.clone())
                            })
                            .on_drag_move(cx.listener(
                                |this, e: &gpui_kit::DragMoveEvent<FilterDividerDrag>, _, cx| {
                                    let bounds = this.filter_bounds.get();
                                    if bounds.size.width > px(0.) {
                                        let ratio = ((e.event.position.x - bounds.origin.x)
                                            / bounds.size.width)
                                            .clamp(0.2, 0.8);
                                        this.filter_split = ratio;
                                        cx.notify();
                                    }
                                },
                            ))
                            .child(div().w(px(1.)).h(px(16.)).bg(colors.border)),
                    )
                    .child(self.filter_slot(
                        SuggestField::Order,
                        "ORDER BY",
                        colors.warning,
                        1.0 - split,
                        cx,
                    ))
            })
            .child(divider())
            .child(
                div().id("table-copy").omdb_tooltip(tr("复制表格")).child(
                    ui::button::icon_button(
                        "table-copy-button",
                        Icon::new(AssetIcon::Copy)
                            .with_size(px(16.))
                            .text_color(colors.foreground)
                            .into_any_element(),
                        colors,
                        cx.listener(|this, _, _, cx| {
                            let mut text = this.columns.join("\t");
                            let null_display_text = this.null_display_text.as_str();
                            for row in &this.rows {
                                text.push('\n');
                                text.push_str(
                                    &row.iter()
                                        .map(|cell| cell.display_text(null_display_text))
                                        .collect::<Vec<_>>()
                                        .join("\t"),
                                );
                            }
                            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                            this.show_notice(tr("已复制"), cx);
                        }),
                    ),
                ),
            )
            .child(
                div().id("table-export").omdb_tooltip(tr("导出到文件")).child(
                    ui::button::icon_button_control(
                        Button::new("table-export-button").icon(
                            ui::icons::name::data_out()
                                .with_size(px(16.))
                                .text_color(colors.foreground),
                        ),
                        cx,
                        colors,
                    )
                    .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, {
                        let weak = cx.entity().downgrade();
                        move |menu, window, cx| {
                            let mut menu = app_menu(menu, cx);
                            for format in ExportFormat::ALL {
                                let weak = weak.clone();
                                menu = menu.submenu(
                                    format.label(),
                                    window,
                                    cx,
                                    move |menu, _, _cx| {
                                        let current = weak.clone();
                                        let all = weak.clone();
                                        menu.item(PopupMenuItem::new(tr("当前页")).on_click(
                                            move |_, _, cx| {
                                                let _ = current.update(cx, |this, cx| {
                                                    this.export_table(format, false, cx)
                                                });
                                            },
                                        ))
                                        .item(PopupMenuItem::new(tr("全部页")).on_click(
                                            move |_, _, cx| {
                                                let _ = all.update(cx, |this, cx| {
                                                    this.export_table(format, true, cx)
                                                });
                                            },
                                        ))
                                    },
                                );
                            }
                            menu
                        }
                    }),
                ),
            )
            // Import and export are one pair, so they are one widget at one
            // size with mirrored arrows: data comes *down* into the table and
            // goes *up* out of it.
            .child(
                div()
                    .id("table-import")
                    .omdb_tooltip(tr("从文件导入"))
                    .child(ui::button::icon_button(
                        "table-import-button",
                        ui::icons::name::data_in()
                            .with_size(px(16.))
                            .text_color(colors.foreground)
                            .into_any_element(),
                        colors,
                        cx.listener(|this, _, window, cx| this.open_import_wizard(window, cx)),
                    )),
            )
            .child(
                div().id("table-props").omdb_tooltip(tr("表属性")).child(
                    ui::button::icon_button(
                        "table-props-button",
                        Icon::new(AssetIcon::TableProperties)
                            .with_size(px(16.))
                            .text_color(colors.foreground)
                            .into_any_element(),
                        colors,
                        cx.listener(|this, _, window, cx| this.toggle_props(window, cx)),
                    ),
                ),
            )
    }

    pub(crate) fn filter_field(
        state: &Entity<InputState>,
        value: &str,
        label: &'static str,
        color: Hsla,
        mono: SharedString,
    ) -> impl IntoElement {
        h_flex()
            .flex_1()
            .min_w_0()
            .h(px(26.))
            .px_1()
            .gap_1()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(label),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(px(26.))
                    .child(
                        h_flex()
                            .absolute()
                            .inset_0()
                            .pl(px(4.))
                            .items_center()
                            .overflow_hidden()
                            .text_sm()
                            .font_family(mono.clone())
                            .children(sql_spans(value)),
                    )
                    .child(
                        // The input owns the caret and nothing else: the text
                        // is painted by the spans above it, at the same size and
                        // colour a text area would use. A row that centred the
                        // input while its line box sat at the top put the caret
                        // half a line above the text it belongs to.
                        h_flex().h_full().items_center().child(
                            Input::new(state)
                                .hide_text(true)
                                .appearance(false)
                                .bordered(false)
                                .cleanable(true)
                                .with_size(gpui_kit::component::Size::XSmall)
                                .text_sm()
                                .text_color(gpui_kit::transparent_black())
                                .font_family(mono)
                                .line_height(px(16.)),
                        ),
                    ),
            )
    }
}
