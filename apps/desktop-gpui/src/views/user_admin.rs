//! Database users and grants, opened from the sidebar utility entry.

use crate::*;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::form::Field;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::Disableable;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarStyles, ScrollbarThumbStyle};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::AnimationExt as _;

/// The users drawer shares the table inspector's proportions: a wide default,
/// a minimum that still fits the table picker, and a cap that leaves the users
/// list readable.
const USER_ADMIN_DRAWER_DEFAULT: f32 = 0.40;
const USER_ADMIN_DRAWER_MIN: f32 = 0.30;
const USER_ADMIN_DRAWER_MAX: f32 = 0.60;

/// The data table's scrollbar thumb: 4 px, flush, square-ish — the users list
/// scrolls with the same bar as the grid rather than the library's wider one.
fn slim_thumb(thumb: ScrollbarThumbStyle) -> ScrollbarThumbStyle {
    thumb.width(px(4.)).inset(px(0.)).radius(px(1.))
}

fn slim_scrollbar(styles: ScrollbarStyles) -> ScrollbarStyles {
    styles
        .thumb(slim_thumb)
        .thumb_hover(slim_thumb)
        .thumb_active(slim_thumb)
        .track(|track| track.width(px(4.)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dialect {
    MySql,
    Postgres,
}

pub(crate) fn dialect_for_connection(connection: &Connection) -> Option<Dialect> {
    match connection.db_type.to_ascii_lowercase().as_str() {
        "mysql" => Some(Dialect::MySql),
        "postgres" => Some(Dialect::Postgres),
        _ => None,
    }
}

pub(crate) fn entry_visible(connection: &Connection) -> bool {
    connection
        .config
        .get("show_user_admin")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
        && dialect_for_connection(connection).is_some()
}

#[derive(Clone)]
struct AdminUser {
    name: String,
    host: String,
    cells: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PanelMode {
    Grants,
    Create,
    Edit,
    Password,
    Grant,
    Revoke,
    /// The drawer's per-database privilege editor (MySQL).
    Privileges,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GrantScope {
    Global,
    Database,
    Schema,
    Table,
    Role,
}

struct Preview {
    /// One grant can span several databases, so the preview and the execution
    /// work on a list; the panel shows it joined the way it will run.
    statements: Vec<String>,
    confirm_production: bool,
    /// Whether this specific preview targets a production database (or a
    /// connection marked production-wide).
    target_production: bool,
}

/// How a database row in the privilege editor is granted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PrivLevel {
    ReadWrite,
    ReadOnly,
    Ddl,
    Dml,
    Custom,
}

impl PrivLevel {
    const ALL: [PrivLevel; 5] = [
        PrivLevel::ReadWrite,
        PrivLevel::ReadOnly,
        PrivLevel::Ddl,
        PrivLevel::Dml,
        PrivLevel::Custom,
    ];

    fn label(self) -> &'static str {
        match self {
            PrivLevel::ReadWrite => tr("读写"),
            PrivLevel::ReadOnly => tr("只读"),
            PrivLevel::Ddl => tr("仅 DDL"),
            PrivLevel::Dml => tr("仅 DML"),
            PrivLevel::Custom => tr("自定义"),
        }
    }
}

/// Whether the row's grant covers the whole database or only chosen tables.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PrivScope {
    All,
    Selected,
}

struct PrivDatabase {
    /// Empty for the 全局 (*.*) row.
    name: String,
    global: bool,
    checked: bool,
    level: PrivLevel,
    custom: std::collections::HashSet<&'static str>,
    scope: PrivScope,
    tables: Vec<String>,
    tables_loading: bool,
    tables_loaded: bool,
    selected_tables: std::collections::HashSet<String>,
    picker_open: bool,
    error: Option<String>,
}

impl PrivDatabase {
    fn new(name: String, global: bool) -> Self {
        Self {
            name,
            global,
            checked: false,
            level: PrivLevel::ReadWrite,
            custom: std::collections::HashSet::new(),
            scope: PrivScope::All,
            tables: Vec::new(),
            tables_loading: false,
            tables_loaded: false,
            selected_tables: std::collections::HashSet::new(),
            picker_open: false,
            error: None,
        }
    }
}

pub(crate) struct UserAdminView {
    connection: Connection,
    dialect: Dialect,
    users: Vec<AdminUser>,
    selected: Option<usize>,
    search: Entity<InputState>,
    /// The users table's own scroll offset, so its bars can be drawn the way
    /// the data table draws its own.
    table_scroll: ScrollHandle,
    loading_users: bool,
    busy: bool,
    error: Option<String>,
    mode: PanelMode,
    create_name: Entity<InputState>,
    create_host: Entity<InputState>,
    create_password: Entity<InputState>,
    /// The edit form's rename fields; the password has its own panel.
    edit_name: Entity<InputState>,
    edit_host: Entity<InputState>,
    password_input: Entity<InputState>,
    grant_database: Entity<InputState>,
    grant_schema: Entity<InputState>,
    grant_table: Entity<InputState>,
    grant_role: Entity<InputState>,
    grant_scope: GrantScope,
    grant_privileges: std::collections::HashSet<&'static str>,
    grant_option: bool,
    preview: Option<Preview>,
    /// The right-hand drawer, sized and animated like the table inspector.
    drawer_open: bool,
    drawer_split: f32,
    drawer_split_custom: bool,
    drawer_bounds: Rc<Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    /// The privilege editor's database rows, loaded when the drawer opens.
    priv_databases: Vec<PrivDatabase>,
    priv_loading: bool,
    priv_search: Entity<InputState>,
    priv_table_search: Entity<InputState>,
    priv_grant_option: bool,
}

impl UserAdminView {
    fn new(
        connection: Connection,
        dialect: Dialect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = |window: &mut Window,
                    cx: &mut Context<Self>,
                    placeholder: &'static str| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let search = text(window, cx, tr("搜索用户"));
        cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let priv_search = text(window, cx, tr("搜索数据库"));
        cx.subscribe(&priv_search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let priv_table_search = text(window, cx, tr("搜索表"));
        cx.subscribe(&priv_table_search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let view = Self {
            connection,
            dialect,
            users: Vec::new(),
            selected: None,
            search,
            table_scroll: ScrollHandle::new(),
            loading_users: false,
            busy: false,
            error: None,
            mode: PanelMode::Grants,
            create_name: text(window, cx, tr("用户名")),
            create_host: text(window, cx, "%"),
            create_password: cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .placeholder(tr("密码"))
            }),
            edit_name: text(window, cx, tr("用户名")),
            edit_host: text(window, cx, "%"),
            password_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .placeholder(tr("新密码"))
            }),
            grant_database: text(window, cx, tr("数据库")),
            grant_schema: text(window, cx, "public"),
            grant_table: text(window, cx, tr("表")),
            grant_role: text(window, cx, tr("角色名")),
            grant_scope: if dialect == Dialect::Postgres {
                GrantScope::Database
            } else {
                GrantScope::Global
            },
            grant_privileges: std::collections::HashSet::from(["SELECT"]),
            grant_option: false,
            preview: None,
            drawer_open: false,
            drawer_split: USER_ADMIN_DRAWER_DEFAULT,
            drawer_split_custom: false,
            drawer_bounds: Rc::new(Cell::new(Default::default())),
            priv_databases: Vec::new(),
            priv_loading: false,
            priv_search,
            priv_table_search,
            priv_grant_option: false,
        };
        view
    }

    // ------------------------------------------------------------- data

    fn run_query(
        &self,
        cx: &mut Context<Self>,
        sql: String,
        apply: impl FnOnce(&mut Self, Result<TableData, String>, &mut Context<Self>) + 'static,
    ) {
        let connection = self.connection.clone();
        let task = cx.background_executor().spawn(async move {
            blocking::unblock(move || crate::run_sql(&connection, "", "", &sql, 5000, None)).await
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                apply(this, result, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn users_sql(&self) -> String {
        match self.dialect {
            Dialect::MySql => "SELECT user, host, plugin, password_expired, max_questions, max_updates, max_connections, max_user_connections, ssl_type, ssl_cipher, x509_issuer, x509_subject FROM mysql.user ORDER BY user, host".to_string(),
            Dialect::Postgres => "SELECT rolname, rolcanlogin, rolsuper, rolcreatedb, rolcreaterole, rolreplication, rolbypassrls, rolconnlimit, COALESCE(rolvaliduntil::text, '') FROM pg_roles WHERE rolname NOT LIKE 'pg\\_%' ORDER BY rolname".to_string(),
        }
    }

    fn columns(&self) -> Vec<(&'static str, f32)> {
        match self.dialect {
            Dialect::MySql => vec![
                ("名称", 220.),
                ("用户", 160.),
                ("主机", 100.),
                ("插件", 170.),
                ("密码过期策略", 100.),
                ("最大查询", 80.),
                ("最大更新", 80.),
                ("最大连接数", 90.),
                ("最大用户连接数", 110.),
                ("SSL 类型", 80.),
                ("SSL 密码", 100.),
                ("发布者", 160.),
                ("主旨", 160.),
            ],
            Dialect::Postgres => vec![
                ("名称", 220.),
                ("登录", 80.),
                ("超级用户", 90.),
                ("创建库", 90.),
                ("创建角色", 90.),
                ("复制", 80.),
                ("绕过 RLS", 90.),
                ("连接限制", 90.),
                ("有效期", 180.),
            ],
        }
    }

    pub(crate) fn load_users(&mut self, cx: &mut Context<Self>) {
        if self.loading_users {
            return;
        }
        self.loading_users = true;
        self.error = None;
        cx.notify();
        let sql = self.users_sql();
        let dialect = self.dialect;
        self.run_query(cx, sql, move |this, result, _cx| {
            this.loading_users = false;
            match result {
                Ok(data) => {
                    this.users = data
                        .rows
                        .iter()
                        .filter_map(|row| {
                            let name = row.first()?.as_text()?.to_string();
                            if name.is_empty() {
                                return None;
                            }
                            let row_cells: Vec<String> = row
                                .iter()
                                .map(|cell| cell.display_text("NULL").to_string())
                                .collect();
                            if dialect == Dialect::MySql {
                                let host = row
                                    .get(1)
                                    .map(|cell| cell.display_text("NULL").to_string())
                                    .unwrap_or_default();
                                let mut cells = vec![format!("{}@{}", name, host.clone())];
                                cells.extend(row_cells);
                                Some(AdminUser { name, host, cells })
                            } else {
                                Some(AdminUser {
                                    name,
                                    host: String::new(),
                                    cells: row_cells,
                                })
                            }
                        })
                        .collect();
                    this.selected = (!this.users.is_empty()).then_some(0);
                }
                Err(error) => this.error = Some(error),
            }
        });
    }

    fn select_user(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected == Some(index) {
            return;
        }
        self.selected = Some(index);
        self.mode = PanelMode::Grants;
        self.preview = None;
        self.drawer_open = false;
        cx.notify();
    }

    // ------------------------------------------------------------- SQL

    fn mysql_account(&self, user: &AdminUser) -> String {
        format!(
            "{}@{}",
            mysql_literal(&user.name),
            mysql_literal(&user.host)
        )
    }

    fn account(&self, user: &AdminUser) -> String {
        match self.dialect {
            Dialect::MySql => self.mysql_account(user),
            Dialect::Postgres => pg_ident(&user.name),
        }
    }

    fn create_sql(&self, cx: &App) -> Result<String, String> {
        let name = self.create_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return Err(tr("请填写用户名").to_string());
        }
        let password = self.create_password.read(cx).value().to_string();
        if password.is_empty() {
            return Err(tr("请填写密码").to_string());
        }
        Ok(match self.dialect {
            Dialect::MySql => {
                let host = self.create_host.read(cx).value().trim().to_string();
                let host = if host.is_empty() {
                    "%".to_string()
                } else {
                    host
                };
                format!(
                    "CREATE USER {}@{} IDENTIFIED BY {}",
                    mysql_literal(&name),
                    mysql_literal(&host),
                    mysql_literal(&password)
                )
            }
            Dialect::Postgres => format!(
                "CREATE ROLE {} LOGIN PASSWORD {}",
                pg_ident(&name),
                pg_literal(&password)
            ),
        })
    }

    fn password_sql(&self, cx: &App) -> Result<String, String> {
        let Some(user) = self.selected.and_then(|index| self.users.get(index)) else {
            return Err(tr("请先选择用户").to_string());
        };
        let password = self.password_input.read(cx).value().to_string();
        if password.is_empty() {
            return Err(tr("请填写新密码").to_string());
        }
        Ok(match self.dialect {
            Dialect::MySql => format!(
                "ALTER USER {} IDENTIFIED BY {}",
                self.account(user),
                mysql_literal(&password)
            ),
            Dialect::Postgres => format!(
                "ALTER ROLE {} PASSWORD {}",
                self.account(user),
                pg_literal(&password)
            ),
        })
    }

    fn drop_sql(&self) -> Result<String, String> {
        let Some(user) = self.selected.and_then(|index| self.users.get(index)) else {
            return Err(tr("请先选择用户").to_string());
        };
        Ok(match self.dialect {
            Dialect::MySql => format!("DROP USER {}", self.account(user)),
            Dialect::Postgres => format!("DROP ROLE {}", self.account(user)),
        })
    }

    /// 编辑用户 renames the account: MySQL moves the name and host together
    /// with `RENAME USER`, Postgres has no host and uses `ALTER ROLE ... RENAME
    /// TO`. Anything else about the account keeps its own action (password,
    /// grants), so this form stays a single rename.
    fn edit_sql(&self, cx: &App) -> Result<String, String> {
        let Some(user) = self.selected.and_then(|index| self.users.get(index)) else {
            return Err(tr("请先选择用户").to_string());
        };
        let name = self.edit_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return Err(tr("请填写用户名").to_string());
        }
        match self.dialect {
            Dialect::MySql => {
                let host = self.edit_host.read(cx).value().trim().to_string();
                let host = if host.is_empty() { "%".to_string() } else { host };
                if name == user.name && host == user.host {
                    return Err(tr("用户名和主机没有变化").to_string());
                }
                Ok(format!(
                    "RENAME USER {} TO {}@{}",
                    self.mysql_account(user),
                    mysql_literal(&name),
                    mysql_literal(&host)
                ))
            }
            Dialect::Postgres => {
                if name == user.name {
                    return Err(tr("用户名没有变化").to_string());
                }
                Ok(format!(
                    "ALTER ROLE {} RENAME TO {}",
                    self.account(user),
                    pg_ident(&name)
                ))
            }
        }
    }

    fn available_privileges(&self) -> &'static [&'static str] {
        match (self.dialect, self.grant_scope) {
            (Dialect::MySql, _) => MYSQL_PRIVILEGES,
            (Dialect::Postgres, GrantScope::Database) => POSTGRES_DATABASE_PRIVILEGES,
            (Dialect::Postgres, GrantScope::Schema) => POSTGRES_SCHEMA_PRIVILEGES,
            (Dialect::Postgres, GrantScope::Table) => POSTGRES_TABLE_PRIVILEGES,
            (Dialect::Postgres, GrantScope::Role | GrantScope::Global) => &[],
        }
    }

    fn grant_target(&self, cx: &App) -> Result<String, String> {
        let database = self.grant_database.read(cx).value().trim().to_string();
        let schema = self.grant_schema.read(cx).value().trim().to_string();
        let table = self.grant_table.read(cx).value().trim().to_string();
        match (self.dialect, self.grant_scope) {
            (_, GrantScope::Global) => Ok("*.*".to_string()),
            (Dialect::MySql, GrantScope::Database) => {
                if database.is_empty() {
                    Err(tr("请填写数据库").to_string())
                } else {
                    Ok(format!("{}.*", mysql_ident(&database)))
                }
            }
            (Dialect::MySql, GrantScope::Table) => {
                if database.is_empty() || table.is_empty() {
                    Err(tr("请填写数据库和表").to_string())
                } else {
                    Ok(format!("{}.{}", mysql_ident(&database), mysql_ident(&table)))
                }
            }
            (Dialect::Postgres, GrantScope::Database) => {
                if database.is_empty() {
                    Err(tr("请填写数据库").to_string())
                } else {
                    Ok(format!("DATABASE {}", pg_ident(&database)))
                }
            }
            (Dialect::Postgres, GrantScope::Schema) => {
                if schema.is_empty() {
                    Err(tr("请填写 Schema").to_string())
                } else {
                    Ok(format!("SCHEMA {}", pg_ident(&schema)))
                }
            }
            (Dialect::Postgres, GrantScope::Table) => {
                if schema.is_empty() || table.is_empty() {
                    Err(tr("请填写 Schema 和表").to_string())
                } else {
                    Ok(format!("TABLE {}.{}", pg_ident(&schema), pg_ident(&table)))
                }
            }
            (Dialect::Postgres, GrantScope::Role) => {
                let role = self.grant_role.read(cx).value().trim().to_string();
                if role.is_empty() {
                    Err(tr("请填写角色名").to_string())
                } else {
                    Ok(pg_ident(&role))
                }
            }
            (Dialect::MySql, GrantScope::Schema | GrantScope::Role) => Ok("*.*".to_string()),
        }
    }

    fn privileges_sql(&self, revoke: bool, cx: &App) -> Result<String, String> {
        let Some(user) = self.selected.and_then(|index| self.users.get(index)) else {
            return Err(tr("请先选择用户").to_string());
        };
        let account = self.account(user);
        if self.dialect == Dialect::Postgres && self.grant_scope == GrantScope::Role {
            let role = self.grant_target(cx)?;
            return Ok(if revoke {
                format!("REVOKE {role} FROM {account}")
            } else {
                format!("GRANT {role} TO {account}")
            });
        }
        let mut privileges: Vec<&str> = self.grant_privileges.iter().copied().collect();
        privileges.sort_unstable();
        if privileges.is_empty() {
            return Err(tr("请至少选择一个权限").to_string());
        }
        let target = self.grant_target(cx)?;
        let list = privileges.join(", ");
        let suffix = if !revoke && self.grant_option {
            " WITH GRANT OPTION"
        } else {
            ""
        };
        Ok(if revoke {
            format!("REVOKE {list} ON {target} FROM {account}")
        } else {
            format!("GRANT {list} ON {target} TO {account}{suffix}")
        })
    }

    fn read_only_blocked(&mut self, cx: &mut Context<Self>) -> bool {
        if self.connection.is_read_only() {
            self.error = Some(tr("只读连接，禁止执行写操作").to_string());
            cx.notify();
            return true;
        }
        false
    }

    fn begin_preview(&mut self, statements: Vec<String>, cx: &mut Context<Self>) {
        let production = self.is_production();
        self.begin_preview_with_production(statements, production, cx);
    }

    fn begin_preview_with_production(
        &mut self,
        statements: Vec<String>,
        production: bool,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        self.preview = Some(Preview {
            statements,
            confirm_production: !production,
            target_production: production,
        });
        self.drawer_open = true;
        cx.notify();
    }

    pub(crate) fn begin_privileges(&mut self, revoke: bool, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        self.preview = None;
        self.error = None;
        self.drawer_open = true;
        if self.dialect == Dialect::MySql {
            // MySQL grants are per schema, so the drawer opens the per-database
            // editor; 撤权 is one of its two footer buttons.
            self.mode = PanelMode::Privileges;
            if self.priv_databases.is_empty() {
                self.load_privilege_databases(cx);
            }
        } else {
            self.mode = if revoke {
                PanelMode::Revoke
            } else {
                PanelMode::Grant
            };
            self.grant_privileges.clear();
            if let Some(first) = self.available_privileges().first() {
                self.grant_privileges.insert(*first);
            }
        }
        cx.notify();
    }

    /// Open the create form empty, as 新建用户 does from both the toolbar and
    /// the row's context menu.
    pub(crate) fn begin_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        for input in [&self.create_name, &self.create_host, &self.create_password] {
            input.update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.mode = PanelMode::Create;
        self.preview = None;
        self.error = None;
        self.drawer_open = true;
        cx.notify();
    }

    /// Open the edit form on the selected account, pre-filled with its current
    /// name and host so a rename is a diff from what is on screen.
    pub(crate) fn begin_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        let Some(user) = self.selected.and_then(|index| self.users.get(index)).cloned() else {
            self.error = Some(tr("请先选择用户").to_string());
            cx.notify();
            return;
        };
        self.edit_name
            .update(cx, |state, cx| state.set_value(user.name.clone(), window, cx));
        self.edit_host
            .update(cx, |state, cx| state.set_value(user.host.clone(), window, cx));
        self.mode = PanelMode::Edit;
        self.preview = None;
        self.error = None;
        self.drawer_open = true;
        cx.notify();
    }

    /// 复制用户: a new account starts from the selected one's name and host,
    /// with a `_copy` suffix that is free. The password is left for the user to
    /// type, and privileges are not copied — the create form stays the one
    /// place a new account is defined.
    pub(crate) fn duplicate_user(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        let Some(user) = self.selected.and_then(|index| self.users.get(index)).cloned() else {
            self.error = Some(tr("请先选择用户").to_string());
            cx.notify();
            return;
        };
        let mut copy = format!("{}_copy", user.name);
        let mut ordinal = 2;
        while self.users.iter().any(|other| {
            other.name == copy
                && (self.dialect == Dialect::Postgres || other.host == user.host)
        }) {
            copy = format!("{}_copy{ordinal}", user.name);
            ordinal += 1;
        }
        self.create_name
            .update(cx, |state, cx| state.set_value(copy, window, cx));
        self.create_host
            .update(cx, |state, cx| state.set_value(user.host.clone(), window, cx));
        self.create_password
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.mode = PanelMode::Create;
        self.preview = None;
        self.error = None;
        self.drawer_open = true;
        cx.notify();
    }

    fn preview_create(&mut self, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        match self.create_sql(cx) {
            Ok(sql) => self.begin_preview(vec![sql], cx),
            Err(error) => self.error = Some(error),
        }
    }

    fn preview_password(&mut self, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        match self.password_sql(cx) {
            Ok(sql) => self.begin_preview(vec![sql], cx),
            Err(error) => self.error = Some(error),
        }
    }

    fn preview_edit(&mut self, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        match self.edit_sql(cx) {
            Ok(sql) => self.begin_preview(vec![sql], cx),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }

    fn preview_drop(&mut self, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        match self.drop_sql() {
            Ok(sql) => self.begin_preview(vec![sql], cx),
            Err(error) => self.error = Some(error),
        }
    }

    fn preview_privileges(&mut self, revoke: bool, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        match self.privileges_sql(revoke, cx) {
            Ok(sql) => {
                let production = self.privilege_scope_targets_production(cx);
                self.begin_preview_with_production(vec![sql], production, cx);
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Whether the grant form's current scope can touch production: a database
    /// target is checked by its name, while `*.*` falls back to the
    /// connection-level protection.
    fn privilege_scope_targets_production(&self, cx: &App) -> bool {
        if self.grant_scope == GrantScope::Global {
            return self.is_production();
        }
        let database = self.grant_database.read(cx).value().trim().to_string();
        if database.is_empty() {
            self.is_production()
        } else {
            self.is_production_database(&database)
        }
    }

    fn execute_preview(&mut self, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        let Some(preview) = self.preview.take() else {
            return;
        };
        if preview.target_production && !preview.confirm_production {
            self.preview = Some(preview);
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        self.execute_statements(preview.statements, cx);
    }

    /// One grant may cover several databases and several tables, and the
    /// backend runs a single statement per request, so the preview's list is
    /// executed in order and stops at the first error.
    fn execute_statements(&mut self, statements: Vec<String>, cx: &mut Context<Self>) {
        let mut statements = statements.into_iter();
        let Some(first) = statements.next() else {
            self.finish_execution(cx);
            return;
        };
        let rest: Vec<String> = statements.collect();
        self.run_query(cx, first, move |this, result, cx| match result {
            Ok(_) if rest.is_empty() => this.finish_execution(cx),
            Ok(_) => this.execute_statements(rest, cx),
            Err(error) => {
                this.busy = false;
                this.error = Some(error);
                this.preview = Some(Preview {
                    statements: rest,
                    confirm_production: true,
                    target_production: this.is_production(),
                });
            }
        });
    }

    fn finish_execution(&mut self, cx: &mut Context<Self>) {
        self.busy = false;
        self.mode = PanelMode::Grants;
        self.preview = None;
        self.drawer_open = false;
        self.load_users(cx);
    }

    fn cancel_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = None;
        cx.notify();
    }

    fn is_production(&self) -> bool {
        self.connection.has_production_protection()
    }

    fn is_production_database(&self, database: &str) -> bool {
        self.connection.is_production_database(database)
    }

    // ------------------------------------------------------------- render

    fn toolbar(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        // The data table's filter bar sets this toolbar's geometry: one 36px
        // raised band, 16px glyphs in 22px icon buttons, and a flat search
        // field, so a table tab and this page read as the same surface.
        let mut actions = h_flex()
            .gap_2()
            .items_center()
            .child(
                ui::button::icon_button(
                    "user-admin-create-open",
                    Icon::new(AssetIcon::UserPlus)
                        .with_size(px(16.))
                        .text_color(colors.foreground)
                        .into_any_element(),
                    colors,
                    cx.listener(|this, _, window, cx| this.begin_create(window, cx)),
                )
                .omdb_tooltip(tr("新建用户")),
            )
            .child(
                ui::button::icon_button(
                    "user-admin-refresh",
                    Icon::new(AssetIcon::RefreshCw)
                        .with_size(px(16.))
                        .text_color(colors.foreground)
                        .into_any_element(),
                    colors,
                    cx.listener(|this, _, _, cx| this.load_users(cx)),
                )
                .omdb_tooltip(tr("刷新")),
            );
        if self.selected.is_some() {
            actions = actions
                .child(
                    ui::button::icon_button(
                        "user-admin-grant-open",
                        Icon::new(AssetIcon::ShieldCheck)
                            .with_size(px(16.))
                            .text_color(colors.foreground)
                            .into_any_element(),
                        colors,
                        cx.listener(|this, _, _, cx| this.begin_privileges(false, cx)),
                    )
                    .omdb_tooltip(tr("授权")),
                )
                .child(
                    ui::button::icon_button(
                        "user-admin-revoke-open",
                        Icon::new(AssetIcon::ShieldMinus)
                            .with_size(px(16.))
                            .text_color(colors.foreground)
                            .into_any_element(),
                        colors,
                        cx.listener(|this, _, _, cx| this.begin_privileges(true, cx)),
                    )
                    .omdb_tooltip(tr("撤销")),
                )
                .child(
                    ui::button::icon_button(
                        "user-admin-password-open",
                        Icon::new(AssetIcon::KeyRound)
                            .with_size(px(16.))
                            .text_color(colors.foreground)
                            .into_any_element(),
                        colors,
                        cx.listener(|this, _, _, cx| {
                            this.mode = PanelMode::Password;
                            this.preview = None;
                            this.error = None;
                            this.drawer_open = true;
                            cx.notify();
                        }),
                    )
                    .omdb_tooltip(tr("修改密码")),
                )
                .child(
                    ui::button::icon_button(
                        "user-admin-drop",
                        Icon::new(AssetIcon::Trash)
                            .with_size(px(16.))
                            .text_color(colors.danger)
                            .into_any_element(),
                        colors,
                        cx.listener(|this, _, _, cx| this.preview_drop(cx)),
                    )
                    .omdb_tooltip(tr("删除用户")),
                );
        }
        h_flex()
            .w_full()
            .h_9()
            .flex_none()
            .items_center()
            .gap_2()
            .px_2()
            .bg(crate::theme::raised())
            .border_b_1()
            .border_color(colors.border)
            .child(actions)
            .child(div().flex_1())
            .child(
                h_flex()
                    .w(px(240.))
                    .items_center()
                    .gap_1()
                    .child(
                        Icon::new(AssetIcon::Search)
                            .with_size(px(16.))
                            .text_color(muted),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.search)
                                .appearance(false)
                                .bordered(false)
                                .text_sm(),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn table_pane(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let fonts = crate::fonts::active(cx);
        let mono = fonts.data_family.clone();
        let data_size = fonts.data_text_size();
        // The data table's row band, so a larger data font grows this list the
        // same way it grows the grid.
        let row_height = px(fonts.data_row_height());
        let columns = self.columns();
        let total: f32 = columns.iter().map(|(_, width)| *width).sum();
        // The data table stretches its last column across whatever the viewport
        // leaves; the users list does the same, so a wide window does not end
        // the table mid-air with a bare strip of glass to its right.
        let last_column = columns.len().saturating_sub(1);
        let keyword = self.search.read(cx).value().trim().to_lowercase();
        let header = h_flex()
            .w_full()
            .h(row_height)
            .flex_none()
            .items_center()
            // The same header band every other table wears: the raised plane of
            // the palette in force, not half a control fill, so the glass theme
            // gives it a tint rather than a grey slab.
            .border_b_1()
            .border_color(crate::theme::table_rule())
            .bg(crate::theme::raised())
            .children(columns.iter().enumerate().map(|(index, (label, width))| {
                let stretches = index == last_column;
                div()
                    .w(px(*width))
                    .when(stretches, |this| this.flex_1())
                    .when(!stretches, |this| this.flex_none())
                    .px_2()
                    .child(Label::new(*label).text_color(muted))
            }));
        let mut rows = v_flex().w_full();
        let mut visible = 0usize;
        for (index, user) in self.users.iter().enumerate() {
            if !keyword.is_empty()
                && !user.name.to_lowercase().contains(&keyword)
                && !user.host.to_lowercase().contains(&keyword)
            {
                continue;
            }
            let selected = self.selected == Some(index);
            let mut row = h_flex()
                .id(("user-admin-row", index))
                .w_full()
                .h(row_height)
                .flex_none()
                .items_center()
                .border_b_1()
                .border_color(crate::theme::table_rule())
                .on_click(cx.listener(move |this, _, _, cx| this.select_user(index, cx)));
            row = if selected {
                row.bg(crate::theme::row_selection())
            } else {
                row.hover(move |this| this.bg(colors.sidebar_accent))
            };
            for (cell_index, cell) in user.cells.iter().enumerate() {
                let width = columns
                    .get(cell_index)
                    .map(|(_, width)| *width)
                    .unwrap_or(100.);
                if cell_index == 0 {
                    row = row.child(
                        h_flex()
                            .w(px(width))
                            .flex_none()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .child(
                                Icon::new(AssetIcon::UserRound)
                                    .with_size(px(14.))
                                    .text_color(if selected { colors.foreground } else { muted }),
                            )
                            .child(div().min_w_0().truncate().child(cell.clone())),
                    );
                } else {
                    let stretches = cell_index == last_column;
                    row = row.child(
                        div()
                            .w(px(width))
                            .min_w_0()
                            .when(stretches, |this| this.flex_1().min_w(px(width)))
                            .when(!stretches, |this| this.flex_none())
                            .px_2()
                            .truncate()
                            .child(cell.clone()),
                    );
                }
            }
            rows = rows.child({
                let menu_view = cx.entity().downgrade();
                let menu_target = menu_view.clone();
                // The menu wraps the finished row: ContextMenu forwards styles
                // but not hover, so selection and hover are applied first.
                row.context_menu(move |menu, _, cx| {
                    // Right-clicking a row selects it first, so every item acts
                    // on the account under the pointer.
                    let _ = menu_target.update(cx, |this, cx| this.select_user(index, cx));
                    user_row_menu(menu, cx, menu_view.clone())
                })
            });
            visible += 1;
        }
        if visible == 0 {
            rows = rows.child(
                div().w_full().p_4().child(
                    Label::new(if self.loading_users {
                        tr("读取中…")
                    } else {
                        tr("没有匹配的用户")
                    })
                    .text_sm()
                    .text_color(muted),
                ),
            );
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(
                div()
                    .id("user-admin-table-scroll")
                    .size_full()
                    .overflow_scroll()
                    .track_scroll(&self.table_scroll)
                    // The users list is data, so it sits on the grid's own
                    // surface: the brightest plane, or its tint over the frost
                    // on glass — the same plane the database page's object list
                    // is drawn on.
                    .bg(crate::theme::grid_surface(cx))
                    .child(
                        v_flex()
                            // At least the columns' own widths; wider when the
                            // window leaves room, so the last column stretches
                            // the way the data table's does.
                            .w_full()
                            .min_w(px(total))
                            // Reserve the horizontal scrollbar's own band so it
                            // never covers the last row, exactly as the data
                            // table does.
                            .pb(px(4.))
                            .font_family(mono)
                            .text_size(px(data_size))
                            .child(header)
                            .child(rows),
                    ),
            )
            // The data table's own bars: 4 px overlays, flush with the edge,
            // instead of the library's wide scrollable default.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .w(px(4.))
                    .child(
                        Scrollbar::vertical(&self.table_scroll)
                            .styles(slim_scrollbar)
                            .max_fps(60),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(4.))
                    .child(Scrollbar::horizontal(&self.table_scroll).styles(slim_scrollbar)),
            )
            .into_any_element()
    }

    // ------------------------------------------------------- drawer

    /// The users page's right-hand drawer: the table inspector's divider,
    /// spring and surface, hosting the privilege editor and the account forms.
    fn drawer(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let split = match self.drawer_split_custom {
            true => self.drawer_split,
            false => USER_ADMIN_DRAWER_DEFAULT,
        };
        let divider = div()
            .id("user-admin-drawer-split")
            .relative()
            .w(px(1.))
            .h_full()
            .flex_none()
            .bg(colors.border)
            .cursor_col_resize()
            .occlude()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-4.))
                    .right(px(-4.)),
            )
            .on_drag(UserAdminDividerDrag, |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
            })
            .on_drag_move(cx.listener(
                |this, e: &gpui_kit::DragMoveEvent<UserAdminDividerDrag>, _, cx| {
                    let bounds = this.drawer_bounds.get();
                    if bounds.size.width > px(0.) {
                        let available = (bounds.size.width - px(1.)).max(px(1.));
                        let ratio = ((bounds.origin.x + bounds.size.width
                            - e.event.position.x)
                            / available)
                            .clamp(USER_ADMIN_DRAWER_MIN, USER_ADMIN_DRAWER_MAX);
                        this.drawer_split = ratio;
                        this.drawer_split_custom = true;
                        cx.notify();
                    }
                },
            ));
        let content = if self.preview.is_some() {
            div()
                .size_full()
                .overflow_y_scrollbar()
                .child(self.preview_panel(cx))
                .into_any_element()
        } else {
            match self.mode {
                PanelMode::Privileges => self.privilege_editor(cx),
                PanelMode::Grants => div().into_any_element(),
                _ => div()
                    .size_full()
                    .overflow_y_scrollbar()
                    .child(self.form_panel(cx))
                    .into_any_element(),
            }
        };
        let panel = h_flex()
            .h_full()
            .min_h_0()
            .flex_none()
            .overflow_hidden()
            .bg(crate::theme::pane(cx))
            .child(divider)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .min_h_0()
                    .child(self.drawer_header(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_hidden()
                            .child(content),
                    ),
            );
        panel
            .with_spring(
                "user-admin-drawer",
                gpui_kit::SpringAnimation::new(gpui_kit::SpringConfig::new(260., 30., 1.))
                    .to(if self.drawer_open { 1. } else { 0. })
                    .with_epsilon(0.001),
                move |this, value| this.w(gpui_kit::relative(split * value)).opacity(value),
            )
            .into_any_element()
    }

    fn drawer_header(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let title = if self.preview.is_some() {
            tr("SQL 预览")
        } else {
            match self.mode {
                PanelMode::Privileges => tr("权限编辑"),
                PanelMode::Create => tr("新建用户"),
                PanelMode::Edit => tr("编辑用户"),
                PanelMode::Password => tr("修改密码"),
                PanelMode::Grant => tr("授权"),
                PanelMode::Revoke => tr("撤销权限"),
                PanelMode::Grants => tr("用户"),
            }
        };
        let close = cx.entity().downgrade();
        v_flex()
            .w_full()
            .flex_none()
            .border_b_1()
            .border_color(colors.border)
            .child(
                h_flex()
                    .h_9()
                    .w_full()
                    .flex_none()
                    .px_3()
                    .gap_2()
                    .items_center()
                    .child(Label::new(title).text_sm().font_weight(FontWeight::SEMIBOLD))
                    .child(div().flex_1())
                    .child(
                        ui::button::icon_button(
                            "user-admin-drawer-close",
                            Icon::new(AssetIcon::X)
                                .with_size(px(16.))
                                .text_color(muted)
                                .into_any_element(),
                            colors,
                            move |_, _, cx| {
                                let _ = close.update(cx, |this, cx| {
                                    this.drawer_open = false;
                                    this.preview = None;
                                    this.mode = PanelMode::Grants;
                                    this.error = None;
                                    cx.notify();
                                });
                            },
                        )
                        .omdb_tooltip(tr("关闭")),
                    ),
            )
            .when_some(
                if self.preview.is_some() {
                    None
                } else {
                    match self.mode {
                        PanelMode::Privileges => Some(tr(
                            "选择数据库并指定表范围，按每个数据库配置权限；授权为追加式，不会回收该用户已有的权限。",
                        )),
                        PanelMode::Create => Some(tr(
                            "填写用户名、主机和密码创建新用户；执行前会先预览 SQL，密码和权限可以之后再改。",
                        )),
                        PanelMode::Edit => Some(tr(
                            "修改所选用户的名称与主机；密码和权限请使用各自的操作，执行前会先预览 SQL。",
                        )),
                        _ => None,
                    }
                },
                |this, text| {
                    this.child(
                        div()
                            .px_3()
                            .pb_2()
                            .child(div().text_xs().text_color(muted).child(text)),
                    )
                },
            )
            .into_any_element()
    }

    // ---------------------------------------------------- privileges

    fn load_privilege_databases(&mut self, cx: &mut Context<Self>) {
        if self.priv_loading {
            return;
        }
        self.priv_loading = true;
        self.error = None;
        cx.notify();
        let sql = match self.dialect {
            Dialect::MySql => {
                "SELECT schema_name FROM information_schema.schemata ORDER BY schema_name"
            }
            Dialect::Postgres => {
                "SELECT datname FROM pg_database WHERE NOT datistemplate ORDER BY datname"
            }
        };
        self.run_query(cx, sql.to_string(), |this, result, _cx| {
            this.priv_loading = false;
            match result {
                Ok(data) => {
                    let previous = std::mem::take(&mut this.priv_databases);
                    let mut rows: Vec<PrivDatabase> = data
                        .rows
                        .iter()
                        .filter_map(|row| row.first().and_then(CellValue::as_text))
                        .filter(|name| !name.is_empty())
                        .map(str::to_string)
                        .map(|name| {
                            let mut db = PrivDatabase::new(name.clone(), false);
                            if let Some(old) =
                                previous.iter().find(|old| !old.global && old.name == name)
                            {
                                db.checked = old.checked;
                                db.level = old.level;
                                db.custom = old.custom.clone();
                                db.scope = old.scope;
                                db.tables = old.tables.clone();
                                db.tables_loaded = old.tables_loaded;
                                db.selected_tables = old.selected_tables.clone();
                            }
                            db
                        })
                        .collect();
                    if this.dialect == Dialect::MySql {
                        let mut global = PrivDatabase::new(String::new(), true);
                        if let Some(old) = previous.iter().find(|old| old.global) {
                            global.checked = old.checked;
                            global.level = old.level;
                            global.custom = old.custom.clone();
                        }
                        rows.insert(0, global);
                    }
                    this.priv_databases = rows;
                }
                Err(error) => this.error = Some(error),
            }
        });
    }

    fn load_priv_tables(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(db) = self.priv_databases.get(index) else {
            return;
        };
        if db.tables_loading || db.tables_loaded {
            return;
        }
        let name = db.name.clone();
        self.priv_databases[index].tables_loading = true;
        cx.notify();
        let sql = format!(
            "SELECT table_name FROM information_schema.tables WHERE table_schema = {} AND table_type = 'BASE TABLE' ORDER BY table_name",
            mysql_literal(&name)
        );
        self.run_query(cx, sql, move |this, result, _cx| {
            if let Some(db) = this.priv_databases.get_mut(index) {
                db.tables_loading = false;
                match result {
                    Ok(data) => {
                        db.tables = data
                            .rows
                            .iter()
                            .filter_map(|row| row.first().and_then(CellValue::as_text))
                            .map(str::to_string)
                            .collect();
                        db.tables_loaded = true;
                    }
                    Err(error) => db.error = Some(error),
                }
            }
        });
    }

    fn privilege_editor(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let keyword = self.priv_search.read(cx).value().trim().to_lowercase();
        let mut list = v_flex().w_full();
        if self.priv_loading {
            list = list.child(
                h_flex()
                    .w_full()
                    .justify_center()
                    .py_6()
                    .child(Spinner::new().with_size(gpui_kit::component::Size::Small).color(muted)),
            );
        } else {
            for (index, db) in self.priv_databases.iter().enumerate() {
                if !keyword.is_empty() && !db.global && !db.name.to_lowercase().contains(&keyword) {
                    continue;
                }
                list = list.child(self.privilege_db_row(index, cx));
            }
        }
        v_flex()
            .size_full()
            .min_h_0()
            .w_full()
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        h_flex()
                            .w_full()
                            .h_9()
                            .px_3()
                            .gap_1()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border)
                            .child(
                                Icon::new(AssetIcon::Search)
                                    .with_size(px(16.))
                                    .text_color(muted),
                            )
                            .child(div().flex_1().min_w_0().child(
                                Input::new(&self.priv_search)
                                    .appearance(false)
                                    .bordered(false)
                                    .text_sm(),
                            )),
                    )
                    .when_some(self.error.as_ref(), |this, error| {
                        this.child(
                            div()
                                .px_3()
                                .pb_2()
                                .child(Alert::error("user-admin-error", error.clone())),
                        )
                    })
                    .child(list),
            )
            .child(self.privilege_footer(cx))
            .into_any_element()
    }

    fn privilege_db_row(&self, index: usize, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).data_family.clone();
        let db = &self.priv_databases[index];
        let checked = db.checked;
        let global = db.global;
        let label = if global {
            tr("全局 (*.*)").to_string()
        } else {
            db.name.clone()
        };
        let toggle = cx.entity().downgrade();
        let mut row = v_flex()
            .w_full()
            .border_b_1()
            .border_color(colors.border)
            .child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .child(
                        Checkbox::new(("user-admin-priv-db", index))
                            .with_size(gpui_kit::component::Size::Small)
                            .checked(checked)
                            .on_click(move |value, _, cx| {
                                let value = *value;
                                let _ = toggle.update(cx, |this, cx| {
                                    if let Some(db) = this.priv_databases.get_mut(index) {
                                        db.checked = value;
                                        db.error = None;
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(Label::new(label).text_sm().font_family(mono))
                    .child(div().flex_1())
                    .when(checked, |this| {
                        this.child(self.privilege_level_picker(index, cx))
                    }),
            );
        if checked {
            let db = &self.priv_databases[index];
            let mut details = v_flex().w_full().px_3().pb_2().gap_2();
            if !global {
                details = details.child(self.privilege_scope_buttons(index, cx));
            }
            if db.level == PrivLevel::Custom {
                details = details.child(self.privilege_custom_grid(index, cx));
            }
            if db.scope == PrivScope::Selected && !global {
                details = details.child(self.privilege_table_picker(index, cx));
            }
            if let Some(error) = db.error.clone() {
                details = details.child(Label::new(error).text_xs().text_color(colors.danger));
            }
            row = row.child(details);
        }
        row.into_any_element()
    }

    fn privilege_level_picker(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let current = self.priv_databases[index].level;
        let weak = cx.entity().downgrade();
        Button::new(("user-admin-priv-level", index))
            .outline()
            .with_size(gpui_kit::component::Size::Small)
            .label(current.label())
            .icon(
                Icon::new(IconName::ChevronDown)
                    .with_size(px(14.))
                    .text_color(colors.muted_foreground),
            )
            .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
                let mut menu = app_menu(menu, cx);
                for level in PrivLevel::ALL {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(level.label())
                            .checked(level == current)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if let Some(db) = this.priv_databases.get_mut(index) {
                                        db.level = level;
                                        if level == PrivLevel::Custom && db.custom.is_empty() {
                                            db.custom.insert("SELECT");
                                        }
                                        db.error = None;
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    fn privilege_scope_buttons(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let scope = self.priv_databases[index].scope;
        let weak = cx.entity().downgrade();
        let mut row = h_flex().gap_1().items_center();
        for (value, label) in [
            (PrivScope::All, tr("全部表")),
            (PrivScope::Selected, tr("指定表")),
        ] {
            let weak = weak.clone();
            let active = scope == value;
            let id = index * 2 + usize::from(value == PrivScope::Selected);
            row = row.child(
                Button::new(("user-admin-priv-scope", id))
                    .outline()
                    .with_size(gpui_kit::component::Size::XSmall)
                    .label(label)
                    .selected(active)
                    .border_color(if active { colors.accent } else { colors.border })
                    .bg(if active {
                        colors.secondary
                    } else {
                        colors.background
                    })
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(db) = this.priv_databases.get_mut(index) {
                                db.scope = value;
                                if value == PrivScope::Selected {
                                    db.picker_open = true;
                                }
                                db.error = None;
                            }
                            if value == PrivScope::Selected {
                                this.load_priv_tables(index, cx);
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        row.into_any_element()
    }

    fn privilege_custom_grid(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let mut grid = h_flex().w_full().flex_wrap().gap_2();
        for privilege in MYSQL_PRIVILEGES {
            let selected = self.priv_databases[index].custom.contains(privilege);
            let weak = cx.entity().downgrade();
            let privilege = *privilege;
            grid = grid.child(
                Checkbox::new(format!("user-admin-priv-custom-{index}-{privilege}"))
                    .with_size(gpui_kit::component::Size::Small)
                    .checked(selected)
                    .label(privilege)
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(db) = this.priv_databases.get_mut(index) {
                                if checked {
                                    db.custom.insert(privilege);
                                } else {
                                    db.custom.remove(privilege);
                                }
                                db.error = None;
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        grid.into_any_element()
    }

    fn privilege_table_picker(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let mono = crate::fonts::active(cx).data_family.clone();
        let db = &self.priv_databases[index];
        let selected = db.selected_tables.len();
        let label = if selected == 0 {
            tr("选择表").to_string()
        } else {
            trf("已选 {} 张表", &[("", selected.to_string())])
        };
        let toggle = cx.entity().downgrade();
        let mut column = v_flex().w_full().gap_1();
        column = column.child(
            Button::new(("user-admin-priv-tables", index))
                .outline()
                .with_size(gpui_kit::component::Size::Small)
                .w_full()
                .label(label)
                .icon(ui::icons::table(false, 14.).text_color(muted))
                .on_click(move |_, window, cx| {
                    let _ = toggle.update(cx, |this, cx| {
                        let open = this
                            .priv_databases
                            .get(index)
                            .is_some_and(|db| !db.picker_open);
                        if let Some(db) = this.priv_databases.get_mut(index) {
                            db.picker_open = open;
                        }
                        if open {
                            this.priv_table_search
                                .update(cx, |state, cx| state.set_value("", window, cx));
                        }
                        cx.notify();
                    });
                }),
        );
        if db.picker_open {
            let keyword = self.priv_table_search.read(cx).value().trim().to_lowercase();
            let weak = cx.entity().downgrade();
            let all = cx.entity().downgrade();
            let filtered: Vec<&String> = db
                .tables
                .iter()
                .filter(|table| keyword.is_empty() || table.to_lowercase().contains(&keyword))
                .collect();
            let mut list = v_flex().w_full();
            if db.tables_loading {
                list = list.child(
                    h_flex().w_full().justify_center().py_3().child(
                        Spinner::new()
                            .with_size(gpui_kit::component::Size::XSmall)
                            .color(muted),
                    ),
                );
            } else if filtered.is_empty() {
                list = list.child(
                    div()
                        .px_2()
                        .py_2()
                        .text_xs()
                        .text_color(muted)
                        .child(tr("没有表")),
                );
            } else {
                for table in filtered {
                    let checked = db.selected_tables.contains(table);
                    let weak_row = weak.clone();
                    let name = table.clone();
                    list = list.child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_2()
                            .items_center()
                            .child(
                                Checkbox::new(format!(
                                    "user-admin-priv-table-{index}-{name}"
                                ))
                                .with_size(gpui_kit::component::Size::Small)
                                .checked(checked)
                                .on_click(move |value, _, cx| {
                                    let value = *value;
                                    let name = name.clone();
                                    let _ = weak_row.update(cx, |this, cx| {
                                        if let Some(db) = this.priv_databases.get_mut(index) {
                                            if value {
                                                db.selected_tables.insert(name);
                                            } else {
                                                db.selected_tables.remove(&name);
                                            }
                                            db.error = None;
                                        }
                                        cx.notify();
                                    });
                                }),
                            )
                            .child(Label::new(table.clone()).text_xs().font_family(mono.clone())),
                    );
                }
            }
            column = column.child(
                v_flex()
                    .w_full()
                    .border_1()
                    .border_color(colors.border)
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .gap_1()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border)
                            .child(
                                Icon::new(AssetIcon::Search)
                                    .with_size(px(14.))
                                    .text_color(muted),
                            )
                            .child(div().flex_1().min_w_0().child(
                                Input::new(&self.priv_table_search)
                                    .appearance(false)
                                    .bordered(false)
                                    .text_xs(),
                            ))
                            .child(
                                Button::new(("user-admin-priv-select-all", index))
                                    .borderless()
                                    .with_size(gpui_kit::component::Size::XSmall)
                                    .label(tr("全选"))
                                    .on_click(move |_, _, cx| {
                                        let _ = all.update(cx, |this, cx| {
                                            let keyword = this
                                                .priv_table_search
                                                .read(cx)
                                                .value()
                                                .trim()
                                                .to_lowercase();
                                            if let Some(db) = this.priv_databases.get_mut(index) {
                                                let names: Vec<String> = db
                                                    .tables
                                                    .iter()
                                                    .filter(|table| {
                                                        keyword.is_empty()
                                                            || table
                                                                .to_lowercase()
                                                                .contains(&keyword)
                                                    })
                                                    .cloned()
                                                    .collect();
                                                for name in names {
                                                    db.selected_tables.insert(name);
                                                }
                                                db.error = None;
                                            }
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    .child(div().max_h(px(200.)).overflow_y_scrollbar().child(list)),
            );
        }
        column.into_any_element()
    }

    fn privilege_footer(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let toggle = cx.entity().downgrade();
        let revoke = cx.entity().downgrade();
        let grant = cx.entity().downgrade();
        v_flex()
            .w_full()
            .flex_none()
            .border_t_1()
            .border_color(colors.border)
            .px_3()
            .py_2()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        Checkbox::new("user-admin-priv-grant-option")
                            .with_size(gpui_kit::component::Size::Small)
                            .checked(self.priv_grant_option)
                            .on_click(move |value, _, cx| {
                                let value = *value;
                                let _ = toggle.update(cx, |this, cx| {
                                    this.priv_grant_option = value;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .child(Label::new(tr("允许继续授权 (WITH GRANT OPTION)")).text_sm())
                            .child(
                                Label::new(tr("仅对授权语句生效，撤权时不生效。"))
                                    .text_xs()
                                    .text_color(muted),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("user-admin-priv-revoke")
                            .outline()
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .label(tr("撤权"))
                            .on_click(move |_, _, cx| {
                                let _ = revoke
                                    .update(cx, |this, cx| this.preview_priv_statements(true, cx));
                            }),
                    )
                    .child(
                        Button::new("user-admin-priv-grant")
                            .primary()
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .label(tr("授权"))
                            .on_click(move |_, _, cx| {
                                let _ = grant
                                    .update(cx, |this, cx| this.preview_priv_statements(false, cx));
                            }),
                    ),
            )
            .into_any_element()
    }

    fn priv_statements(&mut self, revoke: bool, cx: &mut Context<Self>) -> Option<Vec<String>> {
        let Some(user) = self.selected.and_then(|index| self.users.get(index)).cloned() else {
            self.error = Some(tr("请先选择用户").to_string());
            cx.notify();
            return None;
        };
        let account = self.account(&user);
        let suffix = if !revoke && self.priv_grant_option {
            " WITH GRANT OPTION"
        } else {
            ""
        };
        let mut statements = Vec::new();
        let mut missing_tables = false;
        for db in &mut self.priv_databases {
            db.error = None;
            if !db.checked {
                continue;
            }
            let privileges: Vec<&str> = match db.level {
                PrivLevel::ReadWrite => MYSQL_READ_WRITE.to_vec(),
                PrivLevel::ReadOnly => MYSQL_READ_ONLY.to_vec(),
                PrivLevel::Ddl => MYSQL_DDL.to_vec(),
                PrivLevel::Dml => MYSQL_DML.to_vec(),
                PrivLevel::Custom => {
                    let mut set: Vec<&str> = db.custom.iter().copied().collect();
                    set.sort_unstable();
                    set
                }
            };
            if privileges.is_empty() {
                continue;
            }
            let list = privileges.join(", ");
            if db.scope == PrivScope::Selected && !db.global {
                if db.selected_tables.is_empty() {
                    db.error = Some(tr("请至少选择一张表。").to_string());
                    missing_tables = true;
                    continue;
                }
                let mut tables: Vec<&String> = db.selected_tables.iter().collect();
                tables.sort();
                for table in tables {
                    let target = format!("{}.{}", mysql_ident(&db.name), mysql_ident(table));
                    statements.push(if revoke {
                        format!("REVOKE {list} ON {target} FROM {account}")
                    } else {
                        format!("GRANT {list} ON {target} TO {account}{suffix}")
                    });
                }
            } else {
                let target = if db.global {
                    "*.*".to_string()
                } else {
                    format!("{}.*", mysql_ident(&db.name))
                };
                statements.push(if revoke {
                    format!("REVOKE {list} ON {target} FROM {account}")
                } else {
                    format!("GRANT {list} ON {target} TO {account}{suffix}")
                });
            }
        }
        if missing_tables {
            self.error = Some(tr("请至少选择一张表。").to_string());
            cx.notify();
            return None;
        }
        if statements.is_empty() {
            self.error = Some(tr("请至少选择一个数据库").to_string());
            cx.notify();
            return None;
        }
        Some(statements)
    }

    fn preview_priv_statements(&mut self, revoke: bool, cx: &mut Context<Self>) {
        if self.read_only_blocked(cx) {
            return;
        }
        let production = self.priv_databases.iter().any(|db| {
            db.checked
                && if db.global {
                    self.is_production()
                } else {
                    self.is_production_database(&db.name)
                }
        });
        if let Some(statements) = self.priv_statements(revoke, cx) {
            self.begin_preview_with_production(statements, production, cx);
        }
    }

    fn form_panel(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut panel = v_flex().w_full().gap_3().p_4();
        match self.mode {
            PanelMode::Create => {
                panel = panel
                    .child(Field::new().label(tr("用户名")).child(
                        Input::new(&self.create_name)
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .w_full(),
                    ));
                if self.dialect == Dialect::MySql {
                    panel = panel.child(Field::new().label(tr("主机")).child(
                        Input::new(&self.create_host)
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .w_full(),
                    ));
                }
                panel = panel
                    .child(Field::new().label(tr("密码")).child(
                        Input::new(&self.create_password)
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .w_full()
                            .mask_toggle(),
                    ))
                    .child(
                        Button::new("user-admin-create-preview")
                            .primary()
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .label(tr("预览 SQL"))
                            .on_click(cx.listener(|this, _, _, cx| this.preview_create(cx))),
                    );
            }
            PanelMode::Edit => {
                panel = panel
                    .child(Field::new().label(tr("用户名")).child(
                        Input::new(&self.edit_name)
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .w_full(),
                    ));
                if self.dialect == Dialect::MySql {
                    panel = panel.child(Field::new().label(tr("主机")).child(
                        Input::new(&self.edit_host)
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .w_full(),
                    ));
                }
                panel = panel.child(
                    Button::new("user-admin-edit-preview")
                        .primary()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(tr("预览 SQL"))
                        .on_click(cx.listener(|this, _, _, cx| this.preview_edit(cx))),
                );
            }
            PanelMode::Password => {
                panel = panel
                    .child(Field::new().label(tr("新密码")).child(
                        Input::new(&self.password_input)
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .w_full()
                            .mask_toggle(),
                    ))
                    .child(
                        Button::new("user-admin-password-preview")
                            .primary()
                            .with_size(ui::tokens::CONTROL_SIZE)
                            .label(tr("预览 SQL"))
                            .on_click(cx.listener(|this, _, _, cx| this.preview_password(cx))),
                    );
            }
            PanelMode::Grant | PanelMode::Revoke => {
                let revoke = self.mode == PanelMode::Revoke;
                panel = panel.child(self.scope_picker(cx));
                match (self.dialect, self.grant_scope) {
                    (_, GrantScope::Global) => {}
                    (Dialect::MySql, GrantScope::Database) => {
                        panel = panel.child(Field::new().label(tr("数据库")).child(
                            Input::new(&self.grant_database)
                                .with_size(ui::tokens::CONTROL_SIZE)
                                .w_full(),
                        ));
                    }
                    (Dialect::MySql, GrantScope::Table) => {
                        panel = panel
                            .child(Field::new().label(tr("数据库")).child(
                                Input::new(&self.grant_database)
                                    .with_size(ui::tokens::CONTROL_SIZE)
                                    .w_full(),
                            ))
                            .child(Field::new().label(tr("表")).child(
                                Input::new(&self.grant_table)
                                    .with_size(ui::tokens::CONTROL_SIZE)
                                    .w_full(),
                            ));
                    }
                    (Dialect::Postgres, GrantScope::Database) => {
                        panel = panel.child(Field::new().label(tr("数据库")).child(
                            Input::new(&self.grant_database)
                                .with_size(ui::tokens::CONTROL_SIZE)
                                .w_full(),
                        ));
                    }
                    (Dialect::Postgres, GrantScope::Schema) => {
                        panel = panel.child(Field::new().label("Schema").child(
                            Input::new(&self.grant_schema)
                                .with_size(ui::tokens::CONTROL_SIZE)
                                .w_full(),
                        ));
                    }
                    (Dialect::Postgres, GrantScope::Table) => {
                        panel = panel
                            .child(Field::new().label("Schema").child(
                                Input::new(&self.grant_schema)
                                    .with_size(ui::tokens::CONTROL_SIZE)
                                    .w_full(),
                            ))
                            .child(Field::new().label(tr("表")).child(
                                Input::new(&self.grant_table)
                                    .with_size(ui::tokens::CONTROL_SIZE)
                                    .w_full(),
                            ));
                    }
                    (Dialect::Postgres, GrantScope::Role) => {
                        panel = panel.child(Field::new().label(tr("角色")).child(
                            Input::new(&self.grant_role)
                                .with_size(ui::tokens::CONTROL_SIZE)
                                .w_full(),
                        ));
                    }
                    (Dialect::MySql, GrantScope::Schema | GrantScope::Role) => {}
                }
                let privileges = self.available_privileges();
                if !privileges.is_empty() {
                    let mut grid = h_flex().w_full().flex_wrap().gap_2();
                    for privilege in privileges {
                        let selected = self.grant_privileges.contains(privilege);
                        let weak = cx.entity().downgrade();
                        let privilege = *privilege;
                        grid = grid.child(
                            Checkbox::new(format!("user-admin-privilege-{privilege}"))
                                .with_size(gpui_kit::component::Size::Small)
                                .checked(selected)
                                .label(privilege)
                                .on_click(move |checked, _, cx| {
                                    let checked = *checked;
                                    let _ = weak.update(cx, |this, cx| {
                                        if checked {
                                            this.grant_privileges.insert(privilege);
                                        } else {
                                            this.grant_privileges.remove(privilege);
                                        }
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    panel = panel.child(Field::new().label(tr("权限")).child(grid));
                }
                if !revoke {
                    let weak = cx.entity().downgrade();
                    let checked = self.grant_option;
                    panel = panel.child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                crate::ui::controls::accent_switch(
                                    "user-admin-grant-option",
                                    "WITH GRANT OPTION",
                                    checked,
                                )
                                    .on_click(move |checked, _, cx| {
                                        let checked = *checked;
                                        let _ = weak.update(cx, |this, cx| {
                                            this.grant_option = checked;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(Label::new(tr("允许转授权")).text_sm()),
                    );
                }
                panel = panel.child(
                    Button::new("user-admin-privilege-preview")
                        .primary()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(tr("预览 SQL"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.preview_privileges(revoke, cx)
                        })),
                );
            }
            PanelMode::Grants | PanelMode::Privileges => {}
        }
        if self.mode != PanelMode::Grants {
            let cancel = cx.entity().downgrade();
            panel = panel.child(
                Button::new("user-admin-form-cancel")
                    .borderless()
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .label(tr("取消"))
                    .on_click(move |_, _, cx| {
                        let _ = cancel.update(cx, |this, cx| {
                            this.mode = PanelMode::Grants;
                            this.preview = None;
                            this.error = None;
                            this.drawer_open = false;
                            cx.notify();
                        });
                    }),
            );
        }
        if let Some(error) = self.error.as_ref() {
            panel = panel.child(Alert::error("user-admin-error", error.clone()));
        }
        panel.into_any_element()
    }

    fn scope_picker(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let scopes: Vec<(GrantScope, &'static str)> = if self.dialect == Dialect::Postgres {
            vec![
                (GrantScope::Database, tr("数据库")),
                (GrantScope::Schema, tr("Schema")),
                (GrantScope::Table, tr("表")),
                (GrantScope::Role, tr("角色")),
            ]
        } else {
            vec![
                (GrantScope::Global, tr("全局")),
                (GrantScope::Database, tr("数据库")),
                (GrantScope::Table, tr("表")),
            ]
        };
        let mut row = h_flex().w_full().flex_wrap().gap_2();
        for (scope, label) in scopes {
            let active = self.grant_scope == scope;
            let weak = cx.entity().downgrade();
            row = row.child(
                Button::new(format!("user-admin-scope-{label}"))
                    .outline()
                    .with_size(gpui_kit::component::Size::Small)
                    .label(label)
                    .selected(active)
                    .border_color(if active { colors.accent } else { colors.border })
                    .when(active, |this| this.bg(crate::theme::row_selection()))
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.grant_scope = scope;
                            this.grant_privileges.clear();
                            if let Some(first) = this.available_privileges().first() {
                                this.grant_privileges.insert(*first);
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        row.into_any_element()
    }

    fn preview_panel(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let Some(preview) = self.preview.as_ref() else {
            return div().into_any_element();
        };
        let production = preview.target_production;
        let execute = cx.entity().downgrade();
        let confirm = cx.entity().downgrade();
        let cancel = cx.entity().downgrade();
        let mut panel = v_flex().w_full().gap_3().p_4();
        if let Some(error) = self.error.as_ref() {
            panel = panel.child(Alert::error("user-admin-error", error.clone()));
        }
        if production {
            panel = panel.child(
                Alert::warning(
                    "user-admin-production",
                    tr("此连接标记为生产环境，执行前请确认 SQL。"),
                )
                .with_size(gpui_kit::component::Size::Small),
            );
        }
        panel = panel
            .child(Label::new(tr("SQL 预览")).text_sm())
            .child(
                div()
                    .w_full()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .bg(crate::theme::editor_plane())
                    .p_3()
                    .child(
                        Label::new(preview.statements.join(";\n"))
                            .text_xs()
                            .font_family(crate::fonts::active(cx).data_family.clone()),
                    ),
            );
        if production {
            let checked = preview.confirm_production;
            panel = panel.child(
                Checkbox::new("user-admin-production-confirm")
                    .with_size(gpui_kit::component::Size::Small)
                    .checked(checked)
                    .label(tr("我确认在生产环境执行"))
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        let _ = confirm.update(cx, |this, cx| {
                            if let Some(preview) = this.preview.as_mut() {
                                preview.confirm_production = checked;
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        panel = panel.child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    Button::new("user-admin-execute")
                        .danger()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(if self.busy { tr("执行中…") } else { tr("执行") })
                        .disabled(self.busy || (production && !preview.confirm_production))
                        .on_click(move |_, _, cx| {
                            let _ = execute.update(cx, |this, cx| this.execute_preview(cx));
                        }),
                )
                .child(
                    Button::new("user-admin-preview-cancel")
                        .borderless()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(tr("取消"))
                        .on_click(move |_, _, cx| {
                            let _ = cancel.update(cx, |this, cx| this.cancel_preview(cx));
                        }),
                )
                .child(
                    Label::new(if production {
                        tr("生产环境写入")
                    } else {
                        tr("直接写入")
                    })
                    .text_xs()
                    .text_color(muted),
                ),
        );
        panel.into_any_element()
    }
}

/// The account row's context menu: edit, create, delete, duplicate, the
/// privilege manager, then refresh. The accelerators shown on the right come
/// from the same key bindings the window handles, so the menu and the keyboard
/// cannot drift apart.
fn user_row_menu(
    menu: PopupMenu,
    cx: &mut Context<PopupMenu>,
    view: gpui_kit::WeakEntity<UserAdminView>,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx);

    let edit = view.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("编辑用户"))
            .action(Box::new(UserAdminEdit))
            .on_click(move |_, window, cx| {
                let _ = edit.update(cx, |this, cx| this.begin_edit(window, cx));
            }),
    );
    let create = view.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("新建用户"))
            .action(Box::new(UserAdminCreate))
            .on_click(move |_, window, cx| {
                let _ = create.update(cx, |this, cx| this.begin_create(window, cx));
            }),
    );
    let drop = view.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("删除用户")).on_click(move |_, _, cx| {
            let _ = drop.update(cx, |this, cx| this.preview_drop(cx));
        }),
    );
    let duplicate = view.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("复制用户"))
            .action(Box::new(UserAdminDuplicate))
            .on_click(move |_, window, cx| {
                let _ = duplicate.update(cx, |this, cx| this.duplicate_user(window, cx));
            }),
    );
    let grants = view.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("权限管理员")).on_click(move |_, _, cx| {
            let _ = grants.update(cx, |this, cx| this.begin_privileges(false, cx));
        }),
    );
    menu = menu.separator();
    let refresh = view;
    menu.item(
        PopupMenuItem::new(tr("刷新"))
            .action(Box::new(RefreshConnections))
            .on_click(move |_, _, cx| {
                let _ = refresh.update(cx, |this, cx| this.load_users(cx));
            }),
    )
}

/// The privilege sets behind the editor's level picker. 读写 is the data
/// privileges, 只读 reads, 仅 DDL changes structure, and 仅 DML writes without
/// being able to read; anything else is the row's own custom selection.
const MYSQL_READ_WRITE: &[&str] = &["SELECT", "INSERT", "UPDATE", "DELETE"];
const MYSQL_READ_ONLY: &[&str] = &["SELECT"];
const MYSQL_DDL: &[&str] = &[
    "CREATE",
    "DROP",
    "ALTER",
    "INDEX",
    "REFERENCES",
    "CREATE VIEW",
    "SHOW VIEW",
    "CREATE ROUTINE",
    "ALTER ROUTINE",
    "TRIGGER",
    "EVENT",
    "CREATE TEMPORARY TABLES",
    "LOCK TABLES",
];
const MYSQL_DML: &[&str] = &["INSERT", "UPDATE", "DELETE"];

const MYSQL_PRIVILEGES: &[&str] = &[
    "SELECT",
    "INSERT",
    "UPDATE",
    "DELETE",
    "CREATE",
    "DROP",
    "ALTER",
    "INDEX",
    "REFERENCES",
    "EXECUTE",
    "SHOW VIEW",
    "CREATE VIEW",
    "CREATE ROUTINE",
    "ALTER ROUTINE",
    "TRIGGER",
    "EVENT",
    "CREATE TEMPORARY TABLES",
    "LOCK TABLES",
];

const POSTGRES_DATABASE_PRIVILEGES: &[&str] = &["CONNECT", "CREATE", "TEMPORARY"];
const POSTGRES_SCHEMA_PRIVILEGES: &[&str] = &["USAGE", "CREATE"];
const POSTGRES_TABLE_PRIVILEGES: &[&str] = &[
    "SELECT",
    "INSERT",
    "UPDATE",
    "DELETE",
    "TRUNCATE",
    "REFERENCES",
    "TRIGGER",
];

fn mysql_literal(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "''"))
}

fn pg_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn mysql_ident(value: &str) -> String {
    format!(
        "\u{60}{}\u{60}",
        value.replace('\u{60}', "\u{60}\u{60}")
    )
}

fn pg_ident(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

impl Render for UserAdminView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        v_flex()
            .relative()
            .size_full()
            // The pane is the window's own plane, not a second coat of frost:
            // painting `background` here stacks another 79% of the surface over
            // the one the window root already laid down, which is what turned
            // this page into an opaque slab beside the glass view.
            .bg(crate::theme::pane(cx))
            .text_color(colors.foreground)
            .text_sm()
            .child(self.toolbar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_stretch()
                    .on_prepaint({
                        let bounds = self.drawer_bounds.clone();
                        move |value, _, _| bounds.set(value)
                    })
                    .child(self.table_pane(cx))
                    .child(self.drawer(cx)),
            )
    }
}

impl Omdb {
    /// The users view of the tab in front, when that tab is a users tab. The
    /// window-level shortcuts (⌘D, ⌘N, ⇧⌘D, ⌘R) go through here so they act on
    /// the page the user is looking at and do nothing anywhere else.
    pub(crate) fn active_user_admin_view(&self) -> Option<Entity<UserAdminView>> {
        let tab = self.active.and_then(|index| self.tabs.get(index))?;
        if tab.kind != TabKind::UserAdmin {
            return None;
        }
        self.user_admin_tabs.get(&tab.key).cloned()
    }

    pub(crate) fn open_user_admin_tab(
        &mut self,
        connection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            return;
        };
        let Some(dialect) = dialect_for_connection(&connection) else {
            return;
        };
        let key = format!("user-admin:{connection_id}");
        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            index
        } else {
            let view = cx.new(|cx| UserAdminView::new(connection, dialect, window, cx));
            view.update(cx, |view, cx| view.load_users(cx));
            self.user_admin_tabs.insert(key.clone(), view);
            self.tabs.push(Tab {
                kind: TabKind::UserAdmin,
                key,
                title: tr("用户与权限").to_string(),
                connection_id: connection_id.to_string(),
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
}
