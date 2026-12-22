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

use omdb_core::connection::{AppState, PoolKind};
use omdb_core::models::connection::{ConnectionConfig, ConnectionResponse, DatabaseType};
use omdb_core::persistence::secret_codec::SecretKeyPolicy;
use omdb_core::history::{
    HistoryConnectionFilter, HistoryCursor, HistoryEntry, HistorySearchRequest,
};
use omdb_core::query::{
    execute_multi_core_with_options_for_client, execute_sql_statement_with_options_typed,
    execute_statements_in_transaction_typed, QueryExecutionOptions,
};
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
    let source = crate::configured_download_source();
    Ok(backend.block_on(async move {
        let registry = omdb_core::agent_service::fetch_registry_from(source).await.ok();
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
    let source = crate::configured_download_source();
    backend.block_on(omdb_core::agent_service::install_agent_driver_from(
        &state.agent_manager,
        &db_type,
        source,
        |_| {},
    ))
}

pub(crate) fn check_for_updates(
    locale: &str,
    source: omdb_core::DownloadSource,
    channel: omdb_core::update::UpdateChannel,
) -> Result<omdb_core::update::UpdateInfo, String> {
    let backend = local()?;
    let locale = locale.to_string();
    backend.block_on(async move {
        let release =
            omdb_core::update::fetch_latest_release_for_channel(&locale, source, channel).await?;
        Ok(omdb_core::update::build_update_info(
            release,
            env!("CARGO_PKG_VERSION"),
        ))
    })
}

pub(crate) fn fetch_changelog_summary(
    locale: &str,
) -> Result<omdb_core::changelog::ChangelogData, String> {
    let backend = local()?;
    let locale = locale.to_string();
    backend.block_on(async move { omdb_core::changelog::fetch_changelog(&locale).await })
}

pub(crate) fn export_connections_backup_json() -> Result<String, String> {
    let state = state()?;
    let backend = local()?;
    let configs = backend.block_on(state.storage.load_connections())?;
    let mut values: Vec<serde_json::Value> = Vec::with_capacity(configs.len());
    for mut config in configs {
        config.password.clear();
        let mut val = serde_json::to_value(&config).map_err(|error| error.to_string())?;
        if let Some(layers) = val
            .get_mut("transport_layers")
            .and_then(serde_json::Value::as_array_mut)
        {
            for layer in layers {
                if let Some(obj) = layer.as_object_mut() {
                    for secret_key in ["password", "passphrase", "ssh_password", "token", "secret"]
                    {
                        if obj.contains_key(secret_key) {
                            obj.insert(secret_key.to_string(), json!(""));
                        }
                    }
                }
            }
        }
        values.push(val);
    }
    serde_json::to_string_pretty(&values).map_err(|error| error.to_string())
}

pub(crate) fn import_connections_backup_json(text: &str) -> Result<usize, String> {
    let configs: Vec<omdb_core::models::connection::ConnectionConfig> =
        serde_json::from_str(text).map_err(|error| format!("Invalid backup JSON: {error}"))?;
    if configs.is_empty() {
        return Ok(0);
    }
    let state = state()?;
    let backend = local()?;
    let count = configs.len();
    backend.block_on(async move {
        state.storage.save_connections(&configs).await?;
        let all = state.storage.load_connections().await?;
        let mut current = state.configs.write().await;
        current.clear();
        for config in all {
            current.insert(config.id.clone(), config);
        }
        Ok::<(), String>(())
    })?;
    Ok(count)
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
    crate::paths::data_dir()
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
                if state.pool_handle(connection_id).await.is_none() {
                    state.get_or_create_pool(connection_id, None).await?;
                }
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
        "/api/schema/object-definition" => fetch_object_definition(&state, params).await,
        "/api/layout/sidebar" => {
            let layout = state.storage.load_sidebar_layout().await?;
            Ok(layout.unwrap_or(Value::Null))
        }
        "/api/mcp/status" => json_value(crate::mcp::status().await?),
        "/api/mcp/catalog" => json_value(crate::mcp::catalog()?),
        "/api/mcp/history" => mcp_history(&state).await,
        "/api/query/history" => query_history_search(&state, params).await,
        "/api/query/history/connections" => {
            let options = state.storage.load_history_connection_options().await?;
            let options = options
                .into_iter()
                .map(|option| {
                    json!({
                        "connectionId": option.connection_id,
                        "connectionName": option.connection_name,
                        "databases": option.databases,
                    })
                })
                .collect::<Vec<_>>();
            Ok(Value::Array(options))
        }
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
        "/api/query/execute-multi" => execute_query_multi(&state, payload).await,
        "/api/query/execute-transaction" => execute_transaction(&state, payload).await,
        "/api/query/history" => record_query_history(&state, payload).await,
        "/api/table/data" => fetch_table_data(&state, payload).await,
        "/api/table/count" => fetch_table_count(&state, payload).await,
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

    let result = match state.get_or_create_pool(&temp_id, None).await {
        Ok(_) => omdb_core::schema::list_databases_core(state, &temp_id).await,
        Err(error) => Err(error),
    };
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

    let write_timeout_secs = write_timeout_secs_for_sql(state, connection_id, sql).await;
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

/// Execute a multi-statement batch through the shared core splitter/executor
/// and return the per-statement [`ExecuteMultiResult`] array, preserving each
/// statement's columns, rows, affected rows, truncation, messages, timing,
/// `execution_error`, structured `error` and `statement_index`.
///
/// Uses the same write-timeout policy and cancellation registration as
/// `/api/query/execute`.
async fn execute_query_multi(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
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

    let write_timeout_secs = write_timeout_secs_for_sql(state, connection_id, sql).await;
    let registered = state.running_queries.register_task(
        execution_id.clone(),
        RunningTaskMetadata::query(connection_id, database, None),
    );
    let cancel_token = registered.token();
    let result = execute_multi_core_with_options_for_client(
        state,
        connection_id,
        database,
        sql,
        non_empty_str(Some(schema)),
        Some(cancel_token),
        QueryExecutionOptions {
            max_rows,
            execution_id: Some(execution_id),
            timeout_secs: Some(write_timeout_secs),
            ..Default::default()
        },
    )
    .await;
    let finish_result: Result<(), omdb_core::query::QueryExecutionError> = result
        .as_ref()
        .map(|_| ())
        .map_err(|error| omdb_core::query::QueryExecutionError::Legacy(error.clone()));
    registered.finish_with_late_cancel(&finish_result, false);
    let results = result.map_err(|error| error)?;
    json_value(results)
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

const WRITE_KEYWORDS: &[&str] = &[
    "INSERT", "UPDATE", "DELETE", "MERGE", "REPLACE", "UPSERT", "CREATE", "ALTER", "DROP",
    "TRUNCATE", "RENAME", "GRANT", "REVOKE", "COMMENT", "CALL", "COPY",
];

/// Whether SQL needs the connection's `writeTimeoutSecs`.
///
/// The old check only looked at the first lexical token, so `SELECT 1; UPDATE
/// ...` was treated as a read and ran without the configured write timeout.
/// The shared classifier looks at every statement (it returns the highest risk
/// across a multi-statement batch), and for dialects with a strict single-
/// statement proof we additionally require that proof before calling the SQL a
/// read. Everything unproven or unparseable fails closed to "write".
fn sql_requires_write_timeout(
    sql: &str,
    database_type: Option<omdb_core::models::connection::DatabaseType>,
) -> bool {
    if let Some(db_type) = database_type {
        match omdb_core::sql_risk::classify_sql_risk_for_database(sql, db_type) {
            Ok(omdb_core::sql_risk::SqlRisk::ReadOnly) => {
                if crate::sql_proof_supported(db_type) {
                    !matches!(
                        omdb_core::sql_risk::prove_read_only_for_database(sql, db_type),
                        omdb_core::sql_risk::ReadProof::ProvenReadOnly
                    )
                } else {
                    false
                }
            }
            // Write / DDL / explicit transaction / parse failure all fail
            // closed to a write budget.
            _ => true,
        }
    } else if sql_looks_like_write(sql) {
        true
    } else {
        // Unknown engine: scan every statement's keywords (literals and
        // comments are stripped) so a read followed by a write still matches.
        crate::sanitized_sql_word_tokens(sql)
            .iter()
            .any(|token| WRITE_KEYWORDS.contains(&token.as_str()))
    }
}

async fn write_timeout_secs_for_sql(
    state: &Arc<AppState>,
    connection_id: &str,
    sql: &str,
) -> u64 {
    let (database_type, configured) = {
        let configs = state.configs.read().await;
        let Some(config) = configs.get(connection_id) else {
            return 0;
        };
        let configured = config
            .external_config
            .as_ref()
            .and_then(|external| external.get("writeTimeoutSecs"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        (Some(config.db_type), configured)
    };
    if configured == 0 {
        return 0;
    }
    if sql_requires_write_timeout(sql, database_type) {
        configured
    } else {
        0
    }
}

/// Execute an atomic batch of statements inside one transaction.
///
/// The transaction helper in `omdb-core` rejects backends that cannot provide
/// a rollbackable transaction; the caller keeps pending edits and reports that
/// error instead of falling back to sequential auto-commit execution.
async fn execute_transaction(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
    let connection_id = string_field(payload, "connectionId")?;
    let database = string_field(payload, "database")?;
    let schema = payload
        .get("schema")
        .and_then(Value::as_str)
        .unwrap_or("");
    let statements: Vec<String> = payload
        .get("statements")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if statements.is_empty() {
        return Ok(json!({ "affected_rows": 0, "statements": 0 }));
    }
    let batch_sql = statements.join(";\n");
    let write_timeout_secs = write_timeout_secs_for_sql(state, connection_id, &batch_sql).await;
    let result = execute_statements_in_transaction_typed(
        state,
        connection_id,
        database,
        &statements,
        non_empty_str(Some(schema)),
        None,
        Some(write_timeout_secs),
    )
    .await
    .map_err(|error| error.into_legacy_string())?;
    json_value(result)
}

fn build_query_history_entry(payload: &Value) -> Result<HistoryEntry, String> {
    let sql = string_field(payload, "sql")?.to_string();
    let connection_id = payload
        .get("connectionId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let connection_name = payload
        .get("connectionName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let database = payload
        .get("database")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    // Preserve the caller's timestamp when it has one so tests and callers can
    // pin ordering; otherwise stamp now as RFC 3339, the storage contract.
    let executed_at = payload
        .get("executedAt")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
    let execution_time_ms = payload
        .get("executionTimeMs")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u128;
    let success = payload
        .get("success")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let error = payload
        .get("error")
        .and_then(Value::as_str)
        .map(str::to_string);
    let affected_rows = payload.get("affectedRows").and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_u64().and_then(|number| i64::try_from(number).ok()))
    });
    Ok(HistoryEntry {
        id: uuid::Uuid::new_v4().to_string(),
        connection_id,
        connection_name,
        database,
        sql,
        executed_at,
        execution_time_ms,
        success,
        error,
        activity_kind: "query".to_string(),
        operation: String::new(),
        target: String::new(),
        affected_rows,
        rollback_sql: None,
        details_json: None,
        source: "sql".to_string(),
        mcp_tool_name: None,
        mcp_request_json: None,
        mcp_response_json: None,
        mcp_session_id: None,
    })
}

/// Record one user editor run in SQL history (`source = "sql"`).
async fn record_query_history(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
    let entry = build_query_history_entry(payload)?;
    state.storage.save_history_entry(&entry).await?;
    Ok(json!({ "id": entry.id }))
}

/// Build the history search request for desktop SQL history. `source` is
/// always `sql`, keeping it isolated from MCP history, and the cursor's exact
/// `executed_at` string is preserved.
fn build_sql_history_request(
    params: &std::collections::HashMap<String, String>,
) -> HistorySearchRequest {
    let search_text = params.get("search").cloned().unwrap_or_default();
    let success = match params.get("status").map(String::as_str) {
        Some("success") => Some(true),
        Some("failed") => Some(false),
        _ => None,
    };
    let connection_id = params.get("connection_id").cloned().unwrap_or_default();
    let connection_name = params.get("connection_name").cloned().unwrap_or_default();
    let connections = if connection_id.is_empty() && connection_name.is_empty() {
        Vec::new()
    } else {
        vec![HistoryConnectionFilter {
            connection_id,
            connection_name,
        }]
    };
    let cursor = match (
        params.get("cursor_executed_at"),
        params.get("cursor_id"),
    ) {
        (Some(executed_at), Some(id)) if !executed_at.is_empty() && !id.is_empty() => {
            Some(HistoryCursor {
                executed_at: executed_at.clone(),
                id: id.clone(),
            })
        }
        _ => None,
    };
    let limit = params
        .get("limit")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(50);
    HistorySearchRequest {
        search_text,
        connections,
        success,
        cursor,
        limit,
        // Desktop SQL history must never collide with MCP entries.
        source: Some("sql".to_string()),
        ..Default::default()
    }
}

/// Search desktop SQL history only (`source = "sql"`), keeping it isolated
/// from MCP call history and preserving the exact `executed_at` string and
/// pagination cursor.
async fn query_history_search(
    state: &Arc<AppState>,
    params: &std::collections::HashMap<String, String>,
) -> Result<Value, String> {
    let result = state
        .storage
        .search_history_entries(build_sql_history_request(params))
        .await?;
    let entries = result
        .entries
        .into_iter()
        .map(|entry| {
            json!({
                "id": entry.id,
                "connectionId": entry.connection_id,
                "connectionName": entry.connection_name,
                "database": entry.database,
                "sql": entry.sql,
                // Exact storage string, not re-formatted.
                "executedAt": entry.executed_at,
                "executionTimeMs": u64::try_from(entry.execution_time_ms).unwrap_or(u64::MAX),
                "success": entry.success,
                "error": entry.error,
                "affectedRows": entry.affected_rows,
            })
        })
        .collect::<Vec<_>>();
    let next_cursor = result.next_cursor.map(|cursor| {
        json!({
            "executedAt": cursor.executed_at,
            "id": cursor.id,
        })
    });
    Ok(json!({
        "entries": entries,
        "nextCursor": next_cursor,
        "total": result.total,
    }))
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

fn non_empty_str(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

fn format_document_cell(value: Option<&Value>) -> Value {
    match value {
        None | Some(Value::Null) => Value::Null,
        Some(Value::Bool(flag)) => Value::Bool(*flag),
        Some(Value::Number(num)) => Value::Number(num.clone()),
        Some(Value::String(text)) => Value::String(text.clone()),
        Some(other) => Value::String(serde_json::to_string(other).unwrap_or_else(|_| other.to_string())),
    }
}

pub(crate) fn flatten_documents_to_table(
    documents: &[Value],
    fallback_columns: &[String],
    limit: usize,
) -> Value {
    let has_more = documents.len() > limit;
    let slice = &documents[..documents.len().min(limit)];
    let priority = ["_id", "id", "_index", "_score", "key", "name"];
    let mut keys: Vec<String> = Vec::new();
    let mut extra_keys: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut has_non_object = false;

    for doc in slice {
        if let Some(map) = doc.as_object() {
            for key in map.keys() {
                if !priority.contains(&key.as_str()) {
                    extra_keys.insert(key.clone());
                }
            }
        } else {
            has_non_object = true;
        }
    }

    for p in priority {
        if slice
            .iter()
            .any(|doc| doc.as_object().is_some_and(|map| map.contains_key(p)))
        {
            keys.push(p.to_string());
        }
    }
    keys.extend(extra_keys);

    if keys.is_empty() {
        if has_non_object {
            keys.push("value".to_string());
        } else if !fallback_columns.is_empty() {
            keys.extend(fallback_columns.iter().cloned());
        } else {
            keys.push("document".to_string());
        }
    }

    let rows: Vec<Vec<Value>> = slice
        .iter()
        .map(|doc| match doc.as_object() {
            Some(map) => keys
                .iter()
                .map(|key| format_document_cell(map.get(key)))
                .collect(),
            None => vec![format_document_cell(Some(doc))],
        })
        .collect();
    let column_types = vec!["TEXT".to_string(); keys.len()];
    json!({
        "columns": keys,
        "column_types": column_types,
        "rows": rows,
        "has_more": has_more,
    })
}

pub(crate) fn flatten_hbase_scan_to_table(
    scan: omdb_core::db::hbase_driver::HBaseScanResult,
    limit: usize,
) -> Value {
    let has_more = scan.truncated || scan.rows.len() > limit;
    let slice = &scan.rows[..scan.rows.len().min(limit)];
    let mut qualifiers: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for row in slice {
        for cell in &row.cells {
            qualifiers.insert(cell.column.clone());
        }
    }
    let mut columns = vec!["row_key".to_string()];
    columns.extend(qualifiers.iter().cloned());

    let rows: Vec<Vec<Value>> = slice
        .iter()
        .map(|row| {
            let mut values = Vec::with_capacity(columns.len());
            values.push(Value::String(row.row_key.clone()));
            for qualifier in &qualifiers {
                let cell_value = row
                    .cells
                    .iter()
                    .find(|cell| &cell.column == qualifier)
                    .map(|cell| Value::String(cell.value.clone()))
                    .unwrap_or(Value::Null);
                values.push(cell_value);
            }
            values
        })
        .collect();
    let column_types = vec!["TEXT".to_string(); columns.len()];
    json!({
        "columns": columns,
        "column_types": column_types,
        "rows": rows,
        "has_more": has_more,
    })
}

async fn fetch_table_data(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
    let connection_id = string_field(payload, "connectionId")?;
    let database = payload
        .get("database")
        .and_then(Value::as_str)
        .unwrap_or("");
    let schema = payload
        .get("schema")
        .and_then(Value::as_str)
        .unwrap_or("");
    let table = string_field(payload, "table")?;
    let where_clause = non_empty_str(payload.get("whereClause").and_then(Value::as_str));
    let order_clause = non_empty_str(payload.get("orderClause").and_then(Value::as_str));
    let offset = payload.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let limit = payload
        .get("limit")
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or(100)
        .clamp(1, 10_000);

    let db_type = {
        let configs = state.configs.read().await;
        configs
            .get(connection_id)
            .map(|config| config.db_type)
            .ok_or_else(|| "Connection not found".to_string())?
    };

    match db_type {
        DatabaseType::MongoDb
        | DatabaseType::DynamoDb
        | DatabaseType::Elasticsearch
        | DatabaseType::Easysearch
        | DatabaseType::Solr
        | DatabaseType::CouchDb
        | DatabaseType::Meilisearch
        | DatabaseType::Qdrant
        | DatabaseType::Milvus
        | DatabaseType::Weaviate
        | DatabaseType::ChromaDb => {
            let result = omdb_core::query::document_ops::find_documents_core_with_total(
                state,
                connection_id,
                database,
                table,
                offset,
                (limit + 1) as i64,
                where_clause,
                None,
                order_clause,
                None,
                None,
                false,
                false,
            )
            .await?;
            let fallback_columns = if result.documents.is_empty() {
                omdb_core::schema::get_columns_core(state, connection_id, database, schema, table)
                    .await
                    .map(|cols| cols.into_iter().map(|col| col.name).collect::<Vec<_>>())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let mut table = flatten_documents_to_table(
                &result.documents,
                &fallback_columns,
                limit,
            );
            if matches!(
                db_type,
                DatabaseType::Elasticsearch
                    | DatabaseType::Easysearch
                    | DatabaseType::Solr
                    | DatabaseType::CouchDb
                    | DatabaseType::Meilisearch
            ) && result.total_is_exact
            {
                if let Some(obj) = table.as_object_mut() {
                    obj.insert("total_count".to_string(), json!(result.total));
                }
            }
            Ok(table)
        }
        DatabaseType::Hbase => {
            let scan = omdb_core::query::hbase_ops::scan_rows_core(
                state,
                connection_id,
                database,
                table,
                where_clause,
                limit + 1,
            )
            .await?;
            Ok(flatten_hbase_scan_to_table(scan, limit))
        }
        DatabaseType::MessageQueue => {
            let namespace = omdb_core::schema::parse_mq_namespace_ref(database, schema);
            let topic = omdb_core::mq::TopicRef {
                tenant: namespace.tenant,
                namespace: namespace.namespace,
                topic: table.to_string(),
                ..Default::default()
            };
            let sub = omdb_core::mq::service::mq_list_subscriptions_core(
                state,
                connection_id,
                topic.clone(),
            )
            .await
            .ok()
            .and_then(|subs| subs.into_iter().next())
            .map(|item| item.name)
            .unwrap_or_default();
            let result = omdb_core::mq::service::mq_peek_messages_core(
                state,
                connection_id,
                topic,
                sub,
                (limit + 1).min(100) as u32,
                None,
            )
            .await?;
            let has_more = result.incomplete || result.messages.len() > limit;
            let rows: Vec<Vec<Value>> = result
                .messages
                .into_iter()
                .take(limit)
                .map(|msg| {
                    let payload_val = msg
                        .payload_text
                        .unwrap_or(msg.payload_base64);
                    let props = if msg.properties.is_empty() {
                        Value::Null
                    } else {
                        Value::String(
                            serde_json::to_string(&msg.properties).unwrap_or_default(),
                        )
                    };
                    vec![
                        json!(msg.position),
                        msg.message_id.map(Value::String).unwrap_or(Value::Null),
                        msg.key.map(Value::String).unwrap_or(Value::Null),
                        msg.publish_time.map(Value::String).unwrap_or(Value::Null),
                        Value::String(payload_val),
                        props,
                    ]
                })
                .collect();
            Ok(json!({
                "columns": ["position", "message_id", "key", "publish_time", "payload", "properties"],
                "column_types": ["UINT32", "STRING", "STRING", "TIMESTAMP", "TEXT", "MAP"],
                "rows": rows,
                "has_more": has_more,
            }))
        }
        DatabaseType::Nacos => {
            let ns = if database == "public" { "" } else { database };
            let page_no = u32::try_from(offset / (limit.max(1) as u64) + 1).unwrap_or(1);
            let page_size = u32::try_from(limit.clamp(1, 200)).unwrap_or(100);
            if table == "services" {
                let list = omdb_core::nacos::service::nacos_list_services_core(
                    state,
                    connection_id,
                    omdb_core::nacos::NacosServiceQuery {
                        namespace: (!ns.is_empty()).then(|| ns.to_string()),
                        group_name: None,
                        service_name: where_clause.map(str::to_string),
                        page_no: Some(page_no),
                        page_size: Some(page_size),
                    },
                )
                .await?;
                let has_more = (offset + list.items.len() as u64) < list.total_count;
                let rows: Vec<Vec<Value>> = list
                    .items
                    .into_iter()
                    .map(|item| {
                        vec![
                            Value::String(item.service_name),
                            item.group_name.map(Value::String).unwrap_or(Value::Null),
                            item.cluster_count.map(|v| json!(v)).unwrap_or(Value::Null),
                            item.ip_count.map(|v| json!(v)).unwrap_or(Value::Null),
                            item.healthy_instance_count
                                .map(|v| json!(v))
                                .unwrap_or(Value::Null),
                        ]
                    })
                    .collect();
                Ok(json!({
                    "columns": ["service_name", "group_name", "cluster_count", "ip_count", "healthy_instance_count"],
                    "column_types": ["STRING", "STRING", "UINT64", "UINT64", "UINT64"],
                    "rows": rows,
                    "has_more": has_more,
                    "total_count": list.total_count,
                }))
            } else {
                let list = omdb_core::nacos::service::nacos_list_configs_core(
                    state,
                    connection_id,
                    omdb_core::nacos::NacosConfigQuery {
                        namespace: (!ns.is_empty()).then(|| ns.to_string()),
                        group: None,
                        group_contains: false,
                        data_id: where_clause.map(str::to_string),
                        app_name: None,
                        search: None,
                        page_no: Some(page_no),
                        page_size: Some(page_size),
                    },
                )
                .await?;
                let has_more = (offset + list.items.len() as u64) < list.total_count;
                let rows: Vec<Vec<Value>> = list
                    .items
                    .into_iter()
                    .map(|item| {
                        vec![
                            Value::String(item.data_id),
                            Value::String(item.group),
                            item.config_type.map(Value::String).unwrap_or(Value::Null),
                            item.app_name.map(Value::String).unwrap_or(Value::Null),
                            item.md5.map(Value::String).unwrap_or(Value::Null),
                            item.content.map(Value::String).unwrap_or(Value::Null),
                        ]
                    })
                    .collect();
                Ok(json!({
                    "columns": ["data_id", "group", "type", "app_name", "md5", "content"],
                    "column_types": ["STRING", "STRING", "STRING", "STRING", "STRING", "TEXT"],
                    "rows": rows,
                    "has_more": has_more,
                    "total_count": list.total_count,
                }))
            }
        }
        DatabaseType::Consul => {
            if database == "services" {
                let list = omdb_core::consul::consul_catalog_service_nodes_core(
                    state,
                    connection_id,
                    table,
                    Default::default(),
                )
                .await?;
                let start = (offset as usize).min(list.items.len());
                let remaining = &list.items[start..];
                let has_more = remaining.len() > limit;
                let rows: Vec<Vec<Value>> = remaining
                    .iter()
                    .take(limit)
                    .map(|node| {
                        let addr = if node.service_address.is_empty() {
                            node.address.clone()
                        } else {
                            node.service_address.clone()
                        };
                        vec![
                            Value::String(node.node.clone()),
                            Value::String(addr),
                            Value::String(node.datacenter.clone()),
                            Value::String(node.service_name.clone()),
                            json!(node.service_port),
                            Value::String(node.service_tags.join(", ")),
                        ]
                    })
                    .collect();
                Ok(json!({
                    "columns": ["node", "address", "datacenter", "service", "port", "tags"],
                    "column_types": ["STRING", "STRING", "STRING", "STRING", "UINT16", "STRING"],
                    "rows": rows,
                    "has_more": has_more,
                    "total_count": list.items.len(),
                }))
            } else {
                let prefix = if table == "/" { "" } else { table };
                let list = omdb_core::consul::consul_list_recursive_core(
                    state,
                    connection_id,
                    prefix,
                    limit + 1,
                    1024 * 1024,
                )
                .await?;
                let has_more = !list.complete || list.entries.len() > limit;
                let rows: Vec<Vec<Value>> = list
                    .entries
                    .into_iter()
                    .take(limit)
                    .map(|entry| {
                        vec![
                            Value::String(entry.key),
                            Value::String(entry.value.data),
                            Value::String(entry.flags.0),
                            Value::String(entry.create_index.0),
                            Value::String(entry.modify_index.0),
                            entry.session.map(Value::String).unwrap_or(Value::Null),
                        ]
                    })
                    .collect();
                Ok(json!({
                    "columns": ["key", "value", "flags", "create_index", "modify_index", "session"],
                    "column_types": ["STRING", "TEXT", "UINT64", "UINT64", "UINT64", "STRING"],
                    "rows": rows,
                    "has_more": has_more,
                }))
            }
        }
        DatabaseType::Mqtt => {
            let pool_key = state.get_or_create_pool(connection_id, None).await?;
            let pool_handle = state.pool_handle(&pool_key).await;
            let client = match pool_handle.as_ref() {
                Some(PoolKind::Mqtt(client)) => client.clone(),
                _ => return Err("Not an MQTT connection".to_string()),
            };
            let topic_filter = (table != "#").then_some(table);
            let messages = omdb_core::mqtt::service::get_messages(&client, topic_filter, limit + 1).await?;
            let has_more = messages.len() > limit;
            let rows: Vec<Vec<Value>> = messages
                .into_iter()
                .take(limit)
                .map(|msg| {
                    let payload_val = msg.payload_text.unwrap_or(msg.payload_base64);
                    let dir = match msg.direction {
                        omdb_core::mqtt::types::MqttMessageDirection::Sent => "sent",
                        omdb_core::mqtt::types::MqttMessageDirection::Received => "received",
                    };
                    vec![
                        json!(msg.received_at_ms),
                        Value::String(dir.to_string()),
                        Value::String(msg.topic),
                        json!(msg.qos),
                        json!(msg.retain),
                        Value::String(payload_val),
                    ]
                })
                .collect();
            Ok(json!({
                "columns": ["received_at_ms", "direction", "topic", "qos", "retain", "payload"],
                "column_types": ["UINT64", "STRING", "STRING", "UINT8", "BOOLEAN", "TEXT"],
                "rows": rows,
                "has_more": has_more,
            }))
        }
        DatabaseType::Etcd | DatabaseType::ZooKeeper => {
            let prefix = if table == "/" && db_type == DatabaseType::Etcd {
                ""
            } else {
                table
            };
            let list = omdb_core::agent_kv::kv_list_prefix_core(
                state,
                connection_id,
                prefix,
                limit + 1,
                None,
            )
            .await?;
            let has_more = list.continuation.is_some() || list.keys.len() > limit;
            let mut rows = Vec::new();
            for item in list.keys.into_iter().take(limit) {
                let fetched = if item.value.is_some() {
                    None
                } else {
                    omdb_core::agent_kv::kv_get_core(state, connection_id, &item.key)
                        .await
                        .ok()
                };
                let value_obj = item
                    .value
                    .or_else(|| fetched.as_ref().and_then(|res| res.value.clone()));
                let meta = fetched
                    .and_then(|res| res.metadata)
                    .unwrap_or(item.metadata);
                let (val_text, enc_text) = match value_obj {
                    Some(v) => (
                        Value::String(v.data),
                        Value::String(match v.encoding {
                            omdb_core::agent_kv::KvValueEncoding::Utf8 => "utf8".to_string(),
                            omdb_core::agent_kv::KvValueEncoding::Base64 => "base64".to_string(),
                        }),
                    ),
                    None => (Value::Null, Value::Null),
                };
                rows.push(vec![
                    Value::String(item.key),
                    val_text,
                    enc_text,
                    meta.version
                        .map(|v| Value::String(v.0))
                        .unwrap_or(Value::Null),
                    meta.mod_revision
                        .map(|v| Value::String(v.0))
                        .unwrap_or(Value::Null),
                ]);
            }
            Ok(json!({
                "columns": ["key", "value", "encoding", "version", "mod_revision"],
                "column_types": ["STRING", "TEXT", "STRING", "INT64", "INT64"],
                "rows": rows,
                "has_more": has_more,
            }))
        }
        _ => Err("Structured table data endpoint is not used for SQL engines".to_string()),
    }
}

async fn fetch_table_count(state: &Arc<AppState>, payload: &Value) -> Result<Value, String> {
    let connection_id = string_field(payload, "connectionId")?;
    let database = payload
        .get("database")
        .and_then(Value::as_str)
        .unwrap_or("");
    let _schema = payload
        .get("schema")
        .and_then(Value::as_str)
        .unwrap_or("");
    let table = string_field(payload, "table")?;
    let where_clause = non_empty_str(payload.get("whereClause").and_then(Value::as_str));

    let db_type = {
        let configs = state.configs.read().await;
        configs
            .get(connection_id)
            .map(|config| config.db_type)
            .ok_or_else(|| "Connection not found".to_string())?
    };

    match db_type {
        DatabaseType::MongoDb
        | DatabaseType::Elasticsearch
        | DatabaseType::Easysearch
        | DatabaseType::Solr
        | DatabaseType::CouchDb
        | DatabaseType::Meilisearch => {
            let result = omdb_core::query::document_ops::find_documents_core_with_total(
                state,
                connection_id,
                database,
                table,
                0,
                1,
                where_clause,
                None,
                None,
                None,
                None,
                false,
                true,
            )
            .await?;
            Ok(json!({ "total_count": result.total }))
        }
        DatabaseType::Nacos => {
            let ns = if database == "public" { "" } else { database };
            let total_count = if table == "services" {
                let list = omdb_core::nacos::service::nacos_list_services_core(
                    state,
                    connection_id,
                    omdb_core::nacos::NacosServiceQuery {
                        namespace: (!ns.is_empty()).then(|| ns.to_string()),
                        group_name: None,
                        service_name: where_clause.map(str::to_string),
                        page_no: Some(1),
                        page_size: Some(1),
                    },
                )
                .await?;
                list.total_count
            } else {
                let list = omdb_core::nacos::service::nacos_list_configs_core(
                    state,
                    connection_id,
                    omdb_core::nacos::NacosConfigQuery {
                        namespace: (!ns.is_empty()).then(|| ns.to_string()),
                        group: None,
                        group_contains: false,
                        data_id: where_clause.map(str::to_string),
                        app_name: None,
                        search: None,
                        page_no: Some(1),
                        page_size: Some(1),
                    },
                )
                .await?;
                list.total_count
            };
            Ok(json!({ "total_count": total_count }))
        }
        DatabaseType::Consul if database == "services" => {
            let list = omdb_core::consul::consul_catalog_service_nodes_core(
                state,
                connection_id,
                table,
                Default::default(),
            )
            .await?;
            Ok(json!({ "total_count": list.items.len() }))
        }
        _ => Err("Row count is not supported for this connection type".to_string()),
    }
}

async fn fetch_object_definition(
    state: &Arc<AppState>,
    params: &std::collections::HashMap<String, String>,
) -> Result<Value, String> {
    let connection_id = param(params, "connection_id")?;
    let database = param(params, "database")?;
    let schema = param(params, "schema")?;
    let table = param(params, "table")?;

    let db_type = {
        let configs = state.configs.read().await;
        configs
            .get(connection_id)
            .map(|config| config.db_type)
            .ok_or_else(|| "Connection not found".to_string())?
    };

    let text = match db_type {
        DatabaseType::Elasticsearch | DatabaseType::Easysearch => {
            use omdb_core::document_ops::{
                elasticsearch_get_index_metadata_core, ElasticsearchIndexMetadataKind,
            };
            let mapping = elasticsearch_get_index_metadata_core(
                state,
                connection_id,
                table,
                ElasticsearchIndexMetadataKind::Mapping,
            )
            .await
            .ok();
            let settings = elasticsearch_get_index_metadata_core(
                state,
                connection_id,
                table,
                ElasticsearchIndexMetadataKind::Settings,
            )
            .await
            .ok();
            let stats = elasticsearch_get_index_metadata_core(
                state,
                connection_id,
                table,
                ElasticsearchIndexMetadataKind::Stats,
            )
            .await
            .ok();
            serde_json::to_string_pretty(&json!({
                "index": table,
                "mapping": mapping,
                "settings": settings,
                "stats": stats,
            }))
            .unwrap_or_default()
        }
        DatabaseType::Meilisearch => {
            let overview = omdb_core::document_ops::meilisearch_get_index_overview_core(
                state,
                connection_id,
                table,
            )
            .await
            .ok();
            let settings = omdb_core::document_ops::meilisearch_get_index_settings_core(
                state,
                connection_id,
                table,
            )
            .await
            .ok();
            serde_json::to_string_pretty(&json!({
                "index": table,
                "overview": overview,
                "settings": settings,
            }))
            .unwrap_or_default()
        }
        DatabaseType::DynamoDb => {
            let desc =
                omdb_core::document_ops::describe_dynamodb_table_core(state, connection_id, table)
                    .await?;
            serde_json::to_string_pretty(&desc).unwrap_or_default()
        }
        DatabaseType::Hbase => {
            let schema_info =
                omdb_core::hbase_ops::get_table_schema_core(state, connection_id, database, table)
                    .await?;
            serde_json::to_string_pretty(&schema_info).unwrap_or_default()
        }
        DatabaseType::MongoDb => {
            let indexes =
                omdb_core::schema::list_indexes_core(state, connection_id, database, schema, table)
                    .await
                    .unwrap_or_default();
            let columns =
                omdb_core::schema::get_columns_core(state, connection_id, database, schema, table)
                    .await
                    .unwrap_or_default();
            let stats = if let Some(PoolKind::MongoDb(client)) = state.pool_handle(connection_id).await {
                omdb_core::db::mongo_driver::list_object_statistics(&client, database)
                    .await
                    .ok()
                    .and_then(|items| items.into_iter().find(|item| item.name == table))
            } else {
                None
            };
            serde_json::to_string_pretty(&json!({
                "database": database,
                "collection": table,
                "stats": stats,
                "indexes": indexes,
                "inferredFieldCount": columns.len(),
            }))
            .unwrap_or_default()
        }
        DatabaseType::Qdrant | DatabaseType::Milvus | DatabaseType::Weaviate | DatabaseType::ChromaDb => {
            let pool_key = state.get_or_create_pool(connection_id, Some(database)).await?;
            let pool_handle = state.pool_handle(&pool_key).await;
            let detail = match pool_handle.as_ref() {
                Some(PoolKind::VectorDb(client)) => {
                    omdb_core::db::vector_driver::get_collection_detail(client, database, table).await?
                }
                _ => return Err("Not a VectorDB connection".to_string()),
            };
            serde_json::to_string_pretty(&detail).unwrap_or_default()
        }
        DatabaseType::Salesforce => {
            let pool_key = state.get_or_create_pool(connection_id, None).await?;
            let pool_handle = state.pool_handle(&pool_key).await;
            let desc = match pool_handle.as_ref() {
                Some(PoolKind::Salesforce(client)) => client.describe_sobject(table).await?,
                _ => return Err("Not a Salesforce connection".to_string()),
            };
            serde_json::to_string_pretty(&desc).unwrap_or_default()
        }
        DatabaseType::MessageQueue => {
            let namespace = omdb_core::schema::parse_mq_namespace_ref(database, schema);
            let topic = omdb_core::mq::TopicRef {
                tenant: namespace.tenant,
                namespace: namespace.namespace,
                topic: table.to_string(),
                ..Default::default()
            };
            let stats =
                omdb_core::mq::service::mq_get_topic_stats_core(state, connection_id, topic).await?;
            serde_json::to_string_pretty(&stats).unwrap_or_default()
        }
        DatabaseType::Nacos => {
            let namespaces =
                omdb_core::nacos::service::nacos_list_namespaces_core(state, connection_id)
                    .await
                    .unwrap_or_default();
            let ns_key = if database == "public" { "" } else { database };
            let ns_info = namespaces
                .into_iter()
                .find(|item| item.namespace == ns_key || item.namespace == database);
            serde_json::to_string_pretty(&json!({
                "namespace": database,
                "collection": table,
                "namespaceInfo": ns_info,
            }))
            .unwrap_or_default()
        }
        DatabaseType::Consul => {
            if database == "services" {
                let nodes = omdb_core::consul::consul_catalog_service_nodes_core(
                    state,
                    connection_id,
                    table,
                    Default::default(),
                )
                .await?;
                serde_json::to_string_pretty(&nodes).unwrap_or_default()
            } else {
                let prefix = if table == "/" { "" } else { table };
                let kv = if !prefix.is_empty() && !prefix.ends_with('/') {
                    omdb_core::consul::consul_get_core(state, connection_id, prefix)
                        .await
                        .ok()
                        .and_then(|res| serde_json::to_value(res).ok())
                } else {
                    None
                };
                if let Some(value) = kv {
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                } else {
                    let list = omdb_core::consul::consul_list_prefix_core(
                        state,
                        connection_id,
                        prefix,
                        200,
                        None,
                    )
                    .await?;
                    serde_json::to_string_pretty(&list).unwrap_or_default()
                }
            }
        }
        DatabaseType::Mqtt => {
            let pool_key = state.get_or_create_pool(connection_id, None).await?;
            let pool_handle = state.pool_handle(&pool_key).await;
            let client = match pool_handle.as_ref() {
                Some(PoolKind::Mqtt(client)) => client.clone(),
                _ => return Err("Not an MQTT connection".to_string()),
            };
            let broker = omdb_core::mqtt::service::get_broker_info(&client).await?;
            let topics = omdb_core::mqtt::service::list_topics(&client).await?;
            serde_json::to_string_pretty(&json!({
                "topic": table,
                "broker": broker,
                "subscriptions": topics.len(),
            }))
            .unwrap_or_default()
        }
        DatabaseType::Etcd | DatabaseType::ZooKeeper => {
            let key = if table == "/" && db_type == DatabaseType::Etcd {
                ""
            } else {
                table
            };
            if let Ok(item) = omdb_core::agent_kv::kv_get_core(state, connection_id, key).await {
                if item.found {
                    serde_json::to_string_pretty(&item).unwrap_or_default()
                } else {
                    let list = omdb_core::agent_kv::kv_list_prefix_core(
                        state,
                        connection_id,
                        key,
                        100,
                        None,
                    )
                    .await?;
                    serde_json::to_string_pretty(&list).unwrap_or_default()
                }
            } else {
                let list = omdb_core::agent_kv::kv_list_prefix_core(
                    state,
                    connection_id,
                    key,
                    100,
                    None,
                )
                .await?;
                serde_json::to_string_pretty(&list).unwrap_or_default()
            }
        }
        _ => omdb_core::schema::get_table_ddl_core(
            state,
            connection_id,
            database,
            schema,
            table,
            None,
        )
        .await
        .map_err(|error| error.to_string())?,
    };
    Ok(Value::String(text))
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

    #[test]
    fn flatten_documents_to_table_extracts_priority_and_sorted_columns() {
        let docs = vec![
            json!({ "_id": "1", "title": "alpha", "meta": { "tag": "a" } }),
            json!({ "_id": "2", "name": "beta", "count": 42 }),
            json!({ "_id": "3", "title": "gamma" }),
        ];
        let table = flatten_documents_to_table(&docs, &["fallback".into()], 2);
        assert_eq!(table["has_more"], json!(true));
        assert_eq!(
            table["columns"],
            json!(["_id", "name", "count", "meta", "title"])
        );
        assert_eq!(table["rows"][0][0], json!("1"));
        assert_eq!(table["rows"][0][3], json!("{\"tag\":\"a\"}"));
        assert_eq!(table["rows"][1][1], json!("beta"));
        assert_eq!(table["rows"][1][2], json!(42));

        let empty_table = flatten_documents_to_table(&[], &["col_a".into(), "col_b".into()], 10);
        assert_eq!(empty_table["has_more"], json!(false));
        assert_eq!(empty_table["columns"], json!(["col_a", "col_b"]));
        assert_eq!(empty_table["rows"], json!([]));
    }

    #[test]
    fn flatten_hbase_scan_to_table_keeps_row_key_first_and_qualifiers_sorted() {
        let scan = omdb_core::db::hbase_driver::HBaseScanResult {
            rows: vec![
                omdb_core::db::hbase_driver::HBaseRow {
                    row_key: "r1".into(),
                    row_key_encoding: "utf8".into(),
                    row_key_base64: String::new(),
                    cells: vec![omdb_core::db::hbase_driver::HBaseCell {
                        column: "cf:z".into(),
                        value: "val_z".into(),
                        value_encoding: "utf8".into(),
                        value_base64: String::new(),
                        timestamp: None,
                    }],
                },
                omdb_core::db::hbase_driver::HBaseRow {
                    row_key: "r2".into(),
                    row_key_encoding: "utf8".into(),
                    row_key_base64: String::new(),
                    cells: vec![omdb_core::db::hbase_driver::HBaseCell {
                        column: "cf:a".into(),
                        value: "val_a".into(),
                        value_encoding: "utf8".into(),
                        value_base64: String::new(),
                        timestamp: None,
                    }],
                },
            ],
            truncated: false,
        };
        let table = flatten_hbase_scan_to_table(scan, 10);
        assert_eq!(table["has_more"], json!(false));
        assert_eq!(table["columns"], json!(["row_key", "cf:a", "cf:z"]));
        assert_eq!(table["rows"][0], json!(["r1", null, "val_z"]));
        assert_eq!(table["rows"][1], json!(["r2", "val_a", null]));
    }

    #[test]
    fn write_timeout_detection_handles_multi_statement_and_dialects() {
        use omdb_core::models::connection::DatabaseType;
        assert!(!sql_requires_write_timeout("SELECT 1", Some(DatabaseType::Mysql)));
        assert!(!sql_requires_write_timeout(
            "SELECT * FROM users WHERE id = 1",
            Some(DatabaseType::Postgres)
        ));
        assert!(sql_requires_write_timeout(
            "SELECT 1; UPDATE users SET name = 'x' WHERE id = 1",
            Some(DatabaseType::Mysql)
        ));
        assert!(sql_requires_write_timeout(
            "SELECT 1;\nDELETE FROM users WHERE id = 1",
            Some(DatabaseType::Postgres)
        ));
        assert!(sql_requires_write_timeout(
            "WITH x AS (SELECT 1) DELETE FROM users",
            Some(DatabaseType::Mysql)
        ));
        assert!(sql_requires_write_timeout(
            "ALTER TABLE users DROP COLUMN email",
            Some(DatabaseType::Mysql)
        ));
        assert!(sql_requires_write_timeout(
            "CREATE TABLE t (id int)",
            Some(DatabaseType::Sqlite)
        ));
        assert!(!sql_requires_write_timeout(
            "SELECT * FROM t",
            Some(DatabaseType::Sqlite)
        ));
        // Unknown engine falls back to keyword scanning across statements.
        assert!(!sql_requires_write_timeout("SELECT 1", None));
        assert!(sql_requires_write_timeout("SELECT 1; DELETE FROM t", None));
        assert!(sql_requires_write_timeout("SELECT 'UPDATE t SET x=1'", None) == false);
    }

    #[test]
    fn query_history_entry_builder_records_sql_source_and_fields() {
        let entry = build_query_history_entry(&json!({
            "connectionId": "c1",
            "connectionName": "prod",
            "database": "shop",
            "sql": "UPDATE orders SET paid = 1 WHERE id = 7",
            "executedAt": "2026-12-20T08:15:42.123456Z",
            "executionTimeMs": 35,
            "success": false,
            "error": "connection lost",
            "affectedRows": 3
        }))
        .expect("entry");
        assert_eq!(entry.source, "sql");
        assert_eq!(entry.activity_kind, "query");
        assert_eq!(entry.connection_id, "c1");
        assert_eq!(entry.connection_name, "prod");
        assert_eq!(entry.database, "shop");
        assert_eq!(entry.sql, "UPDATE orders SET paid = 1 WHERE id = 7");
        assert_eq!(entry.executed_at, "2026-12-20T08:15:42.123456Z");
        assert_eq!(entry.execution_time_ms, 35);
        assert!(!entry.success);
        assert_eq!(entry.error.as_deref(), Some("connection lost"));
        assert_eq!(entry.affected_rows, Some(3));

        let successful = build_query_history_entry(&json!({
            "sql": "SELECT 1",
            "success": true,
            "error": null,
            "executedAt": "2026-12-20T08:16:00.000000Z"
        }))
        .expect("entry");
        assert!(successful.success);
        assert_eq!(successful.error, None);
        assert_eq!(successful.affected_rows, None);
        // Missing executedAt falls back to a non-empty RFC 3339 timestamp.
        let stamped = build_query_history_entry(&json!({ "sql": "SELECT 2" })).expect("entry");
        assert!(!stamped.executed_at.is_empty());
    }

    #[test]
    fn sql_history_search_request_is_isolated_and_preserves_cursor() {
        let mut params = std::collections::HashMap::new();
        params.insert("search".to_string(), "orders".to_string());
        params.insert("status".to_string(), "failed".to_string());
        params.insert("connection_id".to_string(), "c1".to_string());
        params.insert("connection_name".to_string(), "prod".to_string());
        params.insert("limit".to_string(), "25".to_string());
        params.insert(
            "cursor_executed_at".to_string(),
            "2026-12-20T08:15:42.123456Z".to_string(),
        );
        params.insert("cursor_id".to_string(), "row-9".to_string());
        let request = build_sql_history_request(&params);
        assert_eq!(request.source.as_deref(), Some("sql"));
        assert_eq!(request.activity_kind, None);
        assert_eq!(request.search_text, "orders");
        assert_eq!(request.success, Some(false));
        assert_eq!(request.limit, 25);
        assert_eq!(
            request.cursor,
            Some(HistoryCursor {
                executed_at: "2026-12-20T08:15:42.123456Z".to_string(),
                id: "row-9".to_string(),
            })
        );
        assert_eq!(request.connections.len(), 1);
        assert_eq!(request.connections[0].connection_id, "c1");
        assert_eq!(request.connections[0].connection_name, "prod");

        let empty = build_sql_history_request(&std::collections::HashMap::new());
        assert_eq!(empty.source.as_deref(), Some("sql"));
        assert_eq!(empty.cursor, None);
        assert!(empty.connections.is_empty());
        assert_eq!(empty.limit, 50);
    }
}
