//! The desktop's in-process backend.
//!
//! The Tauri build calls `omdb-core` from the app process. The GPUI build keeps
//! that property instead of running `omdb-web` as a localhost sidecar: this
//! module owns the core state and a private Tokio runtime, and translates the
//! old HTTP-shaped route strings into direct core calls. No port, no child
//! process, no second lifecycle.

use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use serde_json::{json, Value};

use omdb_core::connection::AppState;
use omdb_core::models::connection::{ConnectionConfig, ConnectionResponse};
use omdb_core::persistence::secret_codec::SecretKeyPolicy;
use omdb_core::query::{execute_sql_statement_with_options_typed, QueryExecutionOptions};
use omdb_core::query_cancel::RunningTaskMetadata;
use omdb_core::storage::{McpGlobalPolicyState, McpHttpServerSettings, Storage};

/// Kept as the route prefix understood by the old request helpers. Nothing
/// listens on it; [`get`] and [`post`] route straight into `omdb-core`.
pub(crate) const API: &str = "local://omdb";
/// Version advertised to the agent/driver manager; it follows the omdb core
/// release this desktop links, not the GPUI app version.
const OMDB_CORE_VERSION: &str = "0.6.78";

pub(crate) struct LocalBackend {
    runtime: tokio::runtime::Runtime,
    state: Arc<AppState>,
}

static LOCAL: OnceLock<Result<LocalBackend, String>> = OnceLock::new();

pub(crate) fn init() -> Result<(), String> {
    local().map(|_| ())
}

/// Release pools, tunnels, plugins and agent daemons before the process exits.
pub(crate) fn shutdown() {
    let Ok(backend) = local() else {
        return;
    };
    let state = backend.state.clone();
    backend.block_on(async move {
        state.shutdown(std::time::Duration::from_secs(3)).await;
    });
}

fn local() -> Result<&'static LocalBackend, String> {
    match LOCAL.get_or_init(LocalBackend::start) {
        Ok(backend) => Ok(backend),
        Err(error) => Err(error.clone()),
    }
}

impl LocalBackend {
    fn start() -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("omdb-core")
            // Query futures are large; a GCD worker's default stack is not.
            .thread_stack_size(8 * 1024 * 1024)
            .build()
            .map_err(|error| format!("failed to build omdb-core runtime: {error}"))?;
        let state = runtime.block_on(initialize_state())?;
        Ok(Self { runtime, state })
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.runtime.block_on(future)
    }

    /// Run a request on a runtime worker, never on the caller's stack.
    ///
    /// GPUI's background executor is a GCD queue with a small stack, while the
    /// query future is deep enough to overflow it. Tokio workers are configured
    /// with the stack size below; the caller only waits for the reply.
    fn execute(&self, future: impl Future<Output = Result<Value, String>> + Send + 'static) -> Result<Value, String> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.runtime.spawn(async move {
            let _ = tx.send(future.await);
        });
        rx.recv()
            .unwrap_or_else(|_| Err("omdb-core request task stopped before replying".to_string()))
    }

    /// The MCP server shares the core state, connection pools and secrets.
    pub(crate) fn app_state(&self) -> Arc<AppState> {
        self.state.clone()
    }

    pub(crate) fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.runtime.handle().clone()
    }
}

/// Access to the same app state the request routes use.
pub(crate) fn state() -> Result<Arc<AppState>, String> {
    Ok(local()?.app_state())
}

pub(crate) fn runtime_handle() -> Result<tokio::runtime::Handle, String> {
    Ok(local()?.runtime_handle())
}

/// Parse a preview of a table-import source from the desktop's own backend.
/// The file stays where the user picked it; the core reads it directly.
pub(crate) fn preview_table_import(
    request: omdb_core::table_import::TableImportPreviewRequest,
) -> Result<omdb_core::table_import::TableImportPreview, String> {
    let state = state()?;
    let backend = local()?;
    backend.block_on(omdb_core::table_import::preview_table_import_file_with_state(
        &state, request,
    ))
}

/// Execute a table import and return the final summary. The caller runs this
/// on a background worker; the core reports progress through its own runtime.
pub(crate) fn import_table_file(
    request: omdb_core::table_import::TableImportRequest,
) -> Result<omdb_core::table_import::TableImportSummary, String> {
    let state = state()?;
    let backend = local()?;
    backend.block_on(async move {
        if let Some(name) =
            omdb_core::query::connection_readonly_name(&state, &request.connection_id).await
        {
            return Err(format!("只读连接，无法导入：{name}"));
        }
        let db_type = omdb_core::transfer::get_db_type(&state, &request.connection_id).await?;
        let pool_key = state
            .get_or_create_pool(&request.connection_id, Some(&request.database))
            .await?;
        omdb_core::table_import::import_table_file_core(
            &state,
            &request,
            &db_type,
            &pool_key,
            |_id| Box::pin(async { false }),
            |_progress| {},
        )
        .await
    })
}

pub(crate) fn salesforce_authorize_browser(
    params: omdb_core::salesforce_oauth::SfOauthParams,
    opener: omdb_core::salesforce_oauth::SfBrowserOpener,
) -> Result<omdb_core::salesforce_oauth::SfTokenSet, String> {
    let backend = local()?;
    backend.block_on(omdb_core::salesforce_oauth::authorize_with_browser(
        &params, &opener,
    ))
}

pub(crate) fn salesforce_device_start(
    params: omdb_core::salesforce_oauth::SfOauthParams,
) -> Result<omdb_core::salesforce_oauth::SfDeviceAuthorization, String> {
    let backend = local()?;
    backend.block_on(omdb_core::salesforce_oauth::device_authorization_request(
        &params,
    ))
}

pub(crate) fn salesforce_device_poll(
    params: omdb_core::salesforce_oauth::SfOauthParams,
    device_code: String,
    interval_secs: u64,
) -> Result<omdb_core::salesforce_oauth::SfDevicePoll, String> {
    let backend = local()?;
    backend.block_on(omdb_core::salesforce_oauth::device_poll(
        &params,
        &device_code,
        interval_secs,
    ))
}

pub(crate) fn salesforce_password_grant(
    params: omdb_core::salesforce_oauth::SfOauthParams,
    username: String,
    password: String,
) -> Result<omdb_core::salesforce_oauth::SfTokenSet, String> {
    let backend = local()?;
    backend.block_on(omdb_core::salesforce_oauth::password_grant_token(
        &params, &username, &password,
    ))
}

#[derive(Clone)]
pub(crate) struct DriverStoreSnapshot {
    pub agents: Vec<omdb_core::agent_manager::AgentDriverInfo>,
    pub jdbc: Vec<omdb_core::jdbc::JdbcDriverInfo>,
    pub plugin: Option<omdb_core::jdbc::JdbcPluginStatus>,
    pub error: Option<String>,
}

pub(crate) fn driver_store_snapshot() -> Result<DriverStoreSnapshot, String> {
    let state = state()?;
    let backend = local()?;
    Ok(backend.block_on(async move {
        let registry = omdb_core::agent_service::fetch_registry().await.ok();
        let agents = omdb_core::agent_service::build_agent_list(&state.agent_manager, registry.as_ref());
        let root = state.plugins.root_dir().to_path_buf();
        let (jdbc, error) = match omdb_core::jdbc::list_jdbc_drivers(&root) {
            Ok(drivers) => (drivers, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        let plugin = omdb_core::jdbc::get_jdbc_plugin_status(&root).await.ok();
        DriverStoreSnapshot {
            agents,
            jdbc,
            plugin,
            error,
        }
    }))
}

pub(crate) fn install_agent_driver(db_type: String) -> Result<(), String> {
    let state = state()?;
    let backend = local()?;
    backend.block_on(omdb_core::agent_service::install_agent_driver(
        &state.agent_manager,
        &db_type,
        |_| {},
    ))
}

pub(crate) fn uninstall_agent_driver(db_type: String) -> Result<(), String> {
    let state = state()?;
    let backend = local()?;
    backend.block_on(omdb_core::agent_service::uninstall_agent_driver(
        &state.agent_manager,
        &db_type,
    ))
}

pub(crate) fn install_jdbc_plugin() -> Result<omdb_core::jdbc::JdbcPluginStatus, String> {
    let state = state()?;
    let backend = local()?;
    let root = state.plugins.root_dir().to_path_buf();
    backend.block_on(omdb_core::jdbc::install_jdbc_plugin(&root))
}

pub(crate) fn install_jdbc_maven(coordinate: String) -> Result<Vec<omdb_core::jdbc::JdbcDriverInfo>, String> {
    let state = state()?;
    let backend = local()?;
    let root = state.plugins.root_dir().to_path_buf();
    backend.block_on(omdb_core::jdbc::install_jdbc_driver_from_maven(
        &root,
        omdb_core::jdbc::JdbcMavenInstallRequest {
            coordinate,
            repositories: Vec::new(),
        },
        omdb_core::plugins::PluginRuntimeEnv::default(),
    ))
}

pub(crate) fn import_jdbc_drivers(paths: Vec<String>) -> Result<Vec<omdb_core::jdbc::JdbcDriverInfo>, String> {
    let state = state()?;
    let root = state.plugins.root_dir().to_path_buf();
    omdb_core::jdbc::import_jdbc_drivers(&root, &paths)
}

pub(crate) fn delete_jdbc_driver(
    path: String,
    bundle_id: Option<String>,
) -> Result<Vec<omdb_core::jdbc::JdbcDriverInfo>, String> {
    let state = state()?;
    let root = state.plugins.root_dir().to_path_buf();
    if let Some(bundle_id) = bundle_id.filter(|id| !id.trim().is_empty()) {
        if let Ok(drivers) = omdb_core::jdbc::delete_jdbc_maven_bundle(&root, &bundle_id) {
            return Ok(drivers);
        }
        return omdb_core::jdbc::delete_jdbc_local_bundle(&root, &bundle_id);
    }
    omdb_core::jdbc::delete_jdbc_driver(&root, &path)
}

async fn initialize_state() -> Result<Arc<AppState>, String> {
    // omdb-core's TLS drivers expect one process-level provider; logging in and
    // connecting would otherwise panic on the first TLS handshake.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let data_dir = data_dir();
    std::fs::create_dir_all(&data_dir)
        .map_err(|error| format!("failed to create Omdb data directory: {error}"))?;

    let db_path = data_dir.join("omdb.db");
    let storage = Storage::open_with_secret_key_policy(&db_path, SecretKeyPolicy::ManagedDataDir)
        .await?;

    omdb_core::sql_dialect::dialect_loader::register_core_dialects();
    let _ = omdb_core::sql_dialect::dialect_loader::DialectPluginLoader::scan_and_load(
        omdb_core::sql_dialect::dialect_loader::DialectRegistry::global(),
        &[data_dir.join("plugins").join("dialects")],
    );

    let agent_dir = std::env::var_os("OMDB_AGENT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join("agents"));
    let state = AppState::new_with_plugin_and_agent_dir_and_app_version(
        storage,
        data_dir.join("plugins"),
        agent_dir,
        OMDB_CORE_VERSION,
    );
    state.set_honor_fixed_ssh_local_ports(true);

    let configs = state.storage.load_connections().await?;
    {
        let mut current = state.configs.write().await;
        current.clear();
        for config in configs {
            current.insert(config.id.clone(), config);
        }
    }

    let state = Arc::new(state);
    let sweeper = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let _ = sweeper.sweep_idle_connections().await;
        }
    });
    Ok(state)
}

/// Runs the headless MCP stdio server for `--mcp-stdio`. The GPUI window is
/// never created: the process speaks MCP on stdin/stdout against the same
/// data directory, so a client can launch the app binary as a local server.
pub(crate) fn run_mcp_stdio() -> Result<(), String> {
    // Reuse the full app state (data dir, managed secrets, plugin host) and
    // seed the same safe policy the in-app HTTP service uses. `init` blocks on
    // its own runtime, so it must run before the stdio runtime is created.
    init()?;
    let state = state()?;
    let data_dir = data_dir();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("omdb-mcp-stdio")
        .thread_stack_size(8 * 1024 * 1024)
        .build()
        .map_err(|error| format!("failed to build MCP stdio runtime: {error}"))?;
    runtime.block_on(async move {
        crate::mcp::ensure_policy_for_state(&state).await?;
        let backend = omdb_mcp::LocalBackend::from_app_state(state, data_dir);
        omdb_mcp::serve_stdio(Arc::new(backend)).await
    })
}

pub(crate) fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OMDB_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Library/Application Support/Omdb/omdb-web")
}

// ------------------------------------------------------------------ requests

pub(crate) fn get(url: &str) -> Result<Value, String> {
    let backend = local()?;
    let state = backend.state.clone();
    let url = url.to_string();
    backend.execute(async move {
        let (path, query) = split_url(&url);
        let params = parse_query(query);
        route_get(state, path, &params).await
    })
}

pub(crate) fn post(url: &str, payload: &Value) -> Result<Value, String> {
    let backend = local()?;
    let state = backend.state.clone();
    let url = url.to_string();
    let payload = payload.clone();
    backend.execute(async move {
        let (path, _) = split_url(&url);
        route_post(state, path, &payload).await
    })
}

fn split_url(url: &str) -> (&str, &str) {
    let url = url.strip_prefix(API).unwrap_or(url);
    match url.split_once('?') {
        Some((path, query)) => (path, query),
        None => (url, ""),
    }
}

fn parse_query(query: &str) -> std::collections::HashMap<String, String> {
    let mut params = std::collections::HashMap::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let decode = |text: &str| {
            percent_encoding::percent_decode_str(text)
                .decode_utf8_lossy()
                .to_string()
        };
        params.insert(decode(key), decode(value));
    }
    params
}

fn param<'a>(
    params: &'a std::collections::HashMap<String, String>,
    key: &str,
) -> Result<&'a str, String> {
    params
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| format!("missing query parameter: {key}"))
}

async fn route_get(
    state: Arc<AppState>,
    path: &str,
    params: &std::collections::HashMap<String, String>,
) -> Result<Value, String> {
    match path {
        "/api/connection/list" => list_connections(&state).await,
        "/api/schema/databases" => {
            let connection_id = param(params, "connection_id")?;
            let is_redis = {
                let configs = state.configs.read().await;
                configs.get(connection_id).is_some_and(|config| {
                    config.db_type == omdb_core::models::connection::DatabaseType::Redis
                })
            };
            if is_redis {
                let result = omdb_core::query::redis_ops::redis_list_databases_core(&state, connection_id)
                    .await
                    .map_err(|error| error.to_string())?;
                let rows: Vec<Value> = result
                    .into_iter()
                    .map(|info| {
                        json!({
                            "name": format!("db{}", info.db),
                            "db": info.db,
                            "keys": info.keys,
                        })
                    })
                    .collect();
                Ok(Value::Array(rows))
            } else {
                let result = omdb_core::schema::list_databases_core(&state, connection_id)
                    .await
                    .map_err(|error| error.to_string())?;
                json_value(result)
            }
        }
        "/api/schema/schemas" => {
            let connection_id = param(params, "connection_id")?;
            let database = param(params, "database")?;
            let result = omdb_core::schema::list_schemas_core_with_visible_filter(
                &state,
                connection_id,
                database,
                false,
            )
            .await
            .map_err(|error| error.to_string())?;
            json_value(result)
        }
        "/api/schema/tables" => {
            let connection_id = param(params, "connection_id")?;
            let database = param(params, "database")?;
            let schema = param(params, "schema")?;
            let result = omdb_core::schema::list_tables_core(
                &state,
                connection_id,
                database,
                schema,
                None,
                None,
                None,
                None,
                None,
            )
            .await
            .map_err(|error| error.to_string())?;
            json_value(result)
        }
        "/api/schema/columns" => {
            let connection_id = param(params, "connection_id")?;
            let database = param(params, "database")?;
            let schema = param(params, "schema")?;
            let table = param(params, "table")?;
            let result = omdb_core::schema::get_columns_core(
                &state,
                connection_id,
                database,
                schema,
                table,
            )
            .await
            .map_err(|error| error.to_string())?;
            json_value(result)
        }
        "/api/schema/ddl" => {
            let connection_id = param(params, "connection_id")?;
            let database = param(params, "database")?;
            let schema = param(params, "schema")?;
            let table = param(params, "table")?;
            let result = omdb_core::schema::get_table_ddl_core(
                &state,
                connection_id,
                database,
                schema,
                table,
                None,
            )
            .await
            .map_err(|error| error.to_string())?;
            json_value(result)
        }
        "/api/schema/indexes" => {
            let connection_id = param(params, "connection_id")?;
            let database = param(params, "database")?;
            let schema = param(params, "schema")?;
            let table = param(params, "table")?;
            let result =
                omdb_core::schema::list_indexes_core(&state, connection_id, database, schema, table)
                    .await
                    .map_err(|error| error.to_string())?;
            json_value(result)
        }
        "/api/schema/foreign-keys" => {
            let connection_id = param(params, "connection_id")?;
            let database = param(params, "database")?;
            let schema = param(params, "schema")?;
            let table = param(params, "table")?;
            let result = omdb_core::schema::list_foreign_keys_core(
                &state,
                connection_id,
                database,
                schema,
                table,
            )
            .await
            .map_err(|error| error.to_string())?;
            json_value(result)
        }
        "/api/schema/triggers" => {
            let connection_id = param(params, "connection_id")?;
            let database = param(params, "database")?;
            let schema = param(params, "schema")?;
            let table = param(params, "table")?;
            let result = omdb_core::schema::list_triggers_core(
                &state,
                connection_id,
                database,
                schema,
                table,
            )
            .await
            .map_err(|error| error.to_string())?;
            json_value(result)
        }
        "/api/layout/sidebar" => {
            let layout = state.storage.load_sidebar_layout().await?;
            Ok(layout.unwrap_or(Value::Null))
        }
        "/api/mcp/status" => json_value(crate::mcp::status().await?),
        "/api/mcp/catalog" => json_value(crate::mcp::catalog()?),
        "/api/mcp/history" => mcp_history(&state).await,
        "/api/mcp/plugin-views" => {
            json_value(omdb_core::plugin_mcp::list_plugin_views(&state).await?)
        }
        other => Err(format!("unknown local backend GET route: {other}")),
    }
}

async fn route_post(state: Arc<AppState>, path: &str, payload: &Value) -> Result<Value, String> {
    match path {
        "/api/connection/save" => save_connections(&state, payload).await,
        "/api/connection/test" => test_connection(&state, payload).await,
        "/api/schema/databases/draft" => draft_databases(&state, payload).await,
        "/api/connection/mcp/duplicate" => duplicate_connection(&state, payload).await,
        "/api/schema/database-storage" => {
            let connection_id = string_field(payload, "connectionId")?;
            let databases = payload
                .get("databases")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let result =
                omdb_core::schema::list_database_storage_core(&state, connection_id, &databases)
                    .await
                    .map_err(|error| error.to_string())?;
            json_value(result)
        }
        "/api/layout/sidebar" => {
            let layout = payload
                .get("layout")
                .cloned()
                .unwrap_or_else(|| json!({}));
            state.storage.save_sidebar_layout(&layout).await?;
            Ok(Value::Null)
        }
        "/api/query/execute" => execute_query(&state, payload).await,
        "/api/query/cancel" => {
            let execution_id = string_field(payload, "executionId")?;
            let cancelled = state.running_queries.cancel(execution_id);
            Ok(json!({ "cancelled": cancelled }))
        }
        "/api/mcp/settings" => {
            let settings: McpHttpServerSettings = serde_json::from_value(payload.clone())
                .map_err(|error| format!("invalid MCP HTTP settings: {error}"))?;
            json_value(crate::mcp::save_settings(settings).await?)
        }
        "/api/mcp/policy" => {
            let policy: McpGlobalPolicyState = serde_json::from_value(payload.clone())
                .map_err(|error| format!("invalid MCP policy: {error}"))?;
            json_value(crate::mcp::save_policy(policy).await?)
        }
        "/api/mcp/token/rotate" => json_value(crate::mcp::rotate_token().await?),
        "/api/mcp/history/retention" => {
            let limit = payload
                .get("limit")
                .and_then(Value::as_u64)
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| "invalid MCP history retention limit".to_string())?;
            omdb_core::history::validate_history_retention_limit(limit)?;
            state.storage.save_mcp_history_retention_limit(limit).await?;
            Ok(json!({ "limit": limit }))
        }
        "/api/mcp/history/cleanup" => {
            let removed = state.storage.cleanup_mcp_history_retention().await?;
            Ok(json!({ "removed": removed }))
        }
        "/api/mcp/plugin-grant" => {
            let plugin_id = string_field(payload, "pluginId")?;
            let grant: omdb_core::storage::PluginMcpGrant = payload
                .get("grant")
                .cloned()
                .ok_or_else(|| "missing plugin grant".to_string())
                .and_then(|value| {
                    serde_json::from_value(value)
                        .map_err(|error| format!("invalid plugin grant: {error}"))
                })?;
            let approve_current = payload
                .get("approveCurrent")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            json_value(
                omdb_core::plugin_mcp::save_plugin_grant(
                    &state,
                    plugin_id,
                    grant,
                    approve_current,
                )
                .await?,
            )
        }
        other => Err(format!("unknown local backend POST route: {other}")),
    }
}

/// MCP call history for the settings page: the retention setting plus the
/// most recent `source = "mcp"` entries.
async fn mcp_history(state: &Arc<AppState>) -> Result<Value, String> {
    let limit = state.storage.load_mcp_history_retention_limit().await?;
    let result = state
        .storage
        .search_history_entries(omdb_core::history::HistorySearchRequest {
            source: Some("mcp".to_string()),
            limit: 40,
            ..Default::default()
        })
        .await?;
    let entries = result
        .entries
        .into_iter()
        .map(|entry| {
            json!({
                "id": entry.id,
                "tool": entry.mcp_tool_name.or(Some(entry.operation)).unwrap_or_default(),
                "connectionName": entry.connection_name,
                "database": entry.database,
                "success": entry.success,
                "executedAt": entry.executed_at,
                "executionTimeMs": u64::try_from(entry.execution_time_ms).unwrap_or(u64::MAX),
                "error": entry.error,
                "target": entry.target,
                "affectedRows": entry.affected_rows,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({ "limit": limit, "total": result.total, "entries": entries }))
}

async fn list_connections(state: &Arc<AppState>) -> Result<Value, String> {
    let configs = state.storage.load_connections().await?;
    {
        let mut current = state.configs.write().await;
        current.clear();
        for config in &configs {
            current.insert(config.id.clone(), config.clone());
        }
    }
    let responses = configs
        .into_iter()
        .map(ConnectionResponse::from_config)
        .collect::<Vec<_>>();
    json_value(responses)
}

async fn save_connections(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
    let configs: Vec<ConnectionConfig> = payload
        .get("configs")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|error| format!("invalid connection config: {error}"))?
        .unwrap_or_default();
    let removed: Vec<String> = payload
        .get("removedIds")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    if !removed.is_empty() {
        state.storage.delete_connections(&removed).await?;
    }
    let mut stored_configs = Vec::with_capacity(configs.len());
    for mut config in configs {
        if !config.save_password {
            let password = std::mem::take(&mut config.password);
            if !password.is_empty() {
                // The password stays in this process for the current run; only
                // the rest of the config is written to disk.
                let _ = state.session_credentials.set("", &config.id, &password);
            }
        }
        stored_configs.push(config);
    }
    if !stored_configs.is_empty() {
        state.storage.save_connections(&stored_configs).await?;
    }

    let mut affected = removed.clone();
    {
        let mut current = state.configs.write().await;
        for id in &removed {
            current.remove(id);
        }
        for config in &stored_configs {
            affected.push(config.id.clone());
            current.insert(config.id.clone(), config.clone());
        }
    }
    affected.sort();
    affected.dedup();
    for connection_id in affected {
        let _ = state.remove_connection_pools_detached_checked(&connection_id).await;
    }
    Ok(Value::Null)
}

async fn test_connection(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
    let config: ConnectionConfig = payload
        .get("config")
        .cloned()
        .ok_or_else(|| "missing connection config".to_string())
        .and_then(|value| {
            serde_json::from_value(value).map_err(|error| format!("invalid connection config: {error}"))
        })?;
    let temp_id = format!("__omdb_probe_{}", uuid::Uuid::new_v4());
    let mut probe = config.canonicalized();
    probe.id = temp_id.clone();
    state
        .configs
        .write()
        .await
        .insert(temp_id.clone(), probe.clone());

    let result = state
        .get_or_create_pool(&temp_id, probe.database.as_deref())
        .await;
    let _ = state.remove_connection_pools(&temp_id).await;
    state.configs.write().await.remove(&temp_id);
    state.session_credentials.clear_connection(&temp_id);

    match result {
        Ok(_) => Ok(json!(crate::tr("连接成功"))),
        Err(error) => Err(error),
    }
}

async fn draft_databases(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
    let config: ConnectionConfig = payload
        .get("config")
        .cloned()
        .ok_or_else(|| "missing connection config".to_string())
        .and_then(|value| {
            serde_json::from_value(value).map_err(|error| format!("invalid connection config: {error}"))
        })?;
    let temp_id = format!("__omdb_databases_{}", uuid::Uuid::new_v4());
    let mut probe = config.canonicalized();
    probe.id = temp_id.clone();
    state.configs.write().await.insert(temp_id.clone(), probe);

    let result = omdb_core::schema::list_databases_core(state, &temp_id).await;
    let _ = state.remove_connection_pools(&temp_id).await;
    state.configs.write().await.remove(&temp_id);
    state.session_credentials.clear_connection(&temp_id);

    json_value(result.map_err(|error| error.to_string())?)
}

async fn duplicate_connection(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
    let source_id = string_field(payload, "sourceId")?;
    let copy_id = string_field(payload, "copyId")?;
    let copy_name = string_field(payload, "copyName")?;
    let saved = state
        .storage
        .duplicate_connection_for_mcp(source_id, copy_id, copy_name)
        .await?;
    state
        .configs
        .write()
        .await
        .insert(saved.id.clone(), saved.clone());
    json_value(ConnectionResponse::from_config(saved))
}

async fn execute_query(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
    let connection_id = string_field(payload, "connectionId")?;
    let database = string_field(payload, "database")?;
    let sql = string_field(payload, "sql")?;
    let schema = payload
        .get("schema")
        .and_then(Value::as_str)
        .unwrap_or("");
    let max_rows = payload
        .get("maxRows")
        .and_then(Value::as_u64)
        .map(|value| value as usize);
    let execution_id = payload
        .get("executionId")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let write_timeout_secs = if sql_looks_like_write(sql) {
        state
            .configs
            .read()
            .await
            .get(connection_id)
            .and_then(|config| config.external_config.as_ref())
            .and_then(|external| external.get("writeTimeoutSecs"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    } else {
        0
    };
    let registered = state.running_queries.register_task(
        execution_id.clone(),
        RunningTaskMetadata::query(connection_id, database, None),
    );
    let cancel_token = registered.token();
    let result = execute_sql_statement_with_options_typed(
        state,
        connection_id,
        database,
        sql,
        Some(schema),
        Some(cancel_token),
        QueryExecutionOptions {
            max_rows,
            execution_id: Some(execution_id),
            // Reads keep the existing unlimited/browser behavior. Writes use
            // the connection's explicit write timeout when one is configured.
            timeout_secs: Some(write_timeout_secs),
            ..Default::default()
        },
    )
    .await;
    registered.finish_with_late_cancel(&result, false);
    let result = result.map_err(|error| error.to_string())?;
    json_value(result)
}

fn sql_looks_like_write(sql: &str) -> bool {
    let first = sql
        .trim_start_matches(|c: char| c.is_whitespace() || c == '(')
        .split(|c: char| !c.is_ascii_alphabetic())
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        first.as_str(),
        "insert"
            | "update"
            | "delete"
            | "merge"
            | "replace"
            | "upsert"
            | "create"
            | "alter"
            | "drop"
            | "truncate"
            | "rename"
            | "grant"
            | "revoke"
            | "comment"
            | "call"
    )
}

fn string_field<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing field: {key}"))
}

fn json_value<T: serde::Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_routes_start_and_stop_the_service() {
        let directory = std::env::temp_dir().join(format!("omdb-mcp-routes-{}", uuid::Uuid::new_v4()));
        let previous = std::env::var_os("OMDB_DATA_DIR");
        std::env::set_var("OMDB_DATA_DIR", &directory);
        init().expect("start local backend");
        crate::mcp::init().expect("start MCP host");

        let mut settings = McpHttpServerSettings {
            enabled: true,
            port: free_port(),
            ..Default::default()
        };
        let value = serde_json::to_value(&settings).expect("settings JSON");
        post(&format!("{API}/api/mcp/settings"), &value).expect("enable MCP");
        let value = get(&format!("{API}/api/mcp/status")).expect("status");
        let payload: crate::mcp::McpStatusPayload =
            serde_json::from_value(value).expect("status JSON");
        assert!(payload.status.running);
        assert_eq!(payload.settings.port, settings.port);
        assert!(payload.status.endpoint.is_some());
        assert!(payload.status.access_token.is_some());

        let mut policy = payload.policy.clone();
        policy.read_only = false;
        policy.allow_dangerous_sql = false;
        let value = serde_json::to_value(&policy).expect("policy JSON");
        let value = post(&format!("{API}/api/mcp/policy"), &value).expect("save policy");
        let policy: McpGlobalPolicyState = serde_json::from_value(value).expect("policy response");
        assert!(!policy.read_only);
        assert!(!policy.allow_dangerous_sql);
        assert_eq!(policy.plugin_tools_mode, omdb_core::mcp_access::McpPluginToolsMode::Flat);
        assert!(policy.allowed_tool_names.is_some());

        settings.enabled = false;
        let value = serde_json::to_value(&settings).expect("settings JSON");
        post(&format!("{API}/api/mcp/settings"), &value).expect("disable MCP");
        let value = get(&format!("{API}/api/mcp/status")).expect("status");
        let payload: crate::mcp::McpStatusPayload =
            serde_json::from_value(value).expect("status JSON");
        assert!(!payload.status.running);

        crate::mcp::shutdown();
        shutdown();
        match previous {
            Some(value) => std::env::set_var("OMDB_DATA_DIR", value),
            None => std::env::remove_var("OMDB_DATA_DIR"),
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    fn free_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("free port");
        listener.local_addr().expect("local addr").port()
    }
}
