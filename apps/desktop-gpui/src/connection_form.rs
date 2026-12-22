//! Per-database connection form schemas.
//!
//! The connection dialog hand-writes a field set for every
//! database type. This module keeps that shape data-driven: each type gets a
//! schema for the shared host/port/user/password/database controls plus a list
//! of extra controls (mode switches, tokens, TLS paths, URL parameters, ...).
//! `actions.rs` maps the values into `ConnectionConfig` and `external_config`.

use crate::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormVisibility {
    Always,
    Never,
    When(&'static str, &'static str),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExtraKind {
    Text,
    Password,
    Number,
    Choice,
    Checkbox,
    Info,
}

#[derive(Clone, Copy)]
pub(crate) enum FieldTarget {
    Top(&'static str),
    External(&'static str),
    ExternalExtra(&'static str),
    /// A value inside `external_config.tls`, used by Cassandra's stores.
    ExternalTls(&'static str),
    Special(&'static str),
}

#[derive(Clone)]
pub(crate) struct ExtraFieldSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub hint: Option<&'static str>,
    pub kind: ExtraKind,
    pub default: &'static str,
    pub options: Vec<(&'static str, &'static str)>,
    pub visible_when: Option<(&'static str, &'static str)>,
    pub target: FieldTarget,
    pub required: bool,
    pub section: Option<&'static str>,
    /// Rendered before the shared host/port controls (mode pickers).
    pub leading: bool,
    /// Text fields that hold a file path get a browse button.
    pub browse: bool,
}

impl ExtraFieldSpec {
    fn hint(mut self, hint: &'static str) -> Self {
        self.hint = Some(hint);
        self
    }

    fn when(mut self, key: &'static str, value: &'static str) -> Self {
        self.visible_when = Some((key, value));
        self
    }

    fn required(mut self) -> Self {
        self.required = true;
        self
    }

    fn section(mut self, section: &'static str) -> Self {
        self.section = Some(section);
        self
    }

    fn leading(mut self) -> Self {
        self.leading = true;
        self
    }

    fn browse(mut self) -> Self {
        self.browse = true;
        self
    }
}

fn text(
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    target: FieldTarget,
) -> ExtraFieldSpec {
    ExtraFieldSpec {
        key,
        label,
        placeholder,
        hint: None,
        kind: ExtraKind::Text,
        default: "",
        options: Vec::new(),
        visible_when: None,
        target,
        required: false,
        section: None,
        leading: false,
        browse: false,
    }
}

fn secret(
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    target: FieldTarget,
) -> ExtraFieldSpec {
    ExtraFieldSpec {
        kind: ExtraKind::Password,
        ..text(key, label, placeholder, target)
    }
}

fn number(
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    default: &'static str,
    target: FieldTarget,
) -> ExtraFieldSpec {
    ExtraFieldSpec {
        kind: ExtraKind::Number,
        default,
        ..text(key, label, placeholder, target)
    }
}

fn info(key: &'static str, label: &'static str) -> ExtraFieldSpec {
    ExtraFieldSpec {
        kind: ExtraKind::Info,
        ..text(key, label, "", FieldTarget::Special("info"))
    }
}

fn choice(
    key: &'static str,
    label: &'static str,
    default: &'static str,
    options: &[(&'static str, &'static str)],
    target: FieldTarget,
) -> ExtraFieldSpec {
    ExtraFieldSpec {
        kind: ExtraKind::Choice,
        default,
        options: options.to_vec(),
        ..text(key, label, "", target)
    }
}

fn checkbox(
    key: &'static str,
    label: &'static str,
    default: bool,
    target: FieldTarget,
) -> ExtraFieldSpec {
    ExtraFieldSpec {
        kind: ExtraKind::Checkbox,
        default: if default { "true" } else { "false" },
        ..text(key, label, "", target)
    }
}

fn cassandra_tls_fields() -> Vec<ExtraFieldSpec> {
    vec![
        text(
            "tls.truststorePath",
            tr("Truststore 路径"),
            "/path/to/truststore.jks",
            FieldTarget::ExternalTls("truststore_path"),
        )
        .browse()
        .when("ssl", "true")
        .section(tr("TLS 证书")),
        secret(
            "tls.truststorePassword",
            tr("Truststore 密码"),
            tr("留空则保留原密码"),
            FieldTarget::ExternalTls("truststore_password"),
        )
        .when("ssl", "true"),
        text(
            "tls.keystorePath",
            tr("Keystore 路径"),
            "/path/to/keystore.jks",
            FieldTarget::ExternalTls("keystore_path"),
        )
        .browse()
        .when("ssl", "true"),
        secret(
            "tls.keystorePassword",
            tr("Keystore 密码"),
            tr("留空则保留原密码"),
            FieldTarget::ExternalTls("keystore_password"),
        )
        .when("ssl", "true"),
    ]
}

fn mysql_tls_fields() -> Vec<ExtraFieldSpec> {
    vec![
        checkbox(
            "tls.mysqlCleartext",
            tr("明文密码认证"),
            false,
            FieldTarget::Special("tls.mysqlCleartext"),
        )
        .hint(tr("仅在 MySQL 服务端要求明文密码认证插件时开启。")),
        choice(
            "tls.mysqlMode",
            tr("TLS 模式"),
            "disabled",
            &[
                ("disabled", tr("禁用")),
                ("preferred", tr("优先")),
                ("required", tr("必需")),
                ("verify_ca", tr("验证 CA")),
                ("verify_identity", tr("验证身份")),
            ],
            FieldTarget::Special("tls.mysqlMode"),
        ),
    ]
}

fn postgres_tls_fields() -> Vec<ExtraFieldSpec> {
    vec![
        choice(
            "tls.postgresMode",
            tr("TLS 模式"),
            "prefer",
            &[
                ("disable", tr("禁用")),
                ("prefer", tr("优先")),
                ("require", tr("必需")),
                ("verify-ca", tr("验证 CA")),
                ("verify-full", tr("验证身份")),
            ],
            FieldTarget::Special("tls.postgresMode"),
        ),
        checkbox(
            "tls.postgresLegacy",
            tr("旧版 TLS 兼容"),
            false,
            FieldTarget::Special("tls.postgresLegacy"),
        )
        .hint(tr("仅当服务端只支持旧版 TLS 握手时开启。")),
    ]
}

fn redis_tls_fields() -> Vec<ExtraFieldSpec> {
    vec![checkbox(
        "tls.redisInsecure",
        tr("跳过证书校验"),
        false,
        FieldTarget::Special("tls.redisInsecure"),
    )
    .hint(tr("接受自签名或不受信任的服务端证书，仅用于测试环境。"))]
}

fn tls_file_fields() -> [ExtraFieldSpec; 3] {
    tls_file_fields_with_visibility(true)
}

fn tls_file_fields_always() -> [ExtraFieldSpec; 3] {
    tls_file_fields_with_visibility(false)
}

fn tls_file_fields_with_visibility(gate_on_ssl: bool) -> [ExtraFieldSpec; 3] {
    let mut fields = [
        text(
            "tls.caCert",
            tr("CA 证书路径"),
            "/path/to/ca.pem",
            FieldTarget::Top("ca_cert_path"),
        )
        .browse()
        .section(tr("TLS 证书")),
        text(
            "tls.clientCert",
            tr("客户端证书"),
            "/path/to/client.crt",
            FieldTarget::Top("client_cert_path"),
        )
        .browse(),
        text(
            "tls.clientKey",
            tr("客户端私钥"),
            "/path/to/client.key",
            FieldTarget::Top("client_key_path"),
        )
        .browse(),
    ];
    if gate_on_ssl {
        for field in &mut fields {
            field.visible_when = Some(("ssl", "true"));
        }
    }
    fields
}

fn tunnel_fields() -> Vec<ExtraFieldSpec> {
    vec![
        checkbox(
            "tunnel.ssh.enabled",
            tr("SSH 隧道"),
            false,
            FieldTarget::Special("tunnel.ssh.enabled"),
        ),
        text(
            "tunnel.ssh.host",
            tr("SSH 主机"),
            "ssh.example.com",
            FieldTarget::Special("tunnel.ssh.host"),
        )
        .when("tunnel.ssh.enabled", "true"),
        number(
            "tunnel.ssh.port",
            tr("SSH 端口"),
            "22",
            "22",
            FieldTarget::Special("tunnel.ssh.port"),
        )
        .when("tunnel.ssh.enabled", "true"),
        text(
            "tunnel.ssh.user",
            tr("SSH 用户名"),
            "root",
            FieldTarget::Special("tunnel.ssh.user"),
        )
        .when("tunnel.ssh.enabled", "true"),
        choice(
            "tunnel.ssh.auth",
            tr("SSH 认证方式"),
            "password",
            &[
                ("password", tr("密码")),
                ("key", tr("私钥")),
                ("key+password", tr("私钥 + 密码")),
                ("agent", "SSH Agent"),
                ("none", tr("无")),
            ],
            FieldTarget::Special("tunnel.ssh.auth"),
        )
        .when("tunnel.ssh.enabled", "true"),
        secret(
            "tunnel.ssh.password",
            tr("SSH 密码"),
            tr("留空则保留原密码"),
            FieldTarget::Special("tunnel.ssh.password"),
        )
        .when("tunnel.ssh.enabled", "true"),
        text(
            "tunnel.ssh.keyPath",
            tr("私钥路径"),
            "~/.ssh/id_ed25519",
            FieldTarget::Special("tunnel.ssh.keyPath"),
        )
        .when("tunnel.ssh.enabled", "true")
        .browse(),
        secret(
            "tunnel.ssh.keyPassphrase",
            tr("私钥口令"),
            tr("可选"),
            FieldTarget::Special("tunnel.ssh.keyPassphrase"),
        )
        .when("tunnel.ssh.enabled", "true"),
        text(
            "tunnel.ssh.agentSock",
            tr("SSH Agent Socket"),
            "~/.ssh/agent.sock",
            FieldTarget::Special("tunnel.ssh.agentSock"),
        )
        .when("tunnel.ssh.enabled", "true"),
        text(
            "tunnel.ssh.proxyCommand",
            "ProxyCommand",
            "nc %h %p",
            FieldTarget::Special("tunnel.ssh.proxyCommand"),
        )
        .when("tunnel.ssh.enabled", "true"),
        number(
            "tunnel.ssh.localPort",
            tr("本地端口"),
            tr("随机"),
            "",
            FieldTarget::Special("tunnel.ssh.localPort"),
        )
        .when("tunnel.ssh.enabled", "true"),
        number(
            "tunnel.ssh.timeout",
            tr("连接超时（秒）"),
            "5",
            "5",
            FieldTarget::Special("tunnel.ssh.timeout"),
        )
        .when("tunnel.ssh.enabled", "true"),
        checkbox(
            "tunnel.ssh.allowExec",
            tr("允许 exec 通道代理"),
            false,
            FieldTarget::Special("tunnel.ssh.allowExec"),
        )
        .when("tunnel.ssh.enabled", "true"),
        checkbox(
            "tunnel.http.enabled",
            tr("HTTP 隧道"),
            false,
            FieldTarget::Special("tunnel.http.enabled"),
        ),
        text(
            "tunnel.http.url",
            tr("隧道 URL"),
            "https://tunnel.example.com/tunnel.php",
            FieldTarget::Special("tunnel.http.url"),
        )
        .when("tunnel.http.enabled", "true"),
        secret(
            "tunnel.http.token",
            tr("隧道 Token"),
            tr("留空则保留原 Token"),
            FieldTarget::Special("tunnel.http.token"),
        )
        .when("tunnel.http.enabled", "true"),
        choice(
            "tunnel.http.protocol",
            tr("隧道协议"),
            "omdb_tcp",
            &[
                ("omdb_tcp", "omdb TCP"),
                ("navicat_mysql", tr("Navicat MySQL")),
                ("sqlyog_mysql", "SQLyog MySQL"),
            ],
            FieldTarget::Special("tunnel.http.protocol"),
        )
        .when("tunnel.http.enabled", "true"),
        number(
            "tunnel.http.timeout",
            tr("连接超时（秒）"),
            "10",
            "10",
            FieldTarget::Special("tunnel.http.timeout"),
        )
        .when("tunnel.http.enabled", "true"),
    ]
}

fn advanced_fields() -> Vec<ExtraFieldSpec> {
    vec![
        choice(
            "advanced.connectScope",
            tr("连接超时（秒）"),
            "global",
            &[("global", tr("全局")), ("current", tr("当前连接"))],
            FieldTarget::Special("advanced.connectScope"),
        )
        .hint(tr("全局默认可在 设置 → 连接 中修改。"))
        .section(tr("连接行为")),
        number(
            "advanced.connectTimeout",
            tr("连接超时值（秒）"),
            "10",
            "10",
            FieldTarget::Special("advanced.connectTimeout"),
        )
        .when("advanced.connectScope", "current"),
        choice(
            "advanced.queryScope",
            tr("查询超时（秒）"),
            "global",
            &[("global", tr("全局")), ("current", tr("当前连接"))],
            FieldTarget::Special("advanced.queryScope"),
        )
        .hint(tr("全局默认可在 设置 → 连接 中修改。")),
        number(
            "advanced.queryTimeout",
            tr("查询超时值（秒）"),
            "30",
            "30",
            FieldTarget::Special("advanced.queryTimeout"),
        )
        .when("advanced.queryScope", "current"),
        number(
            "advanced.writeTimeout",
            tr("写入超时（秒）"),
            "0",
            "0",
            FieldTarget::Special("advanced.writeTimeout"),
        )
        .hint(tr("0 表示不限制（推荐）。设置后只停止等待，不会中断服务端语句；重试前请先确认数据。")),
        info("advanced.schemaChangeInfo", tr("结构变更"))
            .hint(tr("不受超时限制。CREATE/ALTER/DROP 会一直执行到完成，或由你手动取消。")),
        number(
            "advanced.idleTimeout",
            tr("空闲超时（秒）"),
            "60",
            "60",
            FieldTarget::Top("idle_timeout_secs"),
        )
        .hint(tr("仅 MySQL 系与 MongoDB 生效：回收连接池内的空闲物理连接，不改变连接状态（仍显示为已连接）。")),
        number(
            "advanced.manualTransactionTimeout",
            tr("事务空闲超时（秒）"),
            "300",
            "300",
            FieldTarget::Top("manual_transaction_timeout_secs"),
        )
        .hint(tr("手动事务在此时间内没有执行任何语句时将自动回滚，范围 30–86400 秒。")),
        checkbox(
            "advanced.idleDisconnectEnabled",
            tr("空闲自动断开"),
            false,
            FieldTarget::Special("advanced.idleDisconnectEnabled"),
        )
        .hint(tr("开启后，连接连续空闲超过设定秒数会自动断开。")),
        number(
            "advanced.idleDisconnect",
            tr("空闲自动断开（秒）"),
            "0",
            "0",
            FieldTarget::Top("idle_disconnect_secs"),
        )
        .when("advanced.idleDisconnectEnabled", "true"),
        checkbox(
            "advanced.keepaliveEnabled",
            tr("保持连接间隔"),
            true,
            FieldTarget::Special("advanced.keepaliveEnabled"),
        )
        .hint(tr("定期探测连接是否仍然可用。")),
        number(
            "advanced.keepalive",
            tr("保持连接间隔（秒）"),
            "30",
            "30",
            FieldTarget::Top("keepalive_interval_secs"),
        )
        .when("advanced.keepaliveEnabled", "true"),
        checkbox(
            "advanced.readOnly",
            tr("只读模式"),
            false,
            FieldTarget::Top("read_only"),
        )
        .hint(tr("阻止所有写操作（INSERT、UPDATE、DELETE 等）。"))
        .section(tr("权限与保护")),
        checkbox(
            "advanced.production",
            tr("启用生产环境保护"),
            false,
            FieldTarget::Top("is_production"),
        )
        .hint(tr("启用后可选择保护全部数据库或指定数据库。")),
        choice(
            "advanced.productionScope",
            tr("保护范围"),
            "all",
            &[
                ("all", tr("全部数据库")),
                ("selected", tr("选择数据库")),
            ],
            FieldTarget::Special("advanced.productionScope"),
        )
        .when("advanced.production", "true"),
        text(
            "advanced.productionDatabases",
            tr("生产数据库"),
            "db1, db2",
            FieldTarget::Special("advanced.productionDatabases"),
        )
        .when("advanced.productionScope", "selected"),
        choice(
            "advanced.productionBadgeScope",
            tr("PROD 标记显示范围"),
            "database",
            &[
                ("connection", tr("连接")),
                ("database", tr("库 / 模式（默认）")),
                ("table", tr("表")),
            ],
            FieldTarget::Top("production_badge_scope"),
        )
        .when("advanced.production", "true"),
        checkbox(
            "advanced.showSystemSchemas",
            tr("显示系统库"),
            false,
            FieldTarget::Top("show_system_schemas"),
        )
        .hint(tr("为当前连接在侧栏和数据库选择器中显示内置系统库（information_schema、performance_schema、mysql、sys）。"))
        .section(tr("对象浏览")),
        checkbox(
            "advanced.showUserAdmin",
            tr("显示用户与权限"),
            false,
            FieldTarget::Top("show_user_admin"),
        )
        .hint(tr("在侧栏中显示当前连接的用户与权限入口。"))
        .section(tr("对象浏览")),
        checkbox(
            "advanced.showNativeJobs",
            tr("显示原生作业"),
            false,
            FieldTarget::Top("show_native_jobs"),
        )
        .hint(tr("在侧边栏中显示当前连接的原生作业入口。"))
        .section(tr("对象浏览")),
        checkbox(
            "advanced.autoLoadAllTables",
            tr("自动加载全部表"),
            false,
            FieldTarget::Top("sidebar_auto_load_all_tables"),
        )
        .hint(tr("使用侧栏高级视图时，展开“表”分组会自动加载该连接的全部分页，使表名筛选覆盖所有表。表很多时可能需要更长时间。")),
        text(
            "advanced.docsNotesPath",
            tr("笔记文件"),
            tr("docs/omdb-docs.json"),
            FieldTarget::Top("docs_notes_path"),
        )
        .hint(tr("文档笔记的存储位置。留空则保存在应用数据目录中；指向仓库中的文件后，即可在 Pull Request 中审阅 Schema 文档。"))
        .section(tr("对象浏览")),
        text(
            "advanced.defaultSchema",
            tr("默认 Schema"),
            tr("可选"),
            FieldTarget::Top("default_schema"),
        ),
    ]
}

pub(crate) struct ConnectionFormSchema {
    pub host: FormVisibility,
    pub host_label: &'static str,
    pub host_placeholder: &'static str,
    pub host_required: bool,
    pub port: FormVisibility,
    pub port_label: &'static str,
    pub port_required: bool,
    pub username: FormVisibility,
    pub username_label: &'static str,
    pub username_placeholder: &'static str,
    pub password: FormVisibility,
    pub password_label: &'static str,
    pub password_placeholder: &'static str,
    pub database: FormVisibility,
    pub database_label: &'static str,
    pub database_placeholder: &'static str,
    pub ssl: FormVisibility,
    pub ssl_label: &'static str,
    pub save_password: FormVisibility,
    pub extras: Vec<ExtraFieldSpec>,
}

impl ConnectionFormSchema {
    fn new() -> Self {
        Self {
            host: FormVisibility::Always,
            host_label: tr("主机地址"),
            host_placeholder: "127.0.0.1",
            host_required: true,
            port: FormVisibility::Always,
            port_label: tr("端口"),
            port_required: true,
            username: FormVisibility::Always,
            username_label: tr("用户名"),
            username_placeholder: "",
            password: FormVisibility::Always,
            password_label: tr("密码"),
            password_placeholder: "",
            database: FormVisibility::Always,
            database_label: tr("默认数据库"),
            database_placeholder: tr("可选"),
            ssl: FormVisibility::Always,
            ssl_label: tr("启用 TLS/SSL"),
            save_password: FormVisibility::Always,
            extras: Vec::new(),
        }
    }

    fn host(
        mut self,
        visibility: FormVisibility,
        label: &'static str,
        placeholder: &'static str,
    ) -> Self {
        self.host = visibility;
        self.host_label = label;
        self.host_placeholder = placeholder;
        self
    }

    fn optional_host(mut self) -> Self {
        self.host_required = false;
        self
    }

    fn port(mut self, visibility: FormVisibility, label: &'static str) -> Self {
        self.port = visibility;
        self.port_label = label;
        self
    }

    fn username(
        mut self,
        visibility: FormVisibility,
        label: &'static str,
        placeholder: &'static str,
    ) -> Self {
        self.username = visibility;
        self.username_label = label;
        self.username_placeholder = placeholder;
        self
    }

    fn password(
        mut self,
        visibility: FormVisibility,
        label: &'static str,
        placeholder: &'static str,
    ) -> Self {
        self.password = visibility;
        self.password_label = label;
        self.password_placeholder = placeholder;
        self
    }

    fn database(
        mut self,
        visibility: FormVisibility,
        label: &'static str,
        placeholder: &'static str,
    ) -> Self {
        self.database = visibility;
        self.database_label = label;
        self.database_placeholder = placeholder;
        self
    }

    fn ssl(mut self, visibility: FormVisibility) -> Self {
        self.ssl = visibility;
        self
    }

    fn save_password(mut self, visibility: FormVisibility) -> Self {
        self.save_password = visibility;
        self
    }

    fn extra(mut self, field: ExtraFieldSpec) -> Self {
        self.extras.push(field);
        self
    }

    fn extras(mut self, fields: impl IntoIterator<Item = ExtraFieldSpec>) -> Self {
        self.extras.extend(fields);
        self
    }
}

pub(crate) struct FormFieldState {
    pub spec: ExtraFieldSpec,
    pub input: Option<Entity<InputState>>,
    pub value: String,
}

impl FormFieldState {
    pub(crate) fn current_value(&self, cx: &App) -> String {
        match &self.input {
            Some(input) => input.read(cx).value().to_string(),
            None => self.value.clone(),
        }
    }
}

pub(crate) fn field_value(dialog: &NewConnectionDialog, key: &str, cx: &App) -> Option<String> {
    if is_tls_option(key) {
        return Some(tls_option_value(dialog, key, cx));
    }
    if let Some(field) = dialog.fields.iter().find(|field| field.spec.key == key) {
        return Some(field.current_value(cx));
    }
    match key {
        "ssl" => Some(dialog.ssl.to_string()),
        "save_password" => Some(dialog.save_password.to_string()),
        "host" => Some(dialog.host.read(cx).value().to_string()),
        "port" => Some(dialog.port.read(cx).value().to_string()),
        "username" => Some(dialog.username.read(cx).value().to_string()),
        "password" => Some(dialog.password.read(cx).value().to_string()),
        "database" => Some(dialog.database.read(cx).value().to_string()),
        _ => None,
    }
}

/// The managed driver key named by a Driver Manager error, when the form can
/// fix the failure by installing that driver directly.
///
/// The backend's launch errors name the registry key before the suffix, for
/// example `neo4j driver is not installed…` or `sqlite-worker driver for
/// remote platform …`. The key is what `install_agent_driver` expects, so the
/// connection form can offer an install shortcut without opening the store.
pub(crate) fn missing_driver_key(message: &str) -> Option<String> {
    let lower = message.to_ascii_lowercase();
    let marker = [
        " driver is not installed",
        " driver jar is invalid or corrupt",
        " driver for remote platform",
    ]
    .into_iter()
    .filter_map(|marker| lower.find(marker))
    .min()?;
    let word = message.get(..marker)?.split_whitespace().last()?;
    let key = word
        .trim_matches(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'))
        .to_ascii_lowercase();
    (!key.is_empty()).then_some(key)
}

pub(crate) fn uses_mysql_tls_options(spec: DatabaseTypeSpec) -> bool {
    matches!(
        spec.key,
        "mysql"
            | "mariadb"
            | "tidb"
            | "polardb"
            | "dolt"
            | "custom_mysql"
            | "doris"
            | "selectdb"
            | "starrocks"
            | "tdsql"
            | "greatsql"
            | "goldendb"
    )
}

pub(crate) fn uses_postgres_tls_options(spec: DatabaseTypeSpec) -> bool {
    matches!(
        spec.key,
        "postgres"
            | "custom_postgres"
            | "cloudberry"
            | "opentenbase"
            | "redshift"
            | "cockroachdb"
            | "gaussdb"
            | "opengauss"
            | "kingbase"
            | "highgo"
            | "uxdb"
            | "vastbase"
            | "kwdb"
    )
}

fn is_tls_option(key: &str) -> bool {
    matches!(
        key,
        "tls.mysqlMode"
            | "tls.mysqlCleartext"
            | "tls.postgresMode"
            | "tls.postgresLegacy"
            | "tls.redisInsecure"
    )
}

pub(crate) fn live_url_params(dialog: &NewConnectionDialog, cx: &App) -> String {
    dialog
        .fields
        .iter()
        .find(|field| field.spec.key == "sql.urlParams")
        .map(|field| field.current_value(cx))
        .unwrap_or_else(|| {
            dialog
                .editing_config
                .as_ref()
                .and_then(|config| config.get("url_params"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string()
        })
}

pub(crate) fn set_live_url_params(
    dialog: &mut NewConnectionDialog,
    value: String,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(field) = dialog
        .fields
        .iter_mut()
        .find(|field| field.spec.key == "sql.urlParams")
    {
        if let Some(input) = &field.input {
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        } else {
            field.value = value;
        }
    }
}

pub(crate) fn tls_option_value(dialog: &NewConnectionDialog, key: &str, cx: &App) -> String {
    let params = live_url_params(dialog, cx);
    match key {
        "tls.mysqlMode" => mysql_mode_from_params(&params, dialog.ssl).to_string(),
        "tls.mysqlCleartext" => mysql_cleartext_enabled(&params).to_string(),
        "tls.postgresMode" => postgres_mode_from_params(&params, dialog.ssl).to_string(),
        "tls.postgresLegacy" => url_param_is_true(&params, "legacy_tls").to_string(),
        "tls.redisInsecure" => {
            (url_param_is_true(&params, "insecure")
                || url_param_is_true(&params, "tls_insecure")
                || url_param_is_true(&params, "accept_invalid_certs"))
                .to_string()
        }
        _ => String::new(),
    }
}

/// Applies one TLS option to a URL-parameter string, mirroring upstream's
/// computed setters. Returns the new parameter string.
pub(crate) fn apply_tls_option(params: &str, key: &str, value: &str) -> String {
    match key {
        "tls.mysqlMode" => apply_mysql_tls_mode(params, value),
        "tls.mysqlCleartext" => {
            let mut next = remove_url_params(params, &["allowCleartextPasswords", "enable_cleartext_plugin"]);
            if value == "true" {
                next = patch_url_param(&next, "enable_cleartext_plugin", Some("true"));
            }
            next
        }
        "tls.postgresMode" => patch_url_param(params, "sslmode", Some(value)),
        "tls.postgresLegacy" => {
            patch_url_param(params, "legacy_tls", (value == "true").then_some("true"))
        }
        "tls.redisInsecure" => {
            patch_url_param(params, "insecure", (value == "true").then_some("true"))
        }
        _ => params.to_string(),
    }
}

fn mysql_mode_from_params(params: &str, ssl: bool) -> &'static str {
    let mode = url_param_get(params, "ssl-mode")
        .or_else(|| url_param_get(params, "sslmode"))
        .or_else(|| url_param_get(params, "sslMode"))
        .unwrap_or_default();
    match mode.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "disabled" | "disable" => "disabled",
        "preferred" | "prefer" => "preferred",
        "required" | "require" => "required",
        "verify_ca" => "verify_ca",
        "verify_identity" => "verify_identity",
        _ => {
            let jdbc_use_ssl = url_param_get(params, "useSSL").unwrap_or_default().to_ascii_lowercase();
            let jdbc_require_ssl =
                url_param_get(params, "requireSSL").unwrap_or_default().to_ascii_lowercase();
            let jdbc_verify = url_param_get(params, "verifyServerCertificate")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let truthy = |value: &str| matches!(value, "true" | "1" | "yes" | "on");
            if truthy(&jdbc_verify) && (truthy(&jdbc_use_ssl) || truthy(&jdbc_require_ssl)) {
                return "verify_ca";
            }
            if truthy(&jdbc_require_ssl) {
                return "required";
            }
            if matches!(jdbc_use_ssl.as_str(), "false" | "0" | "no" | "off") {
                return "disabled";
            }
            if truthy(&jdbc_use_ssl) {
                return "preferred";
            }
            if url_param_is_true(params, "verify_identity") {
                return "verify_identity";
            }
            if url_param_is_true(params, "verify_ca") {
                return "verify_ca";
            }
            if url_param_is_true(params, "require_ssl") {
                return "required";
            }
            if ssl {
                "required"
            } else {
                "disabled"
            }
        }
    }
}

fn apply_mysql_tls_mode(params: &str, mode: &str) -> String {
    let mut next = remove_url_params(
        params,
        &[
            "ssl-mode",
            "sslmode",
            "sslMode",
            "require_ssl",
            "verify_ca",
            "verify_identity",
            "useSSL",
            "requireSSL",
            "verifyServerCertificate",
        ],
    );
    match mode {
        "disabled" => patch_url_param(&next, "ssl-mode", Some("disabled")),
        "preferred" => patch_url_param(&next, "ssl-mode", Some("preferred")),
        "verify_ca" => {
            next = patch_url_param(&next, "require_ssl", Some("true"));
            next = patch_url_param(&next, "verify_ca", Some("true"));
            patch_url_param(&next, "verify_identity", Some("false"))
        }
        "verify_identity" => {
            next = patch_url_param(&next, "require_ssl", Some("true"));
            next = patch_url_param(&next, "verify_ca", Some("true"));
            patch_url_param(&next, "verify_identity", Some("true"))
        }
        _ => {
            next = patch_url_param(&next, "require_ssl", Some("true"));
            next = patch_url_param(&next, "verify_ca", Some("false"));
            patch_url_param(&next, "verify_identity", Some("false"))
        }
    }
}

fn postgres_mode_from_params(params: &str, ssl: bool) -> &'static str {
    match url_param_get(params, "sslmode")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "disable" => "disable",
        "prefer" => "prefer",
        "require" => "require",
        "verify-ca" => "verify-ca",
        "verify-full" => "verify-full",
        _ if ssl => "require",
        _ => "prefer",
    }
}

fn mysql_cleartext_enabled(params: &str) -> bool {
    url_param_is_true(params, "enable_cleartext_plugin")
        || url_param_is_true(params, "allowCleartextPasswords")
}

fn url_param_get(params: &str, name: &str) -> Option<String> {
    params
        .trim_start_matches('?')
        .split('&')
        .filter_map(|part| part.split_once('='))
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.to_string())
}

fn url_param_is_true(params: &str, name: &str) -> bool {
    url_param_get(params, name)
        .map(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on"))
        .unwrap_or(false)
}

fn patch_url_param(params: &str, name: &str, value: Option<&str>) -> String {
    let mut parts: Vec<String> = params
        .trim_start_matches('?')
        .split('&')
        .filter(|part| !part.is_empty())
        .filter(|part| {
            part.split_once('=')
                .map(|(key, _)| !key.eq_ignore_ascii_case(name))
                .unwrap_or(true)
        })
        .map(str::to_string)
        .collect();
    if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
        parts.push(format!("{name}={value}"));
    }
    parts.join("&")
}

fn remove_url_params(params: &str, names: &[&str]) -> String {
    params
        .trim_start_matches('?')
        .split('&')
        .filter(|part| !part.is_empty())
        .filter(|part| {
            part.split_once('=')
                .map(|(key, _)| !names.iter().any(|name| key.eq_ignore_ascii_case(name)))
                .unwrap_or(true)
        })
        .map(str::to_string)
        .collect::<Vec<_>>()
        .join("&")
}

pub(crate) fn is_visible(
    visibility: FormVisibility,
    dialog: &NewConnectionDialog,
    cx: &App,
) -> bool {
    match visibility {
        FormVisibility::Always => true,
        FormVisibility::Never => false,
        FormVisibility::When(key, expected) => field_value(dialog, key, cx)
            .is_some_and(|value| value == expected),
    }
}

pub(crate) fn field_is_visible(
    field: &FormFieldState,
    dialog: &NewConnectionDialog,
    cx: &App,
) -> bool {
    match field.spec.visible_when {
        None => true,
        Some((key, expected)) => field_value(dialog, key, cx)
            .is_some_and(|value| value == expected),
    }
}

fn schema_for_sql(spec: DatabaseTypeSpec) -> ConnectionFormSchema {
    let mut schema = ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Always, tr("默认数据库"), tr("可选"))
        .ssl(FormVisibility::Always)
        .extra(
            text(
                "sql.urlParams",
                tr("连接参数"),
                "sslmode=require&charset=utf8mb4",
                FieldTarget::Top("url_params"),
            )
            .hint(tr("以 key=value 追加到连接 URL，多个参数用 & 分隔。")),
        );

    if matches!(
        spec.key,
        "mysql"
            | "mariadb"
            | "tidb"
            | "oceanbase"
            | "polardb"
            | "dolt"
            | "custom_mysql"
            | "doris"
            | "selectdb"
            | "starrocks"
            | "tdsql"
            | "greatsql"
            | "goldendb"
    ) {
        schema = schema.extra(
            choice(
                "mysql.charset",
                tr("字符集"),
                "default",
                &[
                    ("default", tr("默认")),
                    ("utf8mb4", "utf8mb4"),
                    ("utf8", "utf8"),
                    ("latin1", "latin1"),
                    ("gbk", "gbk"),
                ],
                FieldTarget::Special("mysql.charset"),
            )
            .when("oceanbase.mode", "mysql"),
        );
    }
    match spec.key {
        "oceanbase" => {
            schema = schema
                .database(FormVisibility::Always, tr("服务名 / 数据库"), tr("可选"))
                .extra(
                    choice(
                        "oceanbase.mode",
                        tr("模式"),
                        "mysql",
                        &[
                            ("mysql", "MySQL"),
                            ("oracle", tr("Oracle 模式")),
                        ],
                        FieldTarget::Special("oceanbase.mode"),
                    )
                    .leading(),
                );
        }
        "gbase" => {
            schema = schema
                .extra(
                    choice(
                        "gbase.version",
                        tr("版本"),
                        "gbase8a",
                        &[
                            ("gbase8a", "GBase 8a"),
                            ("gbase8s", "GBase 8s"),
                            ("gbase8c", "GBase 8c"),
                        ],
                        FieldTarget::Special("gbase.version"),
                    )
                    .leading(),
                )
                .extra(
                    text(
                        "gbase.server",
                        tr("GBase 服务名"),
                        "gbase01",
                        FieldTarget::Top("gbase_server"),
                    )
                    .when("gbase.version", "gbase8s"),
                );
        }
        "oracle" => {
            schema = schema
                .database(FormVisibility::Always, tr("服务名 / SID"), "ORCL")
                .extra(
                    choice(
                        "oracle.connectionType",
                        tr("连接方式"),
                        "service_name",
                        &[
                            ("service_name", tr("服务名")),
                            ("sid", "SID"),
                            ("tns", "TNS"),
                        ],
                        FieldTarget::Top("oracle_connection_type"),
                    )
                    .section(tr("Oracle 选项")),
                )
                .extra(
                    text(
                        "oracle.tnsAlias",
                        tr("TNS 别名"),
                        "MYDB",
                        FieldTarget::Top("connection_string"),
                    )
                    .when("oracle.connectionType", "tns")
                    .required(),
                )
                .extra(
                    text(
                        "oracle.tnsAdmin",
                        "TNS_ADMIN",
                        tr("tnsnames.ora 所在目录"),
                        FieldTarget::Top("oracle_oci_tns_admin"),
                    )
                    .when("oracle.connectionType", "tns"),
                )
                .extra(
                    text(
                        "oracle.nlsLang",
                        "NLS_LANG",
                        "AMERICAN_AMERICA.AL32UTF8",
                        FieldTarget::Top("oracle_oci_nls_lang"),
                    )
                    .when("oracle.driverMode", "oci"),
                )
                .extra(
                    choice(
                        "oracle.driverMode",
                        tr("驱动模式"),
                        "thin",
                        &[("thin", "Thin"), ("oci", "OCI")],
                        FieldTarget::Special("oracle.driverMode"),
                    ),
                )
                .extra(
                    checkbox(
                        "oracle.sysdba",
                        "SYSDBA",
                        false,
                        FieldTarget::Top("sysdba"),
                    )
                    .hint(tr("以 SYSDBA 身份连接，用于需要管理员权限的实例。"))
                    .section(tr("权限与保护")),
                )
                .extra(
                    checkbox(
                        "oracle.showDatabaseLinks",
                        tr("显示数据库链接"),
                        false,
                        FieldTarget::Top("show_database_links"),
                    )
                    .hint(tr("在侧边栏中显示当前连接的数据库链接（DB Link）入口。"))
                    .section(tr("对象浏览")),
                );
        }
        "gaussdb" => {
            schema = schema
                .extra(
                    choice(
                        "gaussdb.mode",
                        tr("连接模式"),
                        "native",
                        &[
                            ("native", tr("原生（PostgreSQL 兼容）")),
                            ("m-jdbc", tr("M 模式（JDBC）")),
                            ("dws", "Huawei DWS"),
                        ],
                        FieldTarget::Special("gaussdb.mode"),
                    )
                    .section(tr("GaussDB 选项")),
                )
                .extra(
                    text(
                        "gaussdb.jdbcDriverPaths",
                        tr("GaussDB JDBC 驱动"),
                        "gaussdbjdbc.jar",
                        FieldTarget::Top("jdbc_driver_paths"),
                    )
                    .when("gaussdb.mode", "m-jdbc")
                    .hint(tr("驱动包随 GaussDB 服务端版本发布，请从对应版本的驱动包中获取 gaussdbjdbc.jar。每行一个路径。"))
                    .section(tr("GaussDB 选项")),
                )
                .extra(
                    choice(
                        "gaussdb.targetServerType",
                        tr("目标服务器类型"),
                        "any",
                        &[
                            ("master", tr("主节点（Primary）")),
                            ("slave", tr("备节点（Standby）")),
                            ("any", tr("任意（不指定）")),
                        ],
                        FieldTarget::Special("gaussdb.targetServerType"),
                    )
                    .when("gaussdb.mode", "m-jdbc")
                    .hint(tr("控制 JDBC 驱动连接到 GaussDB 集群中的哪个节点，仅适用于 M 模式。"))
                    .section(tr("GaussDB 选项")),
                );
        }
        "dm" => {
            schema = schema
                .extra(
                    choice(
                        "dameng.driverMode",
                        tr("驱动模式"),
                        "builtin",
                        &[("builtin", tr("内置")), ("custom", tr("自定义 JAR"))],
                        FieldTarget::Special("dameng.driverMode"),
                    )
                    .section(tr("达梦选项")),
                )
                .extra(
                    text(
                        "dameng.driverPaths",
                        tr("JDBC 驱动路径"),
                        tr("每行一个 JAR 路径"),
                        FieldTarget::Top("jdbc_driver_paths"),
                    )
                    .when("dameng.driverMode", "custom")
                    .hint(tr("留空使用内置驱动；自定义驱动可填写多个 JAR。")),
                );
        }
        "sqlserver" => {
            schema = schema
                .extra(
                    choice(
                        "sqlserver.driverMode",
                        tr("驱动模式"),
                        "auto",
                        &[("auto", tr("自动")), ("legacy", tr("兼容模式"))],
                        FieldTarget::Special("sqlserver.driverMode"),
                    )
                    .section(tr("SQL Server 选项")),
                )
                .extra(
                    text(
                        "sql.initScript",
                        tr("初始化脚本"),
                        "SET NOCOUNT ON;",
                        FieldTarget::Top("init_script"),
                    )
                    .hint(tr("连接建立后执行的 SQL。")),
                );
        }
        "informix" => {
            schema = schema.extra(text(
                "informix.server",
                tr("Informix 服务名"),
                "ol_informix1170",
                FieldTarget::Top("informix_server"),
            ));
        }
        "firebird" => {
            schema = schema.extra(text(
                "firebird.charset",
                tr("字符集"),
                "UTF8",
                FieldTarget::Special("firebird.charset"),
            ));
        }
        "spanner" => {
            schema = schema
                .host(FormVisibility::Always, tr("端点（可选）"), "spanner.googleapis.com")
                .optional_host()
                .port(FormVisibility::Never, tr("端口"))
                .username(FormVisibility::Never, tr("用户名"), "")
                .password(FormVisibility::Never, tr("密码"), "")
                .database(
                    FormVisibility::Always,
                    tr("资源路径"),
                    "projects/p/instances/i/databases/d",
                )
                .ssl(FormVisibility::Never)
                .save_password(FormVisibility::Never);
        }
        "snowflake" | "bigquery" | "databricks" => {
            schema = schema.database(FormVisibility::Always, tr("项目 / 仓库"), tr("可选"));
        }
        "clickhouse" | "databend" | "starrocks" | "redshift" | "trino" | "tidb"
        | "polardb" | "mariadb" | "dolt" | "custom_mysql"
        | "custom_postgres" | "cockroachdb" => {}
        _ => {}
    }
    let mysql_tls = uses_mysql_tls_options(spec);
    let postgres_tls = uses_postgres_tls_options(spec);
    if mysql_tls {
        schema = schema.extras(mysql_tls_fields());
    }
    if postgres_tls {
        schema = schema.extras(postgres_tls_fields());
    }
    let cassandra_tls = spec.key == "cassandra";
    if cassandra_tls {
        schema = schema.extras(cassandra_tls_fields());
    }
    if mysql_tls || postgres_tls {
        schema.extras(tls_file_fields_always())
    } else if cassandra_tls {
        schema
    } else {
        schema.extras(tls_file_fields())
    }
}

fn schema_for_file(spec: DatabaseTypeSpec) -> ConnectionFormSchema {
    let mut schema = ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("数据库文件"), tr("数据库文件路径"))
        .port(FormVisibility::Never, tr("端口"))
        .username(FormVisibility::Never, tr("用户名"), "")
        .password(FormVisibility::Never, tr("密码"), "")
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .ssl(FormVisibility::Never)
        .save_password(FormVisibility::Never);

    match spec.key {
        "sqlite" => {
            schema = schema
                .password(FormVisibility::Always, tr("加密密钥"), tr("可选"))
                .save_password(FormVisibility::Always);
        }
        "duckdb" => {
            schema = schema.extra(
                text(
                    "duckdb.initScript",
                    tr("初始化脚本"),
                    "INSTALL httpfs; LOAD httpfs;",
                    FieldTarget::Top("init_script"),
                )
                .hint(tr("打开数据库后执行的 SQL。")),
            );
        }
        "h2" => {
            schema = schema
                .host(
                    FormVisibility::Always,
                    tr("数据库文件 / 主机地址"),
                    tr("数据库文件路径或主机地址"),
                )
                .port(FormVisibility::When("h2.mode", "tcp"), tr("端口"))
                .username(FormVisibility::Always, tr("用户名"), "sa")
                .password(FormVisibility::Always, tr("密码"), "")
                .save_password(FormVisibility::Always)
                .extra(
                    choice(
                        "h2.mode",
                        tr("模式"),
                        "file",
                        &[("file", tr("文件")), ("tcp", "TCP")],
                        FieldTarget::Special("h2.mode"),
                    )
                    .leading(),
                )
                .extra(
                    choice(
                        "h2.profile",
                        "Driver",
                        "auto",
                        &[
                            ("auto", "Auto"),
                            ("h2-v1", "H2 1.x"),
                            ("h2-v2", "H2 2.0–2.1"),
                            ("h2-v3", "H2 2.2+"),
                            ("custom", tr("自定义 JAR")),
                        ],
                        FieldTarget::Special("h2.profile"),
                    )
                    .leading(),
                )
                .extra(
                    text(
                        "h2.driverPaths",
                        tr("JDBC 驱动路径"),
                        tr("每行一个 JAR 路径"),
                        FieldTarget::Special("h2.driverPaths"),
                    )
                    .when("h2.profile", "custom"),
                )
                .extra(
                    text(
                        "h2.driverClass",
                        tr("JDBC 驱动类"),
                        "org.h2.Driver",
                        FieldTarget::Special("h2.driverClass"),
                    )
                    .when("h2.profile", "custom"),
                );
        }
        "access" => {
            schema = schema
                .host(
                    FormVisibility::Always,
                    tr("数据库文件"),
                    "/path/to/database.accdb",
                )
                .username(FormVisibility::Always, tr("用户名（可选）"), "")
                .password(FormVisibility::Always, tr("密码（可选）"), "")
                .save_password(FormVisibility::Always);
        }
        _ => {}
    }
    schema
}

fn schema_for_jdbc(spec: DatabaseTypeSpec) -> ConnectionFormSchema {
    let is_dremio = spec.key == "dremio";
    ConnectionFormSchema::new()
        .host(
            FormVisibility::Always,
            tr("JDBC URL"),
            if is_dremio {
                "jdbc:dremio:direct=127.0.0.1:31010"
            } else {
                "jdbc:mysql://127.0.0.1:3306/db"
            },
        )
        .port(FormVisibility::Never, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .ssl(FormVisibility::Never)
        .extra(
            text(
                "jdbc.driverClass",
                tr("JDBC 驱动类"),
                if is_dremio {
                    "com.dremio.jdbc.Driver"
                } else {
                    "com.mysql.cj.jdbc.Driver"
                },
                FieldTarget::Top("jdbc_driver_class"),
            )
            .section(tr("JDBC 驱动")),
        )
        .extra(
            text(
                "jdbc.driverPaths",
                tr("JDBC 驱动路径"),
                tr("每行一个 JAR 路径"),
                FieldTarget::Top("jdbc_driver_paths"),
            )
            .hint(tr("留空使用内置驱动；自定义驱动可填写多个 JAR。")),
        )
        .extra(text(
            "sql.urlParams",
            tr("连接参数"),
            "key=value&key2=value2",
            FieldTarget::Top("url_params"),
        ))
}

fn schema_for_mq(key: &str) -> ConnectionFormSchema {
    let mut schema = ConnectionFormSchema::new()
        .host(FormVisibility::Never, tr("主机地址"), "")
        .port(FormVisibility::Never, tr("端口"))
        .username(FormVisibility::Never, tr("用户名"), "")
        .password(FormVisibility::Never, tr("密码"), "")
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .ssl(FormVisibility::Never)
        .save_password(FormVisibility::Never);

    match key {
        "kafka" => {
            schema = schema
                .extra(
                    choice(
                        "mq.kafka.source",
                        tr("连接来源"),
                        "bootstrap",
                        &[
                            ("bootstrap", tr("Bootstrap 服务器")),
                            ("zookeeper", "ZooKeeper"),
                        ],
                        FieldTarget::Special("mq.kafka.source"),
                    )
                    .leading(),
                )
                .extra(
                    text(
                        "mq.kafka.bootstrap",
                        tr("Bootstrap 服务器"),
                        "broker1:9092,broker2:9092",
                        FieldTarget::Special("mq.kafka.bootstrap"),
                    )
                    .when("mq.kafka.source", "bootstrap")
                    .required()
                    .section(tr("Kafka")),
                )
                .extra(
                    text(
                        "mq.kafka.zookeeper",
                        tr("ZooKeeper 服务器"),
                        "zk-1:2181,zk-2:2181/kafka",
                        FieldTarget::Special("mq.kafka.zookeeper"),
                    )
                    .when("mq.kafka.source", "zookeeper")
                    .required()
                    .section(tr("Kafka")),
                )
                .extra(choice(
                    "mq.kafka.security",
                    tr("安全协议"),
                    "PLAINTEXT",
                    &[
                        ("PLAINTEXT", "PLAINTEXT"),
                        ("SSL", "SSL"),
                        ("SASL_PLAINTEXT", "SASL_PLAINTEXT"),
                        ("SASL_SSL", "SASL_SSL"),
                    ],
                    FieldTarget::Special("mq.kafka.security"),
                ));
        }
        "rocketmq" => {
            schema = schema
                .extra(
                    choice(
                        "mq.rocketmq.mode",
                        tr("连接模式"),
                        "remoting",
                        &[("remoting", "Remoting"), ("proxy", "Proxy (gRPC)")],
                        FieldTarget::Special("mq.rocketmq.mode"),
                    )
                    .leading(),
                )
                .extra(
                    text(
                        "mq.rocketmq.proxyEndpoint",
                        tr("Proxy 地址"),
                        "proxy.example.com:8081",
                        FieldTarget::Special("mq.rocketmq.proxyEndpoint"),
                    )
                    .when("mq.rocketmq.mode", "proxy")
                    .required()
                    .section("RocketMQ"),
                )
                .extra(
                    checkbox(
                        "mq.rocketmq.proxyTls",
                        tr("Proxy 使用 TLS"),
                        false,
                        FieldTarget::Special("mq.rocketmq.proxyTls"),
                    )
                    .when("mq.rocketmq.mode", "proxy"),
                )
                .extra(
                    checkbox(
                        "mq.rocketmq.management",
                        tr("启用管理接口"),
                        false,
                        FieldTarget::Special("mq.rocketmq.management"),
                    )
                    .when("mq.rocketmq.mode", "proxy"),
                )
                .extra(
                    text(
                        "mq.rocketmq.namesrv",
                        tr("NameServer 地址"),
                        "nameserver1:9876;nameserver2:9876",
                        FieldTarget::Special("mq.rocketmq.namesrv"),
                    )
                    .when("mq.rocketmq.mode", "remoting")
                    .required()
                    .section("RocketMQ"),
                )
                .extra(text(
                    "mq.rocketmq.cluster",
                    tr("集群名称"),
                    "DefaultCluster",
                    FieldTarget::Special("mq.rocketmq.cluster"),
                ));
        }
        "rabbitmq" => {
            schema = schema
                .extra(
                    text(
                        "mq.rabbitmq.addresses",
                        tr("AMQP 地址"),
                        "amqp://user:pass@rabbit1:5672,rabbit2:5672",
                        FieldTarget::Special("mq.rabbitmq.addresses"),
                    )
                    .leading()
                    .required(),
                )
                .extra(
                    text(
                        "mq.rabbitmq.vhost",
                        tr("虚拟主机"),
                        "/",
                        FieldTarget::Special("mq.rabbitmq.vhost"),
                    )
                    .leading(),
                )
                .extra(
                    text(
                        "mq.rabbitmq.adminUrl",
                        tr("管理接口地址"),
                        "http://127.0.0.1:15672",
                        FieldTarget::Special("mq.rabbitmq.adminUrl"),
                    )
                    .hint(tr("用于管理队列、交换机和连接；留空时从 AMQP 地址推断。"))
                    .section("RabbitMQ"),
                );
        }
        "mq" | "pulsar" => {
            schema = schema.extra(
                text(
                    "mq.pulsar.adminUrl",
                    tr("管理接口地址"),
                    "http://127.0.0.1:8080",
                    FieldTarget::Special("mq.pulsar.adminUrl"),
                )
                .leading()
                .required()
                .section("Apache Pulsar"),
            );
        }
        _ => {}
    }

    let auth_options: &[(&str, &str)] = if key == "kafka" {
        &[
            ("none", tr("无")),
            ("basic", tr("账号密码")),
            ("kerberos", "Kerberos"),
        ]
    } else if key == "mq" || key == "pulsar" {
        &[
            ("none", tr("无")),
            ("token", "Bearer Token"),
            ("basic", tr("账号密码")),
            ("apiKey", "API Key"),
        ]
    } else {
        &[("none", tr("无")), ("basic", tr("账号密码"))]
    };
    schema = schema
        .extra(
            choice(
                "mq.auth",
                tr("认证"),
                "none",
                auth_options,
                FieldTarget::Special("mq.auth"),
            )
            .section(tr("认证")),
        )
        .extra(
            secret(
                "mq.token",
                "Token",
                tr("留空则保留原密码"),
                FieldTarget::Special("mq.token"),
            )
            .when("mq.auth", "token"),
        )
        .extra(
            text(
                "mq.apiKeyHeader",
                tr("API Key 请求头"),
                "X-API-Key",
                FieldTarget::Special("mq.apiKeyHeader"),
            )
            .when("mq.auth", "apiKey"),
        )
        .extra(
            secret(
                "mq.apiKeyValue",
                tr("API Key 值"),
                tr("留空则保留原密码"),
                FieldTarget::Special("mq.apiKeyValue"),
            )
            .when("mq.auth", "apiKey"),
        )
        .extra(
            text(
                "mq.username",
                if key == "rocketmq" {
                    tr("用户名 / Access Key")
                } else {
                    tr("用户名")
                },
                "",
                FieldTarget::Special("mq.username"),
            )
            .when("mq.auth", "basic"),
        )
        .extra(
            secret(
                "mq.password",
                if key == "rocketmq" {
                    tr("密码 / Secret Key")
                } else {
                    tr("密码")
                },
                tr("留空则保留原密码"),
                FieldTarget::Special("mq.password"),
            )
            .when("mq.auth", "basic"),
        )
        .extra(checkbox(
            "mq.tlsSkipVerify",
            tr("跳过 TLS 证书校验"),
            false,
            FieldTarget::Special("mq.tlsSkipVerify"),
        ));
    if key == "kafka" {
        schema = schema
            .extra(
                choice(
                    "mq.kafka.sasl",
                    tr("SASL 机制"),
                    "PLAIN",
                    &[
                        ("PLAIN", "PLAIN"),
                        ("SCRAM-SHA-256", "SCRAM-SHA-256"),
                        ("SCRAM-SHA-512", "SCRAM-SHA-512"),
                        ("GSSAPI", "GSSAPI"),
                    ],
                    FieldTarget::Special("mq.kafka.sasl"),
                )
                .when("mq.auth", "basic"),
            )
            .extra(
                text(
                    "mq.kerberos.principal",
                    "Principal",
                    "user@EXAMPLE.COM",
                    FieldTarget::Special("mq.kerberos.principal"),
                )
                .when("mq.auth", "kerberos"),
            )
            .extra(
                text(
                    "mq.kerberos.keytab",
                    "Keytab",
                    "/etc/security/user.keytab",
                    FieldTarget::Special("mq.kerberos.keytab"),
                )
                .when("mq.auth", "kerberos"),
            )
            .extra(
                text(
                    "mq.kerberos.service",
                    tr("服务名"),
                    "kafka",
                    FieldTarget::Special("mq.kerberos.service"),
                )
                .when("mq.auth", "kerberos"),
            )
            .extra(
                text(
                    "mq.kerberos.krb5",
                    "krb5.conf",
                    "/etc/krb5.conf",
                    FieldTarget::Special("mq.kerberos.krb5"),
                )
                .when("mq.auth", "kerberos"),
            )
            .extra(
                text(
                    "mq.kafka.tlsCa",
                    tr("CA 证书"),
                    "/certs/ca.pem",
                    FieldTarget::Special("mq.kafka.tlsCa"),
                )
                .when("mq.kafka.security", "SSL"),
            )
            .extra(
                text(
                    "mq.kafka.tlsClientCert",
                    tr("客户端证书"),
                    "/certs/client.crt",
                    FieldTarget::Special("mq.kafka.tlsClientCert"),
                )
                .when("mq.kafka.security", "SSL"),
            )
            .extra(
                text(
                    "mq.kafka.tlsClientKey",
                    tr("客户端私钥"),
                    "/certs/client.key",
                    FieldTarget::Special("mq.kafka.tlsClientKey"),
                )
                .when("mq.kafka.security", "SSL"),
            );
    }
    schema
}

fn schema_for_mqtt() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("Broker 地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("Broker 端口"))
        .username(FormVisibility::Never, tr("用户名"), "")
        .password(FormVisibility::Never, tr("密码"), "")
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .ssl(FormVisibility::Never)
        .save_password(FormVisibility::Never)
        .extra(
            text(
                "mqtt.clientId",
                "Client ID",
                "omdb-desktop",
                FieldTarget::Special("mqtt.clientId"),
            ),
        )
        .extra(
            choice(
                "mqtt.protocol",
                tr("协议版本"),
                "v5",
                &[
                    ("v5", "MQTT 5.0"),
                    ("v4", "MQTT 3.1.1"),
                    ("v3", "MQTT 3.1"),
                ],
                FieldTarget::Special("mqtt.protocol"),
            ),
        )
        .extra(
            choice(
                "mqtt.transport",
                tr("传输层"),
                "tcp",
                &[("tcp", "TCP"), ("websocket", "WebSocket")],
                FieldTarget::Special("mqtt.transport"),
            ),
        )
        .extra(
            text(
                "mqtt.wsPath",
                tr("WebSocket 路径"),
                "/mqtt",
                FieldTarget::Special("mqtt.wsPath"),
            )
            .when("mqtt.transport", "websocket"),
        )
        .extra(
            choice(
                "mqtt.auth",
                tr("认证"),
                "none",
                &[
                    ("none", tr("无")),
                    ("password", tr("账号密码")),
                    ("certificate", tr("证书")),
                ],
                FieldTarget::Special("mqtt.auth"),
            )
            .section(tr("认证")),
        )
        .extra(
            text(
                "mqtt.username",
                tr("用户名"),
                "",
                FieldTarget::Special("mqtt.username"),
            )
            .when("mqtt.auth", "password"),
        )
        .extra(
            secret(
                "mqtt.password",
                tr("密码"),
                tr("留空则保留原密码"),
                FieldTarget::Special("mqtt.password"),
            )
            .when("mqtt.auth", "password"),
        )
        .extra(
            text(
                "mqtt.caCert",
                tr("CA 证书"),
                "/path/to/ca.pem",
                FieldTarget::Special("mqtt.caCert"),
            ).browse()
            .when("mqtt.auth", "certificate"),
        )
        .extra(
            text(
                "mqtt.clientCert",
                tr("客户端证书"),
                "/path/to/client.crt",
                FieldTarget::Special("mqtt.clientCert"),
            ).browse()
            .when("mqtt.auth", "certificate"),
        )
        .extra(
            text(
                "mqtt.clientKey",
                tr("客户端私钥"),
                "/path/to/client.key",
                FieldTarget::Special("mqtt.clientKey"),
            ).browse()
            .when("mqtt.auth", "certificate"),
        )
        .extra(
            checkbox(
                "mqtt.tls",
                tr("启用 TLS"),
                false,
                FieldTarget::Special("mqtt.tls"),
            )
            .section(tr("TLS 与超时")),
        )
        .extra(
            checkbox(
                "mqtt.tlsSkipVerify",
                tr("跳过 TLS 证书校验"),
                false,
                FieldTarget::Special("mqtt.tlsSkipVerify"),
            )
            .when("mqtt.tls", "true"),
        )
        .extra(number(
            "mqtt.keepAlive",
            "Keep Alive",
            "60",
            "60",
            FieldTarget::Special("mqtt.keepAlive"),
        ))
        .extra(number(
            "mqtt.connectTimeout",
            tr("连接超时（秒）"),
            "30",
            "30",
            FieldTarget::Special("mqtt.connectTimeout"),
        ))
        .extra(number(
            "mqtt.maxPacket",
            tr("最大报文（字节）"),
            "16777216",
            "16777216",
            FieldTarget::Special("mqtt.maxPacket"),
        ))
}

fn schema_for_consul() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Never, tr("主机地址"), "")
        .port(FormVisibility::Never, tr("端口"))
        .username(FormVisibility::Never, tr("用户名"), "")
        .password(FormVisibility::Never, tr("密码"), "")
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .ssl(FormVisibility::Never)
        .save_password(FormVisibility::Never)
        .extra(
            text(
                "consul.serverAddr",
                tr("服务地址"),
                "http://127.0.0.1:8500",
                FieldTarget::Special("consul.serverAddr"),
            )
            .leading()
            .required(),
        )
        .extra(
            secret(
                "consul.token",
                tr("ACL Token"),
                tr("留空则保留原 Token"),
                FieldTarget::Special("consul.token"),
            )
            .leading(),
        )
        .extra(text(
            "consul.datacenter",
            tr("数据中心"),
            "dc1",
            FieldTarget::Special("consul.datacenter"),
        ))
        .extra(text(
            "consul.namespace",
            tr("命名空间"),
            "default",
            FieldTarget::Special("consul.namespace"),
        ))
        .extra(text(
            "consul.partition",
            tr("分区"),
            "default",
            FieldTarget::Special("consul.partition"),
        ))
        .extra(text(
            "consul.agentNode",
            tr("Agent 目标节点"),
            "consul-client-1",
            FieldTarget::Special("consul.agentNode"),
        ))
        .extra(text(
            "consul.agentAddress",
            tr("Agent 目标地址"),
            "127.0.0.1",
            FieldTarget::Special("consul.agentAddress"),
        ))
        .extra(choice(
            "consul.consistency",
            tr("一致性"),
            "default",
            &[
                ("default", tr("默认")),
                ("stale", tr("Stale")),
                ("consistent", tr("Consistent")),
            ],
            FieldTarget::Special("consul.consistency"),
        ))
        .extra(checkbox(
            "consul.tlsSkipVerify",
            tr("跳过 TLS 证书校验"),
            false,
            FieldTarget::Special("consul.tlsSkipVerify"),
        ))
        .extra(text(
            "consul.caCert",
            tr("CA 证书路径"),
            "/path/to/ca.pem",
            FieldTarget::Top("ca_cert_path"),
        ).browse())
        .extra(text(
            "consul.clientCert",
            tr("客户端证书"),
            "/path/to/client.crt",
            FieldTarget::Top("client_cert_path"),
        ).browse())
        .extra(text(
            "consul.clientKey",
            tr("客户端私钥"),
            "/path/to/client.key",
            FieldTarget::Top("client_key_path"),
        ).browse())
}

fn schema_for_redis() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机 / 首个节点"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "default")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Always, tr("数据库索引"), "0")
        .ssl(FormVisibility::Always)
        .extra(
            choice(
                "redis.mode",
                tr("连接模式"),
                "standalone",
                &[
                    ("standalone", tr("单机")),
                    ("sentinel", tr("哨兵")),
                    ("cluster", tr("集群")),
                ],
                FieldTarget::Special("redis.mode"),
            )
            .leading(),
        )
        .extra(
            text(
                "redis.sentinelNodes",
                tr("哨兵节点"),
                "sentinel-1:26379\nsentinel-2:26379",
                FieldTarget::Special("redis.sentinelNodes"),
            )
            .when("redis.mode", "sentinel"),
        )
        .extra(
            text(
                "redis.sentinelMaster",
                tr("哨兵主节点名"),
                "mymaster",
                FieldTarget::Special("redis.sentinelMaster"),
            )
            .when("redis.mode", "sentinel"),
        )
        .extra(
            text(
                "redis.sentinelUsername",
                tr("哨兵用户名"),
                "",
                FieldTarget::Special("redis.sentinelUsername"),
            )
            .when("redis.mode", "sentinel"),
        )
        .extra(
            secret(
                "redis.sentinelPassword",
                tr("哨兵密码"),
                tr("留空则保留原密码"),
                FieldTarget::Special("redis.sentinelPassword"),
            )
            .when("redis.mode", "sentinel"),
        )
        .extra(
            checkbox(
                "redis.sentinelTls",
                tr("哨兵使用 TLS"),
                false,
                FieldTarget::Special("redis.sentinelTls"),
            )
            .when("redis.mode", "sentinel"),
        )
        .extra(
            text(
                "redis.clusterNodes",
                tr("集群节点"),
                "redis-1:6379\nredis-2:6379",
                FieldTarget::Special("redis.clusterNodes"),
            )
            .when("redis.mode", "cluster"),
        )
        .extra(text(
            "redis.keySeparator",
            tr("键分隔符"),
            ":",
            FieldTarget::Top("redis_key_separator"),
        ))
        .extra(text(
            "redis.keyFilter",
            tr("默认键过滤"),
            "order:*",
            FieldTarget::Top("redis_key_filter"),
        ))
        .extra(
            text(
                "redis.keyTemplates",
                tr("键模板"),
                tr("每行一个模式，例如 user:{id}:profile"),
                FieldTarget::Special("redis.keyTemplates"),
            )
            .hint(tr("用于键浏览器快速跳转，每行一个模式。")),
        )
        .extra(
            number(
                "redis.scanPageSize",
                tr("SCAN 分页大小"),
                "1000",
                "1000",
                FieldTarget::Top("redis_scan_page_size"),
            )
            .hint(tr("键浏览器每次 SCAN 返回的键数量，范围 200–10000。"))
            .section(tr("对象浏览")),
        )
        .extras(redis_tls_fields())
        .extras(tls_file_fields())
}

fn schema_for_mongodb() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(
            FormVisibility::When("mongo.mode", "form"),
            tr("主机地址"),
            "127.0.0.1",
        )
        .port(FormVisibility::When("mongo.mode", "form"), tr("端口"))
        .username(
            FormVisibility::When("mongo.mode", "form"),
            tr("用户名"),
            "",
        )
        .password(
            FormVisibility::When("mongo.mode", "form"),
            tr("密码"),
            "",
        )
        .database(
            FormVisibility::When("mongo.mode", "form"),
            tr("默认数据库"),
            tr("可选"),
        )
        .ssl(FormVisibility::When("mongo.mode", "form"))
        .save_password(FormVisibility::When("mongo.mode", "form"))
        .extra(
            choice(
                "mongo.driver",
                tr("驱动模式"),
                "auto",
                &[("auto", tr("自动")), ("legacy", tr("兼容模式"))],
                FieldTarget::Special("mongo.driver"),
            )
            .leading(),
        )
        .extra(
            choice(
                "mongo.mode",
                tr("连接方式"),
                "form",
                &[("form", tr("表单")), ("url", "URL")],
                FieldTarget::Special("mongo.mode"),
            )
            .leading(),
        )
        .extra(
            text(
                "mongo.url",
                "URL",
                "mongodb+srv://user:pass@cluster.mongodb.net/mydb",
                FieldTarget::Special("mongo.url"),
            )
            .when("mongo.mode", "url")
            .leading()
            .required(),
        )
        .extra(
            text(
                "mongo.authDb",
                tr("认证数据库"),
                "admin",
                FieldTarget::Special("mongo.authDb"),
            )
            .when("mongo.mode", "form"),
        )
        .extra(
            choice(
                "mongo.authMechanism",
                tr("认证机制"),
                "default",
                &[
                    ("default", tr("默认")),
                    ("SCRAM-SHA-1", "SCRAM-SHA-1"),
                    ("SCRAM-SHA-256", "SCRAM-SHA-256"),
                    ("MONGODB-OIDC", "MONGODB-OIDC"),
                ],
                FieldTarget::Special("mongo.authMechanism"),
            )
            .when("mongo.mode", "form"),
        )
        .extra(
            checkbox(
                "mongo.retryWrites",
                tr("启用 Retry Writes"),
                true,
                FieldTarget::Special("mongo.retryWrites"),
            )
            .when("mongo.mode", "form"),
        )
        .extra(
            checkbox(
                "mongo.tlsAllowInvalid",
                tr("允许无效 TLS 证书"),
                false,
                FieldTarget::Special("mongo.tlsAllowInvalid"),
            )
            .when("ssl", "true"),
        )
        .extra(
            text(
                "mongo.caCert",
                tr("CA 证书路径"),
                "/path/to/ca.pem",
                FieldTarget::Top("ca_cert_path"),
            )
            .browse()
            .when("ssl", "true"),
        )
        .extra(
            text(
                "mongo.urlParams",
                tr("连接参数"),
                "replicaSet=rs0&authSource=admin",
                FieldTarget::Special("mongo.urlParams"),
            )
            .when("mongo.mode", "form"),
        )
}

fn schema_for_influxdb() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(
            FormVisibility::When("influx.version", "1"),
            tr("用户名"),
            "",
        )
        .password(FormVisibility::Always, tr("密码 / Token"), "")
        .database(FormVisibility::Always, tr("数据库 / Bucket"), tr("可选"))
        .ssl(FormVisibility::Always)
        .extra(
            choice(
                "influx.version",
                tr("版本"),
                "2",
                &[("1", "InfluxDB 1.x"), ("2", "InfluxDB 2.x")],
                FieldTarget::Special("influx.version"),
            )
            .leading(),
        )
        .extra(
            text(
                "influx.org",
                "Organization",
                "my-org",
                FieldTarget::Special("influx.org"),
            )
            .when("influx.version", "2"),
        )
        .extra(text(
            "influx.urlParams",
            tr("连接参数"),
            "precision=ns",
            FieldTarget::Top("url_params"),
        ))
        .extras(tls_file_fields())
}

fn schema_for_influxdb3() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Never, tr("用户名"), "")
        .password(FormVisibility::Always, "Token", tr("可选"))
        .database(FormVisibility::Always, tr("默认数据库"), tr("可选"))
        .ssl(FormVisibility::Always)
        .extra(text(
            "influx.basePath",
            tr("路径前缀"),
            "/influxdb",
            FieldTarget::External("basePath"),
        ))
        .extra(text(
            "influx.urlParams",
            tr("连接参数"),
            "key=value",
            FieldTarget::Top("url_params"),
        ))
        .extras(tls_file_fields())
}

fn schema_for_cnosdb() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "root")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Always, tr("默认数据库"), tr("可选"))
        .ssl(FormVisibility::Always)
        .extra(
            text(
                "cnosdb.tenant",
                tr("租户"),
                "cnosdb",
                FieldTarget::External("tenant"),
            )
            .hint(tr("CnosDB 租户名，留空默认使用 cnosdb。")),
        )
        .extra(text(
            "sql.urlParams",
            tr("连接参数"),
            "key=value",
            FieldTarget::Top("url_params"),
        ))
        .extras(tls_file_fields())
}

fn schema_for_hbase() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), tr("可选"))
        .password(FormVisibility::Always, tr("密码"), tr("可选"))
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .ssl(FormVisibility::Always)
        .extras(tls_file_fields())
}

fn schema_for_manticoresearch() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "root")
        .password(FormVisibility::Always, tr("密码"), tr("可选"))
        .database(FormVisibility::Always, tr("默认数据库"), tr("可选"))
        .ssl(FormVisibility::Never)
}

fn schema_for_victoriametrics() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .extra(
            text(
                "victoria.apiPath",
                tr("API 路径"),
                "/prometheus",
                FieldTarget::Special("victoria.apiPath"),
            ),
        )
        .extra(
            text(
                "victoria.lookback",
                tr("回看窗口"),
                "1h",
                FieldTarget::Special("victoria.lookback"),
            ),
        )
}

fn schema_for_turso() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(
            FormVisibility::Always,
            tr("数据库 URL"),
            "libsql://your-db.turso.io",
        )
        .port(FormVisibility::Never, tr("端口"))
        .username(FormVisibility::Never, tr("用户名"), "")
        .password(FormVisibility::Always, "Auth Token", "")
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .ssl(FormVisibility::Never)
        .extra(
            text(
                "sql.urlParams",
                tr("连接参数"),
                "key=value",
                FieldTarget::Top("url_params"),
            ),
        )
}

fn schema_for_cloudflare_d1() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, "Account ID", "account-id")
        .port(FormVisibility::Never, tr("端口"))
        .username(FormVisibility::Never, tr("用户名"), "")
        .password(FormVisibility::Always, "API Token", "")
        .database(FormVisibility::Always, "Database ID", "database-id")
        .ssl(FormVisibility::Never)
}

fn schema_for_salesforce() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(
            FormVisibility::Always,
            "Instance URL",
            "https://your-org.my.salesforce.com",
        )
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Never, tr("用户名"), "")
        .password(
            FormVisibility::When("salesforce.auth", "token"),
            tr("访问令牌"),
            "",
        )
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .ssl(FormVisibility::Always)
        .extra(
            choice(
                "salesforce.auth",
                tr("认证方式"),
                "token",
                &[
                    ("token", tr("访问令牌")),
                    ("oauth", "OAuth"),
                    ("device", tr("设备码")),
                    ("password", tr("账号密码")),
                ],
                FieldTarget::Special("salesforce.auth"),
            )
            .leading(),
        )
        .extra(choice(
            "salesforce.environment",
            tr("环境"),
            "production",
            &[
                ("production", tr("生产环境")),
                ("sandbox", tr("沙箱")),
                ("custom", tr("自定义")),
            ],
            FieldTarget::Special("salesforce.environment"),
        ))
        .extra(
            text(
                "salesforce.loginUrl",
                tr("登录 URL"),
                "https://login.salesforce.com",
                FieldTarget::Special("salesforce.loginUrl"),
            )
            .when("salesforce.environment", "custom"),
        )
        .extra(
            text(
                "salesforce.clientId",
                "Client ID",
                "",
                FieldTarget::Special("salesforce.clientId"),
            )
            .hint(tr("OAuth / 设备码 / 账号密码模式需要 Connected App 的 Client ID。")),
        )
        .extra(secret(
            "salesforce.clientSecret",
            "Client Secret",
            tr("可选"),
            FieldTarget::Special("salesforce.clientSecret"),
        ))
        .extra(
            text(
                "salesforce.username",
                tr("用户名"),
                "",
                FieldTarget::Special("salesforce.username"),
            )
            .when("salesforce.auth", "password"),
        )
        .extra(
            secret(
                "salesforce.password",
                tr("密码"),
                "",
                FieldTarget::Special("salesforce.password"),
            )
            .when("salesforce.auth", "password"),
        )
}

fn schema_for_search(spec: DatabaseTypeSpec) -> ConnectionFormSchema {
    let mut schema = ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "")
        .password(FormVisibility::Always, tr("密码 / API Key"), "")
        .database(FormVisibility::Always, tr("索引 / 数据库"), tr("可选"))
        .ssl(FormVisibility::Always);

    if matches!(spec.key, "elasticsearch" | "easysearch") {
        schema = schema
            .extra(
                choice(
                    "es.mode",
                    tr("连接模式"),
                    "direct",
                    &[
                        ("direct", tr("直连")),
                        ("kibana", tr("Kibana 代理")),
                    ],
                    FieldTarget::Special("es.mode"),
                )
                .leading(),
            )
            .extra(
                choice(
                    "es.auth",
                    tr("认证方式"),
                    "basic",
                    &[("basic", tr("账号密码")), ("apiKey", "API Key")],
                    FieldTarget::Special("es.auth"),
                )
                .leading(),
            )
            .extra(
                text(
                    "es.kibanaBasePath",
                    tr("Kibana 基础路径"),
                    "/kibana/s/default",
                    FieldTarget::Special("es.kibanaBasePath"),
                )
                .when("es.mode", "kibana"),
            )
            .extra(text(
                "es.connectivityPath",
                tr("连通性检查路径"),
                "/_cluster/health",
                FieldTarget::Special("es.connectivityPath"),
            ))
            .extra(text(
                "es.indexGrouping",
                tr("索引分组模式"),
                "^(.*)-\\d{4}\\.\\d{2}\\.\\d{2}$",
                FieldTarget::Special("es.indexGrouping"),
            ));
        if spec.key == "elasticsearch" {
            // Lives on the advanced page, above the shared timing controls, as
            // upstream draws it.
            schema = schema.extra(
                checkbox(
                    "es.connectivityCheckDisabled",
                    tr("关闭连通性检查"),
                    false,
                    FieldTarget::Special("es.connectivityCheckDisabled"),
                )
                .hint(tr(
                    "开启后连接与测试都不发探活请求，直接视为可连。用于账号对根路径和任何检查路径都无权限、或集群间权限不统一的情况。",
                )),
            );
        }
    } else if spec.key == "meilisearch" {
        schema = schema
            .host(
                FormVisibility::Always,
                tr("服务地址"),
                "http://127.0.0.1:7700",
            )
            .port(FormVisibility::Never, tr("端口"))
            .username(FormVisibility::Never, tr("用户名"), "")
            .password(FormVisibility::Always, "API Key", "")
            .database(FormVisibility::Never, tr("默认数据库"), "")
            .ssl(FormVisibility::Never);
    }
    schema.extras(tls_file_fields())
}

fn schema_for_dynamodb() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(
            FormVisibility::Always,
            tr("Endpoint"),
            "dynamodb.us-east-1.amazonaws.com",
        )
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, "Access Key ID", "")
        .password(FormVisibility::Always, "Secret Access Key", "")
        .database(FormVisibility::Always, "Region", "us-east-1")
        .ssl(FormVisibility::Always)
        .extra(
            secret(
                "dynamodb.sessionToken",
                "Session Token",
                tr("可选"),
                FieldTarget::Top("connection_string"),
            ),
        )
}

fn schema_for_etcd() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .extra(
            choice(
                "etcd.api",
                "API",
                "v3",
                &[("v3", "v3 (etcd 3.x)"), ("v2", "v2 (etcd 2.x)")],
                FieldTarget::Special("etcd.api"),
            )
            .leading(),
        )
        .extra(
            text(
                "etcd.endpoints",
                tr("Endpoints"),
                "http://127.0.0.1:2379\nhttps://etcd-2:2379",
                FieldTarget::Top("etcd_endpoints"),
            )
            .hint(tr("留空使用主机和端口；多个地址用换行或逗号分隔。")),
        )
        .extras(tls_file_fields())
}

fn schema_for_zookeeper() -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Never, tr("默认数据库"), "")
        .extra(
            text(
                "zk.connectString",
                tr("连接串"),
                "127.0.0.1:2181\nzk-2:2181",
                FieldTarget::External("connectString"),
            )
            .hint(tr("留空使用主机和端口；多个节点用换行或逗号分隔。")),
        )
        .extra(
            choice(
                "zk.auth",
                tr("认证方式"),
                "digest",
                &[("digest", "Digest"), ("sasl_digest", "SASL Digest")],
                FieldTarget::External("authScheme"),
            ),
        )
}

fn schema_for_analytics(spec: DatabaseTypeSpec) -> ConnectionFormSchema {
    let mut schema = ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Always, tr("默认数据库"), tr("可选"))
        .ssl(FormVisibility::Always)
        .extra(text(
            "sql.urlParams",
            tr("连接参数"),
            "key=value",
            FieldTarget::Top("url_params"),
        ));
    if spec.key == "tdengine" {
        schema = schema
            .username(FormVisibility::Always, tr("用户名"), "root")
            .password(FormVisibility::Always, tr("密码"), "taosdata");
    }
    schema.extras(tls_file_fields())
}

fn schema_for_graph(spec: DatabaseTypeSpec) -> ConnectionFormSchema {
    let mut schema = ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Always, tr("数据库 / 索引"), tr("可选"))
        .ssl(FormVisibility::Always);

    if spec.key == "nebula" {
        schema = schema
            .username(FormVisibility::Always, tr("用户名"), "root")
            .extra(
                choice(
                    "nebula.version",
                    tr("版本"),
                    "auto",
                    &[("auto", tr("自动")), ("v3", "NebulaGraph 3.x")],
                    FieldTarget::Special("nebula.version"),
                )
                .leading(),
            );
    }
    if matches!(spec.key, "qdrant" | "weaviate" | "chromadb") {
        schema = schema
            .host(
                FormVisibility::Always,
                tr("服务地址"),
                "http://127.0.0.1:6333",
            )
            .port(FormVisibility::Never, tr("端口"))
            .username(FormVisibility::Never, tr("用户名"), "")
            .password(FormVisibility::Always, tr("API Key"), "")
            .ssl(FormVisibility::Never);
    }
    if spec.key == "milvus" {
        schema = schema
            .username(FormVisibility::Never, tr("用户名"), "")
            .password(FormVisibility::Always, "Token", "");
    }
    schema.extras(tls_file_fields())
}

fn schema_for_lightweight(_spec: DatabaseTypeSpec) -> ConnectionFormSchema {
    ConnectionFormSchema::new()
        .host(FormVisibility::Always, tr("主机地址"), "127.0.0.1")
        .port(FormVisibility::Always, tr("端口"))
        .username(FormVisibility::Always, tr("用户名"), "")
        .password(FormVisibility::Always, tr("密码"), "")
        .database(FormVisibility::Always, tr("默认数据库"), "main")
        .ssl(FormVisibility::Always)
        .extra(text(
            "sql.urlParams",
            tr("连接参数"),
            "key=value",
            FieldTarget::Top("url_params"),
        ))
        .extras(tls_file_fields())
}

fn schema_for_base(spec: DatabaseTypeSpec) -> ConnectionFormSchema {
    if spec.db_type == "jdbc" {
        return schema_for_jdbc(spec);
    }
    if spec.local_file {
        return schema_for_file(spec);
    }
    match spec.db_type {
        "nacos" => ConnectionFormSchema::new()
            .host(FormVisibility::Never, tr("主机地址"), "")
            .port(FormVisibility::Never, tr("端口"))
            .username(FormVisibility::Never, tr("用户名"), "")
            .password(FormVisibility::Never, tr("密码"), "")
            .database(FormVisibility::Never, tr("默认数据库"), "")
            .ssl(FormVisibility::Never)
            .save_password(FormVisibility::Always),
        "mq" => schema_for_mq(spec.key),
        "mqtt" => schema_for_mqtt(),
        "consul" => schema_for_consul(),
        "redis" => schema_for_redis(),
        "mongodb" => schema_for_mongodb(),
        "influxdb" => schema_for_influxdb(),
        "influxdb3" => schema_for_influxdb3(),
        "cnosdb" => schema_for_cnosdb(),
        "victoriametrics" => schema_for_victoriametrics(),
        "turso" => schema_for_turso(),
        "cloudflare-d1" => schema_for_cloudflare_d1(),
        "salesforce" => schema_for_salesforce(),
        "dynamodb" => schema_for_dynamodb(),
        "hbase" => schema_for_hbase(),
        "manticoresearch" => schema_for_manticoresearch(),
        "etcd" => schema_for_etcd(),
        "zookeeper" => schema_for_zookeeper(),
        "elasticsearch" | "easysearch" | "meilisearch" | "solr" | "couchdb" => {
            schema_for_search(spec)
        }
        "clickhouse" | "databend" | "tdengine" | "questdb" | "iotdb" | "rqlite" => {
            schema_for_analytics(spec)
        }
        "neo4j" | "nebula" | "qdrant" | "milvus" | "weaviate" | "chromadb" => {
            schema_for_graph(spec)
        }
        "spanner" => schema_for_sql(spec),
        "mysql" | "postgres" | "sqlserver" | "oracle" | "firebird" | "db2"
        | "informix" | "dameng" | "kingbase" | "opengauss" | "gbase" | "highgo"
        | "cassandra" | "iris" | "snowflake" | "trino" | "prestosql" | "hive"
        | "kyuubi" | "impala" | "spark" | "kylin" | "ignite" | "ignite3"
        | "goldendb" | "gaussdb" | "kwdb" | "uxdb" | "yashandb" | "vastbase"
        | "transwarp" | "argo" | "sundb" | "oscar" | "xugu" | "bigquery"
        | "databricks" | "redshift" | "starrocks" | "tidb" | "oceanbase" | "polardb"
        | "mariadb" | "dolt" | "cockroachdb" => schema_for_sql(spec),
        _ => schema_for_lightweight(spec),
    }
}

/// Driver-manifest traits used by the advanced page's conditional rows.
fn type_is_schema_aware(spec: DatabaseTypeSpec) -> bool {
    matches!(
        spec.db_type,
        "postgres"
            | "duckdb"
            | "sqlserver"
            | "oracle"
            | "redshift"
            | "dameng"
            | "kingbase"
            | "highgo"
            | "uxdb"
            | "vastbase"
            | "databend"
            | "gaussdb"
            | "kwdb"
            | "yashandb"
            | "databricks"
            | "saphana"
            | "teradata"
            | "vertica"
            | "exasol"
            | "opengauss"
            | "gbase"
            | "gbase8s"
            | "gbase8c"
            | "h2"
            | "snowflake"
            | "trino"
            | "prestosql"
            | "hive"
            | "argo"
            | "transwarp"
            | "kyuubi"
            | "impala"
            | "db2"
            | "informix"
            | "spanner"
            | "ignite"
            | "ignite3"
            | "sundb"
            | "oscar"
            | "xugu"
            | "iotdb"
            | "iris"
            | "jdbc"
            | "spark"
    ) || spec.key == "oceanbase"
}

fn type_shows_system_databases(spec: DatabaseTypeSpec) -> bool {
    matches!(
        spec.db_type,
        "mysql" | "doris" | "starrocks" | "goldendb"
    )
}

fn type_supports_user_admin(spec: DatabaseTypeSpec) -> bool {
    matches!(
        spec.db_type,
        "mysql"
            | "postgres"
            | "doris"
            | "starrocks"
            | "kingbase"
            | "highgo"
            | "vastbase"
            | "goldendb"
            | "gaussdb"
            | "kwdb"
            | "opengauss"
            | "xugu"
    )
}

fn type_is_direct_sidebar(spec: DatabaseTypeSpec) -> bool {
    matches!(
        spec.db_type,
        "redis"
            | "etcd"
            | "zookeeper"
            | "consul"
            | "mongodb"
            | "dynamodb"
            | "elasticsearch"
            | "easysearch"
            | "meilisearch"
            | "solr"
            | "milvus"
            | "qdrant"
            | "weaviate"
            | "chromadb"
            | "mq"
            | "mqtt"
            | "nacos"
            | "plugin"
    )
}

pub(crate) fn schema_for(spec: DatabaseTypeSpec) -> ConnectionFormSchema {
    let mut schema = schema_for_base(spec);
    schema.extras.extend(tunnel_fields());
    schema.extras.extend(advanced_fields());
    schema.extras.push(text(
        "notes.note",
        tr("备注"),
        "",
        FieldTarget::Top("note"),
    ));
    schema
}

fn config_string_at(config: Option<&serde_json::Value>, target: FieldTarget) -> Option<String> {
    let config = config?;
    let value = match target {
        FieldTarget::Top(key) => config.get(key),
        FieldTarget::External(key) => config.get("external_config")?.get(key),
        FieldTarget::ExternalExtra(key) => config
            .get("external_config")?
            .get("extra")?
            .get(key),
        FieldTarget::ExternalTls(key) => config
            .get("external_config")?
            .get("tls")?
            .get(key),
        FieldTarget::Special(_) => None,
    }?;
    match value {
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Bool(flag) => Some(flag.to_string()),
        serde_json::Value::Number(number) => Some(number.to_string()),
        serde_json::Value::Array(values) => Some(
            values
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    }
}

fn config_bool_at(config: Option<&serde_json::Value>, target: FieldTarget) -> Option<bool> {
    let config = config?;
    match target {
        FieldTarget::Top(key) => config.get(key).and_then(serde_json::Value::as_bool),
        FieldTarget::External(key) => config
            .get("external_config")?
            .get(key)
            .and_then(serde_json::Value::as_bool),
        FieldTarget::ExternalExtra(key) => config
            .get("external_config")?
            .get("extra")?
            .get(key)
            .and_then(serde_json::Value::as_bool),
        FieldTarget::ExternalTls(key) => config
            .get("external_config")?
            .get("tls")?
            .get(key)
            .and_then(serde_json::Value::as_bool),
        FieldTarget::Special(_) => None,
    }
}

fn special_value(config: Option<&serde_json::Value>, key: &str) -> Option<String> {
    let config = config?;
    let external = config.get("external_config");
    let external_str = |name: &str| {
        external
            .and_then(|value| value.get(name))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    };
    let external_bool = |name: &str| {
        external
            .and_then(|value| value.get(name))
            .and_then(serde_json::Value::as_bool)
            .map(|flag| flag.to_string())
    };
    let extra_str = |name: &str| {
        external
            .and_then(|value| value.get("extra"))
            .and_then(|value| value.get(name))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    };
    let extra_bool = |name: &str| {
        external
            .and_then(|value| value.get("extra"))
            .and_then(|value| value.get(name))
            .and_then(serde_json::Value::as_bool)
            .map(|flag| flag.to_string())
    };
    let top_str = |name: &str| {
        config
            .get(name)
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
    };
    let top_u64 = |name: &str| config.get(name).and_then(serde_json::Value::as_u64);
    let top_bool = |name: &str| {
        config.get(name).and_then(serde_json::Value::as_bool).unwrap_or(false)
    };
    let layer = |kind: &str| {
        config
            .get("transport_layers")
            .and_then(serde_json::Value::as_array)
            .and_then(|layers| {
                layers.iter().find(|layer| {
                    layer.get("type").and_then(serde_json::Value::as_str) == Some(kind)
                })
            })
    };
    let layer_str = |kind: &str, name: &str| {
        layer(kind)
            .and_then(|layer| layer.get(name))
            .and_then(|value| match value {
                serde_json::Value::String(text) => Some(text.clone()),
                serde_json::Value::Number(number) => Some(number.to_string()),
                serde_json::Value::Bool(flag) => Some(flag.to_string()),
                _ => None,
            })
    };
    let layer_bool = |kind: &str, name: &str| {
        layer(kind)
            .and_then(|layer| layer.get(name))
            .and_then(serde_json::Value::as_bool)
            .map(|flag| flag.to_string())
    };
    let url_params = || {
        top_str("url_params")
            .or_else(|| top_str("connection_string"))
            .unwrap_or_default()
    };
    let param = |name: &str| {
        url_params()
            .split('&')
            .filter_map(|part| part.split_once('='))
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.to_string())
    };
    match key {
        "tls.mysqlMode" => Some(mysql_mode_from_params(&url_params(), top_bool("ssl")).to_string()),
        "tls.mysqlCleartext" => Some(mysql_cleartext_enabled(&url_params()).to_string()),
        "tls.postgresMode" => {
            Some(postgres_mode_from_params(&url_params(), top_bool("ssl")).to_string())
        }
        "tls.postgresLegacy" => Some(url_param_is_true(&url_params(), "legacy_tls").to_string()),
        "tls.redisInsecure" => Some(
            (url_param_is_true(&url_params(), "insecure")
                || url_param_is_true(&url_params(), "tls_insecure")
                || url_param_is_true(&url_params(), "accept_invalid_certs"))
                .to_string(),
        ),
        "mongo.driver" => Some(
            if top_str("driver_profile").as_deref() == Some("mongodb-legacy") {
                "legacy".to_string()
            } else {
                "auto".to_string()
            },
        ),
        "mongo.mode" => Some(
            if top_str("connection_string")
                .filter(|value| !value.trim().is_empty())
                .is_some()
            {
                "url".to_string()
            } else {
                "form".to_string()
            },
        ),
        "mongo.url" => top_str("connection_string"),
        "mongo.authDb" => param("authSource").or_else(|| Some("admin".to_string())),
        "mongo.authMechanism" => param("authMechanism").or_else(|| Some("default".to_string())),
        "mongo.retryWrites" => param("retryWrites")
            .map(|value| value != "false")
            .or(Some(true))
            .map(|flag| flag.to_string()),
        "mongo.tlsAllowInvalid" => param("tlsAllowInvalidCertificates")
            .map(|value| value == "true")
            .or(Some(false))
            .map(|flag| flag.to_string()),
        "mongo.urlParams" => top_str("url_params"),
        "mq.auth" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("kind"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .or_else(|| Some("none".to_string())),
        "mq.username" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("username"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "mq.kafka.source" => extra_str("connectionSource").or_else(|| Some("bootstrap".to_string())),
        "mq.kafka.bootstrap" => extra_str("bootstrapServers"),
        "mq.kafka.zookeeper" => extra_str("zookeeperServers"),
        "mq.kafka.security" => extra_str("securityProtocol").or_else(|| Some("PLAINTEXT".to_string())),
        "mq.kafka.sasl" => extra_str("saslMechanism").or_else(|| Some("PLAIN".to_string())),
        "mq.rocketmq.mode" => extra_str("connectionMode").or_else(|| Some("remoting".to_string())),
        "mq.rocketmq.proxyEndpoint" => extra_str("proxyEndpoint"),
        "mq.rocketmq.proxyTls" => extra_bool("proxyTls"),
        "mq.rocketmq.management" => extra_bool("managementEnabled"),
        "mq.rocketmq.namesrv" => extra_str("namesrvAddr"),
        "mq.rocketmq.cluster" => extra_str("clusterName"),
        "mq.rabbitmq.addresses" => extra_str("addresses"),
        "mq.rabbitmq.vhost" => extra_str("virtualHost"),
        "mq.rabbitmq.adminUrl" => external_str("adminUrl"),
        "mq.pulsar.adminUrl" => external_str("adminUrl").or_else(|| Some("http://127.0.0.1:8080".to_string())),
        "mq.token" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("token"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "mq.apiKeyHeader" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("header"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .or_else(|| Some("X-API-Key".to_string())),
        "mq.apiKeyValue" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("value"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "mq.tlsSkipVerify" => external_bool("tlsSkipVerify"),
        "mq.kafka.tlsCa" => extra_str("tlsCaCertPath"),
        "mq.kafka.tlsClientCert" => extra_str("tlsClientCertPath"),
        "mq.kafka.tlsClientKey" => extra_str("tlsClientKeyPath"),
        "mqtt.clientId" => external_str("clientId"),
        "mqtt.protocol" => external_str("protocolVersion").or_else(|| Some("v5".to_string())),
        "mqtt.transport" => external_str("transport").or_else(|| Some("tcp".to_string())),
        "mqtt.wsPath" => external_str("wsPath"),
        "mqtt.auth" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("kind"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .or_else(|| Some("none".to_string())),
        "mqtt.username" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("username"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "mqtt.caCert" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("caCertPath"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "mqtt.clientCert" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("clientCertPath"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "mqtt.clientKey" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("clientKeyPath"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "mqtt.tls" => external_bool("tls"),
        "mqtt.tlsSkipVerify" => external_bool("tlsSkipVerify"),
        "mqtt.keepAlive" => external_str("keepAliveSecs").or_else(|| Some("60".to_string())),
        "mqtt.connectTimeout" => {
            external_str("connectTimeoutSecs").or_else(|| Some("30".to_string()))
        }
        "mqtt.maxPacket" => {
            external_str("maxPacketSizeBytes").or_else(|| Some("16777216".to_string()))
        }
        "consul.serverAddr" => external_str("serverAddr"),
        "consul.datacenter" => external_str("datacenter"),
        "consul.namespace" => external_str("namespace"),
        "consul.partition" => external_str("partition"),
        "consul.agentNode" => external
            .and_then(|value| value.get("agentTarget"))
            .and_then(|value| value.get("node"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "consul.agentAddress" => external
            .and_then(|value| value.get("agentTarget"))
            .and_then(|value| value.get("address"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "consul.consistency" => {
            external_str("consistency").or_else(|| Some("default".to_string()))
        }
        "consul.tlsSkipVerify" => external_bool("tlsSkipVerify"),
        "redis.mode" => {
            top_str("redis_connection_mode").or_else(|| Some("standalone".to_string()))
        }
        "redis.sentinelNodes" => top_str("redis_sentinel_nodes"),
        "redis.sentinelMaster" => top_str("redis_sentinel_master"),
        "redis.sentinelUsername" => top_str("redis_sentinel_username"),
        "redis.keyTemplates" => config
            .get("redis_key_templates")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            }),
        "influx.version" => external_str("version").or_else(|| Some("2".to_string())),
        "influx.basePath" => external_str("basePath"),
        "influx.org" => external_str("org"),
        "victoria.apiPath" => external_str("apiPath"),
        "victoria.lookback" => external_str("lookback"),
        "salesforce.auth" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("mode"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                external
                    .and_then(|value| value.get("auth"))
                    .and_then(|value| value.get("refreshToken"))
                    .and_then(serde_json::Value::as_str)
                    .filter(|token| !token.is_empty())
                    .map(|_| "oauth".to_string())
            })
            .or_else(|| Some("token".to_string())),
        "salesforce.environment" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("environment"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .or_else(|| Some("production".to_string())),
        "salesforce.loginUrl" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("loginUrl"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "salesforce.clientId" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("clientId"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "salesforce.clientSecret" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("clientSecret"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "salesforce.username" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("username"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "salesforce.password" => external
            .and_then(|value| value.get("auth"))
            .and_then(|value| value.get("password"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
        "es.mode" => external_str("mode").or_else(|| Some("direct".to_string())),
        "es.auth" => external_str("authType").or_else(|| Some("basic".to_string())),
        "es.kibanaBasePath" => external_str("kibanaBasePath"),
        "es.connectivityPath" => external_str("connectivityCheckPath"),
        "gaussdb.mode" => {
            if top_str("driver_profile").as_deref() == Some("gaussdb-m") {
                Some("m-jdbc".to_string())
            } else if external
                .and_then(|value| value.get("gaussdbProductProfile"))
                .and_then(serde_json::Value::as_str)
                == Some("huawei-dws")
            {
                Some("dws".to_string())
            } else {
                Some("native".to_string())
            }
        }
        "gaussdb.targetServerType" => external
            .and_then(|value| value.get("gaussdbTargetServerType"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .or_else(|| Some("any".to_string())),
        "es.connectivityCheckDisabled" => external
            .and_then(|value| value.get("connectivityCheckDisabled"))
            .and_then(|value| match value {
                serde_json::Value::Bool(flag) => Some(flag.to_string()),
                serde_json::Value::String(text) => Some(text.clone()),
                _ => None,
            }),
        "es.indexGrouping" => external_str("indexGroupingPattern"),
        "etcd.api" => Some(
            if top_str("driver_profile").as_deref() == Some("etcd-v2") {
                "v2".to_string()
            } else {
                "v3".to_string()
            },
        ),
        "h2.mode" => external_str("h2Mode").or_else(|| {
            let host = top_str("host").unwrap_or_default();
            let port = config
                .get("port")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            Some(
                if host.starts_with("jdbc:h2:tcp://") || host.starts_with("tcp://") || port != 0 {
                    "tcp".to_string()
                } else {
                    "file".to_string()
                },
            )
        }),
        "h2.profile" => Some(
            match top_str("driver_profile").as_deref() {
                Some("h2-v1") => "h2-v1",
                Some("h2-v2") | Some("h2-legacy") => "h2-v2",
                Some("h2-v3") => "h2-v3",
                Some("h2-custom") => "custom",
                _ => "auto",
            }
            .to_string(),
        ),
        "h2.driverPaths" => config
            .get("jdbc_driver_paths")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            }),
        "h2.driverClass" => top_str("jdbc_driver_class"),
        "oracle.connectionType" => {
            top_str("oracle_connection_type").or_else(|| Some("service_name".to_string()))
        }
        "oracle.driverMode" => Some(
            if top_str("driver_profile").as_deref() == Some("oci") {
                "oci".to_string()
            } else {
                "thin".to_string()
            },
        ),
        "oracle.sysdba" => config
            .get("sysdba")
            .and_then(serde_json::Value::as_bool)
            .map(|flag| flag.to_string()),
        "oracle.tnsAdmin" => top_str("oracle_oci_tns_admin"),
        "sqlserver.driverMode" => Some(
            if top_str("driver_profile").as_deref() == Some("sqlserver-legacy") {
                "legacy".to_string()
            } else {
                "auto".to_string()
            },
        ),
        "dameng.driverMode" => Some(
            if top_str("driver_profile").as_deref() == Some("dameng-custom") {
                "custom".to_string()
            } else {
                "builtin".to_string()
            },
        ),
        "oceanbase.mode" => Some(
            if top_str("db_type").as_deref() == Some("oceanbase-oracle") {
                "oracle".to_string()
            } else {
                "mysql".to_string()
            },
        ),
        "gbase.version" => Some(
            match top_str("db_type").as_deref() {
                Some("gbase8s") => "gbase8s",
                Some("gbase8c") => "gbase8c",
                _ => "gbase8a",
            }
            .to_string(),
        ),
        "firebird.charset" => param("charset"),
        "mysql.charset" => param("charset").or_else(|| Some("default".to_string())),
        "tunnel.ssh.enabled" => Some(
            layer("ssh")
                .and_then(|layer| layer.get("enabled"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or_else(|| layer("ssh").is_some())
                .to_string(),
        ),
        "tunnel.ssh.host" => layer_str("ssh", "host"),
        "tunnel.ssh.port" => layer_str("ssh", "port"),
        "tunnel.ssh.user" => layer_str("ssh", "user"),
        "tunnel.ssh.auth" => {
            let method = layer_str("ssh", "auth_method").unwrap_or_default();
            if !method.is_empty() {
                Some(method)
            } else if layer_bool("ssh", "use_ssh_agent").as_deref() == Some("true") {
                Some("agent".to_string())
            } else if layer_str("ssh", "key_path").is_some_and(|path| !path.is_empty()) {
                Some("key".to_string())
            } else {
                Some("password".to_string())
            }
        }
        "tunnel.ssh.password" => layer_str("ssh", "password"),
        "tunnel.ssh.keyPath" => layer_str("ssh", "key_path"),
        "tunnel.ssh.keyPassphrase" => layer_str("ssh", "key_passphrase"),
        "tunnel.ssh.agentSock" => layer_str("ssh", "ssh_agent_sock_path"),
        "tunnel.ssh.proxyCommand" => layer_str("ssh", "proxy_command"),
        "tunnel.ssh.localPort" => layer_str("ssh", "local_port"),
        "tunnel.ssh.timeout" => layer_str("ssh", "connect_timeout_secs"),
        "tunnel.ssh.allowExec" => layer_bool("ssh", "allow_exec_channel_proxy"),
        "tunnel.http.enabled" => Some(
            layer("http_tunnel")
                .and_then(|layer| layer.get("enabled"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or_else(|| layer("http_tunnel").is_some())
                .to_string(),
        ),
        "tunnel.http.url" => layer_str("http_tunnel", "url"),
        "tunnel.http.token" => layer_str("http_tunnel", "token"),
        "tunnel.http.protocol" => layer_str("http_tunnel", "protocol").map(|protocol| {
            if protocol == "dbx_tcp" {
                "omdb_tcp".to_string()
            } else {
                protocol
            }
        }),
        "tunnel.http.timeout" => layer_str("http_tunnel", "connect_timeout_secs"),
        "advanced.connectScope" => {
            let global = crate::load_settings().global_connect_timeout_secs;
            Some(
                if top_u64("connect_timeout_secs").unwrap_or(global) == global {
                    "global".to_string()
                } else {
                    "current".to_string()
                },
            )
        }
        "advanced.connectTimeout" => top_str("connect_timeout_secs").or_else(|| {
            Some(
                crate::load_settings()
                    .global_connect_timeout_secs
                    .to_string(),
            )
        }),
        "advanced.queryScope" => {
            let global = crate::load_settings().global_query_timeout_secs;
            Some(
                if top_u64("query_timeout_secs").unwrap_or(global) == global {
                    "global".to_string()
                } else {
                    "current".to_string()
                },
            )
        }
        "advanced.queryTimeout" => top_str("query_timeout_secs").or_else(|| {
            Some(crate::load_settings().global_query_timeout_secs.to_string())
        }),
        "advanced.writeTimeout" => {
            let value = external.and_then(|external| external.get("writeTimeoutSecs"));
            value
                .and_then(|value| match value {
                    serde_json::Value::Number(number) => Some(number.to_string()),
                    serde_json::Value::String(text) => Some(text.clone()),
                    _ => None,
                })
                .or_else(|| Some("0".to_string()))
        }
        "advanced.productionScope" => Some(production_scope_value(Some(config)).to_string()),
        "advanced.productionDatabases" => config
            .get("production_databases")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            }),
        "advanced.productionBadgeScope" => {
            top_str("production_badge_scope").or_else(|| Some("database".to_string()))
        }
        "advanced.idleDisconnectEnabled" => Some(
            (top_u64("idle_disconnect_secs").unwrap_or(0) > 0).to_string(),
        ),
        "advanced.keepaliveEnabled" => Some(
            (top_u64("keepalive_interval_secs").unwrap_or(30) > 0).to_string(),
        ),
        "jdbc.driverClass" => top_str("jdbc_driver_class"),
        "jdbc.driverPaths" => config
            .get("jdbc_driver_paths")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            }),
        "nebula.version" => Some(
            if top_str("driver_profile").as_deref() == Some("nebula-v3") {
                "v3".to_string()
            } else {
                "auto".to_string()
            },
        ),
        _ => None,
    }
}

/// Load-side production toggle: on for canonical `is_production`, and for
/// legacy desktop configs that stored only a non-empty selected database list.
pub(crate) fn production_toggle_value(config: Option<&serde_json::Value>) -> bool {
    config.is_some_and(|config| {
        config
            .get("is_production")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
            || config
                .get("production_databases")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|values| !values.is_empty())
    })
}

/// Load-side production scope: `selected` whenever the stored list is
/// non-empty, regardless of `is_production`.
pub(crate) fn production_scope_value(config: Option<&serde_json::Value>) -> &'static str {
    if config
        .and_then(|config| config.get("production_databases"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|values| !values.is_empty())
    {
        "selected"
    } else {
        "all"
    }
}

pub(crate) fn build_fields(
    spec: DatabaseTypeSpec,
    window: &mut Window,
    cx: &mut App,
    config: Option<&serde_json::Value>,
) -> Vec<FormFieldState> {
    let schema = schema_for(spec);
    // Which advanced toggles a type actually honours follows the driver
    // manifest's traits/capabilities, the same gates upstream's dialog uses.
    let schema_aware = type_is_schema_aware(spec);
    let system_databases = type_shows_system_databases(spec);
    let user_admin = type_supports_user_admin(spec);
    let direct_sidebar = type_is_direct_sidebar(spec);
    schema
        .extras
        .into_iter()
        .filter(|field| match field.key {
            "advanced.showNativeJobs" => {
                matches!(spec.db_type, "oracle" | "dameng") || spec.key == "oceanbase"
            }
            "advanced.showUserAdmin" => user_admin,
            "advanced.showSystemSchemas" => schema_aware || system_databases,
            "advanced.autoLoadAllTables" => !direct_sidebar,
            "advanced.docsNotesPath" => schema_aware,
            _ => true,
        })
        .map(|mut spec| {
            if spec.key == "advanced.showSystemSchemas" && schema_aware {
                spec.label = tr("显示系统 Schema");
                spec.hint = Some(tr(
                    "为当前连接在侧边栏和 Schema 选择器中显示内置/元数据 Schema。",
                ));
            }
            let prefilled = match spec.target {
                FieldTarget::Special(key) => special_value(config, key),
                target => config_string_at(config, target),
            };
            let bool_value = if spec.key == "advanced.production" {
                Some(production_toggle_value(config))
            } else {
                config_bool_at(config, spec.target)
            };
            match spec.kind {
                ExtraKind::Text | ExtraKind::Number => {
                    let value = prefilled
                        .filter(|value| !value.is_empty())
                        .unwrap_or_else(|| spec.default.to_string());
                    let input = cx.new(|cx| {
                        let mut state =
                            InputState::new(window, cx).placeholder(spec.placeholder);
                        if !value.is_empty() {
                            state.set_value(value.clone(), window, cx);
                        }
                        state
                    });
                    FormFieldState {
                        spec,
                        input: Some(input),
                        value: String::new(),
                    }
                }
                ExtraKind::Password => {
                    let placeholder = if config.is_some() && prefilled.is_some() {
                        tr("留空则保留原密码")
                    } else {
                        spec.placeholder
                    };
                    let input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .masked(true)
                            .placeholder(placeholder)
                    });
                    FormFieldState {
                        spec,
                        input: Some(input),
                        value: String::new(),
                    }
                }
                ExtraKind::Info => FormFieldState {
                    spec,
                    input: None,
                    value: String::new(),
                },
                ExtraKind::Choice => {
                    let value = prefilled
                        .filter(|value| !value.is_empty())
                        .unwrap_or_else(|| spec.default.to_string());
                    FormFieldState {
                        spec,
                        input: None,
                        value,
                    }
                }
                ExtraKind::Checkbox => {
                    let value = bool_value
                        .map(|flag| flag.to_string())
                        .or_else(|| {
                            prefilled
                                .filter(|value| value == "true" || value == "false")
                        })
                        .unwrap_or_else(|| spec.default.to_string());
                    FormFieldState {
                        spec,
                        input: None,
                        value,
                    }
                }
            }
        })
        .collect()
}

pub(crate) fn update_common_placeholders(
    dialog: &NewConnectionDialog,
    window: &mut Window,
    cx: &mut App,
) {
    let schema = schema_for(dialog.selected);
    dialog
        .host
        .update(cx, |state, cx| state.set_placeholder(schema.host_placeholder, window, cx));
    dialog
        .port
        .update(cx, |state, cx| state.set_placeholder(schema.port_label, window, cx));
    dialog.username.update(cx, |state, cx| {
        state.set_placeholder(
            if schema.username_placeholder.is_empty() {
                schema.username_label
            } else {
                schema.username_placeholder
            },
            window,
            cx,
        )
    });
    let keep_saved_password =
        dialog.editing_config.is_some() && dialog.original.type_key == dialog.selected.key;
    let password_placeholder = if keep_saved_password {
        tr("留空则保留原密码")
    } else if schema.password_placeholder.is_empty() {
        schema.password_label
    } else {
        schema.password_placeholder
    };
    dialog.password.update(cx, |state, cx| {
        state.set_placeholder(password_placeholder, window, cx)
    });
    dialog.database.update(cx, |state, cx| {
        state.set_placeholder(schema.database_placeholder, window, cx)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_database_type_has_unique_form_fields() {
        for spec in DATABASE_TYPES {
            let schema = schema_for(*spec);
            let mut seen = HashSet::new();
            for field in &schema.extras {
                assert!(
                    seen.insert(field.key),
                    "{} defines duplicate form field {}",
                    spec.key,
                    field.key
                );
            }
            if spec.key != "nacos" {
                assert!(
                    schema.host != FormVisibility::Never
                        || schema.port != FormVisibility::Never
                        || !schema.extras.is_empty(),
                    "{} has no visible connection fields",
                    spec.key
                );
            }
        }
    }

    #[test]
    fn mysql_tls_mode_patches_canonical_parameters() {
        let params = apply_tls_option("charset=utf8mb4", "tls.mysqlMode", "verify_identity");
        assert_eq!(
            params,
            "charset=utf8mb4&require_ssl=true&verify_ca=true&verify_identity=true"
        );
        assert_eq!(
            mysql_mode_from_params(&params, true),
            "verify_identity"
        );
        let disabled = apply_tls_option(&params, "tls.mysqlMode", "disabled");
        assert_eq!(disabled, "charset=utf8mb4&ssl-mode=disabled");
        assert_eq!(mysql_mode_from_params(&disabled, false), "disabled");
    }

    #[test]
    fn tls_options_round_trip_through_url_parameters() {
        let cleartext = apply_tls_option("", "tls.mysqlCleartext", "true");
        assert_eq!(cleartext, "enable_cleartext_plugin=true");
        assert_eq!(mysql_cleartext_enabled(&cleartext), true);

        let postgres = apply_tls_option("sslmode=prefer", "tls.postgresMode", "verify-full");
        assert_eq!(postgres, "sslmode=verify-full");
        assert_eq!(postgres_mode_from_params(&postgres, true), "verify-full");

        let legacy = apply_tls_option(&postgres, "tls.postgresLegacy", "true");
        assert_eq!(legacy, "sslmode=verify-full&legacy_tls=true");
        assert!(url_param_is_true(&legacy, "legacy_tls"));
    }

    #[test]
    fn missing_driver_errors_name_the_install_key() {
        assert_eq!(
            missing_driver_key(
                "neo4j driver is not installed. Please install it from the Driver Manager."
            ),
            Some("neo4j".to_string())
        );
        assert_eq!(
            missing_driver_key(
                "DuckDB driver is not installed. Please install it from the Driver Manager or set OMDB_DUCKDB_DRIVER_PATH."
            ),
            Some("duckdb".to_string())
        );
        assert_eq!(
            missing_driver_key(
                "sqlite-worker driver for remote platform 'x86_64-unknown-linux-gnu' is not installed."
            ),
            Some("sqlite-worker".to_string())
        );
        assert_eq!(
            missing_driver_key(
                "h2 driver jar is invalid or corrupt. Please reinstall it from the Driver Manager."
            ),
            Some("h2".to_string())
        );
        assert_eq!(
            missing_driver_key(
                "JRE 21 runtime is not installed. Please install it from the Driver Manager."
            ),
            None
        );
    }
}
