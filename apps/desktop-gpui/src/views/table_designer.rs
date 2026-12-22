//! Navicat-style Table Designer (`新建表` / `设计表`) main-window tab.
//!
//! Opens in its own workspace tab from either:
//! - Database context menu → `新建表` (Create mode)
//! - Table context menu → `设计表` (Edit mode)
//!
//! Supports editing columns (with bottom field property inspector for default
//! value, auto-increment, unsigned), indexes, foreign keys, table options, and
//! live CREATE/ALTER SQL preview before saving to the live database.

use std::collections::HashSet;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tab::{Tab as UiTab, TabBar};
use gpui_kit::component::{Disableable, ThemeColor};
use gpui_kit::{Anchor, Subscription, WeakEntity};

use crate::table_design::{
    column_spec_from_meta, extract_table_options_from_ddl, fk_spec_from_info, generate_alter_ddl,
    generate_create_ddl, index_spec_from_info, is_dirty as diff_is_dirty, ColumnSpec, DdlPlan,
    DesignerDialect, ForeignKeySpec, IndexKind, IndexSpec, TableDesignSpec, TableOptionsSpec,
    FK_ACTIONS, MYSQL_CHARSETS, MYSQL_ENGINES,
};
use crate::ui::controls::{compact_select, status_tag};
use crate::views::sync_common::sql_preview_panel;
use crate::*;

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum DesignerMode {
    Create,
    Edit { original_table: String },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DesignerSubTab {
    Fields,
    Indexes,
    ForeignKeys,
    Options,
    SqlPreview,
}

struct ColumnRowState {
    row_id: u64,
    name_input: Entity<InputState>,
    type_input: Entity<InputState>,
    length_input: Entity<InputState>,
    decimals_input: Entity<InputState>,
    default_input: Entity<InputState>,
    comment_input: Entity<InputState>,
    not_null: bool,
    primary_key: bool,
    auto_increment: bool,
    unsigned: bool,
    extra: String,
    _subscriptions: Vec<Subscription>,
}

struct IndexRowState {
    row_id: u64,
    name_input: Entity<InputState>,
    comment_input: Entity<InputState>,
    columns: Vec<String>,
    index_kind: IndexKind,
    method: String,
    is_primary: bool,
    _subscriptions: Vec<Subscription>,
}

struct ForeignKeyRowState {
    row_id: u64,
    name_input: Entity<InputState>,
    column: String,
    ref_table: String,
    ref_column_input: Entity<InputState>,
    on_delete: String,
    on_update: String,
    _subscriptions: Vec<Subscription>,
}

struct OptionsState {
    comment_input: Entity<InputState>,
    engine: String,
    charset: String,
    collation_input: Entity<InputState>,
    auto_increment_input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

pub(crate) struct TableDesignerView {
    main_app: WeakEntity<Omdb>,
    tab_key: String,
    connection: Connection,
    database: String,
    schema: String,
    dialect: DesignerDialect,
    mode: DesignerMode,
    sub_tab: DesignerSubTab,
    next_row_id: u64,

    table_name_input: Entity<InputState>,
    fields: Vec<ColumnRowState>,
    indexes: Vec<IndexRowState>,
    foreign_keys: Vec<ForeignKeyRowState>,
    options: OptionsState,

    selected_field_row: Option<u64>,
    selected_index_row: Option<u64>,
    selected_fk_row: Option<u64>,

    original_snapshot: TableDesignSpec,
    available_tables: Vec<String>,
    loading: bool,
    saving: bool,
    error: Option<String>,
    copied_sql: bool,
    _subscriptions: Vec<Subscription>,
}

impl TableDesignerView {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        main_app: WeakEntity<Omdb>,
        tab_key: String,
        connection: Connection,
        database: String,
        schema: String,
        mode: DesignerMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let dialect = DesignerDialect::from_db_type(&connection.db_type);
        let initial_table_name = match &mode {
            DesignerMode::Create => String::new(),
            DesignerMode::Edit { original_table } => original_table.clone(),
        };

        let table_name_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder(tr("输入表名"));
            if !initial_table_name.is_empty() {
                st.set_value(initial_table_name.clone(), window, cx);
            }
            st
        });
        let sub_name = cx.subscribe(&table_name_input, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });

        let options = Self::build_options_state(&TableOptionsSpec::default(), window, cx);
        let is_edit = matches!(mode, DesignerMode::Edit { .. });

        let mut view = Self {
            main_app,
            tab_key,
            connection,
            database,
            schema,
            dialect,
            mode,
            sub_tab: DesignerSubTab::Fields,
            next_row_id: 1,
            table_name_input,
            fields: Vec::new(),
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            options,
            selected_field_row: None,
            selected_index_row: None,
            selected_fk_row: None,
            original_snapshot: TableDesignSpec::default(),
            available_tables: Vec::new(),
            loading: is_edit,
            saving: false,
            error: None,
            copied_sql: false,
            _subscriptions: vec![sub_name],
        };

        if is_edit {
            view.load_existing(window, cx);
        } else {
            let row_id = view.alloc_row_id();
            let pk = dialect.default_pk_column(row_id);
            let row = Self::build_column_row(&pk, window, cx);
            view.selected_field_row = Some(row_id);
            view.fields.push(row);
            view.load_available_tables(window, cx);
        }

        view
    }

    fn alloc_row_id(&mut self) -> u64 {
        let id = self.next_row_id;
        self.next_row_id = self.next_row_id.saturating_add(1);
        id
    }

    fn subscribe_input(
        input: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe(input, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
    }

    fn build_column_row(
        spec: &ColumnSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ColumnRowState {
        let name_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(tr("字段名"));
            s.set_value(spec.name.clone(), window, cx);
            s
        });
        let type_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(tr("类型"));
            s.set_value(spec.data_type.clone(), window, cx);
            s
        });
        let length_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("—");
            s.set_value(spec.length.clone(), window, cx);
            s
        });
        let decimals_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("—");
            s.set_value(spec.decimals.clone(), window, cx);
            s
        });
        let default_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(tr("无默认值"));
            s.set_value(spec.default_value.clone(), window, cx);
            s
        });
        let comment_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(tr("注释"));
            s.set_value(spec.comment.clone(), window, cx);
            s
        });

        let subs = vec![
            Self::subscribe_input(&name_input, cx),
            Self::subscribe_input(&type_input, cx),
            Self::subscribe_input(&length_input, cx),
            Self::subscribe_input(&decimals_input, cx),
            Self::subscribe_input(&default_input, cx),
            Self::subscribe_input(&comment_input, cx),
        ];

        ColumnRowState {
            row_id: spec.row_id,
            name_input,
            type_input,
            length_input,
            decimals_input,
            default_input,
            comment_input,
            not_null: spec.not_null,
            primary_key: spec.primary_key,
            auto_increment: spec.auto_increment,
            unsigned: spec.unsigned,
            extra: spec.extra.clone(),
            _subscriptions: subs,
        }
    }

    fn build_index_row(
        spec: &IndexSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> IndexRowState {
        let name_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(tr("索引名（留空自动生成）"));
            s.set_value(spec.name.clone(), window, cx);
            s
        });
        let comment_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(tr("注释"));
            s.set_value(spec.comment.clone(), window, cx);
            s
        });
        let subs = vec![
            Self::subscribe_input(&name_input, cx),
            Self::subscribe_input(&comment_input, cx),
        ];

        IndexRowState {
            row_id: spec.row_id,
            name_input,
            comment_input,
            columns: spec.columns.clone(),
            index_kind: spec.index_kind,
            method: spec.method.clone(),
            is_primary: spec.is_primary,
            _subscriptions: subs,
        }
    }

    fn build_fk_row(
        spec: &ForeignKeySpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ForeignKeyRowState {
        let name_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(tr("约束名（留空自动生成）"));
            s.set_value(spec.name.clone(), window, cx);
            s
        });
        let ref_column_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("id");
            s.set_value(spec.ref_column.clone(), window, cx);
            s
        });
        let subs = vec![
            Self::subscribe_input(&name_input, cx),
            Self::subscribe_input(&ref_column_input, cx),
        ];

        ForeignKeyRowState {
            row_id: spec.row_id,
            name_input,
            column: spec.column.clone(),
            ref_table: spec.ref_table.clone(),
            ref_column_input,
            on_delete: spec.on_delete.clone(),
            on_update: spec.on_update.clone(),
            _subscriptions: subs,
        }
    }

    fn build_options_state(
        spec: &TableOptionsSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> OptionsState {
        let comment_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(tr("表注释"));
            s.set_value(spec.comment.clone(), window, cx);
            s
        });
        let collation_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("utf8mb4_general_ci");
            s.set_value(spec.collation.clone(), window, cx);
            s
        });
        let auto_increment_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("1");
            s.set_value(spec.auto_increment.clone(), window, cx);
            s
        });
        let subs = vec![
            Self::subscribe_input(&comment_input, cx),
            Self::subscribe_input(&collation_input, cx),
            Self::subscribe_input(&auto_increment_input, cx),
        ];

        OptionsState {
            comment_input,
            engine: spec.engine.clone(),
            charset: spec.charset.clone(),
            collation_input,
            auto_increment_input,
            _subscriptions: subs,
        }
    }

    fn snapshot(&self, cx: &App) -> TableDesignSpec {
        TableDesignSpec {
            table_name: self.table_name_input.read(cx).value().trim().to_string(),
            columns: self
                .fields
                .iter()
                .map(|row| ColumnSpec {
                    row_id: row.row_id,
                    name: row.name_input.read(cx).value().trim().to_string(),
                    data_type: row.type_input.read(cx).value().trim().to_string(),
                    length: row.length_input.read(cx).value().trim().to_string(),
                    decimals: row.decimals_input.read(cx).value().trim().to_string(),
                    not_null: row.not_null,
                    primary_key: row.primary_key,
                    auto_increment: row.auto_increment,
                    unsigned: row.unsigned,
                    default_value: row.default_input.read(cx).value().to_string(),
                    comment: row.comment_input.read(cx).value().trim().to_string(),
                    extra: row.extra.clone(),
                })
                .collect(),
            indexes: self
                .indexes
                .iter()
                .map(|row| IndexSpec {
                    row_id: row.row_id,
                    name: row.name_input.read(cx).value().trim().to_string(),
                    columns: row.columns.clone(),
                    index_kind: row.index_kind,
                    method: row.method.clone(),
                    comment: row.comment_input.read(cx).value().trim().to_string(),
                    is_primary: row.is_primary,
                })
                .collect(),
            foreign_keys: self
                .foreign_keys
                .iter()
                .map(|row| ForeignKeySpec {
                    row_id: row.row_id,
                    name: row.name_input.read(cx).value().trim().to_string(),
                    column: row.column.clone(),
                    ref_table: row.ref_table.clone(),
                    ref_column: row.ref_column_input.read(cx).value().trim().to_string(),
                    on_delete: row.on_delete.clone(),
                    on_update: row.on_update.clone(),
                })
                .collect(),
            options: TableOptionsSpec {
                comment: self.options.comment_input.read(cx).value().trim().to_string(),
                engine: self.options.engine.clone(),
                charset: self.options.charset.clone(),
                collation: self.options.collation_input.read(cx).value().trim().to_string(),
                auto_increment: self
                    .options
                    .auto_increment_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_string(),
            },
        }
    }

    pub(crate) fn is_dirty(&self, cx: &App) -> bool {
        if self.loading {
            return false;
        }
        let draft = self.snapshot(cx);
        diff_is_dirty(
            matches!(self.mode, DesignerMode::Create),
            &self.original_snapshot,
            &draft,
        )
    }

    fn build_ddl_plan(&self, cx: &App) -> DdlPlan {
        let draft = self.snapshot(cx);
        match &self.mode {
            DesignerMode::Create => generate_create_ddl(self.dialect, &self.schema, &draft),
            DesignerMode::Edit { .. } => {
                generate_alter_ddl(self.dialect, &self.schema, &self.original_snapshot, &draft)
            }
        }
    }

    fn load_available_tables(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let conn_id = self.connection.id.clone();
        let db = self.database.clone();
        let schema = self.schema.clone();
        cx.spawn_in(window, async move |weak, cx| {
            let tables = cx
                .background_executor()
                .spawn(async move { fetch_tables(&conn_id, &db, &schema) })
                .await;
            if let Ok(list) = tables {
                let _ = weak.update_in(cx, |this, _window, cx| {
                    this.available_tables = list;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn load_existing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let DesignerMode::Edit { original_table } = &self.mode else {
            return;
        };
        let table = original_table.clone();
        let conn_id = self.connection.id.clone();
        let db = self.database.clone();
        let schema = self.schema.clone();
        let capabilities = self.connection.props_capabilities();

        self.loading = true;
        self.error = None;
        cx.notify();

        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let props = fetch_table_props(&conn_id, &db, &schema, &table, capabilities)?;
                    let tables = fetch_tables(&conn_id, &db, &schema).unwrap_or_default();
                    Ok::<_, String>((props, tables))
                })
                .await;

            let _ = weak.update_in(cx, |this, window, cx| {
                this.loading = false;
                match result {
                    Ok((props, tables)) => {
                        this.available_tables = tables;
                        this.apply_loaded_props(props, window, cx);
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

    fn apply_loaded_props(
        &mut self,
        props: TableProps,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let table_name = match &self.mode {
            DesignerMode::Edit { original_table } => original_table.clone(),
            DesignerMode::Create => String::new(),
        };
        self.table_name_input
            .update(cx, |s, cx| s.set_value(table_name.clone(), window, cx));

        self.fields.clear();
        self.indexes.clear();
        self.foreign_keys.clear();

        let mut col_specs = Vec::with_capacity(props.columns.len());
        for meta in &props.columns {
            let row_id = self.alloc_row_id();
            let spec = column_spec_from_meta(row_id, meta, self.dialect);
            self.fields.push(Self::build_column_row(&spec, window, cx));
            col_specs.push(spec);
        }

        let mut idx_specs = Vec::with_capacity(props.indexes.len());
        for info in &props.indexes {
            let row_id = self.alloc_row_id();
            let spec = index_spec_from_info(row_id, info);
            self.indexes.push(Self::build_index_row(&spec, window, cx));
            idx_specs.push(spec);
        }

        let mut fk_specs = Vec::with_capacity(props.foreign_keys.len());
        for info in &props.foreign_keys {
            let row_id = self.alloc_row_id();
            let spec = fk_spec_from_info(row_id, info);
            self.foreign_keys.push(Self::build_fk_row(&spec, window, cx));
            fk_specs.push(spec);
        }

        let options_spec = extract_table_options_from_ddl(&props.ddl, self.dialect);
        self.options = Self::build_options_state(&options_spec, window, cx);

        self.selected_field_row = self.fields.first().map(|r| r.row_id);
        self.selected_index_row = self.indexes.first().map(|r| r.row_id);
        self.selected_fk_row = self.foreign_keys.first().map(|r| r.row_id);

        if let Some(err) = props.columns_error.or(props.indexes_error) {
            self.error = Some(err);
        }

        self.original_snapshot = TableDesignSpec {
            table_name,
            columns: col_specs,
            indexes: idx_specs,
            foreign_keys: fk_specs,
            options: options_spec,
        };
    }

    fn new_empty_column_spec(&mut self) -> ColumnSpec {
        let row_id = self.alloc_row_id();
        let default_type = match self.dialect {
            DesignerDialect::MySql => "varchar",
            DesignerDialect::Postgres => "varchar",
            DesignerDialect::Sqlite => "TEXT",
            DesignerDialect::SqlServer => "nvarchar",
            DesignerDialect::Oracle => "VARCHAR2",
        };
        let default_len = if self.dialect == DesignerDialect::Sqlite {
            ""
        } else {
            "255"
        };
        ColumnSpec {
            row_id,
            name: format!("col_{}", self.fields.len() + 1),
            data_type: default_type.to_string(),
            length: default_len.to_string(),
            decimals: String::new(),
            not_null: false,
            primary_key: false,
            auto_increment: false,
            unsigned: false,
            default_value: String::new(),
            comment: String::new(),
            extra: String::new(),
        }
    }

    fn add_field(&mut self, insert_after_selected: bool, window: &mut Window, cx: &mut Context<Self>) {
        let spec = self.new_empty_column_spec();
        let row_id = spec.row_id;
        let row = Self::build_column_row(&spec, window, cx);
        if insert_after_selected {
            if let Some(sel) = self.selected_field_row {
                if let Some(pos) = self.fields.iter().position(|r| r.row_id == sel) {
                    self.fields.insert(pos + 1, row);
                } else {
                    self.fields.push(row);
                }
            } else {
                self.fields.push(row);
            }
        } else {
            self.fields.push(row);
        }
        self.selected_field_row = Some(row_id);
        self.error = None;
        cx.notify();
    }

    fn add_index(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row_id = self.alloc_row_id();
        let first_col = self
            .fields
            .first()
            .map(|f| f.name_input.read(cx).value().trim().to_string())
            .filter(|s| !s.is_empty())
            .into_iter()
            .collect();
        let spec = IndexSpec {
            row_id,
            name: String::new(),
            columns: first_col,
            index_kind: IndexKind::Normal,
            method: String::new(),
            comment: String::new(),
            is_primary: false,
        };
        let row = Self::build_index_row(&spec, window, cx);
        self.indexes.push(row);
        self.selected_index_row = Some(row_id);
        self.error = None;
        cx.notify();
    }

    fn add_foreign_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row_id = self.alloc_row_id();
        let first_col = self
            .fields
            .first()
            .map(|f| f.name_input.read(cx).value().trim().to_string())
            .unwrap_or_default();
        let first_ref = self.available_tables.first().cloned().unwrap_or_default();
        let spec = ForeignKeySpec {
            row_id,
            name: String::new(),
            column: first_col,
            ref_table: first_ref,
            ref_column: "id".to_string(),
            on_delete: String::new(),
            on_update: String::new(),
        };
        let row = Self::build_fk_row(&spec, window, cx);
        self.foreign_keys.push(row);
        self.selected_fk_row = Some(row_id);
        self.error = None;
        cx.notify();
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        match self.sub_tab {
            DesignerSubTab::Fields => {
                let Some(sel) = self.selected_field_row else {
                    return;
                };
                if let Some(pos) = self.fields.iter().position(|r| r.row_id == sel) {
                    self.fields.remove(pos);
                    self.selected_field_row = self
                        .fields
                        .get(pos)
                        .or_else(|| self.fields.last())
                        .map(|r| r.row_id);
                    cx.notify();
                }
            }
            DesignerSubTab::Indexes => {
                let Some(sel) = self.selected_index_row else {
                    return;
                };
                if let Some(pos) = self.indexes.iter().position(|r| r.row_id == sel) {
                    if self.indexes[pos].is_primary {
                        return;
                    }
                    self.indexes.remove(pos);
                    self.selected_index_row = self
                        .indexes
                        .get(pos)
                        .or_else(|| self.indexes.last())
                        .map(|r| r.row_id);
                    cx.notify();
                }
            }
            DesignerSubTab::ForeignKeys => {
                let Some(sel) = self.selected_fk_row else {
                    return;
                };
                if let Some(pos) = self.foreign_keys.iter().position(|r| r.row_id == sel) {
                    self.foreign_keys.remove(pos);
                    self.selected_fk_row = self
                        .foreign_keys
                        .get(pos)
                        .or_else(|| self.foreign_keys.last())
                        .map(|r| r.row_id);
                    cx.notify();
                }
            }
            DesignerSubTab::Options | DesignerSubTab::SqlPreview => {}
        }
    }

    fn move_selected_field(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(sel) = self.selected_field_row else {
            return;
        };
        let Some(pos) = self.fields.iter().position(|r| r.row_id == sel) else {
            return;
        };
        let target = pos as isize + delta;
        if target < 0 || target >= self.fields.len() as isize {
            return;
        }
        self.fields.swap(pos, target as usize);
        cx.notify();
    }

    fn copy_sql(&mut self, sql: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(sql));
        self.copied_sql = true;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(2))
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.copied_sql = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.loading {
            return;
        }
        if self.connection.is_read_only() {
            self.error = Some(tr("只读连接，禁止执行写操作").to_string());
            cx.notify();
            return;
        }
        let plan = self.build_ddl_plan(cx);
        if !plan.errors.is_empty() {
            self.error = Some(plan.errors.join("；"));
            cx.notify();
            return;
        }
        if plan.statements.is_empty() {
            let main_app = self.main_app.clone();
            let _ = main_app.update(cx, |app, cx| {
                app.show_notice(tr("没有需要保存的更改"), cx);
            });
            return;
        }

        let is_production = self.connection.is_production_database(&self.database);
        let destructive = crate::ddl_statements_destructive(&plan.statements);
        if is_production || destructive {
            self.confirm_save_destructive(&plan, is_production, destructive, window, cx);
            return;
        }

        let was_create = matches!(self.mode, DesignerMode::Create);
        let saved_table = self.table_name_input.read(cx).value().trim().to_string();
        let statements = plan.statements;
        self.execute_save(statements, was_create, saved_table, window, cx);
    }

    fn confirm_save_destructive(
        &mut self,
        plan: &DdlPlan,
        is_production: bool,
        destructive: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.entity().downgrade();
        let statements = plan.statements.clone();
        let was_create = matches!(self.mode, DesignerMode::Create);
        let saved_table = self.table_name_input.read(cx).value().trim().to_string();
        let connection_name = self.connection.name.clone();
        let database = self.database.clone();
        let table_label = match &self.mode {
            DesignerMode::Create => {
                if saved_table.is_empty() {
                    tr("新表").to_string()
                } else {
                    saved_table.clone()
                }
            }
            DesignerMode::Edit { original_table } => original_table.clone(),
        };
        let target_line = format!("{connection_name} / {database} / {table_label}");
        let warning = match (is_production, destructive) {
            (true, true) => Some(tr("目标位于生产环境，且 DDL 包含删除列、索引或约束等破坏性操作。")),
            (true, false) => Some(tr("目标位于生产环境，DDL 将立即生效。")),
            (false, true) => Some(tr("DDL 包含删除列、索引或约束等破坏性操作。")),
            (false, false) => None,
        };
        let sql_preview = statements
            .iter()
            .map(|statement| format!("{statement};"))
            .collect::<Vec<_>>()
            .join("\n");
        let title = if is_production {
            tr("确认在生产环境执行 DDL")
        } else {
            tr("确认破坏性 DDL")
        };
        window.open_dialog(cx, move |dialog, _window, cx| {
            let colors = cx.theme().colors;
            let fonts = crate::fonts::active(cx);
            let confirm_weak = weak.clone();
            let confirm_statements = statements.clone();
            let confirm_saved = saved_table.clone();
            let body = v_flex()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(target_line.clone()),
                )
                .when_some(warning, |this, warning| {
                    this.child(
                        div()
                            .w_full()
                            .p_2()
                            .rounded(px(ui::tokens::CONTROL_RADIUS))
                            .border_1()
                            .border_color(colors.danger.opacity(0.4))
                            .bg(colors.danger.opacity(0.08))
                            .text_xs()
                            .text_color(colors.danger)
                            .child(warning),
                    )
                })
                .child(
                    div()
                        .id("table-designer-confirm-sql")
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .p_2()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.border)
                        .bg(crate::theme::raised())
                        .font_family(fonts.query_family.clone())
                        .text_xs()
                        .child(sql_preview.clone()),
                );
            let footer = gpui_kit::component::dialog::DialogFooter::new()
                .child(
                    Button::new("td-save-confirm-cancel")
                        .outline()
                        .small()
                        .label(tr("取消"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    Button::new("td-save-confirm-ok")
                        .danger()
                        .small()
                        .label(tr("继续保存"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let statements = confirm_statements.clone();
                            let saved = confirm_saved.clone();
                            let _ = confirm_weak.update(cx, |this, cx| {
                                this.execute_save(statements, was_create, saved, window, cx);
                            });
                        }),
                );
            dialog
                .title(title)
                .w(px(540.))
                .child(body)
                .footer(footer)
        });
    }

    fn execute_save(
        &mut self,
        statements: Vec<String>,
        was_create: bool,
        saved_table: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving {
            return;
        }
        if self.connection.is_read_only() {
            self.error = Some(tr("只读连接，禁止执行写操作").to_string());
            cx.notify();
            return;
        }
        let connection = self.connection.clone();
        let database = self.database.clone();
        let schema = self.schema.clone();
        let tab_key = self.tab_key.clone();
        let main_app = self.main_app.clone();

        self.saving = true;
        self.error = None;
        cx.notify();

        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    for stmt in &statements {
                        run_sql(&connection, &database, &schema, stmt, 0, None)?;
                    }
                    Ok::<_, String>(())
                })
                .await;

            let _ = weak.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        let conn_id = this.connection.id.clone();
                        let db = this.database.clone();
                        this.mode = DesignerMode::Edit {
                            original_table: saved_table.clone(),
                        };
                        let _ = main_app.update(cx, |app, cx| {
                            app.on_table_designer_saved(
                                &tab_key,
                                &conn_id,
                                &db,
                                &saved_table,
                                was_create,
                                cx,
                            );
                        });
                        this.load_existing(window, cx);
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

    fn current_column_names(&self, cx: &App) -> Vec<String> {
        self.fields
            .iter()
            .map(|r| r.name_input.read(cx).value().trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    fn can_delete_selected(&self) -> bool {
        match self.sub_tab {
            DesignerSubTab::Fields => self.selected_field_row.is_some(),
            DesignerSubTab::Indexes => self
                .selected_index_row
                .and_then(|id| self.indexes.iter().find(|r| r.row_id == id))
                .is_some_and(|r| !r.is_primary),
            DesignerSubTab::ForeignKeys => self.selected_fk_row.is_some(),
            DesignerSubTab::Options | DesignerSubTab::SqlPreview => false,
        }
    }

    fn selected_field_index(&self) -> Option<usize> {
        let sel = self.selected_field_row?;
        self.fields.iter().position(|r| r.row_id == sel)
    }

    fn render_toolbar(&self, plan: &DdlPlan, colors: ThemeColor, cx: &mut Context<Self>) -> impl IntoElement {
        let is_create = matches!(self.mode, DesignerMode::Create);
        let is_read_only = self.connection.is_read_only();
        let is_production = self.connection.is_production_database(&self.database);
        let dirty = self.is_dirty(cx);
        let save_disabled = self.saving || self.loading || is_read_only || (!is_create && !dirty);
        let selected_idx = self.selected_field_index();
        let can_move_up = self.sub_tab == DesignerSubTab::Fields && selected_idx.is_some_and(|i| i > 0);
        let can_move_down = self.sub_tab == DesignerSubTab::Fields
            && selected_idx.is_some_and(|i| i + 1 < self.fields.len());

        let (add_label, show_add) = match self.sub_tab {
            DesignerSubTab::Fields => (tr("添加字段"), true),
            DesignerSubTab::Indexes => (tr("添加索引"), true),
            DesignerSubTab::ForeignKeys => (tr("添加外键"), true),
            DesignerSubTab::Options | DesignerSubTab::SqlPreview => (tr("添加字段"), false),
        };

        let mut bar = h_flex()
            .h_10()
            .flex_none()
            .w_full()
            .px_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(
                Button::new(SharedString::from(format!("td-save-{}", self.tab_key)))
                    .primary()
                    .small()
                    .disabled(save_disabled)
                    .icon(Icon::new(AssetIcon::Check).with_size(px(14.)))
                    .label(if self.saving {
                        tr("保存中…")
                    } else {
                        tr("保存")
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            );

        if show_add {
            bar = bar.child(
                Button::new(SharedString::from(format!("td-add-{}", self.tab_key)))
                    .outline()
                    .small()
                    .disabled(self.loading)
                    .icon(Icon::new(AssetIcon::Plus).with_size(px(13.)))
                    .label(add_label)
                    .on_click(cx.listener(|this, _, window, cx| match this.sub_tab {
                        DesignerSubTab::Fields => this.add_field(false, window, cx),
                        DesignerSubTab::Indexes => this.add_index(window, cx),
                        DesignerSubTab::ForeignKeys => this.add_foreign_key(window, cx),
                        DesignerSubTab::Options | DesignerSubTab::SqlPreview => {}
                    })),
            );
        }

        if self.sub_tab == DesignerSubTab::Fields {
            bar = bar
                .child(
                    Button::new(SharedString::from(format!("td-insert-{}", self.tab_key)))
                        .outline()
                        .small()
                        .disabled(self.loading || self.selected_field_row.is_none())
                        .label(tr("插入字段"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.add_field(true, window, cx)
                        })),
                )
                .child(
                    Button::new(SharedString::from(format!("td-up-{}", self.tab_key)))
                        .outline()
                        .small()
                        .disabled(self.loading || !can_move_up)
                        .icon(
                            crate::ui::icons::lucide(icondata_lu::LuArrowUp, 13.),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.move_selected_field(-1, cx)
                        })),
                )
                .child(
                    Button::new(SharedString::from(format!("td-down-{}", self.tab_key)))
                        .outline()
                        .small()
                        .disabled(self.loading || !can_move_down)
                        .icon(
                            crate::ui::icons::lucide(icondata_lu::LuArrowDown, 13.),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.move_selected_field(1, cx)
                        })),
                );
        }

        if matches!(
            self.sub_tab,
            DesignerSubTab::Fields | DesignerSubTab::Indexes | DesignerSubTab::ForeignKeys
        ) {
            bar = bar.child(
                Button::new(SharedString::from(format!("td-del-{}", self.tab_key)))
                    .outline()
                    .small()
                    .disabled(self.loading || !self.can_delete_selected())
                    .label(tr("删除"))
                    .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx))),
            );
        }

        if !is_create {
            bar = bar.child(
                Button::new(SharedString::from(format!("td-refresh-{}", self.tab_key)))
                    .ghost()
                    .small()
                    .disabled(self.loading || self.saving)
                    .label(tr("刷新"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.load_existing(window, cx)
                    })),
            );
        }

        if !plan.statements.is_empty() && self.sub_tab != DesignerSubTab::SqlPreview {
            bar = bar.child(status_tag(
                trf(
                    "{count} 条待执行 SQL",
                    &[("count", plan.statements.len().to_string())],
                ),
                colors.blue,
                colors,
            ));
        }

        bar.child(div().flex_1())
            .when(is_production, |this| {
                this.child(ui::controls::status_tag("PROD", colors.danger, colors))
            })
            .when(is_read_only, |this| {
                this.child(ui::controls::status_tag(tr("只读"), colors.warning, colors))
            })
            .child(
                div()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(format!("{} / {}", self.connection.name, self.database)),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.muted_foreground)
                    .child(tr("表名")),
            )
            .child(
                div()
                    .w(px(200.))
                    .child(Input::new(&self.table_name_input).small()),
            )
    }

    fn render_sub_tabs(&self, plan: &DdlPlan, colors: ThemeColor, cx: &mut Context<Self>) -> impl IntoElement {
        let show_fk = self.dialect.supports_foreign_keys();
        let selected_index = match self.sub_tab {
            DesignerSubTab::Fields => 0,
            DesignerSubTab::Indexes => 1,
            DesignerSubTab::ForeignKeys => 2,
            DesignerSubTab::Options => {
                if show_fk {
                    3
                } else {
                    2
                }
            }
            DesignerSubTab::SqlPreview => {
                if show_fk {
                    4
                } else {
                    3
                }
            }
        };

        let sql_label = if plan.statements.is_empty() {
            tr("SQL 预览").to_string()
        } else {
            format!("{} ({})", tr("SQL 预览"), plan.statements.len())
        };

        let weak = cx.entity().downgrade();
        h_flex()
            .h_9()
            .flex_none()
            .px_3()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(
                TabBar::new(SharedString::from(format!("table-designer-tabs-{}", self.tab_key)))
                    .underline()
                    .with_size(gpui_kit::component::Size::Medium)
                    .text_sm()
                    .selected_index(selected_index)
                    .on_click(move |index, _, cx| {
                        let next = match (*index, show_fk) {
                            (0, _) => DesignerSubTab::Fields,
                            (1, _) => DesignerSubTab::Indexes,
                            (2, true) => DesignerSubTab::ForeignKeys,
                            (2, false) | (3, true) => DesignerSubTab::Options,
                            (3, false) | (4, true) => DesignerSubTab::SqlPreview,
                            _ => DesignerSubTab::Fields,
                        };
                        let _ = weak.update(cx, |this, cx| {
                            this.sub_tab = next;
                            cx.notify();
                        });
                    })
                    .child(UiTab::new().label(format!("{} ({})", tr("字段"), self.fields.len())))
                    .child(UiTab::new().label(format!("{} ({})", tr("索引"), self.indexes.len())))
                    .when(show_fk, |this| {
                        this.child(
                            UiTab::new().label(format!("{} ({})", tr("外键"), self.foreign_keys.len())),
                        )
                    })
                    .child(UiTab::new().label(tr("选项")))
                    .child(UiTab::new().label(sql_label)),
            )
    }

    fn render_fields_tab(&self, colors: ThemeColor, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let fonts = crate::fonts::active(cx);
        let mono = fonts.data_family.clone();
        let orig_ids: HashSet<u64> = self
            .original_snapshot
            .columns
            .iter()
            .map(|c| c.row_id)
            .collect();
        let is_edit = matches!(self.mode, DesignerMode::Edit { .. });
        let weak = cx.entity().downgrade();
        let common_types = self.dialect.common_types();

        let header = h_flex()
            .h_8()
            .flex_none()
            .w_full()
            .min_w(px(860.))
            .items_center()
            .px_2()
            .gap_2()
            .bg(crate::theme::raised())
            .border_b_1()
            .border_color(crate::theme::table_rule())
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.muted_foreground)
            .child(div().w(px(34.)).flex_none().text_center().child("#"))
            .child(div().w(px(176.)).flex_none().child(tr("名称")))
            .child(div().w(px(176.)).flex_none().child(tr("类型")))
            .child(div().w(px(74.)).flex_none().child(tr("长度")))
            .child(div().w(px(74.)).flex_none().child(tr("小数点")))
            .child(div().w(px(56.)).flex_none().text_center().child(tr("非空")))
            .child(div().w(px(56.)).flex_none().text_center().child(tr("主键")))
            .child(div().flex_1().min_w(px(160.)).child(tr("注释")));

        let mut rows_col = v_flex().w_full().min_w(px(860.));
        for (idx, row) in self.fields.iter().enumerate() {
            let row_id = row.row_id;
            let selected = self.selected_field_row == Some(row_id);
            let is_new_row = is_edit && !orig_ids.contains(&row_id);
            let row_bg = if selected {
                crate::theme::tree_selection()
            } else {
                gpui_kit::transparent_black()
            };
            let w_select = weak.clone();
            let w_type = weak.clone();
            let type_input = row.type_input.clone();
            let current_type = row.type_input.read(cx).value().to_string();
            let w_nn = weak.clone();
            let w_pk = weak.clone();

            let type_picker = Button::new(("td-type-pick", row_id))
                .ghost()
                .xsmall()
                .px_1()
                .icon(
                    Icon::new(AssetIcon::ChevronsUpDown)
                        .with_size(px(11.))
                        .text_color(colors.muted_foreground),
                )
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
                    let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                    for ty in common_types {
                        let w = w_type.clone();
                        let input = type_input.clone();
                        let checked = current_type.eq_ignore_ascii_case(ty);
                        menu = menu.item(
                            PopupMenuItem::new(*ty)
                                .checked(checked)
                                .on_click(move |_, window, cx| {
                                    input.update(cx, |s, cx| s.set_value(*ty, window, cx));
                                    let _ = w.update(cx, |_, cx| cx.notify());
                                }),
                        );
                    }
                    menu
                });

            let pk_color = if row.primary_key {
                crate::theme::key_ink()
            } else {
                colors.muted_foreground.opacity(0.45)
            };

            let row_el = h_flex()
                .id(("td-field-row", row_id))
                .h_9()
                .flex_none()
                .w_full()
                .items_center()
                .px_2()
                .gap_2()
                .bg(row_bg)
                .border_b_1()
                .border_color(colors.border.opacity(0.55))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let _ = w_select.update(cx, |this, cx| {
                        this.selected_field_row = Some(row_id);
                        cx.notify();
                    });
                })
                .child(
                    h_flex()
                        .w(px(34.))
                        .flex_none()
                        .justify_center()
                        .gap_1()
                        .font_family(mono.clone())
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .when(is_new_row, |this| {
                            this.child(div().text_color(colors.success).child("+"))
                        })
                        .child((idx + 1).to_string()),
                )
                .child(
                    div()
                        .w(px(176.))
                        .flex_none()
                        .font_family(mono.clone())
                        .child(Input::new(&row.name_input).small()),
                )
                .child(
                    h_flex()
                        .w(px(176.))
                        .flex_none()
                        .gap_1()
                        .items_center()
                        .font_family(mono.clone())
                        .child(div().flex_1().min_w_0().child(Input::new(&row.type_input).small()))
                        .child(type_picker),
                )
                .child(
                    div()
                        .w(px(74.))
                        .flex_none()
                        .font_family(mono.clone())
                        .child(Input::new(&row.length_input).small()),
                )
                .child(
                    div()
                        .w(px(74.))
                        .flex_none()
                        .font_family(mono.clone())
                        .child(Input::new(&row.decimals_input).small()),
                )
                .child(
                    div()
                        .w(px(56.))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .child(
                            Checkbox::new(("td-nn", row_id))
                                .with_size(gpui_kit::component::Size::Small)
                                .checked(row.not_null)
                                .on_click(move |checked, _, cx| {
                                    let checked = *checked;
                                    let _ = w_nn.update(cx, |this, cx| {
                                        if let Some(f) = this.fields.iter_mut().find(|r| r.row_id == row_id) {
                                            f.not_null = checked || f.primary_key;
                                            this.selected_field_row = Some(row_id);
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .child(
                    div()
                        .w(px(56.))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .child(
                            Button::new(("td-pk", row_id))
                                .ghost()
                                .xsmall()
                                .icon(crate::ui::icons::lucide(icondata_lu::LuKey, 14.).text_color(pk_color))
                                .on_click(move |_, _, cx| {
                                    let _ = w_pk.update(cx, |this, cx| {
                                        if let Some(f) = this.fields.iter_mut().find(|r| r.row_id == row_id) {
                                            f.primary_key = !f.primary_key;
                                            if f.primary_key {
                                                f.not_null = true;
                                            }
                                            this.selected_field_row = Some(row_id);
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(160.))
                        .child(Input::new(&row.comment_input).small()),
                );
            rows_col = rows_col.child(row_el);
        }

        let grid_body = div()
            .id(SharedString::from(format!("td-fields-xscroll-{}", self.tab_key)))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_x_scroll()
            .child(
                v_flex()
                    .w_full()
                    .h_full()
                    .min_h_0()
                    .child(header)
                    .child(
                        div()
                            .id(SharedString::from(format!("td-fields-yscroll-{}", self.tab_key)))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .pb_3()
                            .child(rows_col),
                    ),
            );

        let inspector = self.render_field_inspector(colors, cx);

        v_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(grid_body)
            .child(inspector)
            .into_any_element()
    }

    fn render_field_inspector(&self, colors: ThemeColor, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self
            .selected_field_row
            .and_then(|id| self.fields.iter().find(|r| r.row_id == id));

        let Some(row) = selected else {
            return h_flex()
                .h_12()
                .flex_none()
                .px_3()
                .items_center()
                .border_t_1()
                .border_color(colors.border)
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(tr("选择一行字段以编辑默认值与自增等属性"))
                .into_any_element();
        };

        let row_id = row.row_id;
        let weak = cx.entity().downgrade();
        let def_input = row.default_input.clone();
        let w_def = weak.clone();
        let w_ai = weak.clone();
        let w_unsign = weak.clone();
        let current_name = row.name_input.read(cx).value().to_string();

        let default_presets = Button::new(("td-def-preset", row_id))
            .outline()
            .small()
            .label(tr("预设"))
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for (label, val) in [
                    (tr("无默认值"), ""),
                    ("NULL", "NULL"),
                    (tr("空字符串"), "''"),
                    ("CURRENT_TIMESTAMP", "CURRENT_TIMESTAMP"),
                    ("0", "0"),
                ] {
                    let input = def_input.clone();
                    let w = w_def.clone();
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        input.update(cx, |s, cx| s.set_value(val, window, cx));
                        let _ = w.update(cx, |_, cx| cx.notify());
                    }));
                }
                menu
            });

        h_flex()
            .flex_none()
            .w_full()
            .px_3()
            .py_2()
            .gap_4()
            .flex_wrap()
            .items_center()
            .bg(crate::theme::raised())
            .border_t_1()
            .border_color(colors.border)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.foreground)
                    .child(if current_name.trim().is_empty() {
                        tr("字段属性").to_string()
                    } else {
                        current_name
                    }),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("默认值")),
                    )
                    .child(div().w(px(200.)).child(Input::new(&row.default_input).small()))
                    .child(default_presets),
            )
            .child(
                Checkbox::new(("td-ai", row_id))
                    .with_size(gpui_kit::component::Size::Small)
                    .checked(row.auto_increment)
                    .label(tr("自动递增"))
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        let _ = w_ai.update(cx, |this, cx| {
                            if let Some(f) = this.fields.iter_mut().find(|r| r.row_id == row_id) {
                                f.auto_increment = checked;
                            }
                            cx.notify();
                        });
                    }),
            )
            .when(self.dialect.supports_unsigned(), |this| {
                this.child(
                    Checkbox::new(("td-unsigned", row_id))
                        .with_size(gpui_kit::component::Size::Small)
                        .checked(row.unsigned)
                        .label(tr("无符号"))
                        .on_click(move |checked, _, cx| {
                            let checked = *checked;
                            let _ = w_unsign.update(cx, |this, cx| {
                                if let Some(f) =
                                    this.fields.iter_mut().find(|r| r.row_id == row_id)
                                {
                                    f.unsigned = checked;
                                }
                                cx.notify();
                            });
                        }),
                )
            })
            .when(!row.extra.trim().is_empty(), |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(row.extra.clone()),
                )
            })
            .into_any_element()
    }

    fn render_indexes_tab(&self, colors: ThemeColor, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let fonts = crate::fonts::active(cx);
        let mono = fonts.data_family.clone();
        let weak = cx.entity().downgrade();
        let all_columns = self.current_column_names(cx);
        let allowed_kinds = self.dialect.index_kinds();
        let allowed_methods = self.dialect.index_methods();

        let header = h_flex()
            .h_8()
            .flex_none()
            .w_full()
            .min_w(px(760.))
            .items_center()
            .px_2()
            .gap_2()
            .bg(crate::theme::raised())
            .border_b_1()
            .border_color(crate::theme::table_rule())
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.muted_foreground)
            .child(div().w(px(34.)).flex_none().text_center().child("#"))
            .child(div().w(px(180.)).flex_none().child(tr("名称")))
            .child(div().w(px(210.)).flex_none().child(tr("字段")))
            .child(div().w(px(116.)).flex_none().child(tr("索引类型")))
            .child(div().w(px(108.)).flex_none().child(tr("索引方法")))
            .child(div().flex_1().min_w(px(120.)).child(tr("注释")));

        let mut rows_col = v_flex().w_full().min_w(px(760.));
        if self.indexes.is_empty() {
            rows_col = rows_col.child(
                v_flex()
                    .py_8()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("暂无索引，点击上方「添加索引」创建")),
            );
        }

        for (idx, row) in self.indexes.iter().enumerate() {
            let row_id = row.row_id;
            let selected = self.selected_index_row == Some(row_id);
            let row_bg = if selected {
                crate::theme::tree_selection()
            } else {
                gpui_kit::transparent_black()
            };
            let w_sel = weak.clone();

            if row.is_primary {
                let row_el = h_flex()
                    .id(("td-idx-row", row_id))
                    .h_9()
                    .flex_none()
                    .w_full()
                    .items_center()
                    .px_2()
                    .gap_2()
                    .bg(row_bg)
                    .border_b_1()
                    .border_color(colors.border.opacity(0.55))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let _ = w_sel.update(cx, |this, cx| {
                            this.selected_index_row = Some(row_id);
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .w(px(34.))
                            .flex_none()
                            .text_center()
                            .font_family(mono.clone())
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child((idx + 1).to_string()),
                    )
                    .child(
                        div()
                            .w(px(180.))
                            .flex_none()
                            .font_family(mono.clone())
                            .text_xs()
                            .child(if row.name_input.read(cx).value().is_empty() {
                                "PRIMARY".to_string()
                            } else {
                                row.name_input.read(cx).value().to_string()
                            }),
                    )
                    .child(
                        div()
                            .w(px(210.))
                            .flex_none()
                            .font_family(mono.clone())
                            .text_xs()
                            .truncate()
                            .child(row.columns.join(", ")),
                    )
                    .child(
                        div()
                            .w(px(116.))
                            .flex_none()
                            .child(status_tag("PRIMARY", crate::theme::key_ink(), colors)),
                    )
                    .child(
                        div()
                            .w(px(108.))
                            .flex_none()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(if row.method.is_empty() {
                                "—".to_string()
                            } else {
                                row.method.clone()
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("主键请在「字段」页切换")),
                    );
                rows_col = rows_col.child(row_el);
                continue;
            }

            let cols_label = if row.columns.is_empty() {
                tr("选择字段").to_string()
            } else {
                row.columns.join(", ")
            };
            let current_cols = row.columns.clone();
            let avail_cols = all_columns.clone();
            let w_cols = weak.clone();
            let col_picker = compact_select(
                format!("td-idx-cols-{row_id}"),
                cols_label,
                false,
                None,
                cx,
            )
            .w_full()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                if avail_cols.is_empty() {
                    return menu.item(PopupMenuItem::new(tr("暂无可选字段")).disabled(true));
                }
                for col_name in &avail_cols {
                    let w = w_cols.clone();
                    let name = col_name.clone();
                    let checked = current_cols.iter().any(|c| c == col_name);
                    menu = menu.item(
                        PopupMenuItem::new(col_name.clone())
                            .checked(checked)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    if let Some(item) =
                                        this.indexes.iter_mut().find(|r| r.row_id == row_id)
                                    {
                                        if let Some(p) = item.columns.iter().position(|c| c == &name)
                                        {
                                            item.columns.remove(p);
                                        } else {
                                            item.columns.push(name.clone());
                                        }
                                        this.selected_index_row = Some(row_id);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let current_kind = row.index_kind;
            let w_kind = weak.clone();
            let kind_picker = compact_select(
                format!("td-idx-kind-{row_id}"),
                current_kind.label(),
                false,
                None,
                cx,
            )
            .w_full()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for kind in allowed_kinds {
                    let w = w_kind.clone();
                    let k = *kind;
                    menu = menu.item(
                        PopupMenuItem::new(k.label())
                            .checked(current_kind == k)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    if let Some(item) =
                                        this.indexes.iter_mut().find(|r| r.row_id == row_id)
                                    {
                                        item.index_kind = k;
                                        this.selected_index_row = Some(row_id);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let current_method = row.method.clone();
            let method_label = if current_method.is_empty() {
                tr("默认").to_string()
            } else {
                current_method.clone()
            };
            let w_method = weak.clone();
            let method_picker = compact_select(
                format!("td-idx-method-{row_id}"),
                method_label,
                false,
                None,
                cx,
            )
            .w_full()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for m in allowed_methods {
                    let w = w_method.clone();
                    let m_val = (*m).to_string();
                    let label = if m.is_empty() { tr("默认") } else { *m };
                    let checked = current_method == *m;
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(checked)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    if let Some(item) =
                                        this.indexes.iter_mut().find(|r| r.row_id == row_id)
                                    {
                                        item.method = m_val.clone();
                                        this.selected_index_row = Some(row_id);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let row_el = h_flex()
                .id(("td-idx-row", row_id))
                .h_9()
                .flex_none()
                .w_full()
                .items_center()
                .px_2()
                .gap_2()
                .bg(row_bg)
                .border_b_1()
                .border_color(colors.border.opacity(0.55))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let _ = w_sel.update(cx, |this, cx| {
                        this.selected_index_row = Some(row_id);
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .w(px(34.))
                        .flex_none()
                        .text_center()
                        .font_family(mono.clone())
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child((idx + 1).to_string()),
                )
                .child(
                    div()
                        .w(px(180.))
                        .flex_none()
                        .font_family(mono.clone())
                        .child(Input::new(&row.name_input).small()),
                )
                .child(div().w(px(210.)).flex_none().child(col_picker))
                .child(div().w(px(116.)).flex_none().child(kind_picker))
                .child(div().w(px(108.)).flex_none().child(method_picker))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(120.))
                        .child(Input::new(&row.comment_input).small()),
                );
            rows_col = rows_col.child(row_el);
        }

        div()
            .id(SharedString::from(format!("td-idx-scroll-{}", self.tab_key)))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_x_scroll()
            .child(
                v_flex()
                    .w_full()
                    .h_full()
                    .min_h_0()
                    .child(header)
                    .child(
                        div()
                            .id(SharedString::from(format!("td-idx-yscroll-{}", self.tab_key)))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .pb_3()
                            .child(rows_col),
                    ),
            )
            .into_any_element()
    }

    fn render_foreign_keys_tab(
        &self,
        colors: ThemeColor,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let fonts = crate::fonts::active(cx);
        let mono = fonts.data_family.clone();
        let weak = cx.entity().downgrade();
        let all_columns = self.current_column_names(cx);
        let all_tables = self.available_tables.clone();

        let header = h_flex()
            .h_8()
            .flex_none()
            .w_full()
            .min_w(px(820.))
            .items_center()
            .px_2()
            .gap_2()
            .bg(crate::theme::raised())
            .border_b_1()
            .border_color(crate::theme::table_rule())
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.muted_foreground)
            .child(div().w(px(34.)).flex_none().text_center().child("#"))
            .child(div().w(px(160.)).flex_none().child(tr("名称")))
            .child(div().w(px(130.)).flex_none().child(tr("字段")))
            .child(div().w(px(150.)).flex_none().child(tr("参考表")))
            .child(div().w(px(120.)).flex_none().child(tr("参考字段")))
            .child(div().w(px(110.)).flex_none().child(tr("删除时")))
            .child(div().w(px(110.)).flex_none().child(tr("更新时")));

        let mut rows_col = v_flex().w_full().min_w(px(820.));
        if self.foreign_keys.is_empty() {
            rows_col = rows_col.child(
                v_flex()
                    .py_8()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(tr("暂无外键，点击上方「添加外键」创建")),
            );
        }

        for (idx, row) in self.foreign_keys.iter().enumerate() {
            let row_id = row.row_id;
            let selected = self.selected_fk_row == Some(row_id);
            let row_bg = if selected {
                crate::theme::tree_selection()
            } else {
                gpui_kit::transparent_black()
            };
            let w_sel = weak.clone();

            let avail_cols = all_columns.clone();
            let cur_col = row.column.clone();
            let w_col = weak.clone();
            let col_picker = compact_select(
                format!("td-fk-col-{row_id}"),
                if cur_col.is_empty() {
                    tr("选择字段").to_string()
                } else {
                    cur_col.clone()
                },
                false,
                None,
                cx,
            )
            .w_full()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for c in &avail_cols {
                    let w = w_col.clone();
                    let name = c.clone();
                    menu = menu.item(
                        PopupMenuItem::new(c.clone())
                            .checked(cur_col == *c)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    if let Some(item) =
                                        this.foreign_keys.iter_mut().find(|r| r.row_id == row_id)
                                    {
                                        item.column = name.clone();
                                        this.selected_fk_row = Some(row_id);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let avail_tables = all_tables.clone();
            let cur_ref = row.ref_table.clone();
            let w_tbl = weak.clone();
            let ref_table_picker = compact_select(
                format!("td-fk-reftbl-{row_id}"),
                if cur_ref.is_empty() {
                    tr("选择表").to_string()
                } else {
                    cur_ref.clone()
                },
                false,
                None,
                cx,
            )
            .w_full()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                if avail_tables.is_empty() {
                    return menu.item(PopupMenuItem::new(tr("暂无可选表")).disabled(true));
                }
                for tbl in &avail_tables {
                    let w = w_tbl.clone();
                    let name = tbl.clone();
                    menu = menu.item(
                        PopupMenuItem::new(tbl.clone())
                            .checked(cur_ref == *tbl)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    if let Some(item) =
                                        this.foreign_keys.iter_mut().find(|r| r.row_id == row_id)
                                    {
                                        item.ref_table = name.clone();
                                        this.selected_fk_row = Some(row_id);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let cur_del = row.on_delete.clone();
            let w_del = weak.clone();
            let del_picker = compact_select(
                format!("td-fk-del-{row_id}"),
                if cur_del.is_empty() {
                    tr("默认").to_string()
                } else {
                    cur_del.clone()
                },
                false,
                None,
                cx,
            )
            .w_full()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for act in FK_ACTIONS {
                    let w = w_del.clone();
                    let val = (*act).to_string();
                    let label = if act.is_empty() { tr("默认") } else { *act };
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(cur_del == *act)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    if let Some(item) =
                                        this.foreign_keys.iter_mut().find(|r| r.row_id == row_id)
                                    {
                                        item.on_delete = val.clone();
                                        this.selected_fk_row = Some(row_id);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let cur_upd = row.on_update.clone();
            let w_upd = weak.clone();
            let upd_picker = compact_select(
                format!("td-fk-upd-{row_id}"),
                if cur_upd.is_empty() {
                    tr("默认").to_string()
                } else {
                    cur_upd.clone()
                },
                false,
                None,
                cx,
            )
            .w_full()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for act in FK_ACTIONS {
                    let w = w_upd.clone();
                    let val = (*act).to_string();
                    let label = if act.is_empty() { tr("默认") } else { *act };
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(cur_upd == *act)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    if let Some(item) =
                                        this.foreign_keys.iter_mut().find(|r| r.row_id == row_id)
                                    {
                                        item.on_update = val.clone();
                                        this.selected_fk_row = Some(row_id);
                                    }
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let row_el = h_flex()
                .id(("td-fk-row", row_id))
                .h_9()
                .flex_none()
                .w_full()
                .items_center()
                .px_2()
                .gap_2()
                .bg(row_bg)
                .border_b_1()
                .border_color(colors.border.opacity(0.55))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let _ = w_sel.update(cx, |this, cx| {
                        this.selected_fk_row = Some(row_id);
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .w(px(34.))
                        .flex_none()
                        .text_center()
                        .font_family(mono.clone())
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child((idx + 1).to_string()),
                )
                .child(
                    div()
                        .w(px(160.))
                        .flex_none()
                        .font_family(mono.clone())
                        .child(Input::new(&row.name_input).small()),
                )
                .child(div().w(px(130.)).flex_none().child(col_picker))
                .child(div().w(px(150.)).flex_none().child(ref_table_picker))
                .child(
                    div()
                        .w(px(120.))
                        .flex_none()
                        .font_family(mono.clone())
                        .child(Input::new(&row.ref_column_input).small()),
                )
                .child(div().w(px(110.)).flex_none().child(del_picker))
                .child(div().w(px(110.)).flex_none().child(upd_picker));
            rows_col = rows_col.child(row_el);
        }

        div()
            .id(SharedString::from(format!("td-fk-scroll-{}", self.tab_key)))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_x_scroll()
            .child(
                v_flex()
                    .w_full()
                    .h_full()
                    .min_h_0()
                    .child(header)
                    .child(
                        div()
                            .id(SharedString::from(format!("td-fk-yscroll-{}", self.tab_key)))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .pb_3()
                            .child(rows_col),
                    ),
            )
            .into_any_element()
    }

    fn render_options_tab(&self, colors: ThemeColor, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let weak = cx.entity().downgrade();
        let row = |label: &'static str, control: gpui_kit::AnyElement| {
            h_flex()
                .w_full()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .w(px(110.))
                        .flex_none()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(control))
        };

        let mut form = v_flex()
            .w_full()
            .max_w(px(520.))
            .gap_3()
            .child(row(
                tr("表注释"),
                Input::new(&self.options.comment_input)
                    .small()
                    .into_any_element(),
            ));

        if self.dialect.supports_mysql_options() {
            let cur_engine = self.options.engine.clone();
            let w_eng = weak.clone();
            let engine_picker = compact_select(
                format!("td-opt-engine-{}", self.tab_key),
                if cur_engine.is_empty() {
                    tr("默认").to_string()
                } else {
                    cur_engine.clone()
                },
                false,
                None,
                cx,
            )
            .w_full()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for eng in MYSQL_ENGINES {
                    let w = w_eng.clone();
                    let val = (*eng).to_string();
                    let label = if eng.is_empty() { tr("默认") } else { *eng };
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(cur_engine == *eng)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    this.options.engine = val.clone();
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            let cur_charset = self.options.charset.clone();
            let w_cs = weak.clone();
            let charset_picker = compact_select(
                format!("td-opt-charset-{}", self.tab_key),
                if cur_charset.is_empty() {
                    tr("默认").to_string()
                } else {
                    cur_charset.clone()
                },
                false,
                None,
                cx,
            )
            .w_full()
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for cs in MYSQL_CHARSETS {
                    let w = w_cs.clone();
                    let val = (*cs).to_string();
                    let label = if cs.is_empty() { tr("默认") } else { *cs };
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(cur_charset == *cs)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |this, cx| {
                                    this.options.charset = val.clone();
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });

            form = form
                .child(row(tr("存储引擎"), engine_picker.into_any_element()))
                .child(row(tr("字符集"), charset_picker.into_any_element()))
                .child(row(
                    tr("排序规则"),
                    Input::new(&self.options.collation_input)
                        .small()
                        .into_any_element(),
                ))
                .child(row(
                    tr("自增起始值"),
                    Input::new(&self.options.auto_increment_input)
                        .small()
                        .into_any_element(),
                ));
        }

        div()
            .id(SharedString::from(format!("td-options-scroll-{}", self.tab_key)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .child(form)
            .into_any_element()
    }

    fn render_sql_preview_tab(
        &self,
        plan: &DdlPlan,
        colors: ThemeColor,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let mono = crate::fonts::active(cx).query_family.clone();
        let sql_text = if plan.statements.is_empty() {
            String::new()
        } else {
            plan.statements
                .iter()
                .map(|s| format!("{s};"))
                .collect::<Vec<_>>()
                .join("\n\n")
        };
        let weak = cx.entity().downgrade();

        let mut container = v_flex().flex_1().min_h_0().w_full();
        if !plan.errors.is_empty() {
            container = container.child(
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(colors.danger.opacity(0.4))
                    .bg(colors.danger.opacity(0.08))
                    .text_xs()
                    .text_color(colors.danger)
                    .child(plan.errors.join("；")),
            );
        }
        if !plan.warnings.is_empty() {
            container = container.child(
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(colors.warning.opacity(0.4))
                    .bg(colors.warning.opacity(0.1))
                    .text_xs()
                    .text_color(colors.foreground)
                    .child(plan.warnings.join("；")),
            );
        }

        container
            .child(sql_preview_panel(
                "table-designer",
                &sql_text,
                plan.statements.len(),
                self.copied_sql,
                tr("当前没有待生成的 DDL SQL 语句"),
                move |sql, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.copy_sql(sql, cx));
                },
                &mono,
                colors,
            ))
            .into_any_element()
    }
}

impl Render for TableDesignerView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let plan = self.build_ddl_plan(cx);

        let body: gpui_kit::AnyElement = if self.loading {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(
                    Spinner::new()
                        .with_size(gpui_kit::component::Size::Small)
                        .color(colors.muted_foreground),
                )
                .child(tr("正在读取表结构…"))
                .into_any_element()
        } else {
            match self.sub_tab {
                DesignerSubTab::Fields => self.render_fields_tab(colors, cx),
                DesignerSubTab::Indexes => self.render_indexes_tab(colors, cx),
                DesignerSubTab::ForeignKeys => self.render_foreign_keys_tab(colors, cx),
                DesignerSubTab::Options => self.render_options_tab(colors, cx),
                DesignerSubTab::SqlPreview => self.render_sql_preview_tab(&plan, colors, cx),
            }
        };

        v_flex()
            .flex_1()
            .size_full()
            .min_h_0()
            .bg(crate::theme::grid_surface(cx))
            .child(self.render_toolbar(&plan, colors, cx))
            .when(self.connection.is_read_only(), |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_1p5()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(colors.warning.opacity(0.4))
                        .bg(colors.warning.opacity(0.1))
                        .child(
                            div()
                                .text_xs()
                                .text_color(colors.foreground)
                                .child(tr("只读连接：可以查看表结构，但无法保存更改。")),
                        ),
                )
            })
            .when_some(self.error.clone(), |this, err| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_1p5()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(colors.danger.opacity(0.4))
                        .bg(colors.danger.opacity(0.08))
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(colors.danger)
                                .child(err),
                        )
                        .child(
                            Button::new(SharedString::from(format!("td-err-close-{}", self.tab_key)))
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(AssetIcon::X).with_size(px(12.)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.error = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(self.render_sub_tabs(&plan, colors, cx))
            .child(body)
    }
}

impl Omdb {
    fn open_table_designer_tab_inner(
        &mut self,
        connection_id: &str,
        database: &str,
        key: String,
        title: String,
        table: String,
        mode: DesignerMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|c| c.id == connection_id)
            .cloned()
        else {
            return;
        };
        let schema = self.database_schema(&connection, database);

        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            index
        } else {
            let main_weak = cx.entity().downgrade();
            let view = cx.new(|cx| {
                TableDesignerView::new(
                    main_weak,
                    key.clone(),
                    connection,
                    database.to_string(),
                    schema.clone(),
                    mode,
                    window,
                    cx,
                )
            });
            self.table_designer_tabs.insert(key.clone(), view);
            self.tabs.push(Tab {
                kind: TabKind::TableDesigner,
                key,
                title,
                connection_id: connection_id.to_string(),
                database: database.to_string(),
                schema,
                table,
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

    pub(crate) fn open_new_table_tab(
        &mut self,
        connection_id: &str,
        database: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = format!("design-new:{connection_id}:{database}:{}", uuid::Uuid::new_v4());
        let title = trf("新建表 · {db}", &[("db", database.to_string())]);
        self.open_table_designer_tab_inner(
            connection_id,
            database,
            key,
            title,
            String::new(),
            DesignerMode::Create,
            window,
            cx,
        );
    }

    pub(crate) fn open_design_table_tab(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = format!("design:{connection_id}:{database}:{table}");
        let title = trf("设计 · {table}", &[("table", table.to_string())]);
        self.open_table_designer_tab_inner(
            connection_id,
            database,
            key,
            title,
            table.to_string(),
            DesignerMode::Edit {
                original_table: table.to_string(),
            },
            window,
            cx,
        );
    }

    pub(crate) fn table_designer_pane(
        &self,
        tab: &Tab,
        _cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match self.table_designer_tabs.get(&tab.key) {
            Some(view) => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(view.clone())
                .into_any_element(),
            None => div().into_any_element(),
        }
    }

    pub(crate) fn on_table_designer_saved(
        &mut self,
        tab_key: &str,
        connection_id: &str,
        database: &str,
        saved_table: &str,
        was_create: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.key == tab_key) {
            tab.table = saved_table.to_string();
            tab.title = trf("设计 · {table}", &[("table", saved_table.to_string())]);
        }
        self.open_connections.insert(connection_id.to_string());
        self.open_databases
            .insert(format!("{connection_id}|{database}"));
        self.props_target = None;
        self.refresh_database(connection_id, database, cx);

        let notice = if was_create {
            trf("已创建表「{table}」", &[("table", saved_table.to_string())])
        } else {
            trf("已保存表结构「{table}」", &[("table", saved_table.to_string())])
        };
        self.show_notice(&notice, cx);
        cx.notify();
    }
}
