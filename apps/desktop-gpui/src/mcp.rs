//! Optional in-process MCP service.
//!
//! This is the GPUI counterpart of the Tauri HTTP MCP host: the desktop owns
//! the listener, token and policy, while `omdb-mcp` serves Streamable HTTP over
//! the same `AppState` as the rest of the app. No sidecar, no second data dir.

use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use omdb_core::connection::AppState;
use omdb_core::mcp_access::McpPluginToolsMode;
use omdb_core::storage::{McpGlobalPolicyState, McpHttpServerSettings};
use omdb_mcp::{
    serve_streamable_http_on_listener, OmdbBackend, OmdbMcpServer, HttpAuth, HttpRuntimeConfig,
    LocalBackend,
};
use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

const TOKEN_FILE_NAME: &str = "mcp-http-token";
const START_STOP_TIMEOUT: Duration = Duration::from_secs(12);
const SUPERVISOR_INTERVAL: Duration = Duration::from_secs(15);
const UI_TOOLS: &[&str] = &["omdb_open_table", "omdb_execute_and_show"];
const CONNECTION_TOOLS: &[&str] = &[
    "omdb_add_connection",
    "omdb_duplicate_connection",
    "omdb_remove_connection",
];
const PLUGIN_META_TOOLS: &[&str] = &["omdb_plugin_list", "omdb_plugin_tools", "omdb_plugin_call"];

static SERVICE: OnceLock<Arc<McpService>> = OnceLock::new();

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct McpHttpStatus {
    pub enabled: bool,
    pub running: bool,
    pub endpoint: Option<String>,
    /// Returned only to the local settings window. Never logged.
    pub access_token: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct McpStatusPayload {
    pub settings: McpHttpServerSettings,
    pub status: McpHttpStatus,
    pub policy: McpGlobalPolicyState,
}

struct Inner {
    cancellation: Option<CancellationToken>,
    task: Option<JoinHandle<()>>,
    supervisor: Option<JoinHandle<()>>,
    supervisor_cancellation: Option<CancellationToken>,
}

pub(crate) struct McpService {
    state: Arc<AppState>,
    data_dir: PathBuf,
    runtime: tokio::runtime::Handle,
    operation_lock: tokio::sync::Mutex<()>,
    inner: tokio::sync::Mutex<Inner>,
    diagnostics: Arc<Mutex<Option<String>>>,
}

impl McpService {
    fn new(state: Arc<AppState>, data_dir: PathBuf, runtime: tokio::runtime::Handle) -> Self {
        Self {
            state,
            data_dir,
            runtime,
            operation_lock: tokio::sync::Mutex::new(()),
            inner: tokio::sync::Mutex::new(Inner {
                cancellation: None,
                task: None,
                supervisor: None,
                supervisor_cancellation: None,
            }),
            diagnostics: Arc::new(Mutex::new(None)),
        }
    }

    async fn start_if_enabled(&self) -> Result<(), String> {
        let settings = self.state.storage.load_mcp_http_server_settings().await?;
        if !settings.enabled {
            return Ok(());
        }
        self.ensure_policy().await?;
        self.start(&settings).await?;
        self.ensure_supervisor().await;
        Ok(())
    }

    async fn ensure_policy(&self) -> Result<(), String> {
        ensure_policy_for_state(&self.state).await
    }

    async fn start(&self, settings: &McpHttpServerSettings) -> Result<(), String> {
        let _operation = self.operation_lock.lock().await;
        self.start_locked(settings).await
    }

    async fn start_locked(&self, settings: &McpHttpServerSettings) -> Result<(), String> {
        let config = runtime_config(&self.data_dir, settings)?;
        let bind_addr = config.bind_addr();
        let backend: Arc<dyn OmdbBackend> =
            Arc::new(LocalBackend::from_app_state(self.state.clone(), self.data_dir.clone()));

        self.stop_locked().await;

        let listener = tokio::net::TcpListener::bind(bind_addr)
            .await
            .map_err(|error| format!("failed to bind MCP HTTP service at {bind_addr}: {error}"))?;
        self.clear_error();
        let cancellation = CancellationToken::new();
        let shutdown = cancellation.clone();
        let diagnostics = self.diagnostics.clone();
        let task = self.runtime.spawn(async move {
            let result =
                serve_streamable_http_on_listener(backend, config, shutdown.clone(), listener).await;
            if let Err(error) = result {
                record_diagnostics(
                    &diagnostics,
                    format!("MCP HTTP service stopped unexpectedly: {error}"),
                );
            } else if !shutdown.is_cancelled() {
                record_diagnostics(
                    &diagnostics,
                    "MCP HTTP service stopped unexpectedly".to_string(),
                );
            }
        });

        let mut inner = self.inner.lock().await;
        inner.cancellation = Some(cancellation);
        inner.task = Some(task);
        drop(inner);

        Ok(())
    }

    async fn stop(&self) -> Result<(), String> {
        let _operation = self.operation_lock.lock().await;
        self.stop_supervisor().await;
        self.stop_locked().await;
        Ok(())
    }

    async fn stop_locked(&self) {
        let (task, cancellation) = {
            let mut inner = self.inner.lock().await;
            (inner.task.take(), inner.cancellation.take())
        };
        if let Some(cancellation) = cancellation {
            cancellation.cancel();
        }
        if let Some(mut task) = task {
            if tokio::time::timeout(START_STOP_TIMEOUT, &mut task).await.is_err() {
                task.abort();
                let _ = task.await;
            }
        }
    }

    async fn ensure_supervisor(&self) {
        let Some(service) = service_arc() else {
            return;
        };
        let mut inner = self.inner.lock().await;
        if inner
            .supervisor
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            return;
        }
        let cancellation = CancellationToken::new();
        let shutdown = cancellation.clone();
        let task = self.runtime.spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown.cancelled() => break,
                    _ = tokio::time::sleep(SUPERVISOR_INTERVAL) => {}
                }
                let settings = match service.state.storage.load_mcp_http_server_settings().await {
                    Ok(settings) => settings,
                    Err(error) => {
                        service.record_error(format!(
                            "MCP HTTP health supervisor could not load settings: {error}"
                        ));
                        continue;
                    }
                };
                if !settings.enabled {
                    break;
                }
                if !service.is_running().await {
                    if let Err(error) = service.start(&settings).await {
                        service.record_error(format!("automatic restart failed: {error}"));
                    }
                }
            }
        });
        inner.supervisor = Some(task);
        inner.supervisor_cancellation = Some(cancellation);
    }

    async fn stop_supervisor(&self) {
        let (task, cancellation) = {
            let mut inner = self.inner.lock().await;
            (
                inner.supervisor.take(),
                inner.supervisor_cancellation.take(),
            )
        };
        if let Some(cancellation) = cancellation {
            cancellation.cancel();
        }
        if let Some(mut task) = task {
            if tokio::time::timeout(Duration::from_secs(2), &mut task)
                .await
                .is_err()
            {
                task.abort();
                let _ = task.await;
            }
        }
    }

    async fn is_running(&self) -> bool {
        let mut inner = self.inner.lock().await;
        let finished = inner.task.as_ref().is_some_and(JoinHandle::is_finished);
        if !finished {
            return inner.task.is_some();
        }
        let cancellation = inner.cancellation.take();
        let cancelled = cancellation
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled);
        inner.task = None;
        if !cancelled {
            self.record_error("MCP HTTP service stopped unexpectedly");
        }
        false
    }

    async fn status(&self, settings: &McpHttpServerSettings) -> McpHttpStatus {
        let _operation = self.operation_lock.lock().await;
        self.status_locked(settings).await
    }

    async fn status_locked(&self, settings: &McpHttpServerSettings) -> McpHttpStatus {
        let mut running = self.is_running().await;
        let mut last_error = self.last_error();
        if settings.enabled && !running {
            match self.ensure_policy().await {
                Ok(()) => match self.start_locked(settings).await {
                    Ok(()) => running = true,
                    Err(error) => last_error = Some(error),
                },
                Err(error) => last_error = Some(error),
            }
        }
        if settings.enabled && running {
            self.ensure_supervisor().await;
        }
        let access_token = if settings.enabled {
            match load_or_create_token(&self.data_dir) {
                Ok(token) => Some(token),
                Err(error) => {
                    last_error.get_or_insert(error);
                    None
                }
            }
        } else {
            None
        };
        McpHttpStatus {
            enabled: settings.enabled,
            running,
            endpoint: settings
                .enabled
                .then(|| endpoint_for_settings(settings))
                .flatten(),
            access_token,
            last_error,
        }
    }

    async fn status_from_storage(&self) -> Result<McpStatusPayload, String> {
        let _operation = self.operation_lock.lock().await;
        let settings = self.state.storage.load_mcp_http_server_settings().await?;
        let status = self.status_locked(&settings).await;
        let policy = display_policy(&self.state.storage.load_mcp_global_policy().await?)?;
        Ok(McpStatusPayload {
            settings,
            status,
            policy,
        })
    }

    async fn save_settings(
        &self,
        settings: McpHttpServerSettings,
    ) -> Result<McpHttpStatus, String> {
        let previous = self.state.storage.load_mcp_http_server_settings().await?;
        if settings.enabled {
            self.ensure_policy().await?;
            if let Err(error) = self.start(&settings).await {
                let restore = if previous.enabled {
                    self.start(&previous).await
                } else {
                    Ok(())
                };
                if previous.enabled && restore.is_ok() {
                    self.ensure_supervisor().await;
                }
                return match restore {
                    Ok(()) => Err(error),
                    Err(restore_error) => Err(format!(
                        "{error}; additionally failed to restore the previous MCP HTTP service: {restore_error}"
                    )),
                };
            }
        } else {
            self.stop().await?;
        }

        if let Err(error) = self
            .state
            .storage
            .save_mcp_http_server_settings(&settings)
            .await
        {
            let restore = if previous.enabled {
                self.start(&previous).await
            } else {
                self.stop().await
            };
            if previous.enabled && restore.is_ok() {
                self.ensure_supervisor().await;
            }
            return match restore {
                Ok(()) => Err(error),
                Err(restore_error) => Err(format!(
                    "{error}; additionally failed to restore the previous MCP HTTP service: {restore_error}"
                )),
            };
        }

        if settings.enabled {
            self.ensure_supervisor().await;
        } else {
            self.stop_supervisor().await;
        }
        Ok(self.status(&settings).await)
    }

    async fn save_policy(
        &self,
        mut policy: McpGlobalPolicyState,
    ) -> Result<McpGlobalPolicyState, String> {
        policy.configured = true;
        let normalized = normalize_policy(policy);
        self.state
            .storage
            .save_mcp_global_policy(&normalized.policy())
            .await?;
        Ok(normalized)
    }

    async fn rotate_token(&self) -> Result<McpHttpStatus, String> {
        let settings = self.state.storage.load_mcp_http_server_settings().await?;
        rotate_token_file(&self.data_dir)?;
        if settings.enabled {
            self.ensure_policy().await?;
            self.start(&settings).await?;
            self.ensure_supervisor().await;
        }
        Ok(self.status(&settings).await)
    }

    async fn shutdown(&self) {
        self.stop_supervisor().await;
        let _operation = self.operation_lock.lock().await;
        self.stop_locked().await;
    }

    fn record_error(&self, error: impl Into<String>) {
        record_diagnostics(&self.diagnostics, error.into());
    }

    fn clear_error(&self) {
        *lock_diagnostics(&self.diagnostics) = None;
    }

    fn last_error(&self) -> Option<String> {
        lock_diagnostics(&self.diagnostics).clone()
    }
}

fn service_arc() -> Option<Arc<McpService>> {
    SERVICE.get().cloned()
}

/// Starts the optional service after `backend::init` has succeeded.
pub(crate) fn init() -> Result<(), String> {
    if SERVICE.get().is_some() {
        return Ok(());
    }
    let state = crate::backend::state()?;
    let runtime = crate::backend::runtime_handle()?;
    let service = Arc::new(McpService::new(state, crate::backend::data_dir(), runtime));
    if SERVICE.set(service.clone()).is_err() {
        return Ok(());
    }
    let result = service.runtime.block_on(service.start_if_enabled());
    if let Err(error) = &result {
        service.record_error(error.clone());
    }
    result
}

pub(crate) fn shutdown() {
    let Some(service) = SERVICE.get() else {
        return;
    };
    service.runtime.block_on(service.shutdown());
}

fn service() -> Result<Arc<McpService>, String> {
    SERVICE
        .get()
        .cloned()
        .ok_or_else(|| "MCP service is not initialized".to_string())
}

/// Persists the safe default/normalized policy if the stored one differs.
/// Shared by the HTTP service and the `--mcp-stdio` mode so both start from
/// the same allowlist instead of an unconfigured all-allowed policy.
pub(crate) async fn ensure_policy_for_state(state: &Arc<AppState>) -> Result<(), String> {
    let current = state.storage.load_mcp_global_policy().await?;
    let normalized = display_policy(&current)?;
    if normalized != current {
        state
            .storage
            .save_mcp_global_policy(&normalized.policy())
            .await?;
    }
    Ok(())
}

pub(crate) async fn status() -> Result<McpStatusPayload, String> {
    service()?.status_from_storage().await
}

pub(crate) async fn save_settings(settings: McpHttpServerSettings) -> Result<McpHttpStatus, String> {
    service()?.save_settings(settings).await
}

pub(crate) async fn save_policy(
    policy: McpGlobalPolicyState,
) -> Result<McpGlobalPolicyState, String> {
    service()?.save_policy(policy).await
}

pub(crate) async fn rotate_token() -> Result<McpHttpStatus, String> {
    service()?.rotate_token().await
}

fn display_policy(current: &McpGlobalPolicyState) -> Result<McpGlobalPolicyState, String> {
    if !current.configured {
        Ok(safe_default_policy())
    } else {
        Ok(normalize_policy(current.clone()))
    }
}

fn safe_default_policy() -> McpGlobalPolicyState {
    normalize_policy(McpGlobalPolicyState {
        configured: false,
        read_only: true,
        allow_dangerous_sql: false,
        prompt_high_risk_sql: false,
        call_confirmation: None,
        allowed_connection_ids: None,
        allowed_group_ids: Vec::new(),
        allowed_tool_names: None,
        connection_policies: Vec::new(),
        group_policies: Vec::new(),
        query_timeout_secs: None,
        plugin_tools_mode: McpPluginToolsMode::Flat,
    })
}

pub(crate) fn normalize_policy(mut policy: McpGlobalPolicyState) -> McpGlobalPolicyState {
    policy.configured = true;
    policy.allowed_group_ids = policy
        .allowed_group_ids
        .into_iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .collect();
    policy.allowed_group_ids.sort();
    policy.allowed_group_ids.dedup();

    let safe = safe_tool_names();
    let include_meta = policy.plugin_tools_mode != McpPluginToolsMode::Flat;
    let mut allowed = match policy.allowed_tool_names {
        Some(existing) => existing
            .into_iter()
            .map(|name| name.trim().to_string())
            .filter(|name| {
                safe.iter().any(|safe| safe == name)
                    || (include_meta && PLUGIN_META_TOOLS.contains(&name.as_str()))
            })
            .collect::<Vec<_>>(),
        None => safe,
    };
    if include_meta {
        for meta in PLUGIN_META_TOOLS {
            if !allowed.iter().any(|name| name == meta) {
                allowed.push((*meta).to_string());
            }
        }
    }
    // Plugin tools are discovered at runtime, so the static allowlist carries
    // a wildcard for them. Per-plugin and per-tool access stays governed by
    // the plugin grants (`PluginMcpGrant`), which the MCP server enforces
    // before a plugin tool is advertised.
    const PLUGIN_TOOL_WILDCARD: &str = "omdb_*__*";
    if !allowed.iter().any(|name| name == PLUGIN_TOOL_WILDCARD) {
        allowed.push(PLUGIN_TOOL_WILDCARD.to_string());
    }
    allowed.sort();
    allowed.dedup();
    policy.allowed_tool_names = Some(allowed);

    if policy.read_only {
        policy.allow_dangerous_sql = false;
    }
    for rule in &mut policy.group_policies {
        if rule.read_only {
            rule.allow_dangerous_sql = false;
        }
    }
    for rule in &mut policy.connection_policies {
        if rule.execution_mode_configured {
            if rule.read_only {
                rule.allow_dangerous_sql = false;
                rule.allow_salesforce_dml = false;
            }
        } else {
            rule.read_only = false;
            rule.allow_dangerous_sql = false;
        }
        for database in &mut rule.database_policies {
            if database.read_only {
                database.allow_dangerous_sql = false;
            }
        }
    }
    policy
}

/// The serializable tool catalog for the settings UI. Descriptions and
/// parameter schemas come from the router, so the page can show what a tool
/// does and which connection types it covers.
pub(crate) fn catalog() -> Result<serde_json::Value, String> {
    // The embedded server never grants UI, connection-management or plugin
    // meta tools to external clients, so the permission editor only lists the
    // tools the person can actually allow.
    let safe = safe_tool_names();
    let mut catalog = OmdbMcpServer::tool_catalog();
    for toolset in &mut catalog.toolsets {
        toolset.tools.retain(|tool| safe.iter().any(|name| name == tool.name));
    }
    catalog.toolsets.retain(|toolset| !toolset.tools.is_empty());
    serde_json::to_value(catalog)
        .map_err(|error| format!("failed to serialize MCP tool catalog: {error}"))
}

fn safe_tool_names() -> Vec<String> {
    let mut names = OmdbMcpServer::tool_catalog()
        .toolsets
        .iter()
        .flat_map(|toolset| toolset.tools.iter())
        .map(|tool| tool.name.to_string())
        .filter(|name| {
            !UI_TOOLS.contains(&name.as_str())
                && !CONNECTION_TOOLS.contains(&name.as_str())
                && !PLUGIN_META_TOOLS.contains(&name.as_str())
        })
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    names
}

fn validate_settings(settings: &McpHttpServerSettings) -> Result<IpAddr, String> {
    let ip = settings
        .host
        .trim()
        .parse::<IpAddr>()
        .map_err(|_| "MCP HTTP host must be an IP address".to_string())?;
    if settings.port == 0 {
        return Err("MCP HTTP port must be between 1 and 65535".to_string());
    }
    let path = settings.path.trim();
    if path == "/"
        || !path.starts_with('/')
        || path.ends_with('/')
        || path.contains('?')
        || path.contains('#')
    {
        return Err("MCP HTTP path must be an absolute path such as /mcp".to_string());
    }
    if !ip.is_loopback() {
        if !settings.allow_remote {
            return Err(
                "non-loopback MCP HTTP binding requires remote access to be explicitly enabled"
                    .to_string(),
            );
        }
        if settings.allowed_hosts.is_empty() || settings.allowed_origins.is_empty() {
            return Err(
                "remote MCP HTTP binding requires allowed hosts and allowed origins".to_string(),
            );
        }
    }
    Ok(ip)
}

fn runtime_config(
    data_dir: &Path,
    settings: &McpHttpServerSettings,
) -> Result<HttpRuntimeConfig, String> {
    let ip = validate_settings(settings)?;
    let token = load_or_create_token(data_dir)?;
    let bind_addr = SocketAddr::new(ip, settings.port);
    let allowed_hosts = if ip.is_loopback() {
        vec![
            "localhost".to_string(),
            "127.0.0.1".to_string(),
            "[::1]".to_string(),
        ]
    } else {
        settings.allowed_hosts.clone()
    };
    let auth = HttpAuth::new_with_hosts(
        Some(token),
        allowed_hosts.clone(),
        settings.allowed_origins.clone(),
        ip.is_loopback(),
    )?;
    Ok(HttpRuntimeConfig::new(
        bind_addr,
        settings.path.clone(),
        auth,
        allowed_hosts,
    ))
}

fn endpoint_for_settings(settings: &McpHttpServerSettings) -> Option<String> {
    if !settings.enabled {
        return None;
    }
    let host = settings.host.trim();
    let authority = if host == "0.0.0.0" || host == "::" {
        format_client_authority(
            settings
                .allowed_hosts
                .first()
                .map(|host| host.trim())
                .filter(|host| !host.is_empty())?,
            settings.port,
        )
    } else if host.contains(':') {
        format!("[{host}]:{}", settings.port)
    } else {
        format!("{host}:{}", settings.port)
    };
    Some(format!("http://{authority}{}", settings.path))
}

fn format_client_authority(authority: &str, port: u16) -> String {
    if authority.starts_with('[') {
        return if authority
            .rsplit_once(':')
            .is_some_and(|(_, port)| port.parse::<u16>().is_ok())
        {
            authority.to_string()
        } else {
            format!("{authority}:{port}")
        };
    }
    if let Ok(ip) = authority.parse::<IpAddr>() {
        return if ip.is_ipv6() {
            format!("[{authority}]:{port}")
        } else {
            format!("{authority}:{port}")
        };
    }
    if authority
        .rsplit_once(':')
        .is_some_and(|(_, port)| port.parse::<u16>().is_ok())
    {
        authority.to_string()
    } else {
        format!("{authority}:{port}")
    }
}

fn token_path(data_dir: &Path) -> PathBuf {
    data_dir.join(TOKEN_FILE_NAME)
}

fn load_or_create_token(data_dir: &Path) -> Result<String, String> {
    let path = token_path(data_dir);
    if let Ok(token) = std::fs::read_to_string(&path) {
        let token = token.trim().to_string();
        if !token.is_empty() {
            protect_token_file(&path)?;
            return Ok(token);
        }
    }
    std::fs::create_dir_all(data_dir)
        .map_err(|error| format!("failed to create MCP token directory: {error}"))?;
    let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    std::fs::write(&path, &token)
        .map_err(|error| format!("failed to save MCP HTTP token: {error}"))?;
    protect_token_file(&path)?;
    Ok(token)
}

fn protect_token_file(path: &Path) -> Result<(), String> {
    #[cfg(not(unix))]
    let _ = path;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("failed to protect MCP HTTP token: {error}"))?;
    }
    Ok(())
}

fn rotate_token_file(data_dir: &Path) -> Result<(), String> {
    let path = token_path(data_dir);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("failed to rotate MCP HTTP token: {error}")),
    }
}

fn record_diagnostics(diagnostics: &Arc<Mutex<Option<String>>>, message: String) {
    *lock_diagnostics(diagnostics) = Some(message);
}

fn lock_diagnostics(
    diagnostics: &Arc<Mutex<Option<String>>>,
) -> std::sync::MutexGuard<'_, Option<String>> {
    diagnostics
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> McpHttpServerSettings {
        McpHttpServerSettings {
            enabled: true,
            host: "127.0.0.1".to_string(),
            port: 5225,
            path: "/mcp".to_string(),
            allow_remote: false,
            allowed_hosts: Vec::new(),
            allowed_origins: Vec::new(),
        }
    }

    #[test]
    fn validates_loopback_and_rejects_bad_paths() {
        assert!(validate_settings(&settings()).is_ok());
        assert!(validate_settings(&McpHttpServerSettings {
            host: "localhost".to_string(),
            ..settings()
        })
        .is_err());
        assert!(validate_settings(&McpHttpServerSettings {
            port: 0,
            ..settings()
        })
        .is_err());
        for path in ["/", "mcp", "/mcp/", "/mcp?x=1", "/mcp#x"] {
            assert!(
                validate_settings(&McpHttpServerSettings {
                    path: path.to_string(),
                    ..settings()
                })
                .is_err(),
                "path {path} should be rejected"
            );
        }
    }

    #[test]
    fn remote_requires_explicit_allowlists() {
        let remote = McpHttpServerSettings {
            host: "0.0.0.0".to_string(),
            ..settings()
        };
        assert!(validate_settings(&remote).is_err());
        assert!(validate_settings(&McpHttpServerSettings {
            allow_remote: true,
            ..remote.clone()
        })
        .is_err());
        assert!(validate_settings(&McpHttpServerSettings {
            allow_remote: true,
            allowed_hosts: vec!["mcp.example.test:5225".to_string()],
            allowed_origins: vec!["https://client.example.test".to_string()],
            ..remote
        })
        .is_ok());
    }

    #[test]
    fn endpoint_uses_a_client_reachable_authority() {
        assert_eq!(
            endpoint_for_settings(&settings()).as_deref(),
            Some("http://127.0.0.1:5225/mcp")
        );
        assert_eq!(
            endpoint_for_settings(&McpHttpServerSettings {
                host: "0.0.0.0".to_string(),
                allow_remote: true,
                allowed_hosts: vec!["mcp.example.test:5225".to_string()],
                ..settings()
            })
            .as_deref(),
            Some("http://mcp.example.test:5225/mcp")
        );
        assert_eq!(
            endpoint_for_settings(&McpHttpServerSettings {
                host: "::1".to_string(),
                ..settings()
            })
            .as_deref(),
            Some("http://[::1]:5225/mcp")
        );
    }

    #[test]
    fn safe_tools_exclude_ui_admin_and_plugin_meta_tools() {
        let names = safe_tool_names();
        assert!(names.iter().any(|name| name == "omdb_execute_query"));
        assert!(names.iter().any(|name| name == "omdb_list_connections"));
        for excluded in UI_TOOLS
            .iter()
            .chain(CONNECTION_TOOLS)
            .chain(PLUGIN_META_TOOLS)
        {
            assert!(!names.iter().any(|name| name == excluded), "{excluded}");
        }
    }

    #[test]
    fn policy_preserves_hierarchical_overrides_and_blocks_unsafe_tools() {
        let policy = McpGlobalPolicyState {
            configured: true,
            read_only: true,
            allow_dangerous_sql: true,
            prompt_high_risk_sql: true,
            call_confirmation: Some(omdb_core::mcp_access::McpConfirmPolicy::HighRisk),
            allowed_connection_ids: Some(vec!["a".to_string()]),
            allowed_group_ids: vec![" g ".to_string(), "".to_string(), "a".to_string()],
            allowed_tool_names: Some(vec![
                "omdb_execute_query".to_string(),
                "omdb_open_table".to_string(),
                "omdb_add_connection".to_string(),
            ]),
            connection_policies: vec![omdb_core::storage::McpConnectionPolicy {
                connection_id: "a".to_string(),
                read_only: false,
                allow_dangerous_sql: true,
                execution_mode_configured: true,
                execution_mode_policy_version: Some(1),
                database_scope: omdb_core::storage::McpDatabaseScope::All,
                allowed_databases: Vec::new(),
                database_policies: vec![
                    omdb_core::storage::McpDatabasePolicy {
                        database_name: "prod".to_string(),
                        read_only: true,
                        allow_dangerous_sql: true,
                    },
                    omdb_core::storage::McpDatabasePolicy {
                        database_name: "sandbox".to_string(),
                        read_only: false,
                        allow_dangerous_sql: true,
                    },
                ],
                allow_salesforce_dml: true,
            }],
            group_policies: vec![omdb_core::storage::McpGroupPolicy {
                group_id: "g".to_string(),
                read_only: false,
                allow_dangerous_sql: true,
            }],
            query_timeout_secs: Some(30),
            plugin_tools_mode: McpPluginToolsMode::Lazy,
        };
        let normalized = normalize_policy(policy);
        assert!(normalized.read_only);
        assert!(!normalized.allow_dangerous_sql);
        assert_eq!(
            normalized.allowed_group_ids,
            vec!["a".to_string(), "g".to_string()]
        );
        assert_eq!(normalized.plugin_tools_mode, McpPluginToolsMode::Lazy);
        assert_eq!(normalized.query_timeout_secs, Some(30));
        assert!(normalized.prompt_high_risk_sql);
        assert_eq!(
            normalized.call_confirmation,
            Some(omdb_core::mcp_access::McpConfirmPolicy::HighRisk)
        );
        assert_eq!(
            normalized.allowed_tool_names,
            Some(vec![
                "omdb_*__*".to_string(),
                "omdb_execute_query".to_string(),
                "omdb_plugin_call".to_string(),
                "omdb_plugin_list".to_string(),
                "omdb_plugin_tools".to_string(),
            ])
        );
        // Hierarchical overrides remain intact even when global default is Read.
        assert!(!normalized.connection_policies[0].read_only);
        assert!(normalized.connection_policies[0].allow_dangerous_sql);
        assert!(normalized.connection_policies[0].allow_salesforce_dml);
        assert!(normalized.connection_policies[0].database_policies[0].read_only);
        assert!(!normalized.connection_policies[0].database_policies[0].allow_dangerous_sql);
        assert!(!normalized.connection_policies[0].database_policies[1].read_only);
        assert!(normalized.connection_policies[0].database_policies[1].allow_dangerous_sql);
        assert!(!normalized.group_policies[0].read_only);
        assert!(normalized.group_policies[0].allow_dangerous_sql);
    }

    #[test]
    fn status_payload_round_trips_for_the_settings_page() {
        let payload = McpStatusPayload {
            settings: settings(),
            status: McpHttpStatus {
                enabled: true,
                running: true,
                endpoint: Some("http://127.0.0.1:5225/mcp".to_string()),
                access_token: Some("token".to_string()),
                last_error: None,
            },
            policy: safe_default_policy(),
        };
        let value = serde_json::to_value(&payload).expect("serialize status");
        let decoded: McpStatusPayload =
            serde_json::from_value(value).expect("deserialize status");
        assert_eq!(decoded.settings, payload.settings);
        assert_eq!(decoded.status.endpoint, payload.status.endpoint);
        assert_eq!(decoded.status.access_token.as_deref(), Some("token"));
        assert_eq!(decoded.policy, payload.policy);
    }

    #[test]
    fn default_policy_is_read_only_and_uses_safe_tools() {
        let policy = safe_default_policy();
        assert!(policy.configured);
        assert!(policy.read_only);
        assert!(!policy.allow_dangerous_sql);
        let mut expected = safe_tool_names();
        expected.push("omdb_*__*".to_string());
        expected.sort();
        assert_eq!(policy.allowed_tool_names, Some(expected));
        assert_eq!(policy.plugin_tools_mode, McpPluginToolsMode::Flat);
    }

    #[test]
    fn token_is_created_once_and_rotated() {
        let dir = std::env::temp_dir().join(format!("omdb-mcp-token-{}", uuid::Uuid::new_v4()));
        let first = load_or_create_token(&dir).expect("create token");
        let second = load_or_create_token(&dir).expect("read token");
        assert_eq!(first, second);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(token_path(&dir))
                .expect("token metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        rotate_token_file(&dir).expect("rotate token");
        let third = load_or_create_token(&dir).expect("recreate token");
        assert_ne!(first, third);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_service_requires_token_and_serves_safe_tools() {
        let dir = std::env::temp_dir().join(format!("omdb-mcp-http-{}", uuid::Uuid::new_v4()));
        let db_path = dir.join("omdb.db");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_stack_size(8 * 1024 * 1024)
            .build()
            .expect("test runtime");
        runtime.block_on(async {
            let storage = omdb_core::storage::Storage::open(&db_path)
                .await
                .expect("open test storage");
            let connection: omdb_core::models::connection::ConnectionConfig =
                serde_json::from_value(serde_json::json!({
                    "id": "local-sqlite",
                    "name": "mcp-test",
                    "db_type": "sqlite",
                    "host": ":memory:",
                    "port": 0,
                    "username": "",
                    "password": "",
                    "database": "",
                    "ssl": false
                }))
                .expect("test connection");
            storage
                .save_connections(&[connection])
                .await
                .expect("save test connection");
            storage
                .save_mcp_global_policy(&safe_default_policy().policy())
                .await
                .expect("save safe policy");

            let state = Arc::new(
                AppState::new_with_plugin_and_agent_dir_and_app_version(
                    storage,
                    dir.join("plugins"),
                    dir.join("agents"),
                    "test",
                ),
            );
            let port = free_port();
            let service = McpService::new(state, dir.clone(), runtime.handle().clone());
            let settings = McpHttpServerSettings {
                enabled: true,
                host: "127.0.0.1".to_string(),
                port,
                path: "/mcp".to_string(),
                allow_remote: false,
                allowed_hosts: Vec::new(),
                allowed_origins: Vec::new(),
            };
            service.start(&settings).await.expect("start MCP service");
            let token = load_or_create_token(&dir).expect("read token");
            let url = format!("http://127.0.0.1:{port}/mcp");
            let initialize = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#;

            let unauthorized = ureq::post(&url)
                .set("Content-Type", "application/json")
                .set("Accept", "application/json, text/event-stream")
                .send_string(initialize);
            assert!(
                matches!(unauthorized, Err(ureq::Error::Status(401, _))),
                "missing token must be rejected"
            );

            let body = ureq::post(&url)
                .set("Authorization", &format!("Bearer {token}"))
                .set("Content-Type", "application/json")
                .set("Accept", "application/json, text/event-stream")
                .send_string(initialize)
                .expect("initialize")
                .into_string()
                .expect("initialize body");
            assert!(body.contains("serverInfo"), "initialize response: {body}");

            let body = ureq::post(&url)
                .set("Authorization", &format!("Bearer {token}"))
                .set("Content-Type", "application/json")
                .set("Accept", "application/json, text/event-stream")
                .send_string(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#)
                .expect("list tools")
                .into_string()
                .expect("tools body");
            assert!(body.contains("omdb_execute_query"), "tools: {body}");
            assert!(body.contains("omdb_list_connections"), "tools: {body}");
            assert!(!body.contains("omdb_open_table"), "tools: {body}");
            assert!(!body.contains("omdb_add_connection"), "tools: {body}");

            let call_tool = |name: &str, arguments: serde_json::Value| {
                let request = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": { "name": name, "arguments": arguments }
                });
                ureq::post(&url)
                    .set("Authorization", &format!("Bearer {token}"))
                    .set("Content-Type", "application/json")
                    .set("Accept", "application/json, text/event-stream")
                    .send_string(&request.to_string())
                    .expect("tool call")
                    .into_string()
                    .expect("tool body")
            };

            let body = call_tool("omdb_list_connections", serde_json::json!({}));
            assert!(body.contains("mcp-test"), "connections: {body}");

            let body = call_tool(
                "omdb_execute_query",
                serde_json::json!({ "connection_id": "local-sqlite", "sql": "SELECT 1 AS value" }),
            );
            assert!(
                body.contains("| value |") && body.contains("| 1 |"),
                "select: {body}"
            );

            let body = call_tool(
                "omdb_execute_query",
                serde_json::json!({
                    "connection_id": "local-sqlite",
                    "sql": "CREATE TABLE mcp_should_not_write (id INTEGER)"
                }),
            );
            assert!(
                body.contains("READ_ONLY")
                    || body.contains("SQL_BLOCKED")
                    || body.contains("read-only"),
                "read-only DDL must be rejected: {body}"
            );

            service.stop().await.expect("stop MCP service");
            let rebound = std::net::TcpListener::bind(("127.0.0.1", port));
            assert!(rebound.is_ok(), "port must be released");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn free_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("free port");
        listener.local_addr().expect("local addr").port()
    }
}
