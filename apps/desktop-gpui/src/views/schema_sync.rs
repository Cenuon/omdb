//! Schema Sync (`结构同步`) main-window tab.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tab::{Tab as UiTab, TabBar};
use gpui_kit::component::Disableable;
use gpui_kit::Subscription;
use omdb_core::models::connection::DatabaseType;
use omdb_core::schema_diff::{
    RollbackCompleteness, SchemaDiffPreparation, SchemaSyncSqlPlan,
};

use super::sync_common::{
    endpoint_strip_for, exec_log_panel, find_connection, reload_connections, spawn_channel_loop,
    sql_preview_panel, SqlLogItem, SyncEndpointsState, SyncHost,
};
use crate::sync_backend::{self, SchemaSyncOptions, SyncEndpoint};
use crate::ui::controls::{accent_switch, compact_select, integrated_search_header, status_tag};
use crate::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DiffTypeFilter {
    All,
    Added,
    Modified,
    Removed,
}

impl DiffTypeFilter {
    const ALL: [Self; 4] = [Self::All, Self::Added, Self::Modified, Self::Removed];

    fn label(self) -> &'static str {
        match self {
            Self::All => tr("全部"),
            Self::Added => tr("新增"),
            Self::Modified => tr("修改"),
            Self::Removed => tr("删除"),
        }
    }

    fn matches(self, diff_type: &str) -> bool {
        match self {
            Self::All => true,
            Self::Added => diff_type.eq_ignore_ascii_case("added"),
            Self::Modified => diff_type.eq_ignore_ascii_case("modified"),
            Self::Removed => diff_type.eq_ignore_ascii_case("removed"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SchemaSyncPane {
    Details,
    SyncSql,
    RollbackSql,
    Logs,
}

#[derive(Clone, Hash, PartialEq, Eq)]
enum DiffItemKey {
    Table(String),
    Function(String),
    Sequence(String),
    Rule(String),
    Owner(String),
}

struct DiffRowMeta {
    key: DiffItemKey,
    kind_label: &'static str,
    name: String,
    diff_type: String,
    detail_summary: String,
}

fn diff_badge(diff_type: &str, colors: gpui_kit::component::ThemeColor) -> gpui_kit::AnyElement {
    match diff_type.to_ascii_lowercase().as_str() {
        "added" => status_tag(tr("+ 新增"), colors.success, colors),
        "modified" => status_tag(tr("~ 修改"), colors.warning, colors),
        "removed" => status_tag(tr("- 删除"), colors.danger, colors),
        _ => status_tag(diff_type.to_string(), colors.muted_foreground, colors),
    }
}

fn is_mysql_family(db: DatabaseType) -> bool {
    omdb_core::transfer::transfer_object_family(&db)
        == Some(omdb_core::transfer::TransferObjectFamily::Mysql)
}

fn sql_contains_drop(sql: &str) -> bool {
    sql.to_ascii_uppercase().contains("DROP ")
}

pub(crate) struct SchemaSyncView {
    endpoints: SyncEndpointsState,
    options: SchemaSyncOptions,
    options_dirty: bool,
    search: Entity<InputState>,
    query: String,
    type_filter: DiffTypeFilter,
    active_pane: SchemaSyncPane,
    comparing: bool,
    executing: bool,
    exec_cancel: Option<Arc<AtomicBool>>,
    pending_confirm: bool,
    copied_forward: bool,
    copied_rollback: bool,
    source_db_type: Option<DatabaseType>,
    target_db_type: Option<DatabaseType>,
    target_schema_eff: Option<String>,
    preparation: Option<SchemaDiffPreparation>,
    plan: Option<SchemaSyncSqlPlan>,
    checked_items: HashSet<DiffItemKey>,
    selected_item: Option<DiffItemKey>,
    exec_logs: Vec<SqlLogItem>,
    exec_total: usize,
    error: Option<String>,
    notice: Option<String>,
    _search: Subscription,
}

impl SyncHost for SchemaSyncView {
    fn endpoints(&self) -> &SyncEndpointsState {
        &self.endpoints
    }

    fn endpoints_mut(&mut self) -> &mut SyncEndpointsState {
        &mut self.endpoints
    }

    fn on_endpoints_error(&mut self, err: String) {
        self.error = Some(err);
    }

    fn on_connection_will_change(&mut self, _is_source: bool) {
        self.clear_compare_state();
    }

    fn on_database_or_schema_will_change(&mut self, _is_source: bool) {
        self.clear_compare_state();
    }
}

impl SchemaSyncView {
    pub(crate) fn new(
        initial_source: Option<SyncEndpoint>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("筛选对象…")));
        let search_sub = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = this.search.read(cx).value().to_string();
                cx.notify();
            }
        });
        let view = Self {
            endpoints: SyncEndpointsState::default(),
            options: SchemaSyncOptions::default(),
            options_dirty: false,
            search,
            query: String::new(),
            type_filter: DiffTypeFilter::All,
            active_pane: SchemaSyncPane::Details,
            comparing: false,
            executing: false,
            exec_cancel: None,
            pending_confirm: false,
            copied_forward: false,
            copied_rollback: false,
            source_db_type: None,
            target_db_type: None,
            target_schema_eff: None,
            preparation: None,
            plan: None,
            checked_items: HashSet::new(),
            selected_item: None,
            exec_logs: Vec::new(),
            exec_total: 0,
            error: None,
            notice: None,
            _search: search_sub,
        };
        reload_connections::<Self>(initial_source, cx);
        view
    }

    fn clear_compare_state(&mut self) {
        self.preparation = None;
        self.plan = None;
        self.checked_items.clear();
        self.selected_item = None;
        self.pending_confirm = false;
        self.options_dirty = false;
        self.error = None;
        self.notice = None;
    }

    fn compare(&mut self, cx: &mut Context<Self>) {
        if self.comparing || self.executing {
            return;
        }
        if !self.endpoints.source.to_endpoint().is_ready()
            || !self.endpoints.target.to_endpoint().is_ready()
        {
            self.error = Some(tr("请先选择完整的源端和目标端连接与数据库").to_string());
            cx.notify();
            return;
        }
        let source = self.endpoints.source.to_endpoint();
        let target = self.endpoints.target.to_endpoint();
        let options = self.options.clone();
        self.comparing = true;
        self.error = None;
        self.notice = None;
        self.pending_confirm = false;
        self.options_dirty = false;
        cx.notify();

        let task = cx
            .background_executor()
            .spawn(async move { sync_backend::compare_schemas(source, target, options) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.comparing = false;
                match result {
                    Ok(output) => {
                        this.source_db_type = Some(output.source_db_type);
                        this.target_db_type = Some(output.target_db_type);
                        this.target_schema_eff = output.target_schema;
                        this.checked_items.clear();
                        let mut first_key = None;
                        for d in &output.preparation.diffs {
                            let k = DiffItemKey::Table(d.name.clone());
                            if first_key.is_none() {
                                first_key = Some(k.clone());
                            }
                            this.checked_items.insert(k);
                        }
                        for d in &output.preparation.function_diffs {
                            let k = DiffItemKey::Function(d.name.clone());
                            if first_key.is_none() {
                                first_key = Some(k.clone());
                            }
                            this.checked_items.insert(k);
                        }
                        for d in &output.preparation.sequence_diffs {
                            let k = DiffItemKey::Sequence(d.name.clone());
                            if first_key.is_none() {
                                first_key = Some(k.clone());
                            }
                            this.checked_items.insert(k);
                        }
                        for d in &output.preparation.rule_diffs {
                            let k = DiffItemKey::Rule(d.name.clone());
                            if first_key.is_none() {
                                first_key = Some(k.clone());
                            }
                            this.checked_items.insert(k);
                        }
                        for d in &output.preparation.owner_diffs {
                            let k = DiffItemKey::Owner(d.object_name.clone());
                            if first_key.is_none() {
                                first_key = Some(k.clone());
                            }
                            this.checked_items.insert(k);
                        }
                        this.selected_item = first_key;
                        this.preparation = Some(output.preparation);
                        this.plan = Some(output.plan);
                        this.active_pane = if this.selected_item.is_some() {
                            SchemaSyncPane::Details
                        } else {
                            SchemaSyncPane::SyncSql
                        };
                        if this.checked_items.is_empty() {
                            this.notice = Some(tr("源端与目标端结构完全一致，无需同步").to_string());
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

    fn rebuild_plan(&mut self) {
        let (Some(prep), Some(source_db), Some(target_db)) = (
            self.preparation.as_ref(),
            self.source_db_type,
            self.target_db_type,
        ) else {
            return;
        };
        let diffs: Vec<_> = prep
            .diffs
            .iter()
            .filter(|d| self.checked_items.contains(&DiffItemKey::Table(d.name.clone())))
            .cloned()
            .collect();
        let function_diffs: Vec<_> = prep
            .function_diffs
            .iter()
            .filter(|d| self.checked_items.contains(&DiffItemKey::Function(d.name.clone())))
            .cloned()
            .collect();
        let sequence_diffs: Vec<_> = prep
            .sequence_diffs
            .iter()
            .filter(|d| self.checked_items.contains(&DiffItemKey::Sequence(d.name.clone())))
            .cloned()
            .collect();
        let rule_diffs: Vec<_> = prep
            .rule_diffs
            .iter()
            .filter(|d| self.checked_items.contains(&DiffItemKey::Rule(d.name.clone())))
            .cloned()
            .collect();
        let owner_diffs: Vec<_> = prep
            .owner_diffs
            .iter()
            .filter(|d| {
                self.checked_items
                    .contains(&DiffItemKey::Owner(d.object_name.clone()))
            })
            .cloned()
            .collect();

        self.plan = Some(sync_backend::rebuild_schema_sync_plan(
            &diffs,
            &function_diffs,
            &sequence_diffs,
            &rule_diffs,
            &owner_diffs,
            source_db,
            target_db,
            self.target_schema_eff.as_deref(),
            &self.options,
        ));
        self.pending_confirm = false;
    }

    fn all_rows(&self) -> Vec<DiffRowMeta> {
        let Some(prep) = self.preparation.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for d in &prep.diffs {
            let col_count = d.columns.as_ref().map(|c| c.len()).unwrap_or(0);
            let idx_count = d.indexes.as_ref().map(|c| c.len()).unwrap_or(0);
            let fk_count = d.foreign_keys.as_ref().map(|c| c.len()).unwrap_or(0);
            let summary = if d.diff_type.eq_ignore_ascii_case("modified") {
                let mut parts = Vec::new();
                if col_count > 0 {
                    parts.push(trf("{count} 列", &[("count", col_count.to_string())]));
                }
                if idx_count > 0 {
                    parts.push(trf("{count} 索引", &[("count", idx_count.to_string())]));
                }
                if fk_count > 0 {
                    parts.push(trf("{count} 外键", &[("count", fk_count.to_string())]));
                }
                parts.join(" · ")
            } else {
                String::new()
            };
            out.push(DiffRowMeta {
                key: DiffItemKey::Table(d.name.clone()),
                kind_label: if d
                    .object_type
                    .as_deref()
                    .is_some_and(|t| t.eq_ignore_ascii_case("VIEW"))
                {
                    tr("视图")
                } else {
                    tr("表")
                },
                name: d.name.clone(),
                diff_type: d.diff_type.clone(),
                detail_summary: summary,
            });
        }
        for d in &prep.function_diffs {
            out.push(DiffRowMeta {
                key: DiffItemKey::Function(d.name.clone()),
                kind_label: tr("函数"),
                name: d.name.clone(),
                diff_type: d.diff_type.clone(),
                detail_summary: String::new(),
            });
        }
        for d in &prep.sequence_diffs {
            out.push(DiffRowMeta {
                key: DiffItemKey::Sequence(d.name.clone()),
                kind_label: tr("序列"),
                name: d.name.clone(),
                diff_type: d.diff_type.clone(),
                detail_summary: String::new(),
            });
        }
        for d in &prep.rule_diffs {
            out.push(DiffRowMeta {
                key: DiffItemKey::Rule(d.name.clone()),
                kind_label: tr("规则"),
                name: d.name.clone(),
                diff_type: d.diff_type.clone(),
                detail_summary: String::new(),
            });
        }
        for d in &prep.owner_diffs {
            out.push(DiffRowMeta {
                key: DiffItemKey::Owner(d.object_name.clone()),
                kind_label: tr("属主"),
                name: d.object_name.clone(),
                diff_type: d.diff_type.clone(),
                detail_summary: String::new(),
            });
        }
        out
    }

    fn request_execute(&mut self, cx: &mut Context<Self>) {
        if self.executing || self.comparing {
            return;
        }
        let target_conn = find_connection(
            &self.endpoints.connections,
            &self.endpoints.target.connection_id,
        );
        if target_conn.is_some_and(|c| c.read_only) {
            self.error = Some(tr("目标连接为只读连接，无法执行结构同步").to_string());
            cx.notify();
            return;
        }
        let sql = self
            .plan
            .as_ref()
            .map(|p| p.sync_sql.trim().to_string())
            .unwrap_or_default();
        if sql.is_empty() {
            self.error = Some(tr("当前没有可执行的同步 SQL").to_string());
            cx.notify();
            return;
        }
        let target_database = self.endpoints.target.database.clone();
        let needs_confirm = target_conn.is_some_and(|c| {
            sync_backend::connection_item_is_production_database(c, &target_database)
        }) || sql_contains_drop(&sql);
        if needs_confirm && !self.pending_confirm {
            self.pending_confirm = true;
            self.active_pane = SchemaSyncPane::SyncSql;
            cx.notify();
            return;
        }
        self.run_execute(cx);
    }

    fn run_execute(&mut self, cx: &mut Context<Self>) {
        let (Some(plan), Some(target_db)) = (self.plan.as_ref(), self.target_db_type) else {
            return;
        };
        let sql = plan.sync_sql.clone();
        let target = self.endpoints.target.to_endpoint();
        let cancel = Arc::new(AtomicBool::new(false));
        match sync_backend::start_execute_sql_script(target, target_db, sql.clone(), cancel.clone())
        {
            Ok(rx) => {
                self.pending_confirm = false;
                self.executing = true;
                self.exec_cancel = Some(cancel);
                self.exec_logs.clear();
                self.exec_total = sync_backend::split_statements(&sql, target_db).len();
                self.active_pane = SchemaSyncPane::Logs;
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
                            this.executing = false;
                            this.exec_cancel = None;
                            if event.cancelled {
                                this.notice = Some(tr("已停止结构同步执行").to_string());
                            } else if let Some(err) = event.error {
                                this.error = Some(err);
                            } else {
                                this.notice = Some(tr("结构同步 SQL 执行完成").to_string());
                            }
                        }
                    },
                    |this, _| {
                        this.executing = false;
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

    fn stop_execute(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = &self.exec_cancel {
            flag.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    fn copy_sql(&mut self, sql: String, is_rollback: bool, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql));
        if is_rollback {
            self.copied_rollback = true;
        } else {
            self.copied_forward = true;
        }
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(2))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if is_rollback {
                    this.copied_rollback = false;
                } else {
                    this.copied_forward = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn render_selected_detail(
        &self,
        colors: gpui_kit::component::ThemeColor,
        mono: &str,
    ) -> gpui_kit::AnyElement {
        let Some(prep) = self.preparation.as_ref() else {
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
                        .child(if self.comparing {
                            tr("正在读取源端与目标端元数据并计算差异…")
                        } else {
                            tr("选择源端与目标端后，点击「开始对比」查看结构差异")
                        }),
                )
                .into_any_element();
        };

        let Some(selected) = self.selected_item.as_ref() else {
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
                        .child(tr("从左侧列表选择对象以查看字段、索引和约束变更详情")),
                )
                .into_any_element();
        };

        let mut panel = v_flex()
            .id("schema-sync-detail-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p_4()
            .gap_3();

        match selected {
            DiffItemKey::Table(name) => {
                if let Some(td) = prep.diffs.iter().find(|d| &d.name == name) {
                    panel = panel.child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_family(SharedString::from(mono.to_string()))
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(td.name.clone()),
                            )
                            .child(diff_badge(&td.diff_type, colors)),
                    );

                    if let Some(cols) = td.columns.as_ref().filter(|c| !c.is_empty()) {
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
                                        "列变更（{count}）",
                                        &[("count", cols.len().to_string())],
                                    )),
                            );
                        for c in cols {
                            let src_type = c
                                .source
                                .as_ref()
                                .map(|s| s.data_type.clone())
                                .unwrap_or_else(|| "—".to_string());
                            let dst_type = c
                                .target
                                .as_ref()
                                .map(|t| t.data_type.clone())
                                .unwrap_or_else(|| "—".to_string());
                            let detail_text = if c.changes.is_empty() {
                                format!("{src_type} → {dst_type}")
                            } else {
                                format!("{src_type} → {dst_type} ({})", c.changes.join(", "))
                            };
                            card = card.child(
                                h_flex()
                                    .px_3()
                                    .py_1p5()
                                    .gap_2()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.55))
                                    .child(diff_badge(&c.diff_type, colors))
                                    .child(
                                        div()
                                            .font_family(SharedString::from(mono.to_string()))
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(c.name.clone()),
                                    )
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(colors.muted_foreground)
                                            .child(detail_text),
                                    ),
                            );
                        }
                        panel = panel.child(card);
                    }

                    if let Some(idxs) = td.indexes.as_ref().filter(|i| !i.is_empty()) {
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
                                        "索引变更（{count}）",
                                        &[("count", idxs.len().to_string())],
                                    )),
                            );
                        for idx in idxs {
                            card = card.child(
                                h_flex()
                                    .px_3()
                                    .py_1p5()
                                    .gap_2()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.55))
                                    .child(diff_badge(&idx.diff_type, colors))
                                    .child(
                                        div()
                                            .font_family(SharedString::from(mono.to_string()))
                                            .text_xs()
                                            .child(idx.name.clone()),
                                    )
                                    .when(!idx.changes.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .text_color(colors.muted_foreground)
                                                .child(idx.changes.join(", ")),
                                        )
                                    }),
                            );
                        }
                        panel = panel.child(card);
                    }

                    if let Some(fks) = td.foreign_keys.as_ref().filter(|f| !f.is_empty()) {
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
                                        "外键变更（{count}）",
                                        &[("count", fks.len().to_string())],
                                    )),
                            );
                        for fk in fks {
                            card = card.child(
                                h_flex()
                                    .px_3()
                                    .py_1p5()
                                    .gap_2()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.55))
                                    .child(diff_badge(&fk.diff_type, colors))
                                    .child(
                                        div()
                                            .font_family(SharedString::from(mono.to_string()))
                                            .text_xs()
                                            .child(fk.name.clone()),
                                    ),
                            );
                        }
                        panel = panel.child(card);
                    }

                    if let Some(trigs) = td.triggers.as_ref().filter(|t| !t.is_empty()) {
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
                                        "触发器变更（{count}）",
                                        &[("count", trigs.len().to_string())],
                                    )),
                            );
                        for tg in trigs {
                            card = card.child(
                                h_flex()
                                    .px_3()
                                    .py_1p5()
                                    .gap_2()
                                    .items_center()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.55))
                                    .child(diff_badge(&tg.diff_type, colors))
                                    .child(
                                        div()
                                            .font_family(SharedString::from(mono.to_string()))
                                            .text_xs()
                                            .child(tg.name.clone()),
                                    ),
                            );
                        }
                        panel = panel.child(card);
                    }

                    if let Some(ddl) = td.ddl.as_deref().filter(|s| !s.trim().is_empty()) {
                        panel = panel.child(
                            v_flex()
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
                                        .child(tr("源端 DDL")),
                                )
                                .child(
                                    div()
                                        .p_3()
                                        .font_family(SharedString::from(mono.to_string()))
                                        .text_xs()
                                        .line_height(px(17.))
                                        .child(ddl.to_string()),
                                ),
                        );
                    }
                }
            }
            DiffItemKey::Function(name) => {
                if let Some(fd) = prep.function_diffs.iter().find(|d| &d.name == name) {
                    panel = panel
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .font_family(SharedString::from(mono.to_string()))
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(fd.name.clone()),
                                )
                                .child(diff_badge(&fd.diff_type, colors)),
                        )
                        .when(!fd.changes.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(fd.changes.join("\n")),
                            )
                        });
                }
            }
            DiffItemKey::Sequence(name) => {
                if let Some(sd) = prep.sequence_diffs.iter().find(|d| &d.name == name) {
                    panel = panel
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .font_family(SharedString::from(mono.to_string()))
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(sd.name.clone()),
                                )
                                .child(diff_badge(&sd.diff_type, colors)),
                        )
                        .when(!sd.changes.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(sd.changes.join("\n")),
                            )
                        });
                }
            }
            DiffItemKey::Rule(name) => {
                if let Some(rd) = prep.rule_diffs.iter().find(|d| &d.name == name) {
                    panel = panel.child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_family(SharedString::from(mono.to_string()))
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(rd.name.clone()),
                            )
                            .child(diff_badge(&rd.diff_type, colors)),
                    );
                }
            }
            DiffItemKey::Owner(name) => {
                if let Some(od) = prep.owner_diffs.iter().find(|d| &d.object_name == name) {
                    panel = panel.child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_family(SharedString::from(mono.to_string()))
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(od.object_name.clone()),
                            )
                            .child(diff_badge(&od.diff_type, colors)),
                    );
                }
            }
        }

        panel.into_any_element()
    }
}

impl Render for SchemaSyncView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let busy = self.comparing || self.executing;
        let target_is_readonly = find_connection(
            &self.endpoints.connections,
            &self.endpoints.target.connection_id,
        )
        .is_some_and(|c| c.read_only);
        let endpoints_ready = self.endpoints.source.to_endpoint().is_ready()
            && self.endpoints.target.to_endpoint().is_ready();

        let forward_sql = self
            .plan
            .as_ref()
            .map(|p| p.sync_sql.clone())
            .unwrap_or_default();
        let rollback_sql = self
            .plan
            .as_ref()
            .and_then(|p| p.rollback_sync_sql.clone())
            .unwrap_or_default();
        let stmt_count = self
            .target_db_type
            .map(|db| sync_backend::split_statements(&forward_sql, db).len())
            .unwrap_or(0);
        let rollback_stmt_count = self
            .target_db_type
            .map(|db| sync_backend::split_statements(&rollback_sql, db).len())
            .unwrap_or(0);

        let all_rows = self.all_rows();
        let query_lower = self.query.trim().to_lowercase();
        let filtered_rows: Vec<&DiffRowMeta> = all_rows
            .iter()
            .filter(|row| {
                self.type_filter.matches(&row.diff_type)
                    && (query_lower.is_empty() || row.name.to_lowercase().contains(&query_lower))
            })
            .collect();

        let added_count = all_rows
            .iter()
            .filter(|r| r.diff_type.eq_ignore_ascii_case("added"))
            .count();
        let modified_count = all_rows
            .iter()
            .filter(|r| r.diff_type.eq_ignore_ascii_case("modified"))
            .count();
        let removed_count = all_rows
            .iter()
            .filter(|r| r.diff_type.eq_ignore_ascii_case("removed"))
            .count();

        let weak = cx.entity().downgrade();
        let target_is_mysql = self.target_db_type.is_some_and(is_mysql_family)
            || find_connection(
                &self.endpoints.connections,
                &self.endpoints.target.connection_id,
            )
            .is_some_and(|c| is_mysql_family(c.db_type));

        // 1. Header bar
        let header = h_flex()
            .h_10()
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(tr("结构同步")))
            .when(self.options_dirty, |this| {
                this.child(status_tag(tr("选项已调整，请重新对比"), colors.warning, colors))
            })
            .child(div().flex_1())
            .child(
                Button::new("schema-sync-reload-conns")
                    .ghost()
                    .small()
                    .disabled(busy)
                    .label(tr("刷新连接"))
                    .on_click(cx.listener(|_, _, _, cx| reload_connections::<Self>(None, cx))),
            )
            .child({
                let btn = Button::new("schema-sync-compare")
                    .small()
                    .loading(self.comparing)
                    .disabled(busy || !endpoints_ready)
                    .label(tr("开始对比"))
                    .on_click(cx.listener(|this, _, _, cx| this.compare(cx)));
                if self.preparation.is_none() {
                    btn.primary()
                } else {
                    btn.outline()
                }
            })
            .when(!self.executing, |this| {
                this.child(
                    Button::new("schema-sync-execute")
                        .primary()
                        .small()
                        .disabled(
                            busy || forward_sql.trim().is_empty() || target_is_readonly,
                        )
                        .label(tr("执行同步"))
                        .on_click(cx.listener(|this, _, _, cx| this.request_execute(cx))),
                )
            })
            .when(self.executing, |this| {
                this.child(
                    Button::new("schema-sync-stop")
                        .danger()
                        .small()
                        .label(tr("停止"))
                        .on_click(cx.listener(|this, _, _, cx| this.stop_execute(cx))),
                )
            });

        // 2. Endpoint bar
        let endpoints = endpoint_strip_for("schema-sync", self, cx.entity(), busy, colors, cx);

        // 3. Options bar
        let toggle_row = |id: &'static str,
                          label: &'static str,
                          checked: bool,
                          on_toggle: Box<dyn Fn(&mut SchemaSyncView, bool, &mut Context<Self>)>| {
            let w = weak.clone();
            h_flex()
                .gap_1p5()
                .items_center()
                .child(
                    accent_switch(id, label, checked)
                        .disabled(busy)
                        .on_click(move |val, _, cx| {
                            let val = *val;
                            let _ = w.update(cx, |this, cx| {
                                on_toggle(this, val, cx);
                                cx.notify();
                            });
                        }),
                )
                .child(div().text_xs().text_color(colors.foreground).child(label))
        };

        let options_bar = h_flex()
            .w_full()
            .px_4()
            .py_1p5()
            .gap_4()
            .flex_wrap()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(toggle_row(
                "schema-opt-ignore-comments",
                tr("忽略注释"),
                self.options.ignore_comments,
                Box::new(|this, v, _| {
                    this.options.ignore_comments = v;
                    if this.preparation.is_some() {
                        this.options_dirty = true;
                    }
                }),
            ))
            .child(toggle_row(
                "schema-opt-col-order",
                tr("比较列顺序"),
                self.options.compare_column_order,
                Box::new(|this, v, _| {
                    this.options.compare_column_order = v;
                    if this.preparation.is_some() {
                        this.options_dirty = true;
                    }
                }),
            ))
            .child(toggle_row(
                "schema-opt-charset",
                tr("比较字符集"),
                self.options.compare_charset,
                Box::new(|this, v, _| {
                    this.options.compare_charset = v;
                    this.rebuild_plan();
                    if this.preparation.is_some() {
                        this.options_dirty = true;
                    }
                }),
            ))
            .child(toggle_row(
                "schema-opt-case",
                tr("忽略表名大小写"),
                self.options.ignore_table_name_case,
                Box::new(|this, v, _| {
                    this.options.ignore_table_name_case = v;
                    if this.preparation.is_some() {
                        this.options_dirty = true;
                    }
                }),
            ))
            .child(toggle_row(
                "schema-opt-col-case",
                tr("忽略列名大小写"),
                self.options.ignore_column_name_case,
                Box::new(|this, v, _| {
                    this.options.ignore_column_name_case = v;
                    if this.preparation.is_some() {
                        this.options_dirty = true;
                    }
                }),
            ))
            .child(toggle_row(
                "schema-opt-rollback",
                tr("生成回滚脚本"),
                self.options.enable_rollback,
                Box::new(|this, v, _| {
                    this.options.enable_rollback = v;
                    this.rebuild_plan();
                }),
            ))
            .child(toggle_row(
                "schema-opt-cascade",
                tr("级联删除"),
                self.options.cascade_delete,
                Box::new(|this, v, _| {
                    this.options.cascade_delete = v;
                    this.rebuild_plan();
                }),
            ))
            .when(target_is_mysql, |this| {
                this.child(toggle_row(
                    "schema-opt-fk",
                    tr("禁用外键检查"),
                    self.options.ignore_foreign_key_checks,
                    Box::new(|this, v, _| {
                        this.options.ignore_foreign_key_checks = v;
                        this.rebuild_plan();
                    }),
                ))
            });

        // 4. Inline confirmation banner
        let confirm_banner = self.pending_confirm.then(|| {
            let has_drop = sql_contains_drop(&forward_sql);
            let msg = if has_drop {
                trf(
                    "同步 SQL 包含 DROP 语句，将在目标库「{db}」执行 {count} 条语句，请确认。",
                    &[
                        ("db", self.endpoints.target.database.clone()),
                        ("count", stmt_count.to_string()),
                    ],
                )
            } else {
                trf(
                    "目标连接为生产环境，即将在「{db}」执行 {count} 条结构变更语句，请确认。",
                    &[
                        ("db", self.endpoints.target.database.clone()),
                        ("count", stmt_count.to_string()),
                    ],
                )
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
                    Button::new("schema-sync-confirm-cancel")
                        .ghost()
                        .xsmall()
                        .label(tr("取消"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pending_confirm = false;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("schema-sync-confirm-run")
                        .danger()
                        .xsmall()
                        .label(tr("确认执行"))
                        .on_click(cx.listener(|this, _, _, cx| this.run_execute(cx))),
                )
        });

        // 5. Left diff tree
        let w_filter = weak.clone();
        let active_filter = self.type_filter;
        let filter_dropdown = compact_select(
            "schema-sync-type-filter",
            active_filter.label(),
            false,
            None,
            cx,
        )
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for opt in DiffTypeFilter::ALL {
                let w = w_filter.clone();
                menu = menu.item(
                    PopupMenuItem::new(opt.label())
                        .checked(active_filter == opt)
                        .on_click(move |_, _, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.type_filter = opt;
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        });

        let w_clear = weak.clone();
        let left_search = integrated_search_header(
            "schema-sync-search-clear",
            &self.search,
            Some(filter_dropdown.into_any_element()),
            move |_, cx| {
                let _ = w_clear.update(cx, |this, cx| {
                    this.query.clear();
                    cx.notify();
                });
            },
            colors,
            cx,
        );

        let all_row_keys: Vec<DiffItemKey> = all_rows.iter().map(|r| r.key.clone()).collect();
        let checked_count = self.checked_items.len();
        let total_count = all_rows.len();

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
                    .gap_2()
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
                                    ("selected", checked_count.to_string()),
                                    ("total", total_count.to_string()),
                                ],
                            )),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("schema-sync-select-all")
                            .ghost()
                            .xsmall()
                            .disabled(busy || all_row_keys.is_empty())
                            .label(tr("全选"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                for k in &all_row_keys {
                                    this.checked_items.insert(k.clone());
                                }
                                this.rebuild_plan();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("schema-sync-select-none")
                            .ghost()
                            .xsmall()
                            .disabled(busy || self.checked_items.is_empty())
                            .label(tr("全不选"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.checked_items.clear();
                                this.rebuild_plan();
                                cx.notify();
                            })),
                    ),
            )
            .child(if filtered_rows.is_empty() {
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
                            .child(if self.preparation.is_none() {
                                tr("尚未执行对比")
                            } else if total_count == 0 {
                                tr("未发现结构差异")
                            } else {
                                tr("当前筛选条件下无匹配对象")
                            }),
                    )
                    .into_any_element()
            } else {
                let mut list = v_flex()
                    .id("schema-sync-diff-list")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll();
                for (ix, row) in filtered_rows.into_iter().enumerate() {
                    let is_checked = self.checked_items.contains(&row.key);
                    let is_selected = self.selected_item.as_ref() == Some(&row.key);
                    let key_for_check = row.key.clone();
                    let key_for_select = row.key.clone();
                    let w_check = weak.clone();
                    let w_select = weak.clone();

                    list = list.child(
                        h_flex()
                            .id(SharedString::from(format!("schema-diff-row-{ix}")))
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
                                let k = key_for_select.clone();
                                let _ = w_select.update(cx, |this, cx| {
                                    this.selected_item = Some(k);
                                    this.active_pane = SchemaSyncPane::Details;
                                    cx.notify();
                                });
                            })
                            .child(
                                Checkbox::new(SharedString::from(format!("schema-diff-cb-{ix}")))
                                    .with_size(gpui_kit::component::Size::Small)
                                    .checked(is_checked)
                                    .on_click(move |checked, _, cx| {
                                        let checked = *checked;
                                        let k = key_for_check.clone();
                                        let _ = w_check.update(cx, |this, cx| {
                                            if checked {
                                                this.checked_items.insert(k);
                                            } else {
                                                this.checked_items.remove(&k);
                                            }
                                            this.rebuild_plan();
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(status_tag(row.kind_label, colors.muted_foreground, colors))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .font_family(SharedString::from(mono.clone()))
                                            .text_xs()
                                            .truncate()
                                            .child(row.name.clone()),
                                    )
                                    .when(!row.detail_summary.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .text_color(colors.muted_foreground)
                                                .truncate()
                                                .child(row.detail_summary.clone()),
                                        )
                                    }),
                            )
                            .child(diff_badge(&row.diff_type, colors)),
                    );
                }
                list.into_any_element()
            });

        // 6. Right workspace pane
        let show_rollback = self.options.enable_rollback;
        let selected_tab_index = match self.active_pane {
            SchemaSyncPane::Details => 0,
            SchemaSyncPane::SyncSql => 1,
            SchemaSyncPane::RollbackSql => {
                if show_rollback {
                    2
                } else {
                    0
                }
            }
            SchemaSyncPane::Logs => {
                if show_rollback {
                    3
                } else {
                    2
                }
            }
        };
        let w_tab = weak.clone();
        let right_tabs = h_flex()
            .h_9()
            .px_3()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(
                TabBar::new("schema-sync-tabs")
                    .underline()
                    .with_size(gpui_kit::component::Size::Medium)
                    .text_sm()
                    .selected_index(selected_tab_index)
                    .on_click(move |index, _, cx| {
                        let target_pane = match (*index, show_rollback) {
                            (0, _) => SchemaSyncPane::Details,
                            (1, _) => SchemaSyncPane::SyncSql,
                            (2, true) => SchemaSyncPane::RollbackSql,
                            (2, false) | (3, true) => SchemaSyncPane::Logs,
                            _ => SchemaSyncPane::Details,
                        };
                        let _ = w_tab.update(cx, |this, cx| {
                            this.active_pane = target_pane;
                            cx.notify();
                        });
                    })
                    .child(UiTab::new().label(tr("变更详情")))
                    .child(UiTab::new().label(tr("同步 SQL")))
                    .when(show_rollback, |this| {
                        this.child(UiTab::new().label(tr("回滚 SQL")))
                    })
                    .child(UiTab::new().label(tr("执行日志"))),
            );

        let right_body = match self.active_pane {
            SchemaSyncPane::Details => self.render_selected_detail(colors, &mono),
            SchemaSyncPane::SyncSql => {
                let mut container = v_flex().flex_1().min_h_0().w_full();
                if let Some(plan) = self.plan.as_ref() {
                    if plan.forward_completeness == RollbackCompleteness::Incomplete
                        && !plan.generation_issues.is_empty()
                    {
                        let issue_text = plan
                            .generation_issues
                            .iter()
                            .take(3)
                            .map(|i| format!("{}: {}", i.name, i.reason))
                            .collect::<Vec<_>>()
                            .join("；");
                        container = container.child(
                            div()
                                .px_3()
                                .py_1p5()
                                .border_b_1()
                                .border_color(colors.warning.opacity(0.4))
                                .bg(colors.warning.opacity(0.1))
                                .text_xs()
                                .text_color(colors.foreground)
                                .child(issue_text),
                        );
                    }
                }
                let w = weak.clone();
                container
                    .child(sql_preview_panel(
                        "schema-forward",
                        &forward_sql,
                        stmt_count,
                        self.copied_forward,
                        tr("当前选择的对象没有生成正向同步 SQL"),
                        move |sql, _, cx| {
                            let _ = w.update(cx, |this, cx| this.copy_sql(sql, false, cx));
                        },
                        &mono,
                        colors,
                    ))
                    .into_any_element()
            }
            SchemaSyncPane::RollbackSql => {
                let mut container = v_flex().flex_1().min_h_0().w_full();
                if let Some(plan) = self.plan.as_ref() {
                    if plan.rollback_completeness == RollbackCompleteness::Incomplete
                        && !plan.missing_rollback_objects.is_empty()
                    {
                        let missing_text = trf(
                            "部分对象无法生成完整回滚脚本（{count} 项）",
                            &[(
                                "count",
                                plan.missing_rollback_objects.len().to_string(),
                            )],
                        );
                        container = container.child(
                            div()
                                .px_3()
                                .py_1p5()
                                .border_b_1()
                                .border_color(colors.warning.opacity(0.4))
                                .bg(colors.warning.opacity(0.1))
                                .text_xs()
                                .text_color(colors.foreground)
                                .child(missing_text),
                        );
                    }
                }
                let w = weak.clone();
                container
                    .child(sql_preview_panel(
                        "schema-rollback",
                        &rollback_sql,
                        rollback_stmt_count,
                        self.copied_rollback,
                        tr("当前选择的对象没有回滚 SQL（或未开启生成回滚脚本）"),
                        move |sql, _, cx| {
                            let _ = w.update(cx, |this, cx| this.copy_sql(sql, true, cx));
                        },
                        &mono,
                        colors,
                    ))
                    .into_any_element()
            }
            SchemaSyncPane::Logs => exec_log_panel(
                "schema-exec",
                &self.exec_logs,
                self.executing,
                self.exec_total,
                tr("点击「执行同步」后，将在此实时显示每条语句的执行状态"),
                &mono,
                colors,
            )
            .into_any_element(),
        };

        let workspace = h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                gpui_kit::component::h_resizable("schema-sync-split")
                    .child(
                        resizable_panel()
                            .size(px(360.))
                            .size_range(px(240.)..px(560.))
                            .fixed()
                            .child(left_pane),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .min_h_0()
                            .child(right_tabs)
                            .child(right_body)
                            .into_any_element(),
                    ),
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
            .when(self.preparation.is_some(), |this| {
                this.child(trf(
                    "新增 {added} · 修改 {modified} · 删除 {removed}",
                    &[
                        ("added", added_count.to_string()),
                        ("modified", modified_count.to_string()),
                        ("removed", removed_count.to_string()),
                    ],
                ))
            })
            .when_some(self.error.clone(), |this, err| {
                this.child(div().text_color(colors.danger).truncate().child(err))
            })
            .when(self.error.is_none(), |this| {
                this.when_some(self.notice.clone(), |this, msg| {
                    this.child(div().text_color(colors.success).truncate().child(msg))
                })
            })
            .child(div().flex_1())
            .when(self.preparation.is_some(), |this| {
                this.child(trf(
                    "可执行 {count} 条 SQL",
                    &[("count", stmt_count.to_string())],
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
    pub(crate) fn open_schema_sync_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = "schema-sync".to_string();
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
            let view = cx.new(|cx| SchemaSyncView::new(initial_source, window, cx));
            self.schema_sync_tabs.insert(key.clone(), view);
            self.tabs.push(Tab {
                kind: TabKind::SchemaSync,
                key,
                title: tr("结构同步").to_string(),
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

    pub(crate) fn schema_sync_pane(
        &self,
        tab: &Tab,
        _cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match self.schema_sync_tabs.get(&tab.key) {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        }
    }
}
