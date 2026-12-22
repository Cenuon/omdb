//! Dialog content for the app's small forms.
//!
//! The shell is gpui-component's `Dialog` (opened through
//! `WindowExt::open_dialog`), not a hand-drawn overlay: focus trapping, Escape,
//! backdrop dismissal and the entrance/exit motion live there. These functions
//! only build the body and footer.

use crate::*;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::form::Field;
use gpui_kit::component::color_picker::ColorSelect;
use gpui_kit::component::Colorize as _;

impl Omdb {
    // ---------------------------------------------------------------- columns

    pub(crate) fn open_column_visibility(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let Some((body, footer)) = app
                .update(cx, |this, cx| this.column_visibility_parts(cx))
                .ok()
                .flatten()
            else {
                return dialog;
            };
            dialog
                .title(tr("显示或隐藏列"))
                .w(px(380.))
                .child(body)
                .footer(footer)
        });
    }

    fn column_visibility_parts(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(gpui_kit::AnyElement, gpui_kit::AnyElement)> {
        let grid = self.grid.as_ref()?.clone();
        let hidden = grid.read(cx).delegate().hidden.clone();
        let columns = self.columns.clone();
        let app = cx.entity().downgrade();
        let mut list = v_flex()
            .id("column-vis-list")
            .gap(px(2.))
            .max_h(px(360.))
            .overflow_y_scroll();
        for (data, name) in columns.iter().enumerate() {
            let visible = !hidden.contains(&data);
            let weak = app.clone();
            list = list.child(
                h_flex().px(px(6.)).py(px(4.)).rounded(px(1.)).child(
                    Checkbox::new(("column-vis", data))
                        .checked(visible)
                        .label(name.clone())
                        .on_click(move |checked, window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.toggle_column_hidden(data, !*checked, window, cx)
                            });
                        }),
                ),
            );
        }
        let show_all = app.clone();
        let done = cx.entity().downgrade();
        let footer = DialogFooter::new()
            .child(
                Button::new("column-vis-all")
                    .ghost()
                    .small()
                    .label(tr("全部显示"))
                    .on_click(move |_, window, cx| {
                        let _ = show_all.update(cx, |this, cx| {
                            if let Some(grid) = this.grid.clone() {
                                let mut delegate = grid.read(cx).delegate().clone();
                                delegate.hidden.clear();
                                delegate.frozen = 0;
                                this.install_grid(delegate, window, cx);
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                Button::new("column-vis-done")
                    .primary()
                    .small()
                    .label(tr("完成"))
                    .on_click(move |_, window, cx| {
                        let _ = done.update(cx, |_, cx| {
                            cx.notify();
                        });
                        window.close_dialog(cx);
                    }),
            )
            .into_any_element();
        Some((list.into_any_element(), footer))
    }

    // ------------------------------------------------------------ connection color

    pub(crate) fn open_connection_color_dialog(
        &mut self,
        connection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .and_then(|connection| connection.color())
            .and_then(connection_color_value);
        let picker = cx.new(|cx| {
            let mut state = ColorPickerState::new(window, cx);
            state = state.default_value(
                current.unwrap_or_else(|| gpui_kit::rgb(0x3F7FD0).into()),
            );
            state
        });
        self.connection_color_dialog = Some(ConnectionColorDialog {
            connection_id: connection_id.to_string(),
            picker,
        });
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let Some((body, footer)) = app
                .update(cx, |this, cx| this.connection_color_dialog_parts(cx))
                .ok()
                .flatten()
            else {
                return dialog;
            };
            dialog
                .title(tr("自定义颜色"))
                .w(px(340.))
                .child(body)
                .footer(footer)
        });
    }

    fn connection_color_dialog_parts(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(gpui_kit::AnyElement, gpui_kit::AnyElement)> {
        let dialog = self.connection_color_dialog.as_ref()?;
        let picker = dialog.picker.clone();
        let connection_id = dialog.connection_id.clone();
        let colors = cx.theme().colors;
        let body = v_flex()
            .gap_3()
            .child(
                Field::new().label(tr("颜色")).child(
                    ColorSelect::new(&picker)
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .w_full(),
                ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("选择任意颜色，确定后应用到连接。")),
            )
            .into_any_element();
        let close_app = cx.entity().downgrade();
        let cancel = Button::new("connection-color-cancel")
            .ghost()
            .small()
            .label(tr("取消"))
            .on_click(move |_, window, cx| {
                let _ = close_app.update(cx, |this, _| {
                    this.connection_color_dialog = None;
                });
                window.close_dialog(cx);
            });
        let save_app = cx.entity().downgrade();
        let save = Button::new("connection-color-save")
            .primary()
            .small()
            .label(tr("确定"))
            .on_click(move |_, window, cx| {
                let _ = save_app.update(cx, |this, cx| {
                    let Some(dialog) = this.connection_color_dialog.take() else {
                        return;
                    };
                    if let Some(color) = dialog.picker.read(cx).value() {
                        let hex = color.to_hex().to_string();
                        this.set_connection_color(&dialog.connection_id, Some(&hex), cx);
                    }
                    cx.notify();
                });
                window.close_dialog(cx);
            });
        let footer = DialogFooter::new()
            .child(cancel)
            .child(save)
            .into_any_element();
        Some((body, footer))
    }

    // --------------------------------------------------------- connection manager

    pub(crate) fn open_connection_manager(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let Some((body, footer)) = app
                .update(cx, |this, cx| this.connection_manager_parts(cx))
                .ok()
                .flatten()
            else {
                return dialog;
            };
            dialog
                .title(tr("管理连接"))
                .w(px(560.))
                .child(body)
                .footer(footer)
        });
    }

    fn connection_manager_parts(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(gpui_kit::AnyElement, gpui_kit::AnyElement)> {
        let colors = cx.theme().colors;
        let mut list = v_flex()
            .id("connection-manager-list")
            .gap(px(2.))
            .max_h(px(400.))
            .overflow_y_scroll();
        if self.connections.is_empty() {
            list = list.child(
                div()
                    .p_4()
                    .text_sm()
                    .text_color(colors.muted_foreground)
                    .child(tr("暂无连接")),
            );
        }
        for connection in &self.connections {
            let app_edit = cx.entity().downgrade();
            let edit_id = connection.id.clone();
            let app_delete = cx.entity().downgrade();
            let delete_id = connection.id.clone();
            let engine = connection
                .driver_profile
                .clone()
                .unwrap_or_else(|| connection.db_type.clone());
            let icon = crate::views::common::connection_icon(
                &engine,
                true,
                colors.muted_foreground,
            );
            let color = connection.color().and_then(connection_color_value);
            let host = connection
                .config
                .get("host")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let port = connection
                .config
                .get("port")
                .and_then(serde_json::Value::as_u64)
                .map(|port| format!(":{port}"))
                .unwrap_or_default();
            let subtitle = if host.is_empty() {
                connection.db_type.clone()
            } else {
                format!("{host}{port}")
            };
            list = list.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded(px(1.))
                    .hover(|style| style.bg(colors.sidebar_accent))
                    .child(
                        div()
                            .w(px(8.))
                            .h(px(8.))
                            .flex_none()
                            .rounded(px(1.))
                            .when_some(color, |this, color| this.bg(color)),
                    )
                    .child(icon)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(connection.name.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(subtitle),
                            ),
                    )
                    .child(
                        Button::new(gpui_kit::SharedString::from(format!("manage-edit-{}", connection.id)))
                            .ghost()
                            .small()
                            .label(tr("编辑"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let _ = app_edit.update(cx, |this, cx| {
                                    this.open_edit_connection_dialog(&edit_id, window, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new(gpui_kit::SharedString::from(format!("manage-delete-{}", connection.id)))
                            .ghost()
                            .small()
                            .label(tr("删除"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let _ = app_delete.update(cx, |this, cx| {
                                    this.confirm_delete_connection(&delete_id, window, cx)
                                });
                            }),
                    ),
            );
        }
        let app_new = cx.entity().downgrade();
        let footer = DialogFooter::new()
            .child(
                Button::new("connection-manager-new")
                    .primary()
                    .small()
                    .label(tr("新建连接"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let _ = app_new.update(cx, |this, cx| {
                            this.open_connection_dialog(window, cx)
                        });
                    }),
            )
            .child(
                Button::new("connection-manager-close")
                    .ghost()
                    .small()
                    .label(tr("关闭"))
                    .on_click(move |_, window, cx| window.close_dialog(cx)),
            )
            .into_any_element();
        Some((list.into_any_element(), footer))
    }

    // ------------------------------------------------------------------ width

    pub(crate) fn open_width_dialog_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.width_dialog.as_ref().map(|dialog| dialog.input.clone()) else {
            return;
        };
        let app = cx.entity().downgrade();
        let initial_focus = Rc::new(Cell::new(true));
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                input.update(cx, |state, cx| state.focus(window, cx));
            }
            let Some((title, body, footer)) = app
                .update(cx, |this, cx| this.width_dialog_parts(cx))
                .ok()
                .flatten()
            else {
                return dialog;
            };
            dialog
                .title(title)
                .w(px(380.))
                .child(body)
                .footer(footer)
        });
    }

    fn width_dialog_parts(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, gpui_kit::AnyElement, gpui_kit::AnyElement)> {
        let dialog = self.width_dialog.as_ref()?;
        let title: SharedString = match dialog.target {
            WidthTarget::Column(_) => tr("设置列宽").into(),
            WidthTarget::All => tr("设置所有列宽度").into(),
            WidthTarget::RowHeight => tr("设置行高").into(),
        };
        let hint = match dialog.target {
            WidthTarget::RowHeight => tr("按 100% 缩放基准输入行高，范围 16–120"),
            _ => tr("按 100% 缩放基准输入列宽，范围 40–1200"),
        };
        let input = dialog.input.clone();
        let error = dialog.error.clone();
        let ok = cx.entity().downgrade();
        let label = match dialog.target {
            WidthTarget::RowHeight => tr("行高"),
            _ => tr("宽度"),
        };
        let body = v_flex()
            .gap(px(6.))
            .child(
                Field::new()
                    .label(label)
                    .description(hint)
                    .child(
                        Input::new(&input)
                            .appearance(true)
                            .bordered(true)
                            .focus_bordered(true)
                            .w_full()
                            .with_size(ui::tokens::CONTROL_SIZE),
                    ),
            )
            .when_some(error, |this, error| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(crate::theme::danger_ink())
                        .child(error),
                )
            })
            .into_any_element();
        let footer = DialogFooter::new()
            .child(
                Button::new("width-cancel")
                    .ghost()
                    .small()
                    .label(tr("取消"))
                    .on_click(move |_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("width-ok")
                    .primary()
                    .small()
                    .label(tr("确定"))
                    .on_click(move |_, window, cx| {
                        let applied = ok
                            .update(cx, |this, cx| this.apply_width_dialog(cx))
                            .unwrap_or(false);
                        if applied {
                            window.close_dialog(cx);
                        }
                    }),
            )
            .into_any_element();
        Some((title, body, footer))
    }

    // ----------------------------------------------------------------- prompt

    pub(crate) fn open_text_prompt_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.text_prompt.as_ref().map(|dialog| dialog.input.clone()) else {
            return;
        };
        let app = cx.entity().downgrade();
        let initial_focus = Rc::new(Cell::new(true));
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                input.update(cx, |state, cx| state.focus(window, cx));
            }
            let Some((title, body, footer)) = app
                .update(cx, |this, cx| this.text_prompt_parts(cx))
                .ok()
                .flatten()
            else {
                return dialog;
            };
            let ok_app = app.clone();
            let cancel_app = app.clone();
            dialog
                .title(title)
                .w(px(420.))
                .on_ok(move |_, window, cx| {
                    let _ = ok_app.update(cx, |this, cx| this.submit_text_prompt(window, cx));
                    false
                })
                .on_cancel(move |_, _, cx| {
                    let _ = cancel_app.update(cx, |this, _| {
                        this.text_prompt = None;
                    });
                    true
                })
                .child(body)
                .footer(footer)
        });
    }

    fn text_prompt_parts(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, gpui_kit::AnyElement, gpui_kit::AnyElement)> {
        let dialog = self.text_prompt.as_ref()?;
        let title = dialog.title.clone();
        let subtitle = dialog.subtitle.clone();
        let input = dialog.input.clone();
        let error = dialog.error.clone();
        let ok = cx.entity().downgrade();
        let cancel_app = cx.entity().downgrade();
        let body = v_flex()
            .gap(px(8.))
            .child(
                Field::new()
                    .description(subtitle)
                    .child(
                        Input::new(&input)
                            .appearance(true)
                            .bordered(true)
                            .focus_bordered(true)
                            .w_full()
                            .with_size(ui::tokens::CONTROL_SIZE),
                    ),
            )
            .when_some(error, |this, error| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().colors.danger)
                        .child(error),
                )
            })
            .into_any_element();
        let footer = DialogFooter::new()
            .child(
                Button::new("text-prompt-cancel")
                    .ghost()
                    .small()
                    .label(tr("取消"))
                    .on_click(move |_, window, cx| {
                        let _ = cancel_app.update(cx, |this, _| {
                            this.text_prompt = None;
                        });
                        window.close_dialog(cx);
                    }),
            )
            .child(
                Button::new("text-prompt-ok")
                    .primary()
                    .small()
                    .label(tr("确定"))
                    .on_click(move |_, window, cx| {
                        let _ = ok.update(cx, |this, cx| this.submit_text_prompt(window, cx));
                    }),
            )
            .into_any_element();
        Some((title.into(), body, footer))
    }

    // ---------------------------------------------------------------- confirm

    pub(crate) fn open_confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let Some((title, message, warning, footer)) = app
                .update(cx, |this, cx| this.confirm_dialog_parts(cx))
                .ok()
                .flatten()
            else {
                return dialog;
            };
            let colors = cx.theme().colors;
            let mut body = v_flex().gap(px(6.)).child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("此操作会立即生效")),
            );
            if let Some(warning) = warning {
                body = body.child(
                    div()
                        .w_full()
                        .p_2()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.danger.opacity(0.4))
                        .bg(colors.danger.opacity(0.08))
                        .text_xs()
                        .line_height(px(18.))
                        .text_color(colors.danger)
                        .child(warning),
                );
            }
            dialog
                .title(title)
                .w(px(430.))
                .child(body.child(
                    div()
                        .w_full()
                        .text_sm()
                        .line_height(px(20.))
                        .text_color(colors.foreground)
                        .child(message),
                ))
                .footer(footer)
        });
    }

    fn confirm_dialog_parts(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, SharedString, Option<SharedString>, gpui_kit::AnyElement)> {
        let dialog = self.confirm_dialog.as_ref()?;
        let title = dialog.title.clone();
        let message = dialog.message.clone();
        let warning = dialog.warning.clone().map(SharedString::from);
        let label = dialog.confirm_label.clone();
        let ok = cx.entity().downgrade();
        let footer = DialogFooter::new()
            .child(
                Button::new("confirm-cancel")
                    .ghost()
                    .small()
                    .label(tr("取消"))
                    .on_click(move |_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("confirm-ok")
                    .danger()
                    .small()
                    .label(label)
                    .on_click(move |_, window, cx| {
                        let _ = ok.update(cx, |this, cx| this.submit_confirm_dialog(window, cx));
                        window.close_dialog(cx);
                    }),
            )
            .into_any_element();
        Some((title.into(), message.into(), warning, footer))
    }
}
