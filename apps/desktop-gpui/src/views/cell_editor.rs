//! Dedicated multi-line / JSON cell viewer and editor dialog.
//!
//! Opened from the grid cell context menu for every cell. Inspection is always
//! available; editing is enabled only when the grid's normal editability rules
//! pass (editable grid, writable connection, an edit target, not a pending
//! delete, and a primary key for existing rows). Applying only stages the value
//! through `stage_cell_value` — the DBA still commits with the grid's ✓ Save.

use gpui_kit::component::Disableable;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{Editor, EditorState, InputEvent, TabSize};
use gpui_kit::Subscription;

use crate::*;

/// Pure value state behind the dialog. SQL `NULL`, the empty string and
/// literal text `"NULL"` are three distinct states, so typing `NULL` stays
/// text while "Set NULL" stages a real SQL `NULL`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CellEditorValue {
    Null,
    Text(String),
}

impl CellEditorValue {
    pub(crate) fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// The text shown in the editor; SQL NULL shows an empty buffer.
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Null => "",
            Self::Text(text) => text.as_str(),
        }
    }
}

pub(crate) fn cell_editor_initial(value: &CellValue) -> CellEditorValue {
    match value {
        CellValue::Null => CellEditorValue::Null,
        CellValue::Text(text) => CellEditorValue::Text(text.clone()),
    }
}

/// The value staged into the grid when the person clicks Apply.
pub(crate) fn cell_editor_staged_value(state: &CellEditorValue) -> CellValue {
    match state {
        CellEditorValue::Null => CellValue::Null,
        CellEditorValue::Text(text) => CellValue::Text(text.clone()),
    }
}

/// Typing text switches the dialog to text mode. Clearing an already-text
/// empty buffer stays the empty string; clearing while still NULL keeps NULL.
pub(crate) fn cell_editor_on_text_edit(state: &mut CellEditorValue, text: &str) {
    if text.is_empty() && state.is_null() {
        return;
    }
    *state = CellEditorValue::Text(text.to_string());
}

/// Whether the column metadata permits turning this cell into SQL `NULL`.
/// `None` means the metadata is unknown: allow staging and let the database
/// report any NOT NULL violation (the database is the source of truth).
pub(crate) fn cell_editor_null_allowed(nullable: Option<bool>) -> bool {
    nullable != Some(false)
}

/// Validate and convert the dialog state into the value staged on Apply.
/// Only SQL `NULL` is blocked for a known `NOT NULL` column; literal text
/// `"NULL"` and the empty string are ordinary text and always allowed.
pub(crate) fn cell_editor_apply_value(
    state: &CellEditorValue,
    nullable: Option<bool>,
) -> Result<CellValue, &'static str> {
    let staged = cell_editor_staged_value(state);
    if staged.is_null() && !cell_editor_null_allowed(nullable) {
        Err("该列定义为 NOT NULL，不能设为 NULL")
    } else {
        Ok(staged)
    }
}

/// Automatic `"json"` highlight mode when the column type is JSON-like or a
/// non-empty value parses as JSON.
pub(crate) fn cell_editor_language_hint(column_type: &str, value: &str) -> &'static str {
    if column_type.to_ascii_lowercase().contains("json") {
        return "json";
    }
    let trimmed = value.trim();
    if !trimmed.is_empty() && serde_json::from_str::<serde_json::Value>(trimmed).is_ok() {
        return "json";
    }
    "text"
}

/// Pretty-print JSON. Parse failure returns an error and the caller keeps the
/// original editor content untouched.
pub(crate) fn json_format_text(text: &str) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    serde_json::to_string_pretty(&value).map_err(|error| error.to_string())
}

/// Minify JSON. Parse failure returns an error and leaves content untouched.
pub(crate) fn json_minify_text(text: &str) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    serde_json::to_string(&value).map_err(|error| error.to_string())
}

/// Editability gate shared by the dialog opener and its own handlers.
pub(crate) fn cell_editor_can_edit(
    grid_editable: bool,
    connection_read_only: bool,
    has_edit_target: bool,
    is_pending_delete: bool,
    is_new_row: bool,
    has_primary_key: bool,
) -> bool {
    if !grid_editable || connection_read_only || !has_edit_target || is_pending_delete {
        return false;
    }
    // Existing rows require a primary key to address the UPDATE; new rows are
    // staged locally and need no key yet.
    is_new_row || has_primary_key
}

fn new_cell_editor(
    text: String,
    language: &'static str,
    soft_wrap: bool,
    readonly: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<EditorState> {
    cx.new(move |cx| {
        let mut state = EditorState::new(window, cx)
            .language(language)
            .line_number(true)
            .folding(false)
            .soft_wrap(soft_wrap)
            .tab_size(TabSize {
                tab_size: 2,
                hard_tabs: false,
            })
            .placeholder("")
            .default_value(text);
        // The builder-based `readonly` setter is private to gpui-base; the
        // runtime setter is public and gives the same read-only state.
        state.set_readonly(readonly, cx);
        state
    })
}

pub(crate) struct CellEditorDialogView {
    main: gpui_kit::WeakEntity<Omdb>,
    row: usize,
    col: usize,
    column_name: String,
    data_type: String,
    editable: bool,
    /// `Some(false)` is a known NOT NULL column; `None` is unknown metadata.
    nullable: Option<bool>,
    value_state: CellEditorValue,
    soft_wrap: bool,
    error: Option<String>,
    notice: Option<String>,
    editor: Entity<EditorState>,
    _editor_subscription: Subscription,
}

impl CellEditorDialogView {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        main: gpui_kit::WeakEntity<Omdb>,
        row: usize,
        col: usize,
        column_name: String,
        data_type: String,
        initial_value: &CellValue,
        nullable: Option<bool>,
        editable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let value_state = cell_editor_initial(initial_value);
        let language = cell_editor_language_hint(&data_type, value_state.text());
        let editor = new_cell_editor(
            value_state.text().to_string(),
            language,
            false,
            !editable,
            window,
            cx,
        );
        let editor_subscription = cx.subscribe_in(
            &editor,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    // Read the editor's live text and apply the same NULL
                    // transition the pure helper enforces.
                    let text = this.editor.read(cx).value().to_string();
                    cell_editor_on_text_edit(&mut this.value_state, &text);
                    this.error = None;
                    cx.notify();
                }
            },
        );
        Self {
            main,
            row,
            col,
            column_name,
            data_type,
            editable,
            nullable,
            value_state,
            soft_wrap: false,
            error: None,
            notice: None,
            editor,
            _editor_subscription: editor_subscription,
        }
    }

    fn current_text(&self, cx: &App) -> String {
        self.editor.read(cx).value().to_string()
    }

    fn apply_json_transform(
        &mut self,
        transform: fn(&str) -> Result<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.editable {
            return;
        }
        let text = self.current_text(cx);
        match transform(&text) {
            Ok(formatted) => {
                self.editor
                    .update(cx, |state, cx| state.replace_all(formatted, window, cx));
                self.value_state = CellEditorValue::Text(self.current_text(cx));
                self.error = None;
                self.notice = None;
            }
            Err(error) => {
                // Original content stays exactly as it was.
                self.error = Some(trf(
                    "当前内容不是有效的 JSON: {error}",
                    &[("error", error)],
                ));
                self.notice = None;
            }
        }
        cx.notify();
    }

    fn set_null(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        // A column the metadata knows to be NOT NULL cannot be staged as SQL
        // NULL on the client; explain why instead of silently accepting it.
        if !cell_editor_null_allowed(self.nullable) {
            self.error = Some(tr("该列定义为 NOT NULL，不能设为 NULL").to_string());
            self.notice = None;
            cx.notify();
            return;
        }
        // Clear the visible text so the editor matches the NULL badge; typing
        // again switches back to text through the edit subscription.
        self.value_state = CellEditorValue::Null;
        self.editor
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.error = None;
        self.notice = None;
        cx.notify();
    }

    fn set_empty_string(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        self.value_state = CellEditorValue::Text(String::new());
        self.editor
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.error = None;
        self.notice = None;
        cx.notify();
    }

    fn copy_value(&mut self, cx: &mut Context<Self>) {
        let text = if self.value_state.is_null() {
            "NULL".to_string()
        } else {
            self.current_text(cx)
        };
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.notice = Some(tr("已复制单元格内容").to_string());
        cx.notify();
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        let text = self.current_text(cx);
        // Null is authoritative: if the person marked the cell NULL after
        // typing, the typed text is deliberately not staged.
        if !self.value_state.is_null() {
            self.value_state = CellEditorValue::Text(text);
        }
        let staged = match cell_editor_apply_value(&self.value_state, self.nullable) {
            Ok(value) => value,
            Err(message) => {
                self.error = Some(tr(message).to_string());
                self.notice = None;
                cx.notify();
                return;
            }
        };
        let main = self.main.clone();
        let row = self.row;
        let col = self.col;
        let _ = main.update(cx, |this, cx| {
            // Stages only — never writes to the database. The grid's ✓ Save
            // commits pending edits.
            this.stage_cell_value(row, col, staged, cx);
        });
        window.close_dialog(cx);
    }
}

impl Render for CellEditorDialogView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let fonts = crate::fonts::active(cx);
        let is_null = self.value_state.is_null();
        let value_text = if is_null {
            String::new()
        } else {
            self.current_text(cx)
        };
        let char_count = value_text.chars().count();
        let byte_count = value_text.len();
        let is_json = cell_editor_language_hint(&self.data_type, &value_text) == "json";

        let header = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .flex_wrap()
            .child(
                div()
                    .font_family(fonts.query_family.clone())
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.column_name.clone()),
            )
            .when(!self.data_type.trim().is_empty(), |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .font_family(fonts.query_family.clone())
                        .child(self.data_type.clone()),
                )
            })
            .when(!is_null, |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(trf(
                            "{chars} 字符 · {bytes} 字节",
                            &[
                                ("chars", char_count.to_string()),
                                ("bytes", byte_count.to_string()),
                            ],
                        )),
                )
            })
            .when(is_null, |this| {
                this.child(ui::controls::status_tag("NULL", colors.warning, colors))
            })
            .when(!self.editable, |this| {
                this.child(ui::controls::status_tag(tr("只读"), colors.muted_foreground, colors))
            });

        let transform_format = cx.listener(|this, _, window, cx| {
            this.apply_json_transform(json_format_text, window, cx)
        });
        let transform_minify = cx.listener(|this, _, window, cx| {
            this.apply_json_transform(json_minify_text, window, cx)
        });
        let copy = cx.listener(|this, _, _, cx| this.copy_value(cx));
        let toggle_wrap = cx.listener(|this, _, window, cx| {
            this.soft_wrap = !this.soft_wrap;
            let wrap = this.soft_wrap;
            this.editor
                .update(cx, |state, cx| state.set_soft_wrap(wrap, window, cx));
            cx.notify();
        });

        let toolbar = h_flex()
            .w_full()
            .gap_1()
            .items_center()
            .flex_wrap()
            .child(
                Button::new("cell-editor-format-json")
                    .outline()
                    .small()
                    .label(tr("格式化 JSON"))
                    .disabled(!self.editable || !is_json)
                    .on_click(transform_format),
            )
            .child(
                Button::new("cell-editor-minify-json")
                    .outline()
                    .small()
                    .label(tr("压缩 JSON"))
                    .disabled(!self.editable || !is_json)
                    .on_click(transform_minify),
            )
            .child(div().flex_1())
            .child(
                Button::new("cell-editor-soft-wrap")
                    .ghost()
                    .small()
                    .label(tr("自动换行"))
                    .on_click(toggle_wrap),
            )
            .child(
                Button::new("cell-editor-copy")
                    .outline()
                    .small()
                    .label(tr("复制"))
                    .on_click(copy),
            );

        let set_null = cx.listener(|this, _, window, cx| this.set_null(window, cx));
        let set_empty = cx.listener(|this, _, window, cx| this.set_empty_string(window, cx));
        let apply = cx.listener(|this, _, window, cx| this.apply(window, cx));

        let footer = h_flex()
            .w_full()
            .gap_2()
            .items_center()
            .justify_end()
            .when(self.editable, |this| {
                this.when(!cell_editor_null_allowed(self.nullable), |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(colors.warning)
                            .child(tr("该列定义为 NOT NULL，不能设为 NULL")),
                    )
                })
                .child(
                    Button::new("cell-editor-set-null")
                        .outline()
                        .small()
                        .label(tr("设为 NULL"))
                        .disabled(!cell_editor_null_allowed(self.nullable))
                        .on_click(set_null),
                )
                .child(
                    Button::new("cell-editor-set-empty")
                        .outline()
                        .small()
                        .label(tr("设为空字符串"))
                        .on_click(set_empty),
                )
            })
            .child(
                Button::new("cell-editor-close")
                    .outline()
                    .small()
                    .label(tr("关闭"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .when(self.editable, |this| {
                this.child(
                    Button::new("cell-editor-apply")
                        .primary()
                        .small()
                        .label(tr("应用"))
                        .on_click(apply),
                )
            });

        v_flex()
            .w_full()
            .gap_2()
            .child(header)
            .child(toolbar)
            .when_some(self.error.clone(), |this, error| {
                this.child(
                    div()
                        .w_full()
                        .p_2()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.danger.opacity(0.35))
                        .bg(colors.danger.opacity(0.06))
                        .text_xs()
                        .text_color(colors.danger)
                        .child(error),
                )
            })
            .when_some(self.notice.clone(), |this, notice| {
                this.child(div().w_full().text_xs().text_color(colors.success).child(notice))
            })
            .child(
                div()
                    .w_full()
                    .h(px(360.))
                    .min_h_0()
                    .overflow_hidden()
                    .p_2()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .bg(crate::theme::raised())
                    .child(
                        Editor::new(&self.editor)
                            .appearance(false)
                            .bordered(false)
                            .readonly(!self.editable)
                            .h(gpui_kit::relative(1.))
                            .font_family(fonts.query_family.clone())
                            .text_size(px(fonts.query_text_size()))
                            .line_height(px(fonts.query_line_height()))
                            .aria_label(tr("单元格内容")),
                    ),
            )
            .child(footer)
            .on_key_down(move |event, window, cx| {
                if event.keystroke.key.as_str() == "escape" {
                    window.close_dialog(cx);
                }
            })
    }
}

impl Omdb {
    /// Nullability of the column behind data column `col`: the loaded result's
    /// metadata first, then the cached `table_columns` for the active table or
    /// query edit target. `None` means unknown, which lets the dialog allow
    /// staging NULL and relies on database errors instead.
    pub(crate) fn cell_editor_column_nullable(&self, col: usize) -> Option<bool> {
        if let Some(nullable) = self
            .column_meta
            .get(col)
            .and_then(|meta| meta.is_nullable)
        {
            return Some(nullable);
        }
        let column_name = self.columns.get(col)?;
        let key = if self.show_query {
            let target = self.query_edit.as_ref()?;
            (
                target.connection.id.clone(),
                target.database.clone(),
                target.schema.clone(),
                target.table.clone(),
            )
        } else {
            let tab = self.active.and_then(|index| self.tabs.get(index))?;
            (
                tab.connection_id.clone(),
                tab.database.clone(),
                tab.schema.clone(),
                tab.table.clone(),
            )
        };
        self.table_columns
            .get(&key)?
            .iter()
            .find(|meta| meta.name == *column_name)
            .and_then(|meta| meta.is_nullable)
    }

    /// Open the multi-line cell dialog for the cell's data column. Read-only
    /// gating happens here (not only on the widget) and is re-checked by every
    /// mutating handler in the dialog.
    pub(crate) fn open_cell_editor_dialog(
        &mut self,
        row: usize,
        col: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(value) = self.rows.get(row).and_then(|cells| cells.get(col)).cloned() else {
            return;
        };
        let Some(column_name) = self.columns.get(col).cloned() else {
            return;
        };
        let data_type = self
            .column_meta
            .get(col)
            .map(|meta| meta.data_type.clone())
            .unwrap_or_default();
        let grid_editable = self
            .grid
            .as_ref()
            .map(|grid| grid.read(cx).delegate().editable)
            .unwrap_or(false);
        let connection_read_only = self.active_surface_read_only();
        let has_edit_target = self.edit_target().is_some();
        let is_pending_delete = self.pending_deletes.contains_key(&row);
        let is_new_row = self.new_rows.contains(&row);
        let has_primary_key = self.primary_key_values(row).is_ok();
        let editable = cell_editor_can_edit(
            grid_editable,
            connection_read_only,
            has_edit_target,
            is_pending_delete,
            is_new_row,
            has_primary_key,
        );
        let nullable = self.cell_editor_column_nullable(col);
        let main = cx.entity().downgrade();
        let view = cx.new(|cx| {
            CellEditorDialogView::new(
                main,
                row,
                col,
                column_name,
                data_type,
                &value,
                nullable,
                editable,
                window,
                cx,
            )
        });
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(tr("查看 / 编辑单元格"))
                .w(px(720.))
                .child(view.clone())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_detect_format_and_minify_preserve_original_on_error() {
        assert_eq!(cell_editor_language_hint("jsonb", "{\"a\":1}"), "json");
        assert_eq!(cell_editor_language_hint("varchar", "{\"a\":1}"), "json");
        assert_eq!(cell_editor_language_hint("varchar", "plain text"), "text");
        assert_eq!(cell_editor_language_hint("text", ""), "text");

        assert_eq!(
            json_format_text("{\"a\":1,\"b\":[2]}").unwrap(),
            "{\n  \"a\": 1,\n  \"b\": [\n    2\n  ]\n}"
        );
        assert_eq!(
            json_minify_text("{\n  \"a\": 1,\n  \"b\": [\n    2\n  ]\n}").unwrap(),
            "{\"a\":1,\"b\":[2]}"
        );
        // Invalid JSON returns an error; the caller leaves the text untouched.
        assert!(json_format_text("{bad").is_err());
        assert!(json_minify_text("not json").is_err());
    }

    #[test]
    fn null_empty_and_literal_null_transitions_are_distinct() {
        // SQL NULL, literal text "NULL", and the empty string stay separate
        // through initial state and staged value.
        assert_eq!(cell_editor_initial(&CellValue::Null), CellEditorValue::Null);
        assert_eq!(
            cell_editor_initial(&CellValue::text("NULL")),
            CellEditorValue::Text("NULL".into())
        );
        assert_eq!(
            cell_editor_initial(&CellValue::text("")),
            CellEditorValue::Text(String::new())
        );
        assert_eq!(
            cell_editor_staged_value(&cell_editor_initial(&CellValue::Null)),
            CellValue::Null
        );
        assert_eq!(
            cell_editor_staged_value(&cell_editor_initial(&CellValue::text("NULL"))),
            CellValue::text("NULL")
        );
        assert_eq!(
            cell_editor_staged_value(&cell_editor_initial(&CellValue::text(""))),
            CellValue::text("")
        );

        // Typing over NULL switches to text; typing the literal "NULL" stays
        // text instead of becoming SQL NULL.
        let mut state = cell_editor_initial(&CellValue::Null);
        cell_editor_on_text_edit(&mut state, "x");
        assert!(!state.is_null());
        assert_eq!(cell_editor_staged_value(&state), CellValue::text("x"));

        let mut typed_null = cell_editor_initial(&CellValue::text(""));
        cell_editor_on_text_edit(&mut typed_null, "NULL");
        assert_eq!(
            cell_editor_staged_value(&typed_null),
            CellValue::text("NULL")
        );
        assert!(!cell_editor_staged_value(&typed_null).is_null());

        // Clearing an explicit NULL keeps NULL; clearing text keeps "".
        let mut kept_null = cell_editor_initial(&CellValue::Null);
        cell_editor_on_text_edit(&mut kept_null, "");
        assert_eq!(kept_null, CellEditorValue::Null);
        let mut emptied = cell_editor_initial(&CellValue::text("value"));
        cell_editor_on_text_edit(&mut emptied, "");
        assert_eq!(cell_editor_staged_value(&emptied), CellValue::text(""));
    }

    #[test]
    fn nullability_guard_blocks_known_not_null_and_allows_unknown() {
        assert!(cell_editor_null_allowed(Some(true)), "nullable column allows NULL");
        assert!(!cell_editor_null_allowed(Some(false)), "known NOT NULL blocks NULL");
        assert!(
            cell_editor_null_allowed(None),
            "unknown metadata allows NULL; the database reports the error"
        );

        // Apply validation: SQL NULL is blocked only on a known NOT NULL
        // column; literal "NULL" and "" are never blocked.
        assert_eq!(
            cell_editor_apply_value(&CellEditorValue::Null, Some(false)),
            Err("该列定义为 NOT NULL，不能设为 NULL")
        );
        assert_eq!(
            cell_editor_apply_value(&CellEditorValue::Null, Some(true)),
            Ok(CellValue::Null)
        );
        assert_eq!(
            cell_editor_apply_value(&CellEditorValue::Null, None),
            Ok(CellValue::Null)
        );
        assert_eq!(
            cell_editor_apply_value(&CellEditorValue::Text("NULL".into()), Some(false)),
            Ok(CellValue::text("NULL"))
        );
        assert_eq!(
            cell_editor_apply_value(&CellEditorValue::Text(String::new()), Some(false)),
            Ok(CellValue::text(""))
        );
    }

    #[test]
    fn read_only_gating_covers_connection_pk_pending_delete_and_pk_requirements() {
        // Fully editable existing row with PK.
        assert!(cell_editor_can_edit(true, false, true, false, false, true));
        // Read-only connection / grid / missing edit target.
        assert!(!cell_editor_can_edit(true, true, true, false, false, true));
        assert!(!cell_editor_can_edit(false, false, true, false, false, true));
        assert!(!cell_editor_can_edit(true, false, false, false, false, true));
        // Pending delete row is inspect-only.
        assert!(!cell_editor_can_edit(true, false, true, true, false, true));
        // Non-PK existing row is inspect-only; a new row needs no PK.
        assert!(!cell_editor_can_edit(true, false, true, false, false, false));
        assert!(cell_editor_can_edit(true, false, true, false, true, false));
    }
}
