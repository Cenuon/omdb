//! The keymap editor, shown as a main-window tab.
//!
//! A searchable table of every bindable action, the shortcut it currently
//! answers to, its context and where the value came from. Clicking a row opens
//! the edit dialog, where the shortcut is captured from the keyboard and the
//! context can be narrowed. Saving writes `keymap.json` and rebuilds GPUI's
//! bindings immediately.

use std::time::{Duration, Instant};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::label::Label;
use gpui_kit::{OperatingSystem, Subscription};

use crate::keymap::{self, BindingSpec, Row};
use crate::*;

/// How long a captured keystroke waits for the next one before the chord it is
/// building is treated as finished.
const CHORD_WINDOW: Duration = Duration::from_millis(1500);

/// The edit dialog's width.
const EDIT_DIALOG_WIDTH: f32 = 520.;

struct EditSession {
    spec: BindingSpec,
    /// The shortcut being built, in GPUI's `cmd-k cmd-s` spelling.
    keys: String,
    context_input: Entity<InputState>,
    capture_focus: FocusHandle,
    last_key: Option<Instant>,
    conflict: usize,
    error: Option<String>,
    _capture: Subscription,
}

pub(crate) struct KeymapView {
    search: Entity<InputState>,
    query: String,
    rows: Vec<Row>,
    editing: Option<EditSession>,
    copied: bool,
    copied_id: u64,
    _search: Subscription,
}

impl KeymapView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("筛选操作名称…")));
        let search_subscription = cx.subscribe(
            &search,
            |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.query = this.search.read(cx).value().to_string();
                    cx.notify();
                }
            },
        );
        Self {
            search,
            query: String::new(),
            rows: keymap::rows(),
            editing: None,
            copied: false,
            copied_id: 0,
            _search: search_subscription,
        }
    }

    fn refresh_rows(&mut self, cx: &mut Context<Self>) {
        self.rows = keymap::rows();
        cx.notify();
    }

    /// How many other rows would answer to `keys`: the dialog warns with this,
    /// and the user decides whether two actions sharing a key is intended.
    fn conflict_count(&self, keys: &str, own_id: &str) -> usize {
        let keys = normalize(keys);
        self.rows
            .iter()
            .filter(|row| row.spec.id != own_id && normalize(&row.keys) == keys)
            .count()
    }

    fn open_edit(&mut self, spec: BindingSpec, window: &mut Window, cx: &mut Context<Self>) {
        let row = self
            .rows
            .iter()
            .find(|row| row.spec.id == spec.id)
            .cloned();
        let keys = row.as_ref().map(|row| row.keys.clone()).unwrap_or_default();
        let context = row.as_ref().map(|row| row.context.clone()).unwrap_or_default();
        let context_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("留空表示所有上下文")));
        if !context.is_empty() {
            context_input.update(cx, |input, cx| {
                input.set_value(context.clone(), window, cx);
            });
        }
        let capture_focus = cx.focus_handle();
        let window_id = window.window_handle().window_id();
        let conflict = self.conflict_count(&keys, spec.id);

        // The interceptor fires before action dispatch, so a shortcut that is
        // already bound (⌘R, ⌘Y…) is captured instead of firing its action.
        // It only swallows keys while the capture box has focus, which leaves
        // normal typing in the context field alone, and never eats Escape, so
        // the dialog can still be dismissed.
        let weak = cx.entity().downgrade();
        let capture = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle().window_id() != window_id {
                return;
            }
            let armed = weak
                .update(cx, |this, _| {
                    this.editing
                        .as_ref()
                        .is_some_and(|edit| edit.capture_focus.is_focused(window))
                })
                .unwrap_or(false);
            let keystroke = event.keystroke.clone();
            if !armed || keystroke.is_modifier_key() || keystroke.key == "escape" {
                return;
            }
            cx.stop_propagation();
            let _ = weak.update(cx, |this, cx| this.push_capture(keystroke, cx));
        });

        self.editing = Some(EditSession {
            spec,
            keys,
            context_input,
            capture_focus,
            last_key: None,
            conflict,
            error: None,
            _capture: capture,
        });
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, window, cx| {
            let Some(parts) = weak
                .update(cx, |this, cx| this.edit_dialog_parts(window, cx))
                .ok()
                .flatten()
            else {
                return dialog;
            };
            let (title, body, footer) = parts;
            let close_app = weak.clone();
            dialog
                .title(title)
                .w(px(EDIT_DIALOG_WIDTH))
                .child(body)
                .footer(footer)
                // Escape and a backdrop click close the dialog without running
                // either button; drop the edit session with it so the capture
                // interceptor is unregistered.
                .on_close(move |_, _, cx| {
                    let _ = close_app.update(cx, |this, cx| {
                        this.editing = None;
                        cx.notify();
                    });
                })
        });
    }

    fn push_capture(&mut self, keystroke: gpui_kit::Keystroke, cx: &mut Context<Self>) {
        let window_focus = self.editing.as_ref().map(|edit| edit.capture_focus.clone());
        let _ = window_focus;
        let Some(edit) = self.editing.as_mut() else {
            return;
        };
        let os = cx.platform_info().os;
        let text = keystroke.unparse(os);
        let key_name = keystroke.key.clone();
        match key_name.as_str() {
            "backspace" => {
                let trimmed = edit.keys.trim_end().to_string();
                match trimmed.rsplit_once(' ') {
                    Some((_, rest)) => edit.keys = rest.to_string(),
                    None => edit.keys.clear(),
                }
            }
            "delete" => edit.keys.clear(),
            _ => {
                let now = Instant::now();
                let appending = edit
                    .last_key
                    .is_some_and(|last| now.duration_since(last) < CHORD_WINDOW)
                    && !edit.keys.is_empty();
                if appending {
                    edit.keys.push(' ');
                }
                edit.keys.push_str(&text);
                edit.last_key = Some(now);
            }
        }
        let keys = edit.keys.clone();
        let id = edit.spec.id;
        let conflict = self.conflict_count(&keys, id);
        if let Some(edit) = self.editing.as_mut() {
            edit.conflict = conflict;
            edit.error = None;
        }
        cx.notify();
    }

    fn save_edit(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(edit) = self.editing.as_ref() else {
            return false;
        };
        let keys = edit.keys.trim().to_string();
        let context = edit.context_input.read(cx).value().trim().to_string();
        let os = cx.platform_info().os;
        if let Err(message) = keymap::validate(&keys, &context, os) {
            if let Some(edit) = self.editing.as_mut() {
                edit.error = Some(message);
            }
            cx.notify();
            return false;
        }
        keymap::set_override(edit.spec.id, &keys, &context);
        crate::keymap::install(cx);
        self.editing = None;
        self.refresh_rows(cx);
        cx.refresh_windows();
        true
    }

    fn reset_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.editing.as_ref() else {
            return;
        };
        keymap::clear_override(edit.spec.id);
        crate::keymap::install(cx);
        self.editing = None;
        self.refresh_rows(cx);
        cx.refresh_windows();
    }

    fn edit_dialog_parts(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, gpui_kit::AnyElement, gpui_kit::AnyElement)> {
        let edit = self.editing.as_ref()?;
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let os = cx.platform_info().os;
        let capture_focus = edit.capture_focus.clone();
        let focused = capture_focus.contains_focused(window, cx);
        let keys = edit.keys.clone();
        let conflict = edit.conflict;
        let error = edit.error.clone();
        let description = edit.spec.description;
        let name = edit.spec.name;
        let action_id = edit.spec.id;
        let context_input = edit.context_input.clone();
        let user = self
            .rows
            .iter()
            .any(|row| row.spec.id == edit.spec.id && row.user);
        let title = SharedString::from(tr(name));

        let body = v_flex()
            .gap_3()
            .child(
                div()
                    .text_xs()
                    .font_family(mono.clone())
                    .text_color(colors.muted_foreground)
                    .child(action_id),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr(description)),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(Label::new(tr("编辑按键")).text_sm())
                    .child(
                        // The same frame `Input` draws at `CONTROL_SIZE`
                        // (medium): 32px tall, 10px side padding, theme radius
                        // and the same resting/focused border colours. The two
                        // fields then read as one pair instead of two
                        // differently-sized boxes.
                        div()
                            .id("keymap-capture")
                            .track_focus(&capture_focus)
                            .w_full()
                            .h(px(32.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(ui::tokens::CONTROL_RADIUS))
                            .border_1()
                            .border_color(if focused { colors.ring } else { colors.border })
                            .bg(colors.background)
                            .cursor_text()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |_, _, window, cx| {
                                    window.focus(&capture_focus, cx);
                                    cx.notify();
                                }),
                            )
                            .child(if keys.trim().is_empty() {
                                div()
                                    .text_sm()
                                    .text_color(colors.muted_foreground)
                                    .child(tr("点击这里，然后按下新的快捷键"))
                                    .into_any_element()
                            } else {
                                h_flex()
                                    .gap(gpui_kit::rems(0.25))
                                    .children(key_chips(&keys, &mono, colors, os))
                                    .into_any_element()
                            }),
                    )
                    .when(conflict > 0, |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(colors.warning)
                                .child(crate::trf(
                                    "有 {count} 个绑定使用相同的按键。",
                                    &[("count", conflict.to_string())],
                                )),
                        )
                    }),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(Label::new(tr("编辑上下文")).text_sm())
                    .child(
                        // Both fields are the same hand-drawn frame. The
                        // library `Input` pins its own height to a rem-based
                        // token that lands a couple of points shorter than the
                        // capture frame and does not take an outer `h()`, so
                        // the context field uses the same frame as the capture
                        // box, with a borderless input inside it.
                        {
                            let context_focused =
                                context_input.read(cx).focus_handle(cx).is_focused(window);
                            div()
                                .id("keymap-context")
                                .w_full()
                                .h(px(32.))
                                .px(px(10.))
                                .flex()
                                .items_center()
                                .rounded(px(ui::tokens::CONTROL_RADIUS))
                                .border_1()
                                .border_color(if context_focused {
                                    colors.ring
                                } else {
                                    colors.border
                                })
                                .bg(colors.background)
                                .child(
                                    Input::new(&context_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .w_full(),
                                )
                        },
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("留空表示所有上下文；也可以写 Input 这样的上下文名。")),
                    ),
            )
            .when_some(error, |this, error| {
                this.child(div().text_xs().text_color(colors.danger).child(error))
            });

        // Zed's keymap dialog footer puts two **Subtle** buttons at the
        // trailing edge: `Button::new("cancel", "Cancel")` and
        // `Button::new("save-btn", "Save")` use `ButtonStyle::default()`,
        // which is `Subtle` — transparent at rest, a grey wash on hover, no
        // border and no filled chip. Neither one is emphasized.
        let cancel_app = cx.entity().downgrade();
        let cancel = Button::new("keymap-edit-cancel")
            .ghost()
            .small()
            .label(tr("取消"))
            .on_click(move |_, window, cx| {
                let _ = cancel_app.update(cx, |this, cx| {
                    this.editing = None;
                    cx.notify();
                });
                window.close_dialog(cx);
            });
        let save_app = cx.entity().downgrade();
        let save = Button::new("keymap-edit-save")
            .primary()
            .borderless()
            .small()
            .label(tr("保存"))
            .on_click(move |_, window, cx| {
                let saved = save_app
                    .update(cx, |this, cx| this.save_edit(cx))
                    .unwrap_or(false);
                if saved {
                    window.close_dialog(cx);
                }
            });

        // The same bar Zed's modal uses: a full-width strip pinned to the
        // dialog's bottom edge, one hairline across the top, a small padding
        // all round, and the buttons at the trailing end. The dialog body is
        // padded 16px on each side, so the bar pulls itself back out to the
        // dialog's edges with negative margins.
        let start = if user {
            let reset_app = cx.entity().downgrade();
            Button::new("keymap-edit-reset")
                .ghost()
                .small()
                .label(tr("恢复默认"))
                .on_click(move |_, window, cx| {
                    let _ = reset_app.update(cx, |this, cx| this.reset_edit(cx));
                    window.close_dialog(cx);
                })
                .into_any_element()
        } else {
            div().into_any_element()
        };
        // The dialog shell renders this row as its full-bleed action bar —
        // 8px padding, a hairline across the top, flush with the bottom edge —
        // so the row only arranges its slots: 恢复默认 on the left, the
        // 取消/保存 pair on the right.
        let footer = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_1()
            .child(start)
            .child(h_flex().gap_1().child(cancel).child(save))
            .into_any_element();
        Some((title, body.into_any_element(), footer))
    }

    fn copy_json(&mut self, cx: &mut Context<Self>) {
        let bindings: Vec<serde_json::Value> = self
            .rows
            .iter()
            .map(|row| {
                serde_json::json!({
                    "action": row.spec.id,
                    "keys": row.keys,
                    "context": row.context,
                })
            })
            .collect();
        let text = serde_json::to_string_pretty(&serde_json::json!({ "bindings": bindings }))
            .unwrap_or_default();
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.copied = true;
        self.copied_id = self.copied_id.wrapping_add(1);
        let id = self.copied_id;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = weak.update(cx, |this, cx| {
                if this.copied_id == id {
                    this.copied = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn open_json(&mut self) {
        let Some(path) = keymap::file_path() else {
            return;
        };
        if !path.exists() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, "{\n  \"bindings\": []\n}\n");
        }
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
}

fn normalize(keys: &str) -> String {
    keys.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn key_chips(
    keys: &str,
    mono: &SharedString,
    colors: gpui_kit::component::ThemeColor,
    os: OperatingSystem,
) -> Vec<gpui_kit::AnyElement> {
    keys.split_whitespace()
        .map(|part| match gpui_kit::Keystroke::parse_with_os(part, os) {
            Ok(keystroke) => Kbd::new(keystroke).into_any_element(),
            Err(_) => div()
                .font_family(mono.clone())
                .text_xs()
                .text_color(colors.danger)
                .child(part.to_string())
                .into_any_element(),
        })
        .collect()
}

impl Render for KeymapView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let os = cx.platform_info().os;
        let query = self.query.trim().to_lowercase();
        let rows: Vec<Row> = self
            .rows
            .iter()
            .filter(|row| {
                if query.is_empty() {
                    return true;
                }
                row.spec.id.to_lowercase().contains(&query)
                    || tr(row.spec.name).to_lowercase().contains(&query)
                    || tr(row.spec.description).to_lowercase().contains(&query)
                    || row.keys.to_lowercase().contains(&query)
                    || row.context.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        let total = self.rows.len();
        let user = self.rows.iter().filter(|row| row.user).count();

        let header = h_flex()
            .h_7()
            .px_3()
            .gap_4()
            .items_center()
            .bg(crate::theme::raised())
            .border_b_1()
            .border_color(colors.border)
            .text_xs()
            .text_color(colors.muted_foreground)
            .child(div().w(px(280.)).child(tr("操作")))
            .child(div().flex_1().min_w_0().child(tr("中文名")))
            .child(div().w(px(190.)).child(tr("按键")))
            .child(div().w(px(200.)).child(tr("上下文")))
            .child(div().w(px(64.)).child(tr("来源")));

        let list = v_flex()
            .id("keymap-rows")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .children(rows.into_iter().enumerate().map(|(ix, row)| {
                let weak = cx.entity().downgrade();
                let spec = row.spec;
                let context = if row.context.is_empty() {
                    tr("—").to_string()
                } else {
                    row.context.clone()
                };
                h_flex()
                    .id(SharedString::from(format!("keymap-row-{ix}")))
                    .h_8()
                    .px_3()
                    .gap_4()
                    .items_center()
                    .border_b_1()
                    .border_color(colors.border.opacity(0.6))
                    .cursor_pointer()
                    .hover(|this| this.bg(colors.sidebar_accent))
                    .on_click(move |_, window, cx| {
                        let _ = weak.update(cx, |this, cx| this.open_edit(spec, window, cx));
                    })
                    .child(
                        div()
                            .w(px(280.))
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_sm()
                            .child(row.spec.id),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(tr(row.spec.name)),
                    )
                    .child(
                        h_flex()
                            .w(px(190.))
                            .gap(gpui_kit::rems(0.25))
                            .items_center()
                            .children(key_chips(&row.keys, &mono, colors, os)),
                    )
                    .child(
                        div()
                            .w(px(200.))
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(context),
                    )
                    .child(
                        div()
                            .w(px(64.))
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(if row.user { tr("用户") } else { tr("默认") }),
                    )
            }));

        let toolbar = h_flex()
            .h_9()
            .px_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(
                div().w(px(300.)).child(
                    Input::new(&self.search)
                        .appearance(false)
                        .bordered(true)
                        .with_size(ui::tokens::CONTROL_SIZE),
                ),
            )
            .child(div().flex_1())
            .child(
                Button::new("keymap-copy")
                    .ghost()
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .label(if self.copied { tr("已复制") } else { tr("复制") })
                    .on_click(cx.listener(|this, _, _, cx| this.copy_json(cx))),
            )
            .child(
                Button::new("keymap-open-json")
                    .ghost()
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .label(tr("在 JSON 中编辑"))
                    .on_click(cx.listener(|this, _, _, _cx| this.open_json())),
            );

        let status = h_flex()
            .h_7()
            .px_3()
            .flex_none()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(colors.border)
            .text_xs()
            .text_color(colors.muted_foreground)
            .child(crate::trf(
                "共 {total} 个绑定，其中 {user} 个来自用户。",
                &[("total", total.to_string()), ("user", user.to_string())],
            ))
            .child(tr("点击一行修改按键"));

        v_flex()
            .size_full()
            .min_h_0()
            .bg(crate::theme::grid_surface(cx))
            .text_color(colors.foreground)
            .child(toolbar)
            .child(header)
            .child(list)
            .child(status)
    }
}

impl Omdb {
    pub(crate) fn open_keymap_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = "keymap".to_string();
        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            index
        } else {
            let view = cx.new(|cx| KeymapView::new(window, cx));
            self.keymap_tabs.insert(key.clone(), view);
            self.tabs.push(Tab {
                kind: TabKind::Keymap,
                key,
                title: tr("键位映射").to_string(),
                connection_id: String::new(),
                database: String::new(),
                schema: String::new(),
                table: String::new(),
            });
            self.tabs.len() - 1
        };
        self.cancel_running_query();
        self.show_query = false;
        self.hide_props_now(cx);
        self.active = Some(tab_index);
        self.tab_scroll.scroll_to_item(tab_index);
        self.close_query_menus();
        cx.notify();
    }

    pub(crate) fn keymap_pane(&self, tab: &Tab, _cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        match self.keymap_tabs.get(&tab.key) {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        }
    }
}
