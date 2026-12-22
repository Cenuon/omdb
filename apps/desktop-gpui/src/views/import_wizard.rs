//! The file import wizard.
//!
//! The parsing and writing live in `omdb-core`'s table importer; this module
//! only collects the choices, previews the source through the desktop backend,
//! and hands the final request to the core. Keeping the wizard a dialog (not a
//! window) matches the rest of the app's small forms.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::label::Label;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::Disableable as _;
use gpui_kit::Subscription;
use gpui_kit::{InteractiveElement, Styled};

use crate::*;
use omdb_core::table_import::{
    TableImportColumnMapping, TableImportConflictPolicy, TableImportMode, TableImportParseOptions,
    TableImportPreview, TableImportPreviewRequest, TableImportRequest, TableImportSourceFormat,
    TableImportSummary, TableImportTextEncoding,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImportStep {
    File,
    Options,
    Map,
    Confirm,
    Execute,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImportFormat {
    Csv,
    Tsv,
    Delimited,
    Json,
    Excel,
    Sql,
}

impl ImportFormat {
    fn all() -> [Self; 6] {
        [
            Self::Csv,
            Self::Tsv,
            Self::Delimited,
            Self::Json,
            Self::Excel,
            Self::Sql,
        ]
    }

    fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Tsv => "TSV",
            Self::Delimited => tr("分隔文本"),
            Self::Json => "JSON",
            Self::Excel => "Excel",
            Self::Sql => tr("SQL 脚本"),
        }
    }

    fn source(self) -> TableImportSourceFormat {
        match self {
            Self::Csv => TableImportSourceFormat::Csv,
            Self::Tsv => TableImportSourceFormat::Tsv,
            Self::Delimited => TableImportSourceFormat::Delimited,
            Self::Json => TableImportSourceFormat::Json,
            Self::Excel => TableImportSourceFormat::Excel,
            Self::Sql => TableImportSourceFormat::Sql,
        }
    }

    fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "csv" => Some(Self::Csv),
            "tsv" | "tab" => Some(Self::Tsv),
            "txt" | "text" => Some(Self::Delimited),
            "json" => Some(Self::Json),
            "xlsx" | "xls" | "xlsm" | "xlsb" | "ods" => Some(Self::Excel),
            "sql" => Some(Self::Sql),
            _ => None,
        }
    }

    fn is_delimited(self) -> bool {
        // TSV's separator is fixed to a tab; only CSV and the custom delimited
        // format read the delimiter field.
        matches!(self, Self::Csv | Self::Delimited)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImportValueSource {
    Source,
    Uuid,
    CurrentTimestamp,
    CurrentDate,
    Sequence,
}

impl ImportValueSource {
    fn all() -> [Self; 5] {
        [
            Self::Source,
            Self::Uuid,
            Self::CurrentTimestamp,
            Self::CurrentDate,
            Self::Sequence,
        ]
    }

    fn label(self) -> &'static str {
        match self {
            Self::Source => tr("源数据"),
            Self::Uuid => "UUID",
            Self::CurrentTimestamp => tr("当前时间"),
            Self::CurrentDate => tr("当前日期"),
            Self::Sequence => tr("序号"),
        }
    }

    fn generator(self) -> Option<&'static str> {
        match self {
            Self::Source => None,
            Self::Uuid => Some("uuid"),
            Self::CurrentTimestamp => Some("current_timestamp"),
            Self::CurrentDate => Some("current_date"),
            Self::Sequence => Some("sequence"),
        }
    }
}

#[derive(Clone)]
pub(crate) struct ImportMapping {
    pub source: String,
    pub target: String,
    pub value_source: ImportValueSource,
}

/// The table the wizard was opened for. It is captured on the first step so
/// changing tabs in the main window while the import window is open cannot
/// retarget a preview or an import at a different table.
#[derive(Clone)]
pub(crate) struct ImportTarget {
    pub connection_id: String,
    pub database: String,
    pub schema: String,
    pub table: String,
    pub columns: Vec<String>,
}

impl ImportTarget {
    fn label(&self) -> String {
        if self.schema.is_empty() || self.schema == self.database {
            format!("{}.{}", self.database, self.table)
        } else {
            format!("{}.{}.{}", self.database, self.schema, self.table)
        }
    }
}

pub(crate) struct ImportWizard {
    pub target: ImportTarget,
    pub step: ImportStep,
    pub path: Option<PathBuf>,
    pub format: ImportFormat,
    pub encoding: TableImportTextEncoding,
    pub delimiter: Entity<InputState>,
    pub decimal: Entity<InputState>,
    pub title_row: Entity<InputState>,
    pub start_row: Entity<InputState>,
    pub end_row: Entity<InputState>,
    pub empty_as_null: bool,
    pub conflict: TableImportConflictPolicy,
    pub continue_on_error: bool,
    pub preview: Option<TableImportPreview>,
    pub preview_error: Option<String>,
    pub preview_loading: bool,
    pub preview_epoch: u64,
    pub run_epoch: u64,
    pub mappings: Vec<ImportMapping>,
    pub mode: TableImportMode,
    /// Explicit acknowledgment of the production / truncate risk. Cleared on
    /// every reopen and whenever the user switches into Truncate mode.
    pub acknowledged_risk: bool,
    pub busy: bool,
    pub result: Option<TableImportSummary>,
    pub error: Option<String>,
}

impl ImportWizard {
    fn new(window: &mut Window, cx: &mut Context<Omdb>, target: ImportTarget) -> Self {
        let mut input = |cx: &mut Context<Omdb>, value: &str| {
            cx.new(|cx| {
                let mut state = InputState::new(window, cx);
                state.set_value(value, window, cx);
                state
            })
        };
        Self {
            target,
            step: ImportStep::File,
            path: None,
            format: ImportFormat::Csv,
            encoding: TableImportTextEncoding::Auto,
            delimiter: input(cx, ","),
            decimal: input(cx, "."),
            title_row: input(cx, "1"),
            start_row: input(cx, "2"),
            end_row: input(cx, "0"),
            empty_as_null: true,
            conflict: TableImportConflictPolicy::Error,
            continue_on_error: false,
            preview: None,
            preview_error: None,
            preview_loading: false,
            preview_epoch: 0,
            run_epoch: 0,
            mappings: Vec::new(),
            mode: TableImportMode::Append,
            acknowledged_risk: false,
            busy: false,
            result: None,
            error: None,
        }
    }
}

/// Distinguishes the async work of one wizard instance from another's. A
/// preview that lands after the dialog was closed and reopened must not fill
/// the new wizard with the old file's columns.
static NEXT_IMPORT_OP: AtomicU64 = AtomicU64::new(1);

fn number_input(value: &str) -> usize {
    value.trim().parse::<usize>().unwrap_or(0)
}

fn first_char(value: &str) -> Option<String> {
    value.chars().next().map(|ch| ch.to_string())
}

fn display_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "NULL".to_string(),
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Safety summary shown on the confirmation step and enforced by `start_import`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ImportRiskPolicy {
    is_production: bool,
    is_truncate: bool,
    requires_acknowledgment: bool,
    can_start: bool,
}

/// Production targets and Truncate mode both require an explicit checkbox
/// acknowledgment; nothing can start until it is checked.
fn import_risk_policy(
    is_production: bool,
    is_truncate: bool,
    acknowledged: bool,
) -> ImportRiskPolicy {
    let requires_acknowledgment = is_production || is_truncate;
    ImportRiskPolicy {
        is_production,
        is_truncate,
        requires_acknowledgment,
        can_start: !requires_acknowledgment || acknowledged,
    }
}

/// Choosing Truncate always clears the previous acknowledgment so the user must
/// explicitly accept clearing the table.
fn acknowledgment_after_mode_choice(mode: TableImportMode, acknowledged: bool) -> bool {
    if matches!(mode, TableImportMode::Truncate) {
        false
    } else {
        acknowledged
    }
}

/// What an import completion must refresh (`active_reload`) and which cached
/// table results must be dropped (`invalidate_keys`).
///
/// Identity matching includes `TabKind::Table` plus connection, database,
/// schema and table. A successful import always refreshes/invalidates; a failed
/// import only does so for Truncate mode, where rows may already have been
/// cleared or partially written before the error. A non-mutating early failure
/// in Append mode leaves the table and its cache untouched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ImportCompletionPlan {
    active_reload: Option<usize>,
    invalidate_keys: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
fn import_completion_plan(
    tabs: &[Tab],
    active: Option<usize>,
    show_query: bool,
    connection_id: &str,
    database: &str,
    schema: &str,
    table: &str,
    succeeded: bool,
    truncate: bool,
) -> ImportCompletionPlan {
    if !(succeeded || truncate) {
        return ImportCompletionPlan::default();
    }
    let mut plan = ImportCompletionPlan::default();
    for (index, tab) in tabs.iter().enumerate() {
        if tab.kind != TabKind::Table
            || tab.connection_id != connection_id
            || tab.database != database
            || tab.schema != schema
            || tab.table != table
        {
            continue;
        }
        plan.invalidate_keys.push(tab.key.clone());
        if !show_query && active == Some(index) {
            plan.active_reload = Some(index);
        }
    }
    plan
}

impl Omdb {
    pub(crate) fn open_import_wizard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active.and_then(|index| self.tabs.get(index)).cloned() else {
            self.show_notice(tr("先打开一张表"), cx);
            return;
        };
        if tab.kind != TabKind::Table {
            self.show_notice(tr("先打开一张表"), cx);
            return;
        }
        if self
            .connections
            .iter()
            .find(|connection| connection.id == tab.connection_id)
            .is_some_and(Connection::is_read_only)
        {
            self.read_only_notice(cx);
            return;
        }
        let main_window = window.window_handle().window_id();
        let target = ImportTarget {
            connection_id: tab.connection_id,
            database: tab.database,
            schema: tab.schema,
            table: tab.table,
            columns: self.columns.clone(),
        };
        self.open_import_window(main_window, target, false, cx);
    }

    pub(crate) fn open_import_wizard_for_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|c| c.id == connection_id)
            .cloned()
        else {
            return;
        };
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let schema = self.database_schema(&connection, database);
        let active_matches = self
            .active
            .and_then(|index| self.tabs.get(index))
            .is_some_and(|tab| {
                tab.kind == TabKind::Table
                    && tab.connection_id == connection_id
                    && tab.database == database
                    && tab.table == table
            });
        let columns = if active_matches && !self.columns.is_empty() {
            self.columns.clone()
        } else {
            Vec::new()
        };
        let need_fetch = columns.is_empty();
        let target = ImportTarget {
            connection_id: connection_id.to_string(),
            database: database.to_string(),
            schema,
            table: table.to_string(),
            columns,
        };
        let main_window = window.window_handle().window_id();
        self.open_import_window(main_window, target, need_fetch, cx);
    }

    fn open_import_window(
        &mut self,
        main_window: gpui_kit::WindowId,
        target: ImportTarget,
        fetch_columns: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.import_window {
            if handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
            {
                return;
            }
        }
        self.import_wizard = None;
        let main = cx.entity();
        let main_for_window = main.clone();
        let target_for_fetch = target.clone();
        let glass = theme::active().is_glass;
        cx.defer(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(gpui_kit::TitlebarOptions {
                        title: Some(tr("导入数据").into()),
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
                            gpui_kit::size(px(900.), px(760.)),
                            cx,
                        ),
                    )),
                    window_min_size: Some(gpui_kit::size(px(900.), px(620.))),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    theme::glass_to_window(&theme::active(), window);
                    let target = target.clone();
                    main_for_window.update(cx, |main, cx| {
                        main.import_wizard = Some(ImportWizard::new(window, cx, target));
                    });
                    if fetch_columns {
                        let main_cols = main_for_window.clone();
                        let conn_c = target_for_fetch.connection_id.clone();
                        let db_c = target_for_fetch.database.clone();
                        let sch_c = target_for_fetch.schema.clone();
                        let tbl_c = target_for_fetch.table.clone();
                        let task = cx.background_executor().spawn(async move {
                            crate::sync_backend::list_column_names(conn_c, db_c, sch_c, tbl_c)
                        });
                        cx.spawn(async move |cx| {
                            if let Ok(cols) = task.await {
                                let _ = main_cols.update(cx, |this, cx| {
                                    if let Some(wizard) = this.import_wizard.as_mut() {
                                        wizard.target.columns = cols;
                                        this.rebuild_import_mappings();
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .detach();
                    }
                    let view = cx.new(|cx| ImportWindow::new(main_for_window.clone(), window, cx));
                    let handle = window.window_handle();
                    let _ = view.update(cx, |this, _| this.window_handle = Some(handle));
                    main.update(cx, |this, _| this.import_window = Some(handle));
                    let main_for_close = main.clone();
                    cx.on_window_closed(move |cx, closed| {
                        if closed == handle.window_id() {
                            main_for_close.update(cx, |this, _| {
                                if this.import_window == Some(handle) {
                                    this.import_window = None;
                                }
                                this.import_wizard = None;
                            });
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

    fn close_import_wizard(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        // The import window observes this field and removes itself; clearing
        // the state is enough and also drops any half-finished choices.
        self.import_wizard = None;
        self.import_window = None;
        cx.notify();
    }

    fn import_wizard_parts(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<(gpui_kit::AnyElement, gpui_kit::AnyElement)> {
        let wizard = self.import_wizard.as_ref()?;
        let colors = cx.theme().colors;
        let header = {
            let steps = [
                (ImportStep::File, tr("选择文件")),
                (ImportStep::Options, tr("选项")),
                (ImportStep::Map, tr("字段映射")),
                (ImportStep::Confirm, tr("确认")),
                (ImportStep::Execute, tr("执行")),
            ];
            let mut row = h_flex().gap_2().items_center().w_full();
            for (index, (step, label)) in steps.iter().enumerate() {
                let active = wizard.step == *step;
                let done = match wizard.step {
                    ImportStep::File => false,
                    ImportStep::Options => index == 0,
                    ImportStep::Map => index < 2,
                    ImportStep::Confirm => index < 3,
                    ImportStep::Execute => index < 4,
                };
                row = row.child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .text_sm()
                        .text_color(if active {
                            colors.foreground
                        } else if done {
                            colors.muted_foreground
                        } else {
                            colors.muted_foreground.opacity(0.5)
                        })
                        .child(
                            div()
                                .size(px(18.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(9.))
                                .bg(if active {
                                    colors.primary
                                } else {
                                    colors.muted
                                })
                                .text_color(if active {
                                    colors.primary_foreground
                                } else {
                                    colors.muted_foreground
                                })
                                .text_xs()
                                .child(format!("{}", index + 1)),
                        )
                        .child(label.to_string()),
                );
                if index + 1 < steps.len() {
                    row = row.child(div().text_xs().text_color(colors.border).child("›"));
                }
            }
            div()
                .pb_3()
                .border_b_1()
                .border_color(colors.border)
                .child(row)
        };
        let body = match wizard.step {
            ImportStep::File => self.import_file_body(cx),
            ImportStep::Options => self.import_options_body(cx),
            ImportStep::Map => self.import_map_body(cx),
            ImportStep::Confirm => self.import_confirm_body(cx),
            ImportStep::Execute => self.import_execute_body(cx),
        };
        let footer = self.import_footer(cx);
        Some((
            v_flex()
                .flex_1()
                .min_h_0()
                .gap_3()
                .child(header)
                .child(body.into_any_element())
                .into_any_element(),
            footer,
        ))
    }

    fn import_file_body(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(wizard) = self.import_wizard.as_ref() else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors;
        let weak = cx.entity().downgrade();
        let choose = {
            let weak = weak.clone();
            Button::new("import-choose-file")
                .with_size(ui::tokens::CONTROL_SIZE)
                .label(if wizard.path.is_some() {
                    tr("重新选择文件")
                } else {
                    tr("选择文件…")
                })
                .on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| this.pick_import_file(window, cx));
                })
                .into_any_element()
        };
        let format_weak = weak.clone();
        let format = wizard.format;
        let format_row = h_flex().gap_2().items_center().child(
            Button::new("import-format")
                .with_size(ui::tokens::CONTROL_SIZE)
                .label(format.label())
                .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
                    let mut menu = app_menu(menu, cx);
                    for candidate in ImportFormat::all() {
                        let weak = format_weak.clone();
                        menu = menu.item(PopupMenuItem::new(candidate.label()).on_click(
                            move |_, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if let Some(wizard) = this.import_wizard.as_mut() {
                                        wizard.format = candidate;
                                        wizard.preview = None;
                                        wizard.mappings.clear();
                                    }
                                    cx.notify();
                                });
                            },
                        ));
                    }
                    menu
                }),
        );
        let file_label = match &wizard.path {
            Some(path) => path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string(),
            None => tr("尚未选择文件").to_string(),
        };
        let size_label = wizard
            .path
            .as_ref()
            .and_then(|path| std::fs::metadata(path).ok())
            .map(|meta| format!("{}", crate::format_storage_size(meta.len() as i64)))
            .unwrap_or_default();
        v_flex()
            .id("import-file-body")
            .flex_1()
            .gap_4()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap_2()
                    .p_4()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(choose)
                            .child(div().text_sm().child(file_label))
                            .child(div().text_xs().text_color(colors.muted_foreground).child(size_label)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("文件类型"))
                            .child(format_row),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .text_sm()
                    .text_color(colors.muted_foreground)
                    .child(tr("支持 CSV、TSV、自定义分隔文本、JSON、Excel 和 SQL 脚本。"))
                    .child(tr("选择文件后，在下一步设置解析选项。")),
            )
            .into_any_element()
    }

    fn import_options_body(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(wizard) = self.import_wizard.as_ref() else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors;
        let weak = cx.entity().downgrade();
        let label = |text: &'static str| {
            Label::new(text)
                .text_xs()
                .text_color(colors.muted_foreground)
                .into_any_element()
        };
        let input = |state: &Entity<InputState>, width: f32| {
            div().w(px(width)).child(
                Input::new(state)
                    .appearance(false)
                    .bordered(true)
                    .with_size(gpui_kit::component::Size::Small)
                    .w_full(),
            )
        };
        let encoding_weak = weak.clone();
        let encoding = wizard.encoding;
        let encoding_button = Button::new("import-encoding")
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(encoding_label(encoding))
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = app_menu(menu, cx);
                for candidate in [
                    TableImportTextEncoding::Auto,
                    TableImportTextEncoding::Utf8,
                    TableImportTextEncoding::Gbk,
                    TableImportTextEncoding::Utf16Le,
                    TableImportTextEncoding::Utf16Be,
                ] {
                    let weak = encoding_weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(encoding_label(candidate)).on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if let Some(wizard) = this.import_wizard.as_mut() {
                                    wizard.encoding = candidate;
                                }
                                cx.notify();
                            });
                        }),
                    );
                }
                menu
            });
        let conflict_weak = weak.clone();
        let conflict = wizard.conflict;
        let conflict_button = Button::new("import-conflict")
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(conflict_label(conflict))
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = app_menu(menu, cx);
                for candidate in [
                    TableImportConflictPolicy::Error,
                    TableImportConflictPolicy::Skip,
                    TableImportConflictPolicy::UpdateExisting,
                ] {
                    let weak = conflict_weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(conflict_label(candidate)).on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if let Some(wizard) = this.import_wizard.as_mut() {
                                    wizard.conflict = candidate;
                                }
                                cx.notify();
                            });
                        }),
                    );
                }
                menu
            });
        let null_weak = weak.clone();
        let empty_as_null = wizard.empty_as_null;
        let continue_weak = weak.clone();
        let continue_on_error = wizard.continue_on_error;
        let delimited = wizard.format.is_delimited();
        let status = if wizard.preview_loading {
            Some(tr("正在解析文件…").to_string())
        } else {
            wizard.preview_error.clone()
        };
        v_flex()
            .id("import-options-body")
            .flex_1()
            .gap_4()
            .min_h_0()
            .overflow_y_scroll()
            .when_some(status, |this, message| {
                this.child(
                    div()
                        .text_sm()
                        .text_color(if wizard.preview_error.is_some() {
                            colors.danger
                        } else {
                            colors.muted_foreground
                        })
                        .child(message),
                )
            })
            .child(
                h_flex()
                    .gap_6()
                    .items_start()
                    .child(
                        v_flex()
                            .gap_3()
                            .flex_1()
                            .child(field_with(label(tr("文件编码")), encoding_button.into_any_element()))
                            .child(field_with(
                                label(tr("分隔符")),
                                if delimited {
                                    input(&wizard.delimiter, 120.).into_any_element()
                                } else {
                                    div()
                                        .text_sm()
                                        .text_color(colors.muted_foreground)
                                        .child(tr("不适用"))
                                        .into_any_element()
                                },
                            ))
                            .child(field_with(
                                label(tr("小数分隔符")),
                                input(&wizard.decimal, 120.),
                            ))
                            .child(field_with(
                                label(tr("标题行（0 表示无）")),
                                input(&wizard.title_row, 120.),
                            ))
                            .child(field_with(
                                label(tr("数据开始行")),
                                input(&wizard.start_row, 120.),
                            ))
                            .child(field_with(
                                label(tr("数据结尾行（0 表示无）")),
                                input(&wizard.end_row, 120.),
                            ))
                            .into_any_element(),
                    )
                    .child(
                        v_flex()
                            .gap_3()
                            .flex_1()
                            .child(
                                v_flex()
                                    .gap_2()
                                    .child(
                                        Checkbox::new("import-empty-null")
                                            .checked(empty_as_null)
                                            .label(tr("空字符串作为 NULL"))
                                            .on_click(move |checked, _, cx| {
                                                let checked = *checked;
                                                let _ = null_weak.update(cx, |this, cx| {
                                                    if let Some(wizard) = this.import_wizard.as_mut() {
                                                        wizard.empty_as_null = checked;
                                                    }
                                                    cx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Checkbox::new("import-continue")
                                            .checked(continue_on_error)
                                            .label(tr("失败时继续"))
                                            .on_click(move |checked, _, cx| {
                                                let checked = *checked;
                                                let _ = continue_weak.update(cx, |this, cx| {
                                                    if let Some(wizard) = this.import_wizard.as_mut() {
                                                        wizard.continue_on_error = checked;
                                                    }
                                                    cx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(colors.muted_foreground)
                                            .child(tr(
                                                "出错的行会单独重试并记录，其余行继续导入；逐行写入会较慢。",
                                            )),
                                    ),
                            )
                            .child(field_with(
                                label(tr("主键冲突时")),
                                conflict_button.into_any_element(),
                            ))
                            .into_any_element(),
                    ),
            )
            .into_any_element()
    }

    fn import_map_body(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(wizard) = self.import_wizard.as_ref() else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors;
        let weak = cx.entity().downgrade();
        let target_columns: Vec<String> = wizard.target.columns.clone();
        let preview = wizard.preview.clone();
        let source_columns = preview
            .as_ref()
            .map(|preview| preview.columns.clone())
            .unwrap_or_default();
        let mut mapping_list = v_flex().id("import-mapping-list").gap_1().w_full();
        for (index, mapping) in wizard.mappings.iter().enumerate() {
            let target = mapping.target.clone();
            let value_source = mapping.value_source;
            let target_weak = weak.clone();
            let target_columns_for_menu = target_columns.clone();
            let target_button = Button::new(SharedString::from(format!("import-target-{index}")))
                .with_size(gpui_kit::component::Size::Small)
                .label(if target.is_empty() {
                    tr("不导入").to_string()
                } else {
                    target.clone()
                })
                .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
                    let mut menu = app_menu(menu, cx);
                    let weak = target_weak.clone();
                    menu = menu.item(PopupMenuItem::new(tr("不导入")).on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(wizard) = this.import_wizard.as_mut() {
                                if let Some(mapping) = wizard.mappings.get_mut(index) {
                                    mapping.target.clear();
                                }
                            }
                            cx.notify();
                        });
                    }));
                    for column in &target_columns_for_menu {
                        let weak = target_weak.clone();
                        let column = column.clone();
                        menu = menu.item(
                            PopupMenuItem::new(column.clone()).on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if let Some(wizard) = this.import_wizard.as_mut() {
                                        if let Some(mapping) = wizard.mappings.get_mut(index) {
                                            mapping.target = column.clone();
                                        }
                                    }
                                    cx.notify();
                                });
                            }),
                        );
                    }
                    menu
                });
            let source_weak = weak.clone();
            let source_button = Button::new(SharedString::from(format!("import-source-{index}")))
                .with_size(gpui_kit::component::Size::Small)
                .label(value_source.label())
                .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
                    let mut menu = app_menu(menu, cx);
                    for candidate in ImportValueSource::all() {
                        let weak = source_weak.clone();
                        menu = menu.item(
                            PopupMenuItem::new(candidate.label()).on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if let Some(wizard) = this.import_wizard.as_mut() {
                                        if let Some(mapping) = wizard.mappings.get_mut(index) {
                                            mapping.value_source = candidate;
                                        }
                                    }
                                    cx.notify();
                                });
                            }),
                        );
                    }
                    menu
                });
            let remove_weak = weak.clone();
            let removable = !mapping.source.is_empty();
            mapping_list = mapping_list.child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .py_1()
                    .child(
                        div()
                            .w(px(180.))
                            .flex_none()
                            .truncate()
                            .font_family(crate::fonts::active(cx).data_family.clone())
                            .text_sm()
                            .child(if mapping.source.is_empty() {
                                tr("（生成列）").to_string()
                            } else {
                                mapping.source.clone()
                            }),
                    )
                    .child(div().w(px(190.)).flex_none().child(target_button))
                    .child(div().w(px(150.)).flex_none().child(source_button))
                    .when(removable, |this| {
                        this.child(
                            Button::new(SharedString::from(format!("import-remove-{index}")))
                                .ghost()
                                .with_size(gpui_kit::component::Size::XSmall)
                                .child(Icon::new(AssetIcon::X).with_size(px(14.)))
                                .on_click(move |_, _, cx| {
                                    let _ = remove_weak.update(cx, |this, cx| {
                                        if let Some(wizard) = this.import_wizard.as_mut() {
                                            if index < wizard.mappings.len() {
                                                wizard.mappings.remove(index);
                                            }
                                        }
                                        cx.notify();
                                    });
                                })
                                .into_any_element(),
                        )
                    })
                    .child(div().flex_1()),
            );
        }
        let add_weak = weak.clone();
        let name_weak = weak.clone();
        let order_weak = weak.clone();
        let skip_weak = weak.clone();
        let mapping_tools = h_flex()
            .gap_3()
            .items_center()
            .text_xs()
            .child(
                Button::new("import-add-generated")
                    .with_size(gpui_kit::component::Size::Small)
                    .label(tr("添加生成列"))
                    .on_click(move |_, _, cx| {
                        let _ = add_weak.update(cx, |this, cx| {
                            if let Some(wizard) = this.import_wizard.as_mut() {
                                wizard.mappings.push(ImportMapping {
                                    source: String::new(),
                                    target: String::new(),
                                    value_source: ImportValueSource::Uuid,
                                });
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                Button::new("import-map-name")
                    .ghost()
                    .with_size(gpui_kit::component::Size::Small)
                    .label(tr("按名称映射"))
                    .on_click(move |_, _, cx| {
                        let _ = name_weak.update(cx, |this, cx| {
                            this.rebuild_import_mappings();
                            cx.notify();
                        });
                    }),
            )
            .child(
                Button::new("import-map-order")
                    .ghost()
                    .with_size(gpui_kit::component::Size::Small)
                    .label(tr("按顺序映射"))
                    .on_click(move |_, _, cx| {
                        let _ = order_weak.update(cx, |this, cx| {
                            this.map_import_in_order();
                            cx.notify();
                        });
                    }),
            )
            .child(
                Button::new("import-map-skip")
                    .ghost()
                    .with_size(gpui_kit::component::Size::Small)
                    .label(tr("全部跳过"))
                    .on_click(move |_, _, cx| {
                        let _ = skip_weak.update(cx, |this, cx| {
                            if let Some(wizard) = this.import_wizard.as_mut() {
                                for mapping in &mut wizard.mappings {
                                    mapping.target.clear();
                                }
                            }
                            cx.notify();
                        });
                    }),
            );
        let mut preview_table = v_flex().gap_0().min_w_full().font_family(crate::fonts::active(cx).data_family.clone());
        if let Some(preview) = &preview {
            let mut header = h_flex().min_w_full().bg(crate::theme::raised());
            for column in &preview.columns {
                header = header.child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .px_2()
                        .py_1()
                        .truncate()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(column.clone()),
                );
            }
            preview_table = preview_table.child(header);
            for row in preview.rows.iter().take(50) {
                let mut line = h_flex().min_w_full();
                for value in row {
                    line = line.child(
                        div()
                            .w(px(150.))
                            .flex_none()
                            .px_2()
                            .py_1()
                            .truncate()
                            .text_xs()
                            .child(display_value(value)),
                    );
                }
                preview_table = preview_table.child(line);
            }
        }
        let preview_empty = source_columns.is_empty();
        let preview_panel = v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(Label::new(tr("预览")).text_sm().into_any_element())
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(if preview_empty {
                                tr("暂无预览").to_string()
                            } else {
                                trf("前 {count} 行", &[("count", "50".to_string())])
                            }),
                    ),
            )
            .child(
                div()
                    .id("import-preview-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .child(preview_table),
            )
            .into_any_element();
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .child(tr("字段映射"))
                    .child(mapping_tools),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .items_stretch()
                    .child(
                        v_flex()
                            .w(px(560.))
                            .h_full()
                            .flex_none()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_3()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(div().w(px(180.)).child(tr("来源字段")))
                                    .child(div().w(px(190.)).child(tr("目标字段")))
                                    .child(div().w(px(150.)).child(tr("自动生成值"))),
                            )
                            .child(div().id("import-mapping-scroll").flex_1().min_h_0().overflow_y_scroll().child(mapping_list)),
                    )
                    .child(preview_panel),
            )
            .into_any_element()
    }

    fn import_confirm_body(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(wizard) = self.import_wizard.as_ref() else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors;
        let weak = cx.entity().downgrade();
        let file_name = wizard
            .path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("-")
            .to_string();
        let rows = wizard
            .preview
            .as_ref()
            .map(|preview| preview.total_rows)
            .unwrap_or(0);
        let target_table = wizard.target.label();
        let mapped_fields = wizard
            .mappings
            .iter()
            .filter(|mapping| !mapping.target.trim().is_empty())
            .count();
        let detected_encoding = wizard
            .preview
            .as_ref()
            .and_then(|preview| preview.effective_encoding)
            .map(encoding_label);
        let mode_append = matches!(wizard.mode, TableImportMode::Append);
        let mode_truncate = matches!(wizard.mode, TableImportMode::Truncate);
        let is_production = self
            .connections
            .iter()
            .find(|connection| connection.id == wizard.target.connection_id)
            .is_some_and(|connection| connection.is_production_database(&wizard.target.database));
        let risk = import_risk_policy(
            is_production,
            mode_truncate,
            wizard.acknowledged_risk,
        );
        let append_weak = weak.clone();
        let truncate_weak = weak.clone();
        let ack_weak = weak.clone();
        let summary_row = |label: &'static str, value: String| {
            h_flex()
                .gap_4()
                .py_1()
                .child(div().w(px(120.)).flex_none().text_xs().text_color(colors.muted_foreground).child(label))
                .child(div().min_w_0().truncate().text_sm().child(value))
        };
        v_flex()
            .id("import-confirm-body")
            .flex_1()
            .gap_3()
            .min_h_0()
            .overflow_y_scroll()
            .child(summary_row(tr("文件"), file_name))
            .child(summary_row(tr("格式"), wizard.format.label().to_string()))
            .child(
                h_flex()
                    .gap_4()
                    .py_1()
                    .child(
                        div()
                            .w(px(120.))
                            .flex_none()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("目标表")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .min_w_0()
                            .child(div().min_w_0().truncate().text_sm().child(target_table.clone()))
                            .when(is_production, |this| {
                                this.child(crate::ui::controls::status_tag(
                                    "PROD",
                                    colors.danger,
                                    colors,
                                ))
                            }),
                    ),
            )
            .when(mode_truncate, |this| {
                this.child(
                    div()
                        .w_full()
                        .p_2()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.danger.opacity(0.4))
                        .bg(colors.danger.opacity(0.08))
                        .text_xs()
                        .text_color(colors.danger)
                        .child(trf(
                            "警告：「清空后导入」会先删除表「{table}」中的所有现有行，再写入导入数据。",
                            &[("table", target_table.clone())],
                        )),
                )
            })
            .when(is_production, |this| {
                this.child(
                    div()
                        .w_full()
                        .p_2()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.danger.opacity(0.4))
                        .bg(colors.danger.opacity(0.08))
                        .text_xs()
                        .text_color(colors.danger)
                        .child(trf(
                            "警告：目标表「{table}」位于生产环境，导入将修改生产数据，请确认后再继续。",
                            &[("table", target_table.clone())],
                        )),
                )
            })
            .child(summary_row(tr("行数"), rows.to_string()))
            .child(summary_row(tr("映射字段"), mapped_fields.to_string()))
            .when_some(detected_encoding, |this, encoding| {
                this.child(summary_row(tr("检测编码"), encoding.to_string()))
            })
            .child(summary_row(
                tr("主键冲突"),
                conflict_label(wizard.conflict).to_string(),
            ))
            .child(summary_row(
                tr("失败时继续"),
                if wizard.continue_on_error { tr("是") } else { tr("否") }.to_string(),
            ))
            .child(
                v_flex()
                    .gap_2()
                    .pt_2()
                    .child(Label::new(tr("导入模式")).text_sm().into_any_element())
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                {
                                    let button = Button::new("import-mode-append")
                                        .with_size(ui::tokens::CONTROL_SIZE)
                                        .label(tr("追加"));
                                    let button = if mode_append { button.primary() } else { button };
                                    button.on_click(move |_, _, cx| {
                                        let _ = append_weak.update(cx, |this, cx| {
                                            if let Some(wizard) = this.import_wizard.as_mut() {
                                                wizard.mode = TableImportMode::Append;
                                                wizard.acknowledged_risk = acknowledgment_after_mode_choice(
                                                    TableImportMode::Append,
                                                    wizard.acknowledged_risk,
                                                );
                                            }
                                            cx.notify();
                                        });
                                    })
                                }
                            )
                            .child(
                                {
                                    let button = Button::new("import-mode-truncate")
                                        .with_size(ui::tokens::CONTROL_SIZE)
                                        .label(tr("清空后导入"));
                                    let button = if mode_truncate { button.primary() } else { button };
                                    button.on_click(move |_, _, cx| {
                                        let _ = truncate_weak.update(cx, |this, cx| {
                                            if let Some(wizard) = this.import_wizard.as_mut() {
                                                wizard.mode = TableImportMode::Truncate;
                                                wizard.acknowledged_risk = acknowledgment_after_mode_choice(
                                                    TableImportMode::Truncate,
                                                    wizard.acknowledged_risk,
                                                );
                                            }
                                            cx.notify();
                                        });
                                    })
                                }
                            ),
                    ),
            )
            .when(risk.requires_acknowledgment, |this| {
                this.child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.warning.opacity(0.4))
                        .bg(colors.warning.opacity(0.08))
                        .child(
                            Checkbox::new("import-ack-risk")
                                .checked(wizard.acknowledged_risk)
                                .label(tr("我已了解上述风险，确认继续导入"))
                                .on_click(move |checked, _, cx| {
                                    let checked = *checked;
                                    let _ = ack_weak.update(cx, |this, cx| {
                                        if let Some(wizard) = this.import_wizard.as_mut() {
                                            wizard.acknowledged_risk = checked;
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                )
            })
            .into_any_element()
    }

    fn import_execute_body(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(wizard) = self.import_wizard.as_ref() else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors;
        if wizard.busy {
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_3()
                .child(Spinner::new().color(colors.muted_foreground))
                .child(div().text_sm().child(tr("正在导入…")))
                .into_any_element();
        }
        if let Some(error) = &wizard.error {
            return v_flex()
                .flex_1()
                .gap_2()
                .child(Label::new(tr("导入失败")).text_sm().text_color(colors.danger).into_any_element())
                .child(div().text_sm().text_color(colors.danger).child(error.clone()))
                .into_any_element();
        }
        let Some(summary) = &wizard.result else {
            return div().child(tr("准备导入…")).into_any_element();
        };
        let mut body = v_flex()
            .id("import-execute-body")
            .flex_1()
            .gap_2()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .gap_3()
                    .items_baseline()
                    .child(div().text_sm().child(trf(
                        "已导入 {rows} 行",
                        &[("rows", summary.rows_imported.to_string())],
                    )))
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(trf("耗时 {ms} 毫秒", &[("ms", summary.elapsed_ms.to_string())])),
                    ),
            );
        if summary.rows_failed > 0 {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(colors.danger)
                    .child(trf(
                        "{count} 行导入失败",
                        &[("count", summary.rows_failed.to_string())],
                    )),
            );
            for failure in summary.failures.iter().take(20) {
                body = body.child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(format!("第 {} 行：{}", failure.row, failure.error)),
                );
            }
        }
        body.into_any_element()
    }

    fn import_footer(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(wizard) = self.import_wizard.as_ref() else {
            return div().into_any_element();
        };
        let weak = cx.entity().downgrade();
        let mut footer = DialogFooter::new();

        if wizard.step == ImportStep::Execute {
            if wizard.busy {
                footer = footer.child(
                    Button::new("import-busy")
                        .small()
                        .label(tr("正在导入…"))
                        .disabled(true),
                );
            } else {
                let close_weak = weak.clone();
                footer = footer.child(
                    Button::new("import-close")
                        .small()
                        .label(tr("关闭"))
                        .on_click(move |_, window, cx| {
                            let _ = close_weak
                                .update(cx, |this, cx| this.close_import_wizard(window, cx));
                        }),
                );
            }
            return footer.into_any_element();
        }

        let cancel_weak = weak.clone();
        footer = footer.child(
            Button::new("import-cancel")
                .ghost()
                .small()
                .label(tr("取消"))
                .on_click(move |_, window, cx| {
                    let _ = cancel_weak
                        .update(cx, |this, cx| this.close_import_wizard(window, cx));
                }),
        );
        if matches!(
            wizard.step,
            ImportStep::Options | ImportStep::Map | ImportStep::Confirm
        ) {
            let back_weak = weak.clone();
            footer = footer.child(
                Button::new("import-back")
                    .ghost()
                    .small()
                    .label(tr("上一步"))
                    .on_click(move |_, _, cx| {
                        let _ = back_weak.update(cx, |this, cx| this.import_back(cx));
                    }),
            );
        }
        let next_weak = weak.clone();
        let (label, enabled) = match wizard.step {
            ImportStep::File => (tr("下一步"), wizard.path.is_some()),
            ImportStep::Options => (tr("下一步"), !wizard.preview_loading),
            ImportStep::Map => (
                tr("下一步"),
                wizard
                    .mappings
                    .iter()
                    .any(|mapping| !mapping.target.trim().is_empty()),
            ),
            ImportStep::Confirm => {
                let is_production = self
                    .connections
                    .iter()
                    .find(|connection| connection.id == wizard.target.connection_id)
                    .is_some_and(|connection| {
                        connection.is_production_database(&wizard.target.database)
                    });
                let is_truncate = matches!(wizard.mode, TableImportMode::Truncate);
                let risk =
                    import_risk_policy(is_production, is_truncate, wizard.acknowledged_risk);
                (tr("开始导入"), risk.can_start)
            }
            ImportStep::Execute => (tr("关闭"), true),
        };
        let primary = !matches!(wizard.step, ImportStep::Execute);
        let mut button = Button::new("import-next")
            .small()
            .label(label);
        if primary {
            button = button.primary();
        }
        if !enabled {
            button = button.disabled(true);
        }
        footer = footer.child(button.on_click(move |_, window, cx| {
            let _ = next_weak.update(cx, |this, cx| this.import_next(window, cx));
        }));
        footer.into_any_element()
    }

    fn import_back(&mut self, cx: &mut Context<Self>) {
        let Some(wizard) = self.import_wizard.as_mut() else {
            return;
        };
        wizard.step = match wizard.step {
            ImportStep::Options => ImportStep::File,
            ImportStep::Map => ImportStep::Options,
            ImportStep::Confirm => ImportStep::Map,
            other => other,
        };
        wizard.error = None;
        cx.notify();
    }

    fn import_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wizard) = self.import_wizard.as_ref() else {
            return;
        };
        match wizard.step {
            ImportStep::File => {
                if wizard.path.is_some() {
                    if let Some(wizard) = self.import_wizard.as_mut() {
                        wizard.step = ImportStep::Options;
                    }
                }
                cx.notify();
            }
            ImportStep::Options => {
                self.request_import_preview(window, cx);
            }
            ImportStep::Map => {
                if let Some(wizard) = self.import_wizard.as_mut() {
                    wizard.step = ImportStep::Confirm;
                }
                cx.notify();
            }
            ImportStep::Confirm => self.start_import(window, cx),
            ImportStep::Execute => self.close_import_wizard(window, cx),
        }
    }

    fn pick_import_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("选择要导入的文件").into()),
        });
        cx.spawn_in(window, async move |weak, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(_) | Err(_) => return,
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            let _ = weak.update_in(cx, |this, window, cx| {
                this.set_import_file(path, window, cx);
            });
        })
        .detach();
    }

    fn set_import_file(&mut self, path: PathBuf, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(wizard) = self.import_wizard.as_mut() else {
            return;
        };
        if let Some(format) = ImportFormat::from_path(&path) {
            wizard.format = format;
        }
        wizard.path = Some(path);
        wizard.preview = None;
        wizard.preview_error = None;
        wizard.mappings.clear();
        cx.notify();
    }

    fn parse_options(&self, cx: &App) -> TableImportParseOptions {
        let Some(wizard) = self.import_wizard.as_ref() else {
            return TableImportParseOptions::default();
        };
        let delimiter = wizard.delimiter.read(cx).value().to_string();
        let decimal = wizard.decimal.read(cx).value().to_string();
        let title = number_input(&wizard.title_row.read(cx).value().to_string());
        let start = number_input(&wizard.start_row.read(cx).value().to_string());
        let end = number_input(&wizard.end_row.read(cx).value().to_string());
        // TSV is always a tab; only CSV and the custom delimited format read
        // the field. Passing the CSV comma to a TSV preview would split every
        // line into one column.
        let delimiter = match wizard.format {
            ImportFormat::Csv | ImportFormat::Delimited => first_char(&delimiter),
            _ => None,
        };
        let sql_dialect = self
            .connections
            .iter()
            .find(|connection| connection.id == wizard.target.connection_id)
            .and_then(|connection| {
                serde_json::from_value::<omdb_core::models::connection::DatabaseType>(
                    serde_json::json!(connection.db_type),
                )
                .ok()
            });
        TableImportParseOptions {
            delimiter,
            decimal_separator: first_char(&decimal),
            encoding: Some(wizard.encoding),
            has_header: None,
            title_row: Some(title),
            data_start_row: (start > 0).then_some(start),
            last_data_row: (end > 0).then_some(end),
            trim_values: Some(false),
            empty_string_as_null: Some(wizard.empty_as_null),
            null_literal: None,
            sheet_name: None,
            sheet_index: None,
            json_shape: Some(omdb_core::table_import::TableImportJsonShape::Auto),
            sql_dialect,
        }
    }

    fn request_import_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (path, format, epoch, target) = {
            let Some(wizard) = self.import_wizard.as_ref() else {
                return;
            };
            let Some(path) = wizard.path.clone() else {
                return;
            };
            (
                path,
                wizard.format.source(),
                NEXT_IMPORT_OP.fetch_add(1, Ordering::Relaxed),
                wizard.target.clone(),
            )
        };
        if let Some(wizard) = self.import_wizard.as_mut() {
            wizard.preview_loading = true;
            wizard.preview_error = None;
            wizard.preview_epoch = epoch;
        }
        let options = self.parse_options(cx);
        let request = TableImportPreviewRequest {
            file_path: path.to_string_lossy().to_string(),
            connection_id: Some(target.connection_id.clone()),
            database: Some(target.database.clone()),
            source_ref: None,
            source_format: Some(format),
            parse_options: options,
            preview_limit: Some(50),
        };
        let task = crate::api::spawn(cx, move || {
            crate::backend::preview_table_import(request)
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, _window, cx| {
                let Some(wizard) = this.import_wizard.as_mut() else {
                    return;
                };
                if wizard.preview_epoch != epoch {
                    return;
                }
                wizard.preview_loading = false;
                let mut mapped = false;
                match result {
                    Ok(preview) => {
                        wizard.preview = Some(preview);
                        wizard.preview_error = None;
                        mapped = true;
                    }
                    Err(error) => {
                        wizard.preview_error = Some(error);
                    }
                }
                if mapped {
                    this.rebuild_import_mappings();
                    if let Some(wizard) = this.import_wizard.as_mut() {
                        wizard.step = ImportStep::Map;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn rebuild_import_mappings(&mut self) {
        let Some(wizard) = self.import_wizard.as_mut() else {
            return;
        };
        let target_columns: Vec<String> = wizard.target.columns.clone();
        let Some(preview) = &wizard.preview else {
            return;
        };
        wizard.mappings = preview
            .columns
            .iter()
            .map(|source| {
                let target = target_columns
                    .iter()
                    .find(|column| column.eq_ignore_ascii_case(source))
                    .cloned()
                    .unwrap_or_default();
                ImportMapping {
                    source: source.clone(),
                    target,
                    value_source: ImportValueSource::Source,
                }
            })
            .collect();
    }

    fn map_import_in_order(&mut self) {
        let Some(wizard) = self.import_wizard.as_mut() else {
            return;
        };
        let target_columns: Vec<String> = wizard.target.columns.clone();
        for (index, mapping) in wizard.mappings.iter_mut().enumerate() {
            mapping.target = target_columns.get(index).cloned().unwrap_or_default();
        }
    }

    fn start_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wizard) = self.import_wizard.as_ref() else {
            return;
        };
        if wizard.busy {
            return;
        }
        let Some(path) = wizard.path.clone() else {
            return;
        };
        let target = wizard.target.clone();
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == target.connection_id)
            .cloned()
        else {
            if let Some(wizard) = self.import_wizard.as_mut() {
                wizard.error = Some(tr("连接不可用").to_string());
            }
            cx.notify();
            return;
        };
        if connection.is_read_only() {
            let message = tr("只读连接，禁止执行写操作").to_string();
            if let Some(wizard) = self.import_wizard.as_mut() {
                wizard.error = Some(message);
            }
            self.read_only_notice(cx);
            cx.notify();
            return;
        }
        let is_production = connection.is_production_database(&target.database);
        let is_truncate = matches!(wizard.mode, TableImportMode::Truncate);
        if !import_risk_policy(is_production, is_truncate, wizard.acknowledged_risk).can_start {
            if let Some(wizard) = self.import_wizard.as_mut() {
                wizard.error = Some(tr("请先勾选确认风险后再开始导入").to_string());
            }
            cx.notify();
            return;
        }
        let mappings: Vec<TableImportColumnMapping> = wizard
            .mappings
            .iter()
            .filter(|mapping| !mapping.target.trim().is_empty())
            .map(|mapping| TableImportColumnMapping {
                source_column: mapping.source.clone(),
                target_column: mapping.target.clone(),
                target_data_type: None,
                generator: mapping.value_source.generator().map(str::to_string),
            })
            .collect();
        if mappings.is_empty() {
            if let Some(wizard) = self.import_wizard.as_mut() {
                wizard.error = Some(tr("至少映射一个目标字段").to_string());
            }
            cx.notify();
            return;
        }
        let request = TableImportRequest {
            import_id: uuid::Uuid::new_v4().to_string(),
            connection_id: target.connection_id,
            database: target.database,
            schema: target.schema,
            table: target.table,
            file_path: path.to_string_lossy().to_string(),
            source_ref: None,
            source_format: Some(wizard.format.source()),
            parse_options: self.parse_options(cx),
            mappings,
            mode: wizard.mode.clone(),
            create_table: false,
            batch_size: 500,
            date_time_format: None,
            prepared_source: None,
            retain_source: true,
            conflict_policy: Some(wizard.conflict),
            skip_duplicate_rows: false,
            continue_on_error: wizard.continue_on_error,
        };
        if let Some(wizard) = self.import_wizard.as_mut() {
            wizard.busy = true;
            wizard.error = None;
            wizard.result = None;
            wizard.step = ImportStep::Execute;
        }
        let run = NEXT_IMPORT_OP.fetch_add(1, Ordering::Relaxed);
        if let Some(wizard) = self.import_wizard.as_mut() {
            wizard.run_epoch = run;
        }
        let task = crate::api::spawn(cx, move || crate::backend::import_table_file(request));
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                let Some(wizard) = this.import_wizard.as_mut() else {
                    return;
                };
                if wizard.run_epoch != run {
                    return;
                }
                wizard.busy = false;
                let succeeded = result.is_ok();
                let truncate = matches!(wizard.mode, TableImportMode::Truncate);
                match result {
                    Ok(summary) => wizard.result = Some(summary),
                    Err(error) => wizard.error = Some(error),
                }
                let target = wizard.target.clone();
                // Identity is the full table-tab key (kind + connection +
                // database + schema + table), not a display label or a bare
                // database/table pair. A successful import refreshes/invalidates
                // matching tabs; a failed Truncate import may already have
                // changed rows, so it does too. An Append-mode early error
                // leaves the table and its cache untouched.
                let plan = import_completion_plan(
                    &this.tabs,
                    this.active,
                    this.show_query,
                    &target.connection_id,
                    &target.database,
                    &target.schema,
                    &target.table,
                    succeeded,
                    truncate,
                );
                if !plan.invalidate_keys.is_empty() {
                    let invalidate: std::collections::HashSet<String> =
                        plan.invalidate_keys.into_iter().collect();
                    this.table_results
                        .retain(|key, _| !invalidate.contains(key));
                }
                if plan.active_reload.is_some() {
                    this.table_page = 1;
                    this.refresh_active(window, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn encoding_label(encoding: TableImportTextEncoding) -> &'static str {
    match encoding {
        TableImportTextEncoding::Auto => tr("自动检测"),
        TableImportTextEncoding::Utf8 => "UTF-8",
        TableImportTextEncoding::Gbk => "GBK / GB18030",
        TableImportTextEncoding::Utf16Le => "UTF-16 LE",
        TableImportTextEncoding::Utf16Be => "UTF-16 BE",
    }
}

fn conflict_label(policy: TableImportConflictPolicy) -> &'static str {
    match policy {
        TableImportConflictPolicy::Error => tr("停止并报错"),
        TableImportConflictPolicy::Skip => tr("跳过重复行"),
        TableImportConflictPolicy::UpdateExisting => tr("更新已有行"),
    }
}

fn field_with(label: gpui_kit::AnyElement, control: impl IntoElement) -> impl IntoElement {
    v_flex().gap_1().w_full().child(label).child(control)
}


const IMPORT_TITLE_LEFT: f32 = {
    #[cfg(target_os = "macos")]
    {
        80.
    }
    #[cfg(not(target_os = "macos"))]
    {
        12.
    }
};

/// The import wizard's own window. It hosts the state that lives on `Omdb`
/// and closes itself when the wizard is finished or cancelled.
pub(crate) struct ImportWindow {
    main: Entity<Omdb>,
    window_handle: Option<gpui_kit::AnyWindowHandle>,
    _observed: Subscription,
}

impl ImportWindow {
    fn new(main: Entity<Omdb>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&main, |this, main, cx| {
            if main.read(cx).import_wizard.is_none() {
                if let Some(handle) = this.window_handle {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    });
                }
            } else {
                cx.notify();
            }
        });
        Self {
            main,
            window_handle: None,
            _observed: observed,
        }
    }
}

impl Render for ImportWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(crate::fonts::active(cx).secondary_ui_rem()));
        let colors = cx.theme().colors;
        let title = {
            let main = self.main.read(cx);
            main.import_wizard
                .as_ref()
                .map(|wizard| format!("{} · {}", tr("导入数据"), wizard.target.table))
                .unwrap_or_else(|| tr("导入数据").to_string())
        };
        let parts = self
            .main
            .update(cx, |main, cx| main.import_wizard_parts(cx));
        let Some((body, footer)) = parts else {
            return v_flex().size_full().bg(colors.background);
        };
        div()
            .relative()
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .text_sm()
            .child(
                v_flex()
                    .size_full()
                    .pt(px(36.))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .p_4()
                            .child(body),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex_none()
                            .p_4()
                            .border_t_1()
                            .border_color(colors.border)
                            .child(footer),
                    ),
            )
            .child(
                div()
                    .id("import-titlebar-drag")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h_9()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.start_window_move()
                    })
                    .on_click(|event, window, _| {
                        if event.click_count() >= 2 {
                            window.zoom_window();
                        }
                    })
                    .child(
                        div()
                            .h_full()
                            .pl(px(IMPORT_TITLE_LEFT))
                            .flex()
                            .items_center()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.foreground)
                            .child(title),
                    ),
            )
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn table_tab(
        key: &str,
        connection_id: &str,
        database: &str,
        schema: &str,
        table: &str,
    ) -> Tab {
        Tab {
            kind: TabKind::Table,
            key: key.to_string(),
            title: table.to_string(),
            connection_id: connection_id.to_string(),
            database: database.to_string(),
            schema: schema.to_string(),
            table: table.to_string(),
        }
    }

    #[test]
    fn import_risk_policy_requires_ack_for_production_and_truncate() {
        let plain = import_risk_policy(false, false, false);
        assert!(!plain.requires_acknowledgment);
        assert!(plain.can_start);

        let production = import_risk_policy(true, false, false);
        assert!(production.requires_acknowledgment);
        assert!(!production.can_start);
        assert!(import_risk_policy(true, false, true).can_start);

        let truncate = import_risk_policy(false, true, false);
        assert!(truncate.requires_acknowledgment);
        assert!(!truncate.can_start);
        assert!(import_risk_policy(false, true, true).can_start);

        let both = import_risk_policy(true, true, true);
        assert!(both.is_production && both.is_truncate && both.can_start);
    }

    #[test]
    fn switching_into_truncate_clears_previous_acknowledgment() {
        assert!(!acknowledgment_after_mode_choice(TableImportMode::Truncate, true));
        assert!(acknowledgment_after_mode_choice(TableImportMode::Append, true));
    }

    #[test]
    fn completion_plan_matches_full_table_identity_and_filters_failures() {
        let tabs = vec![
            table_tab("target", "conn", "db", "public", "users"),
            table_tab("other-schema", "conn", "db", "other", "users"),
            Tab {
                kind: TabKind::Database,
                key: "db-tab".into(),
                title: "db".into(),
                connection_id: "conn".into(),
                database: "db".into(),
                schema: "public".into(),
                table: "users".into(),
            },
            table_tab("target-2", "conn", "db", "public", "users"),
        ];

        let ok = import_completion_plan(
            &tabs,
            Some(0),
            false,
            "conn",
            "db",
            "public",
            "users",
            true,
            false,
        );
        assert_eq!(ok.active_reload, Some(0));
        assert_eq!(ok.invalidate_keys, vec!["target".to_string(), "target-2".to_string()]);

        // Append-mode failure: no refresh, no invalidation.
        let append_err = import_completion_plan(
            &tabs,
            Some(0),
            false,
            "conn",
            "db",
            "public",
            "users",
            false,
            false,
        );
        assert_eq!(append_err, ImportCompletionPlan::default());

        // Truncate-mode failure: still refresh/invalidate because rows may have changed.
        let truncate_err = import_completion_plan(
            &tabs,
            None,
            false,
            "conn",
            "db",
            "public",
            "users",
            false,
            true,
        );
        assert_eq!(truncate_err.active_reload, None);
        assert_eq!(truncate_err.invalidate_keys, vec!["target".to_string(), "target-2".to_string()]);

        // A query tab in front never triggers an active table reload.
        let query_active = import_completion_plan(
            &tabs,
            Some(1),
            true,
            "conn",
            "db",
            "public",
            "users",
            true,
            false,
        );
        assert_eq!(query_active.active_reload, None);
        assert_eq!(query_active.invalidate_keys.len(), 2);
    }
}
