//! In-process backend bridge for Schema Sync (`结构同步`) and Data Sync (`数据同步`).
//!
//! All async database operations execute on [`crate::backend::runtime_handle`] so
//! deep driver/query futures never run on GPUI's small GCD worker stacks.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use omdb_core::data_compare::{
    build_data_compare_sync_plan, prepare_data_compare_from_tables,
    prepare_data_compare_missing_target, wrap_data_sync_plan_with_foreign_key_checks,
    DataCompareFromTablesOptions, DataCompareFromTablesPreparation,
    DataCompareMissingTargetOptions, DataCompareResult, DataCompareSyncPlan,
    DataCompareSyncPlanOptions, DataCompareSyncPlanTableOptions,
};
use omdb_core::data_grid_sql::DataGridColumnInfo;
use omdb_core::db::{ColumnInfo, FunctionInfo, SequenceInfo, TableInfo};
use omdb_core::models::connection::DatabaseType;
use omdb_core::query::{
    connection_readonly_name, execute_sql_statement_with_options_typed, QueryExecutionOptions,
};
use omdb_core::schema::{
    get_columns_core, get_table_ddl_core, list_databases_core, list_foreign_keys_core,
    list_functions_core, list_indexes_core, list_schemas_core_with_visible_filter,
    list_sequences_core, list_tables_core, list_triggers_core,
};
use omdb_core::schema_diff::{
    generate_schema_sync_sql_plan_with_charset, prepare_schema_diff, FunctionDiff, OwnerDiff,
    RuleDiff, SchemaDiffPreparation, SchemaDiffPreparationOptions, SchemaSyncSqlPlan,
    SequenceDiff, TableDiff, TableSchemaDetail,
};
use omdb_core::sql::split_sql_statements_for_database;
use omdb_core::sql_dialect::descriptor::DialectKind;
use omdb_core::transfer::{
    self, TransferColumnNameCase, TransferContent, TransferMode, TransferOwnershipPolicy,
    TransferProgress, TransferRequest, TransferStatus, TransferTableNameCase,
};
use omdb_core::transfer_runner::run_transfer;
use tokio::sync::{mpsc, Semaphore};
use tokio::task::JoinSet;

use crate::backend::{runtime_handle, state};

#[derive(Clone, Debug)]
pub(crate) struct SyncConnectionItem {
    pub id: String,
    pub name: String,
    pub db_type: DatabaseType,
    pub driver_profile: Option<String>,
    pub default_database: Option<String>,
    pub default_schema: Option<String>,
    pub read_only: bool,
    pub is_production: bool,
    pub production_databases: Vec<String>,
}

/// Canonical production check for a sync endpoint connection against the actual
/// target database, using the shared core semantics via a minimal typed config.
/// Falls back to the shared raw-flag matcher only if the typed config cannot be
/// built.
pub(crate) fn connection_item_is_production_database(
    item: &SyncConnectionItem,
    database: &str,
) -> bool {
    let config = serde_json::json!({
        "id": item.id,
        "name": item.name,
        "db_type": item.db_type,
        "host": "",
        "port": 0,
        "username": "",
        "password": "",
        "is_production": item.is_production,
        "production_databases": item.production_databases,
    });
    match serde_json::from_value::<omdb_core::models::connection::ConnectionConfig>(config) {
        Ok(config) => omdb_core::production_safety::is_production_database(&config, database),
        Err(_) => crate::production_database_matches(
            item.is_production,
            &item.production_databases,
            database,
        ),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SyncEndpoint {
    pub connection_id: String,
    pub database: String,
    pub schema: String,
}

impl SyncEndpoint {
    pub fn is_ready(&self) -> bool {
        !self.connection_id.trim().is_empty() && !self.database.trim().is_empty()
    }

    pub fn schema_opt(&self) -> Option<&str> {
        let trimmed = self.schema.trim();
        (!trimmed.is_empty()).then_some(trimmed)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SchemaSyncOptions {
    pub ignore_comments: bool,
    pub cascade_delete: bool,
    pub compare_column_order: bool,
    pub compare_charset: bool,
    pub ignore_table_name_case: bool,
    pub ignore_column_name_case: bool,
    pub enable_rollback: bool,
    pub ignore_foreign_key_checks: bool,
}

impl Default for SchemaSyncOptions {
    fn default() -> Self {
        Self {
            ignore_comments: false,
            cascade_delete: false,
            compare_column_order: false,
            compare_charset: true,
            ignore_table_name_case: false,
            ignore_column_name_case: false,
            enable_rollback: true,
            ignore_foreign_key_checks: false,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SchemaCompareOutput {
    pub source_db_type: DatabaseType,
    pub target_db_type: DatabaseType,
    pub target_schema: Option<String>,
    pub preparation: SchemaDiffPreparation,
    pub plan: SchemaSyncSqlPlan,
}

#[derive(Clone, Debug)]
pub(crate) struct SqlExecEvent {
    pub index: usize,
    pub total: usize,
    pub sql: String,
    pub ok: bool,
    pub error: Option<String>,
    pub finished: bool,
    pub cancelled: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct DataTableCompareEntry {
    pub table_name: String,
    pub target_table_name: String,
    pub target_exists: bool,
    pub columns: Vec<String>,
    pub key_columns: Vec<String>,
    pub column_info: Vec<DataGridColumnInfo>,
    pub preparation: Option<DataCompareFromTablesPreparation>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct DataCompareProgress {
    pub completed: usize,
    pub total: usize,
    pub current_table: String,
    pub entry: Option<DataTableCompareEntry>,
    pub target_db_type: Option<DatabaseType>,
    pub target_schema: Option<String>,
    pub finished: bool,
    pub cancelled: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct BulkTransferOptions {
    pub tables: Vec<String>,
    pub mode: TransferMode,
    pub create_table: bool,
    pub sort_by_fk: bool,
    pub ignore_foreign_key_checks: bool,
    pub batch_size: usize,
}

fn block_on_core<T, F>(future: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>> + Send + 'static,
    T: Send + 'static,
{
    let handle = runtime_handle()?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    handle.spawn(async move {
        let _ = tx.send(future.await);
    });
    rx.recv()
        .unwrap_or_else(|_| Err(crate::tr("同步后台任务意外中止").to_string()))
}

pub(crate) fn list_connections() -> Result<Vec<SyncConnectionItem>, String> {
    let app = state()?;
    block_on_core(async move {
        let configs = app.storage.load_connections().await?;
        {
            let mut current = app.configs.write().await;
            current.clear();
            for config in &configs {
                current.insert(config.id.clone(), config.clone());
            }
        }
        Ok(configs
            .into_iter()
            .filter(|c| !c.one_time)
            .map(|c| SyncConnectionItem {
                id: c.id,
                name: c.name,
                db_type: c.db_type,
                driver_profile: c.driver_profile,
                default_database: c.database,
                default_schema: c.default_schema,
                read_only: c.read_only,
                is_production: c.is_production,
                production_databases: c.production_databases,
            })
            .collect())
    })
}

pub(crate) fn list_databases(connection_id: String) -> Result<Vec<String>, String> {
    let app = state()?;
    block_on_core(async move {
        let items = list_databases_core(&app, &connection_id).await?;
        Ok(items.into_iter().map(|d| d.name).collect())
    })
}

pub(crate) fn list_schemas(connection_id: String, database: String) -> Result<Vec<String>, String> {
    let app = state()?;
    block_on_core(async move {
        list_schemas_core_with_visible_filter(&app, &connection_id, &database, false).await
    })
}

pub(crate) fn list_tables(endpoint: SyncEndpoint) -> Result<Vec<TableInfo>, String> {
    let app = state()?;
    block_on_core(async move {
        let schema = endpoint.schema_opt().unwrap_or(endpoint.database.as_str());
        list_tables_core(
            &app,
            &endpoint.connection_id,
            &endpoint.database,
            schema,
            None,
            None,
            None,
            None,
            None,
        )
        .await
    })
}

pub(crate) fn list_column_names(
    connection_id: String,
    database: String,
    schema: String,
    table: String,
) -> Result<Vec<String>, String> {
    let app = state()?;
    block_on_core(async move {
        let effective_schema = if schema.trim().is_empty() {
            database.clone()
        } else {
            schema
        };
        let cols =
            get_columns_core(&app, &connection_id, &database, &effective_schema, &table).await?;
        Ok(cols.into_iter().map(|c| c.name).collect())
    })
}

async fn load_table_details(
    app: &Arc<omdb_core::connection::AppState>,
    endpoint: &SyncEndpoint,
    tables: &[TableInfo],
) -> Vec<TableSchemaDetail> {
    let effective_schema = endpoint
        .schema_opt()
        .unwrap_or(endpoint.database.as_str())
        .to_string();
    let semaphore = Arc::new(Semaphore::new(6));
    let mut join_set = JoinSet::new();

    for table in tables.iter().filter(|t| !t.table_type.eq_ignore_ascii_case("VIEW")) {
        let app = app.clone();
        let semaphore = semaphore.clone();
        let conn_id = endpoint.connection_id.clone();
        let database = endpoint.database.clone();
        let schema = effective_schema.clone();
        let name = table.name.clone();

        join_set.spawn(async move {
            let Ok(_permit) = semaphore.acquire_owned().await else {
                return None;
            };
            let columns = get_columns_core(&app, &conn_id, &database, &schema, &name)
                .await
                .unwrap_or_default();
            let indexes = list_indexes_core(&app, &conn_id, &database, &schema, &name)
                .await
                .unwrap_or_default();
            let foreign_keys = list_foreign_keys_core(&app, &conn_id, &database, &schema, &name)
                .await
                .unwrap_or_default();
            let triggers = list_triggers_core(&app, &conn_id, &database, &schema, &name)
                .await
                .unwrap_or_default();
            let ddl = get_table_ddl_core(&app, &conn_id, &database, &schema, &name, None)
                .await
                .ok()
                .filter(|s| !s.trim().is_empty());
            Some(TableSchemaDetail {
                name,
                columns,
                indexes,
                foreign_keys,
                triggers,
                ddl,
            })
        });
    }

    let mut details = Vec::with_capacity(tables.len());
    while let Some(res) = join_set.join_next().await {
        if let Ok(Some(detail)) = res {
            details.push(detail);
        }
    }
    details.sort_by(|a, b| a.name.cmp(&b.name));
    details
}

async fn load_functions_and_sequences(
    app: &Arc<omdb_core::connection::AppState>,
    endpoint: &SyncEndpoint,
) -> (Vec<FunctionInfo>, Vec<SequenceInfo>) {
    let schema = endpoint.schema_opt().unwrap_or(endpoint.database.as_str());
    let functions = list_functions_core(app, &endpoint.connection_id, &endpoint.database, schema)
        .await
        .unwrap_or_default();
    let sequences =
        list_sequences_core(app, &endpoint.connection_id, &endpoint.database, schema, false)
            .await
            .unwrap_or_default();
    (functions, sequences)
}

pub(crate) fn compare_schemas(
    source: SyncEndpoint,
    target: SyncEndpoint,
    options: SchemaSyncOptions,
) -> Result<SchemaCompareOutput, String> {
    let app = state()?;
    block_on_core(async move {
        let source_db_type = transfer::get_db_type(&app, &source.connection_id).await?;
        let target_db_type = transfer::get_db_type(&app, &target.connection_id).await?;

        let source_schema = source.schema_opt().unwrap_or(source.database.as_str());
        let target_schema_str = target.schema_opt().unwrap_or(target.database.as_str());

        let (source_tables, target_tables) = tokio::try_join!(
            list_tables_core(
                &app,
                &source.connection_id,
                &source.database,
                source_schema,
                None,
                None,
                None,
                None,
                None,
            ),
            list_tables_core(
                &app,
                &target.connection_id,
                &target.database,
                target_schema_str,
                None,
                None,
                None,
                None,
                None,
            )
        )?;

        let (
            source_details,
            target_details,
            (source_functions, source_sequences),
            (target_functions, target_sequences),
        ) = tokio::join!(
            load_table_details(&app, &source, &source_tables),
            load_table_details(&app, &target, &target_tables),
            load_functions_and_sequences(&app, &source),
            load_functions_and_sequences(&app, &target)
        );

        let target_schema_opt = target.schema_opt().map(ToOwned::to_owned);
        let prep_options = SchemaDiffPreparationOptions {
            source_tables,
            target_tables,
            source_details,
            target_details,
            source_functions,
            target_functions,
            source_sequences,
            target_sequences,
            database_type: target_db_type,
            target_schema: target_schema_opt.clone(),
            ignore_comments: options.ignore_comments,
            cascade_delete: options.cascade_delete,
            compare_column_order: options.compare_column_order,
            compare_charset: options.compare_charset,
            ignore_table_name_case: options.ignore_table_name_case,
            ignore_column_name_case: options.ignore_column_name_case,
            enable_rollback: options.enable_rollback,
            source_dialect: Some(DialectKind::from_database_type(source_db_type)),
            target_dialect: Some(DialectKind::from_database_type(target_db_type)),
            ..Default::default()
        };

        let preparation = prepare_schema_diff(prep_options);
        let plan = rebuild_schema_sync_plan(
            &preparation.diffs,
            &preparation.function_diffs,
            &preparation.sequence_diffs,
            &preparation.rule_diffs,
            &preparation.owner_diffs,
            source_db_type,
            target_db_type,
            target_schema_opt.as_deref(),
            &options,
        );

        Ok(SchemaCompareOutput {
            source_db_type,
            target_db_type,
            target_schema: target_schema_opt,
            preparation,
            plan,
        })
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn rebuild_schema_sync_plan(
    diffs: &[TableDiff],
    function_diffs: &[FunctionDiff],
    sequence_diffs: &[SequenceDiff],
    rule_diffs: &[RuleDiff],
    owner_diffs: &[OwnerDiff],
    source_db_type: DatabaseType,
    target_db_type: DatabaseType,
    target_schema: Option<&str>,
    options: &SchemaSyncOptions,
) -> SchemaSyncSqlPlan {
    generate_schema_sync_sql_plan_with_charset(
        diffs,
        function_diffs,
        sequence_diffs,
        rule_diffs,
        owner_diffs,
        target_db_type,
        target_schema,
        options.cascade_delete,
        Some(DialectKind::from_database_type(source_db_type)),
        &[],
        options.enable_rollback,
        options.ignore_foreign_key_checks,
        None,
        options.compare_charset,
    )
}

pub(crate) fn split_statements(sql: &str, db_type: DatabaseType) -> Vec<String> {
    split_sql_statements_for_database(sql, db_type)
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn sqlite_foreign_keys_pragma_toggle(stmt: &str) -> Option<bool> {
    let trimmed = stmt.trim().trim_end_matches(';').trim();
    let (lhs, rhs) = trimmed.split_once('=')?;
    let mut parts = lhs.split_whitespace();
    let kw = parts.next()?;
    let name = parts.next()?;
    if parts.next().is_some()
        || !kw.eq_ignore_ascii_case("PRAGMA")
        || !name.eq_ignore_ascii_case("foreign_keys")
    {
        return None;
    }
    let value = rhs.trim();
    if value.eq_ignore_ascii_case("OFF") || value == "0" {
        Some(false)
    } else if value.eq_ignore_ascii_case("ON") || value == "1" {
        Some(true)
    } else {
        None
    }
}

pub(crate) fn start_execute_sql_script(
    target: SyncEndpoint,
    target_db_type: DatabaseType,
    sql: String,
    cancel: Arc<AtomicBool>,
) -> Result<mpsc::UnboundedReceiver<SqlExecEvent>, String> {
    let app = state()?;
    let handle = runtime_handle()?;
    let statements = split_statements(&sql, target_db_type);
    if statements.is_empty() {
        return Err(crate::tr("没有可执行的目标 SQL 语句").to_string());
    }

    let (tx, rx) = mpsc::unbounded_channel();
    handle.spawn(async move {
        if let Some(name) = connection_readonly_name(&app, &target.connection_id).await {
            let _ = tx.send(SqlExecEvent {
                index: 0,
                total: statements.len(),
                sql: String::new(),
                ok: false,
                error: Some(crate::trf(
                    "目标连接「{name}」为只读连接，已阻止写入",
                    &[("name", name)],
                )),
                finished: true,
                cancelled: false,
            });
            return;
        }

        let session_id = format!("sync-script-{}", uuid::Uuid::new_v4());
        let pool_db = (!target.database.is_empty()).then_some(target.database.as_str());
        let exec_options = QueryExecutionOptions {
            client_session_id: Some(session_id.clone()),
            ..Default::default()
        };
        let mut sqlite_fk_disabled_needs_restore = false;
        let mut aborted_early = false;

        let total = statements.len();
        let schema_owned = target.schema_opt().map(ToOwned::to_owned);
        for (index, stmt) in statements.into_iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                let _ = tx.send(SqlExecEvent {
                    index,
                    total,
                    sql: stmt,
                    ok: false,
                    error: None,
                    finished: true,
                    cancelled: true,
                });
                aborted_early = true;
                break;
            }
            let res = execute_sql_statement_with_options_typed(
                &app,
                &target.connection_id,
                &target.database,
                &stmt,
                schema_owned.as_deref(),
                None,
                exec_options.clone(),
            )
            .await;

            match res {
                Ok(_) => {
                    if target_db_type == DatabaseType::Sqlite {
                        if let Some(enabled) = sqlite_foreign_keys_pragma_toggle(&stmt) {
                            sqlite_fk_disabled_needs_restore = !enabled;
                        }
                    }
                    let is_last = index + 1 == total;
                    let _ = tx.send(SqlExecEvent {
                        index,
                        total,
                        sql: stmt,
                        ok: true,
                        error: None,
                        finished: is_last,
                        cancelled: false,
                    });
                }
                Err(error) => {
                    let _ = tx.send(SqlExecEvent {
                        index,
                        total,
                        sql: stmt,
                        ok: false,
                        error: Some(error.into_legacy_string()),
                        finished: true,
                        cancelled: false,
                    });
                    aborted_early = true;
                    break;
                }
            }
        }

        let closed = app
            .close_client_session_pool(&target.connection_id, pool_db, &session_id)
            .await
            .unwrap_or(false);
        if !closed && aborted_early && sqlite_fk_disabled_needs_restore {
            let _ = execute_sql_statement_with_options_typed(
                &app,
                &target.connection_id,
                &target.database,
                "PRAGMA foreign_keys = ON",
                schema_owned.as_deref(),
                None,
                exec_options,
            )
            .await;
        }
    });

    Ok(rx)
}

fn to_grid_column_info(col: &ColumnInfo) -> DataGridColumnInfo {
    DataGridColumnInfo {
        name: col.name.clone(),
        data_type: col.data_type.clone(),
        is_nullable: col.is_nullable,
        is_primary_key: col.is_primary_key,
        column_default: col.column_default.clone(),
        extra: col.extra.clone(),
        collation: col.collation.clone(),
    }
}

fn match_columns_for_diff(
    source_cols: &[ColumnInfo],
    target_cols: &[ColumnInfo],
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<DataGridColumnInfo>) {
    let mut source_by_lower: HashMap<String, &ColumnInfo> = HashMap::new();
    for col in source_cols {
        source_by_lower
            .entry(col.name.to_ascii_lowercase())
            .or_insert(col);
    }

    let mut target_col_names = Vec::new();
    let mut aligned_source_names = Vec::new();
    let mut key_columns = Vec::new();
    let mut column_info = Vec::new();

    for tcol in target_cols {
        if let Some(scol) = source_by_lower.get(&tcol.name.to_ascii_lowercase()) {
            target_col_names.push(tcol.name.clone());
            aligned_source_names.push(scol.name.clone());
            if tcol.is_primary_key || scol.is_primary_key {
                key_columns.push(tcol.name.clone());
            }
            column_info.push(to_grid_column_info(tcol));
        }
    }

    (
        target_col_names,
        aligned_source_names,
        key_columns,
        column_info,
    )
}

fn resolve_fk_ordered_tables(tables: &[String], raw_edges: &[(String, String)]) -> Vec<String> {
    if tables.len() <= 1 || raw_edges.is_empty() {
        return tables.to_vec();
    }
    let canonical_by_lower: HashMap<String, &str> = tables
        .iter()
        .map(|name| (name.to_ascii_lowercase(), name.as_str()))
        .collect();
    let normalized_edges: Vec<(String, String)> = raw_edges
        .iter()
        .filter_map(|(child, parent)| {
            let child_name = canonical_by_lower.get(&child.to_ascii_lowercase())?;
            let parent_name = canonical_by_lower.get(&parent.to_ascii_lowercase())?;
            if child_name == parent_name {
                return None;
            }
            Some(((*child_name).to_string(), (*parent_name).to_string()))
        })
        .collect();
    if normalized_edges.is_empty() {
        return tables.to_vec();
    }
    transfer::sort_table_names_by_dependencies(tables, &normalized_edges, true)
}

pub(crate) fn start_compare_tables_data(
    source: SyncEndpoint,
    target: SyncEndpoint,
    tables: Vec<String>,
    target_table_names: HashSet<String>,
    cancel: Arc<AtomicBool>,
) -> Result<mpsc::UnboundedReceiver<DataCompareProgress>, String> {
    let app = state()?;
    let handle = runtime_handle()?;
    if tables.is_empty() {
        return Err(crate::tr("请先选择需要对比的数据表").to_string());
    }

    let (tx, rx) = mpsc::unbounded_channel();
    handle.spawn(async move {
        let target_db_type = match transfer::get_db_type(&app, &target.connection_id).await {
            Ok(db) => db,
            Err(error) => {
                let _ = tx.send(DataCompareProgress {
                    completed: 0,
                    total: tables.len(),
                    current_table: String::new(),
                    entry: None,
                    target_db_type: None,
                    target_schema: target.schema_opt().map(ToOwned::to_owned),
                    finished: true,
                    cancelled: false,
                    error: Some(error),
                });
                return;
            }
        };

        let source_schema = source
            .schema_opt()
            .unwrap_or(source.database.as_str())
            .to_string();
        let target_schema_eff = target
            .schema_opt()
            .unwrap_or(target.database.as_str())
            .to_string();
        let target_schema_opt = target.schema_opt().map(ToOwned::to_owned);
        let target_lower_map: HashMap<String, String> = target_table_names
            .iter()
            .map(|name| (name.to_ascii_lowercase(), name.clone()))
            .collect();

        let ordered_tables = if tables.len() > 1 {
            let mut raw_edges = Vec::new();
            for table_name in &tables {
                if cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(DataCompareProgress {
                        completed: 0,
                        total: tables.len(),
                        current_table: table_name.clone(),
                        entry: None,
                        target_db_type: Some(target_db_type),
                        target_schema: target_schema_opt.clone(),
                        finished: true,
                        cancelled: true,
                        error: None,
                    });
                    return;
                }
                let fks = if let Some(target_table) =
                    target_lower_map.get(&table_name.to_ascii_lowercase())
                {
                    list_foreign_keys_core(
                        &app,
                        &target.connection_id,
                        &target.database,
                        &target_schema_eff,
                        target_table,
                    )
                    .await
                    .unwrap_or_default()
                } else {
                    list_foreign_keys_core(
                        &app,
                        &source.connection_id,
                        &source.database,
                        &source_schema,
                        table_name,
                    )
                    .await
                    .unwrap_or_default()
                };
                for fk in fks {
                    raw_edges.push((table_name.clone(), fk.ref_table));
                }
            }
            resolve_fk_ordered_tables(&tables, &raw_edges)
        } else {
            tables
        };

        let total = ordered_tables.len();
        for (idx, table_name) in ordered_tables.into_iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                let _ = tx.send(DataCompareProgress {
                    completed: idx,
                    total,
                    current_table: table_name,
                    entry: None,
                    target_db_type: Some(target_db_type),
                    target_schema: target_schema_opt.clone(),
                    finished: true,
                    cancelled: true,
                    error: None,
                });
                return;
            }

            let source_cols = match get_columns_core(
                &app,
                &source.connection_id,
                &source.database,
                &source_schema,
                &table_name,
            )
            .await
            {
                Ok(cols) => cols,
                Err(error) => {
                    let entry = DataTableCompareEntry {
                        table_name: table_name.clone(),
                        target_table_name: table_name.clone(),
                        target_exists: false,
                        columns: Vec::new(),
                        key_columns: Vec::new(),
                        column_info: Vec::new(),
                        preparation: None,
                        error: Some(crate::trf(
                            "读取源表列信息失败：{error}",
                            &[("error", error)],
                        )),
                    };
                    let _ = tx.send(DataCompareProgress {
                        completed: idx + 1,
                        total,
                        current_table: table_name,
                        entry: Some(entry),
                        target_db_type: Some(target_db_type),
                        target_schema: target_schema_opt.clone(),
                        finished: idx + 1 == total,
                        cancelled: false,
                        error: None,
                    });
                    continue;
                }
            };

            let target_match = target_lower_map.get(&table_name.to_ascii_lowercase()).cloned();
            let entry = if let Some(target_table) = target_match {
                match get_columns_core(
                    &app,
                    &target.connection_id,
                    &target.database,
                    &target_schema_eff,
                    &target_table,
                )
                .await
                {
                    Ok(target_cols) => {
                        let (columns, aligned_source, key_columns, column_info) =
                            match_columns_for_diff(&source_cols, &target_cols);
                        if columns.is_empty() {
                            DataTableCompareEntry {
                                table_name: table_name.clone(),
                                target_table_name: target_table.clone(),
                                target_exists: true,
                                columns,
                                key_columns,
                                column_info,
                                preparation: None,
                                error: Some(crate::tr("源表与目标表没有可匹配的同名列").to_string()),
                            }
                        } else if key_columns.is_empty() {
                            DataTableCompareEntry {
                                table_name: table_name.clone(),
                                target_table_name: target_table.clone(),
                                target_exists: true,
                                columns,
                                key_columns,
                                column_info,
                                preparation: None,
                                error: Some(crate::tr("未检测到主键，差异对比需要主键（建议使用整表批量传输）").to_string()),
                            }
                        } else {
                            let res = prepare_data_compare_from_tables(
                                &app,
                                DataCompareFromTablesOptions {
                                    source_connection_id: source.connection_id.clone(),
                                    source_database: source.database.clone(),
                                    source_schema: source_schema.clone(),
                                    source_table: table_name.clone(),
                                    target_connection_id: target.connection_id.clone(),
                                    target_database: target.database.clone(),
                                    target_schema: target_schema_eff.clone(),
                                    target_table: target_table.clone(),
                                    columns: columns.clone(),
                                    key_columns: key_columns.clone(),
                                    ignored_columns: Vec::new(),
                                    source_columns: Some(aligned_source),
                                    fetch_batch_size: None,
                                    degradation_threshold: None,
                                    sampling_strategy: None,
                                    enable_checksum: Some(true),
                                },
                            )
                            .await;
                            match res {
                                Ok(prep) => DataTableCompareEntry {
                                    table_name: table_name.clone(),
                                    target_table_name: target_table.clone(),
                                    target_exists: true,
                                    columns,
                                    key_columns,
                                    column_info,
                                    preparation: Some(prep),
                                    error: None,
                                },
                                Err(error) => DataTableCompareEntry {
                                    table_name: table_name.clone(),
                                    target_table_name: target_table.clone(),
                                    target_exists: true,
                                    columns,
                                    key_columns,
                                    column_info,
                                    preparation: None,
                                    error: Some(error),
                                },
                            }
                        }
                    }
                    Err(error) => DataTableCompareEntry {
                        table_name: table_name.clone(),
                        target_table_name: target_table,
                        target_exists: true,
                        columns: Vec::new(),
                        key_columns: Vec::new(),
                        column_info: Vec::new(),
                        preparation: None,
                        error: Some(crate::trf(
                            "读取目标表列信息失败：{error}",
                            &[("error", error)],
                        )),
                    },
                }
            } else {
                let columns: Vec<String> = source_cols.iter().map(|c| c.name.clone()).collect();
                let key_columns: Vec<String> = source_cols
                    .iter()
                    .filter(|c| c.is_primary_key)
                    .map(|c| c.name.clone())
                    .collect();
                let column_info: Vec<DataGridColumnInfo> =
                    source_cols.iter().map(to_grid_column_info).collect();
                let res = prepare_data_compare_missing_target(
                    &app,
                    DataCompareMissingTargetOptions {
                        source_connection_id: source.connection_id.clone(),
                        source_database: source.database.clone(),
                        source_schema: source_schema.clone(),
                        source_table: table_name.clone(),
                        target_connection_id: target.connection_id.clone(),
                        target_database: target.database.clone(),
                        target_schema: target_schema_eff.clone(),
                        target_table: table_name.clone(),
                        key_columns: key_columns.clone(),
                        fetch_batch_size: None,
                        degradation_threshold: None,
                    },
                )
                .await;
                match res {
                    Ok(prep) => DataTableCompareEntry {
                        table_name: table_name.clone(),
                        target_table_name: table_name.clone(),
                        target_exists: false,
                        columns,
                        key_columns,
                        column_info,
                        preparation: Some(prep),
                        error: None,
                    },
                    Err(error) => DataTableCompareEntry {
                        table_name: table_name.clone(),
                        target_table_name: table_name.clone(),
                        target_exists: false,
                        columns,
                        key_columns,
                        column_info,
                        preparation: None,
                        error: Some(error),
                    },
                }
            };

            let _ = tx.send(DataCompareProgress {
                completed: idx + 1,
                total,
                current_table: table_name,
                entry: Some(entry),
                target_db_type: Some(target_db_type),
                target_schema: target_schema_opt.clone(),
                finished: idx + 1 == total,
                cancelled: false,
                error: None,
            });
        }
    });

    Ok(rx)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn rebuild_data_sync_plan(
    entries: &[DataTableCompareEntry],
    selected_tables: &HashSet<String>,
    include_insert: bool,
    include_update: bool,
    include_delete: bool,
    target_db_type: DatabaseType,
    target_driver_profile: Option<&str>,
    target_schema: Option<&str>,
    ignore_foreign_key_checks: bool,
) -> DataCompareSyncPlan {
    let tables = entries
        .iter()
        .filter(|entry| selected_tables.contains(&entry.table_name))
        .filter_map(|entry| {
            let prep = entry.preparation.as_ref()?;
            if !prep.sync_eligible {
                return None;
            }
            let diff = DataCompareResult {
                added: if include_insert {
                    prep.result.added.clone()
                } else {
                    Vec::new()
                },
                removed: if include_delete {
                    prep.result.removed.clone()
                } else {
                    Vec::new()
                },
                modified: if include_update {
                    prep.result.modified.clone()
                } else {
                    Vec::new()
                },
                ignored_only_count: prep.result.ignored_only_count,
            };
            Some(DataCompareSyncPlanTableOptions {
                table_name: entry.target_table_name.clone(),
                schema: target_schema.map(ToOwned::to_owned),
                columns: entry.columns.clone(),
                key_columns: entry.key_columns.clone(),
                column_info: entry.column_info.clone(),
                diff,
                database_type: Some(target_db_type),
                pre_sync_statements: prep.pre_sync_statements.clone(),
                sync_eligible: prep.sync_eligible,
            })
        })
        .collect::<Vec<_>>();

    let plan = build_data_compare_sync_plan(DataCompareSyncPlanOptions { tables });
    if ignore_foreign_key_checks {
        wrap_data_sync_plan_with_foreign_key_checks(plan, target_db_type, target_driver_profile)
    } else {
        plan
    }
}

pub(crate) fn start_bulk_transfer(
    source: SyncEndpoint,
    target: SyncEndpoint,
    options: BulkTransferOptions,
) -> Result<(String, mpsc::UnboundedReceiver<TransferProgress>), String> {
    let app = state()?;
    let handle = runtime_handle()?;
    if options.tables.is_empty() {
        return Err(crate::tr("请先选择要传输的数据表").to_string());
    }

    let transfer_id = format!("sync-{}", uuid::Uuid::new_v4());
    let transfer_id_ret = transfer_id.clone();
    let (tx, rx) = mpsc::unbounded_channel();

    handle.spawn(async move {
        let terminal_err = |msg: String| TransferProgress {
            oracle_package_approval: None,
            oracle_package_preflight: None,
            oracle_routine_operation: None,
            transfer_id: transfer_id.clone(),
            table: String::new(),
            table_index: 0,
            total_tables: options.tables.len(),
            rows_transferred: 0,
            total_rows: None,
            status: TransferStatus::Error,
            error: Some(msg),
            terminal: true,
        };

        if let Some(name) = connection_readonly_name(&app, &target.connection_id).await {
            let _ = tx.send(terminal_err(crate::trf(
                "目标连接「{name}」为只读连接，已阻止写入",
                &[("name", name)],
            )));
            return;
        }

        let source_db_type = match transfer::get_db_type(&app, &source.connection_id).await {
            Ok(db) => db,
            Err(error) => {
                let _ = tx.send(terminal_err(error));
                return;
            }
        };
        let target_db_type = match transfer::get_db_type(&app, &target.connection_id).await {
            Ok(db) => db,
            Err(error) => {
                let _ = tx.send(terminal_err(error));
                return;
            }
        };

        let source_schema = source
            .schema_opt()
            .unwrap_or(source.database.as_str())
            .to_string();
        let target_schema = target
            .schema_opt()
            .unwrap_or(target.database.as_str())
            .to_string();

        let tables = if options.sort_by_fk && options.tables.len() > 1 {
            transfer::sort_tables_by_fk_dependency(
                &app,
                &source.connection_id,
                &source.database,
                &source_schema,
                &options.tables,
                true,
            )
            .await
            .unwrap_or_else(|_| options.tables.clone())
        } else {
            options.tables.clone()
        };

        let req = TransferRequest {
            transfer_id: transfer_id.clone(),
            source_connection_id: source.connection_id.clone(),
            source_database: source.database.clone(),
            source_schema,
            source_catalog: None,
            target_connection_id: target.connection_id.clone(),
            target_database: target.database.clone(),
            target_schema,
            target_catalog: None,
            tables,
            create_table: options.create_table,
            content: if options.create_table {
                TransferContent::StructureAndData
            } else {
                TransferContent::DataOnly
            },
            objects: Some(Vec::new()),
            mode: options.mode,
            target_table_name_case: TransferTableNameCase::Preserve,
            target_table_names: HashMap::new(),
            target_column_name_case: TransferColumnNameCase::Preserve,
            quote_target_column_names: true,
            ownership_policy: TransferOwnershipPolicy::Preserve,
            batch_size: options.batch_size.max(1),
            table_filters: HashMap::new(),
            drop_target_before_create: false,
            drop_target_confirmed: false,
            oracle_packages: None,
        };

        if let Err(error) = transfer::check_data_charset_transfer(&app, &req).await {
            let _ = tx.send(terminal_err(error));
            return;
        }
        if let Err(error) = transfer::validate_transfer_request(&req) {
            let _ = tx.send(terminal_err(error));
            return;
        }
        if let Err(error) =
            transfer::validate_transfer_database_pair(&req, &source_db_type, &target_db_type)
        {
            let _ = tx.send(terminal_err(error));
            return;
        }

        let source_pool_key = match transfer::ensure_transfer_pool(
            &app,
            &req.source_connection_id,
            &req.source_database,
            req.source_catalog.as_deref(),
        )
        .await
        {
            Ok(key) => key,
            Err(error) => {
                let _ = tx.send(terminal_err(error));
                return;
            }
        };
        let target_pool_key = match transfer::ensure_transfer_pool(
            &app,
            &req.target_connection_id,
            &req.target_database,
            req.target_catalog.as_deref(),
        )
        .await
        {
            Ok(key) => key,
            Err(error) => {
                let _ = tx.send(terminal_err(error));
                return;
            }
        };

        if let Err(error) =
            transfer::ensure_transfer_source_types_supported(&app, &req, &source_pool_key).await
        {
            let _ = tx.send(terminal_err(error));
            return;
        }

        let checks_disabled_pool = if options.ignore_foreign_key_checks {
            let target_profile = {
                let configs = app.configs.read().await;
                configs
                    .get(&target.connection_id)
                    .and_then(|config| config.driver_profile.clone())
            };
            if omdb_core::data_compare::supports_mysql_foreign_key_check_toggle(
                target_db_type,
                target_profile.as_deref(),
            ) {
                match app.pool_handle(&target_pool_key).await {
                    Some(omdb_core::connection::PoolKind::Mysql(pool, _))
                        if !pool.is_stateless_http_tunnel() =>
                    {
                        Some(target_pool_key.clone())
                    }
                    _ => None,
                }
            } else {
                None
            }
        } else {
            None
        };

        let tx_progress = tx.clone();
        let terminal = transfer::with_transfer_target_foreign_key_checks_disabled(
            checks_disabled_pool,
            run_transfer(
                app,
                req,
                source_db_type,
                target_db_type,
                source_pool_key,
                target_pool_key,
                None,
                None,
                move |progress| {
                    let _ = tx_progress.send(progress);
                },
            ),
        )
        .await;
        let _ = tx.send(terminal);
        transfer::clear_cancelled(&transfer_id).await;
    });

    Ok((transfer_id_ret, rx))
}

pub(crate) fn cancel_bulk_transfer(transfer_id: String) {
    if let Ok(handle) = runtime_handle() {
        handle.spawn(async move {
            transfer::set_cancelled(&transfer_id).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omdb_core::data_compare::DataCompareRow;

    fn sample_entry(table: &str, added_id: i64) -> DataTableCompareEntry {
        let mut values = HashMap::new();
        values.insert("id".to_string(), serde_json::json!(added_id));
        let mut key_values = HashMap::new();
        key_values.insert("id".to_string(), serde_json::json!(added_id));
        let diff = DataCompareResult {
            added: vec![DataCompareRow {
                key: added_id.to_string(),
                key_values,
                values,
            }],
            removed: Vec::new(),
            modified: Vec::new(),
            ignored_only_count: 0,
        };
        DataTableCompareEntry {
            table_name: table.to_string(),
            target_table_name: table.to_string(),
            target_exists: true,
            columns: vec!["id".to_string()],
            key_columns: vec!["id".to_string()],
            column_info: Vec::new(),
            preparation: Some(DataCompareFromTablesPreparation {
                result: diff,
                sync_statements: Vec::new(),
                sync_sql: String::new(),
                pre_sync_statements: Vec::new(),
                source_row_count: 1,
                target_row_count: 0,
                source_truncated: false,
                target_truncated: false,
                row_budget: 100,
                sync_eligible: true,
                degradation_level: Some("full".to_string()),
                sampling_rate: Some(1.0),
                confidence_score: Some(1.0),
                verification_method: Some("full_compare".to_string()),
                source_checksums: None,
                target_checksums: None,
            }),
            error: None,
        }
    }

    #[test]
    fn rebuild_data_sync_plan_wraps_mysql_and_sqlite_when_enabled() {
        let entries = vec![sample_entry("manuscripts", 1)];
        let selected: HashSet<String> = ["manuscripts".to_string()].into_iter().collect();

        let mysql_wrapped = rebuild_data_sync_plan(
            &entries,
            &selected,
            true,
            true,
            false,
            DatabaseType::Mysql,
            None,
            Some("platform"),
            true,
        );
        assert_eq!(mysql_wrapped.statement_count, 3);
        assert_eq!(mysql_wrapped.sync_statements[0], "SET FOREIGN_KEY_CHECKS = 0;");
        assert!(mysql_wrapped.sync_statements[1].starts_with("INSERT INTO `platform`.`manuscripts`"));
        assert_eq!(mysql_wrapped.sync_statements[2], "SET FOREIGN_KEY_CHECKS = 1;");

        let mysql_plain = rebuild_data_sync_plan(
            &entries,
            &selected,
            true,
            true,
            false,
            DatabaseType::Mysql,
            None,
            Some("platform"),
            false,
        );
        assert_eq!(mysql_plain.statement_count, 1);

        let sqlite_wrapped = rebuild_data_sync_plan(
            &entries,
            &selected,
            true,
            true,
            false,
            DatabaseType::Sqlite,
            None,
            None,
            true,
        );
        assert_eq!(sqlite_wrapped.statement_count, 3);
        assert_eq!(sqlite_wrapped.sync_statements[0], "PRAGMA foreign_keys = OFF;");
        assert_eq!(sqlite_wrapped.sync_statements[2], "PRAGMA foreign_keys = ON;");

        let doris_plan = rebuild_data_sync_plan(
            &entries,
            &selected,
            true,
            true,
            false,
            DatabaseType::Mysql,
            Some("doris"),
            Some("platform"),
            true,
        );
        assert_eq!(doris_plan.statement_count, 1);

        let pg_plan = rebuild_data_sync_plan(
            &entries,
            &selected,
            true,
            true,
            false,
            DatabaseType::Postgres,
            None,
            Some("public"),
            true,
        );
        assert_eq!(pg_plan.statement_count, 1);

        let empty_plan = rebuild_data_sync_plan(
            &entries,
            &selected,
            false,
            false,
            false,
            DatabaseType::Mysql,
            None,
            Some("platform"),
            true,
        );
        assert_eq!(empty_plan.statement_count, 0);
        assert!(empty_plan.sync_sql.is_empty());
    }

    #[test]
    fn resolve_fk_ordered_tables_sorts_parents_first_and_skips_self_fks() {
        let tables = vec!["manuscripts".to_string(), "users".to_string()];
        let edges = vec![
            ("MANUSCRIPTS".to_string(), "Users".to_string()),
            ("users".to_string(), "users".to_string()),
        ];
        assert_eq!(
            resolve_fk_ordered_tables(&tables, &edges),
            vec!["users".to_string(), "manuscripts".to_string()]
        );

        let self_only = vec![("users".to_string(), "users".to_string())];
        assert_eq!(resolve_fk_ordered_tables(&tables, &self_only), tables);
    }

    #[test]
    fn sqlite_foreign_keys_pragma_toggle_parses_variants() {
        assert_eq!(
            sqlite_foreign_keys_pragma_toggle("PRAGMA foreign_keys = OFF;"),
            Some(false)
        );
        assert_eq!(
            sqlite_foreign_keys_pragma_toggle("  pragma   FOREIGN_KEYS=0 "),
            Some(false)
        );
        assert_eq!(
            sqlite_foreign_keys_pragma_toggle("PRAGMA foreign_keys = ON;"),
            Some(true)
        );
        assert_eq!(
            sqlite_foreign_keys_pragma_toggle("pragma foreign_keys = 1"),
            Some(true)
        );
        assert_eq!(sqlite_foreign_keys_pragma_toggle("PRAGMA foreign_keys;"), None);
        assert_eq!(
            sqlite_foreign_keys_pragma_toggle("SELECT 'PRAGMA foreign_keys = OFF'"),
            None
        );
    }
}
