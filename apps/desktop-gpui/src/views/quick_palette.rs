//! Cross-connection quick-open palette (`Cmd+P`).
//!
//! The inventory is built only from state the window already holds: configured
//! connections, databases fetched for the tree, and tables fetched for opened
//! databases. Opening the palette or typing a query therefore never touches
//! the network. Query-history records are deliberately not indexed here because
//! they are not held in local memory; the palette offers the "Open Query
//! History" action instead.
//!
//! Each row maps its `(section, row)` input-model path back to a domain target,
//! and carries a stable `ElementId` derived from the target's identity rather
//! than from filtered list positions.

use std::collections::HashMap;

use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::IndexPath;
use gpui_kit::component::WindowExt as _;
use gpui_kit::AnyElement;

use crate::*;

/// The live palette while its dialog is open.
pub(crate) struct QuickPaletteState {
    pub(crate) command: Entity<CommandState>,
}

/// A workspace action reachable from the palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuickWorkspaceAction {
    NewQuery,
    QueryHistory,
    SchemaSync,
    DataSync,
    ErDiagram,
    Settings,
    Keymap,
}

impl QuickWorkspaceAction {
    const ALL: [Self; 7] = [
        Self::NewQuery,
        Self::QueryHistory,
        Self::SchemaSync,
        Self::DataSync,
        Self::ErDiagram,
        Self::Settings,
        Self::Keymap,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::NewQuery => "new_query",
            Self::QueryHistory => "query_history",
            Self::SchemaSync => "schema_sync",
            Self::DataSync => "data_sync",
            Self::ErDiagram => "er_diagram",
            Self::Settings => "settings",
            Self::Keymap => "keymap",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::NewQuery => tr("新建查询"),
            Self::QueryHistory => tr("查询历史"),
            Self::SchemaSync => tr("结构同步"),
            Self::DataSync => tr("数据同步"),
            Self::ErDiagram => tr("关系图 (ER)"),
            Self::Settings => tr("设置"),
            Self::Keymap => tr("键位映射"),
        }
    }

    fn keywords(self) -> Vec<String> {
        let extra: &[&str] = match self {
            Self::NewQuery => &["new", "query", "sql"],
            Self::QueryHistory => &["history", "queries"],
            Self::SchemaSync => &["schema", "sync", "compare"],
            Self::DataSync => &["data", "sync", "copy", "transfer"],
            Self::ErDiagram => &["er", "diagram", "relationship", "model"],
            Self::Settings => &["settings", "preferences", "config"],
            Self::Keymap => &["keymap", "shortcut", "hotkey"],
        };
        extra
            .iter()
            .map(|word| (*word).to_string())
            .chain(std::iter::once(self.key().replace('_', " ")))
            .collect()
    }
}

/// What confirming a palette row does. Every variant dispatches through an
/// existing workspace handler so read-only and production guards still apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QuickPaletteTarget {
    Action(QuickWorkspaceAction),
    Connection {
        connection_id: String,
        loaded: bool,
    },
    Database {
        connection_id: String,
        database: String,
        redis: bool,
        loaded: bool,
    },
    Table {
        connection_id: String,
        database: String,
        schema: String,
        table: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuickPaletteKind {
    Action,
    Connection,
    Database,
    Table,
}

/// Semantic badges shown beside a row, following the sidebar's scope rules.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct QuickPaletteBadges {
    pub(crate) production: bool,
    pub(crate) read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QuickPaletteEntry {
    pub(crate) kind: QuickPaletteKind,
    pub(crate) label: String,
    pub(crate) context: String,
    pub(crate) keywords: Vec<String>,
    /// Stable element identity derived from the target, never from list indices.
    pub(crate) element_id: String,
    pub(crate) badges: QuickPaletteBadges,
    pub(crate) unloaded: bool,
    pub(crate) target: QuickPaletteTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QuickPaletteSection {
    pub(crate) title: String,
    pub(crate) entries: Vec<QuickPaletteEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct QuickPaletteModel {
    pub(crate) sections: Vec<QuickPaletteSection>,
}

impl QuickPaletteModel {
    /// Resolve a `Command` input-model path, which is never affected by local
    /// filtering, back to the entry it was built from.
    pub(crate) fn entry_at(&self, section: usize, row: usize) -> Option<&QuickPaletteEntry> {
        self.sections
            .get(section)
            .and_then(|section| section.entries.get(row))
    }

    pub(crate) fn target_for_path(&self, path: IndexPath) -> Option<&QuickPaletteEntry> {
        self.entry_at(path.section, path.row)
    }

    #[cfg(test)]
    pub(crate) fn entry_by_element_id(&self, element_id: &str) -> Option<&QuickPaletteEntry> {
        self.sections
            .iter()
            .flat_map(|section| section.entries.iter())
            .find(|entry| entry.element_id == element_id)
    }

    #[cfg(test)]
    pub(crate) fn entries(&self) -> impl Iterator<Item = &QuickPaletteEntry> {
        self.sections
            .iter()
            .flat_map(|section| section.entries.iter())
    }
}

/// Presentation-only badge policy mirroring the sidebar's `PROD` scope and the
/// independent read-only marker. Never used for safety enforcement.
pub(crate) fn palette_badges(
    connection: &Connection,
    kind: QuickPaletteKind,
    database: Option<&str>,
) -> QuickPaletteBadges {
    let production = match kind {
        QuickPaletteKind::Action => false,
        QuickPaletteKind::Connection => {
            connection.production_badge_scope() == "connection"
                && connection.has_production_protection()
        }
        QuickPaletteKind::Database => {
            connection.production_badge_scope() == "database"
                && database.is_some_and(|database| connection.is_production_database(database))
        }
        QuickPaletteKind::Table => {
            connection.production_badge_scope() == "table"
                && database.is_some_and(|database| connection.is_production_database(database))
        }
    };
    QuickPaletteBadges {
        production,
        read_only: connection.is_read_only(),
    }
}

fn palette_schema(
    connection: &Connection,
    database: &str,
    schemas: &HashMap<String, Vec<String>>,
) -> String {
    connection
        .default_schema
        .clone()
        .or_else(|| {
            schemas
                .get(&format!("{}|{}", connection.id, database))
                .and_then(|list| list.first().cloned())
        })
        .unwrap_or_else(|| database.to_string())
}

fn action_entry(action: QuickWorkspaceAction) -> QuickPaletteEntry {
    QuickPaletteEntry {
        kind: QuickPaletteKind::Action,
        label: action.label().to_string(),
        context: tr("工作区").to_string(),
        keywords: action.keywords(),
        element_id: format!("quick:action:{}", action.key()),
        badges: QuickPaletteBadges::default(),
        unloaded: false,
        target: QuickPaletteTarget::Action(action),
    }
}

/// Build the palette inventory from the window's local state only.
pub(crate) fn build_quick_palette(
    connections: &[Connection],
    databases: &HashMap<String, Vec<String>>,
    tables: &HashMap<String, Vec<String>>,
    schemas: &HashMap<String, Vec<String>>,
) -> QuickPaletteModel {
    let mut sections = Vec::new();

    sections.push(QuickPaletteSection {
        title: tr("工作区操作").to_string(),
        entries: QuickWorkspaceAction::ALL
            .into_iter()
            .map(action_entry)
            .collect(),
    });

    let mut connection_entries = Vec::new();
    let mut database_entries = Vec::new();
    let mut table_entries = Vec::new();

    for connection in connections {
        let databases_loaded = databases.contains_key(&connection.id);
        let is_redis = connection.db_type.eq_ignore_ascii_case("redis");
        connection_entries.push(QuickPaletteEntry {
            kind: QuickPaletteKind::Connection,
            label: connection.name.clone(),
            context: connection.db_type.clone(),
            keywords: vec![connection.id.clone(), connection.db_type.clone()],
            element_id: format!("quick:connection:{}", connection.id),
            badges: palette_badges(connection, QuickPaletteKind::Connection, None),
            unloaded: !databases_loaded,
            target: QuickPaletteTarget::Connection {
                connection_id: connection.id.clone(),
                loaded: databases_loaded,
            },
        });

        let Some(database_list) = databases.get(&connection.id) else {
            continue;
        };
        for database in database_list {
            let key = format!("{}|{}", connection.id, database);
            let tables_loaded = is_redis || tables.contains_key(&key);
            database_entries.push(QuickPaletteEntry {
                kind: QuickPaletteKind::Database,
                label: database.clone(),
                context: connection.name.clone(),
                keywords: vec![
                    connection.name.clone(),
                    connection.id.clone(),
                    database.clone(),
                ],
                element_id: format!("quick:database:{}:{}", connection.id, database),
                badges: palette_badges(connection, QuickPaletteKind::Database, Some(database)),
                unloaded: !tables_loaded,
                target: QuickPaletteTarget::Database {
                    connection_id: connection.id.clone(),
                    database: database.clone(),
                    redis: is_redis,
                    loaded: tables_loaded,
                },
            });

            if is_redis {
                continue;
            }
            let Some(table_list) = tables.get(&key) else {
                continue;
            };
            let schema = palette_schema(connection, database, schemas);
            for table in table_list {
                let context = if schema == *database {
                    format!("{} / {}", connection.name, database)
                } else {
                    format!("{} / {} / {}", connection.name, database, schema)
                };
                table_entries.push(QuickPaletteEntry {
                    kind: QuickPaletteKind::Table,
                    label: table.clone(),
                    context,
                    keywords: vec![
                        connection.name.clone(),
                        connection.id.clone(),
                        database.clone(),
                        schema.clone(),
                        table.clone(),
                    ],
                    element_id: format!(
                        "quick:table:{}:{}:{}:{}",
                        connection.id, database, schema, table
                    ),
                    badges: palette_badges(connection, QuickPaletteKind::Table, Some(database)),
                    unloaded: false,
                    target: QuickPaletteTarget::Table {
                        connection_id: connection.id.clone(),
                        database: database.clone(),
                        schema: schema.clone(),
                        table: table.clone(),
                    },
                });
            }
        }
    }

    if !connection_entries.is_empty() {
        sections.push(QuickPaletteSection {
            title: tr("连接").to_string(),
            entries: connection_entries,
        });
    }
    if !database_entries.is_empty() {
        sections.push(QuickPaletteSection {
            title: tr("数据库").to_string(),
            entries: database_entries,
        });
    }
    if !table_entries.is_empty() {
        sections.push(QuickPaletteSection {
            title: tr("表").to_string(),
            entries: table_entries,
        });
    }

    QuickPaletteModel { sections }
}

fn palette_row(entry: QuickPaletteEntry, cx: &mut App) -> AnyElement {
    let colors = cx.theme().colors;
    let element_id = entry.element_id.clone();
    h_flex()
        .id(SharedString::from(entry.element_id.clone()))
        .debug_selector(move || element_id.clone())
        .flex_1()
        .min_w_0()
        .gap_2()
        .items_center()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(1.))
                .child(div().truncate().child(entry.label.clone()))
                .when(!entry.context.is_empty(), |this| {
                    this.child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(entry.context.clone()),
                    )
                }),
        )
        .when(entry.unloaded, |this| {
            this.child(ui::controls::status_tag(
                tr("未加载 · 回车加载"),
                colors.warning,
                colors,
            ))
        })
        .when(entry.badges.production, |this| {
            this.child(ui::controls::status_tag("PROD", colors.danger, colors))
        })
        .when(entry.badges.read_only, |this| {
            this.child(ui::controls::status_tag(tr("只读"), colors.warning, colors))
        })
        .into_any_element()
}

fn palette_item(entry: QuickPaletteEntry) -> CommandItem {
    let row_entry = entry.clone();
    CommandItem::new()
        .label(entry.label.clone())
        .keywords(entry.keywords.clone())
        .child(move |_, cx| palette_row(row_entry.clone(), cx))
}

impl Omdb {
    /// `OpenQuickPalette`: show the local cross-connection inventory.
    pub(crate) fn open_quick_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_palette.is_some() {
            return;
        }
        let command = cx.new(|cx| CommandState::new(window, cx));
        self.quick_palette = Some(QuickPaletteState {
            command: command.clone(),
        });
        let app = cx.entity().downgrade();
        let initial_focus = Rc::new(Cell::new(true));
        window.open_dialog(cx, move |dialog, window, cx| {
            let Some((body, state)) = app
                .update(cx, |this, cx| this.quick_palette_dialog_parts(cx))
                .ok()
                .flatten()
            else {
                return dialog;
            };
            if initial_focus.replace(false) {
                state.update(cx, |state, cx| state.focus(window, cx));
            }
            let close_app = app.clone();
            dialog
                .title(tr("快速打开"))
                .w(px(640.))
                .child(body)
                // Escape and a backdrop click close the dialog through this
                // handler. Confirming an entry closes the dialog directly and
                // runs the same cleanup first.
                .on_close(move |_, window, cx| {
                    let _ = close_app.update(cx, |this, cx| {
                        this.quick_palette = None;
                        this.focus_workspace(window, cx);
                        cx.notify();
                    });
                })
        });
    }

    fn quick_palette_dialog_parts(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(gpui_kit::AnyElement, Entity<CommandState>)> {
        let state = self.quick_palette.as_ref()?.command.clone();
        let model = Rc::new(build_quick_palette(
            &self.connections,
            &self.databases,
            &self.tables,
            &self.schemas,
        ));
        let model_for_confirm = model.clone();
        let app_for_confirm = cx.entity().downgrade();
        let mut command = Command::new(&state)
            .placeholder(tr("搜索连接、数据库、表或操作…"))
            .bordered(false)
            .max_h(px(420.))
            .on_confirm(move |index, window, cx| {
                let target = model_for_confirm
                    .target_for_path(index)
                    .map(|entry| entry.target.clone());
                let Ok(app) = app_for_confirm.update(cx, |this, cx| {
                    this.close_quick_palette(window, cx);
                    if let Some(target) = target {
                        this.dispatch_quick_palette_target(target, window, cx);
                    }
                }) else {
                    return;
                };
                let _ = app;
            });
        for section in &model.sections {
            let mut group = CommandGroup::new().label(section.title.clone());
            for entry in &section.entries {
                group = group.item(palette_item(entry.clone()));
            }
            command = command.group(group);
        }
        Some((command.into_any_element(), state))
    }

    /// Dismiss the palette dialog and put focus back on the workspace so the
    /// tab shortcuts (`Cmd+W`, `Cmd+R`, …) keep working immediately.
    pub(crate) fn close_quick_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_palette = None;
        window.close_dialog(cx);
        self.focus_workspace(window, cx);
        cx.notify();
    }

    /// Run the existing handler for a confirmed palette target.
    pub(crate) fn dispatch_quick_palette_target(
        &mut self,
        target: QuickPaletteTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            QuickPaletteTarget::Action(action) => match action {
                QuickWorkspaceAction::NewQuery => self.open_query(window, cx),
                QuickWorkspaceAction::QueryHistory => self.open_query_history_tab(window, cx),
                QuickWorkspaceAction::SchemaSync => self.open_schema_sync_tab(window, cx),
                QuickWorkspaceAction::DataSync => self.open_data_sync_tab(window, cx),
                QuickWorkspaceAction::ErDiagram => self.open_active_er_diagram_tab(window, cx),
                QuickWorkspaceAction::Settings => {
                    self.open_settings_page(crate::views::settings::PAGE_GENERAL, window, cx)
                }
                QuickWorkspaceAction::Keymap => self.open_keymap_tab(window, cx),
            },
            QuickPaletteTarget::Connection { connection_id, .. } => {
                // An unloaded connection loads its database tree through the
                // same handler the sidebar's expand uses.
                self.open_connection(&connection_id, window, cx);
            }
            QuickPaletteTarget::Database {
                connection_id,
                database,
                redis,
                ..
            } => {
                if redis {
                    let db = crate::redis_backend::parse_redis_db_index(&database);
                    self.open_redis_tab(&connection_id, db, false, window, cx);
                } else {
                    let key = format!("{connection_id}|{database}");
                    if !self.open_databases.contains(&key) {
                        self.toggle_database(&connection_id, &database, cx);
                    }
                    self.open_database_objects(&connection_id, &database, cx);
                }
            }
            QuickPaletteTarget::Table {
                connection_id,
                database,
                table,
                ..
            } => {
                self.open_table(&connection_id, &database, &table, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mysql_config(extra: serde_json::Value) -> serde_json::Value {
        let mut base = json!({
            "host": "localhost",
            "port": 3306,
            "username": "root",
            "password": "",
            "database": "app",
        });
        if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                base.insert(key.clone(), value.clone());
            }
        }
        base
    }

    fn connection(id: &str, name: &str, config: serde_json::Value) -> Connection {
        Connection {
            id: id.into(),
            name: name.into(),
            db_type: "mysql".into(),
            driver_profile: None,
            default_schema: None,
            config,
        }
    }

    fn local_inventory() -> (
        Vec<Connection>,
        HashMap<String, Vec<String>>,
        HashMap<String, Vec<String>>,
        HashMap<String, Vec<String>>,
    ) {
        let connections = vec![
            connection("conn-mysql", "Orders DB", mysql_config(json!({}))),
            connection("conn-pg", "Analytics", mysql_config(json!({}))),
        ];
        let mut databases = HashMap::new();
        databases.insert(
            "conn-mysql".to_string(),
            vec!["app".to_string(), "ops".to_string()],
        );
        let mut tables = HashMap::new();
        tables.insert(
            "conn-mysql|app".to_string(),
            vec!["users".to_string(), "orders".to_string()],
        );
        (connections, databases, tables, HashMap::new())
    }

    #[test]
    fn local_palette_indexes_actions_connections_databases_and_tables() {
        let (connections, databases, tables, schemas) = local_inventory();
        let model = build_quick_palette(&connections, &databases, &tables, &schemas);

        let titles: Vec<&str> = model.sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["工作区操作", "连接", "数据库", "表"]);

        let actions = &model.sections[0].entries;
        let keys: Vec<&str> = actions
            .iter()
            .map(|entry| match entry.target {
                QuickPaletteTarget::Action(action) => action.key(),
                _ => "other",
            })
            .collect();
        assert_eq!(
            keys,
            [
                "new_query",
                "query_history",
                "schema_sync",
                "data_sync",
                "er_diagram",
                "settings",
                "keymap"
            ]
        );

        // Loaded connection, and the unloaded one is still present with a hint.
        let conn_section = &model.sections[1];
        assert_eq!(conn_section.entries.len(), 2);
        assert!(!conn_section.entries[0].unloaded);
        assert_eq!(conn_section.entries[0].label, "Orders DB");
        assert!(conn_section.entries[1].unloaded);
        assert_eq!(conn_section.entries[1].label, "Analytics");
        assert!(matches!(
            conn_section.entries[1].target,
            QuickPaletteTarget::Connection {
                loaded: false,
                ..
            }
        ));

        // Databases include the unloaded-tables one with a hint.
        let db_section = &model.sections[2];
        assert_eq!(db_section.entries.len(), 2);
        assert_eq!(db_section.entries[0].label, "app");
        assert!(!db_section.entries[0].unloaded);
        assert_eq!(db_section.entries[1].label, "ops");
        assert!(db_section.entries[1].unloaded);
        assert_eq!(db_section.entries[0].context, "Orders DB");

        // Tables carry connection/database context and search keywords, and
        // are mapped back from their unfiltered input-model path.
        let table_section = &model.sections[3];
        assert_eq!(table_section.entries.len(), 2);
        assert_eq!(table_section.entries[0].context, "Orders DB / app");
        assert!(table_section.entries[0]
            .keywords
            .iter()
            .any(|keyword| keyword == "Orders DB"));
        assert!(table_section.entries[0]
            .keywords
            .iter()
            .any(|keyword| keyword == "conn-mysql"));
        assert!(table_section.entries[0]
            .keywords
            .iter()
            .any(|keyword| keyword == "app"));
        assert_eq!(
            model
                .target_for_path(IndexPath::new(1).section(3))
                .map(|entry| entry.label.as_str()),
            Some("orders")
        );

        // Query-history records are not indexed as rows; only the action is.
        assert!(!model
            .entries()
            .any(|entry| entry.element_id.starts_with("quick:history")));
        assert!(model.entries().any(|entry| matches!(
            entry.target,
            QuickPaletteTarget::Action(QuickWorkspaceAction::QueryHistory)
        )));
    }

    #[test]
    fn element_ids_are_stable_and_domain_derived() {
        let (connections, databases, tables, schemas) = local_inventory();
        let model = build_quick_palette(&connections, &databases, &tables, &schemas);

        let table_id = model
            .entries()
            .find(|entry| entry.label == "users")
            .map(|entry| entry.element_id.clone())
            .expect("users table entry");
        assert_eq!(table_id, "quick:table:conn-mysql:app:app:users");
        assert_eq!(
            model
                .entry_by_element_id("quick:database:conn-mysql:app")
                .map(|entry| entry.label.as_str()),
            Some("app")
        );
        assert_eq!(
            model
                .entry_by_element_id("quick:connection:conn-pg")
                .map(|entry| entry.label.as_str()),
            Some("Analytics")
        );
        assert_eq!(
            model
                .entry_by_element_id("quick:action:new_query")
                .map(|entry| entry.label.as_str()),
            Some(tr("新建查询"))
        );

        // Reordering the source inventory keeps the same domain identity.
        let mut reordered_connections = connections.clone();
        reordered_connections.reverse();
        let mut reordered_tables = tables.clone();
        reordered_tables.insert(
            "conn-mysql|app".to_string(),
            vec!["orders".to_string(), "users".to_string()],
        );
        let reordered =
            build_quick_palette(&reordered_connections, &databases, &reordered_tables, &schemas);
        assert_eq!(
            reordered
                .entry_by_element_id(&table_id)
                .map(|entry| entry.element_id.clone()),
            Some(table_id)
        );
        assert_eq!(
            reordered
                .entry_by_element_id("quick:database:conn-mysql:app")
                .map(|entry| entry.label.as_str()),
            Some("app")
        );
    }

    #[test]
    fn badges_follow_the_sidebar_scope_rules_and_read_only_is_independent() {
        let wide = connection(
            "wide",
            "Wide",
            mysql_config(json!({"is_production": true, "read_only": true})),
        );
        // The default database scope badges the database, not the connection.
        assert_eq!(wide.production_badge_scope(), "database");
        assert!(!palette_badges(&wide, QuickPaletteKind::Connection, None).production);
        assert!(palette_badges(&wide, QuickPaletteKind::Database, Some("app")).production);
        assert!(!palette_badges(&wide, QuickPaletteKind::Table, Some("app")).production);
        assert!(palette_badges(&wide, QuickPaletteKind::Database, Some("app")).read_only);
        assert!(palette_badges(&wide, QuickPaletteKind::Table, Some("app")).read_only);

        let scoped = connection(
            "scoped",
            "Scoped",
            mysql_config(json!({
                "is_production": false,
                "production_databases": ["prod"],
                "production_badge_scope": "connection",
            })),
        );
        assert!(palette_badges(&scoped, QuickPaletteKind::Connection, None).production);
        assert!(!palette_badges(&scoped, QuickPaletteKind::Database, Some("prod")).production);
        assert!(!palette_badges(&scoped, QuickPaletteKind::Table, Some("prod")).production);
        assert!(!palette_badges(&scoped, QuickPaletteKind::Connection, None).read_only);

        let selected = connection(
            "selected",
            "Selected",
            mysql_config(json!({
                "is_production": false,
                "production_databases": ["Prod_App"],
                "production_badge_scope": "database",
            })),
        );
        assert!(!palette_badges(&selected, QuickPaletteKind::Connection, None).production);
        assert!(palette_badges(&selected, QuickPaletteKind::Database, Some("prod_app")).production);
        assert!(!palette_badges(&selected, QuickPaletteKind::Database, Some("staging")).production);
        assert!(!palette_badges(&selected, QuickPaletteKind::Table, Some("prod_app")).production);

        let table_scope = connection(
            "tables",
            "Tables",
            mysql_config(json!({
                "is_production": false,
                "production_databases": ["prod"],
                "production_badge_scope": "table",
                "read_only": true,
            })),
        );
        assert!(!palette_badges(&table_scope, QuickPaletteKind::Connection, None).production);
        assert!(!palette_badges(&table_scope, QuickPaletteKind::Database, Some("prod")).production);
        assert!(palette_badges(&table_scope, QuickPaletteKind::Table, Some("prod")).production);
        assert!(!palette_badges(&table_scope, QuickPaletteKind::Table, Some("app")).production);
        assert!(palette_badges(&table_scope, QuickPaletteKind::Table, Some("prod")).read_only);
    }

    #[test]
    fn palette_is_built_from_local_state_without_network_types() {
        // The builder is a pure function over the local maps; an empty
        // inventory still yields the workspace actions and no connection rows.
        let model = build_quick_palette(
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert_eq!(model.sections.len(), 1);
        assert_eq!(model.sections[0].entries.len(), QuickWorkspaceAction::ALL.len());
    }

    #[gpui::test]
    fn cmd_p_palette_escape_restores_workspace_focus_and_cmd_w_closes_tab(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui_kit::component::WindowExt as _;
        use std::borrow::Cow;
        use std::time::Duration;

        let dir = std::env::temp_dir().join(format!("omdb-gpui-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("OMDB_DATA_DIR", &dir);

        cx.update(|cx| {
            cx.text_system()
                .add_fonts(
                    guic_gpui_assets::BUNDLED_FONTS
                        .iter()
                        .map(|font| Cow::Borrowed(*font))
                        .collect(),
                )
                .expect("bundled fonts must load");
            gpui_kit::init(cx);
            crate::keymap::install(cx);
            crate::theme::apply(crate::theme::ThemeChoice::GlassLight, true, cx);
        });
        let initial_settings = crate::load_settings();
        crate::save_settings(
            &initial_settings.language,
            crate::theme::ThemeChoice::GlassLight,
            None,
            &initial_settings.fonts(),
            initial_settings.grid_show_types,
            initial_settings.show_comments,
            initial_settings.grid_zoom,
        );

        let opened = cx.update(|cx| crate::open_shell_window(cx, None, false));
        assert!(opened, "open_shell_window should succeed");
        cx.run_until_parked();

        let win_handle = cx.windows()[0];
        let mut visual_cx = gpui::VisualTestContext::from_window(win_handle, cx);
        visual_cx.simulate_resize(gpui_kit::size(px(1200.), px(780.)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        };

        let app: Entity<Omdb> = visual_cx
            .update(|window, cx| {
                window
                    .root::<gpui_kit::component::Root>()
                    .flatten()
                    .and_then(|r| r.read(cx).view().clone().downcast::<Omdb>().ok())
            })
            .expect("main window Root should wrap Omdb entity");

        // Give the workspace one active query tab that Cmd+W can close.
        visual_cx.update(|window, cx| {
            app.update(cx, |this, cx| this.open_query(window, cx));
        });
        draw(&mut visual_cx);
        assert!(visual_cx.read_entity(&app, |this, _| this.show_query && this.queries.len() == 1));
        visual_cx.update(|window, cx| {
            app.update(cx, |this, cx| this.focus_workspace(window, cx));
        });
        draw(&mut visual_cx);

        // Cmd+P opens the quick-open palette as a dialog.
        visual_cx.simulate_keystrokes("cmd-p");
        draw(&mut visual_cx);
        assert!(
            visual_cx.read_entity(&app, |this, _| this.quick_palette.is_some()),
            "Cmd+P should open the quick-open palette"
        );
        assert!(
            visual_cx.update(|window, cx| window.has_active_dialog(cx)),
            "the palette should be hosted in a dialog"
        );

        // Escape dismisses it and restores workspace focus.
        visual_cx.simulate_keystrokes("escape");
        draw(&mut visual_cx);
        visual_cx.executor().advance_clock(Duration::from_millis(600));
        draw(&mut visual_cx);
        assert!(visual_cx.read_entity(&app, |this, _| this.quick_palette.is_none()));
        assert!(
            visual_cx.update(|window, cx| app.read(cx).focus_handle.is_focused(window)),
            "Escape must restore focus to the workspace"
        );
        assert!(
            visual_cx.update(|window, cx| window.is_action_available(&crate::CloseTab, cx)),
            "Cmd+W must be available immediately after the palette closes"
        );

        // Cmd+W then closes the active tab cleanly.
        visual_cx.simulate_keystrokes("cmd-w");
        draw(&mut visual_cx);
        assert!(
            visual_cx.read_entity(&app, |this, _| this.queries.is_empty() && !this.show_query),
            "Cmd+W after dismissing the palette should close the active tab"
        );

        std::fs::remove_dir_all(&dir).ok();
    }
}
