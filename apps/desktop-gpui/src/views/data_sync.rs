//! Data Sync (`数据同步`) main-window tab supporting both row-level Diff Sync
//! (`omdb_core::data_compare`) and Bulk Transfer (`omdb_core::transfer_runner`).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::tab::{Tab as UiTab, TabBar};
use gpui_kit::component::Disableable;
use gpui_kit::Subscription;
use omdb_core::data_compare::DataCompareSyncPlan;
use omdb_core::models::connection::DatabaseType;
use omdb_core::transfer::{TransferMode, TransferProgress, TransferStatus};

use super::sync_common::{
    endpoint_strip_for, exec_log_panel, find_connection, reload_connections, spawn_channel_loop,
    sql_preview_panel, SqlLogItem, SyncEndpointsState, SyncHost,
};
use crate::sync_backend::{
    self, BulkTransferOptions, DataTableCompareEntry, SyncEndpoint,
};
use crate::ui::controls::{accent_switch, compact_select, integrated_search_header, status_tag};
use crate::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DataSyncMode {
    Diff,
    Transfer,
}

impl DataSyncMode {
    const ALL: [Self; 2] = [Self::Diff, Self::Transfer];

    fn label(self) -> &'static str {
        match self {
            Self::Diff => tr("差异对比同步"),
            Self::Transfer => tr("整表批量传输"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DataDiffPane {
    Details,
    SyncSql,
    Logs,
}

fn transfer_mode_label(mode: &TransferMode) -> &'static str {
    match mode {
        TransferMode::Append => tr("追加"),
        TransferMode::Upsert => tr("按主键更新插入"),
        TransferMode::Overwrite => tr("清空重写"),
    }
}

const TRANSFER_MODES: [TransferMode; 3] = [
    TransferMode::Append,
    TransferMode::Upsert,
    TransferMode::Overwrite,
];

const BATCH_SIZES: [usize; 4] = [500, 1000, 2000, 5000];

fn format_json_cell(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "NULL".to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[derive(Clone)]
struct TransferTableLog {
    table: String,
    rows: u64,
    total_rows: Option<u64>,
    done: bool,
    error: Option<String>,
}

pub(crate) struct DataSyncView {
    mode: DataSyncMode,
    endpoints: SyncEndpointsState,
    source_tables: Vec<String>,
    target_table_names: HashSet<String>,
    loading_source_tables: bool,
    loading_target_tables: bool,
    checked_tables: HashSet<String>,
    selected_table: Option<String>,
    search: Entity<InputState>,
    query: String,

    // Diff Sync options & state
    include_insert: bool,
    include_update: bool,
    include_delete: bool,
    ignore_foreign_key_checks: bool,
    comparing: bool,
    compare_completed: usize,
    compare_total: usize,
    compare_current: String,
    compare_cancel: Option<Arc<AtomicBool>>,
    compare_entries: HashMap<String, DataTableCompareEntry>,
    compared_table_order: Vec<String>,
    target_db_type: Option<DatabaseType>,
    target_schema_eff: Option<String>,
    diff_plan: Option<DataCompareSyncPlan>,
    diff_pane: DataDiffPane,
    copied_sql: bool,

    // Diff SQL Execution state
    executing_sql: bool,
    exec_cancel: Option<Arc<AtomicBool>>,
    exec_logs: Vec<SqlLogItem>,
    exec_total: usize,

    // Bulk Transfer options & state
    transfer_mode: TransferMode,
    transfer_batch_size: usize,
    transfer_create_table: bool,
    transfer_sort_by_fk: bool,
    transfer_ignore_fk: bool,
    transferring: bool,
    active_transfer_id: Option<String>,
    transfer_table_index: usize,
    transfer_total_tables: usize,
    transfer_current_table: String,
    transfer_current_rows: u64,
    transfer_current_total: Option<u64>,
    transfer_logs: Vec<TransferTableLog>,

    pending_confirm: bool,
    error: Option<String>,
    notice: Option<String>,
    _search: Subscription,
}

impl SyncHost for DataSyncView {
    fn endpoints(&self) -> &SyncEndpointsState {
        &self.endpoints
    }

    fn endpoints_mut(&mut self) -> &mut SyncEndpointsState {
        &mut self.endpoints
    }

    fn on_endpoints_error(&mut self, err: String) {
        self.error = Some(err);
    }

    fn on_connection_will_change(&mut self, is_source: bool) {
        if is_source {
            self.source_tables.clear();
            self.checked_tables.clear();
            self.selected_table = None;
        } else {
            self.target_table_names.clear();
            self.target_db_type = None;
            self.target_schema_eff = None;
        }
        self.clear_diff_results();
    }

    fn on_database_or_schema_will_change(&mut self, _is_source: bool) {
        self.clear_diff_results();
    }

    fn on_endpoint_ready(&mut self, is_source: bool, cx: &mut Context<Self>) {
        self.load_tables_for_side(is_source, cx);
    }
}

impl DataSyncView {
    pub(crate) fn new(
        initial_source: Option<SyncEndpoint>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("筛选数据表…")));
        let search_sub = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = this.search.read(cx).value().to_string();
                cx.notify();
            }
        });
        let view = Self {
            mode: DataSyncMode::Diff,
            endpoints: SyncEndpointsState::default(),
            source_tables: Vec::new(),
            target_table_names: HashSet::new(),
            loading_source_tables: false,
            loading_target_tables: false,
            checked_tables: HashSet::new(),
            selected_table: None,
            search,
            query: String::new(),
            include_insert: true,
            include_update: true,
            include_delete: false,
            ignore_foreign_key_checks: true,
            comparing: false,
            compare_completed: 0,
            compare_total: 0,
            compare_current: String::new(),
            compare_cancel: None,
            compare_entries: HashMap::new(),
            compared_table_order: Vec::new(),
            target_db_type: None,
            target_schema_eff: None,
            diff_plan: None,
            diff_pane: DataDiffPane::Details,
            copied_sql: false,
            executing_sql: false,
            exec_cancel: None,
            exec_logs: Vec::new(),
            exec_total: 0,
            transfer_mode: TransferMode::Upsert,
            transfer_batch_size: 1000,
            transfer_create_table: true,
            transfer_sort_by_fk: true,
            transfer_ignore_fk: true,
            transferring: false,
            active_transfer_id: None,
            transfer_table_index: 0,
            transfer_total_tables: 0,
            transfer_current_table: String::new(),
            transfer_current_rows: 0,
            transfer_current_total: None,
            transfer_logs: Vec::new(),
            pending_confirm: false,
            error: None,
            notice: None,
            _search: search_sub,
        };
        reload_connections::<Self>(initial_source, cx);
        view
    }

    fn is_busy(&self) -> bool {
        self.comparing || self.executing_sql || self.transferring
    }

    fn load_tables_for_side(&mut self, is_source: bool, cx: &mut Context<Self>) {
        let endpoint = if is_source {
            self.endpoints.source.to_endpoint()
        } else {
            self.endpoints.target.to_endpoint()
        };
        if !endpoint.is_ready() {
            return;
        }
        if is_source {
            self.loading_source_tables = true;
        } else {
            self.loading_target_tables = true;
        }
        let ep_clone = endpoint.clone();
        let task = cx
            .background_executor()
            .spawn(async move { sync_backend::list_tables(ep_clone) });
        cx.spawn(async move |weak, cx| {
            let res = task.await;
            let _ = weak.update(cx, |this, cx| {
                let current_ep = if is_source {
                    this.endpoints.source.to_endpoint()
                } else {
                    this.endpoints.target.to_endpoint()
                };
                if current_ep != endpoint {
                    return;
                }
                if is_source {
                    this.loading_source_tables = false;
                } else {
                    this.loading_target_tables = false;
                }
                match res {
                    Ok(items) => {
                        let names: Vec<String> = items
                            .into_iter()
                            .filter(|t| !t.table_type.eq_ignore_ascii_case("VIEW"))
                            .map(|t| t.name)
                            .collect();
                        if is_source {
                            this.checked_tables = names.iter().cloned().collect();
                            this.selected_table = names.first().cloned();
                            this.source_tables = names;
                        } else {
                            this.target_table_names = names.into_iter().collect();
                        }
                    }
                    Err(err) => {
                        this.error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear_diff_results(&mut self) {
        self.compare_entries.clear();
        self.compared_table_order.clear();
        self.diff_plan = None;
        self.pending_confirm = false;
        self.error = None;
        self.notice = None;
    }

    fn target_has_table(&self, name: &str) -> bool {
        self.target_table_names
            .iter()
            .any(|t| t.eq_ignore_ascii_case(name))
    }

    fn rebuild_diff_plan(&mut self) {
        let Some(target_db) = self.target_db_type else {
            return;
        };
        let target_driver_profile = find_connection(
            &self.endpoints.connections,
            &self.endpoints.target.connection_id,
        )
        .and_then(|c| c.driver_profile.as_deref());
        let order = if self.compared_table_order.is_empty() {
            &self.source_tables
        } else {
            &self.compared_table_order
        };
        let entries: Vec<DataTableCompareEntry> = order
            .iter()
            .filter_map(|t| self.compare_entries.get(t).cloned())
            .collect();
        if entries.is_empty() {
            self.diff_plan = None;
            return;
        }
        self.diff_plan = Some(sync_backend::rebuild_data_sync_plan(
            &entries,
            &self.checked_tables,
            self.include_insert,
            self.include_update,
            self.include_delete,
            target_db,
            target_driver_profile,
            self.target_schema_eff.as_deref(),
            self.ignore_foreign_key_checks,
        ));
        self.pending_confirm = false;
    }

    fn start_diff_compare(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let source = self.endpoints.source.to_endpoint();
        let target = self.endpoints.target.to_endpoint();
        if !source.is_ready() || !target.is_ready() {
            self.error = Some(tr("请先选择完整的源端和目标端连接与数据库").to_string());
            cx.notify();
            return;
        }
        let tables: Vec<String> = self
            .source_tables
            .iter()
            .filter(|t| self.checked_tables.contains(*t))
            .cloned()
            .collect();
        if tables.is_empty() {
            self.error = Some(tr("请至少选择一张需要对比的数据表").to_string());
            cx.notify();
            return;
        }

        let cancel = Arc::new(AtomicBool::new(false));
        let target_names = self.target_table_names.clone();
        match sync_backend::start_compare_tables_data(
            source,
            target,
            tables.clone(),
            target_names,
            cancel.clone(),
        ) {
            Ok(rx) => {
                self.comparing = true;
                self.compare_completed = 0;
                self.compare_total = tables.len();
                self.compare_current.clear();
                self.compare_cancel = Some(cancel);
                self.compare_entries.clear();
                self.compared_table_order.clear();
                self.diff_plan = None;
                self.pending_confirm = false;
                self.error = None;
                self.notice = None;
                cx.notify();

                spawn_channel_loop(
                    cx,
                    rx,
                    |progress| progress.finished,
                    |this, progress, _| {
                        this.compare_completed = progress.completed;
                        this.compare_total = progress.total;
                        this.compare_current = progress.current_table;
                        if let Some(db) = progress.target_db_type {
                            this.target_db_type = Some(db);
                        }
                        if progress.target_schema.is_some() {
                            this.target_schema_eff = progress.target_schema;
                        }
                        if let Some(entry) = progress.entry {
                            if this.selected_table.is_none() {
                                this.selected_table = Some(entry.table_name.clone());
                            }
                            if !this.compared_table_order.contains(&entry.table_name) {
                                this.compared_table_order.push(entry.table_name.clone());
                            }
                            this.compare_entries.insert(entry.table_name.clone(), entry);
                        }
                        if progress.finished {
                            this.comparing = false;
                            this.compare_cancel = None;
                            this.rebuild_diff_plan();
                            if progress.cancelled {
                                this.notice = Some(tr("已停止数据对比").to_string());
                            } else if let Some(err) = progress.error {
                                this.error = Some(err);
                            } else {
                                this.notice = Some(tr("数据对比完成").to_string());
                            }
                        }
                    },
                    |this, _| {
                        this.comparing = false;
                        this.compare_cancel = None;
                        this.rebuild_diff_plan();
                    },
                );
            }
            Err(err) => {
                self.error = Some(err);
                cx.notify();
            }
        }
    }

    fn request_primary_action(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let target_conn = find_connection(
            &self.endpoints.connections,
            &self.endpoints.target.connection_id,
        );
        if target_conn.is_some_and(|c| c.read_only) {
            self.error = Some(tr("目标连接为只读连接，无法写入目标数据").to_string());
            cx.notify();
            return;
        }
        let target_database = self.endpoints.target.database.clone();
        let is_prod = target_conn.is_some_and(|c| {
            sync_backend::connection_item_is_production_database(c, &target_database)
        });

        match self.mode {
            DataSyncMode::Diff => {
                let has_sql = self
                    .diff_plan
                    .as_ref()
                    .is_some_and(|p| !p.sync_sql.trim().is_empty());
                if !has_sql {
                    self.error = Some(tr("当前没有需要同步的数据差异 SQL").to_string());
                    cx.notify();
                    return;
                }
                let delete_count = self
                    .diff_plan
                    .as_ref()
                    .map(|p| p.delete_count)
                    .unwrap_or(0);
                if (is_prod || delete_count > 0) && !self.pending_confirm {
                    self.pending_confirm = true;
                    self.diff_pane = DataDiffPane::SyncSql;
                    cx.notify();
                    return;
                }
                self.run_diff_execute(cx);
            }
            DataSyncMode::Transfer => {
                if self.checked_tables.is_empty() {
                    self.error = Some(tr("请先选择要传输的数据表").to_string());
                    cx.notify();
                    return;
                }
                if !self.endpoints.source.to_endpoint().is_ready()
                    || !self.endpoints.target.to_endpoint().is_ready()
                {
                    self.error = Some(tr("请先选择完整的源端和目标端连接与数据库").to_string());
                    cx.notify();
                    return;
                }
                if (is_prod || self.transfer_mode == TransferMode::Overwrite)
                    && !self.pending_confirm
                {
                    self.pending_confirm = true;
                    cx.notify();
                    return;
                }
                self.run_bulk_transfer(cx);
            }
        }
    }

    fn run_diff_execute(&mut self, cx: &mut Context<Self>) {
        let (Some(plan), Some(target_db)) = (self.diff_plan.as_ref(), self.target_db_type) else {
            return;
        };
        let sql = plan.sync_sql.clone();
        let target = self.endpoints.target.to_endpoint();
        let cancel = Arc::new(AtomicBool::new(false));
        match sync_backend::start_execute_sql_script(target, target_db, sql.clone(), cancel.clone())
        {
            Ok(rx) => {
                self.pending_confirm = false;
                self.executing_sql = true;
                self.exec_cancel = Some(cancel);
                self.exec_logs.clear();
                self.exec_total = sync_backend::split_statements(&sql, target_db).len();
                self.diff_pane = DataDiffPane::Logs;
                self.error = None;
                self.notice = None;
                cx.notify();

                spawn_channel_loop(
                    cx,
                    rx,
                    |event| event.finished,
                    |this, event, _| {
                        if !event.sql.is_empty() || event.error.is_some() {
                            this.exec_logs.push(SqlLogItem::from(&event));
                        }
                        if event.finished {
                            this.executing_sql = false;
                            this.exec_cancel = None;
                            if event.cancelled {
                                this.notice = Some(tr("已停止数据同步执行").to_string());
                            } else if let Some(err) = event.error {
                                this.error = Some(err);
                            } else {
                                this.notice = Some(tr("数据差异同步执行完成").to_string());
                            }
                        }
                    },
                    |this, _| {
                        this.executing_sql = false;
                        this.exec_cancel = None;
                    },
                );
            }
            Err(err) => {
                self.error = Some(err);
                cx.notify();
            }
        }
    }

    fn run_bulk_transfer(&mut self, cx: &mut Context<Self>) {
        let tables: Vec<String> = self
            .source_tables
            .iter()
            .filter(|t| self.checked_tables.contains(*t))
            .cloned()
            .collect();
        let options = BulkTransferOptions {
            tables: tables.clone(),
            mode: self.transfer_mode.clone(),
            create_table: self.transfer_create_table,
            sort_by_fk: self.transfer_sort_by_fk,
            ignore_foreign_key_checks: self.transfer_ignore_fk,
            batch_size: self.transfer_batch_size,
        };
        let source = self.endpoints.source.to_endpoint();
        let target = self.endpoints.target.to_endpoint();
        match sync_backend::start_bulk_transfer(source, target, options) {
            Ok((transfer_id, rx)) => {
                self.pending_confirm = false;
                self.transferring = true;
                self.active_transfer_id = Some(transfer_id);
                self.transfer_table_index = 0;
                self.transfer_total_tables = tables.len();
                self.transfer_current_table.clear();
                self.transfer_current_rows = 0;
                self.transfer_current_total = None;
                self.transfer_logs.clear();
                self.error = None;
                self.notice = None;
                cx.notify();

                spawn_channel_loop(
                    cx,
                    rx,
                    |progress| progress.terminal,
                    |this, progress, cx| this.apply_transfer_progress(progress, cx),
                    |this, _| {
                        this.transferring = false;
                        this.active_transfer_id = None;
                    },
                );
            }
            Err(err) => {
                self.error = Some(err);
                cx.notify();
            }
        }
    }

    fn apply_transfer_progress(&mut self, progress: TransferProgress, cx: &mut Context<Self>) {
        self.transfer_table_index = progress.table_index;
        self.transfer_total_tables = progress.total_tables.max(self.transfer_total_tables);
        if !progress.table.is_empty() {
            self.transfer_current_table = progress.table.clone();
        }
        self.transfer_current_rows = progress.rows_transferred;
        self.transfer_current_total = progress.total_rows;

        if !progress.table.is_empty() {
            let done = matches!(
                progress.status,
                TransferStatus::TableDone | TransferStatus::Done
            );
            let err = progress.error.clone();
            if let Some(existing) = self
                .transfer_logs
                .iter_mut()
                .find(|item| item.table == progress.table)
            {
                existing.rows = progress.rows_transferred;
                existing.total_rows = progress.total_rows;
                existing.done = done || existing.done;
                if err.is_some() {
                    existing.error = err;
                }
            } else {
                self.transfer_logs.push(TransferTableLog {
                    table: progress.table.clone(),
                    rows: progress.rows_transferred,
                    total_rows: progress.total_rows,
                    done,
                    error: err,
                });
            }
        }

        if progress.terminal {
            self.transferring = false;
            self.active_transfer_id = None;
            match progress.status {
                TransferStatus::Done => {
                    self.notice = Some(tr("整表批量传输完成").to_string());
                    self.load_tables_for_side(false, cx);
                }
                TransferStatus::Cancelled => {
                    self.notice = Some(tr("已取消批量传输").to_string());
                }
                TransferStatus::Error => {
                    self.error = progress
                        .error
                        .or_else(|| Some(tr("批量传输失败").to_string()));
                }
                _ => {}
            }
        }
        cx.notify();
    }

    fn stop_active_operation(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = &self.compare_cancel {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(flag) = &self.exec_cancel {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(id) = self.active_transfer_id.clone() {
            sync_backend::cancel_bulk_transfer(id);
        }
        cx.notify();
    }

    fn copy_diff_sql(&mut self, sql: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql));
        self.copied_sql = true;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(2))
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.copied_sql = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn render_table_diff_detail(
        &self,
        colors: gpui_kit::component::ThemeColor,
        mono: &str,
        cx: &Context<Self>,
    ) -> gpui_kit::AnyElement {
        if self.comparing && self.compare_entries.is_empty() {
            return v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .p_6()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .child(trf(
                            "正在对比数据 ({done}/{total})：{table}",
                            &[
                                ("done", self.compare_completed.to_string()),
                                ("total", self.compare_total.to_string()),
                                ("table", self.compare_current.clone()),
                            ],
                        )),
                )
                .into_any_element();
        }

        let Some(selected_name) = self.selected_table.as_ref() else {
            return v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .p_6()
                .child(
                    div()
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .child(tr("选择源端与目标端表后，点击「开始对比」查看行级数据差异")),
                )
                .into_any_element();
        };

        let Some(entry) = self.compare_entries.get(selected_name) else {
            return v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .p_6()
                .child(
                    div()
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .child(tr("点击「开始对比」以对比所选表的数据差异")),
                )
                .into_any_element();
        };

        let mut container = v_flex()
            .id("data-sync-detail-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p_4()
            .gap_3();

        container = container.child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .font_family(SharedString::from(mono.to_string()))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(entry.table_name.clone()),
                )
                .child(if entry.target_exists {
                    status_tag(tr("双方均有"), colors.muted_foreground, colors)
                } else {
                    status_tag(tr("目标缺失"), colors.warning, colors)
                }),
        );

        if let Some(err) = entry.error.as_ref() {
            let weak = cx.entity().downgrade();
            return container.child(
                v_flex()
                    .w_full()
                    .p_3()
                    .gap_2()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.danger.opacity(0.4))
                    .bg(colors.danger.opacity(0.08))
                    .child(div().text_xs().text_color(colors.danger).child(err.clone()))
                    .child(
                        h_flex().child(
                            Button::new("data-sync-switch-transfer")
                                .outline()
                                .xsmall()
                                .label(tr("切换到整表批量传输"))
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.mode = DataSyncMode::Transfer;
                                        this.pending_confirm = false;
                                        cx.notify();
                                    });
                                }),
                        ),
                    ),
            )
            .into_any_element();
        }

        let Some(prep) = entry.preparation.as_ref() else {
            return container.into_any_element();
        };

        container = container.child(
            h_flex()
                .gap_3()
                .flex_wrap()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(trf(
                    "源表 {count} 行",
                    &[("count", prep.source_row_count.to_string())],
                ))
                .child(trf(
                    "目标表 {count} 行",
                    &[("count", prep.target_row_count.to_string())],
                ))
                .child(status_tag(
                    format!("+{}", prep.result.added.len()),
                    colors.success,
                    colors,
                ))
                .child(status_tag(
                    format!("~{}", prep.result.modified.len()),
                    colors.warning,
                    colors,
                ))
                .child(status_tag(
                    format!("-{}", prep.result.removed.len()),
                    colors.danger,
                    colors,
                )),
        );

        if prep.source_truncated || prep.target_truncated || !prep.sync_eligible {
            container = container.child(
                div()
                    .p_2p5()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.warning.opacity(0.4))
                    .bg(colors.warning.opacity(0.1))
                    .text_xs()
                    .text_color(colors.foreground)
                    .child(trf(
                        "数据量超出单表行对比预算（上限 {budget} 行），当前仅展示采样/截断差异，已禁用自动生成同步 SQL；建议使用「整表批量传输」。",
                        &[("budget", prep.row_budget.to_string())],
                    )),
            );
        }

        if prep.result.added.is_empty()
            && prep.result.modified.is_empty()
            && prep.result.removed.is_empty()
        {
            return container
                .child(
                    div()
                        .p_4()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.border)
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(tr("该表数据完全一致")),
                )
                .into_any_element();
        }

        let render_row_preview = |pairs: Vec<(&String, &serde_json::Value)>| -> String {
            pairs
                .into_iter()
                .take(5)
                .map(|(k, v)| format!("{k}={}", format_json_cell(v)))
                .collect::<Vec<_>>()
                .join(" · ")
        };

        if !prep.result.added.is_empty() {
            let mut card = v_flex()
                .w_full()
                .rounded(px(ui::tokens::CONTROL_RADIUS))
                .border_1()
                .border_color(colors.border)
                .child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .border_b_1()
                        .border_color(colors.border)
                        .bg(crate::theme::raised())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(trf(
                            "新增行（{count}）",
                            &[("count", prep.result.added.len().to_string())],
                        )),
                );
            for row in prep.result.added.iter().take(100) {
                let mut pairs: Vec<(&String, &serde_json::Value)> = row.values.iter().collect();
                pairs.sort_by(|a, b| a.0.cmp(b.0));
                card = card.child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .gap_2()
                        .border_b_1()
                        .border_color(colors.border.opacity(0.5))
                        .child(status_tag("INSERT", colors.success, colors))
                        .child(
                            div()
                                .font_family(SharedString::from(mono.to_string()))
                                .text_xs()
                                .truncate()
                                .child(render_row_preview(pairs)),
                        ),
                );
            }
            container = container.child(card);
        }

        if !prep.result.modified.is_empty() {
            let mut card = v_flex()
                .w_full()
                .rounded(px(ui::tokens::CONTROL_RADIUS))
                .border_1()
                .border_color(colors.border)
                .child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .border_b_1()
                        .border_color(colors.border)
                        .bg(crate::theme::raised())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(trf(
                            "修改行（{count}）",
                            &[("count", prep.result.modified.len().to_string())],
                        )),
                );
            for row in prep.result.modified.iter().take(100) {
                let changes_str = row
                    .changes
                    .iter()
                    .take(4)
                    .map(|c| {
                        format!(
                            "{}: {} → {}",
                            c.column,
                            format_json_cell(&c.target),
                            format_json_cell(&c.source)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                card = card.child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .gap_2()
                        .border_b_1()
                        .border_color(colors.border.opacity(0.5))
                        .child(status_tag("UPDATE", colors.warning, colors))
                        .child(
                            div()
                                .font_family(SharedString::from(mono.to_string()))
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(format!("[{}]", row.key)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(SharedString::from(mono.to_string()))
                                .text_xs()
                                .truncate()
                                .child(changes_str),
                        ),
                );
            }
            container = container.child(card);
        }

        if !prep.result.removed.is_empty() {
            let mut card = v_flex()
                .w_full()
                .rounded(px(ui::tokens::CONTROL_RADIUS))
                .border_1()
                .border_color(colors.border)
                .child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .border_b_1()
                        .border_color(colors.border)
                        .bg(crate::theme::raised())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(trf(
                            "删除行（{count}）",
                            &[("count", prep.result.removed.len().to_string())],
                        )),
                );
            for row in prep.result.removed.iter().take(100) {
                let mut pairs: Vec<(&String, &serde_json::Value)> =
                    row.key_values.iter().collect();
                pairs.sort_by(|a, b| a.0.cmp(b.0));
                card = card.child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .gap_2()
                        .border_b_1()
                        .border_color(colors.border.opacity(0.5))
                        .child(status_tag("DELETE", colors.danger, colors))
                        .child(
                            div()
                                .font_family(SharedString::from(mono.to_string()))
                                .text_xs()
                                .truncate()
                                .child(render_row_preview(pairs)),
                        ),
                );
            }
            container = container.child(card);
        }

        container.into_any_element()
    }

    fn render_transfer_workspace(
        &self,
        colors: gpui_kit::component::ThemeColor,
        mono: &str,
    ) -> gpui_kit::Div {
        let total = self.transfer_total_tables;
        let done = self.transfer_logs.iter().filter(|l| l.done).count();
        let ratio = if total == 0 {
            0.0
        } else {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        };
        let has_err = self.transfer_logs.iter().any(|l| l.error.is_some());

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .w_full()
            .child(
                v_flex()
                    .p_4()
                    .gap_2()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(if self.transferring {
                                trf(
                                    "正在传输（{index}/{total}）：{table}",
                                    &[
                                        ("index", (self.transfer_table_index + 1).min(total).to_string()),
                                        ("total", total.to_string()),
                                        ("table", self.transfer_current_table.clone()),
                                    ],
                                )
                            } else if !self.transfer_logs.is_empty() {
                                trf(
                                    "传输进度：{done} / {total} 张表",
                                    &[
                                        ("done", done.to_string()),
                                        ("total", total.to_string()),
                                    ],
                                )
                            } else {
                                tr("准备就绪：从左侧勾选需要传输的表，配置模式后点击「开始传输」").to_string()
                            })
                            .when(self.transferring, |this| {
                                let rows_txt = match self.transfer_current_total {
                                    Some(t) => format!("{} / {} 行", self.transfer_current_rows, t),
                                    None => format!("{} 行", self.transfer_current_rows),
                                };
                                this.child(rows_txt)
                            }),
                    )
                    .when(total > 0, |this| {
                        this.child(
                            Progress::new("data-transfer-progress")
                                .value(ratio * 100.0)
                                .color(if has_err {
                                    colors.danger
                                } else {
                                    colors.success
                                }),
                        )
                    }),
            )
            .child(if self.transfer_logs.is_empty() {
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .child(
                        div()
                            .text_sm()
                            .text_color(colors.muted_foreground)
                            .child(tr("整表批量传输适合大表同步、无主键表或全量初始化")),
                    )
                    .into_any_element()
            } else {
                v_flex()
                    .id("data-transfer-log-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .children(self.transfer_logs.iter().map(|item| {
                        let status_color = if item.error.is_some() {
                            colors.danger
                        } else if item.done {
                            colors.success
                        } else {
                            colors.blue
                        };
                        let rows_desc = match item.total_rows {
                            Some(t) => format!("{} / {} 行", item.rows, t),
                            None => format!("{} 行", item.rows),
                        };
                        v_flex()
                            .px_4()
                            .py_2()
                            .gap_1()
                            .border_b_1()
                            .border_color(colors.border.opacity(0.55))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(7.))
                                            .h(px(7.))
                                            .rounded(px(99.))
                                            .flex_none()
                                            .bg(status_color),
                                    )
                                    .child(
                                        div()
                                            .font_family(SharedString::from(mono.to_string()))
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(item.table.clone()),
                                    )
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(colors.muted_foreground)
                                            .child(rows_desc),
                                    ),
                            )
                            .when_some(item.error.clone(), |this, err| {
                                this.child(
                                    div()
                                        .pl_4()
                                        .text_xs()
                                        .text_color(colors.danger)
                                        .child(err),
                                )
                            })
                    }))
                    .into_any_element()
            })
    }
}

impl Render for DataSyncView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let busy = self.is_busy();
        let target_conn = find_connection(
            &self.endpoints.connections,
            &self.endpoints.target.connection_id,
        );
        let target_is_readonly = target_conn.is_some_and(|c| c.read_only);
        let active_target_db = target_conn.map(|c| c.db_type).or(self.target_db_type);
        let active_target_profile = target_conn.and_then(|c| c.driver_profile.as_deref());
        let diff_supports_fk_toggle = active_target_db.is_some_and(|db| {
            omdb_core::data_compare::supports_data_sync_foreign_key_check_toggle(
                db,
                active_target_profile,
            )
        });
        let transfer_supports_fk_toggle = active_target_db.is_some_and(|db| {
            omdb_core::data_compare::supports_mysql_foreign_key_check_toggle(
                db,
                active_target_profile,
            )
        });
        let endpoints_ready = self.endpoints.source.to_endpoint().is_ready()
            && self.endpoints.target.to_endpoint().is_ready();

        let weak = cx.entity().downgrade();
        let active_mode = self.mode;
        let w_mode = weak.clone();
        let mode_btn = compact_select("data-sync-mode", active_mode.label(), false, None, cx)
            .disabled(busy)
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for m in DataSyncMode::ALL {
                    let w = w_mode.clone();
                    menu = menu.item(
                        PopupMenuItem::new(m.label())
                            .checked(active_mode == m)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    this.mode = m;
                                    this.pending_confirm = false;
                                    this.error = None;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

        let diff_sql = self
            .diff_plan
            .as_ref()
            .map(|p| p.sync_sql.clone())
            .unwrap_or_default();
        let diff_stmt_count = self
            .diff_plan
            .as_ref()
            .map(|p| p.statement_count)
            .unwrap_or(0);

        // 1. Header bar
        let header = h_flex()
            .h_10()
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(tr("数据同步")))
            .child(mode_btn)
            .child(div().flex_1())
            .child(
                Button::new("data-sync-reload-conns")
                    .ghost()
                    .small()
                    .disabled(busy)
                    .label(tr("刷新连接"))
                    .on_click(cx.listener(|_, _, _, cx| reload_connections::<Self>(None, cx))),
            )
            .when(self.mode == DataSyncMode::Diff && !busy, |this| {
                let btn = Button::new("data-sync-compare")
                    .small()
                    .disabled(!endpoints_ready || self.checked_tables.is_empty())
                    .label(tr("开始对比"))
                    .on_click(cx.listener(|this, _, _, cx| this.start_diff_compare(cx)));
                let btn = if self.compare_entries.is_empty() {
                    btn.primary()
                } else {
                    btn.outline()
                };
                this.child(btn).child(
                    Button::new("data-sync-apply-diff")
                        .primary()
                        .small()
                        .disabled(diff_sql.trim().is_empty() || target_is_readonly)
                        .label(tr("执行同步"))
                        .on_click(cx.listener(|this, _, _, cx| this.request_primary_action(cx))),
                )
            })
            .when(self.mode == DataSyncMode::Transfer && !busy, |this| {
                this.child(
                    Button::new("data-sync-start-transfer")
                        .primary()
                        .small()
                        .disabled(
                            !endpoints_ready
                                || self.checked_tables.is_empty()
                                || target_is_readonly,
                        )
                        .label(tr("开始传输"))
                        .on_click(cx.listener(|this, _, _, cx| this.request_primary_action(cx))),
                )
            })
            .when(busy, |this| {
                this.child(
                    Button::new("data-sync-stop")
                        .danger()
                        .small()
                        .label(tr("停止"))
                        .on_click(cx.listener(|this, _, _, cx| this.stop_active_operation(cx))),
                )
            });

        // 2. Endpoint bar
        let endpoints = endpoint_strip_for("data-sync", self, cx.entity(), busy, colors, cx);

        // 3. Mode-specific options row
        let options_bar = match self.mode {
            DataSyncMode::Diff => {
                let make_toggle = |id: &'static str,
                                   label: &'static str,
                                   checked: bool,
                                   updater: Box<dyn Fn(&mut DataSyncView, bool)>| {
                    let w = weak.clone();
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .child(
                            accent_switch(id, label, checked)
                                .disabled(busy)
                                .on_click(move |v, _, cx| {
                                    let v = *v;
                                    let _ = w.update(cx, |this, cx| {
                                        updater(this, v);
                                        this.rebuild_diff_plan();
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(div().text_xs().text_color(colors.foreground).child(label))
                };
                h_flex()
                    .w_full()
                    .px_4()
                    .py_1p5()
                    .gap_4()
                    .flex_wrap()
                    .items_center()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(make_toggle(
                        "data-diff-insert",
                        tr("同步新增 (INSERT)"),
                        self.include_insert,
                        Box::new(|this, v| this.include_insert = v),
                    ))
                    .child(make_toggle(
                        "data-diff-update",
                        tr("同步更新 (UPDATE)"),
                        self.include_update,
                        Box::new(|this, v| this.include_update = v),
                    ))
                    .child(make_toggle(
                        "data-diff-delete",
                        tr("同步删除 (DELETE)"),
                        self.include_delete,
                        Box::new(|this, v| this.include_delete = v),
                    ))
                    .when(diff_supports_fk_toggle, |this| {
                        this.child(make_toggle(
                            "data-diff-ignore-fk",
                            tr("禁用外键检查"),
                            self.ignore_foreign_key_checks,
                            Box::new(|this, v| this.ignore_foreign_key_checks = v),
                        ))
                    })
            }
            DataSyncMode::Transfer => {
                let cur_mode = self.transfer_mode.clone();
                let w_tm = weak.clone();
                let tm_btn = compact_select(
                    "data-transfer-mode",
                    transfer_mode_label(&cur_mode),
                    false,
                    None,
                    cx,
                )
                .disabled(busy)
                .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
                    let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                    for m in TRANSFER_MODES {
                        let w = w_tm.clone();
                        let checked = cur_mode == m;
                        menu = menu.item(
                            PopupMenuItem::new(transfer_mode_label(&m))
                                .checked(checked)
                                .on_click(move |_, _, cx| {
                                    let mode = m.clone();
                                    let _ = w.update(cx, |this, cx| {
                                        this.transfer_mode = mode;
                                        this.pending_confirm = false;
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                });

                let cur_batch = self.transfer_batch_size;
                let w_bs = weak.clone();
                let batch_btn = compact_select(
                    "data-transfer-batch",
                    format!("{cur_batch}"),
                    false,
                    None,
                    cx,
                )
                .disabled(busy)
                .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
                    let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                    for bs in BATCH_SIZES {
                        let w = w_bs.clone();
                        menu = menu.item(
                            PopupMenuItem::new(format!("{bs}"))
                                .checked(cur_batch == bs)
                                .on_click(move |_, _, cx| {
                                    let _ = w.update(cx, |this, cx| {
                                        this.transfer_batch_size = bs;
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                });

                let w_ct = weak.clone();
                let w_fk = weak.clone();
                let w_ignore_fk = weak.clone();
                h_flex()
                    .w_full()
                    .px_4()
                    .py_1p5()
                    .gap_4()
                    .flex_wrap()
                    .items_center()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(tr("写入模式")),
                            )
                            .child(tm_btn),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(tr("批量大小")),
                            )
                            .child(batch_btn),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                accent_switch(
                                    "data-transfer-create-table",
                                    tr("缺失时自动建表"),
                                    self.transfer_create_table,
                                )
                                .disabled(busy)
                                .on_click(move |v, _, cx| {
                                    let v = *v;
                                    let _ = w_ct.update(cx, |this, cx| {
                                        this.transfer_create_table = v;
                                        cx.notify();
                                    });
                                }),
                            )
                            .child(div().text_xs().child(tr("缺失时自动建表"))),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                accent_switch(
                                    "data-transfer-sort-fk",
                                    tr("按外键依赖排序"),
                                    self.transfer_sort_by_fk,
                                )
                                .disabled(busy)
                                .on_click(move |v, _, cx| {
                                    let v = *v;
                                    let _ = w_fk.update(cx, |this, cx| {
                                        this.transfer_sort_by_fk = v;
                                        cx.notify();
                                    });
                                }),
                            )
                            .child(div().text_xs().child(tr("按外键依赖排序"))),
                    )
                    .when(transfer_supports_fk_toggle, |this| {
                        this.child(
                            h_flex()
                                .gap_1p5()
                                .items_center()
                                .child(
                                    accent_switch(
                                        "data-transfer-ignore-fk",
                                        tr("禁用外键检查"),
                                        self.transfer_ignore_fk,
                                    )
                                    .disabled(busy)
                                    .on_click(move |v, _, cx| {
                                        let v = *v;
                                        let _ = w_ignore_fk.update(cx, |this, cx| {
                                            this.transfer_ignore_fk = v;
                                            cx.notify();
                                        });
                                    }),
                                )
                                .child(div().text_xs().child(tr("禁用外键检查"))),
                        )
                    })
            }
        };

        // 4. Inline confirm banner
        let confirm_banner = self.pending_confirm.then(|| {
            let msg = match self.mode {
                DataSyncMode::Diff => {
                    let deletes = self.diff_plan.as_ref().map(|p| p.delete_count).unwrap_or(0);
                    if deletes > 0 {
                        trf(
                            "即将在目标库「{db}」执行 {count} 条 SQL（含 {deletes} 条 DELETE），请确认。",
                            &[
                                ("db", self.endpoints.target.database.clone()),
                                ("count", diff_stmt_count.to_string()),
                                ("deletes", deletes.to_string()),
                            ],
                        )
                    } else {
                        trf(
                            "目标连接为生产环境，即将在「{db}」执行 {count} 条数据同步 SQL，请确认。",
                            &[
                                ("db", self.endpoints.target.database.clone()),
                                ("count", diff_stmt_count.to_string()),
                            ],
                        )
                    }
                }
                DataSyncMode::Transfer => {
                    if self.transfer_mode == TransferMode::Overwrite {
                        trf(
                            "当前模式为「清空重写」，将清空目标库「{db}」对应表后再写入 {count} 张表，请确认。",
                            &[
                                ("db", self.endpoints.target.database.clone()),
                                ("count", self.checked_tables.len().to_string()),
                            ],
                        )
                    } else {
                        trf(
                            "目标连接为生产环境，即将向「{db}」批量传输 {count} 张表，请确认。",
                            &[
                                ("db", self.endpoints.target.database.clone()),
                                ("count", self.checked_tables.len().to_string()),
                            ],
                        )
                    }
                }
            };
            h_flex()
                .w_full()
                .px_4()
                .py_2()
                .gap_2()
                .items_center()
                .bg(colors.warning.opacity(0.12))
                .border_b_1()
                .border_color(colors.warning.opacity(0.4))
                .child(div().flex_1().text_xs().text_color(colors.foreground).child(msg))
                .child(
                    Button::new("data-sync-confirm-cancel")
                        .ghost()
                        .xsmall()
                        .label(tr("取消"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pending_confirm = false;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("data-sync-confirm-run")
                        .danger()
                        .xsmall()
                        .label(tr("确认执行"))
                        .on_click(cx.listener(|this, _, _, cx| match this.mode {
                            DataSyncMode::Diff => this.run_diff_execute(cx),
                            DataSyncMode::Transfer => this.run_bulk_transfer(cx),
                        })),
                )
        });

        // 5. Left table list
        let w_clear = weak.clone();
        let left_search = integrated_search_header(
            "data-sync-search-clear",
            &self.search,
            None,
            move |_, cx| {
                let _ = w_clear.update(cx, |this, cx| {
                    this.query.clear();
                    cx.notify();
                });
            },
            colors,
            cx,
        );

        let query_lower = self.query.trim().to_lowercase();
        let filtered_tables: Vec<String> = self
            .source_tables
            .iter()
            .filter(|name| query_lower.is_empty() || name.to_lowercase().contains(&query_lower))
            .cloned()
            .collect();

        let left_pane = v_flex()
            .size_full()
            .min_h_0()
            .border_r_1()
            .border_color(colors.border)
            .child(left_search)
            .child(
                h_flex()
                    .h_8()
                    .px_2p5()
                    .gap_1p5()
                    .items_center()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(trf(
                                "已选 {selected} / {total}",
                                &[
                                    ("selected", self.checked_tables.len().to_string()),
                                    ("total", self.source_tables.len().to_string()),
                                ],
                            )),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("data-sync-select-common")
                            .ghost()
                            .xsmall()
                            .disabled(busy || self.source_tables.is_empty())
                            .label(tr("仅共有"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.checked_tables = this
                                    .source_tables
                                    .iter()
                                    .filter(|t| this.target_has_table(t))
                                    .cloned()
                                    .collect();
                                this.rebuild_diff_plan();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("data-sync-select-all")
                            .ghost()
                            .xsmall()
                            .disabled(busy || self.source_tables.is_empty())
                            .label(tr("全选"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.checked_tables = this.source_tables.iter().cloned().collect();
                                this.rebuild_diff_plan();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("data-sync-select-none")
                            .ghost()
                            .xsmall()
                            .disabled(busy || self.checked_tables.is_empty())
                            .label(tr("全不选"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.checked_tables.clear();
                                this.rebuild_diff_plan();
                                cx.notify();
                            })),
                    ),
            )
            .child(if self.loading_source_tables {
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .p_4()
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("正在读取源端表列表…")),
                    )
                    .into_any_element()
            } else if filtered_tables.is_empty() {
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .p_4()
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("暂无可选数据表")),
                    )
                    .into_any_element()
            } else {
                let mut list = v_flex()
                    .id("data-sync-table-list")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll();
                for (ix, table_name) in filtered_tables.into_iter().enumerate() {
                    let is_checked = self.checked_tables.contains(&table_name);
                    let is_selected = self.selected_table.as_deref() == Some(table_name.as_str());
                    let has_target = self.target_has_table(&table_name);
                    let t_check = table_name.clone();
                    let t_select = table_name.clone();
                    let w_check = weak.clone();
                    let w_select = weak.clone();

                    let status_badge = match self.mode {
                        DataSyncMode::Diff => {
                            if let Some(entry) = self.compare_entries.get(&table_name) {
                                if entry.error.is_some() {
                                    status_tag(tr("不可比"), colors.danger, colors)
                                } else if let Some(prep) = entry.preparation.as_ref() {
                                    if prep.source_truncated || prep.target_truncated {
                                        status_tag(tr("超限"), colors.warning, colors)
                                    } else {
                                        let adds = prep.result.added.len();
                                        let mods = prep.result.modified.len();
                                        let dels = prep.result.removed.len();
                                        if adds + mods + dels == 0 {
                                            status_tag(tr("一致"), colors.success, colors)
                                        } else {
                                            status_tag(
                                                format!("+{adds} ~{mods} -{dels}"),
                                                colors.blue,
                                                colors,
                                            )
                                        }
                                    }
                                } else {
                                    status_tag(tr("共有"), colors.muted_foreground, colors)
                                }
                            } else if has_target {
                                status_tag(tr("共有"), colors.muted_foreground, colors)
                            } else {
                                status_tag(tr("仅源端"), colors.warning, colors)
                            }
                        }
                        DataSyncMode::Transfer => {
                            if let Some(log) =
                                self.transfer_logs.iter().find(|l| l.table == table_name)
                            {
                                if log.error.is_some() {
                                    status_tag(tr("失败"), colors.danger, colors)
                                } else if log.done {
                                    status_tag(tr("已完成"), colors.success, colors)
                                } else {
                                    status_tag(format!("{} 行", log.rows), colors.blue, colors)
                                }
                            } else if has_target {
                                status_tag(tr("共有"), colors.muted_foreground, colors)
                            } else {
                                status_tag(tr("仅源端"), colors.warning, colors)
                            }
                        }
                    };

                    list = list.child(
                        h_flex()
                            .id(SharedString::from(format!("data-sync-row-{ix}")))
                            .w_full()
                            .px_2p5()
                            .py_1p5()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border.opacity(0.55))
                            .when(is_selected, |this| this.bg(crate::theme::row_selection()))
                            .hover(|this| this.bg(colors.sidebar_accent))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let name = t_select.clone();
                                let _ = w_select.update(cx, |this, cx| {
                                    this.selected_table = Some(name);
                                    if this.mode == DataSyncMode::Diff {
                                        this.diff_pane = DataDiffPane::Details;
                                    }
                                    cx.notify();
                                });
                            })
                            .child(
                                Checkbox::new(SharedString::from(format!("data-sync-cb-{ix}")))
                                    .with_size(gpui_kit::component::Size::Small)
                                    .checked(is_checked)
                                    .on_click(move |checked, _, cx| {
                                        let checked = *checked;
                                        let name = t_check.clone();
                                        let _ = w_check.update(cx, |this, cx| {
                                            if checked {
                                                this.checked_tables.insert(name);
                                            } else {
                                                this.checked_tables.remove(&name);
                                            }
                                            this.rebuild_diff_plan();
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(SharedString::from(mono.clone()))
                                    .text_xs()
                                    .truncate()
                                    .child(table_name),
                            )
                            .child(status_badge),
                    );
                }
                list.into_any_element()
            });

        // 6. Right pane
        let right_pane = match self.mode {
            DataSyncMode::Diff => {
                let selected_tab_index = match self.diff_pane {
                    DataDiffPane::Details => 0,
                    DataDiffPane::SyncSql => 1,
                    DataDiffPane::Logs => 2,
                };
                let w_tab = weak.clone();
                let tabs = h_flex()
                    .h_9()
                    .px_3()
                    .items_center()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        TabBar::new("data-diff-tabs")
                            .underline()
                            .with_size(gpui_kit::component::Size::Medium)
                            .text_sm()
                            .selected_index(selected_tab_index)
                            .on_click(move |index, _, cx| {
                                let target_pane = match *index {
                                    0 => DataDiffPane::Details,
                                    1 => DataDiffPane::SyncSql,
                                    2 => DataDiffPane::Logs,
                                    _ => DataDiffPane::Details,
                                };
                                let _ = w_tab.update(cx, |this, cx| {
                                    this.diff_pane = target_pane;
                                    cx.notify();
                                });
                            })
                            .child(UiTab::new().label(tr("差异明细")))
                            .child(UiTab::new().label(tr("同步 SQL")))
                            .child(UiTab::new().label(tr("执行日志"))),
                    );

                let body = match self.diff_pane {
                    DataDiffPane::Details => self.render_table_diff_detail(colors, &mono, cx),
                    DataDiffPane::SyncSql => {
                        let mut container = v_flex().flex_1().min_h_0().w_full();
                        if let Some(plan) = self.diff_plan.as_ref() {
                            container = container.child(
                                h_flex()
                                    .px_3()
                                    .py_1p5()
                                    .gap_3()
                                    .border_b_1()
                                    .border_color(colors.border)
                                    .bg(crate::theme::raised())
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(trf(
                                        "新增 {count} 行",
                                        &[("count", plan.insert_count.to_string())],
                                    ))
                                    .child(trf(
                                        "更新 {count} 行",
                                        &[("count", plan.update_count.to_string())],
                                    ))
                                    .child(trf(
                                        "删除 {count} 行",
                                        &[("count", plan.delete_count.to_string())],
                                    )),
                            );
                        }
                        let w = weak.clone();
                        container
                            .child(sql_preview_panel(
                                "data-diff",
                                &diff_sql,
                                diff_stmt_count,
                                self.copied_sql,
                                tr("当前选择的数据表没有可执行的同步 SQL"),
                                move |sql, _, cx| {
                                    let _ = w.update(cx, |this, cx| this.copy_diff_sql(sql, cx));
                                },
                                &mono,
                                colors,
                            ))
                            .into_any_element()
                    }
                    DataDiffPane::Logs => exec_log_panel(
                        "data-diff-exec",
                        &self.exec_logs,
                        self.executing_sql,
                        self.exec_total,
                        tr("点击「执行同步」后，将在此实时显示每条 SQL 语句的执行结果"),
                        &mono,
                        colors,
                    )
                    .into_any_element(),
                };

                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .min_h_0()
                    .child(tabs)
                    .child(body)
            }
            DataSyncMode::Transfer => self.render_transfer_workspace(colors, &mono),
        };

        let workspace = h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                gpui_kit::component::h_resizable("data-sync-split")
                    .child(
                        resizable_panel()
                            .size(px(360.))
                            .size_range(px(240.)..px(560.))
                            .fixed()
                            .child(left_pane),
                    )
                    .child(right_pane.into_any_element()),
            );

        // 7. Footer bar
        let footer = h_flex()
            .h_8()
            .px_4()
            .gap_3()
            .items_center()
            .border_t_1()
            .border_color(colors.border)
            .text_xs()
            .text_color(colors.muted_foreground)
            .child(trf(
                "已选 {count} 张表",
                &[("count", self.checked_tables.len().to_string())],
            ))
            .when_some(self.error.clone(), |this, err| {
                this.child(div().text_color(colors.danger).truncate().child(err))
            })
            .when(self.error.is_none(), |this| {
                this.when_some(self.notice.clone(), |this, msg| {
                    this.child(div().text_color(colors.success).truncate().child(msg))
                })
            })
            .child(div().flex_1())
            .when(self.mode == DataSyncMode::Diff && self.diff_plan.is_some(), |this| {
                this.child(trf(
                    "可执行 {count} 条 SQL",
                    &[("count", diff_stmt_count.to_string())],
                ))
            });

        v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .bg(crate::theme::grid_surface(cx))
            .child(header)
            .child(endpoints)
            .child(options_bar)
            .when_some(confirm_banner, |this, banner| this.child(banner))
            .child(workspace)
            .child(footer)
    }
}

impl Omdb {
    pub(crate) fn open_data_sync_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = "data-sync".to_string();
        let initial_source = self
            .active
            .and_then(|idx| self.tabs.get(idx))
            .filter(|tab| !tab.connection_id.is_empty())
            .map(|tab| SyncEndpoint {
                connection_id: tab.connection_id.clone(),
                database: tab.database.clone(),
                schema: tab.schema.clone(),
            });

        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            index
        } else {
            let view = cx.new(|cx| DataSyncView::new(initial_source, window, cx));
            self.data_sync_tabs.insert(key.clone(), view);
            self.tabs.push(Tab {
                kind: TabKind::DataSync,
                key,
                title: tr("数据同步").to_string(),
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

    pub(crate) fn data_sync_pane(
        &self,
        tab: &Tab,
        _cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match self.data_sync_tabs.get(&tab.key) {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        }
    }
}
