//! Settings → MCP.
//!
//! Edits the same `McpHttpServerSettings` and `McpGlobalPolicyState` enforced by
//! `omdb-mcp`. Policy and tool edits auto-save immediately to match the rest of
//! the Settings window; HTTP listener fields show explicit Apply/Cancel actions
//! only when modified.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Duration;

use gpui_kit::component::form::Field;
use gpui_kit::component::label::Label;
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, WindowExt as _};
use gpui_kit::WeakEntity;
use omdb_core::mcp_access::{McpConfirmPolicy, McpPluginToolsMode};
use omdb_core::storage::{
    McpConnectionPolicy, McpDatabasePolicy, McpDatabaseScope, McpGlobalPolicyState,
    McpGroupPolicy, McpHttpServerSettings,
};

use super::common::connection_icon;
use super::settings::{compact_select, row, SettingsView};
use crate::mcp::{McpHttpStatus, McpStatusPayload};
use crate::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum McpAccessMode {
    Read,
    Write,
    Full,
}

impl McpAccessMode {
    const ALL: [Self; 3] = [Self::Read, Self::Write, Self::Full];

    fn label(self) -> &'static str {
        match self {
            Self::Read => tr("只读"),
            Self::Write => tr("数据读写"),
            Self::Full => tr("完全访问"),
        }
    }

    fn summary(self) -> &'static str {
        match self {
            Self::Read => tr("只允许查询、浏览结构与元数据检查，阻止一切写入与 DDL。"),
            Self::Write => {
                tr("允许常规 INSERT/UPDATE/DELETE 写入，阻止 DDL、TRUNCATE 及无条件高风险变更。")
            }
            Self::Full => tr("允许全部 SQL（含 DDL、TRUNCATE 与无条件写入），建议配合高风险确认使用。"),
        }
    }

    fn from_flags(read_only: bool, allow_dangerous_sql: bool) -> Self {
        if read_only {
            Self::Read
        } else if allow_dangerous_sql {
            Self::Full
        } else {
            Self::Write
        }
    }

    fn from_policy(policy: &McpGlobalPolicyState) -> Self {
        Self::from_flags(policy.read_only, policy.allow_dangerous_sql)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum McpVisibility {
    All,
    Selected,
}

impl McpVisibility {
    const ALL: [Self; 2] = [Self::All, Self::Selected];

    fn label(self) -> &'static str {
        match self {
            Self::All => tr("全部连接"),
            Self::Selected => tr("自定义范围"),
        }
    }
}

/// Execution override on a group, connection, or database.
/// `Follow` inherits from the parent level (`database > connection > group > global`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum McpConnectionMode {
    Follow,
    Read,
    Write,
    Full,
}

impl McpConnectionMode {
    const ALL: [Self; 4] = [Self::Follow, Self::Read, Self::Write, Self::Full];

    fn label(self) -> &'static str {
        match self {
            Self::Follow => tr("继承上级"),
            Self::Read => tr("只读"),
            Self::Write => tr("数据读写"),
            Self::Full => tr("完全访问"),
        }
    }

    fn from_connection_policy(policy: Option<&McpConnectionPolicy>) -> Self {
        match policy {
            Some(policy) if policy.execution_mode_configured => {
                Self::from_access_mode(McpAccessMode::from_flags(
                    policy.read_only,
                    policy.allow_dangerous_sql,
                ))
            }
            _ => Self::Follow,
        }
    }

    fn from_group_policy(policy: Option<&McpGroupPolicy>) -> Self {
        match policy {
            Some(policy) => Self::from_access_mode(McpAccessMode::from_flags(
                policy.read_only,
                policy.allow_dangerous_sql,
            )),
            None => Self::Follow,
        }
    }

    fn from_database_policy(policy: Option<&McpDatabasePolicy>) -> Self {
        match policy {
            Some(policy) => Self::from_access_mode(McpAccessMode::from_flags(
                policy.read_only,
                policy.allow_dangerous_sql,
            )),
            None => Self::Follow,
        }
    }

    fn from_access_mode(mode: McpAccessMode) -> Self {
        match mode {
            McpAccessMode::Read => Self::Read,
            McpAccessMode::Write => Self::Write,
            McpAccessMode::Full => Self::Full,
        }
    }

    fn to_access_mode(self) -> Option<McpAccessMode> {
        match self {
            Self::Follow => None,
            Self::Read => Some(McpAccessMode::Read),
            Self::Write => Some(McpAccessMode::Write),
            Self::Full => Some(McpAccessMode::Full),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum McpTransportChoice {
    Stdio,
    Http,
}

impl McpTransportChoice {
    const ALL: [Self; 2] = [Self::Stdio, Self::Http];

    fn label(self) -> &'static str {
        match self {
            Self::Stdio => tr("本地 stdio（推荐）"),
            Self::Http => tr("本机 HTTP 服务"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum McpClient {
    ClaudeCode,
    Codex,
    Cursor,
    VsCode,
    Windsurf,
    OpenCode,
    Antigravity,
    Trae,
    Generic,
}

impl McpClient {
    const ALL: [Self; 9] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::Cursor,
        Self::VsCode,
        Self::Windsurf,
        Self::OpenCode,
        Self::Antigravity,
        Self::Trae,
        Self::Generic,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::VsCode => "VS Code",
            Self::Windsurf => "Windsurf",
            Self::OpenCode => "OpenCode",
            Self::Antigravity => "Antigravity",
            Self::Trae => "TRAE",
            Self::Generic => tr("通用配置"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::ClaudeCode => tr("粘贴到 ~/.claude.json 或项目根目录的 .mcp.json"),
            Self::Codex => tr("粘贴到 ~/.codex/config.toml"),
            Self::Cursor => tr("粘贴到 ~/.cursor/mcp.json"),
            Self::VsCode => tr("粘贴到 .vscode/mcp.json"),
            Self::Windsurf => tr("粘贴到 ~/.codeium/windsurf/mcp_config.json"),
            Self::OpenCode => tr("粘贴到 opencode.json 的 mcp 节点"),
            Self::Antigravity => tr("粘贴到 Antigravity 的 MCP 配置文件"),
            Self::Trae => tr("粘贴到 TRAE 的 MCP 配置"),
            Self::Generic => tr("标准 MCP 客户端配置片段"),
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

fn mask_token(token: &str) -> String {
    if token.len() > 8 {
        format!("{}••••••••{}", &token[..4], &token[token.len() - 4..])
    } else if token.is_empty() {
        String::new()
    } else {
        "••••••••".to_string()
    }
}

fn toml_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("\"{value}\""))
}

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
            Some(McpToolsetNode {
                id,
                provider,
                tools,
            })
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
    token_revealed: bool,
    config_expanded: bool,
    mode: McpAccessMode,
    visibility: McpVisibility,
    selected: HashSet<String>,
    selected_groups: HashSet<String>,

    catalog: Option<serde_json::Value>,
    catalog_error: Option<String>,
    grants_all: bool,
    grants: HashSet<String>,
    confirm_high_risk: bool,
    query_timeout: Option<u64>,

    tool_search: Entity<InputState>,
    access_search: Entity<InputState>,
    access_exceptions_only: bool,

    transport: McpTransportChoice,
    client: McpClient,
    connection_policies: Vec<McpConnectionPolicy>,
    group_policies: Vec<McpGroupPolicy>,

    history_limit: Option<u32>,
    history_loading: bool,
    history_saving: bool,
    history_error: Option<String>,
    history_notice: Option<String>,

    expanded_toolsets: HashSet<String>,
    collapsed_groups: HashSet<String>,
    expanded_connections: HashSet<String>,
    database_lists: HashMap<String, Vec<String>>,
    database_loading: HashSet<String>,
    database_errors: HashMap<String, String>,

    loading: bool,
    saving: bool,
    policy_saving: bool,
    policy_save_pending: bool,
    error: Option<String>,
    policy_error: Option<String>,
    copied: Option<McpCopy>,
    copied_id: u64,
}

impl McpSettingsState {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let defaults = McpHttpServerSettings::default();
        let mut text = |value: String, placeholder: &'static str| {
            let entity = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            });
            cx.subscribe_in(
                &entity,
                window,
                |this, _, event: &gpui_kit::component::input::InputEvent, window, cx| match event {
                    gpui_kit::component::input::InputEvent::Change => cx.notify(),
                    gpui_kit::component::input::InputEvent::PressEnter { .. } => {
                        this.save_mcp_settings(window, cx);
                    }
                    _ => {}
                },
            )
            .detach();
            entity
        };
        let host = text(defaults.host.clone(), "127.0.0.1");
        let port = text(defaults.port.to_string(), "5225");
        let path = text(defaults.path.clone(), "/mcp");
        let allowed_hosts = text(String::new(), "mcp.example.com:5225");
        let allowed_origins = text(String::new(), "https://client.example.com");

        let mut search_input = |placeholder: &'static str| {
            let entity = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            cx.subscribe(
                &entity,
                |_, _, event: &gpui_kit::component::input::InputEvent, cx| {
                    if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                        cx.notify();
                    }
                },
            )
            .detach();
            entity
        };
        let tool_search = search_input(tr("搜索工具…"));
        let access_search = search_input(tr("连接或分组名称…"));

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
            token_revealed: false,
            config_expanded: false,
            mode: McpAccessMode::Read,
            visibility: McpVisibility::All,
            selected: HashSet::new(),
            selected_groups: HashSet::new(),
            catalog: None,
            catalog_error: None,
            grants_all: true,
            grants: HashSet::new(),
            confirm_high_risk: false,
            query_timeout: None,
            tool_search,
            access_search,
            access_exceptions_only: false,
            transport: McpTransportChoice::Stdio,
            client: McpClient::ClaudeCode,
            connection_policies: Vec::new(),
            group_policies: Vec::new(),
            history_limit: None,
            history_loading: false,
            history_saving: false,
            history_error: None,
            history_notice: None,
            expanded_toolsets: HashSet::new(),
            collapsed_groups: HashSet::new(),
            expanded_connections: HashSet::new(),
            database_lists: HashMap::new(),
            database_loading: HashSet::new(),
            database_errors: HashMap::new(),
            loading: false,
            saving: false,
            policy_saving: false,
            policy_save_pending: false,
            error: None,
            policy_error: None,
            copied: None,
            copied_id: 0,
        }
    }

    fn apply(
        &mut self,
        payload: McpStatusPayload,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) {
        self.settings = payload.settings.clone();
        self.status = Some(payload.status);
        self.enabled = payload.settings.enabled;
        self.allow_remote = payload.settings.allow_remote;
        if payload.settings.enabled {
            self.transport = McpTransportChoice::Http;
        }
        self.apply_policy_state(payload.policy);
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

    fn apply_policy_state(&mut self, policy: McpGlobalPolicyState) {
        self.mode = McpAccessMode::from_policy(&policy);
        self.visibility = if policy.allowed_connection_ids.is_some() {
            McpVisibility::Selected
        } else {
            McpVisibility::All
        };
        self.selected = policy
            .allowed_connection_ids
            .clone()
            .unwrap_or_default()
            .into_iter()
            .collect();
        self.selected_groups = policy.allowed_group_ids.iter().cloned().collect();
        self.grants_all = policy.allowed_tool_names.is_none();
        self.grants = policy
            .allowed_tool_names
            .clone()
            .unwrap_or_default()
            .into_iter()
            .collect();
        self.confirm_high_risk = policy.prompt_high_risk_sql
            || matches!(
                policy.call_confirmation,
                Some(McpConfirmPolicy::HighRisk | McpConfirmPolicy::Full)
            );
        self.query_timeout = policy.query_timeout_secs;
        self.connection_policies = policy.connection_policies.clone();
        self.group_policies = policy.group_policies.clone();
        self.policy = Some(policy);
    }

    fn reset_settings_draft(&mut self, window: &mut Window, cx: &mut Context<SettingsView>) {
        self.enabled = self.settings.enabled;
        self.allow_remote = self.settings.allow_remote;
        self.error = None;
        set_input(&self.host, self.settings.host.clone(), window, cx);
        set_input(&self.port, self.settings.port.to_string(), window, cx);
        set_input(&self.path, self.settings.path.clone(), window, cx);
        set_input(
            &self.allowed_hosts,
            self.settings.allowed_hosts.join(", "),
            window,
            cx,
        );
        set_input(
            &self.allowed_origins,
            self.settings.allowed_origins.join(", "),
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
        policy.allowed_group_ids = match self.visibility {
            McpVisibility::All => Vec::new(),
            McpVisibility::Selected => {
                let mut ids = self.selected_groups.iter().cloned().collect::<Vec<_>>();
                ids.sort();
                ids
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

    /// Generates client configuration templates for both local stdio and HTTP transport.
    fn mcp_client_config(&self, client: McpClient) -> Option<String> {
        let command = mcp_stdio_command();
        let data_dir = std::env::var_os("OMDB_DATA_DIR").map(|d| d.to_string_lossy().into_owned());
        match self.transport {
            McpTransportChoice::Stdio => match client {
                McpClient::Codex => {
                    let mut lines = vec![
                        "[mcp_servers.omdb]".to_string(),
                        format!("command = {}", toml_string(&command)),
                        "args = [\"--mcp-stdio\"]".to_string(),
                    ];
                    if let Some(dir) = data_dir {
                        lines.push(String::new());
                        lines.push("[mcp_servers.omdb.env]".to_string());
                        lines.push(format!("OMDB_DATA_DIR = {}", toml_string(&dir)));
                    }
                    Some(lines.join("\n"))
                }
                McpClient::OpenCode => {
                    let mut entry = serde_json::json!({
                        "type": "local",
                        "command": [command, "--mcp-stdio"],
                    });
                    if let Some(dir) = data_dir {
                        entry["environment"] = serde_json::json!({ "OMDB_DATA_DIR": dir });
                    }
                    serde_json::to_string_pretty(&serde_json::json!({ "mcp": { "omdb": entry } }))
                        .ok()
                }
                McpClient::VsCode => {
                    let mut entry = serde_json::json!({
                        "type": "stdio",
                        "command": command,
                        "args": ["--mcp-stdio"],
                    });
                    if let Some(dir) = data_dir {
                        entry["env"] = serde_json::json!({ "OMDB_DATA_DIR": dir });
                    }
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "servers": { "omdb": entry } }),
                    )
                    .ok()
                }
                _ => {
                    let mut entry = serde_json::json!({
                        "command": command,
                        "args": ["--mcp-stdio"],
                    });
                    if let Some(dir) = data_dir {
                        entry["env"] = serde_json::json!({ "OMDB_DATA_DIR": dir });
                    }
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "mcpServers": { "omdb": entry } }),
                    )
                    .ok()
                }
            },
            McpTransportChoice::Http => {
                let status = self.status.as_ref()?;
                let endpoint = status.endpoint.as_ref()?.trim();
                let token = status.access_token.as_ref()?.trim();
                if endpoint.is_empty() || token.is_empty() {
                    return None;
                }
                let bearer = format!("Bearer {token}");
                match client {
                    McpClient::Codex => Some(
                        [
                            "[mcp_servers.omdb]".to_string(),
                            format!("url = {}", toml_string(endpoint)),
                            format!(
                                "http_headers = {{ Authorization = {} }}",
                                toml_string(&bearer)
                            ),
                        ]
                        .join("\n"),
                    ),
                    McpClient::OpenCode => serde_json::to_string_pretty(&serde_json::json!({
                        "mcp": {
                            "omdb": {
                                "type": "remote",
                                "url": endpoint,
                                "headers": { "Authorization": bearer }
                            }
                        }
                    }))
                    .ok(),
                    McpClient::VsCode => serde_json::to_string_pretty(&serde_json::json!({
                        "servers": {
                            "omdb": {
                                "type": "http",
                                "url": endpoint,
                                "headers": { "Authorization": bearer }
                            }
                        }
                    }))
                    .ok(),
                    McpClient::Antigravity | McpClient::Windsurf => {
                        serde_json::to_string_pretty(&serde_json::json!({
                            "mcpServers": {
                                "omdb": {
                                    "serverUrl": endpoint,
                                    "headers": { "Authorization": bearer }
                                }
                            }
                        }))
                        .ok()
                    }
                    McpClient::Generic => serde_json::to_string_pretty(&serde_json::json!({
                        "type": "http",
                        "url": endpoint,
                        "headers": { "Authorization": bearer }
                    }))
                    .ok(),
                    McpClient::ClaudeCode | McpClient::Cursor | McpClient::Trae => {
                        serde_json::to_string_pretty(&serde_json::json!({
                            "mcpServers": {
                                "omdb": {
                                    "type": "http",
                                    "url": endpoint,
                                    "headers": { "Authorization": bearer }
                                }
                            }
                        }))
                        .ok()
                    }
                }
            }
        }
    }

    fn tool_allowed(&self, name: &str) -> bool {
        self.grants_all || self.grants.contains(name)
    }

    fn set_tool_allowed(&mut self, name: &str, enabled: bool, all_names: &[String]) {
        self.materialize_grants(all_names);
        if enabled {
            self.grants.insert(name.to_string());
        } else {
            self.grants.remove(name);
        }
        if all_names
            .iter()
            .all(|tool_name| self.grants.contains(tool_name))
        {
            self.grants_all = true;
            self.grants.clear();
        }
    }

    fn materialize_grants(&mut self, all_names: &[String]) {
        if self.grants_all {
            self.grants = all_names.iter().cloned().collect();
            self.grants_all = false;
        }
        self.grants.insert("omdb_*__*".to_string());
        let mode = self
            .policy
            .as_ref()
            .map(|policy| policy.plugin_tools_mode)
            .unwrap_or_default();
        for meta in ["omdb_plugin_list", "omdb_plugin_tools", "omdb_plugin_call"] {
            if mode != McpPluginToolsMode::Flat {
                self.grants.insert(meta.to_string());
            } else {
                self.grants.remove(meta);
            }
        }
    }

    fn set_toolset_allowed(&mut self, names: &[String], enabled: bool, all_names: &[String]) {
        self.materialize_grants(all_names);
        for name in names {
            if enabled {
                self.grants.insert(name.clone());
            } else {
                self.grants.remove(name);
            }
        }
        if all_names
            .iter()
            .all(|tool_name| self.grants.contains(tool_name))
        {
            self.grants_all = true;
            self.grants.clear();
        }
    }

    fn set_all_tools_allowed(&mut self, all: bool) {
        self.grants_all = all;
        self.grants.clear();
        if !all {
            self.grants.insert("omdb_*__*".to_string());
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

    fn prune_connection_policy(&mut self, connection_id: &str) {
        self.connection_policies.retain(|policy| {
            policy.connection_id != connection_id
                || policy.execution_mode_configured
                || policy.database_scope != McpDatabaseScope::All
                || !policy.allowed_databases.is_empty()
                || !policy.database_policies.is_empty()
                || policy.allow_salesforce_dml
        });
    }

    fn set_connection_mode(&mut self, connection_id: &str, mode: McpConnectionMode) {
        if let Some(access) = mode.to_access_mode() {
            let policy = self.ensure_connection_policy(connection_id);
            policy.read_only = access == McpAccessMode::Read;
            policy.allow_dangerous_sql = access == McpAccessMode::Full;
            policy.execution_mode_configured = true;
            policy.execution_mode_policy_version = Some(1);
            if policy.read_only {
                policy.allow_salesforce_dml = false;
            }
        } else if let Some(policy) = self
            .connection_policies
            .iter_mut()
            .find(|policy| policy.connection_id == connection_id)
        {
            policy.execution_mode_configured = false;
            policy.read_only = false;
            policy.allow_dangerous_sql = false;
        }
        self.prune_connection_policy(connection_id);
    }

    fn set_connection_scope(&mut self, connection_id: &str, scope: McpDatabaseScope) {
        if scope == McpDatabaseScope::All && self.connection_policy(connection_id).is_none() {
            return;
        }
        let policy = self.ensure_connection_policy(connection_id);
        policy.database_scope = scope;
        if scope != McpDatabaseScope::Selected {
            policy.allowed_databases.clear();
            policy.database_policies.clear();
        }
        self.prune_connection_policy(connection_id);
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
        if let Some(access) = mode.to_access_mode() {
            policy.database_policies.push(McpDatabasePolicy {
                database_name: database.to_string(),
                read_only: access == McpAccessMode::Read,
                allow_dangerous_sql: access == McpAccessMode::Full,
            });
            policy
                .database_policies
                .sort_by(|a, b| a.database_name.cmp(&b.database_name));
        }
        self.prune_connection_policy(connection_id);
    }

    fn group_policy(&self, group_id: &str) -> Option<&McpGroupPolicy> {
        self.group_policies
            .iter()
            .find(|policy| policy.group_id == group_id)
    }

    fn set_group_mode(&mut self, group_id: &str, mode: McpConnectionMode) {
        self.group_policies
            .retain(|policy| policy.group_id != group_id);
        if let Some(access) = mode.to_access_mode() {
            self.group_policies.push(McpGroupPolicy {
                group_id: group_id.to_string(),
                read_only: access == McpAccessMode::Read,
                allow_dangerous_sql: access == McpAccessMode::Full,
            });
            self.group_policies
                .sort_by(|a, b| a.group_id.cmp(&b.group_id));
        }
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
            policy
                .database_policies
                .retain(|rule| rule.database_name != database);
        }
        self.prune_connection_policy(connection_id);
    }

    fn set_salesforce_dml(&mut self, connection_id: &str, allow: bool) {
        if !allow && self.connection_policy(connection_id).is_none() {
            return;
        }
        let policy = self.ensure_connection_policy(connection_id);
        policy.allow_salesforce_dml = allow;
        self.prune_connection_policy(connection_id);
    }

    fn effective_connection_level(
        &self,
        connection_id: &str,
        group: Option<&str>,
    ) -> McpAccessMode {
        if let Some(access) =
            McpConnectionMode::from_connection_policy(self.connection_policy(connection_id))
                .to_access_mode()
        {
            return access;
        }
        if let Some(group_id) = group {
            if let Some(access) =
                McpConnectionMode::from_group_policy(self.group_policy(group_id)).to_access_mode()
            {
                return access;
            }
        }
        self.mode
    }
}

fn set_input(
    input: &Entity<InputState>,
    value: String,
    window: &mut Window,
    cx: &mut Context<SettingsView>,
) {
    input.update(cx, |state, cx| {
        if state.value() != value {
            state.set_value(value, window, cx);
        }
    });
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split([',', '\n'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

fn dropdown_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    ghost: bool,
    cx: &App,
) -> Button {
    compact_select(id, label, ghost, Some(gpui_kit::rems(8.5)), cx)
}

fn compact_dropdown_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    ghost: bool,
    cx: &App,
) -> Button {
    compact_select(id, label, ghost, None, cx)
}

fn mcp_switch(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    checked: bool,
) -> Switch {
    Switch::new(id.into())
        .accessibility_label(label.into())
        .checked(checked)
        .with_size(gpui_kit::component::Size::Small)
        .color(gpui_kit::Hsla::from(crate::theme::active().accent))
}

fn integrated_search_header(
    clear_id: &'static str,
    input: &Entity<InputState>,
    trailing: Option<gpui_kit::AnyElement>,
    view: WeakEntity<SettingsView>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::Div {
    let has_text = !input.read(cx).value().is_empty();
    let clear_input = input.clone();
    h_flex()
        .w_full()
        .h_8()
        .items_center()
        .gap_2()
        .px_2p5()
        .border_b_1()
        .border_color(colors.border)
        .child(
            div().flex_none().flex().items_center().child(
                Icon::new(AssetIcon::Search)
                    .with_size(px(13.))
                    .text_color(colors.muted_foreground),
            ),
        )
        .child(
            div().flex_1().min_w_0().child(
                Input::new(input)
                    .appearance(false)
                    .bordered(false)
                    .small()
                    .text_xs()
                    .cleanable(false),
            ),
        )
        .when(has_text, |this| {
            let weak = view.clone();
            this.child(
                Button::new(clear_id)
                    .ghost()
                    .xsmall()
                    .icon(
                        Icon::new(AssetIcon::X)
                            .with_size(px(12.))
                            .text_color(colors.muted_foreground),
                    )
                    .on_click(move |_, window, cx| {
                        clear_input.update(cx, |state, cx| {
                            state.set_value("", window, cx);
                        });
                        let _ = weak.update(cx, |_, cx| cx.notify());
                    }),
            )
        })
        .when_some(trailing, |this, trailing| {
            this.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(trailing),
            )
        })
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
                        this.load_mcp_status(window, cx);
                    }
                    Err(error) => this.mcp.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Persists the current MCP policy immediately without resetting UI expansion/filter state.
    /// Queues one trailing save if edits happen while a request is in flight.
    fn schedule_mcp_policy_save(&mut self, cx: &mut Context<Self>) {
        if self.mcp.policy_saving {
            self.mcp.policy_save_pending = true;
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
        self.mcp.policy_save_pending = false;
        self.mcp.policy_error = None;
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
                if this.mcp.policy_save_pending {
                    this.schedule_mcp_policy_save(cx);
                    return;
                }
                match result {
                    Ok(policy) => {
                        this.mcp.apply_policy_state(policy);
                        this.mcp.policy_error = None;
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
                .description(tr(
                    "旧令牌会立即失效，已连接的 MCP 客户端需要更新配置后才能继续访问。",
                ))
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

    fn load_mcp_databases(
        &mut self,
        connection_id: String,
        force_refresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mcp.database_loading.contains(&connection_id) {
            return;
        }
        if !force_refresh && self.mcp.database_lists.contains_key(&connection_id) {
            return;
        }
        self.mcp.database_loading.insert(connection_id.clone());
        self.mcp.database_errors.remove(&connection_id);
        cx.notify();
        let fetch_id = connection_id.clone();
        let task = cx
            .background_executor()
            .spawn(async move { crate::fetch_databases(&fetch_id) });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, _window, cx| {
                this.mcp.database_loading.remove(&connection_id);
                match result {
                    Ok(databases) => {
                        this.mcp.database_lists.insert(connection_id, databases);
                    }
                    Err(error) => {
                        this.mcp.database_errors.insert(connection_id, error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn load_mcp_extras_if_needed(&mut self, cx: &mut Context<Self>) {
        if self.mcp.policy.is_none() {
            return;
        }
        if self.mcp.history_limit.is_none()
            && !self.mcp.history_loading
            && self.mcp.history_error.is_none()
        {
            self.load_mcp_history(cx);
        }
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
                        let limit = value
                            .get("limit")
                            .and_then(serde_json::Value::as_u64)
                            .and_then(|limit| u32::try_from(limit).ok())
                            .unwrap_or(1000);
                        this.mcp.history_limit = Some(limit);
                        this.mcp.history_error = None;
                    }
                    Err(error) => this.mcp.history_error = Some(error),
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
        self.mcp.history_limit = Some(limit);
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
                    }
                    Err(error) => this.mcp.history_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn mcp_page(&self, view: WeakEntity<SettingsView>) -> SettingPage {
        let mut connect = SettingGroup::new()
            .title(tr("接入"))
            .item(mcp_transport_item(view.clone()))
            .item(mcp_client_config_item(view.clone()));
        if self.mcp.transport == McpTransportChoice::Http {
            connect = connect.item(mcp_http_service_item(view.clone()));
        }

        let mut page = SettingPage::new("MCP")
            .description(tr("供 AI 客户端访问已保存连接。"))
            .group(connect);

        if self.mcp.policy.is_some() {
            page = page
                .group(
                    SettingGroup::new()
                        .title(tr("权限"))
                        .item(mcp_global_policy_item(view.clone()))
                        .item(mcp_access_tree_item(view.clone())),
                )
                .group(
                    SettingGroup::new()
                        .title(tr("工具"))
                        .item(mcp_tools_item(view.clone())),
                )
                .group(
                    SettingGroup::new()
                        .title(tr("调用记录"))
                        .item(mcp_history_retention_item(view.clone()))
                        .item(mcp_history_open_item(view.clone())),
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
        let note = match current {
            McpTransportChoice::Stdio => tr("由客户端按需启动，无需保持应用运行。"),
            McpTransportChoice::Http => tr("应用运行期间提供本机 HTTP 端点，适合远程或独立客户端。"),
        };
        let control = dropdown_button("mcp-transport-select", current.label(), false, cx)
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for option in McpTransportChoice::ALL {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(option.label())
                            .checked(current == option)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.transport = option;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });
        row(tr("接入方式"), note, control.into_any_element(), cx)
    })
    .keywords(["mcp", "stdio", "http", "transport", "接入", "方式"])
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
        let copied_config = mcp.copied == Some(McpCopy::Config);
        let copied_cmd = mcp.copied == Some(McpCopy::Command);

        let client_weak = weak.clone();
        let client_menu = compact_dropdown_button("mcp-client-select", current.label(), false, cx)
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for client in McpClient::ALL {
                    let weak = client_weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(client.label())
                            .checked(current == client)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.client = client;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

        let copy_btn = {
            let copy_weak = weak.clone();
            let copy_text = config.clone();
            Button::new("mcp-copy-client-config")
                .outline()
                .small()
                .label(if copied_config {
                    tr("已复制")
                } else {
                    tr("复制配置")
                })
                .disabled(copy_text.is_none())
                .on_click(move |_, _, cx| {
                    if let Some(text) = copy_text.clone() {
                        let _ = copy_weak.update(cx, |view, cx| {
                            view.copy_mcp_text(text, McpCopy::Config, cx)
                        });
                    }
                })
        };

        let controls = h_flex()
            .gap_2()
            .items_center()
            .child(client_menu)
            .child(copy_btn)
            .into_any_element();

        let description = if config.is_some() {
            current.hint()
        } else if transport == McpTransportChoice::Http {
            tr("开启本机 HTTP 服务后自动生成配置。")
        } else {
            current.hint()
        };

        let mut content = v_flex()
            .w_full()
            .gap_2()
            .child(row(tr("客户端配置"), description, controls, cx));

        if config.is_some() || transport == McpTransportChoice::Stdio {
            let toggle_weak = weak.clone();
            let cmd_weak = weak.clone();
            let expanded = mcp.config_expanded;
            let bar = h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_2()
                .child(if config.is_some() {
                    Button::new("mcp-toggle-config-code")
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
                        .label(if expanded {
                            tr("收起配置")
                        } else {
                            tr("查看配置")
                        })
                        .on_click(move |_, _, cx| {
                            let _ = toggle_weak.update(cx, |view, cx| {
                                view.mcp.config_expanded = !view.mcp.config_expanded;
                                cx.notify();
                            });
                        })
                        .into_any_element()
                } else {
                    div().into_any_element()
                })
                .when(transport == McpTransportChoice::Stdio, |this| {
                    this.child(
                        Button::new("mcp-copy-stdio-command")
                            .ghost()
                            .xsmall()
                            .label(if copied_cmd {
                                tr("已复制")
                            } else {
                                tr("复制命令路径")
                            })
                            .on_click(move |_, _, cx| {
                                let cmd = mcp_stdio_command();
                                let _ = cmd_weak.update(cx, |view, cx| {
                                    view.copy_mcp_text(cmd, McpCopy::Command, cx)
                                });
                            }),
                    )
                });
            content = content.child(bar);
        }

        if mcp.config_expanded {
            if let Some(text) = config {
                content = content.child(
                    div()
                        .id("mcp-client-config-code")
                        .w_full()
                        .max_h(px(240.))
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
                if transport == McpTransportChoice::Stdio {
                    if let Some(dir) = std::env::var_os("OMDB_DATA_DIR") {
                        content = content.child(
                            div()
                                .w_full()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(format!("OMDB_DATA_DIR={}", dir.to_string_lossy())),
                        );
                    }
                }
            }
        }

        content.into_any_element()
    })
    .keywords([
        "mcp", "config", "client", "codex", "cursor", "vscode", "配置", "客户端",
    ])
}

fn mcp_http_service_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view_ref = view.read(cx);
        let mcp = &view_ref.mcp;
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;

        let (status_color, status_text) = if mcp.loading && mcp.status.is_none() {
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
        let running = mcp.status.as_ref().is_some_and(|status| status.running);
        let show_listener = mcp.enabled || mcp.settings.enabled || running;
        let changed = mcp.has_settings_changes(cx);
        let error = mcp.error.clone().or_else(|| {
            mcp.status
                .as_ref()
                .and_then(|status| status.last_error.clone())
        });

        let enable_weak = weak.clone();
        let enable_switch = mcp_switch("mcp-http-enabled", "Enable HTTP service", mcp.enabled)
            .disabled(mcp.loading || mcp.saving)
            .on_change(move |checked, window, cx| {
                let on = *checked;
                let _ = enable_weak.update(cx, |view, cx| {
                    view.mcp.enabled = on;
                    view.mcp.error = None;
                    view.save_mcp_settings(window, cx);
                });
            });

        let status_indicator = h_flex()
            .gap_1p5()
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
                        .w(px(7.))
                        .h(px(7.))
                        .rounded(px(4.))
                        .bg(status_color),
                )
            })
            .child(div().text_xs().text_color(status_color).child(status_text));

        let mut content = v_flex().w_full().gap_3().child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(Label::new(tr("启用 HTTP 服务")).text_sm())
                                .child(status_indicator),
                        )
                        .child(
                            div()
                                .w_full()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(tr("默认仅监听本机回环地址。")),
                        ),
                )
                .child(div().flex_none().child(enable_switch)),
        );

        if show_listener {
            let remote_weak = weak.clone();
            let remote_switch = mcp_switch("mcp-http-remote", "Allow remote access", mcp.allow_remote)
                .disabled(mcp.saving)
                .on_change(move |checked, window, cx| {
                    let on = *checked;
                    let _ = remote_weak.update(cx, |view, cx| {
                        view.mcp.allow_remote = on;
                        view.mcp.error = None;
                        if !on && view.mcp.settings.allow_remote {
                            view.save_mcp_settings(window, cx);
                        } else {
                            cx.notify();
                        }
                    });
                });

            content = content
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_end()
                        .child(mcp_flex_field("Host", mcp.host.clone()))
                        .child(mcp_input_field(tr("端口"), mcp.port.clone(), 88.))
                        .child(mcp_flex_field(tr("路径"), mcp.path.clone())),
                )
                .child(row(
                    tr("允许远程访问"),
                    tr("绑定非回环地址时，需填写下方白名单。"),
                    remote_switch.into_any_element(),
                    cx,
                ));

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
        }

        if let Some(err) = error.clone() {
            content = content.child(div().w_full().text_xs().text_color(colors.danger).child(err));
        }

        if changed || (error.is_some() && !changed) {
            let reset_weak = weak.clone();
            let save_weak = weak.clone();
            let reload_weak = weak.clone();
            content = content.child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .when(changed, |this| {
                        this.child(
                            Button::new("mcp-settings-reset")
                                .ghost()
                                .with_size(ui::tokens::CONTROL_SIZE)
                                .label(tr("取消"))
                                .disabled(mcp.saving || mcp.loading)
                                .on_click(move |_, window, cx| {
                                    let _ = reset_weak.update(cx, |view, cx| {
                                        view.mcp.reset_settings_draft(window, cx);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("mcp-save")
                                .primary()
                                .with_size(ui::tokens::CONTROL_SIZE)
                                .label(tr("应用更改"))
                                .loading(mcp.saving)
                                .on_click(move |_, window, cx| {
                                    let _ = save_weak.update(cx, |view, cx| {
                                        view.save_mcp_settings(window, cx)
                                    });
                                }),
                        )
                    })
                    .when(error.is_some() && !changed, |this| {
                        this.child(
                            Button::new("mcp-reload")
                                .outline()
                                .with_size(ui::tokens::CONTROL_SIZE)
                                .label(tr("重新读取"))
                                .disabled(mcp.saving || mcp.loading)
                                .on_click(move |_, window, cx| {
                                    let _ = reload_weak.update(cx, |view, cx| {
                                        view.mcp.error = None;
                                        view.load_mcp_status(window, cx);
                                    });
                                }),
                        )
                    }),
            );
        }

        if running {
            if let Some(status) = &mcp.status {
                let endpoint = status.endpoint.clone().unwrap_or_default();
                let token = status.access_token.clone().unwrap_or_default();
                let displayed_token = if mcp.token_revealed {
                    token.clone()
                } else {
                    mask_token(&token)
                };
                let copied_endpoint = mcp.copied == Some(McpCopy::Endpoint);
                let copied_token = mcp.copied == Some(McpCopy::Token);
                let endpoint_weak = weak.clone();
                let reveal_weak = weak.clone();
                let copy_token_weak = weak.clone();
                let copy_token_val = token.clone();
                let rotate_weak = weak.clone();

                content = content
                    .child(div().w_full().h(px(1.)).bg(colors.border))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .w(gpui_kit::rems(5.25))
                                    .flex_none()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(tr("端点")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(mono.clone())
                                    .text_xs()
                                    .child(endpoint.clone()),
                            )
                            .when(copied_endpoint, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(colors.success)
                                        .child(tr("已复制")),
                                )
                            })
                            .child(
                                ui::button::icon_button(
                                    "mcp-copy-endpoint",
                                    Icon::new(AssetIcon::Copy)
                                        .with_size(px(15.))
                                        .text_color(colors.muted_foreground)
                                        .into_any_element(),
                                    colors,
                                    move |_, _, cx| {
                                        let _ = endpoint_weak.update(cx, |view, cx| {
                                            view.copy_mcp_text(
                                                endpoint.clone(),
                                                McpCopy::Endpoint,
                                                cx,
                                            )
                                        });
                                    },
                                )
                                .omdb_tooltip(tr("复制")),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .w(gpui_kit::rems(5.25))
                                    .flex_none()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child("Token"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(mono)
                                    .text_xs()
                                    .child(displayed_token),
                            )
                            .when(copied_token, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(colors.success)
                                        .child(tr("已复制")),
                                )
                            })
                            .child(
                                ui::button::icon_button(
                                    "mcp-toggle-token-visibility",
                                    crate::ui::icons::lucide(
                                        if mcp.token_revealed {
                                            icondata_lu::LuEyeOff
                                        } else {
                                            icondata_lu::LuEye
                                        },
                                        15.,
                                    )
                                    .text_color(colors.muted_foreground)
                                    .into_any_element(),
                                    colors,
                                    move |_, _, cx| {
                                        let _ = reveal_weak.update(cx, |view, cx| {
                                            view.mcp.token_revealed = !view.mcp.token_revealed;
                                            cx.notify();
                                        });
                                    },
                                )
                                .omdb_tooltip(if mcp.token_revealed {
                                    tr("隐藏令牌")
                                } else {
                                    tr("显示令牌")
                                }),
                            )
                            .child(
                                ui::button::icon_button(
                                    "mcp-copy-token",
                                    Icon::new(AssetIcon::Copy)
                                        .with_size(px(15.))
                                        .text_color(colors.muted_foreground)
                                        .into_any_element(),
                                    colors,
                                    move |_, _, cx| {
                                        let _ = copy_token_weak.update(cx, |view, cx| {
                                            view.copy_mcp_text(
                                                copy_token_val.clone(),
                                                McpCopy::Token,
                                                cx,
                                            )
                                        });
                                    },
                                )
                                .omdb_tooltip(tr("复制")),
                            )
                            .child(
                                Button::new("mcp-rotate-token")
                                    .outline()
                                    .xsmall()
                                    .label(tr("轮换…"))
                                    .disabled(!status.enabled)
                                    .on_click(move |_, window, cx| {
                                        let _ = rotate_weak.update(cx, |view, cx| {
                                            view.confirm_rotate_mcp_token(window, cx)
                                        });
                                    }),
                            ),
                    );
            }
        }

        content.into_any_element()
    })
    .keywords([
        "mcp", "server", "http", "endpoint", "token", "服务", "端点", "令牌",
    ])
}

fn mcp_global_policy_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view_ref = view.read(cx);
        let mcp = &view_ref.mcp;
        let colors = cx.theme().colors;
        let current_mode = mcp.mode;
        let current_timeout = mcp.query_timeout;

        let mode_weak = weak.clone();
        let mode_btn = dropdown_button("mcp-global-mode-select", current_mode.label(), false, cx)
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for mode in McpAccessMode::ALL {
                    let weak = mode_weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(mode.label())
                            .checked(current_mode == mode)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.mode = mode;
                                    view.schedule_mcp_policy_save(cx);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

        let confirm_weak = weak.clone();
        let confirm_switch = mcp_switch("mcp-confirm-high-risk", "Confirm high risk operations", mcp.confirm_high_risk)
            .on_change(move |checked, _, cx| {
                let on = *checked;
                let _ = confirm_weak.update(cx, |view, cx| {
                    view.mcp.confirm_high_risk = on;
                    view.schedule_mcp_policy_save(cx);
                    cx.notify();
                });
            });

        let timeout_weak = weak.clone();
        let timeout_btn =
            dropdown_button(
                "mcp-query-timeout",
                mcp_query_timeout_label(current_timeout),
                false,
                cx,
            )
                .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                    let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                    for option in MCP_QUERY_TIMEOUT_OPTIONS {
                        let weak = timeout_weak.clone();
                        menu = menu.item(
                            PopupMenuItem::new(mcp_query_timeout_label(option))
                                .checked(current_timeout == option)
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.mcp.query_timeout = option;
                                        view.schedule_mcp_policy_save(cx);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                });

        let mut content = v_flex()
            .w_full()
            .gap_3()
            .child(row(
                tr("默认访问级别"),
                current_mode.summary(),
                mode_btn.into_any_element(),
                cx,
            ))
            .when(current_mode == McpAccessMode::Full, |this| {
                this.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.danger)
                        .child(tr(
                            "完全访问会允许 DDL、TRUNCATE 和无条件 UPDATE/DELETE，请仅对受信任的客户端或开发环境使用。",
                        )),
                )
            })
            .child(row(
                tr("高风险操作确认"),
                tr("DDL、TRUNCATE 或无条件写入前弹出桌面确认窗口。"),
                confirm_switch.into_any_element(),
                cx,
            ))
            .child(row(
                tr("查询超时"),
                tr("MCP 查询的最长等待时间。"),
                timeout_btn.into_any_element(),
                cx,
            ))
            .when(current_timeout == Some(0), |this| {
                this.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.warning)
                        .child(tr("不限制会让执行缓慢或持锁的查询持续占用连接。")),
                )
            });

        if let Some(error) = &mcp.policy_error {
            content = content.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.danger)
                    .child(error.clone()),
            );
        }
        content.into_any_element()
    })
    .keywords([
        "mcp", "policy", "global", "read", "write", "confirm", "timeout", "全局", "权限", "确认",
        "超时",
    ])
}

fn mcp_access_tree_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let view_ref = view.read(cx);
        let mcp = &view_ref.mcp;
        let colors = cx.theme().colors;

        let (folders, connections) = view_ref
            .main
            .upgrade()
            .map(|main| {
                let state = main.read(cx);
                (state.folders.clone(), state.connections.clone())
            })
            .unwrap_or_default();

        let conn_by_id: HashMap<String, &Connection> =
            connections.iter().map(|c| (c.id.clone(), c)).collect();
        let custom_scope = mcp.visibility == McpVisibility::Selected;

        let mut seen_connections: HashSet<String> = HashSet::new();
        let mut folder_entries: Vec<(SidebarFolder, Vec<&Connection>)> =
            Vec::with_capacity(folders.len());
        let mut visible_count = 0usize;
        for folder in folders {
            let mut members = Vec::new();
            let group_selected = mcp.selected_groups.contains(&folder.id);
            for cid in &folder.connections {
                if seen_connections.insert(cid.clone()) {
                    if let Some(conn) = conn_by_id.get(cid).copied() {
                        if !custom_scope || group_selected || mcp.selected.contains(&conn.id) {
                            visible_count += 1;
                        }
                        members.push(conn);
                    }
                }
            }
            folder_entries.push((folder, members));
        }
        let mut ungrouped: Vec<&Connection> = Vec::new();
        for conn in &connections {
            if seen_connections.insert(conn.id.clone()) {
                if !custom_scope || mcp.selected.contains(&conn.id) {
                    visible_count += 1;
                }
                ungrouped.push(conn);
            }
        }
        let total_count = connections.len();
        let rules_count = mcp.group_policies.len()
            + mcp
                .connection_policies
                .iter()
                .filter(|rule| {
                    rule.execution_mode_configured
                        || rule.database_scope != McpDatabaseScope::All
                        || rule.allow_salesforce_dml
                        || !rule.database_policies.is_empty()
                })
                .count();

        let vis_weak = weak.clone();
        let current_vis = mcp.visibility;
        let vis_btn = dropdown_button("mcp-visibility-select", current_vis.label(), false, cx)
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for option in McpVisibility::ALL {
                    let weak = vis_weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(option.label())
                            .checked(current_vis == option)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.visibility = option;
                                    view.schedule_mcp_policy_save(cx);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

        let query = mcp.access_search.read(cx).value().trim().to_lowercase();
        let exceptions_only = mcp.access_exceptions_only;
        let exc_weak = weak.clone();

        let summary_text = trf(
            "可见 {visible} / {total} · {rules} 项例外",
            &[
                ("visible", visible_count.to_string()),
                ("total", total_count.to_string()),
                ("rules", rules_count.to_string()),
            ],
        );

        let mut content = v_flex()
            .w_full()
            .gap_3()
            .child(row(
                tr("可访问连接"),
                summary_text,
                vis_btn.into_any_element(),
                cx,
            ))
            .when(custom_scope && visible_count == 0 && total_count > 0, |this| {
                this.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.warning)
                        .child(tr("自定义模式下未勾选连接，客户端将看不到任何连接。")),
                )
            });

        if connections.is_empty() && folder_entries.is_empty() {
            return content
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(tr("当前没有已保存的连接。")),
                )
                .into_any_element();
        }

        let conn_has_exception = |conn_id: &str| {
            mcp.connection_policy(conn_id).is_some_and(|rule| {
                rule.execution_mode_configured
                    || rule.database_scope != McpDatabaseScope::All
                    || rule.allow_salesforce_dml
                    || !rule.database_policies.is_empty()
            })
        };
        let conn_matches_query = |conn: &Connection| {
            query.is_empty()
                || conn.name.to_lowercase().contains(&query)
                || conn.db_type.to_lowercase().contains(&query)
        };

        let mut rows: Vec<gpui_kit::AnyElement> = Vec::new();
        for (folder, members) in &folder_entries {
            let group_has_exc = mcp.group_policy(&folder.id).is_some();
            let group_matches_query =
                query.is_empty() || folder.name.to_lowercase().contains(&query);
            let matching_members: Vec<&Connection> = members
                .iter()
                .copied()
                .filter(|conn| {
                    (!exceptions_only || conn_has_exception(&conn.id))
                        && (group_matches_query || conn_matches_query(conn))
                })
                .collect();
            if exceptions_only && !group_has_exc && matching_members.is_empty() {
                continue;
            }
            if !query.is_empty() && !group_matches_query && matching_members.is_empty() {
                continue;
            }
            let group_expanded = !query.is_empty()
                || exceptions_only
                || !mcp.collapsed_groups.contains(&folder.id);
            let group_selected = mcp.selected_groups.contains(&folder.id);
            let group_mode = McpConnectionMode::from_group_policy(mcp.group_policy(&folder.id));

            let weak_toggle = weak.clone();
            let toggle_gid = folder.id.clone();
            let weak_vis = weak.clone();
            let vis_gid = folder.id.clone();
            let weak_mode = weak.clone();
            let mode_gid = folder.id.clone();

            let group_mode_label = if group_mode == McpConnectionMode::Follow {
                tr("跟随全局")
            } else {
                group_mode.label()
            };
            let group_mode_btn = compact_dropdown_button(
                format!("mcp-tree-group-mode-{}", folder.id),
                group_mode_label,
                group_mode == McpConnectionMode::Follow,
                cx,
            )
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for option in McpConnectionMode::ALL {
                    let weak = weak_mode.clone();
                    let id = mode_gid.clone();
                    let label = if option == McpConnectionMode::Follow {
                        tr("跟随全局")
                    } else {
                        option.label()
                    };
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(group_mode == option)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |view, cx| {
                                    view.mcp.set_group_mode(&id, option);
                                    view.schedule_mcp_policy_save(cx);
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let group_row = h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .px_2()
                .py_1p5()
                .bg(colors.sidebar)
                .child(
                    Button::new(SharedString::from(format!(
                        "mcp-tree-group-expand-{}",
                        folder.id
                    )))
                    .ghost()
                    .xsmall()
                    .icon(
                        Icon::new(if group_expanded {
                            AssetIcon::ChevronDown
                        } else {
                            AssetIcon::ChevronRight
                        })
                        .with_size(px(14.))
                        .text_color(colors.muted_foreground),
                    )
                    .on_click(move |_, _, cx| {
                        let _ = weak_toggle.update(cx, |view, cx| {
                            if !view.mcp.collapsed_groups.remove(&toggle_gid) {
                                view.mcp.collapsed_groups.insert(toggle_gid.clone());
                            }
                            cx.notify();
                        });
                    }),
                )
                .when(custom_scope, |this| {
                    this.child(
                        Checkbox::new(SharedString::from(format!(
                            "mcp-tree-group-vis-{}",
                            folder.id
                        )))
                        .checked(group_selected)
                        .with_size(gpui_kit::component::Size::Small)
                        .on_click(move |checked, _, cx| {
                            let on = *checked;
                            let _ = weak_vis.update(cx, |view, cx| {
                                if on {
                                    view.mcp.selected_groups.insert(vis_gid.clone());
                                } else {
                                    view.mcp.selected_groups.remove(&vis_gid);
                                }
                                view.schedule_mcp_policy_save(cx);
                                cx.notify();
                            });
                        }),
                    )
                })
                .child(
                    Icon::new(if group_expanded {
                        AssetIcon::FolderOpen
                    } else {
                        AssetIcon::Folder
                    })
                    .with_size(px(14.))
                    .text_color(colors.muted_foreground),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(folder.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(format!("({})", members.len())),
                )
                .child(div().flex_none().child(group_mode_btn));
            rows.push(group_row.into_any_element());

            if group_expanded {
                let members_to_render: Vec<&Connection> =
                    if group_matches_query && !exceptions_only {
                        members.iter().copied().collect()
                    } else {
                        matching_members
                    };
                for conn in members_to_render {
                    rows.push(render_access_connection_row(
                        conn,
                        Some(&folder.id),
                        18.0,
                        mcp,
                        weak.clone(),
                        colors,
                        cx,
                    ));
                }
            }
        }

        for conn in ungrouped {
            if exceptions_only && !conn_has_exception(&conn.id) {
                continue;
            }
            if !conn_matches_query(conn) {
                continue;
            }
            rows.push(render_access_connection_row(
                conn,
                None,
                0.0,
                mcp,
                weak.clone(),
                colors,
                cx,
            ));
        }

        let mut card = v_flex()
            .w_full()
            .rounded(px(6.))
            .border_1()
            .border_color(colors.border)
            .overflow_hidden()
            .child(integrated_search_header(
                "mcp-access-search-clear",
                &mcp.access_search,
                Some(
                    Button::new("mcp-access-exceptions-only")
                        .xsmall()
                        .label(tr("仅看例外"))
                        .when(exceptions_only, |btn| {
                            btn.outline()
                                .icon(Icon::new(AssetIcon::Check).with_size(px(12.)))
                        })
                        .when(!exceptions_only, |btn| btn.ghost())
                        .on_click(move |_, _, cx| {
                            let _ = exc_weak.update(cx, |view, cx| {
                                view.mcp.access_exceptions_only = !view.mcp.access_exceptions_only;
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                ),
                weak.clone(),
                colors,
                cx,
            ));

        if rows.is_empty() {
            card = card.child(
                div()
                    .w_full()
                    .px_3()
                    .py_3()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("没有匹配的分组或连接规则。")),
            );
        } else {
            let count = rows.len();
            for (ix, item) in rows.into_iter().enumerate() {
                let row_box = div()
                    .w_full()
                    .when(ix + 1 < count, |this| {
                        this.border_b_1().border_color(colors.border)
                    })
                    .child(item);
                card = card.child(row_box);
            }
        }
        content = content.child(card);

        content = content.child(
            div()
                .w_full()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(tr("继承规则：数据库 > 连接 > 分组 > 全局。")),
        );

        content.into_any_element()
    })
    .keywords([
        "mcp",
        "connection",
        "group",
        "folder",
        "database",
        "tree",
        "scope",
        "连接",
        "分组",
        "数据库",
        "范围",
        "权限",
    ])
}

fn render_access_connection_row(
    conn: &Connection,
    group_id: Option<&str>,
    indent: f32,
    mcp: &McpSettingsState,
    weak: WeakEntity<SettingsView>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::AnyElement {
    let custom_scope = mcp.visibility == McpVisibility::Selected;
    let covered_by_group = group_id.is_some_and(|gid| mcp.selected_groups.contains(gid));
    let directly_selected = mcp.selected.contains(&conn.id);
    let visible = !custom_scope || covered_by_group || directly_selected;

    let policy = mcp.connection_policy(&conn.id);
    let mode = McpConnectionMode::from_connection_policy(policy);
    let scope = policy
        .map(|policy| policy.database_scope)
        .unwrap_or(McpDatabaseScope::All);
    let effective = mcp.effective_connection_level(&conn.id, group_id);
    let expanded = mcp.expanded_connections.contains(&conn.id);
    let spec = connection_type_for_config(&conn.full_config());

    let mut note_parts: Vec<String> = Vec::new();
    if custom_scope && !visible {
        note_parts.push(tr("已隐藏").to_string());
    } else if custom_scope && covered_by_group {
        note_parts.push(tr("随分组").to_string());
    }
    match scope {
        McpDatabaseScope::All => {}
        McpDatabaseScope::Selected => {
            let db_count = policy.map_or(0, |p| p.allowed_databases.len());
            note_parts.push(trf("限 {count} 库", &[("count", db_count.to_string())]));
        }
        McpDatabaseScope::None => note_parts.push(tr("不可访问").to_string()),
    }
    if policy.is_some_and(|p| p.allow_salesforce_dml) {
        note_parts.push("DML".to_string());
    }

    let weak_expand = weak.clone();
    let expand_id = conn.id.clone();
    let weak_vis = weak.clone();
    let vis_id = conn.id.clone();
    let weak_mode = weak.clone();
    let mode_id = conn.id.clone();

    let mode_btn = compact_dropdown_button(
        format!("mcp-tree-conn-mode-{}", conn.id),
        mode.label(),
        mode == McpConnectionMode::Follow,
        cx,
    )
    .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
        let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
        for option in McpConnectionMode::ALL {
            let weak = weak_mode.clone();
            let id = mode_id.clone();
            menu = menu.item(
                PopupMenuItem::new(option.label())
                    .checked(mode == option)
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.mcp.set_connection_mode(&id, option);
                            view.schedule_mcp_policy_save(cx);
                            cx.notify();
                        });
                    }),
            );
        }
        menu
    });

    let header = h_flex()
        .w_full()
        .items_center()
        .gap_2()
        .pl(px(indent + 8.))
        .pr_2()
        .py_1p5()
        .when(custom_scope, |this| {
            this.child(
                Checkbox::new(SharedString::from(format!(
                    "mcp-tree-conn-vis-{}",
                    conn.id
                )))
                .checked(visible)
                .disabled(covered_by_group)
                .with_size(gpui_kit::component::Size::Small)
                .on_click(move |checked, _, cx| {
                    let on = *checked;
                    let _ = weak_vis.update(cx, |view, cx| {
                        if on {
                            view.mcp.selected.insert(vis_id.clone());
                        } else {
                            view.mcp.selected.remove(&vis_id);
                        }
                        view.schedule_mcp_policy_save(cx);
                        cx.notify();
                    });
                }),
            )
        })
        .child(connection_icon(spec.icon, visible, colors.muted_foreground))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .when(!visible, |this| this.text_color(colors.muted_foreground))
                .child(conn.name.clone()),
        )
        .when(!note_parts.is_empty(), |this| {
            this.child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(note_parts.join(" · ")),
            )
        })
        .child(div().flex_none().child(mode_btn))
        .child(
            Button::new(SharedString::from(format!(
                "mcp-tree-conn-expand-{}",
                conn.id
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
        );

    let mut node = v_flex().w_full().child(header);
    if !expanded {
        return node.into_any_element();
    }

    let allowed_databases = policy
        .map(|policy| policy.allowed_databases.clone())
        .unwrap_or_default();
    let weak_scope = weak.clone();
    let scope_id = conn.id.clone();
    let scope_btn = compact_dropdown_button(
        format!("mcp-tree-conn-scope-{}", conn.id),
        mcp_scope_label(scope),
        false,
        cx,
    )
    .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
        let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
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
                            view.schedule_mcp_policy_save(cx);
                            if option == McpDatabaseScope::Selected {
                                view.load_mcp_databases(id.clone(), false, window, cx);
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
        .pl(px(indent + 32.))
        .pr_3()
        .py_2p5()
        .border_t_1()
        .border_color(colors.border)
        .bg(colors.sidebar)
        .child(row(
            tr("数据库范围"),
            tr("限制该连接允许 MCP 访问的数据库列表。"),
            h_flex()
                .gap_2()
                .items_center()
                .when(scope == McpDatabaseScope::Selected, |this| {
                    let weak_load = weak.clone();
                    let load_id = conn.id.clone();
                    let loading_db = mcp.database_loading.contains(&conn.id);
                    this.child(
                        Button::new(SharedString::from(format!(
                            "mcp-tree-db-refresh-{}",
                            conn.id
                        )))
                        .ghost()
                        .xsmall()
                        .label(tr("读取数据库"))
                        .loading(loading_db)
                        .on_click(move |_, window, cx| {
                            let _ = weak_load.update(cx, |view, cx| {
                                view.load_mcp_databases(load_id.clone(), true, window, cx);
                            });
                        }),
                    )
                })
                .child(scope_btn)
                .into_any_element(),
            cx,
        ));

    if scope == McpDatabaseScope::Selected {
        if let Some(err) = mcp.database_errors.get(&conn.id) {
            editor = editor.child(div().text_xs().text_color(colors.danger).child(err.clone()));
        }
        let mut known: BTreeSet<String> = BTreeSet::new();
        if let Some(fetched) = mcp.database_lists.get(&conn.id) {
            known.extend(fetched.iter().cloned());
        }
        for db in &allowed_databases {
            known.insert(db.clone());
        }
        if let Some(p) = policy {
            for rule in &p.database_policies {
                known.insert(rule.database_name.clone());
            }
        }
        if mcp.database_loading.contains(&conn.id) && known.is_empty() {
            editor = editor.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("正在读取数据库列表…")),
            );
        } else if known.is_empty() {
            editor = editor.child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(colors.warning)
                    .child(tr("点击右侧“读取数据库”以选择允许访问的数据库；未选任何数据库时对客户端不可见。")),
            );
        } else {
            let mut list = v_flex().w_full().gap_1().pl_2();
            for database in known {
                let checked = allowed_databases.iter().any(|name| name == &database);
                let db_mode = McpConnectionMode::from_database_policy(
                    mcp.database_policy(&conn.id, &database),
                );
                let weak_chk = weak.clone();
                let chk_id = conn.id.clone();
                let chk_db = database.clone();
                let weak_db_mode = weak.clone();
                let mode_conn = conn.id.clone();
                let mode_db = database.clone();
                let db_mode_btn = compact_dropdown_button(
                    format!("mcp-tree-db-mode-{}-{}", conn.id, database),
                    if db_mode == McpConnectionMode::Follow {
                        tr("跟随连接")
                    } else {
                        db_mode.label()
                    },
                    db_mode == McpConnectionMode::Follow,
                    cx,
                )
                .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                    let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                    for option in McpConnectionMode::ALL {
                        let weak = weak_db_mode.clone();
                        let id = mode_conn.clone();
                        let db = mode_db.clone();
                        let label = if option == McpConnectionMode::Follow {
                            tr("跟随连接")
                        } else {
                            option.label()
                        };
                        menu = menu.item(
                            PopupMenuItem::new(label)
                                .checked(db_mode == option)
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |view, cx| {
                                        view.mcp.set_database_mode(&id, &db, option);
                                        view.schedule_mcp_policy_save(cx);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                });

                list = list.child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(
                            Checkbox::new(SharedString::from(format!(
                                "mcp-tree-db-{}-{}",
                                conn.id, database
                            )))
                            .checked(checked)
                            .with_size(gpui_kit::component::Size::Small)
                            .on_click(move |checked, _, cx| {
                                let on = *checked;
                                let _ = weak_chk.update(cx, |view, cx| {
                                    view.mcp.toggle_connection_database(&chk_id, &chk_db, on);
                                    view.schedule_mcp_policy_save(cx);
                                    cx.notify();
                                });
                            }),
                        )
                        .child(div().flex_1().min_w_0().truncate().text_xs().child(database))
                        .when(checked, |this| this.child(db_mode_btn)),
                );
            }
            editor = editor.child(list);
            if allowed_databases.is_empty() {
                editor = editor.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(colors.warning)
                        .child(tr("尚未勾选数据库，客户端将看不到该连接的库。")),
                );
            }
        }
    }

    if conn.db_type.eq_ignore_ascii_case("salesforce") {
        let dml = policy.is_some_and(|p| p.allow_salesforce_dml);
        let effective_read_only = effective == McpAccessMode::Read;
        let weak_dml = weak.clone();
        let dml_id = conn.id.clone();
        let switch = mcp_switch(
            format!("mcp-tree-salesforce-dml-{}", conn.id),
            "Allow Salesforce DML",
            dml && !effective_read_only,
        )
        .disabled(effective_read_only)
        .on_change(move |checked, _, cx| {
            let on = *checked;
            let _ = weak_dml.update(cx, |view, cx| {
                view.mcp.set_salesforce_dml(&dml_id, on);
                view.schedule_mcp_policy_save(cx);
                cx.notify();
            });
        });
        editor = editor.child(row(
            tr("Salesforce 写入"),
            tr("SOQL 读取无需额外授权；写入没有事务回滚，需要逐次确认。"),
            switch.into_any_element(),
            cx,
        ));
    }

    node = node.child(editor);
    node.into_any_element()
}

fn mcp_tools_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let mcp = &view.read(cx).mcp;
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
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
        let master_switch = mcp_switch("mcp-tools-all", "Toggle all built-in tools", all_checked)
            .on_change(move |checked, _, cx| {
                let all = *checked;
                let _ = weak_all.update(cx, |view, cx| {
                    view.mcp.set_all_tools_allowed(all);
                    view.schedule_mcp_policy_save(cx);
                    cx.notify();
                });
            });

        let match_count = display_nodes
            .iter()
            .map(|node| node.tools.len())
            .sum::<usize>();
        let trailing_count = (filtering && match_count > 0).then(|| {
            div()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(trf(
                    "共 {count} 个匹配工具",
                    &[("count", match_count.to_string())],
                ))
                .into_any_element()
        });

        let mut list = v_flex()
            .w_full()
            .rounded(px(6.))
            .border_1()
            .border_color(colors.border)
            .overflow_hidden()
            .child(integrated_search_header(
                "mcp-tool-search-clear",
                &mcp.tool_search,
                trailing_count,
                weak.clone(),
                colors,
                cx,
            ));

        if display_nodes.is_empty() {
            list = list.child(
                div()
                    .w_full()
                    .px_3()
                    .py_3()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("没有匹配的工具。")),
            );
        } else {
            let total_sets = display_nodes.len();
            for (ix, node) in display_nodes.iter().enumerate() {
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
                    .px_2()
                    .py_1p5()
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
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(format!("{enabled_count}/{}", node.tools.len())),
                    )
                    .child(
                        mcp_switch(format!("mcp-toolset-{}", node.id), "Toggle toolset", all_on)
                            .on_change(move |checked, _, cx| {
                                let on = *checked;
                                let _ = weak_set.update(cx, |view, cx| {
                                    view.mcp
                                        .set_toolset_allowed(&names_set, on, &all_names_set);
                                    view.schedule_mcp_policy_save(cx);
                                    cx.notify();
                                });
                            }),
                    );

                let mut set_box = v_flex()
                    .w_full()
                    .when(ix + 1 < total_sets, |this| {
                        this.border_b_1().border_color(colors.border)
                    })
                    .child(header);

                if expanded {
                    let mut tools = v_flex()
                        .w_full()
                        .gap_1p5()
                        .pl(px(30.))
                        .pr_2()
                        .py_2()
                        .border_t_1()
                        .border_color(colors.border)
                        .bg(colors.sidebar);
                    for tool in &node.tools {
                        let checked = mcp.tool_allowed(&tool.name);
                        let weak_tool = weak.clone();
                        let tool_name = tool.name.clone();
                        let all_names_tool = all_names.clone();
                        tools = tools.child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            h_flex()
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
                                                        .child(mcp_tool_access_label(&tool.access)),
                                                ),
                                        )
                                        .when(!tool.description.is_empty(), |this| {
                                            this.child(
                                                div()
                                                    .w_full()
                                                    .truncate()
                                                    .text_xs()
                                                    .text_color(colors.muted_foreground)
                                                    .child(tool.description.clone()),
                                            )
                                        }),
                                )
                                .child(
                                    mcp_switch(format!("mcp-tool-{}", tool.name), "Toggle tool", checked)
                                        .on_change(move |checked, _, cx| {
                                        let on = *checked;
                                        let _ = weak_tool.update(cx, |view, cx| {
                                            view.mcp.set_tool_allowed(
                                                &tool_name,
                                                on,
                                                &all_names_tool,
                                            );
                                            view.schedule_mcp_policy_save(cx);
                                            cx.notify();
                                        });
                                    }),
                                ),
                        );
                    }
                    set_box = set_box.child(tools);
                }
                list = list.child(set_box);
            }
        }

        v_flex()
            .w_full()
            .gap_3()
            .child(row(
                tr("内置工具"),
                trf(
                    "已启用 {enabled} / {total}",
                    &[
                        ("enabled", enabled.to_string()),
                        ("total", total.to_string()),
                    ],
                ),
                master_switch.into_any_element(),
                cx,
            ))
            .child(list)
            .into_any_element()
    })
    .keywords(["mcp", "tool", "tools", "工具", "授权", "权限"])
}

fn mcp_history_retention_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let Some(view) = view.upgrade() else {
            return div().into_any_element();
        };
        let mcp = &view.read(cx).mcp;
        let colors = cx.theme().colors;
        let current_limit = mcp.history_limit.unwrap_or(1000);
        let limit_label = if current_limit == 0 {
            tr("不限制").to_string()
        } else {
            format!("{current_limit} 条")
        };
        let limit_btn = dropdown_button("mcp-history-retention", limit_label, false, cx)
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for option in MCP_HISTORY_RETENTION_OPTIONS {
                    let weak = weak.clone();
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

        let mut content = v_flex().w_full().gap_2().child(row(
            tr("保留条数"),
            tr("超出保留条数的记录会在服务启动或手动清理时删除。"),
            limit_btn.into_any_element(),
            cx,
        ));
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
        content.into_any_element()
    })
    .keywords(["mcp", "history", "retention", "保留", "条数", "历史"])
}

fn mcp_history_open_item(view: WeakEntity<SettingsView>) -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let weak = view.clone();
        let btn = Button::new("mcp-open-history-tab")
            .outline()
            .small()
            .label(tr("查看调用记录"))
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |view, cx| view.open_mcp_history_and_close(window, cx));
            });

        row(
            tr("查看记录"),
            tr("关闭设置并在主窗口新标签页中查看 MCP 调用记录。"),
            btn.into_any_element(),
            cx,
        )
    })
    .keywords(["mcp", "history", "log", "记录", "日志", "查看"])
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

fn mcp_flex_field(
    label: impl Into<gpui_kit::SharedString>,
    input: Entity<InputState>,
) -> gpui_kit::AnyElement {
    let label: gpui_kit::SharedString = label.into();
    div()
        .flex_1()
        .min_w_0()
        .child(
            Field::new().label(label).child(
                Input::new(&input)
                    .cleanable(false)
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .w_full(),
            ),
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
