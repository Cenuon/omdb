//! Settings → MCP.
//!
//! The page edits the same `McpHttpServerSettings` and `McpGlobalPolicyState`
//! that the in-process `omdb-mcp` server enforces. All network work runs on the
//! background executor; the GPUI thread only renders and applies results.

use std::collections::HashSet;
use std::time::Duration;

use omdb_core::mcp_access::McpConfirmPolicy;
use omdb_core::storage::{
    McpConnectionPolicy, McpDatabasePolicy, McpDatabaseScope, McpGlobalPolicyState,
    McpGroupPolicy, McpHttpServerSettings, PluginMcpAccessLevel, PluginMcpGrant,
};
use gpui_kit::component::Disableable;
use gpui_kit::component::form::Field;
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::tab::{Tab as NativeTab, TabBar};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::WindowExt as _;
use gpui_kit::WeakEntity;

use super::settings::{row, SettingsView};
use crate::mcp::{McpHttpStatus, McpStatusPayload};
use crate::*;
use gpui_kit::component::label::Label;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum McpAccessMode {
    Read,
    Write,
    Full,
}

impl McpAccessMode {
    fn label(self) -> &'static str {
        match self {
            Self::Read => tr("只读"),
            Self::Write => tr("数据读写"),
            Self::Full => tr("完全访问"),
        }
    }

    fn from_policy(policy: &McpGlobalPolicyState) -> Self {
        if policy.read_only {
            Self::Read
        } else if policy.allow_dangerous_sql {
            Self::Full
        } else {
            Self::Write
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum McpVisibility {
    All,
    Selected,
}

impl McpVisibility {
    fn label(self) -> &'static str {
        match self {
            Self::All => tr("所有连接"),
            Self::Selected => tr("仅选中的连接"),
        }
    }
}

/// A connection's execution override. `Follow` means no policy entry at all,
/// so the connection inherits the global execution mode.
#[derive(Clone, Copy, PartialEq, Eq)]
enum McpConnectionMode {
    Follow,
    Read,
    Write,
    Full,
}

impl McpConnectionMode {
    fn label(self) -> &'static str {
        match self {
            Self::Follow => tr("跟随全局"),
            Self::Read => tr("只读"),
            Self::Write => tr("读写"),
            Self::Full => tr("完全访问"),
        }
    }

    fn from_policy(policy: Option<&McpConnectionPolicy>) -> Self {
        match policy {
            None => Self::Follow,
            Some(policy) if policy.read_only => Self::Read,
            Some(policy) if policy.allow_dangerous_sql => Self::Full,
            Some(_) => Self::Write,
        }
    }

    fn overrides_execution(self) -> bool {
        !matches!(self, Self::Follow)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum McpTransportChoice {
    Stdio,
    Http,
}

impl McpTransportChoice {
    fn label(self) -> &'static str {
        match self {
            Self::Stdio => tr("本地 stdio"),
            Self::Http => tr("HTTP 服务"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum McpClient {
    ClaudeCode,
    Cursor,
    CodeBuddy,
    CodeCli,
    ZCode,
    Trae,
    VsCode,
    Windsurf,
}

impl McpClient {
    const ALL: [Self; 8] = [
        Self::ClaudeCode,
        Self::Cursor,
        Self::CodeBuddy,
        Self::CodeCli,
        Self::ZCode,
        Self::Trae,
        Self::VsCode,
        Self::Windsurf,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Cursor => "Cursor",
            Self::CodeBuddy => "CodeBuddy",
            Self::CodeCli => "Code CLI",
            Self::ZCode => "ZCode",
            Self::Trae => "TRAE",
            Self::VsCode => "VS Code",
            Self::Windsurf => "Windsurf",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::ClaudeCode => tr("粘贴到 ~/.claude.json 或项目根目录的 .mcp.json"),
            Self::Cursor => tr("粘贴到 ~/.cursor/mcp.json"),
            Self::CodeBuddy => tr("粘贴到 CodeBuddy 的 MCP 配置"),
            Self::CodeCli => tr("粘贴到 Code CLI 的 MCP 配置"),
            Self::ZCode => tr("粘贴到 ZCode 的 MCP 配置"),
            Self::Trae => tr("粘贴到 TRAE 的 MCP 配置"),
            Self::VsCode => tr("粘贴到 .vscode/mcp.json"),
            Self::Windsurf => tr("粘贴到 ~/.codeium/windsurf/mcp_config.json"),
        }
    }
}

fn mcp_stdio_command() -> String {
    std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "Omdb".to_string())
}

fn mcp_scope_label(scope: McpDatabaseScope) -> &'static str {
    match scope {
        McpDatabaseScope::All => tr("全部数据库"),
        McpDatabaseScope::Selected => tr("仅所选数据库"),
        McpDatabaseScope::None => tr("不可访问"),
    }
}

/// One tool advertised by the MCP router, flattened for the settings list.
#[derive(Clone)]
struct McpToolNode {
    name: String,
    description: String,
    access: String,
}

#[derive(Clone)]
struct McpToolsetNode {
    id: String,
    provider: String,
    tools: Vec<McpToolNode>,
}

fn mcp_catalog_nodes(catalog: &serde_json::Value) -> Vec<McpToolsetNode> {
    let Some(toolsets) = catalog.get("toolsets").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    toolsets
        .iter()
        .filter_map(|toolset| {
            let id = toolset.get("id")?.as_str()?.to_string();
            let provider = toolset
                .get("provider")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let tools = toolset
                .get("tools")
                .and_then(serde_json::Value::as_array)
                .map(|tools| {
                    tools
                        .iter()
                        .filter_map(|tool| {
                            Some(McpToolNode {
                                name: tool.get("name")?.as_str()?.to_string(),
                                description: tool
                                    .get("description")
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or_default()
                                    .to_string(),
                                access: tool
                                    .get("access")
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or_default()
                                    .to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(McpToolsetNode { id, provider, tools })
        })
        .collect()
}

fn mcp_all_tool_names(nodes: &[McpToolsetNode]) -> Vec<String> {
    nodes
        .iter()
        .flat_map(|node| node.tools.iter().map(|tool| tool.name.clone()))
        .collect()
}

fn mcp_provider_label(provider: &str) -> &'static str {
    match provider {
        "builtin:core" => tr("核心"),
        "builtin:sql" => "SQL",
        "builtin:redis" => "Redis",
        "builtin:mq" => tr("消息队列"),
        "builtin:salesforce" => "Salesforce",
        "builtin:nacos" => "Nacos",
        "builtin:consul" => "Consul",
        "builtin:workbench" => tr("工作台"),
        "builtin:admin" => tr("管理"),
        "builtin:plugin" => tr("插件"),
        _ => "",
    }
}

fn mcp_tool_access_label(access: &str) -> &'static str {
    match access {
        "read" => tr("读"),
        "write" => tr("写"),
        "full" => tr("完全"),
        _ => tr("无"),
    }
}

fn mcp_plugin_level_label(level: PluginMcpAccessLevel) -> &'static str {
    match level {
        PluginMcpAccessLevel::Read => tr("只读"),
        PluginMcpAccessLevel::Write => tr("读写"),
        PluginMcpAccessLevel::Full => tr("完全访问"),
    }
}

fn mcp_plugin_level_from(value: Option<&serde_json::Value>) -> Option<PluginMcpAccessLevel> {
    match value.and_then(serde_json::Value::as_str) {
        Some("read") => Some(PluginMcpAccessLevel::Read),
        Some("write") => Some(PluginMcpAccessLevel::Write),
        Some("full") => Some(PluginMcpAccessLevel::Full),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum McpPluginExposure {
    Exposed,
    Undeclared,
    PluginDisabled,
    ToolDisabled,
    AboveCeiling,
    PendingApproval,
}

fn mcp_plugin_exposure_label(exposure: McpPluginExposure) -> &'static str {
    match exposure {
        McpPluginExposure::Exposed => tr("已启用"),
        McpPluginExposure::Undeclared => tr("未声明"),
        McpPluginExposure::PluginDisabled => tr("插件未授权"),
        McpPluginExposure::ToolDisabled => tr("已关闭"),
        McpPluginExposure::AboveCeiling => tr("超出上限"),
        McpPluginExposure::PendingApproval => tr("待批准"),
    }
}

/// Recomputes a tool's state from the local draft, so edits show immediately
/// instead of waiting for a server round-trip.
fn mcp_plugin_tool_exposure(
    tool: &McpPluginToolNode,
    grant: &PluginMcpGrant,
) -> McpPluginExposure {
    let Some(access) = tool.access else {
        return McpPluginExposure::Undeclared;
    };
    if !grant.external {
        return McpPluginExposure::PluginDisabled;
    }
    if grant.disabled_tools.iter().any(|name| name == &tool.name) {
        return McpPluginExposure::ToolDisabled;
    }
    if access > grant.ceiling {
        return McpPluginExposure::AboveCeiling;
    }
    if access > PluginMcpAccessLevel::Read
        && grant
            .approved_tools
            .get(&tool.name)
            .is_none_or(|approved| access > *approved)
    {
        return McpPluginExposure::PendingApproval;
    }
    McpPluginExposure::Exposed
}

#[derive(Clone)]
struct McpPluginToolNode {
    name: String,
    description: String,
    toolset: String,
    access: Option<PluginMcpAccessLevel>,
    parameters: Vec<String>,
}

#[derive(Clone)]
struct McpPluginNode {
    plugin_id: String,
    plugin_name: String,
    version: String,
    author_allows_external: bool,
    has_saved_grant: bool,
    grant: PluginMcpGrant,
    dirty: bool,
    tools: Vec<McpPluginToolNode>,
    discovery_error: Option<String>,
}

fn mcp_plugin_nodes(value: &serde_json::Value) -> Vec<McpPluginNode> {
    let Some(views) = value.as_array() else {
        return Vec::new();
    };
    views
        .iter()
        .filter_map(|view| {
            let plugin_id = view.get("pluginId")?.as_str()?.to_string();
            let grant_value = view.get("grant");
            let grant = PluginMcpGrant {
                external: grant_value
                    .and_then(|grant| grant.get("external"))
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
                ceiling: mcp_plugin_level_from(
                    grant_value.and_then(|grant| grant.get("ceiling")),
                )
                .unwrap_or(PluginMcpAccessLevel::Read),
                approved_tools: grant_value
                    .and_then(|grant| grant.get("approvedTools"))
                    .and_then(serde_json::Value::as_object)
                    .map(|tools| {
                        tools
                            .iter()
                            .filter_map(|(name, level)| {
                                Some((name.clone(), mcp_plugin_level_from(Some(level))?))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                disabled_tools: grant_value
                    .and_then(|grant| grant.get("disabledTools"))
                    .and_then(serde_json::Value::as_array)
                    .map(|tools| {
                        tools
                            .iter()
                            .filter_map(serde_json::Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            };
            let tools = view
                .get("tools")
                .and_then(serde_json::Value::as_array)
                .map(|tools| {
                    tools
                        .iter()
                        .filter_map(|tool| {
                            Some(McpPluginToolNode {
                                name: tool.get("name")?.as_str()?.to_string(),
                                description: tool
                                    .get("description")
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or_default()
                                    .to_string(),
                                toolset: tool
                                    .get("toolset")
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or("default")
                                    .to_string(),
                                access: mcp_plugin_level_from(tool.get("access")),
                                parameters: tool
                                    .get("parameters")
                                    .and_then(serde_json::Value::as_array)
                                    .map(|parameters| {
                                        parameters
                                            .iter()
                                            .filter_map(|parameter| {
                                                parameter
                                                    .get("name")
                                                    .and_then(serde_json::Value::as_str)
                                                    .map(ToOwned::to_owned)
                                            })
                                            .collect()
                                    })
                                    .unwrap_or_default(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(McpPluginNode {
                plugin_id,
                plugin_name: view
                    .get("pluginName")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                version: view
                    .get("version")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                author_allows_external: view
                    .get("authorAllowsExternal")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
                has_saved_grant: view
                    .get("hasSavedGrant")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
                grant,
                dirty: false,
                tools,
                discovery_error: view
                    .get("discoveryError")
                    .and_then(serde_json::Value::as_str)
                    .map(ToOwned::to_owned),
            })
        })
        .collect()
}

#[derive(Clone)]
struct McpHistoryEntryNode {
    tool: String,
    connection_name: String,
    database: String,
    success: bool,
    executed_at: String,
    execution_time_ms: u64,
    error: Option<String>,
    target: String,
    affected_rows: Option<i64>,
}

#[derive(Clone, Default)]
struct McpHistoryPayload {
    limit: u32,
    total: usize,
    entries: Vec<McpHistoryEntryNode>,
}

fn mcp_history_from(value: &serde_json::Value) -> McpHistoryPayload {
    let entries = value
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    Some(McpHistoryEntryNode {
                        tool: entry
                            .get("tool")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        connection_name: entry
                            .get("connectionName")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        database: entry
                            .get("database")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        success: entry
                            .get("success")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                        executed_at: entry
                            .get("executedAt")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        execution_time_ms: entry
                            .get("executionTimeMs")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                        error: entry
                            .get("error")
                            .and_then(serde_json::Value::as_str)
                            .map(ToOwned::to_owned),
                        target: entry
                            .get("target")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        affected_rows: entry
                            .get("affectedRows")
                            .and_then(serde_json::Value::as_i64),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    McpHistoryPayload {
        limit: value
            .get("limit")
            .and_then(serde_json::Value::as_u64)
            .and_then(|limit| u32::try_from(limit).ok())
            .unwrap_or(1000),
        total: value
            .get("total")
            .and_then(serde_json::Value::as_u64)
            .and_then(|total| usize::try_from(total).ok())
            .unwrap_or_default(),
        entries,
    }
}

const MCP_HISTORY_RETENTION_OPTIONS: [u32; 5] = [200, 1000, 5000, 10000, 0];

const MCP_QUERY_TIMEOUT_OPTIONS: [Option<u64>; 7] = [
    None,
    Some(30),
    Some(60),
    Some(120),
    Some(300),
    Some(600),
    Some(0),
];

fn mcp_query_timeout_label(timeout: Option<u64>) -> gpui_kit::SharedString {
    match timeout {
        None => tr("跟随连接").into(),
        Some(0) => tr("不限制").into(),
        Some(seconds) => format!("{seconds} 秒").into(),
    }
}


#[derive(Clone, Copy, PartialEq, Eq)]
enum McpCopy {
    Endpoint,
    Token,
    Config,
    Command,
}

pub(super) struct McpSettingsState {
    host: Entity<InputState>,
    port: Entity<InputState>,
    path: Entity<InputState>,
    allowed_hosts: Entity<InputState>,
    allowed_origins: Entity<InputState>,

    settings: McpHttpServerSettings,
    status: Option<McpHttpStatus>,
    policy: Option<McpGlobalPolicyState>,

    enabled: bool,
    allow_remote: bool,
    mode: McpAccessMode,
    visibility: McpVisibility,
    selected: HashSet<String>,

    /// The router's tool catalog, loaded with the status. Kept as JSON so the
    /// page reads exactly what the server advertises.
    catalog: Option<serde_json::Value>,
    catalog_error: Option<String>,
    /// Tool grants: `grants_all` means no allowlist (`allowedToolNames: null`);
    /// otherwise `grants` is the explicit set, mirrored into an allowlist.
    grants_all: bool,
    grants: HashSet<String>,
    /// Confirm every authorized high-risk call.
    confirm_high_risk: bool,
    /// Global query timeout written into the MCP policy (`None` inherits the
    /// connection, `Some(0)` means unlimited).
    query_timeout: Option<u64>,
    /// Search filter for the tool list.
    tool_search: Entity<InputState>,
    /// How clients reach this MCP server.
    transport: McpTransportChoice,
    /// Client template shown under MCP 配置.
    client: McpClient,
    /// Per-connection execution overrides, edited in place and saved back into
    /// the policy.
    connection_policies: Vec<McpConnectionPolicy>,
    /// Per-group execution overrides (sidebar folders).
    group_policies: Vec<McpGroupPolicy>,
    /// Per-plugin external MCP grants, loaded separately because probing a
    /// plugin's tools may start its sidecar.
    plugins: Option<Vec<McpPluginNode>>,
    plugins_loading: bool,
    plugins_error: Option<String>,
    plugin_saving: Option<String>,
    expanded_plugins: HashSet<String>,
    /// MCP call history (source = "mcp") and its retention limit.
    history: Option<McpHistoryPayload>,
    history_loading: bool,
    history_saving: bool,
    history_error: Option<String>,
    history_notice: Option<String>,
    /// Which toolsets and per-connection editors are expanded.
    expanded_toolsets: HashSet<String>,
    expanded_connections: HashSet<String>,
    /// Database names fetched for the "selected databases" scope, keyed by
    /// connection id.
    database_lists: HashMap<String, Vec<String>>,
    database_loading: HashSet<String>,

    loading: bool,
    saving: bool,
    policy_saving: bool,
    error: Option<String>,
    policy_error: Option<String>,
    copied: Option<McpCopy>,
    copied_id: u64,
    notice: Option<String>,
    notice_id: u64,
}

impl McpSettingsState {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let defaults = McpHttpServerSettings::default();
        let mut text = |value: String, placeholder: &'static str| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let host = text(defaults.host.clone(), "127.0.0.1");
        let port = text(defaults.port.to_string(), "5225");
        let path = text(defaults.path.clone(), "/mcp");
        let allowed_hosts = text(String::new(), "mcp.example.com:5225");
        let allowed_origins = text(String::new(), "https://client.example.com");
        let tool_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("搜索工具…")));
        cx.subscribe(&tool_search, |_, _, event: &gpui_kit::component::input::InputEvent, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();

        Self {
            host,
            port,
            path,
            allowed_hosts,
            allowed_origins,
            settings: defaults,
            status: None,
            policy: None,
            enabled: false,
            allow_remote: false,
            mode: McpAccessMode::Read,
            visibility: McpVisibility::All,
            selected: HashSet::new(),
            catalog: None,
            catalog_error: None,
            grants_all: true,
            grants: HashSet::new(),
            confirm_high_risk: false,
            query_timeout: None,
            tool_search,
            transport: McpTransportChoice::Http,
            client: McpClient::ClaudeCode,
            connection_policies: Vec::new(),
            group_policies: Vec::new(),
            plugins: None,
            plugins_loading: false,
            plugins_error: None,
            plugin_saving: None,
            expanded_plugins: HashSet::new(),
            history: None,
            history_loading: false,
            history_saving: false,
            history_error: None,
            history_notice: None,
            expanded_toolsets: HashSet::new(),
            expanded_connections: HashSet::new(),
            database_lists: HashMap::new(),
            database_loading: HashSet::new(),
            loading: false,
            saving: false,
            policy_saving: false,
            error: None,
            policy_error: None,
            copied: None,
            copied_id: 0,
            notice: None,
            notice_id: 0,
        }
    }

    fn apply(&mut self, payload: McpStatusPayload, window: &mut Window, cx: &mut Context<SettingsView>) {
        self.settings = payload.settings.clone();
        self.status = Some(payload.status);
        self.policy = Some(payload.policy.clone());
        self.enabled = payload.settings.enabled;
        self.allow_remote = payload.settings.allow_remote;
        self.mode = McpAccessMode::from_policy(&payload.policy);
        self.visibility = if payload.policy.allowed_connection_ids.is_some() {
            McpVisibility::Selected
        } else {
            McpVisibility::All
        };
        self.selected = payload
            .policy
            .allowed_connection_ids
            .clone()
            .unwrap_or_default()
            .into_iter()
            .collect();
        self.grants_all = payload.policy.allowed_tool_names.is_none();
        self.grants = payload
            .policy
            .allowed_tool_names
            .clone()
            .unwrap_or_default()
            .into_iter()
            .collect();
        self.confirm_high_risk = payload.policy.prompt_high_risk_sql
            || payload.policy.call_confirmation == Some(McpConfirmPolicy::HighRisk);
        self.query_timeout = payload.policy.query_timeout_secs;
        self.connection_policies = payload.policy.connection_policies.clone();
        self.group_policies = payload.policy.group_policies.clone();
        set_input(&self.host, payload.settings.host, window, cx);
        set_input(&self.port, payload.settings.port.to_string(), window, cx);
        set_input(&self.path, payload.settings.path, window, cx);
        set_input(
            &self.allowed_hosts,
            payload.settings.allowed_hosts.join(", "),
            window,
            cx,
        );
        set_input(
            &self.allowed_origins,
            payload.settings.allowed_origins.join(", "),
            window,
            cx,
        );
    }

    fn draft_settings(&self, cx: &App) -> Result<McpHttpServerSettings, String> {
        let port = self
            .port
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .map_err(|_| tr("端口必须是 1–65535").to_string())?;
        let host = self.host.read(cx).value().trim().to_string();
        let path = self.path.read(cx).value().trim().to_string();
        if host.is_empty() {
            return Err(tr("Host 不能为空").to_string());
        }
        if path.is_empty() {
            return Err(tr("路径不能为空").to_string());
        }
        Ok(McpHttpServerSettings {
            enabled: self.enabled,
            host,
            port,
            path,
            allow_remote: self.allow_remote,
            allowed_hosts: split_list(&self.allowed_hosts.read(cx).value()),
            allowed_origins: split_list(&self.allowed_origins.read(cx).value()),
        })
    }

    fn draft_policy(&self) -> Result<McpGlobalPolicyState, String> {
        let Some(mut policy) = self.policy.clone() else {
            return Err(tr("MCP 权限尚未载入").to_string());
        };
        policy.read_only = self.mode == McpAccessMode::Read;
        policy.allow_dangerous_sql = self.mode == McpAccessMode::Full;
        policy.allowed_connection_ids = match self.visibility {
            McpVisibility::All => None,
            McpVisibility::Selected => {
                let mut ids = self.selected.iter().cloned().collect::<Vec<_>>();
                ids.sort();
                Some(ids)
            }
        };
        policy.allowed_tool_names = if self.grants_all {
            None
        } else {
            let mut names = self.grants.iter().cloned().collect::<Vec<_>>();
            names.sort();
            Some(names)
        };
        let confirm = if self.confirm_high_risk {
            McpConfirmPolicy::HighRisk
        } else {
            McpConfirmPolicy::Off
        };
        policy.call_confirmation = Some(confirm);
        policy.prompt_high_risk_sql = self.confirm_high_risk;
        policy.query_timeout_secs = self.query_timeout;
        policy.connection_policies = self.connection_policies.clone();
        policy.group_policies = self.group_policies.clone();
        Ok(policy)
    }

    fn has_settings_changes(&self, cx: &App) -> bool {
        match self.draft_settings(cx) {
            Ok(draft) => draft != self.settings,
            Err(_) => true,
        }
    }

    fn client_config(&self) -> Option<String> {
        let status = self.status.as_ref()?;
        let endpoint = status.endpoint.as_ref()?;
        let token = status.access_token.as_ref()?;
        if endpoint.is_empty() || token.is_empty() {
            return None;
        }
        serde_json::to_string_pretty(&serde_json::json!({
            "type": "http",
            "url": endpoint,
            "headers": { "Authorization": format!("Bearer {token}") }
        }))
        .ok()
    }

    /// The client template for the selected transport. Stdio launches this
    /// executable with `--mcp-stdio`; HTTP uses the running listener and token.
    fn mcp_client_config(&self, client: McpClient) -> Option<String> {
        let mut server = match self.transport {
            McpTransportChoice::Stdio => {
                let mut value = serde_json::json!({
                    "command": mcp_stdio_command(),
                    "args": ["--mcp-stdio"],
                });
                if let Some(dir) = std::env::var_os("OMDB_DATA_DIR") {
                    value["env"] = serde_json::json!({
                        "OMDB_DATA_DIR": dir.to_string_lossy(),
                    });
                }
                value
            }
            McpTransportChoice::Http => {
                let status = self.status.as_ref()?;
                let endpoint = status.endpoint.as_ref()?.clone();
                let token = status.access_token.as_ref()?.clone();
                if endpoint.is_empty() || token.is_empty() {
                    return None;
                }
                serde_json::json!({
                    "type": "http",
                    "url": endpoint,
                    "headers": { "Authorization": format!("Bearer {token}") }
                })
            }
        };
        if client == McpClient::VsCode {
            if self.transport == McpTransportChoice::Stdio {
                server["type"] = serde_json::json!("stdio");
            }
            return serde_json::to_string_pretty(&serde_json::json!({
                "servers": { "omdb": server }
            }))
            .ok();
        }
        serde_json::to_string_pretty(&serde_json::json!({
            "mcpServers": { "omdb": server }
        }))
        .ok()
    }

    fn tool_allowed(&self, name: &str) -> bool {
        self.grants_all || self.grants.contains(name)
    }

    fn set_tool_allowed(&mut self, name: &str, enabled: bool, all_names: &[String]) {
        if enabled {
            if !self.grants_all {
                self.grants.insert(name.to_string());
            }
            return;
        }
        if self.grants_all {
            self.materialize_grants(all_names);
        }
        self.grants.remove(name);
    }

    /// Expands `grants_all` into an explicit list. Plugin wildcard entries
    /// (`omdb_<prefix>__*`) are policy-level grants edited on the plugin cards,
    /// not individual tools, so they survive here.
    fn materialize_grants(&mut self, all_names: &[String]) {
        let mut names = self
            .grants
            .iter()
            .filter(|name| name.contains("__"))
            .cloned()
            .collect::<HashSet<_>>();
        names.extend(all_names.iter().cloned());
        self.grants = names;
        self.grants_all = false;
    }

    fn set_toolset_allowed(&mut self, names: &[String], enabled: bool, all_names: &[String]) {
        if enabled {
            if !self.grants_all {
                for name in names {
                    self.grants.insert(name.clone());
                }
            }
            return;
        }
        if self.grants_all {
            self.materialize_grants(all_names);
        }
        for name in names {
            self.grants.remove(name);
        }
    }

    fn set_all_tools_allowed(&mut self, all: bool, all_names: &[String]) {
        if all {
            self.grants_all = true;
        } else {
            self.materialize_grants(all_names);
        }
    }

    fn connection_policy(&self, connection_id: &str) -> Option<&McpConnectionPolicy> {
        self.connection_policies
            .iter()
            .find(|policy| policy.connection_id == connection_id)
    }

    fn ensure_connection_policy(&mut self, connection_id: &str) -> &mut McpConnectionPolicy {
        if let Some(pos) = self
            .connection_policies
            .iter()
            .position(|policy| policy.connection_id == connection_id)
        {
            return &mut self.connection_policies[pos];
        }
        self.connection_policies.push(McpConnectionPolicy {
            connection_id: connection_id.to_string(),
            read_only: false,
            allow_dangerous_sql: false,
            execution_mode_configured: false,
            execution_mode_policy_version: Some(1),
            database_scope: McpDatabaseScope::All,
            allowed_databases: Vec::new(),
            database_policies: Vec::new(),
            allow_salesforce_dml: false,
        });
        let pos = self.connection_policies.len() - 1;
        &mut self.connection_policies[pos]
    }

    fn set_connection_mode(&mut self, connection_id: &str, mode: McpConnectionMode) {
        if !mode.overrides_execution() {
            self.connection_policies
                .retain(|policy| policy.connection_id != connection_id);
            return;
        }
        let policy = self.ensure_connection_policy(connection_id);
        policy.read_only = mode == McpConnectionMode::Read;
        policy.allow_dangerous_sql = mode == McpConnectionMode::Full;
        policy.execution_mode_configured = true;
        policy.execution_mode_policy_version = Some(1);
        if policy.read_only {
            policy.allow_salesforce_dml = false;
        }
    }

    fn set_connection_scope(&mut self, connection_id: &str, scope: McpDatabaseScope) {
        if scope == McpDatabaseScope::All && self.connection_policy(connection_id).is_none() {
            return;
        }
        let policy = self.ensure_connection_policy(connection_id);
        policy.database_scope = scope;
        if scope == McpDatabaseScope::None {
            policy.allowed_databases.clear();
        }
    }

    fn database_policy(&self, connection_id: &str, database: &str) -> Option<&McpDatabasePolicy> {
        self.connection_policy(connection_id)?
            .database_policies
            .iter()
            .find(|policy| policy.database_name == database)
    }

    fn set_database_mode(
        &mut self,
        connection_id: &str,
        database: &str,
        mode: McpConnectionMode,
    ) {
        let policy = self.ensure_connection_policy(connection_id);
        policy
            .database_policies
            .retain(|policy| policy.database_name != database);
        if !mode.overrides_execution() {
            return;
        }
        policy.database_policies.push(McpDatabasePolicy {
            database_name: database.to_string(),
            read_only: mode == McpConnectionMode::Read,
            allow_dangerous_sql: mode == McpConnectionMode::Full,
        });
        policy
            .database_policies
            .sort_by(|a, b| a.database_name.cmp(&b.database_name));
    }

    fn group_policy(&self, group_id: &str) -> Option<&McpGroupPolicy> {
        self.group_policies
            .iter()
            .find(|policy| policy.group_id == group_id)
    }

    fn set_group_mode(&mut self, group_id: &str, mode: McpConnectionMode) {
        self.group_policies
            .retain(|policy| policy.group_id != group_id);
        if !mode.overrides_execution() {
            return;
        }
        self.group_policies.push(McpGroupPolicy {
            group_id: group_id.to_string(),
            read_only: mode == McpConnectionMode::Read,
            allow_dangerous_sql: mode == McpConnectionMode::Full,
        });
        self.group_policies
            .sort_by(|a, b| a.group_id.cmp(&b.group_id));
    }

    fn toggle_connection_database(&mut self, connection_id: &str, database: &str, allowed: bool) {
        let policy = self.ensure_connection_policy(connection_id);
        policy.database_scope = McpDatabaseScope::Selected;
        if allowed {
            if !policy.allowed_databases.iter().any(|name| name == database) {
                policy.allowed_databases.push(database.to_string());
                policy.allowed_databases.sort();
            }
        } else {
            policy.allowed_databases.retain(|name| name != database);
        }
    }
}

fn set_input(
    input: &Entity<InputState>,
    value: String,
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) {
    if input.read(cx).value().as_ref() == value {
        return;
    }
    input.update(cx, |state, cx| state.set_value(value, window, cx));
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split([',', '\n'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

impl SettingsView {
    pub(super) fn load_mcp_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mcp.loading {
            return;
        }
        self.mcp.loading = true;
        self.mcp.error = None;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let value = backend::get(&format!("{API}/api/mcp/status"))?;
            let payload = serde_json::from_value::<McpStatusPayload>(value)
                .map_err(|error| format!("invalid MCP status response: {error}"))?;
            let catalog = backend::get(&format!("{API}/api/mcp/catalog")).ok();
            Ok::<_, String>((payload, catalog))
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.mcp.loading = false;
                match result {
                    Ok((payload, catalog)) => {
                        this.mcp.apply(payload, window, cx);
                        this.mcp.catalog = catalog;
                        this.mcp.catalog_error = None;
                        this.mcp.error = None;
                    }
                    Err(error) => this.mcp.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_mcp_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mcp.saving {
            return;
        }
        let draft = match self.mcp.draft_settings(cx) {
            Ok(draft) => draft,
            Err(error) => {
                self.mcp.error = Some(error);
                cx.notify();
                return;
            }
        };
        self.mcp.saving = true;
        self.mcp.error = None;
        cx.notify();
        let task_draft = draft.clone();
        let task = cx.background_executor().spawn(async move {
            let payload = serde_json::to_value(&task_draft)
                .map_err(|error| format!("invalid MCP settings: {error}"))?;
            let value = backend::post(&format!("{API}/api/mcp/settings"), &payload)?;
            serde_json::from_value::<McpHttpStatus>(value)
                .map_err(|error| format!("invalid MCP status response: {error}"))
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.mcp.saving = false;
                match result {
                    Ok(status) => {
                        this.mcp.settings = draft.clone();
                        this.mcp.enabled = draft.enabled;
                        this.mcp.allow_remote = draft.allow_remote;
                        this.mcp.status = Some(status);
                        this.mcp.error = None;
                        this.show_mcp_notice(tr("已应用"), cx);
                        this.load_mcp_status(window, cx);
                    }
                    Err(error) => this.mcp.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_mcp_policy(&mut self, cx: &mut Context<Self>) {
        if self.mcp.policy_saving {
            return;
        }
        let policy = match self.mcp.draft_policy() {
            Ok(policy) => policy,
            Err(error) => {
                self.mcp.policy_error = Some(error);
                cx.notify();
                return;
            }
        };
        self.mcp.policy_saving = true;
        self.mcp.policy_error = None;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let payload = serde_json::to_value(&policy)
                .map_err(|error| format!("invalid MCP policy: {error}"))?;
            let value = backend::post(&format!("{API}/api/mcp/policy"), &payload)?;
            serde_json::from_value::<McpGlobalPolicyState>(value)
                .map_err(|error| format!("invalid MCP policy response: {error}"))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.mcp.policy_saving = false;
                match result {
                    Ok(policy) => {
                        this.mcp.mode = McpAccessMode::from_policy(&policy);
                        this.mcp.visibility = if policy.allowed_connection_ids.is_some() {
                            McpVisibility::Selected
                        } else {
                            McpVisibility::All
                        };
                        this.mcp.selected = policy
                            .allowed_connection_ids
                            .clone()
                            .unwrap_or_default()
                            .into_iter()
                            .collect();
                        this.mcp.policy = Some(policy);
                        this.mcp.policy_error = None;
                        this.show_mcp_notice(tr("已保存"), cx);
                    }
                    Err(error) => this.mcp.policy_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn rotate_mcp_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mcp.saving {
            return;
        }
        self.mcp.saving = true;
        self.mcp.error = None;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let value = backend::post(
                &format!("{API}/api/mcp/token/rotate"),
                &serde_json::json!({}),
            )?;
            serde_json::from_value::<McpHttpStatus>(value)
                .map_err(|error| format!("invalid MCP status response: {error}"))
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, _window, cx| {
                this.mcp.saving = false;
                match result {
                    Ok(status) => {
                        this.mcp.status = Some(status);
                        this.show_mcp_notice(tr("令牌已轮换"), cx);
                    }
                    Err(error) => this.mcp.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm_rotate_mcp_token(&self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .confirm()
                .title(tr("轮换访问令牌？"))
                .description(tr("旧令牌会立即失效，已连接的 MCP 客户端需要更新配置后才能继续访问。"))
                .ok_text(tr("轮换"))
                .cancel_text(tr("取消"))
                .on_ok(move |_, window, cx| {
                    let _ = weak.update(cx, |view, cx| view.rotate_mcp_token(window, cx));
                    true
                })
        });
    }

    fn copy_mcp_text(&mut self, text: String, kind: McpCopy, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.mcp.copied = Some(kind);
        self.mcp.copied_id = self.mcp.copied_id.wrapping_add(1);
        let id = self.mcp.copied_id;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = weak.update(cx, |this, cx| {
                if this.mcp.copied_id == id {
                    this.mcp.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn show_mcp_notice(
        &mut self,
        message: impl Into<gpui_kit::SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.mcp.notice = Some(message.into().to_string());
        self.mcp.notice_id = self.mcp.notice_id.wrapping_add(1);
        let id = self.mcp.notice_id;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = weak.update(cx, |this, cx| {
                if this.mcp.notice_id == id {
                    this.mcp.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Fetch a connection's databases for the "selected databases" scope.
    /// The list is cached per connection; a failed read leaves it empty and
    /// the page says why there is nothing to pick.
    fn load_mcp_databases(
        &mut self,
        connection_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mcp.database_lists.contains_key(&connection_id)
            || self.mcp.database_loading.contains(&connection_id)
        {
            return;
        }
        self.mcp.database_loading.insert(connection_id.clone());
        cx.notify();
        let fetch_id = connection_id.clone();
        let task = cx
            .background_executor()
            .spawn(async move { crate::fetch_databases(&fetch_id) });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, _window, cx| {
                this.mcp.database_loading.remove(&connection_id);
                if let Ok(databases) = result {
                    this.mcp.database_lists.insert(connection_id, databases);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Loads the MCP page's plugin grants and call history once per visit.
    pub(super) fn load_mcp_extras_if_needed(&mut self, cx: &mut Context<Self>) {
        if self.mcp.policy.is_none() {
            return;
        }
        if self.mcp.plugins.is_none()
            && !self.mcp.plugins_loading
            && self.mcp.plugins_error.is_none()
        {
            self.load_mcp_plugins(cx);
        }
        if self.mcp.history.is_none()
            && !self.mcp.history_loading
            && self.mcp.history_error.is_none()
        {
            self.load_mcp_history(cx);
        }
    }

    /// Probe MCP-capable plugins for their external tool grants. This can
    /// start plugin sidecars, so it only runs when the MCP page is opened.
    pub(super) fn load_mcp_plugins(&mut self, cx: &mut Context<Self>) {
        if self.mcp.plugins_loading {
            return;
        }
        self.mcp.plugins_loading = true;
        self.mcp.plugins_error = None;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { backend::get(&format!("{API}/api/mcp/plugin-views")) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.mcp.plugins_loading = false;
                match result {
                    Ok(value) => {
                        this.mcp.plugins = Some(mcp_plugin_nodes(&value));
                        this.mcp.plugins_error = None;
                    }
                    Err(error) => this.mcp.plugins_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_mcp_history(&mut self, cx: &mut Context<Self>) {
        if self.mcp.history_loading {
            return;
        }
        self.mcp.history_loading = true;
        self.mcp.history_error = None;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { backend::get(&format!("{API}/api/mcp/history")) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.mcp.history_loading = false;
                match result {
                    Ok(value) => {
                        this.mcp.history = Some(mcp_history_from(&value));
                        this.mcp.history_error = None;
                    }
                    Err(error) => this.mcp.history_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_mcp_plugin_grant(
        &mut self,
        plugin_id: String,
        approve_current: bool,
        cx: &mut Context<Self>,
    ) {
        if self.mcp.plugin_saving.is_some() {
            return;
        }
        let Some(grant) = self
            .mcp
            .plugins
            .as_ref()
            .and_then(|plugins| plugins.iter().find(|plugin| plugin.plugin_id == plugin_id))
            .map(|plugin| plugin.grant.clone())
        else {
            return;
        };
        self.mcp.plugin_saving = Some(plugin_id.clone());
        self.mcp.plugins_error = None;
        cx.notify();
        let post_id = plugin_id.clone();
        let task = cx.background_executor().spawn(async move {
            let grant = serde_json::to_value(&grant)
                .map_err(|error| format!("invalid plugin grant: {error}"))?;
            let payload = serde_json::json!({
                "pluginId": post_id,
                "grant": grant,
                "approveCurrent": approve_current,
            });
            backend::post(&format!("{API}/api/mcp/plugin-grant"), &payload)
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.mcp.plugin_saving = None;
                match result {
                    Ok(value) => {
                        let refreshed = mcp_plugin_nodes(&serde_json::json!([value]))
                            .into_iter()
                            .next();
                        if let Some(refreshed) = refreshed {
                            let plugin_id = refreshed.plugin_id.clone();
                            if let Some(plugins) = this.mcp.plugins.as_mut() {
                                if let Some(card) = plugins
                                    .iter_mut()
                                    .find(|plugin| plugin.plugin_id == plugin_id)
                                {
                                    *card = refreshed;
                                }
                            }
                            this.mcp.expanded_plugins.insert(plugin_id);
                        }
                        this.mcp.plugins_error = None;
                        this.show_mcp_notice(tr("插件权限已保存"), cx);
                    }
                    Err(error) => this.mcp.plugins_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_mcp_history_retention(&mut self, limit: u32, cx: &mut Context<Self>) {
        if self.mcp.history_saving {
            return;
        }
        self.mcp.history_saving = true;
        self.mcp.history_notice = None;
        if let Some(history) = self.mcp.history.as_mut() {
            history.limit = limit;
        }
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            backend::post(
                &format!("{API}/api/mcp/history/retention"),
                &serde_json::json!({ "limit": limit }),
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.mcp.history_saving = false;
                match result {
                    Ok(_) => {
                        this.mcp.history_notice = Some(tr("保留条数已更新").to_string());
                        this.load_mcp_history(cx);
                    }
                    Err(error) => this.mcp.history_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cleanup_mcp_history(&mut self, cx: &mut Context<Self>) {
        if self.mcp.history_saving {
            return;
        }
        self.mcp.history_saving = true;
        self.mcp.history_notice = None;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            backend::post(
                &format!("{API}/api/mcp/history/cleanup"),
                &serde_json::json!({}),
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.mcp.history_saving = false;
                match result {
                    Ok(value) => {
                        let removed = value
                            .get("removed")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or_default();
                        this.mcp.history_notice =
                            Some(trf("已清理 {count} 条历史", &[("count", removed.to_string())]));
                        this.load_mcp_history(cx);
                    }
                    Err(error) => this.mcp.history_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn mcp_page(&self, view: WeakEntity<SettingsView>) -> SettingPage {
        // The sidebar shows one sub-item per titled group. MCP deliberately
        // has exactly three: 接入方式, 能力, 权限管理.
        let mut access = SettingGroup::new()
            .title(tr("接入方式"))
            .item(mcp_status_item(view.clone()));
        let service_active = self.mcp.enabled
            || self.mcp.settings.enabled
            || self
                .mcp
                .status
                .as_ref()
                .is_some_and(|status| status.running);
        if self.mcp.transport == McpTransportChoice::Http && service_active {
            access = access
                .item(mcp_listener_item(view.clone()))
                .item(mcp_remote_item(view.clone()));
        }
        if self.mcp.transport == McpTransportChoice::Http
            && self
                .mcp
                .status
                .as_ref()
                .is_some_and(|status| status.running)
        {
            access = access.item(mcp_connection_info_item(view.clone()));
        }
        access = access.item(mcp_transport_item(view.clone()));
        if self.mcp.transport == McpTransportChoice::Stdio {
            access = access.item(mcp_stdio_item(view.clone()));
        }
        if self.mcp.policy.is_some() {
            access = access.item(mcp_query_timeout_item(view.clone()));
        }
        access = access.item(mcp_client_config_item(view.clone()));

        let mut page = SettingPage::new("MCP")
            .description(tr("让 AI 客户端通过 MCP 访问已保存的连接。可直接提供本地 stdio 进程或本机 HTTP 服务。"))
            .group(access);
        if self.mcp.policy.is_some() {
            page = page
                .group(
                    SettingGroup::new()
                        .title(tr("能力"))
                        .item(mcp_tools_item(view.clone()))
                        .item(mcp_plugins_item(view.clone())),
                )
                .group(
                    SettingGroup::new()
                        .title(tr("权限管理"))
                        .item(mcp_mode_item(view.clone()))
                        .item(mcp_confirm_item(view.clone()))
                        .item(mcp_visibility_item(view.clone()))
                        .item(mcp_connections_item(view.clone()))
                        .item(mcp_groups_item(view.clone()))
                        .item(mcp_history_item(view.clone()))
                        .item(mcp_policy_save_item(view.clone())),
                );
        }
        page
    }
}

fn mcp_transport_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let current = view.read(cx).mcp.transport;
        let colors = cx.theme().colors;
        let transports = [McpTransportChoice::Stdio, McpTransportChoice::Http];
        let selected = transports
            .iter()
            .position(|transport| *transport == current)
            .unwrap_or(0);
        let switcher = TabBar::new("mcp-transport-tabs")
            .segmented()
            .with_size(gpui_kit::component::Size::Medium)
            .selected_index(selected)
            .on_click(move |index, _, cx| {
                let Some(transport) = transports.get(*index).copied() else {
                    return;
                };
                let _ = weak.update(cx, |view, cx| {
                    view.mcp.transport = transport;
                    cx.notify();
                });
            })
            .child(NativeTab::new().label(McpTransportChoice::Stdio.label()))
            .child(NativeTab::new().label(McpTransportChoice::Http.label()));
        let note = match current {
            McpTransportChoice::Stdio => tr("客户端按需启动本地 stdio 进程；桌面应用无需保持运行，也不会监听端口。"),
            McpTransportChoice::Http => tr("客户端通过本机 HTTP 端点访问；服务仅在应用运行时可用。"),
        };
        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("接入类型")),
                            )
                            .child(switcher),
                    )
            )
            .child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(note),
            )
            .into_any_element()
    })
    .keywords(["mcp", "stdio", "http", "transport", "接入", "方式"])
}

fn mcp_stdio_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view_ref = view.read(cx);
        let mcp = &view_ref.mcp;
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let command = mcp_stdio_command();
        let copied = mcp.copied == Some(McpCopy::Command);
        let mut content = v_flex().w_full().gap_3().child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(tr("命令路径")),
        );
        content = content.child(mcp_code_row(
            "mcp-copy-stdio-command",
            tr("命令"),
            command.clone(),
            mono,
            copied,
            colors,
            {
                let weak = weak.clone();
                let text = command.clone();
                move |_, _, cx| {
                    let _ = weak.update(cx, |view, cx| {
                        view.copy_mcp_text(text.clone(), McpCopy::Command, cx)
                    });
                }
            },
        ));
        content = content
            .child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("启动参数为 --mcp-stdio；客户端会以 stdio 传输运行这个可执行文件。")),
            )
            .child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("与桌面应用共用同一数据目录；stdio 进程无需桌面应用保持运行。")),
            );
        if let Some(dir) = std::env::var_os("OMDB_DATA_DIR") {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(format!("OMDB_DATA_DIR={}", dir.to_string_lossy())),
            );
        }
        content.into_any_element()
    })
    .keywords(["mcp", "stdio", "command", "命令", "路径"])
}

fn mcp_client_config_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view_ref = view.read(cx);
        let mcp = &view_ref.mcp;
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let current = mcp.client;
        let transport = mcp.transport;
        let config = mcp.mcp_client_config(current);
        let copied = mcp.copied == Some(McpCopy::Config);

        let mut clients = h_flex().w_full().flex_wrap().gap_1();
        for client in McpClient::ALL {
            let weak = weak.clone();
            let selected = current == client;
            clients = clients.child(
                div()
                    .id(SharedString::from(format!(
                        "mcp-client-{}",
                        client.label()
                    )))
                    .h(px(28.))
                    .px_2()
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_xs()
                    .when(selected, |this| {
                        this.bg(colors.sidebar_accent)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!selected, |this| {
                        this.text_color(colors.muted_foreground)
                            .hover(|this| this.text_color(colors.foreground))
                    })
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.mcp.client = client;
                            cx.notify();
                        });
                    })
                    .child(client.label()),
            );
        }

        let mut content = v_flex().w_full().gap_3().child(clients);
        match config {
            Some(text) => {
                let copy_weak = weak.clone();
                let copy_text = text.clone();
                content = content
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(current.hint()),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .when(copied, |this| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .text_color(colors.success)
                                                .child(tr("已复制")),
                                        )
                                    })
                                    .child(
                                        Button::new("mcp-copy-client-config")
                                            .outline()
                                            .with_size(ui::tokens::CONTROL_SIZE)
                                            .label(tr("复制配置"))
                                            .on_click(move |_, _, cx| {
                                                let text = copy_text.clone();
                                                let _ = copy_weak.update(cx, |view, cx| {
                                                    view.copy_mcp_text(
                                                        text.clone(),
                                                        McpCopy::Config,
                                                        cx,
                                                    )
                                                });
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("mcp-client-config-code")
                            .w_full()
                            .max_h(px(300.))
                            .overflow_y_scroll()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.sidebar)
                            .p_3()
                            .font_family(mono)
                            .text_xs()
                            .child(text),
                    );
            }
            None => {
                content = content.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(match transport {
                            McpTransportChoice::Http => {
                                tr("启用并保存 HTTP 服务后生成配置。")
                            }
                            McpTransportChoice::Stdio => tr("无法生成配置。"),
                        }),
                );
            }
        }
        content.into_any_element()
    })
    .keywords(["mcp", "config", "client", "配置", "客户端"])
}

fn mcp_status_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let colors = cx.theme().colors;
        let stdio = mcp.transport == McpTransportChoice::Stdio;
        let (status_color, status_text) = if stdio {
            (colors.success, tr("可用"))
        } else if mcp.loading && mcp.status.is_none() {
            (colors.muted_foreground, tr("正在读取…"))
        } else if mcp.status.is_none() && mcp.error.is_some() {
            (colors.danger, tr("读取失败"))
        } else if mcp.status.as_ref().is_some_and(|status| status.running) {
            (colors.success, tr("运行中"))
        } else if mcp.enabled {
            (colors.warning, tr("已停止"))
        } else {
            (colors.muted_foreground, tr("未启用"))
        };
        let switch_weak = weak.clone();
        // This is a draft form control: it only takes effect after Save and
        // Apply, so a checkbox with a visible label is clearer than a switch
        // that implies an immediate toggle.
        let switch = Checkbox::new("mcp-enabled")
            .checked(mcp.enabled)
            .label(tr("启用 HTTP 服务"))
            .disabled(mcp.loading || mcp.saving)
            .with_size(gpui_kit::component::Size::Small)
            .on_click(move |checked, _, cx| {
                let _ = switch_weak.update(cx, |view, cx| {
                    view.mcp.enabled = *checked;
                    view.mcp.error = None;
                    cx.notify();
                });
            });
        let error = mcp.error.clone().or_else(|| {
            mcp.status
                .as_ref()
                .and_then(|status| status.last_error.clone())
        });
        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .when(mcp.loading && mcp.status.is_none(), |this| {
                                        this.child(
                                            Spinner::new()
                                                .with_size(gpui_kit::component::Size::Small)
                                                .color(colors.muted_foreground),
                                        )
                                    })
                                    .when(!(mcp.loading && mcp.status.is_none()), |this| {
                                        this.child(
                                            div()
                                                .w(gpui_kit::rems(0.4375))
                                                .h(gpui_kit::rems(0.4375))
                                                .rounded(px(1.))
                                                .bg(status_color),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(status_text),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(if stdio {
                                        tr("客户端按需启动本地 stdio 进程，无需开启 HTTP 服务。")
                                    } else {
                                        tr("开启后点击“保存并应用”启动本机 HTTP 服务。")
                                    }),
                            ),
                    )
                    .when(!stdio, |this| this.child(switch)),
            )
            .when_some(error.clone(), |this, error| {
                this.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.danger)
                        .child(error),
                )
            })
            .when(error.is_some(), |this| {
                this.child(
                    h_flex().w_full().justify_end().child(
                        Button::new("mcp-retry")
                            .ghost()
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .label(tr("重新读取"))
                            .on_click({
                                let weak = weak.clone();
                                move |_, window, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.mcp.error = None;
                                        view.load_mcp_status(window, cx);
                                    });
                                }
                            }),
                    ),
                )
            })
            .into_any_element()
    })
    .keywords(["mcp", "server", "服务", "启用"])
}

fn mcp_listener_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let colors = cx.theme().colors;
        let save_weak = weak.clone();
        let changed = mcp.has_settings_changes(cx);
        let mut content = v_flex()
            .w_full()
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("监听地址")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("默认只接受本机连接；0.0.0.0 或 :: 需要开启远程访问。")),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .items_end()
                    .flex_wrap()
                    .child(mcp_input_field("Host", mcp.host.clone(), 180.))
                    .child(mcp_input_field(tr("端口"), mcp.port.clone(), 90.))
                    .child(mcp_input_field(tr("路径"), mcp.path.clone(), 220.)),
            );
        if changed {
            content = content.child(
                div()
                    .text_xs()
                    .text_color(colors.warning)
                    .child(tr("有未保存的更改")),
            );
        }
        content = content.child(
            h_flex()
                .w_full()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("mcp-reload")
                        .ghost()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(tr("重新读取"))
                        .disabled(mcp.saving || mcp.loading)
                        .on_click(move |_, window, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                view.mcp.error = None;
                                view.load_mcp_status(window, cx);
                            });
                        }),
                )
                .child(
                    Button::new("mcp-save")
                        .primary()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(tr("保存并应用"))
                        .loading(mcp.saving)
                        .on_click(move |_, window, cx| {
                            let _ = save_weak.update(cx, |view, cx| {
                                view.save_mcp_settings(window, cx)
                            });
                        }),
                ),
        );
        if let Some(notice) = &mcp.notice {
            content = content.child(
                div()
                    .text_xs()
                    .text_color(colors.success)
                    .child(notice.clone()),
            );
        }
        content.into_any_element()
    })
    .keywords(["mcp", "host", "port", "path", "地址", "端口", "路径"])
}

fn mcp_remote_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let colors = cx.theme().colors;
        let mut content = v_flex()
            .w_full()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_start()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("远程访问")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(tr("远程使用明文 HTTP，令牌和查询结果会经过网络，只应在可信网络使用。")),
                            ),
                    )
                    .child(
                        Checkbox::new("mcp-remote")
                            .checked(mcp.allow_remote)
                            .label(tr("允许远程访问"))
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(move |checked, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.allow_remote = *checked;
                                    cx.notify();
                                });
                            }),
                    ),
            );
        if mcp.allow_remote {
            content = content
                .child(mcp_wide_field(
                    tr("允许的 Host（逗号分隔）"),
                    mcp.allowed_hosts.clone(),
                ))
                .child(mcp_wide_field(
                    tr("允许的 Origin（逗号分隔）"),
                    mcp.allowed_origins.clone(),
                ));
        }
        content.into_any_element()
    })
    .keywords(["mcp", "remote", "host", "origin", "远程", "白名单"])
}

fn mcp_connection_info_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let Some(status) = &mcp.status else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let endpoint = status.endpoint.clone().unwrap_or_default();
        let token = status.access_token.clone().unwrap_or_default();
        let config = mcp.client_config().unwrap_or_default();
        let copied_endpoint = mcp.copied == Some(McpCopy::Endpoint);
        let copied_token = mcp.copied == Some(McpCopy::Token);
        let copied_config = mcp.copied == Some(McpCopy::Config);
        let mut content = v_flex().w_full().gap_3().child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(tr("运行信息")),
        );
        content = content
            .child(mcp_code_row(
                "mcp-copy-endpoint",
                tr("端点"),
                endpoint.clone(),
                mono.clone(),
                copied_endpoint,
                colors,
                {
                    let weak = weak.clone();
                    let text = endpoint.clone();
                    move |_, _, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.copy_mcp_text(text.clone(), McpCopy::Endpoint, cx)
                        });
                    }
                },
            ))
            .child(mcp_code_row(
                "mcp-copy-token",
                "Bearer token",
                token.clone(),
                mono.clone(),
                copied_token,
                colors,
                {
                    let weak = weak.clone();
                    let text = token.clone();
                    move |_, _, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.copy_mcp_text(text.clone(), McpCopy::Token, cx)
                        });
                    }
                },
            ))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("客户端类型选择 HTTP；复制后粘贴到 MCP 客户端配置。")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .when(copied_config, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(colors.success)
                                        .child(tr("已复制")),
                                )
                            })
                            .child(
                                Button::new("mcp-copy-config")
                                    .outline()
                                    .with_size(ui::tokens::CONTROL_SIZE)
                                    .label(tr("复制客户端配置"))
                                    .disabled(config.is_empty())
                                    .on_click({
                                        let weak = weak.clone();
                                        let config = config.clone();
                                        move |_, _, cx| {
                                            let _ = weak.update(cx, |view, cx| {
                                                view.copy_mcp_text(config.clone(), McpCopy::Config, cx)
                                            });
                                        }
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .child(
                        Button::new("mcp-rotate-token")
                            .outline()
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .label(tr("轮换令牌"))
                            .disabled(!status.enabled)
                            .on_click({
                                let weak = weak.clone();
                                move |_, window, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.confirm_rotate_mcp_token(window, cx)
                                    });
                                }
                            }),
                    ),
            );
        content.into_any_element()
    })
    .keywords(["mcp", "endpoint", "token", "client", "端点", "令牌", "客户端"])
}

fn mcp_code_row(
    id: &'static str,
    label: impl Into<gpui_kit::SharedString>,
    value: String,
    mono: gpui_kit::SharedString,
    copied: bool,
    colors: gpui_kit::component::ThemeColor,
    on_copy: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui_kit::AnyElement {
    let label: gpui_kit::SharedString = label.into();
    h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(
            div()
                .w(gpui_kit::rems(86. / 16.))
                .flex_none()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(mono)
                .text_xs()
                .child(value),
        )
        .when(copied, |this| {
            this.child(
                div()
                    .text_xs()
                    .text_color(colors.success)
                    .child(tr("已复制")),
            )
        })
        .child(
            ui::button::icon_button(
                id,
                Icon::new(AssetIcon::Copy)
                    .with_size(px(16.))
                    .text_color(colors.muted_foreground)
                    .into_any_element(),
                colors,
                on_copy,
            )
            .omdb_tooltip(tr("复制")),
        )
        .into_any_element()
}

fn mcp_mode_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let current_mode = mcp.mode;
        let colors = cx.theme().colors;
        let menu_weak = weak.clone();
        let button = Button::new("mcp-mode")
            .outline()
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(current_mode.label())
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::app_menu(menu, cx);
                for mode in [
                    McpAccessMode::Read,
                    McpAccessMode::Write,
                    McpAccessMode::Full,
                ] {
                    let weak = menu_weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(mode.label())
                            .checked(current_mode == mode)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.mode = mode;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });
        v_flex()
            .w_full()
            .gap_2()
            .child(row(
                tr("执行权限"),
                tr("全局上限：只读只允许查询；数据读写允许普通写入；完全访问允许 DDL 和高风险操作。"),
                button.into_any_element(),
                cx,
            ))
            .child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("全局模式是上限；个别连接或数据库可能更严格。")),
            )
            .when(mcp.mode == McpAccessMode::Full, |this| {
                this.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.danger)
                        .child(tr("完全访问会允许 DDL、TRUNCATE 和无条件 UPDATE/DELETE。请只对可信客户端开启。")),
                )
            })
            .into_any_element()
    })
    .keywords(["mcp", "permission", "read", "write", "权限", "只读", "读写", "完全访问"])
}

fn mcp_visibility_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let current_visibility = mcp.visibility;
        let colors = cx.theme().colors;
        let menu_weak = weak.clone();
        let button = Button::new("mcp-visibility")
            .outline()
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(current_visibility.label())
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::app_menu(menu, cx);
                for visibility in [McpVisibility::All, McpVisibility::Selected] {
                    let weak = menu_weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(visibility.label())
                            .checked(current_visibility == visibility)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.visibility = visibility;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });
        let connections = view
            .main
            .upgrade()
            .map(|main| main.read(cx).connections.clone())
            .unwrap_or_default();
        let mut content = v_flex().w_full().gap_3().child(row(
            tr("连接范围"),
            tr("仅选中的连接会出现在 MCP 客户端里；分组可见性不能绕过这个列表。"),
            button.into_any_element(),
            cx,
        ));
        if mcp.visibility == McpVisibility::Selected {
            if mcp.selected.is_empty() {
                content = content.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.warning)
                        .child(tr("未选择连接，MCP 客户端将看不到任何连接。")),
                );
            }
            if connections.is_empty() {
                content = content.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(tr("当前没有已保存的连接。")),
                );
            } else {
                let mut list = v_flex().w_full().gap_1();
                for connection in connections {
                    let checked = mcp.selected.contains(&connection.id);
                    let weak = weak.clone();
                    let id = connection.id.clone();
                    list = list.child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                Checkbox::new(SharedString::from(format!(
                                    "mcp-connection-{}",
                                    connection.id
                                )))
                                .checked(checked)
                                .accessibility_label(connection.name.clone())
                                .with_size(gpui_kit::component::Size::Small)
                                .on_click(move |checked, _, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        if *checked {
                                            view.mcp.selected.insert(id.clone());
                                        } else {
                                            view.mcp.selected.remove(&id);
                                        }
                                        cx.notify();
                                    });
                                }),
                            )
                            .child(div().text_sm().child(connection.name))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(connection.db_type),
                            ),
                    );
                }
                content = content.child(list);
            }
        }
        content.into_any_element()
    })
    .keywords(["mcp", "connection", "scope", "连接", "范围", "白名单"])
}

fn mcp_confirm_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let switch_weak = weak.clone();
        let switch = Checkbox::new("mcp-confirm-high-risk")
            .checked(mcp.confirm_high_risk)
            .label(tr("高风险操作需要确认"))
            .with_size(gpui_kit::component::Size::Small)
            .on_click(move |checked, _, cx| {
                let _ = switch_weak.update(cx, |view, cx| {
                    view.mcp.confirm_high_risk = *checked;
                    cx.notify();
                });
            });
        row(
            tr("调用确认"),
            tr("开启后，授权范围内的高风险 SQL（DDL、无 WHERE 的写入等）会在执行前要求桌面端确认。"),
            switch.into_any_element(),
            cx,
        )
        .into_any_element()
    })
    .keywords(["mcp", "confirm", "approval", "确认", "高风险", "审批"])
}

fn mcp_query_timeout_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let current = mcp.query_timeout;
        let colors = cx.theme().colors;
        let menu_weak = weak.clone();
        let button = Button::new("mcp-query-timeout")
            .outline()
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(mcp_query_timeout_label(current))
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::app_menu(menu, cx);
                for option in MCP_QUERY_TIMEOUT_OPTIONS {
                    let weak = menu_weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(mcp_query_timeout_label(option))
                            .checked(current == option)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.query_timeout = option;
                                    // Runtime parameters take effect on change;
                                    // the permissions tab keeps its own save.
                                    view.save_mcp_policy(cx);
                                });
                            }),
                    );
                }
                menu
            });
        let mut content = v_flex().w_full().gap_2().child(row(
            tr("查询超时"),
            tr("MCP 查询的最长执行时间；跟随连接时使用连接自身的查询超时。"),
            button.into_any_element(),
            cx,
        ));
        if current == Some(0) {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.warning)
                    .child(tr("不限制会让执行缓慢或有锁的查询一直占用连接。")),
            );
        }
        content.into_any_element()
    })
    .keywords(["mcp", "timeout", "query", "超时", "查询", "限制"])
}

fn mcp_plugins_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view_ref = view.read(cx);
        let mcp = &view_ref.mcp;
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let mut content = v_flex().w_full().gap_2().child(
            h_flex()
                .w_full()
                .justify_between()
                .items_start()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(tr("插件只有在清单中声明 external_tools 后，才能把工具开放给 MCP 客户端。桌面内嵌服务会直接展开插件工具。")),
                        )
                        .when_some(mcp.plugins_error.clone(), |this, error| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(colors.danger)
                                    .child(error),
                            )
                        }),
                )
                .child(
                    Button::new("mcp-plugins-reload")
                        .ghost()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(tr("重新读取"))
                        .loading(mcp.plugins_loading)
                        .on_click({
                            let reload_weak = weak.clone();
                            move |_, _, cx| {
                                let _ = reload_weak.update(cx, |view, cx| {
                                    view.load_mcp_plugins(cx);
                                });
                            }
                        }),
                ),
        );
        let Some(plugins) = mcp.plugins.as_ref() else {
            // The page can be reached from the sidebar, which does not update
            // `SettingsView::page_ix`; first render schedules the probe.
            if !mcp.plugins_loading && mcp.plugins_error.is_none() {
                let weak = weak.clone();
                cx.spawn(async move |cx| {
                    let _ = weak.update(cx, |view, cx| view.load_mcp_plugins(cx));
                })
                .detach();
            }
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(if mcp.plugins_loading {
                        tr("正在读取插件和工具清单…")
                    } else {
                        tr("插件清单尚未载入。")
                    }),
            );
            return content.into_any_element();
        };
        if plugins.is_empty() {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("没有已安装并声明 MCP 工具的插件。")),
            );
            return content.into_any_element();
        }
        for plugin in plugins {
            let expanded = mcp.expanded_plugins.contains(&plugin.plugin_id);
            let pending = plugin
                .tools
                .iter()
                .filter(|tool| {
                    mcp_plugin_tool_exposure(tool, &plugin.grant)
                        == McpPluginExposure::PendingApproval
                })
                .count();
            let exposure_summary = format!(
                "{} / {}",
                plugin
                    .tools
                    .iter()
                    .filter(|tool| mcp_plugin_tool_exposure(tool, &plugin.grant)
                        == McpPluginExposure::Exposed)
                    .count(),
                plugin.tools.len()
            );

            let weak_expand = weak.clone();
            let expand_id = plugin.plugin_id.clone();
            let header = h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .child(
                    Button::new(SharedString::from(format!(
                        "mcp-plugin-expand-{}",
                        plugin.plugin_id
                    )))
                    .ghost()
                    .xsmall()
                    .icon(
                        Icon::new(if expanded {
                            AssetIcon::ChevronDown
                        } else {
                            AssetIcon::ChevronRight
                        })
                        .with_size(px(14.))
                        .text_color(colors.muted_foreground),
                    )
                    .on_click(move |_, _, cx| {
                        let _ = weak_expand.update(cx, |view, cx| {
                            if !view.mcp.expanded_plugins.remove(&expand_id) {
                                view.mcp.expanded_plugins.insert(expand_id.clone());
                            }
                            cx.notify();
                        });
                    }),
                )
                .child(div().text_sm().child(plugin.plugin_name.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(format!("v{}", plugin.version)),
                )
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(exposure_summary),
                )
                .when(pending > 0, |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(colors.warning)
                            .child(trf(
                                "{count} 个工具待批准",
                                &[("count", pending.to_string())],
                            )),
                    )
                })
                .child(
                    Checkbox::new(SharedString::from(format!(
                        "mcp-plugin-external-{}",
                        plugin.plugin_id
                    )))
                    .checked(plugin.grant.external)
                    .label(tr("允许外部访问"))
                    .disabled(
                        !plugin.author_allows_external
                            || mcp.plugin_saving.as_deref() == Some(&plugin.plugin_id),
                    )
                    .with_size(gpui_kit::component::Size::Small)
                    .on_click({
                        let weak = weak.clone();
                        let id = plugin.plugin_id.clone();
                        move |checked, _, cx| {
                            let on = *checked;
                            let _ = weak.update(cx, |view, cx| {
                                if let Some(card) = view
                                    .mcp
                                    .plugins
                                    .as_mut()
                                    .and_then(|plugins| plugins.iter_mut().find(|card| card.plugin_id == id))
                                {
                                    card.grant.external = on;
                                    card.dirty = true;
                                }
                                cx.notify();
                            });
                        }
                    }),
                );
            content = content.child(header);

            if !plugin.author_allows_external {
                content = content.child(
                    div()
                        .w_full()
                        .pl(px(24.))
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(tr("插件作者未声明 external_tools，无法开放给 MCP 客户端。")),
                );
            }
            if let Some(error) = &plugin.discovery_error {
                content = content.child(
                    div()
                        .w_full()
                        .pl(px(24.))
                        .text_xs()
                        .text_color(colors.danger)
                        .child(error.clone()),
                );
            }

            if !expanded {
                continue;
            }

            let weak_ceiling = weak.clone();
            let ceiling_id = plugin.plugin_id.clone();
            let ceiling = plugin.grant.ceiling;
            let ceiling_button = Button::new(SharedString::from(format!(
                "mcp-plugin-ceiling-{}",
                plugin.plugin_id
            )))
            .outline()
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(mcp_plugin_level_label(ceiling))
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::app_menu(menu, cx);
                for option in [
                    PluginMcpAccessLevel::Read,
                    PluginMcpAccessLevel::Write,
                    PluginMcpAccessLevel::Full,
                ] {
                    let weak = weak_ceiling.clone();
                    let id = ceiling_id.clone();
                    menu = menu.item(
                        PopupMenuItem::new(mcp_plugin_level_label(option))
                            .checked(ceiling == option)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    if let Some(card) = view
                                        .mcp
                                        .plugins
                                        .as_mut()
                                        .and_then(|plugins| {
                                            plugins.iter_mut().find(|card| card.plugin_id == id)
                                        })
                                    {
                                        card.grant.ceiling = option;
                                        card.dirty = true;
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let mut editor = v_flex().w_full().gap_2().pl(px(24.)).child(row(
                tr("权限上限"),
                tr("插件工具的最高执行级别；超过上限的工具不会暴露。"),
                ceiling_button.into_any_element(),
                cx,
            ));
            if !plugin.has_saved_grant && plugin.grant.external {
                editor = editor.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(tr("尚未保存授权，当前按默认只读暴露已声明的读取工具。")),
                );
            }

            let mut tools = v_flex().w_full().gap_1().pl(px(12.));
            for tool in &plugin.tools {
                let exposure = mcp_plugin_tool_exposure(tool, &plugin.grant);
                let checked = exposure == McpPluginExposure::Exposed;
                let above_ceiling = exposure == McpPluginExposure::AboveCeiling;
                let disabled = !plugin.author_allows_external
                    || !plugin.grant.external
                    || tool.access.is_none()
                    || above_ceiling;
                let exposure_color = match exposure {
                    McpPluginExposure::Exposed => colors.success,
                    McpPluginExposure::PendingApproval => colors.warning,
                    McpPluginExposure::AboveCeiling => colors.danger,
                    _ => colors.muted_foreground,
                };
                let weak_tool = weak.clone();
                let tool_id = plugin.plugin_id.clone();
                let tool_name = tool.name.clone();
                let tool_access = tool.access;
                let label = h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_xs()
                            .child(tool.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(
                                tool_access
                                    .map(mcp_plugin_level_label)
                                    .unwrap_or_else(|| tr("未声明")),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(exposure_color)
                            .child(mcp_plugin_exposure_label(exposure)),
                    )
                    .when(!tool.description.is_empty(), |this| {
                        this.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(tool.description.clone()),
                        )
                    })
                    .when(above_ceiling, |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(tr("提高权限上限后可授权")),
                        )
                    });
                tools = tools.child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(
                            Checkbox::new(SharedString::from(format!(
                                "mcp-plugin-tool-{}-{}",
                                plugin.plugin_id, tool.name
                            )))
                            .checked(checked)
                            .disabled(disabled)
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(move |checked, _, cx| {
                                let on = *checked;
                                let name = tool_name.clone();
                                let _ = weak_tool.update(cx, |view, cx| {
                                    if let Some(card) = view.mcp.plugins.as_mut().and_then(|plugins| {
                                        plugins
                                            .iter_mut()
                                            .find(|card| card.plugin_id == tool_id)
                                    }) {
                                        if on {
                                            card.grant.disabled_tools.retain(|tool| tool != &name);
                                            if let Some(access) = tool_access {
                                                if access > PluginMcpAccessLevel::Read {
                                                    card.grant
                                                        .approved_tools
                                                        .insert(name.clone(), access);
                                                }
                                            }
                                        } else if !card.grant.disabled_tools.iter().any(|tool| tool == &name) {
                                            card.grant.disabled_tools.push(name.clone());
                                        }
                                        card.dirty = true;
                                    }
                                    cx.notify();
                                });
                            }),
                        )
                        .child(label),
                );
            }
            editor = editor.child(tools);
            if plugin.tools.is_empty() && plugin.discovery_error.is_none() {
                editor = editor.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(tr("插件没有返回工具清单。")),
                );
            }

            let weak_approve = weak.clone();
            let approve_id = plugin.plugin_id.clone();
            let weak_save = weak.clone();
            let save_id = plugin.plugin_id.clone();
            let saving = mcp.plugin_saving.as_deref() == Some(&plugin.plugin_id);
            editor = editor.child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .when(plugin.dirty, |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(colors.warning)
                                .child(tr("有未保存的更改")),
                        )
                    })
                    .when(pending > 0, |this| {
                        this.child(
                            Button::new(SharedString::from(format!(
                                "mcp-plugin-approve-{}",
                                plugin.plugin_id
                            )))
                            .outline()
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .label(trf("批准 {count} 个新工具", &[("count", pending.to_string())]))
                            .disabled(saving)
                            .on_click(move |_, _, cx| {
                                let id = approve_id.clone();
                                let _ = weak_approve.update(cx, |view, cx| {
                                    view.save_mcp_plugin_grant(id, true, cx);
                                });
                            }),
                        )
                    })
                    .child(
                        Button::new(SharedString::from(format!(
                            "mcp-plugin-save-{}",
                            plugin.plugin_id
                        )))
                        .primary()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(tr("保存插件权限"))
                        .loading(saving)
                        .disabled(!plugin.dirty || !plugin.author_allows_external)
                        .on_click(move |_, _, cx| {
                            let id = save_id.clone();
                            let _ = weak_save.update(cx, |view, cx| {
                                view.save_mcp_plugin_grant(id, false, cx);
                            });
                        }),
                    ),
            );
            content = content.child(editor);
        }
        content.into_any_element()
    })
    .keywords(["mcp", "plugin", "grant", "插件", "权限", "工具", "external"])
}

fn mcp_history_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view_ref = view.read(cx);
        let mcp = &view_ref.mcp;
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let current_limit = mcp.history.as_ref().map(|history| history.limit).unwrap_or(1000);
        let menu_weak = weak.clone();
        let limit_button = Button::new("mcp-history-retention")
            .outline()
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(if current_limit == 0 {
                tr("不限制").to_string()
            } else {
                format!("{current_limit} 条")
            })
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::app_menu(menu, cx);
                for option in MCP_HISTORY_RETENTION_OPTIONS {
                    let weak = menu_weak.clone();
                    let label = if option == 0 {
                        tr("不限制").to_string()
                    } else {
                        format!("{option} 条")
                    };
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(current_limit == option)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.set_mcp_history_retention(option, cx);
                                });
                            }),
                    );
                }
                menu
            });

        let cleanup_weak = weak.clone();
        let reload_weak = weak.clone();
        let mut content = v_flex().w_full().gap_2().child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(row(
                    tr("保留条数"),
                    tr("超出保留条数的 MCP 调用记录会在服务启动或手动清理时删除。"),
                    limit_button.into_any_element(),
                    cx,
                ))
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            Button::new("mcp-history-reload")
                                .ghost()
                                .with_size(ui::tokens::CONTROL_SIZE)
                                .label(tr("刷新"))
                                .loading(mcp.history_loading)
                                .on_click(move |_, _, cx| {
                                    let _ = reload_weak.update(cx, |view, cx| {
                                        view.load_mcp_history(cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("mcp-history-cleanup")
                                .outline()
                                .with_size(ui::tokens::CONTROL_SIZE)
                                .label(tr("立即清理"))
                                .disabled(mcp.history_saving || current_limit == 0)
                                .on_click(move |_, _, cx| {
                                    let _ = cleanup_weak.update(cx, |view, cx| {
                                        view.cleanup_mcp_history(cx);
                                    });
                                }),
                        ),
                ),
        );
        if let Some(notice) = &mcp.history_notice {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.success)
                    .child(notice.clone()),
            );
        }
        if let Some(error) = &mcp.history_error {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.danger)
                    .child(error.clone()),
            );
        }
        let Some(history) = mcp.history.as_ref() else {
            if !mcp.history_loading && mcp.history_error.is_none() {
                let weak = weak.clone();
                cx.spawn(async move |cx| {
                    let _ = weak.update(cx, |view, cx| view.load_mcp_history(cx));
                })
                .detach();
            }
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(if mcp.history_loading {
                        tr("正在读取调用历史…")
                    } else {
                        tr("调用历史尚未载入。")
                    }),
            );
            return content.into_any_element();
        };
        if history.entries.is_empty() {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("还没有 MCP 调用记录。")),
            );
            return content.into_any_element();
        }
        content = content.child(
            div()
                .w_full()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(trf(
                    "共 {total} 条记录，显示最近 {shown} 条。",
                    &[
                        ("total", history.total.to_string()),
                        ("shown", history.entries.len().to_string()),
                    ],
                )),
        );
        let mut list = v_flex().w_full().gap_1();
        for entry in &history.entries {
            let success_color = if entry.success {
                colors.success
            } else {
                colors.danger
            };
            let time = entry
                .executed_at
                .replace('T', " ")
                .chars()
                .take(19)
                .collect::<String>();
            let mut line = h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .py_1()
                .child(
                    div()
                        .w(px(16.))
                        .h(px(16.))
                        .flex_none()
                        .rounded(px(8.))
                        .bg(success_color),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_xs()
                        .child(if entry.tool.is_empty() {
                            tr("MCP 调用").to_string()
                        } else {
                            entry.tool.clone()
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(format!(
                            "{}{}{}",
                            entry.connection_name,
                            if entry.database.is_empty() {
                                String::new()
                            } else {
                                format!(" · {}", entry.database)
                            },
                            if entry.target.is_empty() {
                                String::new()
                            } else {
                                format!(" · {}", entry.target)
                            }
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(format!("{} ms", entry.execution_time_ms)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(time),
                );
            if let Some(error) = &entry.error {
                line = line.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(colors.danger)
                        .child(error.clone()),
                );
            }
            list = list.child(line);
        }
        content = content.child(list);
        content.into_any_element()
    })
    .keywords(["mcp", "history", "retention", "调用", "历史", "保留", "清理"])
}

fn mcp_tools_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let colors = cx.theme().colors;
        let Some(catalog) = mcp.catalog.as_ref() else {
            let message = mcp
                .catalog_error
                .clone()
                .unwrap_or_else(|| tr("工具目录尚未载入").to_string());
            return div()
                .w_full()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(message)
                .into_any_element();
        };
        let nodes = mcp_catalog_nodes(catalog);
        let all_names = mcp_all_tool_names(&nodes);
        let total = all_names.len();
        let enabled = all_names
            .iter()
            .filter(|name| mcp.tool_allowed(name))
            .count();
        let all_checked = mcp.grants_all
            || nodes
                .iter()
                .all(|node| node.tools.iter().all(|tool| mcp.tool_allowed(&tool.name)));

        let query = mcp.tool_search.read(cx).value().trim().to_lowercase();
        let filtering = !query.is_empty();
        let display_nodes: Vec<McpToolsetNode> = if filtering {
            nodes
                .iter()
                .filter_map(|node| {
                    let tools = node
                        .tools
                        .iter()
                        .filter(|tool| {
                            tool.name.to_lowercase().contains(&query)
                                || tool.description.to_lowercase().contains(&query)
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    (!tools.is_empty()).then(|| McpToolsetNode {
                        id: node.id.clone(),
                        provider: node.provider.clone(),
                        tools,
                    })
                })
                .collect()
        } else {
            nodes.clone()
        };

        let weak_all = weak.clone();
        let all_names_all = all_names.clone();
        let mut content = v_flex().w_full().gap_2().child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .gap_1()
                        .child(Label::new(tr("工具授权")).text_sm())
                        .child(
                            div()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(trf(
                                    "已启用 {enabled}/{total} 个工具。关闭「全部工具」后，只放行下方勾选的工具。",
                                    &[
                                        ("enabled", enabled.to_string()),
                                        ("total", total.to_string()),
                                    ],
                                )),
                        ),
                )
                .child(
                    Checkbox::new("mcp-tools-all")
                        .checked(all_checked)
                        .label(tr("全部工具"))
                        .with_size(gpui_kit::component::Size::Small)
                        .on_click(move |checked, _, cx| {
                            let _ = weak_all.update(cx, |view, cx| {
                                let all = *checked;
                                view.mcp.set_all_tools_allowed(all, &all_names_all);
                                cx.notify();
                            });
                        }),
                ),
        );

        content = content.child(
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .rounded(px(6.))
                .border_1()
                .border_color(colors.border)
                .px_2()
                .py_1()
                .child(
                    Icon::new(AssetIcon::Search)
                        .with_size(px(14.))
                        .text_color(colors.muted_foreground),
                )
                .child(
                    Input::new(&mcp.tool_search)
                        .appearance(false)
                        .bordered(false)
                        .cleanable(true)
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .w_full(),
                ),
        );

        if all_checked {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("当前允许全部工具；取消「全部工具」后可逐个工具放行。")),
            );
        }
        if filtering {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(trf(
                        "找到 {count} 个匹配的工具。",
                            &[(
                                "count",
                                display_nodes
                                    .iter()
                                    .map(|node| node.tools.len())
                                    .sum::<usize>()
                                    .to_string(),
                            )],
                        )),
                );
            if display_nodes.is_empty() {
                content = content.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(tr("没有匹配的工具。")),
                );
            }
        }
        for node in &display_nodes {
                let names: Vec<String> = node.tools.iter().map(|tool| tool.name.clone()).collect();
                let enabled_count = names.iter().filter(|name| mcp.tool_allowed(name)).count();
                let all_on = enabled_count == names.len();
                let expanded = filtering || mcp.expanded_toolsets.contains(&node.id);
                let provider = mcp_provider_label(&node.provider);
                let title: gpui_kit::SharedString = if provider.is_empty() {
                    node.id.clone().into()
                } else {
                    format!("{provider} · {}", node.id).into()
                };

                let weak_set = weak.clone();
                let names_set = names.clone();
                let all_names_set = all_names.clone();
                let weak_expand = weak.clone();
                let expand_id = node.id.clone();
                let header = h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(
                        Checkbox::new(SharedString::from(format!(
                            "mcp-toolset-{}",
                            node.id
                        )))
                        .checked(all_on)
                        .with_size(gpui_kit::component::Size::Small)
                        .on_click(move |checked, _, cx| {
                            let _ = weak_set.update(cx, |view, cx| {
                                let on = *checked;
                                view.mcp
                                    .set_toolset_allowed(&names_set, on, &all_names_set);
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .items_center()
                            .child(div().text_sm().child(title))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(format!("{enabled_count}/{}", node.tools.len())),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "mcp-toolset-expand-{}",
                            node.id
                        )))
                        .ghost()
                        .xsmall()
                        .icon(
                            Icon::new(if expanded {
                                AssetIcon::ChevronDown
                            } else {
                                AssetIcon::ChevronRight
                            })
                            .with_size(px(14.))
                            .text_color(colors.muted_foreground),
                        )
                        .on_click(move |_, _, cx| {
                            let _ = weak_expand.update(cx, |view, cx| {
                                if !view.mcp.expanded_toolsets.remove(&expand_id) {
                                    view.mcp.expanded_toolsets.insert(expand_id.clone());
                                }
                                cx.notify();
                            });
                        }),
                    );
                content = content.child(header);

                if expanded {
                    let mut tools = v_flex().w_full().gap_1().pl(px(24.));
                    for tool in &node.tools {
                        let checked = mcp.tool_allowed(&tool.name);
                        let weak_tool = weak.clone();
                        let tool_name = tool.name.clone();
                        let all_names_tool = all_names.clone();
                        let label = h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .items_center()
                            .child(div().text_xs().child(tool.name.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(mcp_tool_access_label(&tool.access)),
                            )
                            .when(!tool.description.is_empty(), |this| {
                                this.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child(tool.description.clone()),
                                )
                            });
                        tools = tools.child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .child(
                                    Checkbox::new(SharedString::from(format!(
                                        "mcp-tool-{}",
                                        tool.name
                                    )))
                                    .checked(checked)
                                    .with_size(gpui_kit::component::Size::Small)
                                    .on_click(move |checked, _, cx| {
                                        let _ = weak_tool.update(cx, |view, cx| {
                                            let on = *checked;
                                            view.mcp.set_tool_allowed(
                                                &tool_name,
                                                on,
                                                &all_names_tool,
                                            );
                                            cx.notify();
                                        });
                                    }),
                                )
                                .child(label),
                        );
                    }
                    content = content.child(tools);
                }
        }
        content.into_any_element()
    })
    .keywords(["mcp", "tool", "tools", "工具", "授权", "权限"])
}

fn mcp_connections_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view_ref = view.read(cx);
        let mcp = &view_ref.mcp;
        let colors = cx.theme().colors;
        let connections = view_ref
            .main
            .upgrade()
            .map(|main| main.read(cx).connections.clone())
            .unwrap_or_default();
        let mut content = v_flex().w_full().gap_2().child(
            div()
                .w_full()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(tr("为单个连接设置更严格的执行权限和可见数据库；未设置的连接跟随全局。")),
        );
        if connections.is_empty() {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("当前没有已保存的连接。")),
            );
            return content.into_any_element();
        }
        for connection in connections {
            let policy = mcp.connection_policy(&connection.id);
            let mode = McpConnectionMode::from_policy(policy);
            let scope = policy
                .map(|policy| policy.database_scope)
                .unwrap_or(McpDatabaseScope::All);
            let allowed_databases = policy
                .map(|policy| policy.allowed_databases.clone())
                .unwrap_or_default();
            let expanded = mcp.expanded_connections.contains(&connection.id);

            let weak_expand = weak.clone();
            let expand_id = connection.id.clone();
            let header = h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .child(
                    Button::new(SharedString::from(format!(
                        "mcp-connection-expand-{}",
                        connection.id
                    )))
                    .ghost()
                    .xsmall()
                    .icon(
                        Icon::new(if expanded {
                            AssetIcon::ChevronDown
                        } else {
                            AssetIcon::ChevronRight
                        })
                        .with_size(px(14.))
                        .text_color(colors.muted_foreground),
                    )
                    .on_click(move |_, _, cx| {
                        let _ = weak_expand.update(cx, |view, cx| {
                            if !view.mcp.expanded_connections.remove(&expand_id) {
                                view.mcp.expanded_connections.insert(expand_id.clone());
                            }
                            cx.notify();
                        });
                    }),
                )
                .child(div().text_sm().child(connection.name.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(connection.db_type.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(format!("{} · {}", mode.label(), mcp_scope_label(scope))),
                );

            content = content.child(header);

            if !expanded {
                continue;
            }

            let weak_mode = weak.clone();
            let mode_id = connection.id.clone();
            let mode_button = Button::new(SharedString::from(format!(
                "mcp-connection-mode-{}",
                connection.id
            )))
            .outline()
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(mode.label())
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::app_menu(menu, cx);
                for option in [
                    McpConnectionMode::Follow,
                    McpConnectionMode::Read,
                    McpConnectionMode::Write,
                    McpConnectionMode::Full,
                ] {
                    let weak = weak_mode.clone();
                    let id = mode_id.clone();
                    menu = menu.item(
                        PopupMenuItem::new(option.label())
                            .checked(mode == option)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.set_connection_mode(&id, option);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let weak_scope = weak.clone();
            let scope_id = connection.id.clone();
            let scope_button = Button::new(SharedString::from(format!(
                "mcp-connection-scope-{}",
                connection.id
            )))
            .outline()
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(mcp_scope_label(scope))
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, window, cx| {
                let mut menu = crate::ui::menu::app_menu(menu, cx);
                for option in [
                    McpDatabaseScope::All,
                    McpDatabaseScope::Selected,
                    McpDatabaseScope::None,
                ] {
                    let weak = weak_scope.clone();
                    let id = scope_id.clone();
                    menu = menu.item(
                        PopupMenuItem::new(mcp_scope_label(option))
                            .checked(scope == option)
                            .on_click(move |_, window, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.set_connection_scope(&id, option);
                                    if option == McpDatabaseScope::Selected {
                                        view.load_mcp_databases(id.clone(), window, cx);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let mut editor = v_flex()
                .w_full()
                .gap_2()
                .pl(px(24.))
                .child(row(
                    tr("执行权限"),
                    tr("跟随全局时使用 MCP 的全局执行权限。"),
                    mode_button.into_any_element(),
                    cx,
                ))
                .child(row(
                    tr("数据库范围"),
                    tr("限制这个连接能看到的数据库。"),
                    scope_button.into_any_element(),
                    cx,
                ));

            if scope == McpDatabaseScope::Selected {
                let databases = mcp.database_lists.get(&connection.id);
                if mcp.database_loading.contains(&connection.id) {
                    editor = editor.child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("正在读取数据库列表…")),
                    );
                } else if let Some(databases) = databases {
                    if databases.is_empty() {
                        editor = editor.child(
                            div()
                                .w_full()
                                .text_xs()
                                .text_color(colors.warning)
                                .child(tr("没有可选的数据库；MCP 客户端将看不到这个连接的任何数据库。")),
                        );
                    } else {
                        let mut list = v_flex().w_full().gap_1().pl(px(12.));
                        for database in databases {
                            let checked = allowed_databases.iter().any(|name| name == database);
                            let weak = weak.clone();
                            let id = connection.id.clone();
                            let database_name = database.clone();
                            let database_mode = match mcp
                                .database_policy(&connection.id, database)
                            {
                                None => McpConnectionMode::Follow,
                                Some(policy) if policy.read_only => McpConnectionMode::Read,
                                Some(policy) if policy.allow_dangerous_sql => {
                                    McpConnectionMode::Full
                                }
                                Some(_) => McpConnectionMode::Write,
                            };
                            let mode_weak = weak.clone();
                            let mode_connection = connection.id.clone();
                            let mode_database = database.clone();
                            let mode_button = Button::new(SharedString::from(format!(
                                "mcp-database-mode-{}-{}",
                                connection.id, database
                            )))
                            .outline()
                            .xsmall()
                            .label(if database_mode == McpConnectionMode::Follow {
                                tr("跟随连接")
                            } else {
                                database_mode.label()
                            })
                            .dropdown_menu_with_anchor(
                                gpui_kit::Anchor::TopRight,
                                move |menu, _, cx| {
                                    let mut menu = crate::ui::menu::app_menu(menu, cx);
                                    for option in [
                                        McpConnectionMode::Follow,
                                        McpConnectionMode::Read,
                                        McpConnectionMode::Write,
                                        McpConnectionMode::Full,
                                    ] {
                                        let weak = mode_weak.clone();
                                        let id = mode_connection.clone();
                                        let database = mode_database.clone();
                                        let label = if option == McpConnectionMode::Follow {
                                            tr("跟随连接")
                                        } else {
                                            option.label()
                                        };
                                        menu = menu.item(
                                            PopupMenuItem::new(label)
                                                .checked(database_mode == option)
                                                .on_click(move |_, _, cx| {
                                                    let _ = weak.update(cx, |view, cx| {
                                                        view.mcp.set_database_mode(
                                                            &id, &database, option,
                                                        );
                                                        cx.notify();
                                                    });
                                                }),
                                        );
                                    }
                                    menu
                                },
                            );
                            list = list.child(
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Checkbox::new(SharedString::from(format!(
                                            "mcp-database-{}-{}",
                                            connection.id, database
                                        )))
                                        .checked(checked)
                                        .with_size(gpui_kit::component::Size::Small)
                                        .on_click(move |checked, _, cx| {
                                            let _ = weak.update(cx, |view, cx| {
                                                view.mcp.toggle_connection_database(
                                                    &id,
                                                    &database_name,
                                                    *checked,
                                                );
                                                cx.notify();
                                            });
                                        }),
                                    )
                                    .child(div().flex_1().min_w_0().text_xs().child(database.clone()))
                                    .when(checked, |this| {
                                        this.child(mode_button.into_any_element())
                                    }),
                            );
                        }
                        editor = editor.child(list);
                        if allowed_databases.is_empty() {
                            editor = editor.child(
                                div()
                                    .w_full()
                                    .text_xs()
                                    .text_color(colors.warning)
                                    .child(tr("尚未勾选数据库；MCP 客户端将看不到这个连接的任何数据库。")),
                            );
                        }
                    }
                } else {
                    editor = editor.child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("展开此连接或选择「仅所选数据库」以读取数据库列表。")),
                    );
                }
            }

            if connection.db_type.eq_ignore_ascii_case("salesforce") {
                let dml = mcp
                    .connection_policy(&connection.id)
                    .is_some_and(|policy| policy.allow_salesforce_dml);
                let read_only = mcp
                    .connection_policy(&connection.id)
                    .is_some_and(|policy| policy.read_only);
                let weak_dml = weak.clone();
                let dml_id = connection.id.clone();
                let toggle = Checkbox::new(SharedString::from(format!(
                    "mcp-connection-salesforce-dml-{}",
                    connection.id
                )))
                .checked(dml)
                .label(tr("允许 Salesforce 写入"))
                .disabled(read_only)
                .with_size(gpui_kit::component::Size::Small)
                .on_click(move |checked, _, cx| {
                    let on = *checked;
                    let _ = weak_dml.update(cx, |view, cx| {
                        let policy = view.mcp.ensure_connection_policy(&dml_id);
                        policy.allow_salesforce_dml = on;
                        cx.notify();
                    });
                });
                editor = editor.child(row(
                    tr("Salesforce 写入"),
                    tr("SOQL 读取无需额外授权；写入没有事务回滚，需要逐次确认。"),
                    toggle.into_any_element(),
                    cx,
                ));
            }

            if mode == McpConnectionMode::Full {
                editor = editor.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.danger)
                        .child(tr("完全访问会允许这个连接执行 DDL 和高风险写入。")),
                );
            }

            content = content.child(editor);
        }
        content.into_any_element()
    })
    .keywords(["mcp", "connection", "database", "scope", "连接", "数据库", "权限"])
}

fn mcp_groups_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view_ref = view.read(cx);
        let mcp = &view_ref.mcp;
        let colors = cx.theme().colors;
        let folders = view_ref
            .main
            .upgrade()
            .map(|main| main.read(cx).folders.clone())
            .unwrap_or_default();
        let mut content = v_flex().w_full().gap_2().child(
            div()
                .w_full()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(tr("侧边栏分组的执行权限会被组内连接继承；单个连接上的设置优先。")),
        );
        if folders.is_empty() {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("当前没有分组。")),
            );
            return content.into_any_element();
        }
        for folder in folders {
            let mode = match mcp.group_policy(&folder.id) {
                None => McpConnectionMode::Follow,
                Some(policy) if policy.read_only => McpConnectionMode::Read,
                Some(policy) if policy.allow_dangerous_sql => McpConnectionMode::Full,
                Some(_) => McpConnectionMode::Write,
            };
            let menu_weak = weak.clone();
            let group_id = folder.id.clone();
            let button = Button::new(SharedString::from(format!(
                "mcp-group-mode-{}",
                folder.id
            )))
            .outline()
            .with_size(ui::tokens::CONTROL_SIZE)
            .label(mode.label())
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::app_menu(menu, cx);
                for option in [
                    McpConnectionMode::Follow,
                    McpConnectionMode::Read,
                    McpConnectionMode::Write,
                    McpConnectionMode::Full,
                ] {
                    let weak = menu_weak.clone();
                    let id = group_id.clone();
                    menu = menu.item(
                        PopupMenuItem::new(option.label())
                            .checked(mode == option)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.set_group_mode(&id, option);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });
            content = content.child(row(
                folder.name.clone(),
                trf(
                    "包含 {count} 个连接。",
                    &[("count", folder.connections.len().to_string())],
                ),
                button.into_any_element(),
                cx,
            ));
        }
        content.into_any_element()
    })
    .keywords(["mcp", "group", "folder", "分组", "权限"])
}

fn mcp_policy_save_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view = view.read(cx);
        let mcp = &view.mcp;
        let colors = cx.theme().colors;
        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .when_some(mcp.notice.clone(), |this, notice| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(colors.success)
                                .child(notice),
                        )
                    })
                    .child(
                        Button::new("mcp-save-policy")
                            .primary()
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .label(tr("保存权限"))
                            .loading(mcp.policy_saving)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| view.save_mcp_policy(cx));
                            }),
                    ),
            )
            .when_some(mcp.policy_error.clone(), |this, error| {
                this.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.danger)
                        .child(error),
                )
            })
            .into_any_element()
    })
    .keywords(["mcp", "save", "permission", "权限", "保存"])
}

fn mcp_input_field(
    label: impl Into<gpui_kit::SharedString>,
    input: Entity<InputState>,
    width: f32,
) -> gpui_kit::AnyElement {
    let label: gpui_kit::SharedString = label.into();
    Field::new()
        .label(label)
        .child(
            Input::new(&input)
                .cleanable(false)
                .with_size(ui::tokens::CONTROL_SIZE)
                .w(gpui_kit::rems(width / 16.)),
        )
        .into_any_element()
}

fn mcp_wide_field(
    label: impl Into<gpui_kit::SharedString>,
    input: Entity<InputState>,
) -> gpui_kit::AnyElement {
    let label: gpui_kit::SharedString = label.into();
    Field::new()
        .label(label)
        .child(
            Input::new(&input)
                .cleanable(false)
                .with_size(ui::tokens::CONTROL_SIZE)
                .w_full(),
        )
        .into_any_element()
}
