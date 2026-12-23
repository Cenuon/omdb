use super::*;
use chrono::{Datelike as _, Timelike as _};
use gpui_kit::component::WindowExt as _;
use jiff::civil;

#[derive(Clone, Copy)]
enum PageLoadMode {
    Current { preserve_total: bool },
    LastPage,
}

/// How pending inline edits are submitted to the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BatchSaveRoute {
    Empty,
    Single,
    Transaction,
}

/// One statement keeps the historical single-statement path so saves still
/// work on engines that cannot open a transaction. Two or more statements must
/// go through the atomic transaction endpoint.
pub(crate) fn batch_save_route(statement_count: usize) -> BatchSaveRoute {
    match statement_count {
        0 => BatchSaveRoute::Empty,
        1 => BatchSaveRoute::Single,
        _ => BatchSaveRoute::Transaction,
    }
}

/// The core rejects transaction batches on backends that cannot roll back.
/// We fail closed instead of silently falling back to sequential execution.
pub(crate) fn is_unsupported_transaction_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("cannot provide a rollbackable transaction")
        || lower.contains("run without use_transaction")
}

fn batch_save_error_message(error: &str) -> String {
    if is_unsupported_transaction_error(error) {
        tr("此数据库不支持可回滚的批量事务，批量修改未执行。请一次保存一处修改。").to_string()
    } else {
        trf("保存失败: {error}", &[("error", error.to_string())])
    }
}

impl Omdb {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial_settings = crate::load_settings();
        let language_choice = initial_settings.language.clone();
        let language = crate::resolved_language(&language_choice);
        gpui_kit::component::set_locale(&language);
        cx.observe_window_appearance(window, |this, window, cx| {
            if this.theme == crate::theme::ThemeChoice::System && this.theme_name.is_none() {
                let system_is_light = matches!(
                    window.appearance(),
                    gpui_kit::WindowAppearance::Light | gpui_kit::WindowAppearance::VibrantLight
                );
                crate::theme::apply(crate::theme::ThemeChoice::System, system_is_light, cx);
                crate::theme::apply_to_window(
                    crate::theme::ThemeChoice::System,
                    system_is_light,
                    window,
                );
                let applied = crate::theme::ThemeChoice::System.theme(system_is_light);
                cx.defer(move |cx| crate::theme::apply_background_to_all(&applied, cx));
                window.refresh();
                cx.refresh_windows();
            }
        })
        .detach();
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("筛选查询和对象...")));
        let theme_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("选择主题…")));
        cx.subscribe(&theme_search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let table_where = cx.new(|cx| InputState::new(window, cx));
        let table_order = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(
            &table_where,
            |this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.where_value = state.read(cx).value().to_string();
                    this.where_selected = 0;
                    if !this.where_suppress_open {
                        this.where_open = true;
                    }
                    cx.notify();
                }
                InputEvent::Focus => {
                    this.where_open = true;
                    this.where_selected = 0;
                    cx.notify();
                }
                InputEvent::Blur => {
                    this.where_open = false;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        cx.subscribe(
            &table_order,
            |this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.order_value = state.read(cx).value().to_string();
                    this.order_selected = 0;
                    if !this.order_suppress_open {
                        this.order_open = true;
                    }
                    cx.notify();
                }
                InputEvent::Focus => {
                    this.order_open = true;
                    this.order_selected = 0;
                    cx.notify();
                }
                InputEvent::Blur => {
                    this.order_open = false;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        cx.subscribe(&search, |this, state, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                this.filter = state.read(cx).value().to_string();
                cx.notify();
            }
            InputEvent::Blur => {
                if this.search_open {
                    this.search_open = false;
                    this.filter.clear();
                    cx.notify();
                }
            }
            _ => {}
        })
        .detach();
        // The layout lives in omdb-core storage. Load it with the connection list
        // below rather than holding the first frame up on another request.
        let sidebar_layout_root = serde_json::json!({});
        let sidebar = OmdbSidebarSettings::default();
        let mut this = Self {
            connections: Vec::new(),
            open_folders: sidebar
                .folders
                .iter()
                .map(|folder| folder.id.clone())
                .collect(),
            folders: sidebar.folders,
            connection_order: sidebar.connection_order,
            stars: sidebar.stars,
            connection_profiles: sidebar.profiles,
            active_profiles: sidebar.active_profiles,
            sidebar_layout_root,
            show_empty_databases: initial_settings.show_empty_databases_default,
            database_has_tables: HashMap::new(),
            table_sizes: HashMap::new(),
            error: None,
            quick_palette: None,
            open_connections: HashSet::new(),
            databases: HashMap::new(),
            open_databases: HashSet::new(),
            tables: HashMap::new(),
            database_objects: HashMap::new(),
            selected: None,
            tabs: Vec::new(),
            active: None,
            columns: Vec::new(),
            rows: Vec::new(),
            loading: false,
            load_epoch: 0,
            running_query: None,
            cancel_requested: None,
            grid: None,
            table_results: HashMap::new(),
            queries: Vec::new(),
            active_query: None,
            next_query: 0,
            show_query: false,
            import_wizard: None,
            import_window: None,
            pending_initial: None,
            detached: false,
            last_window_size: crate::window_persist_size(window).unwrap_or((0., 0.)),
            window_save_task: None,
            schemas: HashMap::new(),
            result_tab: ResultTab::Results,
            query_info: None,
            query_edit: None,
            query_split: 0.52,
            query_bounds: Rc::new(Cell::new(Default::default())),
            query_connection_open: false,
            query_database_open: false,
            query_table_open: false,
            search,
            theme_search,
            theme_picker_open: false,
            pending_approvals: Vec::new(),
            filter: String::new(),
            sidebar_open: true,
            sidebar_mounted: true,
            sidebar_anim_epoch: 0,
            sidebar_width: ui::tokens::SIDEBAR_DEFAULT_WIDTH,
            sidebar_focus_handle: cx.focus_handle(),
            shell_bounds: Rc::new(Cell::new(Default::default())),
            notice: None,
            notice_id: 0,
            tools_open: false,
            query_ms: None,
            query_affected_rows: None,
            query_truncated: false,
            query_messages: Vec::new(),
            query_results: Vec::new(),
            query_selected_result: 0,
            column_meta: Vec::new(),
            show_comments: initial_settings.show_comments,
            grid_show_types: initial_settings.grid_show_types,
            grid_zoom: initial_settings.grid_zoom.clamp(0.25, 4.0),
            grid_stripe: initial_settings.grid_stripe,
            grid_row_density: initial_settings.grid_row_density.clone(),
            null_display_text: initial_settings.null_display_text.clone(),
            confirm_close_dirty_tab: initial_settings.confirm_close_dirty_tab,
            confirm_dangerous_sql: initial_settings.confirm_dangerous_sql,
            preview_sql_before_save: initial_settings.preview_sql_before_save,
            query_run_mode: initial_settings.query_run_mode.clone(),
            grid_row_height: crate::fonts::active(cx).data_row_height(),
            grid_header_height: crate::fonts::active(cx).data_row_height(),
            grid_viewport: Rc::new(Cell::new(0.)),
            sql_suggestions: Default::default(),
            table_columns: HashMap::new(),
            table_columns_loading: HashSet::new(),
            sql_suggestions_signature: std::cell::Cell::new((usize::MAX, usize::MAX, usize::MAX, 0)),
            query_limit: ROW_LIMIT,
            table_page_size: initial_settings.table_page_size.clamp(10, 10_000),
            main_window: Some(window.window_handle()),
            settings_window: None,
            connection_window: None,
            width_dialog: None,
            connection_color_dialog: None,
            connection_dialog: None,
            production_database_picker: None,
            user_admin_tabs: HashMap::new(),
            keymap_tabs: HashMap::new(),
            mcp_history_tabs: HashMap::new(),
            query_history_tabs: HashMap::new(),
            schema_sync_tabs: HashMap::new(),
            data_sync_tabs: HashMap::new(),
            er_diagram_tabs: HashMap::new(),
            redis_tabs: HashMap::new(),
            table_designer_tabs: HashMap::new(),
            redis_db_key_counts: HashMap::new(),
            new_connection_folder: None,
            text_prompt: None,
            confirm_dialog: None,
            pending_edits: HashMap::new(),
            new_rows: HashSet::new(),
            new_row_staged: HashSet::new(),
            pending_deletes: HashMap::new(),
            saving: false,
            update: None,
            latest_update: None,
            search_open: false,
            filters_visible: true,
            filter_split: 2.0 / 3.0,
            filter_bounds: Rc::new(Cell::new(Default::default())),
            props_open: false,
            props_instant_epoch: 0,
            props_split: 0.20,
            props_split_custom: false,
            content_bounds: Rc::new(Cell::new(Default::default())),
            props_tab: PropsTab::Ddl,
            props_loading: false,
            props_error: None,
            props: TableProps::default(),
            props_editor: None,
            props_target: None,
            language_choice,
            language,
            theme: initial_settings.theme,
            theme_name: initial_settings.theme_name,
            pending_theme: None,
            focus_handle: cx.focus_handle(),
            tree_scroll: ScrollHandle::new(),
            tab_scroll: ScrollHandle::new(),
            tree_row_count: std::cell::Cell::new(0),
            table_where,
            table_order,
            table_page: 1,
            table_has_more: false,
            table_total_rows: None,
            selected_row: 0,
            selected_column: 0,
            where_value: String::new(),
            where_open: false,
            where_suppress_open: false,
            where_selected: 0,
            order_value: String::new(),
            order_open: false,
            order_suppress_open: false,
            order_selected: 0,
        };
        // Persist the shell size with a trailing debounce so rapid drag
        // frames coalesce and always flush the final dimensions. The close and
        // quit handlers also flush synchronously via persist_main_window_size.
        cx.observe_window_bounds(window, |this, window, cx| {
            if this.detached || window.is_fullscreen() || window.is_simple_fullscreen() {
                return;
            }
            let Some(size) = crate::window_persist_size(window) else {
                return;
            };
            if (size.0 - this.last_window_size.0).abs() < 0.5
                && (size.1 - this.last_window_size.1).abs() < 0.5
            {
                return;
            }
            this.last_window_size = size;
            crate::record_main_window_size(size, cx);
            let executor = cx.background_executor().clone();
            this.window_save_task = Some(cx.spawn(async move |_, _| {
                executor
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                crate::save_window_size(size.0, size.1);
            }));
        })
        .detach();
        this.startup(cx);
        if initial_settings.auto_check_updates {
            let channel = crate::configured_update_channel();
            let source = crate::configured_download_source();
            let locale = this.language.clone();
            let task = cx.background_executor().spawn(async move {
                crate::backend::check_for_updates(&locale, source, channel)
            });
            cx.spawn(async move |weak, cx| {
                if let Ok(info) = task.await {
                    let _ = weak.update(cx, |this, cx| {
                        let available = info.update_available;
                        let version = info.latest_version.clone();
                        this.apply_update_info(info, cx);
                        if available {
                            this.show_notice(
                                &trf("发现新版本 v{version}，可在“关于”或菜单中查看更新", &[("version", version)]),
                                cx,
                            );
                        }
                    });
                }
            })
            .detach();
        }
        cx.on_focus_lost(window, |this, window, cx| {
            let has_live_focus = window
                .focused(cx)
                .is_some_and(|handle| handle.is_rendered(window));
            if !has_live_focus
                && !window.has_active_dialog(cx)
                && !window.has_active_sheet(cx)
                && this.focus_handle.is_rendered(window)
            {
                this.focus_workspace(window, cx);
                window.defer(cx, |window, _| window.refresh());
            }
        })
        .detach();
        window.focus(&this.focus_handle, cx);
        this
    }

    pub(crate) fn focus_workspace(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    /// Load the connection list without holding up the first frame.
    fn startup(&mut self, cx: &mut Context<Self>) {
        let layout_task = crate::api::spawn(cx, crate::connections::load_sidebar_layout_root);
        crate::api::after(cx, layout_task, |this, cx, root| {
            this.sidebar_layout_root = root.clone();
            let sidebar: OmdbSidebarSettings = root
                .get("omdb")
                .cloned()
                .and_then(|value| serde_json::from_value(value).ok())
                .unwrap_or_default();
            this.folders = sidebar.folders;
            this.connection_order = sidebar.connection_order;
            this.open_folders = this
                .folders
                .iter()
                .map(|folder| folder.id.clone())
                .collect();
            this.stars = sidebar.stars;
            this.connection_profiles = sidebar.profiles;
            this.active_profiles = sidebar.active_profiles;
            if root
                .get("omdb")
                .and_then(|value| value.get("show_empty_databases"))
                .is_some()
            {
                this.show_empty_databases = sidebar.show_empty_databases;
            }
            if crate::connections::ensure_default_connection_profiles(
                &this.connections,
                &mut this.connection_profiles,
            ) {
                this.persist_sidebar_layout(cx);
            }
            cx.notify();
        });
        let task = crate::api::spawn(cx, fetch_connections);
        crate::api::after(cx, task, |this, cx, result| {
            let (connections, error) = match result {
                Ok(list) => (list, None),
                Err(message) => (Vec::new(), Some(message)),
            };
            this.connections = connections;
            this.error = error;
            if crate::connections::ensure_default_connection_profiles(
                &this.connections,
                &mut this.connection_profiles,
            ) {
                this.persist_sidebar_layout(cx);
            }
            // Open the first connection straight away, like the Electron build.
            let Some(first) = this.connections.first().cloned() else {
                if !this.show_empty_databases {
                    this.refresh_empty_database_status(cx);
                }
                cx.notify();
                return;
            };
            let id = first.id.clone();
            let fetch_id = id.clone();
            let task = crate::api::spawn(cx, move || fetch_databases(&fetch_id));
            crate::api::after(cx, task, move |this, cx, result| {
                if let Ok(list) = result {
                    this.databases.insert(id.clone(), list);
                    // Left collapsed: a connection that opens itself spends the
                    // first frame of the session listing every database on the
                    // server, which is not what was asked for by connecting.
                }
                if !this.show_empty_databases {
                    this.refresh_empty_database_status(cx);
                }
                cx.notify();
            });
            cx.notify();
        });
    }

    pub(crate) fn set_language(
        &mut self,
        language: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.language_choice == language {
            return;
        }
        // The generic tab titles were written in the old locale when the tab
        // was opened. Keep their two known spellings so switching languages
        // updates open query tabs too; file-backed titles are left alone.
        let old_query_title = tr("查询").to_string();
        let old_command_title = tr("命令行").to_string();
        self.language_choice = language.to_string();
        self.language = crate::resolved_language(language);
        gpui_kit::component::set_locale(&self.language);
        for query in &mut self.queries {
            if query.title == old_query_title {
                query.title = tr("查询").to_string();
            } else if query.title == old_command_title {
                query.title = tr("命令行").to_string();
            }
        }
        crate::save_settings(
            &self.language_choice,
            self.theme,
            self.theme_name.as_deref(),
            &crate::fonts::active(cx),
            self.grid_show_types,
            self.show_comments,
            self.grid_zoom,
        );
        // Placeholders are stored in the input, not looked up at render time.
        // Rebuild the ones a language switch can reach so the sidebar and an
        // open connection dialog change with the rest of the window.
        self.search.update(cx, |state, cx| {
            state.set_placeholder(tr("筛选查询和对象..."), window, cx)
        });
        for query in &self.queries {
            query
                .editor
                .update(cx, |state, cx| state.set_placeholder(tr("写 SQL…"), window, cx));
        }
        if let Some(dialog) = &self.connection_dialog {
            let edit = dialog.editing_config.is_some();
            let local = dialog.selected.local_file;
            let placeholders = [
                (&dialog.search, tr("搜索数据库类型")),
                (&dialog.name, if edit { tr("连接名称") } else { tr("连接名称，留空则自动生成") }),
                (&dialog.host, if local { tr("数据库文件路径") } else { tr("主机地址") }),
                (&dialog.port, tr("端口")),
                (&dialog.username, tr("用户名")),
                (&dialog.database, tr("可选")),
                (&dialog.password, if edit { tr("留空则保留原密码") } else { tr("连接密码") }),
            ];
            for (input, text) in placeholders {
                input.update(cx, |state, cx| state.set_placeholder(tr(text), window, cx));
            }
        }
        crate::menu::install(
            cx,
            crate::menu::MenuState {
                grid_show_types: self.grid_show_types,
                show_comments: self.show_comments,
                show_empty_databases: self.show_empty_databases,
            },
        );
        cx.refresh_windows();
        cx.notify();
    }

    pub(crate) fn refresh_app_menus(&self, cx: &mut App) {
        crate::menu::install(
            cx,
            crate::menu::MenuState {
                grid_show_types: self.grid_show_types,
                show_comments: self.show_comments,
                show_empty_databases: self.show_empty_databases,
            },
        );
    }

    pub(crate) fn apply_preferences(&mut self, settings: &AppSettings, cx: &mut Context<Self>) {
        self.grid_stripe = settings.grid_stripe;
        self.grid_row_density = settings.grid_row_density.clone();
        self.null_display_text = settings.null_display_text.clone();
        self.grid_show_types = settings.grid_show_types;
        self.show_comments = settings.show_comments;
        self.table_page_size = settings.table_page_size.clamp(10, 10_000);
        self.confirm_close_dirty_tab = settings.confirm_close_dirty_tab;
        self.confirm_dangerous_sql = settings.confirm_dangerous_sql;
        self.preview_sql_before_save = settings.preview_sql_before_save;
        self.query_run_mode = settings.query_run_mode.clone();
        let mut grids = Vec::new();
        if let Some(grid) = self.grid.clone() {
            grids.push(grid);
        }
        for state in self.table_results.values() {
            if let Some(grid) = state.grid.clone() {
                grids.push(grid);
            }
        }
        for statement in &self.query_results {
            if let Some(grid) = statement.grid.clone() {
                grids.push(grid);
            }
        }
        for tab in &self.queries {
            if let Some(result) = &tab.result {
                if let Some(grid) = result.grid.clone() {
                    grids.push(grid);
                }
                for statement in &result.results {
                    if let Some(grid) = statement.grid.clone() {
                        grids.push(grid);
                    }
                }
            }
        }
        let show_types = self.grid_show_types;
        let show_comments = self.show_comments;
        let stripe = self.grid_stripe;
        let null_display_text = self.null_display_text.clone();
        let mut seen = HashSet::new();
        for grid in grids {
            if !seen.insert(grid.entity_id()) {
                continue;
            }
            let null_display_text = null_display_text.clone();
            grid.update(cx, |state, cx| {
                let delegate = state.delegate_mut();
                delegate.show_types = show_types;
                delegate.show_comments = show_comments;
                delegate.stripe = stripe;
                delegate.null_display_text = null_display_text;
                state.refresh(cx);
            });
        }
        self.refresh_app_menus(cx);
        cx.notify();
    }

    pub(crate) fn open_settings_page(
        &mut self,
        page_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = cx.entity().downgrade();
        crate::views::settings::open_settings(
            cx,
            app,
            window.window_handle().window_id(),
            self.settings_window,
            page_ix,
        );
    }

    pub(crate) fn toggle_grid_types(&mut self, cx: &mut Context<Self>) {
        self.grid_show_types = !self.grid_show_types;
        if let Some(grid) = self.grid.clone() {
            let next = self.grid_show_types;
            grid.update(cx, |state, cx| {
                state.delegate_mut().show_types = next;
                state.refresh(cx);
            });
        }
        self.persist_grid_settings(cx);
        cx.notify();
    }

    pub(crate) fn toggle_grid_comments(&mut self, cx: &mut Context<Self>) {
        self.show_comments = !self.show_comments;
        if let Some(grid) = self.grid.clone() {
            let next = self.show_comments;
            grid.update(cx, |state, cx| {
                state.delegate_mut().show_comments = next;
                state.refresh(cx);
            });
        }
        self.persist_grid_settings(cx);
        cx.notify();
    }

    pub(crate) fn toggle_empty_databases(&mut self, cx: &mut Context<Self>) {
        self.show_empty_databases = !self.show_empty_databases;
        let show = self.show_empty_databases;
        crate::update_settings(|settings| {
            settings.show_empty_databases_default = show;
        });
        self.persist_sidebar_layout(cx);
        if !show {
            self.refresh_empty_database_status(cx);
        }
        self.refresh_app_menus(cx);
        cx.notify();
    }

    pub(crate) fn step_ui_zoom(&mut self, delta: i32, cx: &mut Context<Self>) {
        const LEVELS: &[i32] = &[75, 90, 95, 100, 105, 110, 115, 120, 125, 150, 175];
        let current = (crate::fonts::active(cx).ui_zoom * 100.0).round() as i32;
        let current_idx = LEVELS
            .iter()
            .enumerate()
            .min_by_key(|(_, level)| (*level - current).abs())
            .map(|(index, _)| index)
            .unwrap_or(3);
        let next_idx = if delta > 0 {
            (current_idx + 1).min(LEVELS.len() - 1)
        } else {
            current_idx.saturating_sub(1)
        };
        self.set_ui_zoom(LEVELS[next_idx] as f32 / 100.0, cx);
    }

    pub(crate) fn reset_ui_zoom(&mut self, cx: &mut Context<Self>) {
        self.set_ui_zoom(1.0, cx);
    }

    pub(crate) fn export_active(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        if self.show_query {
            self.export_query(format, cx);
        } else {
            self.export_table(format, false, cx);
        }
    }

    pub(crate) fn open_sql_file_from_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self
            .query_target()
            .map(|(conn, db, _)| (conn.id, db))
            .or_else(|| {
                self.active
                    .and_then(|index| self.tabs.get(index))
                    .map(|tab| (tab.connection_id.clone(), tab.database.clone()))
            })
            .or_else(|| {
                self.connections.first().map(|conn| {
                    let db = self
                        .databases
                        .get(&conn.id)
                        .and_then(|dbs| dbs.first())
                        .cloned()
                        .unwrap_or_default();
                    (conn.id.clone(), db)
                })
            });
        let Some((connection_id, database)) = target else {
            self.show_notice(tr("请先新建或选择一个连接"), cx);
            return;
        };
        self.run_sql_file_dialog(&connection_id, &database, window, cx);
    }

    /// Context-aware Save (Cmd+S): file/scratch query tabs save SQL, table
    /// tabs commit pending grid edits, and table designer tabs save DDL.
    pub(crate) fn save_active_context(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query_file_backed = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .is_some_and(|query| query.file_path.is_some());
        let active_tab_kind = self
            .active
            .and_then(|index| self.tabs.get(index))
            .map(|tab| tab.kind);
        match save_dispatch_plan(
            self.show_query,
            query_file_backed,
            active_tab_kind,
            self.has_pending_changes(),
        ) {
            SaveDispatch::SaveQueryFile => self.save_active_query_file(cx),
            SaveDispatch::SaveQueryFileAs => self.save_sql_file_as(cx),
            SaveDispatch::SaveTableEdits => self.save_pending_edits(window, cx),
            SaveDispatch::NoticeNoPendingEdits => {
                self.show_notice(tr("当前没有待保存的修改"), cx)
            }
            SaveDispatch::SaveTableDesigner => {
                let Some(tab) = self.active.and_then(|index| self.tabs.get(index)).cloned()
                else {
                    self.show_notice(tr("当前标签页没有可保存的内容"), cx);
                    return;
                };
                if let Some(view) = self.table_designer_tabs.get(&tab.key).cloned() {
                    view.update(cx, |view, cx| view.save(window, cx));
                } else {
                    self.show_notice(tr("当前标签页没有可保存的内容"), cx);
                }
            }
            SaveDispatch::NoticeNothingToSave => {
                self.show_notice(tr("当前标签页没有可保存的内容"), cx)
            }
        }
    }

    /// Save As for the active query tab (`Shift+Cmd+S`).
    pub(crate) fn save_sql_file_as(&mut self, cx: &mut Context<Self>) {
        if !self.show_query {
            self.show_notice(tr("当前标签页没有可保存的内容"), cx);
            return;
        }
        let Some(query) = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .cloned()
        else {
            self.show_notice(tr("当前标签页没有可保存的内容"), cx);
            return;
        };
        self.prompt_save_query_file_as(&query.key, &query.title, query.file_path.clone(), cx);
    }

    fn save_active_query_file(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .cloned()
        else {
            self.show_notice(tr("当前标签页没有可保存的内容"), cx);
            return;
        };
        if let Some(path) = query.file_path.clone() {
            self.persist_query_file(&query.key, path, false, cx);
        } else {
            self.prompt_save_query_file_as(&query.key, &query.title, None, cx);
        }
    }

    fn prompt_save_query_file_as(
        &mut self,
        query_key: &str,
        title: &str,
        existing_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let default_name = existing_path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{}.sql", safe_export_stem(title)));
        let directory = existing_path
            .as_ref()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .unwrap_or_else(export_directory);
        let receiver = cx.prompt_for_new_path(&directory, Some(&default_name));
        let query_key = query_key.to_string();
        cx.spawn(async move |weak, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                Ok(Err(error)) => {
                    let _ = weak.update(cx, |this, cx| {
                        this.show_notice(
                            &trf("保存失败: {error}", &[("error", error.to_string())]),
                            cx,
                        );
                    });
                    return;
                }
                Err(_) => return,
            };
            let _ = weak.update(cx, |this, cx| {
                this.persist_query_file(&query_key, path, true, cx);
            });
        })
        .detach();
    }

    /// Write the query editor's current SQL to `path`. `file_path`, `title`
    /// (when saving as) and `saved_sql` are only updated after the write
    /// succeeds.
    fn persist_query_file(
        &mut self,
        query_key: &str,
        path: PathBuf,
        update_title: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(sql) = self
            .queries
            .iter()
            .find(|query| query.key == query_key)
            .map(|query| query.editor.read(cx).value().to_string())
        else {
            return;
        };
        match std::fs::write(&path, sql.as_bytes()) {
            Ok(()) => {
                if let Some(query) = self.queries.iter_mut().find(|query| query.key == query_key) {
                    query.file_path = Some(path.clone());
                    query.saved_sql = sql;
                    if update_title {
                        if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                            query.title = stem.to_string();
                        }
                    }
                }
                self.show_notice(
                    &trf("已保存到 {path}", &[("path", path.display().to_string())]),
                    cx,
                );
            }
            Err(error) => {
                self.show_notice(
                    &trf("保存失败: {error}", &[("error", error.to_string())]),
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub(crate) fn apply_update_info(
        &mut self,
        info: omdb_core::update::UpdateInfo,
        cx: &mut Context<Self>,
    ) {
        if info.update_available {
            let level = compare_versions(&info.current_version, &info.latest_version)
                .unwrap_or(UpdateLevel::Patch);
            self.update = Some(UpdateInfo {
                version: info.latest_version.clone(),
                level,
            });
        } else {
            self.update = None;
        }
        self.latest_update = Some(info);
        cx.notify();
    }

    pub(crate) fn open_update_dialog(
        &self,
        info: omdb_core::update::UpdateInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = if info.update_available {
            tr("发现新版本")
        } else {
            tr("检查更新")
        };
        let current = info.current_version;
        let latest = info.latest_version;
        let notes = info.release_notes;
        let url = info.release_url;
        let available = info.update_available;
        window.open_dialog(cx, move |dialog, _window, cx| {
            let colors = cx.theme().colors;
            let body = v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .child(if available {
                            trf(
                                "当前版本 v{current}，最新版本 v{latest}。",
                                &[("current", current.clone()), ("latest", latest.clone())],
                            )
                        } else {
                            trf(
                                "当前已是最新版本 v{current}。",
                                &[("current", current.clone())],
                            )
                        }),
                )
                .when(!notes.trim().is_empty(), |this| {
                    this.child(
                        div()
                            .id("update-notes-body")
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .p_2()
                            .rounded(px(ui::tokens::CONTROL_RADIUS))
                            .border_1()
                            .border_color(colors.border)
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(notes.clone()),
                    )
                });
            let download_url = url.clone();
            let mut footer = gpui_kit::component::dialog::DialogFooter::new();
            if available && !download_url.is_empty() {
                footer = footer.child(
                    Button::new("update-open-url")
                        .primary()
                        .small()
                        .label(tr("前往下载"))
                        .on_click(move |_, window, cx| {
                            let _ = ui::platform::open_external(&download_url);
                            window.close_dialog(cx);
                        }),
                );
            }
            footer = footer.child(
                Button::new("update-close")
                    .outline()
                    .small()
                    .label(tr("关闭"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );
            dialog
                .title(title)
                .w(px(460.))
                .child(body)
                .footer(footer)
        });
    }

    pub(crate) fn open_available_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(info) = self
            .latest_update
            .clone()
            .filter(|info| info.update_available)
        {
            self.open_update_dialog(info, window, cx);
        } else {
            self.check_for_updates_interactive(window, cx);
        }
    }

    pub(crate) fn check_for_updates_interactive(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.language.clone();
        let source = crate::configured_download_source();
        let channel = crate::configured_update_channel();
        self.show_notice(tr("正在检查更新…"), cx);
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::check_for_updates(&locale, source, channel) });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| match result {
                Ok(info) => {
                    this.apply_update_info(info.clone(), cx);
                    this.open_update_dialog(info, window, cx);
                }
                Err(error) => {
                    this.show_notice(
                        &trf("检查更新失败: {error}", &[("error", error)]),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_changelog_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.language.clone();
        self.show_notice(tr("正在获取更新日志…"), cx);
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::fetch_changelog_summary(&locale) });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| match result {
                Ok(data) => {
                    let releases = data.releases.into_iter().take(6).collect::<Vec<_>>();
                    window.open_dialog(cx, move |dialog, _window, cx| {
                        let colors = cx.theme().colors;
                        let mut list = v_flex()
                            .id("changelog-dialog-list")
                            .gap_3()
                            .max_h(px(360.))
                            .overflow_y_scroll();
                        for release in &releases {
                            let mut card = v_flex()
                                .gap_1()
                                .p_2p5()
                                .rounded(px(ui::tokens::CONTROL_RADIUS))
                                .border_1()
                                .border_color(colors.border)
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(if release.name.is_empty() {
                                                    release.tag.clone()
                                                } else {
                                                    release.name.clone()
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(colors.muted_foreground)
                                                .child(release.date.clone()),
                                        ),
                                );
                            for section in &release.sections {
                                if !section.title.is_empty() {
                                    card = card.child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(colors.foreground)
                                            .child(section.title.clone()),
                                    );
                                }
                                for item in &section.items {
                                    let line = if item.desc.is_empty() {
                                        format!("• {}", item.title)
                                    } else {
                                        format!("• {} — {}", item.title, item.desc)
                                    };
                                    card = card.child(
                                        div()
                                            .text_xs()
                                            .text_color(colors.muted_foreground)
                                            .child(line),
                                    );
                                }
                            }
                            list = list.child(card);
                        }
                        if releases.is_empty() {
                            list = list.child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(tr("暂无内容")),
                            );
                        }
                        let footer = gpui_kit::component::dialog::DialogFooter::new()
                            .child(
                                Button::new("changelog-releases-link")
                                    .ghost()
                                    .small()
                                    .label("GitHub Releases")
                                    .on_click(|_, _, _| {
                                        let _ = ui::platform::open_external(
                                            "https://github.com/Cenuon/omdb/releases",
                                        );
                                    }),
                            )
                            .child(
                                Button::new("changelog-close")
                                    .primary()
                                    .small()
                                    .label(tr("关闭"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            );
                        dialog
                            .title(tr("更新日志"))
                            .w(px(540.))
                            .child(list)
                            .footer(footer)
                    });
                }
                Err(error) => {
                    this.show_notice(
                        &trf("获取更新日志失败: {error}", &[("error", error)]),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(crate) fn export_connections_backup(&mut self, cx: &mut Context<Self>) {
        let directory = export_directory();
        let receiver = cx.prompt_for_new_path(&directory, Some("omdb-connections-backup.json"));
        cx.spawn(async move |weak, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    let _ = weak.update(cx, |this, cx| {
                        this.show_notice(&trf("导出失败: {error}", &[("error", error.to_string())]), cx);
                    });
                    return;
                }
            };
            let task = cx.background_executor().spawn(async move {
                let json = crate::backend::export_connections_backup_json()?;
                std::fs::write(&path, json).map_err(|error| error.to_string())
            });
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(()) => this.show_notice(tr("已导出脱敏连接配置"), cx),
                Err(error) => this.show_notice(&trf("导出失败: {error}", &[("error", error)]), cx),
            });
        })
        .detach();
    }

    pub(crate) fn import_connections_backup(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("导入连接配置").into()),
        });
        cx.spawn(async move |weak, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(_) | Err(_) => return,
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            let task = cx.background_executor().spawn(async move {
                let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
                crate::backend::import_connections_backup_json(&text)
            });
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(count) => {
                    this.reload(cx);
                    this.show_notice(
                        &trf("已导入 {count} 个连接配置", &[("count", count.to_string())]),
                        cx,
                    );
                }
                Err(error) => this.show_notice(&trf("导入失败: {error}", &[("error", error)]), cx),
            });
        })
        .detach();
    }

    /// Change only the interface zoom, keeping the typed font sizes and the
    /// rest of the font settings untouched.
    pub(crate) fn set_ui_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let mut fonts = crate::fonts::active(cx);
        fonts.ui_zoom = zoom;
        self.set_fonts(fonts, cx);
    }

    pub(crate) fn set_fonts(&mut self, fonts: crate::fonts::Fonts, cx: &mut Context<Self>) {
        let fonts = fonts.sanitized();
        crate::fonts::set(cx, fonts.clone());
        crate::theme::apply_fonts(&fonts, cx);
        self.grid_row_height = fonts.data_row_height();
        self.grid_header_height = fonts.data_row_height();
        if let Some(grid) = self.grid.clone() {
            grid.update(cx, |state, cx| state.refresh(cx));
        }
        crate::save_settings(
            &self.language_choice,
            self.theme,
            self.theme_name.as_deref(),
            &fonts,
            self.grid_show_types,
            self.show_comments,
            self.grid_zoom,
        );
        cx.refresh_windows();
        cx.notify();
    }

    /// Persist the grid's display settings. The header menu toggles them on
    /// the live view first; this writes the whole settings document with the
    /// new values so the next launch starts with the same table look.
    pub(crate) fn persist_grid_settings(&self, cx: &mut Context<Self>) {
        crate::save_settings(
            &self.language_choice,
            self.theme,
            self.theme_name.as_deref(),
            &crate::fonts::active(cx),
            self.grid_show_types,
            self.show_comments,
            self.grid_zoom,
        );
        self.refresh_app_menus(cx);
    }

    pub(crate) fn set_theme(
        &mut self,
        choice: crate::theme::ThemeChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.theme == choice && choice != crate::theme::ThemeChoice::System {
            return;
        }
        if std::env::var_os("OMDB_THEME_TRACE").is_some() {
            eprintln!("theme choice picked: {choice:?}");
        }
        self.theme = choice;
        self.theme_name = None;
        let system_is_light = matches!(
            window.appearance(),
            gpui_kit::WindowAppearance::Light | gpui_kit::WindowAppearance::VibrantLight
        );
        crate::theme::apply(choice, system_is_light, cx);
        crate::theme::apply_to_window(choice, system_is_light, window);
        let applied = choice.theme(system_is_light);
        cx.defer(move |cx| crate::theme::apply_background_to_all(&applied, cx));
        crate::save_settings(
            &self.language_choice,
            choice,
            None,
            &crate::fonts::active(cx),
            self.grid_show_types,
            self.show_comments,
            self.grid_zoom,
        );
        // `refresh_windows` marks every window dirty, but the mark lands on the
        // effect queue and is drained at the end of this update: the window the
        // menu belongs to is only scheduled, not repainted. Refreshing it here
        // is what makes the switch show up while the menu is still open.
        window.refresh();
        cx.refresh_windows();
        cx.notify();
    }

    /// Record a theme pick from the menu, for the window that owns this view to
    /// apply. See [`crate::PendingTheme`] for why it cannot be applied where it
    /// is made.
    pub(crate) fn request_theme(
        &mut self,
        choice: Option<crate::theme::ThemeChoice>,
        name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.pending_theme = Some(crate::PendingTheme { choice, name });
        // The next frame of the window that draws this view applies it; asking
        // for every window to repaint is what makes that frame happen.
        cx.refresh_windows();
        cx.notify();
    }

    /// Apply a theme file the user picked, by the name the picker listed it
    /// under. The choice is kept beside it rather than replaced, so switching
    /// back to a built-in one does not forget which file was in use.
    pub(crate) fn set_theme_named(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(named) = crate::theme::find(name) else {
            return;
        };
        if std::env::var_os("OMDB_THEME_TRACE").is_some() {
            eprintln!("theme file picked: {}", named.name);
        }
        self.theme_name = Some(named.name.clone());
        crate::theme::apply_theme(named.clone(), cx);
        crate::theme::glass_to_window(&named, window);
        let applied = named.clone();
        cx.defer(move |cx| crate::theme::apply_background_to_all(&applied, cx));
        crate::save_settings(
            &self.language_choice,
            self.theme,
            Some(&named.name),
            &crate::fonts::active(cx),
            self.grid_show_types,
            self.show_comments,
            self.grid_zoom,
        );
        window.refresh();
        cx.refresh_windows();
        cx.notify();
    }

    /// Show the user's theme folder in the file manager, creating it first: a
    /// folder that does not exist yet is the one thing a "paste your theme
    /// here" instruction cannot survive.
    pub(crate) fn open_theme_folder(&mut self, cx: &mut Context<Self>) {
        let Some(directory) = crate::theme::user::themes_dir() else {
            self.show_notice(tr("找不到用户目录"), cx);
            return;
        };
        if let Err(error) = std::fs::create_dir_all(&directory) {
            self.show_notice(&trf("无法创建主题目录：{error}", &[("error", error.to_string())]), cx);
            return;
        }
        let _ = crate::ui::platform::open_external(&directory);
        self.show_notice(
            tr("把 VS Code / Zed 的主题 .json 放进这个文件夹，重新打开菜单即可选用"),
            cx,
        );
    }

    /// Show the theme picker popover from the gear menu or ⌘K⌘T.
    pub(crate) fn open_theme_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.theme_picker_open = true;
        cx.notify();
    }

    /// Copy a theme JSON picked by the user into the user theme folder. The
    /// registry is read from disk on every render, so the picker's list
    /// refreshes as soon as the copy lands.
    pub(crate) fn install_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("安装主题").into()),
        });
        cx.spawn_in(window, async move |weak, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(_) | Err(_) => return,
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            let Some(directory) = crate::theme::user::themes_dir() else {
                let _ = weak.update(cx, |this, cx| this.show_notice(tr("找不到用户目录"), cx));
                return;
            };
            let result = (|| -> Result<String, String> {
                std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
                let file_name = path
                    .file_name()
                    .ok_or_else(|| "invalid theme file name".to_string())?;
                std::fs::copy(&path, directory.join(file_name))
                    .map_err(|error| error.to_string())?;
                Ok(path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or_default()
                    .to_string())
            })();
            let _ = weak.update_in(cx, |this, _window, cx| {
                match result {
                    Ok(name) => {
                        this.show_notice(&trf("主题已安装：{name}", &[("name", name)]), cx)
                    }
                    Err(error) => {
                        this.show_notice(&trf("安装主题失败：{error}", &[("error", error)]), cx)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Fetch table sizes for one database and keep them keyed by table so the
    /// sidebar can right-align a real number beside every row.
    pub(crate) fn load_table_sizes(
        &mut self,
        connection_id: &str,
        database: &str,
        cx: &mut Context<Self>,
    ) {
        let id = connection_id.to_string();
        let db = database.to_string();
        let apply_id = id.clone();
        let apply_db = db.clone();
        let task = crate::api::spawn(cx, move || {
            let payload = json!({ "connectionId": id, "databases": [db] });
            let value = post_json(&format!("{API}/api/schema/database-storage"), &payload)?;
            let mut sizes = HashMap::new();
            if let Some(items) = value.as_array() {
                for item in items {
                    let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let Some(bytes) = item.get("size_bytes").and_then(|v| v.as_i64()) else {
                        continue;
                    };
                    sizes.insert(name.to_string(), format_storage_size(bytes));
                }
            }
            Ok::<_, String>(sizes)
        });
        crate::api::after(cx, task, move |this, cx, result| {
            if let Ok(sizes) = result {
                for (name, size) in sizes {
                    this.table_sizes
                        .insert(format!("{apply_id}|{apply_db}|{name}"), size);
                }
                cx.notify();
            }
        });
    }

    pub(crate) fn toggle_connection(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_connections.remove(id) {
            cx.notify();
            return;
        }
        self.open_connections.insert(id.to_string());
        let is_redis = self.is_redis_connection(id);
        if self.databases.contains_key(id) {
            if is_redis {
                self.open_redis_tab_if_none(id, window, cx);
            }
            cx.notify();
            return;
        }
        let fetch_id = id.to_string();
        let apply_id = fetch_id.clone();
        let task = crate::api::spawn(cx, move || fetch_databases_with_counts(&fetch_id));
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                match result {
                    Ok((list, counts)) => {
                        if this.is_redis_connection(&apply_id) {
                            this.activate_redis_after_load(&apply_id, list, counts, window, cx);
                        } else {
                            this.databases.insert(apply_id, list);
                            this.refresh_empty_database_status(cx);
                        }
                        this.error = None;
                    }
                    Err(message) => {
                        this.error = Some(message.clone());
                        this.show_notice(
                            &trf("打开连接失败: {message}", &[("message", message)]),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn open_connection_dialog_in_folder(
        &mut self,
        folder_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_connection_dialog(window, cx);
        self.new_connection_folder = Some(folder_id.to_string());
    }

    pub(crate) fn open_connection_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_connection_folder = None;
        self.close_query_menus();
        let selected = database_type("mysql");
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("搜索数据库类型")));
        cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(tr("连接名称，留空则自动生成")));
        let host = cx.new(|cx| InputState::new(window, cx).placeholder("127.0.0.1"));
        let port = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(selected.default_port.to_string(), window, cx);
            state
        });
        let username = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(selected.default_user, window, cx);
            state
        });
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("连接密码"))
        });
        let database = cx.new(|cx| InputState::new(window, cx).placeholder(tr("可选")));
        search.update(cx, |state, cx| state.focus(window, cx));
        let nacos_server = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("http://127.0.0.1:8848/nacos")
        });
        let nacos_username = cx.new(|cx| InputState::new(window, cx).placeholder(tr("用户名")));
        let nacos_password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("密码"))
        });
        let nacos_context_path = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("留空或填写 /nacos"))
        });
        let nacos_page_size = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value("20", window, cx);
            state
        });
        let nacos_metrics_url = cx.new(|cx| {
            InputState::new(window, cx).placeholder("http://127.0.0.1:8818/nacos/actuator/prometheus")
        });
        let nacos_console_addr =
            cx.new(|cx| InputState::new(window, cx).placeholder("http://127.0.0.1:10848"));
        let nacos_console_username =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("控制台用户名")));
        let nacos_console_password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("控制台密码"))
        });
        let fields = connection_form::build_fields(selected, window, cx, None);
        let original = ConnectionFormSnapshot {
            type_key: selected.key.to_string(),
            name: String::new(),
            host: String::new(),
            port: selected.default_port.to_string(),
            username: selected.default_user.to_string(),
            password: String::new(),
            database: String::new(),
            ssl: false,
            save_password: true,
            nacos_implementation: "nacos".to_string(),
            nacos_version: "v2".to_string(),
            nacos_api_plane: "admin".to_string(),
            nacos_server: String::new(),
            nacos_auth: "none".to_string(),
            nacos_username: String::new(),
            nacos_password: String::new(),
            nacos_context_path: String::new(),
            nacos_page_size: "20".to_string(),
            nacos_metrics_mode: "auto".to_string(),
            nacos_metrics_url: String::new(),
            nacos_tls_skip_verify: false,
            nacos_history_enabled: false,
            nacos_console_addr: String::new(),
            nacos_console_auth: "inherit".to_string(),
            nacos_console_username: String::new(),
            nacos_console_password: String::new(),
            fields: fields
                .iter()
                .map(|field| (field.spec.key.to_string(), field.current_value(cx)))
                .collect(),
            salesforce_access_token: String::new(),
            salesforce_refresh_token: String::new(),
        };
        self.connection_dialog = Some(NewConnectionDialog {
            id: uuid::Uuid::new_v4().to_string(),
            editing_config: None,
            step: ConnectionDialogStep::Pick,
            form_tab: ConnectionFormTab::Basic,
            category: selected.category,
            selected,
            search,
            name,
            host,
            port,
            username,
            password,
            database,
            ssl: false,
            save_password: true,
            nacos_implementation: "nacos".to_string(),
            nacos_version: "v2".to_string(),
            nacos_api_plane: "admin".to_string(),
            nacos_server,
            nacos_auth: "none".to_string(),
            nacos_username,
            nacos_password,
            nacos_context_path,
            nacos_page_size,
            nacos_metrics_mode: "auto".to_string(),
            nacos_metrics_url,
            nacos_tls_skip_verify: false,
            nacos_history_enabled: false,
            nacos_console_addr,
            nacos_console_auth: "inherit".to_string(),
            nacos_console_username,
            nacos_console_password,
            fields,
            salesforce_access_token: String::new(),
            salesforce_refresh_token: String::new(),
            salesforce_device_code: None,
            salesforce_user_code: None,
            salesforce_verification_uri: None,
            salesforce_status: None,
            salesforce_busy: false,
            original,
            busy: None,
            result: None,
            driver_install_error: None,
        });
        self.open_connection_window(window.window_handle().window_id(), cx);
        cx.notify();
    }

    pub(crate) fn open_edit_connection_dialog(
        &mut self,
        connection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_query_menus();
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            return;
        };
        let config = connection.full_config();
        let selected = connection_type_for_config(&config);
        let value = |key: &str| {
            config
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let port = config
            .get("port")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(selected.default_port as u64) as u16;
        let ssl = config
            .get("ssl")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let save_password = config
            .get("save_password")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("搜索数据库类型")));
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tr("连接名称"));
            state.set_value(value("name"), window, cx);
            state
        });
        let host = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(if selected.db_type == "jdbc" {
                tr("JDBC URL")
            } else if selected.local_file {
                tr("数据库文件路径")
            } else {
                tr("主机地址")
            });
            let current = if selected.db_type == "jdbc" && !value("connection_string").is_empty() {
                value("connection_string")
            } else {
                value("host")
            };
            state.set_value(current, window, cx);
            state
        });
        let port = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tr("端口"));
            state.set_value(port.to_string(), window, cx);
            state
        });
        let username = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tr("用户名"));
            state.set_value(value("username"), window, cx);
            state
        });
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("留空则保留原密码"))
        });
        let database = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tr("可选"));
            state.set_value(value("database"), window, cx);
            state
        });
        host.update(cx, |state, cx| state.focus(window, cx));
        let external = config.get("external_config").cloned().unwrap_or_else(|| json!({}));
        let external_value = |key: &str| {
            external
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let nacos_auth = external.get("auth").cloned().unwrap_or_else(|| json!({}));
        let nacos_auth_kind = nacos_auth
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("none")
            .to_string();
        let nacos_auth_user = nacos_auth
            .get("username")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let nacos_implementation = external_value("implementation");
        let nacos_implementation = if nacos_implementation.is_empty() {
            "nacos".to_string()
        } else {
            nacos_implementation
        };
        let nacos_version = external_value("versionMode");
        let nacos_version = if nacos_version.is_empty() {
            "v2".to_string()
        } else {
            nacos_version
        };
        let nacos_server = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("http://127.0.0.1:8848/nacos");
            state.set_value(external_value("serverAddr"), window, cx);
            state
        });
        let nacos_username = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tr("用户名"));
            state.set_value(nacos_auth_user.clone(), window, cx);
            state
        });
        let nacos_password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("留空则保留原密码"))
        });
        let nacos_context_path = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tr("留空或填写 /nacos"));
            state.set_value(external_value("contextPath"), window, cx);
            state
        });
        let nacos_page_size = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            let page = external
                .get("pageSize")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(20);
            state.set_value(page.to_string(), window, cx);
            state
        });
        let nacos_metrics_mode = external_value("metricsMode");
        let nacos_metrics_mode = if nacos_metrics_mode.is_empty() {
            "auto".to_string()
        } else {
            nacos_metrics_mode
        };
        let nacos_metrics_url = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("http://127.0.0.1:8818/nacos/actuator/prometheus");
            state.set_value(external_value("metricsUrl"), window, cx);
            state
        });
        let nacos_history_enabled = external
            .get("rnacosHistoryEnabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let nacos_console_addr = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("http://127.0.0.1:10848");
            state.set_value(external_value("rnacosConsoleAddr"), window, cx);
            state
        });
        let console_auth = external
            .get("rnacosConsoleAuth")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let nacos_console_auth = console_auth
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("inherit")
            .to_string();
        let console_user = console_auth
            .get("username")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let nacos_console_username = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tr("控制台用户名"));
            state.set_value(console_user.clone(), window, cx);
            state
        });
        let nacos_console_password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr("留空则保留原密码"))
        });
        let nacos_tls_skip_verify = external
            .get("tlsSkipVerify")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let nacos_api_plane = external_value("apiPlane");
        let nacos_api_plane = if nacos_api_plane.is_empty() {
            "admin".to_string()
        } else {
            nacos_api_plane
        };
        let fields = connection_form::build_fields(selected, window, cx, Some(&config));
        let salesforce_access_token = if selected.db_type == "salesforce" {
            value("password")
        } else {
            String::new()
        };
        let salesforce_refresh_token = if selected.db_type == "salesforce" {
            external
                .get("auth")
                .and_then(|auth| auth.get("refreshToken"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            String::new()
        };
        let nacos_server_value = external_value("serverAddr");
        let original = ConnectionFormSnapshot {
            type_key: selected.key.to_string(),
            name: value("name"),
            host: value("host"),
            port: port.read(cx).value().to_string(),
            username: value("username"),
            password: String::new(),
            database: value("database"),
            ssl,
            save_password,
            nacos_implementation: nacos_implementation.clone(),
            nacos_version: nacos_version.clone(),
            nacos_api_plane: nacos_api_plane.clone(),
            nacos_server: nacos_server_value,
            nacos_auth: nacos_auth_kind.clone(),
            nacos_username: nacos_auth_user,
            nacos_password: String::new(),
            nacos_context_path: nacos_context_path.read(cx).value().to_string(),
            nacos_page_size: nacos_page_size.read(cx).value().to_string(),
            nacos_metrics_mode: nacos_metrics_mode.clone(),
            nacos_metrics_url: nacos_metrics_url.read(cx).value().to_string(),
            nacos_tls_skip_verify,
            nacos_history_enabled,
            nacos_console_addr: nacos_console_addr.read(cx).value().to_string(),
            nacos_console_auth: nacos_console_auth.clone(),
            nacos_console_username: nacos_console_username.read(cx).value().to_string(),
            nacos_console_password: String::new(),
            fields: fields
                .iter()
                .map(|field| (field.spec.key.to_string(), field.current_value(cx)))
                .collect(),
            salesforce_access_token: salesforce_access_token.clone(),
            salesforce_refresh_token: salesforce_refresh_token.clone(),
        };
        self.connection_dialog = Some(NewConnectionDialog {
            id: connection.id,
            editing_config: Some(config),
            step: ConnectionDialogStep::Form,
            form_tab: ConnectionFormTab::Basic,
            category: selected.category,
            selected,
            search,
            name,
            host,
            port,
            username,
            password,
            database,
            ssl,
            save_password,
            nacos_implementation,
            nacos_version,
            nacos_api_plane,
            nacos_server,
            nacos_auth: nacos_auth_kind,
            nacos_username,
            nacos_password,
            nacos_context_path,
            nacos_page_size,
            nacos_metrics_mode,
            nacos_metrics_url,
            nacos_tls_skip_verify,
            nacos_history_enabled,
            nacos_console_addr,
            nacos_console_auth,
            nacos_console_username,
            nacos_console_password,
            fields,
            salesforce_access_token,
            salesforce_refresh_token,
            salesforce_device_code: None,
            salesforce_user_code: None,
            salesforce_verification_uri: None,
            salesforce_status: None,
            salesforce_busy: false,
            original,
            busy: None,
            result: None,
            driver_install_error: None,
        });
        self.open_connection_form_dialog(window, cx);
        cx.notify();
    }

    pub(crate) fn close_connection_dialog(&mut self, cx: &mut Context<Self>) {
        self.connection_dialog = None;
        if let Some(handle) = self.connection_window.take() {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
        if let Some(main) = self.main_window {
            cx.defer(move |cx| {
                let _ = main.update(cx, |_, window, cx| window.close_all_dialogs(cx));
            });
        }
        cx.notify();
    }

    fn connection_form_snapshot(&self, dialog: &NewConnectionDialog, cx: &App) -> ConnectionFormSnapshot {
        ConnectionFormSnapshot {
            type_key: dialog.selected.key.to_string(),
            name: dialog.name.read(cx).value().to_string(),
            host: dialog.host.read(cx).value().to_string(),
            port: dialog.port.read(cx).value().to_string(),
            username: dialog.username.read(cx).value().to_string(),
            password: dialog.password.read(cx).value().to_string(),
            database: dialog.database.read(cx).value().to_string(),
            ssl: dialog.ssl,
            save_password: dialog.save_password,
            nacos_implementation: dialog.nacos_implementation.clone(),
            nacos_version: dialog.nacos_version.clone(),
            nacos_api_plane: dialog.nacos_api_plane.clone(),
            nacos_server: dialog.nacos_server.read(cx).value().to_string(),
            nacos_auth: dialog.nacos_auth.clone(),
            nacos_username: dialog.nacos_username.read(cx).value().to_string(),
            nacos_password: dialog.nacos_password.read(cx).value().to_string(),
            nacos_context_path: dialog.nacos_context_path.read(cx).value().to_string(),
            nacos_page_size: dialog.nacos_page_size.read(cx).value().to_string(),
            nacos_metrics_mode: dialog.nacos_metrics_mode.clone(),
            nacos_metrics_url: dialog.nacos_metrics_url.read(cx).value().to_string(),
            nacos_tls_skip_verify: dialog.nacos_tls_skip_verify,
            nacos_history_enabled: dialog.nacos_history_enabled,
            nacos_console_addr: dialog.nacos_console_addr.read(cx).value().to_string(),
            nacos_console_auth: dialog.nacos_console_auth.clone(),
            nacos_console_username: dialog.nacos_console_username.read(cx).value().to_string(),
            nacos_console_password: dialog.nacos_console_password.read(cx).value().to_string(),
            fields: dialog
                .fields
                .iter()
                .map(|field| (field.spec.key.to_string(), field.current_value(cx)))
                .collect(),
            salesforce_access_token: dialog.salesforce_access_token.clone(),
            salesforce_refresh_token: dialog.salesforce_refresh_token.clone(),
        }
    }

    pub(crate) fn has_unsaved_connection_changes(&self, cx: &App) -> bool {
        let Some(dialog) = self.connection_dialog.as_ref() else {
            return false;
        };
        self.connection_form_snapshot(dialog, cx) != dialog.original
    }

    pub(crate) fn set_connection_tls_option(
        &mut self,
        key: &str,
        checked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_connection_tls_value(key, if checked { "true" } else { "false" }, window, cx);
    }

    pub(crate) fn set_connection_tls_mode(
        &mut self,
        key: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_connection_tls_value(key, value, window, cx);
    }

    fn set_connection_tls_value(
        &mut self,
        key: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.connection_dialog.as_mut() else {
            return;
        };
        let params = connection_form::live_url_params(dialog, cx);
        let next = connection_form::apply_tls_option(&params, key, value);
        if key == "tls.mysqlMode" {
            dialog.ssl = matches!(value, "required" | "verify_ca" | "verify_identity");
        } else if key == "tls.postgresMode" {
            dialog.ssl = value != "disable";
        }
        connection_form::set_live_url_params(dialog, next, window, cx);
        if let Some(field) = dialog.fields.iter_mut().find(|field| field.spec.key == key) {
            field.value = value.to_string();
        }
        cx.notify();
    }

    pub(crate) fn browse_connection_field(
        &mut self,
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("选择证书或私钥文件").into()),
        });
        let key = key.to_string();
        cx.spawn_in(window, async move |weak, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(_) | Err(_) => return,
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            let value = path.to_string_lossy().to_string();
            let _ = weak.update_in(cx, |this, window, cx| {
                if let Some(dialog) = this.connection_dialog.as_mut() {
                    if let Some(field) =
                        dialog.fields.iter_mut().find(|field| field.spec.key == key.as_str())
                    {
                        if let Some(input) = &field.input {
                            input.update(cx, |state, cx| {
                                state.set_value(value.clone(), window, cx)
                            });
                        } else {
                            field.value = value.clone();
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_production_database_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((connection_id, editing, current)) =
            self.connection_dialog.as_ref().map(|dialog| {
                (
                    dialog.id.clone(),
                    dialog.editing_config.is_some(),
                    dialog
                        .fields
                        .iter()
                        .find(|field| field.spec.key == "advanced.productionDatabases")
                        .map(|field| field.current_value(cx))
                        .unwrap_or_default(),
                )
            })
        else {
            return;
        };
        let cached = if editing {
            self.databases
                .get(&connection_id)
                .cloned()
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut selected: HashSet<String> = current
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect();
        if !cached.is_empty() && selected.is_empty() {
            selected = cached.iter().cloned().collect();
        }
        // Unsaved connections have no backend id yet: probe the form's current
        // config just like a connection test, then list databases from it.
        let draft = if editing {
            Ok(None)
        } else {
            self.connection_dialog_config(cx)
                .map(|(config, _)| Some(config))
        };
        let (draft_config, draft_error) = match draft {
            Ok(config) => (config, None),
            Err(message) => (None, Some(message)),
        };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("搜索数据库")));
        cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        self.production_database_picker = Some(ProductionDatabasePicker {
            databases: cached,
            selected,
            loading: false,
            error: draft_error,
            search,
        });
        if editing
            && self
                .production_database_picker
                .as_ref()
                .is_some_and(|picker| picker.databases.is_empty())
        {
            if let Some(picker) = self.production_database_picker.as_mut() {
                picker.loading = true;
            }
            let fetch_id = connection_id.clone();
            let task = crate::api::spawn(cx, move || fetch_databases(&fetch_id));
            crate::api::after(cx, task, move |this, cx, result| {
                this.apply_production_database_list(result);
                cx.notify();
            });
        }
        if let Some(config) = draft_config {
            if let Some(picker) = self.production_database_picker.as_mut() {
                picker.loading = true;
            }
            let task = crate::api::spawn(cx, move || fetch_draft_databases(config));
            crate::api::after(cx, task, move |this, cx, result| {
                this.apply_production_database_list(result);
                cx.notify();
            });
        }
        let main = cx.entity();
        let view = cx.new(|cx| {
            crate::views::connection_dialog::ProductionDatabasePickerView::new(main, cx)
        });
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .w(px(460.))
                .pl(px(0.))
                .pr(px(0.))
                .pb(px(0.))
                .overlay_closable(false)
                .close_button(false)
                .child(view.clone())
        });
    }

    fn apply_production_database_list(&mut self, result: Result<Vec<String>, String>) {
        if let Some(picker) = self.production_database_picker.as_mut() {
            picker.loading = false;
            match result {
                Ok(list) => {
                    if picker.selected.is_empty() {
                        picker.selected = list.iter().cloned().collect();
                    }
                    picker.databases = list;
                }
                Err(message) => picker.error = Some(message),
            }
        }
    }

    pub(crate) fn toggle_production_database(
        &mut self,
        name: &str,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(picker) = self.production_database_picker.as_mut() {
            if checked {
                picker.selected.insert(name.to_string());
            } else {
                picker.selected.remove(name);
            }
        }
        cx.notify();
    }

    pub(crate) fn set_all_production_databases(
        &mut self,
        selected: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(picker) = self.production_database_picker.as_mut() {
            picker.selected = if selected {
                picker.databases.iter().cloned().collect()
            } else {
                HashSet::new()
            };
        }
        cx.notify();
    }

    pub(crate) fn confirm_production_database_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = self.production_database_picker.take() else {
            return;
        };
        let mut names: Vec<String> = picker.selected.into_iter().collect();
        names.sort();
        let value = names.join(", ");
        if let Some(dialog) = self.connection_dialog.as_mut() {
            if let Some(field) = dialog
                .fields
                .iter_mut()
                .find(|field| field.spec.key == "advanced.productionDatabases")
            {
                if let Some(input) = &field.input {
                    input.update(cx, |state, cx| {
                        state.set_value(value.clone(), window, cx)
                    });
                }
                field.value = value;
            }
        }
        window.close_dialog(cx);
        cx.notify();
    }

    pub(crate) fn cancel_production_database_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.production_database_picker = None;
        window.close_dialog(cx);
        cx.notify();
    }

    /// Close from the window button or Cancel. The window's own close button is
    /// intercepted by `on_window_should_close` and reaches this method too.
    pub(crate) fn request_close_connection_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.has_unsaved_connection_changes(cx) {
            self.close_connection_dialog(cx);
            return;
        }
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .confirm()
                .title(tr("放弃未保存的连接？"))
                .description(tr("当前输入尚未保存，关闭后需要重新填写。"))
                .ok_text(tr("放弃"))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .cancel_text(tr("继续编辑"))
                .on_ok(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.close_connection_dialog(cx));
                    true
                })
        });
    }

    pub(crate) fn request_cancel_connection_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .connection_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.editing_config.is_some())
        {
            self.request_close_connection_dialog(window, cx);
            return;
        }
        if !self.has_unsaved_connection_changes(cx) {
            window.close_all_dialogs(cx);
            self.return_to_connection_picker(window, cx);
            return;
        }
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .confirm()
                .title(tr("放弃未保存的连接？"))
                .description(tr("当前输入尚未保存，关闭后需要重新填写。"))
                .ok_text(tr("放弃"))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .cancel_text(tr("继续编辑"))
                .on_ok(move |_, window, cx| {
                    window.close_all_dialogs(cx);
                    let _ = weak.update(cx, |this, cx| {
                        this.return_to_connection_picker(window, cx)
                    });
                    true
                })
        });
    }

    fn return_to_connection_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let main_window_id = self
            .main_window
            .map(|handle| handle.window_id())
            .unwrap_or_else(|| window.window_handle().window_id());
        {
            let Some(dialog) = self.connection_dialog.as_mut() else {
                return;
            };
            dialog.step = ConnectionDialogStep::Pick;
            dialog.result = None;
            dialog.busy = None;
            dialog.driver_install_error = None;
            dialog.fields.clear();
            dialog.ssl = false;
            dialog.save_password = true;
            dialog
                .name
                .update(cx, |state, cx| state.set_value("", window, cx));
            dialog
                .host
                .update(cx, |state, cx| state.set_value("", window, cx));
            dialog.port.update(cx, |state, cx| {
                state.set_value(dialog.selected.default_port.to_string(), window, cx)
            });
            dialog.username.update(cx, |state, cx| {
                state.set_value(dialog.selected.default_user, window, cx)
            });
            dialog
                .database
                .update(cx, |state, cx| state.set_value("", window, cx));
            dialog
                .password
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        // The discarded draft is clean again: closing the picker window or
        // entering the form from it must not resurrect the old prompt.
        if let Some(snapshot) = self
            .connection_dialog
            .as_ref()
            .map(|dialog| self.connection_form_snapshot(dialog, cx))
        {
            if let Some(dialog) = self.connection_dialog.as_mut() {
                dialog.original = snapshot;
            }
        }
        self.open_connection_window(main_window_id, cx);
    }

    pub(crate) fn set_connection_category(
        &mut self,
        category: DatabaseCategory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.connection_dialog.as_mut() else {
            return;
        };
        dialog.category = category;
        dialog.step = ConnectionDialogStep::Pick;
        dialog.result = None;
        dialog.driver_install_error = None;
        dialog
            .search
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    pub(crate) fn select_connection_type(
        &mut self,
        key: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.connection_dialog.as_mut() else {
            return;
        };
        let selected = database_type(key);
        if dialog.selected.key != selected.key {
            dialog.fields.clear();
        }
        dialog.selected = selected;
        dialog.result = None;
        dialog.driver_install_error = None;
        cx.notify();
    }

    pub(crate) fn show_connection_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.connection_dialog.as_mut() else {
            return;
        };
        dialog.step = ConnectionDialogStep::Form;
        dialog.result = None;
        dialog.driver_install_error = None;
        dialog.form_tab = ConnectionFormTab::Basic;
        let type_changed = dialog.original.type_key != dialog.selected.key;
        if type_changed {
            dialog.ssl = false;
            dialog.save_password = true;
            dialog.form_tab = ConnectionFormTab::Basic;
        }
        if type_changed || dialog.fields.is_empty() {
            let config = if type_changed {
                None
            } else {
                dialog.editing_config.as_ref()
            };
            dialog.fields = connection_form::build_fields(dialog.selected, window, cx, config);
        }
        connection_form::update_common_placeholders(dialog, window, cx);
        if !(dialog.editing_config.is_some() && !type_changed) {
            let default_host = match dialog.selected.key {
                "dynamodb" => "dynamodb.us-east-1.amazonaws.com",
                "bigquery" => "https://www.googleapis.com/bigquery/v2",
                "dremio" => "jdbc:dremio:direct=127.0.0.1:31010",
                _ => "",
            };
            let default_database = match dialog.selected.key {
                "dynamodb" => "us-east-1",
                _ => "",
            };
            let default_url_params = match dialog.selected.key {
                "iotdb" => Some("sql_dialect=table"),
                "kyuubi" => Some("auth=NONE"),
                "argo" | "impala" => Some("auth=noSasl"),
                _ => None,
            };
            dialog
                .host
                .update(cx, |state, cx| state.set_value(default_host, window, cx));
            dialog.port.update(cx, |state, cx| {
                state.set_value(dialog.selected.default_port.to_string(), window, cx)
            });
            dialog.username.update(cx, |state, cx| {
                state.set_value(dialog.selected.default_user, window, cx)
            });
            dialog
                .database
                .update(cx, |state, cx| state.set_value(default_database, window, cx));
            dialog
                .password
                .update(cx, |state, cx| state.set_value("", window, cx));
            for field in &dialog.fields {
                let value = match field.spec.key {
                    "sql.urlParams" => default_url_params,
                    "jdbc.driverClass" if dialog.selected.key == "dremio" => {
                        Some("com.dremio.jdbc.Driver")
                    }
                    _ => None,
                };
                if let (Some(value), Some(input)) = (value, &field.input) {
                    input.update(cx, |state, cx| state.set_value(value, window, cx));
                }
            }
        }
        dialog.host.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
        self.open_connection_form_dialog(window, cx);
        // A freshly prefilled new-connection form is not an edit yet. Without
        // this, returning from the picker and closing the untouched form would
        // immediately count its default fields as unsaved changes.
        if self
            .connection_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.editing_config.is_none())
        {
            if let Some(snapshot) = self
                .connection_dialog
                .as_ref()
                .map(|dialog| self.connection_form_snapshot(dialog, cx))
            {
                if let Some(dialog) = self.connection_dialog.as_mut() {
                    dialog.original = snapshot;
                }
            }
        }
    }

    pub(crate) fn show_connection_types(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.connection_dialog.as_mut() else {
            return;
        };
        dialog.step = ConnectionDialogStep::Pick;
        dialog.result = None;
        dialog.driver_install_error = None;
        dialog
            .search
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn connection_dialog_config(
        &self,
        cx: &mut Context<Self>,
    ) -> Result<(serde_json::Value, String), String> {
        let Some(dialog) = self.connection_dialog.as_ref() else {
            return Err(tr("连接对话框已关闭").to_string());
        };
        let schema = connection_form::schema_for(dialog.selected);
        let (mut config, id) = match dialog.selected.db_type {
            "nacos" => Self::connection_dialog_config_nacos(dialog, cx),
            "mq" => Self::connection_dialog_config_mq(dialog, cx),
            "mqtt" => Self::connection_dialog_config_mqtt(dialog, cx),
            "consul" => Self::connection_dialog_config_consul(dialog, cx),
            "mongodb" => Self::connection_dialog_config_mongodb(dialog, cx),
            "redis" => Self::connection_dialog_config_redis(dialog, cx),
            _ => Self::connection_dialog_config_generic(dialog, &schema, cx),
        }?;
        apply_dialog_production_settings(&mut config, dialog, cx)?;
        Ok((config, id))
    }

    fn connection_dialog_config_generic(
        dialog: &NewConnectionDialog,
        schema: &connection_form::ConnectionFormSchema,
        cx: &App,
    ) -> Result<(serde_json::Value, String), String> {
        let jdbc = dialog.selected.db_type == "jdbc";
        let file = dialog.selected.local_file;
        let host_visible = connection_form::is_visible(schema.host, dialog, cx);
        let port_visible = connection_form::is_visible(schema.port, dialog, cx);
        let host = dialog.host.read(cx).value().trim().to_string();
        if host_visible && schema.host_required && host.is_empty() {
            return Err(if jdbc {
                tr("请填写 JDBC URL").to_string()
            } else if file {
                tr("请填写数据库文件路径").to_string()
            } else {
                tr("请填写主机地址").to_string()
            });
        }
        let port = if !port_visible || file || jdbc {
            0
        } else {
            dialog
                .port
                .read(cx)
                .value()
                .trim()
                .parse::<u16>()
                .map_err(|_| tr("端口必须是 0-65535 的数字").to_string())?
        };
        if port_visible && schema.port_required && !file && !jdbc && port == 0 {
            return Err(tr("端口不能为 0").to_string());
        }
        let name = dialog.name.read(cx).value().trim().to_string();
        let name = if name.is_empty() {
            trf("{} 连接", &[("", dialog.selected.label.to_string())])
        } else {
            name
        };
        let username = if connection_form::is_visible(schema.username, dialog, cx) {
            dialog.username.read(cx).value().trim().to_string()
        } else {
            String::new()
        };
        let database = if connection_form::is_visible(schema.database, dialog, cx) {
            dialog.database.read(cx).value().trim().to_string()
        } else {
            String::new()
        };
        let password = dialog.password.read(cx).value().to_string();
        let mut config = connection_base_config(dialog);
        config["id"] = json!(dialog.id);
        config["name"] = json!(name);
        config["db_type"] = json!(dialog.selected.db_type);
        config["host"] = json!(host);
        config["port"] = json!(port);
        if jdbc {
            config["connection_string"] = json!(host);
        }
        if dialog.selected.db_type == "oracle" && config.get("oracle_connection_type").is_none() {
            config["oracle_connection_type"] = json!("service_name");
        }
        config["username"] = json!(username);
        config["save_password"] = json!(dialog.save_password);
        config["ssl"] = json!(dialog.ssl);
        if dialog.editing_config.is_none() || !password.is_empty() {
            config["password"] = json!(password);
        }
        if let Some(object) = config.as_object_mut() {
            object.remove("driver_profile");
        }
        if let Some(profile) = dialog.selected.driver_profile {
            config["driver_profile"] = json!(profile);
        }
        if !database.is_empty() {
            config["database"] = json!(database);
        } else if let Some(object) = config.as_object_mut() {
            object.remove("database");
        }
        let editing = dialog.editing_config.is_some();
        for field in &dialog.fields {
            if !connection_form::field_is_visible(field, dialog, cx) {
                continue;
            }
            let value = field.current_value(cx);
            if field.spec.required && value.trim().is_empty() {
                return Err(trf("请填写{}", &[("", field.spec.label.to_string())]));
            }
            apply_generic_connection_field(&mut config, field, &value, editing);
        }
        apply_tunnel_fields(&mut config, dialog, cx);
        if dialog.selected.db_type == "salesforce" {
            apply_salesforce_auth(&mut config, dialog, cx)?;
        }
        Ok((config, dialog.id.clone()))
    }

    fn connection_dialog_config_mq(
        dialog: &NewConnectionDialog,
        cx: &App,
    ) -> Result<(serde_json::Value, String), String> {
        let field = |key: &str| connection_field_value(dialog, key, cx);
        let system = match dialog.selected.key {
            "rocketmq" => "rocketmq",
            "rabbitmq" => "rabbitmq",
            "kafka" => "kafka",
            _ => "pulsar",
        };
        let auth_kind = field("mq.auth");
        let username = field("mq.username");
        let password = field("mq.password");
        let previous_auth_str = |key: &str| {
            dialog
                .editing_config
                .as_ref()
                .and_then(|config| config.get("external_config"))
                .and_then(|external| external.get("auth"))
                .and_then(|auth| auth.get(key))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let resolve_secret = |current: String, prev_key: &str| {
            if current.is_empty() && dialog.editing_config.is_some() {
                previous_auth_str(prev_key)
            } else {
                current
            }
        };
        let password = resolve_secret(password, "password");
        let token = resolve_secret(field("mq.token"), "token");
        let api_key_value = resolve_secret(field("mq.apiKeyValue"), "value");
        let auth = match auth_kind.as_str() {
            "basic" => json!({"kind": "basic", "username": username, "password": password}),
            "token" => json!({"kind": "token", "token": token}),
            "apiKey" => json!({"kind": "apiKey", "header": field("mq.apiKeyHeader"), "value": api_key_value}),
            _ => json!({"kind": "none"}),
        };
        let mut extra = dialog
            .editing_config
            .as_ref()
            .and_then(|config| config.get("external_config"))
            .and_then(|external| external.get("extra"))
            .cloned()
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| json!({}));
        let mut admin_url = String::new();
        let mut endpoint = String::new();
        match system {
            "kafka" => {
                let source = field("mq.kafka.source");
                if source == "zookeeper" {
                    let servers = field("mq.kafka.zookeeper");
                    if servers.trim().is_empty() {
                        return Err(tr("请填写 ZooKeeper 服务器").to_string());
                    }
                    extra["connectionSource"] = json!("zookeeper");
                    extra["zookeeperServers"] = json!(servers);
                    if let Some(object) = extra.as_object_mut() {
                        object.remove("bootstrapServers");
                    }
                    endpoint = servers;
                } else {
                    let servers = field("mq.kafka.bootstrap");
                    if servers.trim().is_empty() {
                        return Err(tr("请填写 Bootstrap 服务器").to_string());
                    }
                    extra["bootstrapServers"] = json!(servers);
                    if let Some(object) = extra.as_object_mut() {
                        object.remove("zookeeperServers");
                    }
                    endpoint = servers;
                }
                let security = field("mq.kafka.security");
                extra["securityProtocol"] = json!(if security.is_empty() {
                    "PLAINTEXT".to_string()
                } else {
                    security
                });
                for (field_key, extra_key) in [
                    ("mq.kafka.tlsCa", "tlsCaCertPath"),
                    ("mq.kafka.tlsClientCert", "tlsClientCertPath"),
                    ("mq.kafka.tlsClientKey", "tlsClientKeyPath"),
                ] {
                    let value = field(field_key);
                    if !value.is_empty() {
                        extra[extra_key] = json!(value);
                    }
                }
                if auth_kind == "basic" {
                    extra["saslMechanism"] = json!(field("mq.kafka.sasl"));
                } else if auth_kind == "kerberos" {
                    extra["saslMechanism"] = json!("GSSAPI");
                    let principal = field("mq.kerberos.principal");
                    let keytab = field("mq.kerberos.keytab");
                    let service = field("mq.kerberos.service");
                    let krb5 = field("mq.kerberos.krb5");
                    let mut properties = serde_json::Map::new();
                    if !principal.is_empty() || !keytab.is_empty() {
                        properties.insert(
                            "sasl.jaas.config".to_string(),
                            json!(format!(
                                "com.sun.security.auth.module.Krb5LoginModule required useKeyTab=true storeKey=true keyTab=\"{}\" principal=\"{}\" ;",
                                keytab, principal
                            )),
                        );
                    }
                    if !service.is_empty() {
                        properties.insert("sasl.kerberos.service.name".to_string(), json!(service));
                    }
                    if !krb5.is_empty() {
                        properties.insert("java.security.krb5.conf".to_string(), json!(krb5));
                    }
                    if !properties.is_empty() {
                        extra["properties"] = serde_json::Value::Object(properties);
                    }
                }
                if auth_kind == "basic" && username.is_empty() {
                    return Err(tr("请填写用户名").to_string());
                }
            }
            "rocketmq" => {
                let mode = field("mq.rocketmq.mode");
                extra["connectionMode"] = json!(if mode.is_empty() {
                    "remoting".to_string()
                } else {
                    mode.clone()
                });
                if mode == "proxy" {
                    let proxy = field("mq.rocketmq.proxyEndpoint");
                    if proxy.trim().is_empty() {
                        return Err(tr("请填写 Proxy 地址").to_string());
                    }
                    extra["proxyEndpoint"] = json!(proxy);
                    extra["proxyTls"] = json!(field("mq.rocketmq.proxyTls") == "true");
                    extra["managementEnabled"] = json!(field("mq.rocketmq.management") == "true");
                    if field("mq.rocketmq.management") != "true" {
                        if let Some(object) = extra.as_object_mut() {
                            object.remove("namesrvAddr");
                            object.remove("clusterName");
                        }
                    }
                    endpoint = proxy;
                }
                if mode != "proxy" || field("mq.rocketmq.management") == "true" {
                    let namesrv = field("mq.rocketmq.namesrv");
                    if namesrv.trim().is_empty() {
                        return Err(tr("请填写 NameServer 地址").to_string());
                    }
                    extra["namesrvAddr"] = json!(namesrv);
                    extra["clusterName"] = json!(field("mq.rocketmq.cluster"));
                    if let Some(object) = extra.as_object_mut() {
                        object.remove("proxyEndpoint");
                        object.remove("proxyTls");
                        object.remove("managementEnabled");
                    }
                    if endpoint.is_empty() {
                        endpoint = namesrv;
                    }
                }
            }
            "rabbitmq" => {
                let addresses = field("mq.rabbitmq.addresses");
                if addresses.trim().is_empty() {
                    return Err(tr("请填写 AMQP 地址").to_string());
                }
                extra["addresses"] = json!(addresses);
                extra["virtualHost"] = json!(field("mq.rabbitmq.vhost"));
                admin_url = field("mq.rabbitmq.adminUrl");
                endpoint = addresses;
            }
            "pulsar" => {
                let url = field("mq.pulsar.adminUrl");
                if url.trim().is_empty() {
                    return Err(tr("请填写管理接口地址").to_string());
                }
                admin_url = url.trim().to_string();
                endpoint = admin_url.clone();
            }
            _ => {}
        }
        let (host, port) = parse_first_endpoint(&endpoint, dialog.selected.default_port);
        let name = dialog_name(dialog, cx);
        let mut config = connection_base_config(dialog);
        config["id"] = json!(dialog.id);
        config["name"] = json!(name);
        config["db_type"] = json!("mq");
        config["host"] = json!(host);
        config["port"] = json!(port);
        config["username"] = json!("");
        config["save_password"] = json!(false);
        config["ssl"] = json!(system == "pulsar" && admin_url.starts_with("https://"));
        config["external_config"] = json!({
            "systemKind": system,
            "adminUrl": admin_url,
            "auth": auth,
            "tlsSkipVerify": field("mq.tlsSkipVerify") == "true",
            "extra": extra,
        });
        if let Some(object) = config.as_object_mut() {
            object.remove("driver_profile");
            object.remove("database");
            object.remove("password");
        }
        if let Some(profile) = dialog.selected.driver_profile {
            config["driver_profile"] = json!(profile);
        }
        apply_tunnel_fields(&mut config, dialog, cx);
        Ok((config, dialog.id.clone()))
    }

    fn connection_dialog_config_mqtt(
        dialog: &NewConnectionDialog,
        cx: &App,
    ) -> Result<(serde_json::Value, String), String> {
        let field = |key: &str| connection_field_value(dialog, key, cx);
        let host = dialog.host.read(cx).value().trim().to_string();
        if host.is_empty() {
            return Err(tr("请填写 Broker 地址").to_string());
        }
        let port = dialog
            .port
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .map_err(|_| tr("端口必须是 0-65535 的数字").to_string())?;
        if port == 0 {
            return Err(tr("端口不能为 0").to_string());
        }
        let auth_kind = field("mqtt.auth");
        let tls = field("mqtt.tls") == "true" || auth_kind == "certificate";
        let client_id = field("mqtt.clientId");
        if client_id.trim().is_empty() {
            return Err(trf("请填写{}", &[("", "Client ID".to_string())]));
        }
        let previous_external = dialog
            .editing_config
            .as_ref()
            .and_then(|config| config.get("external_config"))
            .cloned()
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| json!({}));
        let previous_auth = previous_external.get("auth").cloned().unwrap_or_else(|| json!({}));
        let auth = match auth_kind.as_str() {
            "password" => {
                let previous = previous_auth
                    .get("password")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let password = field("mqtt.password");
                json!({
                    "kind": "password",
                    "username": field("mqtt.username"),
                    "password": if password.is_empty() { previous.to_string() } else { password },
                })
            }
            "certificate" => {
                let value_or_previous = |key: &str| {
                    let value = field(key);
                    if value.is_empty() {
                        previous_auth
                            .get(key)
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    } else {
                        value
                    }
                };
                json!({
                    "kind": "certificate",
                    "caCertPath": value_or_previous("mqtt.caCert"),
                    "clientCertPath": value_or_previous("mqtt.clientCert"),
                    "clientKeyPath": value_or_previous("mqtt.clientKey"),
                })
            }
            _ => json!({"kind": "none"}),
        };
        let keep_alive = field("mqtt.keepAlive").parse::<u64>().unwrap_or(60);
        let connect_timeout = field("mqtt.connectTimeout").parse::<u64>().unwrap_or(30);
        let max_packet = field("mqtt.maxPacket")
            .parse::<u64>()
            .unwrap_or(16 * 1024 * 1024);
        let mut external = previous_external;
        external["host"] = json!(host);
        external["port"] = json!(port);
        external["clientId"] = json!(client_id);
        external["protocolVersion"] = json!(field("mqtt.protocol"));
        external["transport"] = json!(field("mqtt.transport"));
        external["tls"] = json!(tls);
        external["tlsSkipVerify"] = json!(tls && field("mqtt.tlsSkipVerify") == "true");
        external["auth"] = auth;
        external["keepAliveSecs"] = json!(keep_alive);
        external["connectTimeoutSecs"] = json!(connect_timeout);
        external["maxPacketSizeBytes"] = json!(max_packet);
        if field("mqtt.transport") == "websocket" {
            external["wsPath"] = json!(field("mqtt.wsPath"));
        } else if let Some(object) = external.as_object_mut() {
            object.remove("wsPath");
        }
        let name = dialog_name(dialog, cx);
        let mut config = connection_base_config(dialog);
        config["id"] = json!(dialog.id);
        config["name"] = json!(name);
        config["db_type"] = json!("mqtt");
        config["host"] = json!(host);
        config["port"] = json!(port);
        config["ssl"] = json!(tls);
        config["username"] = json!("");
        config["save_password"] = json!(false);
        config["external_config"] = external;
        if let Some(object) = config.as_object_mut() {
            object.remove("driver_profile");
            object.remove("database");
            object.remove("password");
        }
        apply_tunnel_fields(&mut config, dialog, cx);
        Ok((config, dialog.id.clone()))
    }

    fn connection_dialog_config_consul(
        dialog: &NewConnectionDialog,
        cx: &App,
    ) -> Result<(serde_json::Value, String), String> {
        let field = |key: &str| connection_field_value(dialog, key, cx);
        let server = field("consul.serverAddr");
        if server.trim().is_empty() {
            return Err(tr("请填写服务地址").to_string());
        }
        let parsed = url::Url::parse(server.trim())
            .map_err(|_| tr("服务地址必须是有效的 URL").to_string())?;
        let host = parsed.host_str().unwrap_or_default().trim().to_string();
        if host.is_empty() {
            return Err(tr("服务地址必须是有效的 URL").to_string());
        }
        let port = parsed.port_or_known_default().unwrap_or(8500);
        let previous = dialog
            .editing_config
            .as_ref()
            .and_then(|config| config.get("password"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let token = field("consul.token");
        let token = if token.is_empty() && dialog.editing_config.is_some() {
            previous
        } else {
            token
        };
        let name = dialog_name(dialog, cx);
        let mut config = connection_base_config(dialog);
        config["id"] = json!(dialog.id);
        config["name"] = json!(name);
        config["db_type"] = json!("consul");
        config["host"] = json!(host);
        config["port"] = json!(port);
        config["username"] = json!("");
        config["password"] = json!(token);
        config["save_password"] = json!(true);
        config["ssl"] = json!(parsed.scheme() == "https");
        let mut external = dialog
            .editing_config
            .as_ref()
            .and_then(|config| config.get("external_config"))
            .cloned()
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| json!({}));
        external["serverAddr"] = json!(server.trim());
        external["datacenter"] = json!(field("consul.datacenter"));
        external["namespace"] = json!(field("consul.namespace"));
        external["partition"] = json!(field("consul.partition"));
        external["consistency"] = json!(field("consul.consistency"));
        external["tlsSkipVerify"] = json!(field("consul.tlsSkipVerify") == "true");
        let agent_node = field("consul.agentNode");
        let agent_address = field("consul.agentAddress");
        if agent_node.is_empty() && agent_address.is_empty() {
            if let Some(object) = external.as_object_mut() {
                object.remove("agentTarget");
            }
        } else {
            external["agentTarget"] = json!({
                "node": agent_node,
                "address": agent_address,
            });
        }
        config["external_config"] = external;
        set_config_string(&mut config, "ca_cert_path", &field("consul.caCert"));
        set_config_string(&mut config, "client_cert_path", &field("consul.clientCert"));
        set_config_string(&mut config, "client_key_path", &field("consul.clientKey"));
        if let Some(object) = config.as_object_mut() {
            object.remove("driver_profile");
            object.remove("database");
        }
        apply_tunnel_fields(&mut config, dialog, cx);
        Ok((config, dialog.id.clone()))
    }

    fn connection_dialog_config_mongodb(
        dialog: &NewConnectionDialog,
        cx: &App,
    ) -> Result<(serde_json::Value, String), String> {
        let field = |key: &str| connection_field_value(dialog, key, cx);
        let mode = field("mongo.mode");
        let name = dialog_name(dialog, cx);
        let mut config = connection_base_config(dialog);
        config["id"] = json!(dialog.id);
        config["name"] = json!(name);
        config["db_type"] = json!("mongodb");
        config["save_password"] = json!(dialog.save_password);
        config["ssl"] = json!(dialog.ssl);
        if field("mongo.driver") == "legacy" {
            config["driver_profile"] = json!("mongodb-legacy");
        } else if let Some(object) = config.as_object_mut() {
            object.remove("driver_profile");
        }
        if mode == "url" {
            let url = field("mongo.url");
            if url.trim().is_empty() {
                return Err(tr("请填写 MongoDB URL").to_string());
            }
            config["connection_string"] = json!(url);
            if let Ok(parsed) = url::Url::parse(url.trim()) {
                if let Some(host) = parsed.host_str() {
                    config["host"] = json!(host);
                }
                if let Some(port) = parsed.port() {
                    config["port"] = json!(port);
                }
                let tls = parsed.scheme() == "mongodb+srv"
                    || parsed
                        .query_pairs()
                        .any(|(key, value)| key == "tls" && value != "false");
                config["ssl"] = json!(tls);
            }
            config["username"] = json!("");
            if let Some(object) = config.as_object_mut() {
                object.remove("password");
            }
            set_config_string(&mut config, "url_params", &field("mongo.urlParams"));
        } else {
            let host = dialog.host.read(cx).value().trim().to_string();
            if host.is_empty() {
                return Err(tr("请填写主机地址").to_string());
            }
            let port = dialog
                .port
                .read(cx)
                .value()
                .trim()
                .parse::<u16>()
                .map_err(|_| tr("端口必须是 0-65535 的数字").to_string())?;
            if port == 0 {
                return Err(tr("端口不能为 0").to_string());
            }
            config["host"] = json!(host);
            config["port"] = json!(port);
            let username = dialog.username.read(cx).value().trim().to_string();
            let password = dialog.password.read(cx).value().to_string();
            let database = dialog.database.read(cx).value().trim().to_string();
            config["username"] = json!(username);
            if dialog.editing_config.is_none() || !password.is_empty() {
                config["password"] = json!(password);
            }
            if database.is_empty() {
                if let Some(object) = config.as_object_mut() {
                    object.remove("database");
                }
            } else {
                config["database"] = json!(database);
            }
            if let Some(object) = config.as_object_mut() {
                object.remove("connection_string");
            }
            set_config_string(&mut config, "url_params", &field("mongo.urlParams"));
            let auth_db = field("mongo.authDb");
            merge_url_param(&mut config, "authSource", &auth_db);
            let mechanism = field("mongo.authMechanism");
            merge_url_param(
                &mut config,
                "authMechanism",
                if mechanism == "default" { "" } else { &mechanism },
            );
            merge_url_param(
                &mut config,
                "retryWrites",
                if field("mongo.retryWrites") == "true" { "true" } else { "false" },
            );
            merge_url_param(
                &mut config,
                "tlsAllowInvalidCertificates",
                if field("mongo.tlsAllowInvalid") == "true" { "true" } else { "" },
            );
            set_config_string(&mut config, "ca_cert_path", &field("mongo.caCert"));
        }
        apply_tunnel_fields(&mut config, dialog, cx);
        Ok((config, dialog.id.clone()))
    }

    fn connection_dialog_config_redis(
        dialog: &NewConnectionDialog,
        cx: &App,
    ) -> Result<(serde_json::Value, String), String> {
        let field = |key: &str| connection_field_value(dialog, key, cx);
        let host = dialog.host.read(cx).value().trim().to_string();
        if host.is_empty() {
            return Err(tr("请填写主机地址").to_string());
        }
        let port = dialog
            .port
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .map_err(|_| tr("端口必须是 0-65535 的数字").to_string())?;
        if port == 0 {
            return Err(tr("端口不能为 0").to_string());
        }
        let name = dialog_name(dialog, cx);
        let mut config = connection_base_config(dialog);
        config["id"] = json!(dialog.id);
        config["name"] = json!(name);
        config["db_type"] = json!("redis");
        config["host"] = json!(host);
        config["port"] = json!(port);
        config["username"] = json!(dialog.username.read(cx).value().trim().to_string());
        let password = dialog.password.read(cx).value().to_string();
        if dialog.editing_config.is_none() || !password.is_empty() {
            config["password"] = json!(password);
        }
        config["ssl"] = json!(dialog.ssl);
        config["save_password"] = json!(dialog.save_password);
        let database = dialog.database.read(cx).value().trim().to_string();
        if database.is_empty() {
            if let Some(object) = config.as_object_mut() {
                object.remove("database");
            }
        } else {
            config["database"] = json!(database);
        }
        let mode = field("redis.mode");
        config["redis_connection_mode"] = json!(if mode.is_empty() {
            "standalone".to_string()
        } else {
            mode.clone()
        });
        if mode == "sentinel" {
            config["redis_sentinel_nodes"] = json!(field("redis.sentinelNodes"));
            config["redis_sentinel_master"] = json!(field("redis.sentinelMaster"));
            config["redis_sentinel_username"] = json!(field("redis.sentinelUsername"));
            let sentinel_password = field("redis.sentinelPassword");
            let previous = dialog
                .editing_config
                .as_ref()
                .and_then(|config| config.get("redis_sentinel_password"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            if !sentinel_password.is_empty() {
                config["redis_sentinel_password"] = json!(sentinel_password);
            } else if dialog.editing_config.is_none() {
                config["redis_sentinel_password"] = json!(previous);
            }
            config["redis_sentinel_tls"] = json!(field("redis.sentinelTls") == "true");
        } else if mode == "cluster" {
            config["redis_cluster_nodes"] = json!(field("redis.clusterNodes"));
        }
        let separator = field("redis.keySeparator");
        config["redis_key_separator"] = json!(if separator.is_empty() { ":" } else { &separator });
        let filter = field("redis.keyFilter");
        if filter.is_empty() {
            if let Some(object) = config.as_object_mut() {
                object.remove("redis_key_filter");
            }
        } else {
            config["redis_key_filter"] = json!(filter);
        }
        let templates: Vec<String> = field("redis.keyTemplates")
            .lines()
            .flat_map(|line| line.split(','))
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        if templates.is_empty() {
            if let Some(object) = config.as_object_mut() {
                object.remove("redis_key_templates");
            }
        } else {
            config["redis_key_templates"] = json!(templates);
        }
        set_config_string(&mut config, "ca_cert_path", &field("tls.caCert"));
        set_config_string(&mut config, "client_cert_path", &field("tls.clientCert"));
        set_config_string(&mut config, "client_key_path", &field("tls.clientKey"));
        if let Some(object) = config.as_object_mut() {
            object.remove("driver_profile");
        }
        apply_tunnel_fields(&mut config, dialog, cx);
        Ok((config, dialog.id.clone()))
    }

    fn connection_dialog_config_nacos(
        dialog: &NewConnectionDialog,
        cx: &App,
    ) -> Result<(serde_json::Value, String), String> {
        let server = dialog.nacos_server.read(cx).value().trim().to_string();
        if server.is_empty() {
            return Err(tr("请填写服务地址").to_string());
        }
        let parsed = url::Url::parse(&server)
            .map_err(|_| tr("服务地址必须是有效的 URL").to_string())?;
        let host = parsed.host_str().unwrap_or_default().trim().to_string();
        if host.is_empty() {
            return Err(tr("服务地址必须是有效的 URL").to_string());
        }
        let port = parsed
            .port_or_known_default()
            .unwrap_or(8848);
        let username = dialog.nacos_username.read(cx).value().trim().to_string();
        let password = dialog.nacos_password.read(cx).value().to_string();
        let password_for_config = password.clone();
        if dialog.nacos_auth == "password" && username.is_empty() {
            return Err(tr("请填写用户名").to_string());
        }
        let name = dialog.name.read(cx).value().trim().to_string();
        let name = if name.is_empty() {
            trf("{} 连接", &[("", dialog.selected.label.to_string())])
        } else {
            name
        };
        let mut config = connection_base_config(dialog);
        let mut external = config
            .get("external_config")
            .cloned()
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| json!({}));
        external["implementation"] = json!(dialog.nacos_implementation);
        if dialog.nacos_implementation == "nacos" {
            external["versionMode"] = json!(dialog.nacos_version);
            if dialog.nacos_version == "v3" {
                external["apiPlane"] = json!(dialog.nacos_api_plane);
            } else if let Some(object) = external.as_object_mut() {
                object.remove("apiPlane");
            }
        } else if let Some(object) = external.as_object_mut() {
            object.remove("versionMode");
            object.remove("apiPlane");
        }
        external["serverAddr"] = json!(server);
        if dialog.nacos_auth == "password" {
            let previous = external
                .get("auth")
                .and_then(|auth| auth.get("password"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let password = if password.is_empty() { previous } else { password };
            external["auth"] = json!({
                "kind": "usernamePassword",
                "username": username,
                "password": password,
            });
        } else {
            external["auth"] = json!({ "kind": "none" });
        }
        // The advanced page's Nacos options: an empty context path means the
        // connection mode's default, so the key is dropped rather than stored
        // as an empty string the backend would have to reinterpret.
        let context_path = dialog.nacos_context_path.read(cx).value().trim().to_string();
        if context_path.is_empty() {
            if let Some(object) = external.as_object_mut() {
                object.remove("contextPath");
            }
        } else {
            external["contextPath"] = json!(context_path);
        }
        let page_size: u32 = dialog
            .nacos_page_size
            .read(cx)
            .value()
            .trim()
            .parse()
            .unwrap_or(20)
            .clamp(1, 500);
        external["pageSize"] = json!(page_size);
        external["metricsMode"] = json!(dialog.nacos_metrics_mode);
        if dialog.nacos_metrics_mode == "custom" {
            external["metricsUrl"] = json!(dialog.nacos_metrics_url.read(cx).value().trim());
        } else if let Some(object) = external.as_object_mut() {
            object.remove("metricsUrl");
        }
        external["tlsSkipVerify"] = json!(dialog.nacos_tls_skip_verify);
        // r-nacos keeps its console address and credentials beside the server
        // address; a Nacos implementation drops them so a type switch cannot
        // leave stale console settings behind.
        if dialog.nacos_implementation == "rnacos" {
            external["rnacosHistoryEnabled"] = json!(dialog.nacos_history_enabled);
            let console_addr = dialog.nacos_console_addr.read(cx).value().trim().to_string();
            if console_addr.is_empty() {
                if let Some(object) = external.as_object_mut() {
                    object.remove("rnacosConsoleAddr");
                    object.remove("rnacosConsoleAuth");
                }
            } else {
                external["rnacosConsoleAddr"] = json!(console_addr);
                let console_password =
                    dialog.nacos_console_password.read(cx).value().to_string();
                if dialog.nacos_console_auth == "usernamePassword" {
                    let previous = external
                        .get("rnacosConsoleAuth")
                        .and_then(|auth| auth.get("password"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let password = if console_password.is_empty() {
                        previous
                    } else {
                        console_password
                    };
                    external["rnacosConsoleAuth"] = json!({
                        "kind": "usernamePassword",
                        "username": dialog.nacos_console_username.read(cx).value().trim(),
                        "password": password,
                    });
                } else {
                    external["rnacosConsoleAuth"] = json!({ "kind": "inherit" });
                }
            }
        } else if let Some(object) = external.as_object_mut() {
            object.remove("rnacosConsoleAddr");
            object.remove("rnacosHistoryEnabled");
            object.remove("rnacosConsoleAuth");
        }
        config["id"] = json!(dialog.id);
        config["name"] = json!(name);
        config["db_type"] = json!("nacos");
        config["host"] = json!(host);
        config["port"] = json!(port);
        config["username"] = json!(username);
        config["ssl"] = json!(parsed.scheme() == "https");
        config["save_password"] = json!(dialog.save_password);
        config["external_config"] = external;
        if let Some(object) = config.as_object_mut() {
            object.remove("driver_profile");
            object.remove("database");
        }
        if dialog.editing_config.is_none() || !password_for_config.is_empty() {
            config["password"] = json!(password_for_config);
        }
        apply_tunnel_fields(&mut config, dialog, cx);
        Ok((config, dialog.id.clone()))
    }

    fn salesforce_params(
        dialog: &NewConnectionDialog,
        cx: &App,
    ) -> Result<omdb_core::salesforce_oauth::SfOauthParams, String> {
        use omdb_core::salesforce_oauth::SfLoginEnvironment;
        let environment = match connection_field_value(dialog, "salesforce.environment", cx).as_str()
        {
            "sandbox" => SfLoginEnvironment::Sandbox,
            "custom" => SfLoginEnvironment::Custom,
            _ => SfLoginEnvironment::Production,
        };
        let login_url = {
            let value = connection_field_value(dialog, "salesforce.loginUrl", cx);
            if environment == SfLoginEnvironment::Custom && !value.trim().is_empty() {
                Some(value.trim().to_string())
            } else {
                None
            }
        };
        let client_id = connection_field_value(dialog, "salesforce.clientId", cx)
            .trim()
            .to_string();
        if client_id.is_empty() {
            return Err(tr("请填写 Client ID").to_string());
        }
        let client_secret = {
            let value = connection_field_value(dialog, "salesforce.clientSecret", cx)
                .trim()
                .to_string();
            if value.is_empty() {
                None
            } else {
                Some(value)
            }
        };
        Ok(omdb_core::salesforce_oauth::SfOauthParams {
            environment,
            login_url,
            client_id,
            client_secret,
        })
    }

    fn apply_salesforce_token(
        &mut self,
        token: omdb_core::salesforce_oauth::SfTokenSet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let instance_url = token.instance_url.clone();
        if let Some(dialog) = self.connection_dialog.as_mut() {
            dialog.salesforce_access_token = token.access_token;
            if let Some(refresh_token) = token.refresh_token {
                dialog.salesforce_refresh_token = refresh_token;
            }
            dialog.salesforce_busy = false;
            dialog.salesforce_device_code = None;
            dialog.salesforce_user_code = None;
            dialog.salesforce_verification_uri = None;
            dialog.salesforce_status = Some(tr("Salesforce 授权成功").to_string());
            dialog.result = Some((true, tr("Salesforce 授权成功").to_string()));
            dialog.host.update(cx, |state, cx| {
                state.set_value(instance_url, window, cx);
            });
        }
        cx.notify();
    }

    fn salesforce_flow_failed(&mut self, error: String, cx: &mut Context<Self>) {
        if let Some(dialog) = self.connection_dialog.as_mut() {
            dialog.salesforce_busy = false;
            dialog.salesforce_status = Some(error.clone());
            dialog.result = Some((false, error));
        }
        cx.notify();
    }

    pub(crate) fn salesforce_authorize_browser(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.connection_dialog.as_ref() else {
            return;
        };
        if dialog.salesforce_busy {
            return;
        }
        let params = match Self::salesforce_params(dialog, cx) {
            Ok(params) => params,
            Err(error) => {
                self.salesforce_flow_failed(error, cx);
                return;
            }
        };
        if let Some(dialog) = self.connection_dialog.as_mut() {
            dialog.salesforce_busy = true;
            dialog.salesforce_status = Some(tr("正在打开浏览器…").to_string());
            dialog.result = None;
        }
        cx.notify();
        let opener: omdb_core::salesforce_oauth::SfBrowserOpener = std::sync::Arc::new(|url| {
            crate::ui::platform::open_external(url).map_err(|error| error.to_string())
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::backend::salesforce_authorize_browser(params, opener) })
                .await;
            let _ = weak.update_in(cx, |this, window, cx| match result {
                Ok(token) => this.apply_salesforce_token(token, window, cx),
                Err(error) => this.salesforce_flow_failed(error, cx),
            });
        })
        .detach();
    }

    pub(crate) fn salesforce_start_device(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.connection_dialog.as_ref() else {
            return;
        };
        if dialog.salesforce_busy {
            return;
        }
        let params = match Self::salesforce_params(dialog, cx) {
            Ok(params) => params,
            Err(error) => {
                self.salesforce_flow_failed(error, cx);
                return;
            }
        };
        if let Some(dialog) = self.connection_dialog.as_mut() {
            dialog.salesforce_busy = true;
            dialog.salesforce_status = Some(tr("正在获取设备码…").to_string());
            dialog.result = None;
        }
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::backend::salesforce_device_start(params) })
                .await;
            let _ = weak.update_in(cx, |this, window, cx| match result {
                Ok(auth) => {
                    if let Some(dialog) = this.connection_dialog.as_mut() {
                        dialog.salesforce_device_code = Some(auth.device_code);
                        dialog.salesforce_user_code = Some(auth.user_code.clone());
                        dialog.salesforce_verification_uri = Some(auth.verification_uri.clone());
                        dialog.salesforce_status = Some(trf(
                            "在 {} 输入设备码 {}，等待授权…",
                            &[
                                ("", auth.verification_uri),
                                ("", auth.user_code),
                            ],
                        ));
                    }
                    cx.notify();
                    this.salesforce_poll_device(window, cx);
                }
                Err(error) => this.salesforce_flow_failed(error, cx),
            });
        })
        .detach();
    }

    fn salesforce_poll_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.connection_dialog.as_ref() else {
            return;
        };
        let Some(device_code) = dialog.salesforce_device_code.clone() else {
            return;
        };
        let params = match Self::salesforce_params(dialog, cx) {
            Ok(params) => params,
            Err(error) => {
                self.salesforce_flow_failed(error, cx);
                return;
            }
        };
        if let Some(dialog) = self.connection_dialog.as_mut() {
            dialog.salesforce_busy = true;
            dialog.salesforce_status = Some(tr("等待设备授权…").to_string());
        }
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let mut interval_secs = 5;
            loop {
                let params = params.clone();
                let device_code = device_code.clone();
                let poll = cx
                    .background_executor()
                    .spawn(async move {
                        crate::backend::salesforce_device_poll(params, device_code, interval_secs)
                    })
                    .await;
                match poll {
                    Ok(omdb_core::salesforce_oauth::SfDevicePoll::Pending {
                        interval_secs: next,
                    }) => {
                        interval_secs = next.max(1);
                        let alive = weak
                            .update_in(cx, |this, _window, cx| {
                                if let Some(dialog) = this.connection_dialog.as_mut() {
                                    dialog.salesforce_status = Some(trf(
                                        "等待设备授权…（{} 秒后重试）",
                                        &[("", interval_secs.to_string())],
                                    ));
                                }
                                cx.notify();
                            })
                            .is_ok();
                        if !alive {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_secs(interval_secs))
                            .await;
                    }
                    Ok(omdb_core::salesforce_oauth::SfDevicePoll::Success { token }) => {
                        let _ = weak.update_in(cx, |this, window, cx| {
                            this.apply_salesforce_token(token, window, cx)
                        });
                        break;
                    }
                    Ok(omdb_core::salesforce_oauth::SfDevicePoll::Expired) => {
                        let _ = weak.update_in(cx, |this, _window, cx| {
                            this.salesforce_flow_failed(tr("设备码已过期").to_string(), cx)
                        });
                        break;
                    }
                    Ok(omdb_core::salesforce_oauth::SfDevicePoll::Denied { reason }) => {
                        let message = reason.unwrap_or_else(|| tr("设备授权被拒绝").to_string());
                        let _ = weak.update_in(cx, |this, _window, cx| {
                            this.salesforce_flow_failed(message, cx)
                        });
                        break;
                    }
                    Err(error) => {
                        let _ = weak.update_in(cx, |this, _window, cx| {
                            this.salesforce_flow_failed(error, cx)
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    pub(crate) fn salesforce_password_login(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.connection_dialog.as_ref() else {
            return;
        };
        if dialog.salesforce_busy {
            return;
        }
        let params = match Self::salesforce_params(dialog, cx) {
            Ok(params) => params,
            Err(error) => {
                self.salesforce_flow_failed(error, cx);
                return;
            }
        };
        let username = connection_field_value(dialog, "salesforce.username", cx)
            .trim()
            .to_string();
        let password = connection_field_value(dialog, "salesforce.password", cx);
        if username.is_empty() {
            self.salesforce_flow_failed(tr("请填写用户名").to_string(), cx);
            return;
        }
        if password.is_empty() {
            self.salesforce_flow_failed(tr("请填写密码").to_string(), cx);
            return;
        }
        if let Some(dialog) = self.connection_dialog.as_mut() {
            dialog.salesforce_busy = true;
            dialog.salesforce_status = Some(tr("正在登录 Salesforce…").to_string());
            dialog.result = None;
        }
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    crate::backend::salesforce_password_grant(params, username, password)
                })
                .await;
            let _ = weak.update_in(cx, |this, window, cx| match result {
                Ok(token) => this.apply_salesforce_token(token, window, cx),
                Err(error) => this.salesforce_flow_failed(error, cx),
            });
        })
        .detach();
    }

    pub(crate) fn test_connection_dialog(&mut self, cx: &mut Context<Self>) {
        if self
            .connection_dialog
            .as_ref()
            .and_then(|dialog| dialog.busy)
            .is_some()
        {
            return;
        }
        let config = match self.connection_dialog_config(cx) {
            Ok((config, _)) => config,
            Err(message) => {
                if let Some(dialog) = self.connection_dialog.as_mut() {
                    dialog.result = Some((false, message));
                }
                cx.notify();
                return;
            }
        };
        if let Some(dialog) = self.connection_dialog.as_mut() {
            dialog.busy = Some(ConnectionDialogBusy::Test);
            dialog.result = None;
            dialog.driver_install_error = None;
        }
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { test_connection_config(&config) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(dialog) = this.connection_dialog.as_mut() {
                    dialog.busy = None;
                    dialog.result = Some(match result {
                        Ok(message) => (
                            true,
                            if message.trim().is_empty() {
                                tr("连接成功").to_string()
                            } else {
                                message
                            },
                        ),
                        Err(message) => (false, message),
                    });
                    dialog.driver_install_error = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Installs the managed driver named by the failed test result, so a
    /// missing driver does not require a detour through the Driver Manager.
    pub(crate) fn install_missing_driver(&mut self, cx: &mut Context<Self>) {
        let driver_key = {
            let Some(dialog) = self.connection_dialog.as_ref() else {
                return;
            };
            if dialog.busy.is_some() {
                return;
            }
            let Some((false, message)) = dialog.result.as_ref() else {
                return;
            };
            let Some(driver_key) = connection_form::missing_driver_key(message) else {
                return;
            };
            driver_key
        };
        if let Some(dialog) = self.connection_dialog.as_mut() {
            dialog.busy = Some(ConnectionDialogBusy::InstallDriver);
            dialog.driver_install_error = None;
        }
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::install_agent_driver(driver_key) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(dialog) = this.connection_dialog.as_mut() {
                    dialog.busy = None;
                    match result {
                        Ok(()) => {
                            dialog.driver_install_error = None;
                            dialog.result =
                                Some((true, tr("驱动已安装，请重新测试连接").to_string()));
                        }
                        Err(error) => {
                            dialog.driver_install_error = Some(error);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn save_connection_dialog(&mut self, cx: &mut Context<Self>) {
        if self
            .connection_dialog
            .as_ref()
            .and_then(|dialog| dialog.busy)
            .is_some()
        {
            return;
        }
        let config = match self.connection_dialog_config(cx) {
            Ok((config, _)) => config,
            Err(message) => {
                if let Some(dialog) = self.connection_dialog.as_mut() {
                    dialog.result = Some((false, message));
                }
                cx.notify();
                return;
            }
        };
        if let Some(dialog) = self.connection_dialog.as_mut() {
            dialog.busy = Some(ConnectionDialogBusy::Save);
            dialog.result = None;
            dialog.driver_install_error = None;
        }
        cx.notify();
        let config_id = config["id"].as_str().unwrap_or_default().to_string();
        let task = cx
            .background_executor()
            .spawn(async move { save_connection_config(&config) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(()) => {
                    this.close_connection_dialog(cx);
                    this.active_profiles.remove(&config_id);
                    this.persist_sidebar_layout(cx);
                    this.reload(cx);
                    if let Some(folder_id) = this.new_connection_folder.take() {
                        this.move_connection_to_folder(&config_id, Some(&folder_id), cx);
                    }
                    this.show_notice(tr("连接已保存"), cx);
                }
                Err(message) => {
                    if let Some(dialog) = this.connection_dialog.as_mut() {
                        dialog.busy = None;
                        dialog.result = Some((false, message));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn toggle_database(
        &mut self,
        connection_id: &str,
        database: &str,
        cx: &mut Context<Self>,
    ) {
        let key = format!("{connection_id}|{database}");
        if self.open_databases.remove(&key) {
            cx.notify();
            return;
        }
        let needs_tables = !self.tables.contains_key(&key);
        self.open_databases.insert(key.clone());
        if !needs_tables {
            cx.notify();
            return;
        }
        let Some(connection) = self
            .connections
            .iter()
            .find(|item| item.id == connection_id)
        else {
            return;
        };
        let fetch_connection = connection.clone();
        let fetch_id = connection_id.to_string();
        let fetch_database = database.to_string();
        let size_id = fetch_id.clone();
        let size_db = fetch_database.clone();
        let apply_key = key.clone();
        let schema_key = key.clone();
        let task = crate::api::spawn(cx, move || {
            let schemas = if fetch_connection
                .default_schema
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                None
            } else {
                fetch_schemas(&fetch_id, &fetch_database)
                    .ok()
                    .map(|list| order_schemas_with_preferred(&fetch_connection, list))
            };
            let schema = schemas
                .as_deref()
                .and_then(|list| pick_preferred_schema(&fetch_connection, list))
                .or_else(|| {
                    fetch_connection
                        .default_schema
                        .clone()
                        .filter(|value| !value.trim().is_empty())
                })
                .unwrap_or_else(|| fetch_database.clone());
            fetch_tables(&fetch_id, &fetch_database, &schema)
                .map(|tables| (schemas, tables))
        });
        crate::api::after(cx, task, move |this, cx, result| {
            match result {
                Ok((schemas, list)) => {
                    if let Some(ordered_schemas) = schemas {
                        this.schemas.insert(schema_key, ordered_schemas);
                    }
                    this.database_has_tables
                        .insert(apply_key.clone(), !list.is_empty());
                    this.tables.insert(apply_key, list);
                    this.error = None;
                }
                Err(message) => this.error = Some(message),
            }
            this.load_table_sizes(&size_id, &size_db, cx);
            cx.notify();
        });
        cx.notify();
    }

    /// Reveal the active table in the tree: expand its connection and database,
    /// load anything missing, then scroll the row into view. No active table
    /// means no-op.
    pub(crate) fn locate_active_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_query {
            return;
        }
        let Some(tab) = self.active.and_then(|index| self.tabs.get(index)).cloned() else {
            return;
        };
        self.locate_table(tab, window, cx);
    }

    /// Reveal one table tab in the tree: expand its folder, connection and
    /// database, load anything missing, select the row and scroll it into
    /// view. The search field stays untouched; locating is navigation, not a
    /// filter.
    pub(crate) fn locate_table(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        // Locating reveals the full tree, so drop an active filter first.
        if self.search_open || !self.filter.is_empty() {
            self.search
                .update(cx, |state, cx| state.set_value("", window, cx));
            self.filter.clear();
            self.search_open = false;
        }

        // The pane has to be on screen, and the row has to be marked, or the
        // reveal scrolls to a table the user cannot pick out of the tree.
        self.set_sidebar_open(true, window, cx);
        self.selected = Some(TreeSelection::Table(
            tab.connection_id.clone(),
            tab.database.clone(),
            tab.table.clone(),
        ));

        let need_databases = !self.databases.contains_key(&tab.connection_id);
        self.open_connections.insert(tab.connection_id.clone());
        if let Some(folder) = self
            .folders
            .iter()
            .find(|folder| folder.connections.contains(&tab.connection_id))
        {
            self.open_folders.insert(folder.id.clone());
        }

        let key = format!("{}|{}", tab.connection_id, tab.database);
        let need_tables = !self.tables.contains_key(&key);
        self.open_databases.insert(key.clone());
        if !need_databases && !need_tables {
            if let Some(index) = self.tree_index_of_table(&tab) {
                self.center_tree_row(index, cx);
            }
            cx.notify();
            return;
        }
        let default_schema = self
            .connections
            .iter()
            .find(|item| item.id == tab.connection_id)
            .and_then(|connection| connection.default_schema.clone());
        let fetch_tab = tab.clone();
        let task = crate::api::spawn(cx, move || {
            let databases = if need_databases {
                Some(fetch_databases(&fetch_tab.connection_id))
            } else {
                None
            };
            let schema = default_schema
                .or_else(|| {
                    if need_tables {
                        fetch_schemas(&fetch_tab.connection_id, &fetch_tab.database)
                            .ok()
                            .and_then(|list| list.into_iter().next())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| fetch_tab.database.clone());
            let tables = if need_tables {
                Some(fetch_tables(
                    &fetch_tab.connection_id,
                    &fetch_tab.database,
                    &schema,
                ))
            } else {
                None
            };
            Ok::<_, String>((databases, tables))
        });
        crate::api::after(cx, task, move |this, cx, result| {
            if let Ok((databases, tables)) = result {
                if let Some(Ok(list)) = databases {
                    this.databases.insert(tab.connection_id.clone(), list);
                }
                if let Some(Ok(list)) = tables {
                    this.tables.insert(key.clone(), list);
                }
            }
            if let Some(index) = this.tree_index_of_table(&tab) {
                this.center_tree_row(index, cx);
            }
            cx.notify();
        });
    }

    /// Put one flat tree row in the middle of the sidebar viewport. The
    /// reveal may have just expanded a branch or dropped a filter, so the
    /// task runs twice: the first pass can still see the previous row list,
    /// the second pass sees the target in its final place. The desired offset
    /// is computed in content coordinates, which makes a repeated pass
    /// idempotent rather than scrolling twice.
    fn center_tree_row(&self, index: usize, cx: &mut Context<Self>) {
        let handle = self.tree_scroll.clone();
        cx.spawn(async move |weak, cx| {
            for _ in 0..3 {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let _ = weak.update(cx, |_this, cx| {
                    let viewport = handle.bounds();
                    let viewport_height = f32::from(viewport.size.height);
                    let Some(row) = handle.bounds_for_item(index) else {
                        return;
                    };
                    if viewport_height <= 0. {
                        return;
                    }
                    let row_height = f32::from(row.size.height);
                    let content_top = f32::from(row.top()) - f32::from(viewport.top());
                    let max = f32::from(handle.max_offset().y).max(0.);
                    let y = (viewport_height / 2. - row_height / 2. - content_top)
                        .clamp(-max, 0.);
                    let offset = handle.offset();
                    if (f32::from(offset.y) - y).abs() < 0.5 {
                        return;
                    }
                    handle.set_offset(gpui_kit::point(offset.x, px(y)));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Flat index of a table row among the tree's direct children, mirroring the
    /// row order built in `tree`.
    pub(crate) fn tree_index_of_table(&self, tab: &Tab) -> Option<usize> {
        let mut index = 0usize;
        let mut placed = HashSet::new();
        let mut target_index = None;
        for folder in &self.folders {
            index += 1; // folder header
            if !self.open_folders.contains(&folder.id) {
                placed.extend(folder.connections.iter().cloned());
                continue;
            }
            for connection_id in &folder.connections {
                if !placed.insert(connection_id.clone()) {
                    continue;
                }
                let Some(connection) = self
                    .connections
                    .iter()
                    .find(|connection| &connection.id == connection_id)
                else {
                    continue;
                };
                if let Some(found) = self.tree_table_offset(connection, tab, index) {
                    target_index = Some(found);
                }
                index += self.tree_connection_height(connection);
            }
        }
        if target_index.is_some() {
            return target_index;
        }
        for connection in &self.connections {
            if placed.contains(&connection.id) {
                continue;
            }
            if let Some(found) = self.tree_table_offset(connection, tab, index) {
                target_index = Some(found);
            }
            index += self.tree_connection_height(connection);
        }
        target_index
    }

    /// Flat index of a database row among the tree's direct children, the
    /// database-tab counterpart of [`Self::tree_index_of_table`].
    pub(crate) fn tree_index_of_database(
        &self,
        connection_id: &str,
        database: &str,
    ) -> Option<usize> {
        let mut index = 0usize;
        let mut placed = HashSet::new();
        let mut target_index = None;
        for folder in &self.folders {
            index += 1; // folder header
            if !self.open_folders.contains(&folder.id) {
                placed.extend(folder.connections.iter().cloned());
                continue;
            }
            for id in &folder.connections {
                if !placed.insert(id.clone()) {
                    continue;
                }
                let Some(connection) = self
                    .connections
                    .iter()
                    .find(|connection| &connection.id == id)
                else {
                    continue;
                };
                if let Some(found) =
                    self.tree_database_offset(connection, connection_id, database, index)
                {
                    target_index = Some(found);
                }
                index += self.tree_connection_height(connection);
            }
        }
        if target_index.is_some() {
            return target_index;
        }
        for connection in &self.connections {
            if placed.contains(&connection.id) {
                continue;
            }
            if let Some(found) =
                self.tree_database_offset(connection, connection_id, database, index)
            {
                target_index = Some(found);
            }
            index += self.tree_connection_height(connection);
        }
        target_index
    }

    fn tree_database_offset(
        &self,
        connection: &Connection,
        connection_id: &str,
        database: &str,
        start: usize,
    ) -> Option<usize> {
        if connection.id != connection_id || !self.open_connections.contains(&connection.id) {
            return None;
        }
        let mut index = start + 1;
        for name in self
            .databases
            .get(&connection.id)
            .cloned()
            .unwrap_or_default()
        {
            let key = format!("{}|{}", connection.id, name);
            if !self.show_empty_databases && self.database_has_tables.get(&key) == Some(&false) {
                continue;
            }
            if name == database {
                return Some(index);
            }
            index += 1;
            if self.open_databases.contains(&key) {
                index += self.tables.get(&key).map_or(0, Vec::len);
            }
        }
        None
    }

    fn tree_connection_height(&self, connection: &Connection) -> usize {
        let mut height = 1;
        if !self.open_connections.contains(&connection.id) {
            return height;
        }
        for database in self
            .databases
            .get(&connection.id)
            .cloned()
            .unwrap_or_default()
        {
            let key = format!("{}|{}", connection.id, database);
            if !self.show_empty_databases && self.database_has_tables.get(&key) == Some(&false) {
                continue;
            }
            height += 1;
            if self.open_databases.contains(&key) {
                height += self.tables.get(&key).map_or(0, Vec::len);
            }
        }
        height
    }

    fn tree_table_offset(&self, connection: &Connection, tab: &Tab, start: usize) -> Option<usize> {
        if connection.id != tab.connection_id || !self.open_connections.contains(&connection.id) {
            return None;
        }
        let mut index = start + 1;
        for database in self
            .databases
            .get(&connection.id)
            .cloned()
            .unwrap_or_default()
        {
            let key = format!("{}|{}", connection.id, database);
            if !self.show_empty_databases && self.database_has_tables.get(&key) == Some(&false) {
                continue;
            }
            if database == tab.database {
                if !self.open_databases.contains(&key) {
                    return None;
                }
                return self
                    .tables
                    .get(&key)?
                    .iter()
                    .position(|name| name == &tab.table)
                    .map(|position| index + 1 + position);
            }
            index += 1;
            if self.open_databases.contains(&key) {
                index += self.tables.get(&key).map_or(0, Vec::len);
            }
        }
        None
    }

    pub(crate) fn open_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|item| item.id == connection_id)
            .cloned()
        else {
            return;
        };
        let schema = self.database_schema(&connection, database);
        let key = format!("{connection_id}|{database}|{table}");
        // Record the surface that is leaving the screen before the active
        // index moves to the table being opened.
        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            index
        } else {
            self.tabs.push(Tab {
                kind: TabKind::Table,
                key: key.clone(),
                title: table.to_string(),
                connection_id: connection_id.to_string(),
                database: database.to_string(),
                schema,
                table: table.to_string(),
            });
            self.tabs.len() - 1
        };
        self.tab_scroll.scroll_to_item(tab_index);
        // A table opens its own page. Without this the query page stays on
        // screen while the table's rows load into the shared result grid, so
        // the table appeared inside the query's results.
        self.cancel_running_query();
        self.show_query = false;
        self.close_query_menus();
        // Opening data is the common path; the inspector is opt-in. Explicit
        // actions such as Design Table still call open_props afterwards.
        self.hide_props_now(cx);
        self.show_table_at(tab_index, window, cx);
        self.sync_props_if_open(window, cx);
    }

    /// Open (or focus) the object-list tab for one database. Double-clicking a
    /// database in the sidebar lands here; the tab lists its tables in a table
    /// view instead of opening a single table's rows.
    pub(crate) fn open_database_objects(
        &mut self,
        connection_id: &str,
        database: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|item| item.id == connection_id)
            .cloned()
        else {
            return;
        };
        let schema = self.database_schema(&connection, database);
        self.open_databases
            .insert(format!("{connection_id}|{database}"));
        let key = format!("objects|{connection_id}|{database}");
        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            index
        } else {
            self.tabs.push(Tab {
                kind: TabKind::Database,
                key: key.clone(),
                title: database.to_string(),
                connection_id: connection_id.to_string(),
                database: database.to_string(),
                schema,
                table: String::new(),
            });
            self.tabs.len() - 1
        };
        self.cancel_running_query();
        self.show_query = false;
        self.active = Some(tab_index);
        self.tab_scroll.scroll_to_item(tab_index);
        self.close_query_menus();
        self.load_database_objects(&key, &connection, database, cx);
        cx.notify();
    }

    fn load_database_objects(
        &mut self,
        key: &str,
        connection: &Connection,
        database: &str,
        cx: &mut Context<Self>,
    ) {
        if self
            .database_objects
            .get(key)
            .is_some_and(|state| state.loaded)
        {
            return;
        }
        let schema = self
            .tabs
            .iter()
            .find(|tab| tab.key == key)
            .map(|tab| tab.schema.clone())
            .unwrap_or_else(|| self.database_schema(connection, database));
        self.database_objects.insert(
            key.to_string(),
            DatabaseObjects {
                loaded: false,
                error: None,
                rows: Vec::new(),
            },
        );
        let fetch_connection = connection.clone();
        let fetch_database = database.to_string();
        let apply_key = key.to_string();
        let task = crate::api::spawn(cx, move || {
            fetch_database_objects(&fetch_connection, &fetch_database, &schema)
        });
        crate::api::after(cx, task, move |this, cx, result| {
            let state = match result {
                Ok(rows) => DatabaseObjects {
                    loaded: true,
                    error: None,
                    rows,
                },
                Err(message) => DatabaseObjects {
                    loaded: true,
                    error: Some(message),
                    rows: Vec::new(),
                },
            };
            this.database_objects.insert(apply_key, state);
            cx.notify();
        });
    }

    /// Resolve the schema a database uses on its connection.
    pub(crate) fn database_schema(&self, connection: &Connection, database: &str) -> String {
        connection
            .default_schema
            .clone()
            .or_else(|| {
                self.schemas
                    .get(&format!("{}|{}", connection.id, database))
                    .and_then(|list| list.first().cloned())
            })
            .unwrap_or_else(|| database.to_string())
    }

    /// Close a database node: collapse it and close the tabs that belong to it.
    pub(crate) fn close_database(
        &mut self,
        connection_id: &str,
        database: &str,
        cx: &mut Context<Self>,
    ) {
        let key = format!("{connection_id}|{database}");
        self.open_databases.remove(&key);
        let active_key = self
            .active
            .and_then(|index| self.tabs.get(index))
            .map(|tab| tab.key.clone());
        let before = self.tabs.len();
        self.tabs
            .retain(|tab| !(tab.connection_id == connection_id && tab.database == database));
        if self.tabs.len() != before {
            self.active = active_key
                .as_ref()
                .and_then(|key| self.tabs.iter().position(|tab| tab.key == *key));
            if self.active.is_none() {
                self.grid = None;
                self.columns.clear();
                self.rows.clear();
            }
        }
        cx.notify();
    }

    /// "Edit database": open a query scoped to the database with an ALTER
    /// template the user can adjust and run.
    pub(crate) fn edit_database(
        &mut self,
        connection_id: &str,
        database: &str,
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
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let sql = if has_mysql_table_stats(&connection.db_type) {
            format!(
                "ALTER DATABASE {} CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci;\n",
                connection.quote(database)
            )
        } else {
            String::new()
        };
        self.open_query_for_database(connection_id, database, tr("编辑数据库"), &sql, window, cx);
    }

    pub(crate) fn open_query_for_database(
        &mut self,
        connection_id: &str,
        database: &str,
        title: &str,
        sql: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_running_query();
        self.hide_props_now(cx);
        self.close_query_menus();
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            return;
        };
        let schema = self.database_schema(&connection, database);
        self.push_query(
            connection.id,
            database.to_string(),
            schema,
            title,
            sql,
            window,
            cx,
        );
    }

    pub(crate) fn open_command_line_for_database(
        &mut self,
        connection_id: &str,
        database: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_query_for_database(connection_id, database, tr("命令行"), "", window, cx);
    }

    /// Pick a .sql file and open it in a query tab scoped to the database.
    pub(crate) fn run_sql_file_dialog(
        &mut self,
        connection_id: &str,
        database: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("运行 SQL 文件").into()),
        });
        let connection_id = connection_id.to_string();
        let database = database.to_string();
        cx.spawn_in(window, async move |weak, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(_) | Err(_) => return,
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            let sql = match std::fs::read_to_string(&path) {
                Ok(sql) => sql,
                Err(error) => {
                    let _ = weak.update(cx, |this, cx| {
                        this.show_notice(&trf("读取 SQL 文件失败: {error}", &[("error", error.to_string())]), cx)
                    });
                    return;
                }
            };
            let title = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or(tr("SQL 文件"))
                .to_string();
            let path_for_tab = path.clone();
            let sql_for_tab = sql.clone();
            let _ = weak.update_in(cx, |this, window, cx| {
                this.open_query_for_database(&connection_id, &database, &title, &sql, window, cx);
                if let Some(query) = this
                    .active_query
                    .and_then(|index| this.queries.get_mut(index))
                {
                    query.title = title;
                    query.file_path = Some(path_for_tab);
                    query.saved_sql = sql_for_tab;
                }
                this.show_notice(tr("SQL 文件已打开，运行即可执行"), cx);
            });
        })
        .detach();
    }

    /// Dump the database's tables (structure, optionally data) to a .sql file.
    pub(crate) fn dump_database(
        &mut self,
        connection_id: &str,
        database: &str,
        with_data: bool,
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
        let schema = self.database_schema(&connection, database);
        let file_name = format!("{}.sql", safe_export_stem(database));
        let receiver = cx.prompt_for_new_path(&export_directory(), Some(&file_name));
        let database = database.to_string();
        let task_database = database.clone();
        cx.spawn(async move |weak, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(path))) => path,
                Ok(_) | Err(_) => return,
            };
            let task = cx.background_executor().spawn(async move {
                let result = dump_database_sql(&connection, &task_database, &schema, with_data)?;
                std::fs::write(&path, result.sql.as_bytes()).map_err(|error| error.to_string())?;
                Ok::<DumpResult, String>(result)
            });
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(result) if result.truncated_tables.is_empty() => {
                    this.show_notice(&trf("已转储数据库「{database}」", &[("database", database.to_string())]), cx)
                }
                Ok(result) => this.show_notice(
                    &trf(
                        "已转储数据库「{database}」，但以下表的数据已截断至 {limit} 行：{tables}",
                        &[
                            ("database", database.to_string()),
                            ("limit", DUMP_ROW_LIMIT.to_string()),
                            ("tables", result.truncated_tables.join("、")),
                        ],
                    ),
                    cx,
                ),
                Err(error) => this.show_notice(&trf("转储失败: {error}", &[("error", error.to_string())]), cx),
            });
        })
        .detach();
    }

    /// Open an information_schema query that renders a data dictionary for the
    /// database (MySQL-family servers).
    pub(crate) fn open_data_dictionary(
        &mut self,
        connection_id: &str,
        database: &str,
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
        if !has_mysql_table_stats(&connection.db_type) {
            self.show_notice(tr("当前数据库类型暂不支持数据字典"), cx);
            return;
        }
        let escaped = database.replace('\'', "''");
        let (table_name, table_comment, column, kind, nullable, default_value, comment) = (
            tr("表名"),
            tr("表注释"),
            tr("字段"),
            tr("类型"),
            tr("可空"),
            tr("默认值"),
            tr("注释"),
        );
        let sql = format!(
            "SELECT t.TABLE_NAME AS `{table_name}`, t.TABLE_COMMENT AS `{table_comment}`,\n\
             \x20      c.COLUMN_NAME AS `{column}`, c.COLUMN_TYPE AS `{kind}`,\n\
             \x20      c.IS_NULLABLE AS `{nullable}`, c.COLUMN_DEFAULT AS `{default_value}`,\n\
             \x20      c.COLUMN_COMMENT AS `{comment}`\n\
             FROM information_schema.TABLES t\n\
             JOIN information_schema.COLUMNS c\n\
             \x20 ON c.TABLE_SCHEMA = t.TABLE_SCHEMA AND c.TABLE_NAME = t.TABLE_NAME\n\
             WHERE t.TABLE_SCHEMA = '{escaped}' AND t.TABLE_TYPE = 'BASE TABLE'\n\
             ORDER BY t.TABLE_NAME, c.ORDINAL_POSITION;"
        );
        self.open_query_for_database(connection_id, database, tr("数据字典"), &sql, window, cx);
    }

    /// Re-fetch this database's tables and object list.
    pub(crate) fn refresh_database(
        &mut self,
        connection_id: &str,
        database: &str,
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
        let key = format!("{connection_id}|{database}");
        let object_key = format!("objects|{connection_id}|{database}");
        self.tables.remove(&key);
        self.database_has_tables.remove(&key);
        self.database_objects.remove(&object_key);
        let schema = self.database_schema(&connection, database);
        if self.open_databases.contains(&key) {
            let fetch_connection = connection.clone();
            let fetch_id = connection_id.to_string();
            let fetch_database = database.to_string();
            let apply_key = key.clone();
            let apply_id = connection_id.to_string();
            let apply_database = database.to_string();
            let task = crate::api::spawn(cx, move || {
                let schemas = fetch_schemas(&fetch_id, &fetch_database)
                    .ok()
                    .map(|list| order_schemas_with_preferred(&fetch_connection, list));
                let active_schema = schemas
                    .as_deref()
                    .and_then(|list| pick_preferred_schema(&fetch_connection, list))
                    .unwrap_or(schema);
                let tables = fetch_tables(&fetch_id, &fetch_database, &active_schema);
                let objects =
                    fetch_database_objects(&fetch_connection, &fetch_database, &active_schema);
                (schemas, tables, objects)
            });
            crate::api::after(cx, task, move |this, cx, (schemas, tables, objects)| {
                if let Some(list) = schemas {
                    this.schemas
                        .insert(format!("{apply_id}|{apply_database}"), list);
                }
                if let Ok(list) = tables {
                    this.database_has_tables
                        .insert(apply_key.clone(), !list.is_empty());
                    this.tables.insert(apply_key, list);
                }
                let (object_error, rows) = match objects {
                    Ok(rows) => (None, rows),
                    Err(message) => (Some(message), Vec::new()),
                };
                this.database_objects.insert(
                    object_key,
                    DatabaseObjects {
                        loaded: true,
                        error: object_error,
                        rows,
                    },
                );
                this.reload(cx);
                this.show_notice(tr("已刷新数据库"), cx);
            });
            return;
        }
        self.reload(cx);
        self.show_notice(tr("已刷新数据库"), cx);
    }

    /// Close every tab that shows the given table.
    pub(crate) fn close_table_tabs(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        cx: &mut Context<Self>,
    ) {
        let active_key = self
            .active
            .and_then(|index| self.tabs.get(index))
            .map(|tab| tab.key.clone());
        let before = self.tabs.len();
        self.tabs.retain(|tab| {
            !(tab.connection_id == connection_id && tab.database == database && tab.table == table)
        });
        if self.tabs.len() != before {
            let kept: HashSet<String> = self.tabs.iter().map(|tab| tab.key.clone()).collect();
            self.table_results.retain(|key, _| kept.contains(key));
            self.table_designer_tabs.retain(|key, _| kept.contains(key));
            self.active = active_key
                .as_ref()
                .and_then(|key| self.tabs.iter().position(|tab| tab.key == *key));
            if self.active.is_none() {
                self.grid = None;
                self.columns.clear();
                self.rows.clear();
            }
        }
        cx.notify();
    }

    /// After CLEAR/TRUNCATE, reload the active matching table tab and drop the
    /// saved state of background matching tabs without touching any unrelated
    /// active surface.
    fn refresh_table_tabs_after_clear(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (active_reload, background_keys) = table_tab_refresh_targets(
            &self.tabs,
            connection_id,
            database,
            table,
            self.active,
            self.show_query,
        );
        for key in background_keys {
            self.table_results.remove(&key);
        }
        if let Some(index) = active_reload {
            if let Some(key) = self.tabs.get(index).map(|tab| tab.key.clone()) {
                self.table_results.remove(&key);
            }
            self.pending_edits.clear();
            self.new_rows.clear();
            self.new_row_staged.clear();
            self.pending_deletes.clear();
            self.sync_flags(cx);
            self.load_active(window, cx);
        }
    }

    pub(crate) fn open_table_with_profile(
        &mut self,
        connection_id: &str,
        profile_id: &str,
        database: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_connection_profile(connection_id, profile_id, cx);
        self.open_table(connection_id, database, table, window, cx);
    }

    pub(crate) fn design_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_design_table_tab(connection_id, database, table, window, cx);
    }

    pub(crate) fn copy_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        with_data: bool,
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
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let schema = self.database_schema(&connection, database);
        let new_name = format!("{table}_copy");
        let Some(plan) = crate::dialect_ops::copy_table_plan(
            &connection.db_type,
            &schema,
            table,
            &new_name,
            with_data,
        ) else {
            self.show_notice(tr("当前数据库类型不支持复制表"), cx);
            return;
        };
        let call_id = connection_id.to_string();
        let call_database = database.to_string();
        let task_database = database.to_string();
        let task_new_name = new_name.clone();
        let task = crate::api::spawn(cx, move || {
            run_sql(&connection, &task_database, &schema, &plan.create_sql, 0, None)?;
            let Some(copy) = plan.copy_data_sql else {
                return Ok::<_, String>(());
            };
            if let Err(error) = run_sql(&connection, &task_database, &schema, &copy, 0, None) {
                // Best-effort cleanup: a two-step copy that created the table
                // but failed to copy data must not leave a half-built copy
                // silently behind. Report exactly what happened.
                let cleanup = plan.cleanup_drop_sql.as_deref().map(|drop_sql| {
                    run_sql(&connection, &task_database, &schema, drop_sql, 0, None).is_ok()
                });
                return Err(match cleanup {
                    Some(true) => trf(
                        "复制数据失败，已删除新建的空表「{new_name}」: {error}",
                        &[("new_name", task_new_name.clone()), ("error", error.clone())],
                    ),
                    Some(false) => trf(
                        "复制数据失败，且清理新建表「{new_name}」失败，可能残留空表或部分数据表: {error}",
                        &[("new_name", task_new_name.clone()), ("error", error.clone())],
                    ),
                    None => trf(
                        "复制数据失败: {error}",
                        &[("error", error.clone())],
                    ),
                });
            }
            Ok::<_, String>(())
        });
        let loses_secondary = plan.loses_secondary_objects;
        crate::api::after(cx, task, move |this, cx, result| match result {
            Ok(()) => {
                this.refresh_database(&call_id, &call_database, cx);
                if loses_secondary {
                    this.show_notice(
                        &trf(
                            "已复制为「{new_name}」。注意：该数据库的 AS SELECT 复制仅包含列与数据，不包含索引、约束或触发器。",
                            &[("new_name", new_name.clone())],
                        ),
                        cx,
                    );
                } else {
                    this.show_notice(&trf("已复制为「{new_name}」", &[("new_name", new_name.clone())]), cx);
                }
            }
            Err(message) => this.show_notice(&trf("复制表失败: {message}", &[("message", message.clone())]), cx),
        });
    }

    pub(crate) fn clear_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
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
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let schema = self.database_schema(&connection, database);
        let sql = format!("DELETE FROM {}", connection.quote(table));
        let call_id = connection_id.to_string();
        let call_database = database.to_string();
        let call_table = table.to_string();
        let task_connection = connection.clone();
        let task_database = database.to_string();
        let task_schema = schema.clone();
        let task = crate::api::spawn(cx, move || {
            run_sql(
                &task_connection,
                &task_database,
                &task_schema,
                &sql,
                0,
                None,
            )
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| match result {
                Ok(_) => {
                    this.refresh_table_tabs_after_clear(
                        &call_id,
                        &call_database,
                        &call_table,
                        window,
                        cx,
                    );
                    this.show_notice(&trf("已清空表「{call_table}」", &[("call_table", call_table.to_string())]), cx);
                }
                Err(message) => this.show_notice(&trf("清空表失败: {message}", &[("message", message.to_string())]), cx),
            });
        })
        .detach();
    }

    pub(crate) fn truncate_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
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
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let schema = self.database_schema(&connection, database);
        let sql = format!("TRUNCATE TABLE {}", connection.quote(table));
        let call_id = connection_id.to_string();
        let call_database = database.to_string();
        let call_table = table.to_string();
        let task_connection = connection.clone();
        let task_database = database.to_string();
        let task_schema = schema.clone();
        let task = crate::api::spawn(cx, move || {
            run_sql(
                &task_connection,
                &task_database,
                &task_schema,
                &sql,
                0,
                None,
            )
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| match result {
                Ok(_) => {
                    this.refresh_table_tabs_after_clear(
                        &call_id,
                        &call_database,
                        &call_table,
                        window,
                        cx,
                    );
                    this.show_notice(&trf("已截断表「{call_table}」", &[("call_table", call_table.to_string())]), cx);
                }
                Err(message) => this.show_notice(&trf("截断表失败: {message}", &[("message", message.to_string())]), cx),
            });
        })
        .detach();
    }

    pub(crate) fn drop_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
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
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let schema = self.database_schema(&connection, database);
        let sql = format!("DROP TABLE {}", connection.quote(table));
        let call_id = connection_id.to_string();
        let call_database = database.to_string();
        let call_table = table.to_string();
        crate::api::run_sql(
            cx,
            connection,
            call_database.clone(),
            schema,
            sql,
            move |this, cx, result| match result {
                Ok(_) => {
                    this.close_table_tabs(&call_id, &call_database, &call_table, cx);
                    this.refresh_database(&call_id, &call_database, cx);
                    this.show_notice(&trf("已删除表「{call_table}」", &[("call_table", call_table.to_string())]), cx);
                }
                Err(message) => this.show_notice(&trf("删除表失败: {message}", &[("message", message.to_string())]), cx),
            },
        );
    }

    /// Dump one table's structure (and optionally data) to a .sql file.
    pub(crate) fn dump_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        with_data: bool,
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
        let schema = self.database_schema(&connection, database);
        let file_name = format!("{}.sql", safe_export_stem(table));
        let receiver = cx.prompt_for_new_path(&export_directory(), Some(&file_name));
        let table_name = table.to_string();
        let task_table = table_name.clone();
        let database = database.to_string();
        cx.spawn(async move |weak, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(path))) => path,
                Ok(_) | Err(_) => return,
            };
            let task = cx.background_executor().spawn(async move {
                let result =
                    dump_table_sql(&connection, &database, &schema, &task_table, with_data)?;
                std::fs::write(&path, result.sql.as_bytes()).map_err(|error| error.to_string())?;
                Ok::<DumpResult, String>(result)
            });
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(result) if result.truncated_tables.is_empty() => {
                    this.show_notice(&trf("已转储表「{table_name}」", &[("table_name", table_name.to_string())]), cx)
                }
                Ok(_) => this.show_notice(
                    &trf(
                        "已转储表「{table_name}」，但数据已截断至 {limit} 行",
                        &[
                            ("table_name", table_name.to_string()),
                            ("limit", DUMP_ROW_LIMIT.to_string()),
                        ],
                    ),
                    cx,
                ),
                Err(error) => this.show_notice(&trf("转储失败: {error}", &[("error", error.to_string())]), cx),
            });
        })
        .detach();
    }

    /// Data dictionary for one table (MySQL-family servers).
    pub(crate) fn open_table_dictionary(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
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
        if !has_mysql_table_stats(&connection.db_type) {
            self.show_notice(tr("当前数据库类型暂不支持数据字典"), cx);
            return;
        }
        let database_escaped = database.replace('\'', "''");
        let table_escaped = table.replace('\'', "''");
        let (column, kind, nullable, default_value, key, extra, comment) = (
            tr("字段"),
            tr("类型"),
            tr("可空"),
            tr("默认值"),
            tr("键"),
            tr("额外"),
            tr("注释"),
        );
        let sql = format!(
            "SELECT c.COLUMN_NAME AS `{column}`, c.COLUMN_TYPE AS `{kind}`,\n\
             \x20      c.IS_NULLABLE AS `{nullable}`, c.COLUMN_DEFAULT AS `{default_value}`,\n\
             \x20      c.COLUMN_KEY AS `{key}`, c.EXTRA AS `{extra}`,\n\
             \x20      c.COLUMN_COMMENT AS `{comment}`\n\
             FROM information_schema.COLUMNS c\n\
             WHERE c.TABLE_SCHEMA = '{database_escaped}' AND c.TABLE_NAME = '{table_escaped}'\n\
             ORDER BY c.ORDINAL_POSITION;"
        );
        self.open_query_for_database(connection_id, database, tr("数据字典"), &sql, window, cx);
    }

    pub(crate) fn maintain_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        command: &str,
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
        let schema = self.database_schema(&connection, database);
        let Some(spec) = crate::dialect_ops::maintain_table_sql(
            &connection.db_type,
            &schema,
            table,
            command,
        ) else {
            self.show_notice(tr("当前数据库类型不支持此维护命令"), cx);
            return;
        };
        if connection.is_read_only() && !spec.is_read_only_safe {
            self.read_only_notice(cx);
            return;
        }
        let sql = spec.sql;
        let command = command.to_string();
        let call_table = table.to_string();
        crate::api::run_sql(
            cx,
            connection,
            database.to_string(),
            schema,
            sql,
            move |this, cx, result| match result {
                Ok(_) => this.show_notice(
                    &trf(
                        "已执行 {command}，表 {call_table}",
                        &[("command", command.clone()), ("call_table", call_table.clone())],
                    ),
                    cx,
                ),
                Err(message) => this.show_notice(
                    &trf(
                        "{command} 失败: {message}",
                        &[("command", command.clone()), ("message", message.clone())],
                    ),
                    cx,
                ),
            },
        );
    }

    pub(crate) fn open_table_privileges(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            self.show_notice(tr("连接不可用"), cx);
            return;
        };
        let schema = self.database_schema(&connection, database);
        let Some(sql) =
            crate::dialect_ops::table_privileges_sql(&connection.db_type, &schema, table)
        else {
            self.show_notice(tr("当前数据库类型不支持生成权限 SQL"), cx);
            return;
        };
        self.open_query_for_database(connection_id, database, tr("设置权限"), &sql, window, cx);
    }

    pub(crate) fn copy_table_name(&mut self, table: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(table.to_string()));
        self.show_notice(&trf("已复制表名「{table}」", &[("table", table.to_string())]), cx);
    }

    /// Open the self-contained export dialog for one table. It is scoped to
    /// `(connection_id, database, schema, table)` and never opens the table tab
    /// or reads/mutates the active tab's filters, ordering or columns.
    pub(crate) fn export_table_quick(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            self.show_notice(tr("连接不可用"), cx);
            return;
        };
        let schema = self.database_schema(&connection, database);
        let main_weak = cx.entity().downgrade();
        let view = cx.new(|_| {
            crate::views::export_dialog::ExportTableDialogView::new(
                main_weak,
                connection.name.clone(),
                connection_id.to_string(),
                database.to_string(),
                schema.clone(),
                table.to_string(),
            )
        });
        window.open_dialog(cx, move |dialog, _, _| {
            dialog.w(px(420.)).child(view.clone())
        });
    }

    /// Fetch the table's columns and all rows in the background, then write the
    /// requested export format. Independent of any active tab state.
    pub(crate) fn start_table_quick_export(
        &mut self,
        connection_id: &str,
        database: &str,
        schema: &str,
        table: &str,
        format: ExportFormat,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            self.show_notice(tr("连接不可用"), cx);
            return;
        };
        let request = TableExportRequest::new(connection_id, database, schema, table, format);
        let file_name = request.file_name();
        let directory = export_directory();
        let receiver = cx.prompt_for_new_path(&directory, Some(&file_name));
        let database = request.database.clone();
        let schema = request.schema.clone();
        let table = request.table.clone();
        let format = request.format;
        cx.spawn(async move |weak, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                Ok(Err(error)) => {
                    let _ = weak.update(cx, |this, cx| {
                        this.show_notice(&trf("导出失败: {error}", &[("error", error.to_string())]), cx)
                    });
                    return;
                }
                Err(_) => return,
            };
            let task_connection = connection.clone();
            let task_database = database.clone();
            let task_schema = schema.clone();
            let task_table = table.clone();
            let task = cx.background_executor().spawn(async move {
                let columns: Vec<String> =
                    fetch_columns(&task_connection.id, &task_database, &task_schema, &task_table)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|column| column.name)
                        .collect();
                let data = fetch_all_rows(
                    &task_connection,
                    &task_database,
                    &task_schema,
                    &task_table,
                    &columns,
                    "",
                    "",
                )?;
                let count = data.rows.len();
                write_export(&path, format, &data, &task_table, &task_connection)?;
                Ok::<usize, String>(count)
            });
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(count) => {
                    this.show_notice(&trf("已导出 {count} 行", &[("count", count.to_string())]), cx)
                }
                Err(error) => this.show_notice(
                    &trf("导出失败: {error}", &[("error", error.to_string())]),
                    cx,
                ),
            });
        })
        .detach();
    }

    pub(crate) fn clear_table_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.table_page = 1;
        self.table_has_more = false;
        self.table_total_rows = None;
        // `set_value` emits no Change event, so the mirrored strings must be
        // cleared here too. Otherwise the previous tab's filter text is saved
        // into this tab's state and comes back when the tab is restored.
        self.where_value.clear();
        self.order_value.clear();
        self.where_open = false;
        self.order_open = false;
        self.where_selected = 0;
        self.order_selected = 0;
        self.table_where
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.table_order
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    pub(crate) fn load_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.guard_table_reload(window, cx, |this, window, cx| {
            this.load_active_inner(PageLoadMode::Current { preserve_total: false }, window, cx);
        });
    }

    pub(crate) fn active_table_supports_last_page(&self) -> bool {
        if self.show_query {
            return false;
        }
        let Some(tab) = self.active.and_then(|index| self.tabs.get(index)) else {
            return false;
        };
        if tab.kind != TabKind::Table {
            return false;
        }
        self.connections
            .iter()
            .find(|item| item.id == tab.connection_id)
            .is_some_and(|connection| connection.supports_table_last_page(&tab.database))
    }

    pub(crate) fn go_first_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.show_query && self.table_page > 1 {
            self.guard_table_reload(window, cx, |this, window, cx| {
                this.table_page = 1;
                this.load_active_inner(PageLoadMode::Current { preserve_total: true }, window, cx);
            });
        }
    }

    pub(crate) fn go_prev_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.show_query && self.table_page > 1 {
            self.guard_table_reload(window, cx, |this, window, cx| {
                this.table_page -= 1;
                this.load_active_inner(PageLoadMode::Current { preserve_total: true }, window, cx);
            });
        }
    }

    pub(crate) fn go_next_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.show_query && self.table_has_more {
            self.guard_table_reload(window, cx, |this, window, cx| {
                this.table_page += 1;
                this.load_active_inner(PageLoadMode::Current { preserve_total: true }, window, cx);
            });
        }
    }

    pub(crate) fn go_last_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.show_query && self.table_has_more && self.active_table_supports_last_page() {
            self.guard_table_reload(window, cx, |this, window, cx| {
                this.load_active_inner(PageLoadMode::LastPage, window, cx);
            });
        }
    }

    fn load_active_inner(
        &mut self,
        mode: PageLoadMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A reload rebuilds the rows, so staged edits no longer map to them.
        if self.has_pending_changes() {
            self.discard_pending_changes(cx);
            self.show_notice(tr("未保存的修改已丢弃"), cx);
        }
        self.sync_flags(cx);
        let Some(index) = self.active else { return };
        let Some(tab) = self.tabs.get(index).cloned() else {
            return;
        };
        let Some(connection) = self
            .connections
            .iter()
            .find(|item| item.id == tab.connection_id)
            .cloned()
        else {
            return;
        };
        if tab.kind == TabKind::Database {
            self.load_database_objects(&tab.key, &connection, &tab.database, cx);
            self.grid = None;
            self.columns.clear();
            self.rows.clear();
            self.loading = false;
            self.running_query = None;
            self.cancel_requested = None;
            self.hide_props_now(cx);
            return;
        }
        if matches!(
            tab.kind,
            TabKind::UserAdmin
                | TabKind::Keymap
                | TabKind::McpHistory
                | TabKind::QueryHistory
                | TabKind::SchemaSync
                | TabKind::DataSync
                | TabKind::ErDiagram
                | TabKind::Redis
                | TabKind::TableDesigner
        ) {
            self.grid = None;
            self.columns.clear();
            self.rows.clear();
            self.loading = false;
            self.running_query = None;
            self.cancel_requested = None;
            self.hide_props_now(cx);
            cx.notify();
            return;
        }
        if let Some(previous) = self.running_query.take() {
            Self::cancel_query_id(previous);
        }
        self.loading = true;
        let execution_id = uuid::Uuid::new_v4().to_string();
        self.running_query = Some(execution_id.clone());
        self.cancel_requested = None;
        self.load_epoch = self.load_epoch.wrapping_add(1);
        let epoch = self.load_epoch;
        cx.notify();
        let where_clause = self.table_where.read(cx).value().trim().to_string();
        let order_clause = self.table_order.read(cx).value().trim().to_string();
        let current_page = self.table_page;
        let page_size = self.table_page_size.max(1);
        let grid_connection = Some(connection.clone());
        let grid_table = Some(tab.table.clone());
        // Sorting reloads the page, so the grid that is leaving carries the
        // only record of the header's arrow. Keep it when it belongs to this
        // same table; a different tab's sort must not travel with the load.
        let previous_sort = self
            .grid
            .as_ref()
            .map(|grid| {
                let delegate = grid.read(cx).delegate();
                let same_table = delegate.table_name.as_deref() == Some(tab.table.as_str())
                    && delegate.connection.as_ref().map(|item| item.id.as_str())
                        == Some(tab.connection_id.as_str());
                match same_table {
                    true => delegate.sort_keys.clone(),
                    false => Vec::new(),
                }
            })
            .unwrap_or_default();
        let task_id = execution_id.clone();
        let started = std::time::Instant::now();
        let task = cx.background_executor().spawn(async move {
            let (target_page, known_total) = match mode {
                PageLoadMode::LastPage => {
                    let total_rows = fetch_table_total_rows(
                        &connection,
                        &tab.database,
                        &tab.schema,
                        &tab.table,
                        &where_clause,
                        Some(&task_id),
                    )?;
                    (total_pages_for_rows(total_rows, page_size), Some(total_rows))
                }
                PageLoadMode::Current { .. } => (current_page, None),
            };
            let row_offset = target_page.saturating_sub(1).saturating_mul(page_size);
            let table_meta =
                fetch_columns(&tab.connection_id, &tab.database, &tab.schema, &tab.table)
                    .unwrap_or_default();
            let columns = table_meta
                .iter()
                .map(|column| column.name.clone())
                .collect::<Vec<_>>();
            let mut data = fetch_rows(
                &connection,
                &tab.database,
                &tab.schema,
                &tab.table,
                &columns,
                &where_clause,
                &order_clause,
                row_offset,
                page_size,
                Some(&task_id),
            )?;
            if let Some(total_rows) = known_total {
                if !data.has_more && (!data.rows.is_empty() || target_page == 1) {
                    data.total_rows = Some(row_offset as u64 + data.rows.len() as u64);
                } else if data.total_rows.is_none() {
                    data.total_rows = Some(total_rows);
                }
            }
            Ok::<(TableData, Vec<ColumnMeta>, usize, usize), String>((
                data,
                table_meta,
                target_page,
                row_offset,
            ))
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                if this.running_query.as_deref() != Some(execution_id.as_str())
                    || this.load_epoch != epoch
                {
                    return;
                }
                let cancelled = this.cancel_requested.as_deref() == Some(execution_id.as_str());
                this.running_query = None;
                this.cancel_requested = None;
                this.loading = false;
                match result {
                    Ok((data, table_meta, target_page, row_offset)) => {
                        let meta: Vec<ColumnMeta> = data
                            .columns
                            .iter()
                            .map(|name| {
                                table_meta
                                    .iter()
                                    .find(|item| &item.name == name)
                                    .cloned()
                                    .unwrap_or_default()
                            })
                            .collect();
                        this.column_meta = meta.clone();
                        let widths = Rc::new(RefCell::new(HashMap::new()));
                        let editable = grid_connection
                            .as_ref()
                            .is_some_and(Connection::supports_inline_table_edit);
                        let delegate = GridDelegate {
                            columns: data.columns.clone(),
                            rows: data.rows.clone(),
                            meta,
                            show_comments: this.show_comments,
                            show_types: this.grid_show_types,
                            stripe: this.grid_stripe,
                            zoom: this.grid_zoom,
                            null_display_text: this.null_display_text.clone(),
                            hidden: HashSet::new(),
                            widths: widths.clone(),
                            viewport: this.grid_viewport.clone(),
                            order: (0..data.columns.len()).collect(),
                            frozen: 0,
                            app: cx.entity().downgrade(),
                            connection: grid_connection,
                            table_name: grid_table,
                            row_offset,
                            selected: this.selected_row,
                            selection: crate::grid::GridSelection::default(),
                            editing: None,
                            dirty: HashSet::new(),
                            new_rows: HashSet::new(),
                            deleted_rows: HashSet::new(),
                            weak: Some(cx.entity().downgrade()),
                            editable,
                            sort_keys: previous_sort,
                            fit_widths: RefCell::new(HashMap::new()),
                        };
                        this.install_grid(delegate, window, cx);
                        this.table_page = target_page;
                        let visible_end = row_offset as u64 + data.rows.len() as u64;
                        this.table_total_rows = if let Some(total) = data.total_rows {
                            if data.has_more && total <= visible_end {
                                None
                            } else {
                                Some(total)
                            }
                        } else if !data.has_more {
                            if !data.rows.is_empty() || target_page == 1 {
                                Some(visible_end)
                            } else {
                                None
                            }
                        } else if matches!(
                            mode,
                            PageLoadMode::Current {
                                preserve_total: true
                            }
                        ) {
                            this.table_total_rows.filter(|total| *total > visible_end)
                        } else {
                            None
                        };
                        this.columns = data.columns;
                        this.rows = data.rows;
                        this.table_has_more = data.has_more;
                        this.error = None;
                        this.query_ms = Some(started.elapsed().as_millis());
                        this.refresh_sql_suggestions(cx);
                    }
                    Err(message) => {
                        if cancelled {
                            this.show_notice(tr("已停止查询"), cx);
                        } else {
                            this.grid = None;
                            this.columns = Vec::new();
                            this.rows = Vec::new();
                            this.table_has_more = false;
                            this.table_total_rows = None;
                            this.error = Some(message);
                        }
                        this.query_ms = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = !self.sidebar_open;
        self.set_sidebar_open(next, window, cx);
    }

    pub(crate) fn set_sidebar_open(
        &mut self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar_open == open {
            if open && !self.sidebar_mounted {
                self.sidebar_mounted = true;
                cx.notify();
            }
            return;
        }
        self.sidebar_open = open;
        self.sidebar_anim_epoch = self.sidebar_anim_epoch.wrapping_add(1);
        if open {
            self.sidebar_mounted = true;
        } else {
            if self.sidebar_focus_handle.contains_focused(window, cx) {
                window.focus(&self.focus_handle, cx);
            }
            if cx.reduce_motion() {
                self.sidebar_mounted = false;
            } else {
                let epoch = self.sidebar_anim_epoch;
                cx.spawn(async move |weak, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                    let _ = weak.update(cx, |this, cx| {
                        if !this.sidebar_open && this.sidebar_anim_epoch == epoch {
                            this.sidebar_mounted = false;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_props(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.props_open {
            self.animate_props(false, cx);
        } else {
            self.open_props(window, cx);
        }
    }

    pub(crate) fn hide_props_now(&mut self, cx: &mut Context<Self>) {
        self.props_open = false;
        // Remount the spring at zero so opening another tab does not play a
        // close animation over that tab.
        self.props_instant_epoch = self.props_instant_epoch.wrapping_add(1);
        cx.notify();
    }

    pub(crate) fn animate_props(&mut self, open: bool, cx: &mut Context<Self>) {
        self.props_open = open;
        // The native spring element handles the frames; one notify retargets it
        // instead of twelve timer callbacks rebuilding the whole application.
        cx.notify();
    }

    /// Load the table's structure for the inspector's own tabs, without opening
    /// the properties dock: the inspector draws the same sections, and the dock
    /// would be a second copy of them.
    pub(crate) fn load_props_for_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active.and_then(|index| self.tabs.get(index)).cloned() else {
            return;
        };
        let capabilities = self
            .connections
            .iter()
            .find(|connection| connection.id == tab.connection_id)
            .map(Connection::props_capabilities)
            .unwrap_or(PropsCapabilities::RELATIONAL);
        if !capabilities.tabs().contains(&self.props_tab) {
            self.props_tab = capabilities.default_tab();
        }
        if tab.kind != TabKind::Table
            || (self.props_target.as_deref() == Some(tab.key.as_str()) && !self.props_loading)
        {
            return;
        }
        self.props_loading = true;
        self.props_error = None;
        self.props = TableProps::default();
        self.props_editor = None;
        self.props_target = Some(tab.key.clone());
        cx.notify();
        let target = tab.key.clone();
        let connection_id = tab.connection_id.clone();
        let database = tab.database.clone();
        let schema = tab.schema.clone();
        let table = tab.table.clone();
        let task = cx
            .background_executor()
            .spawn(async move {
                fetch_table_props(&connection_id, &database, &schema, &table, capabilities)
            });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                if this.props_target.as_deref() != Some(target.as_str()) {
                    return;
                }
                this.props_loading = false;
                match result {
                    Ok(props) => {
                        this.props_editor = (!props.ddl.trim().is_empty()).then(|| {
                            ui::sql_editor::new_definition_state(
                                props.ddl.clone(),
                                capabilities.definition_is_json,
                                window,
                                cx,
                            )
                        });
                        this.props = props;
                        this.props_error = None;
                    }
                    Err(error) => this.props_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_props(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active.and_then(|index| self.tabs.get(index)).cloned() else {
            return;
        };
        if tab.kind != TabKind::Table {
            return;
        }
        if self.props_open && self.props_target.as_deref() == Some(tab.key.as_str()) {
            return;
        }
        self.props_open = true;
        let capabilities = self
            .connections
            .iter()
            .find(|connection| connection.id == tab.connection_id)
            .map(Connection::props_capabilities)
            .unwrap_or(PropsCapabilities::RELATIONAL);
        self.props_tab = capabilities.default_tab();
        self.props_loading = true;
        self.props_error = None;
        self.props = TableProps::default();
        self.props_target = Some(tab.key.clone());
        self.props_editor = None;
        self.animate_props(true, cx);
        let target = tab.key.clone();
        let connection_id = tab.connection_id.clone();
        let database = tab.database.clone();
        let schema = tab.schema.clone();
        let table = tab.table.clone();
        let task = cx
            .background_executor()
            .spawn(async move {
                fetch_table_props(&connection_id, &database, &schema, &table, capabilities)
            });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                if !this.props_open || this.props_target.as_deref() != Some(target.as_str()) {
                    return;
                }
                this.props_loading = false;
                match result {
                    Ok(props) => {
                        this.props_editor = (!props.ddl.trim().is_empty()).then(|| {
                            ui::sql_editor::new_definition_state(
                                props.ddl.clone(),
                                capabilities.definition_is_json,
                                window,
                                cx,
                            )
                        });
                        this.props = props;
                        this.props_error = None;
                    }
                    Err(error) => this.props_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn sync_props_if_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.props_open {
            self.open_props(window, cx);
        }
    }

    pub(crate) fn stop_query(&mut self, cx: &mut Context<Self>) {
        let Some(execution_id) = self.running_query.clone() else {
            return;
        };
        if self.cancel_requested.as_deref() == Some(execution_id.as_str()) {
            return;
        }
        self.cancel_requested = Some(execution_id.clone());
        Self::cancel_query_id(execution_id);
        self.show_notice(tr("正在停止查询"), cx);
    }

    pub(crate) fn cancel_running_query(&mut self) {
        if let Some(execution_id) = self.running_query.take() {
            Self::cancel_query_id(execution_id);
        }
        self.cancel_requested = None;
        self.loading = false;
    }

    pub(crate) fn cancel_query_id(execution_id: String) {
        std::thread::spawn(move || {
            let _ = post_json(
                &format!("{API}/api/query/cancel"),
                &json!({ "executionId": execution_id }),
            );
        });
    }

    pub(crate) fn install_grid(
        &mut self,
        delegate: GridDelegate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let had_grid_focus = self.grid.as_ref().is_some_and(|old| {
            Focusable::focus_handle(&*old.read(cx), cx).contains_focused(window, cx)
        });
        let widths = delegate.widths.clone();
        let grid = cx.new(|cx| {
            TableState::new(delegate, window, cx)
                .col_resizable(true)
                .cell_selectable(true)
                .row_header(false)
        });
        self.grid = Some(grid.clone());
        if had_grid_focus {
            let handle = Focusable::focus_handle(&*grid.read(cx), cx);
            window.focus(&handle, cx);
        }
        cx.subscribe_in(
            &grid,
            window,
            move |this, grid, event: &TableEvent, window, cx| match event {
                TableEvent::SelectRow(row) => {
                    this.selected_row = *row;
                    grid.update(cx, |state, cx| {
                        let multi = {
                            let delegate = state.delegate_mut();
                            let suppressed = std::mem::take(&mut delegate.selection.suppress_table_sync);
                            if !suppressed && !delegate.selection.dragging {
                                delegate.selection.select_single(*row);
                            }
                            delegate.selected = *row;
                            delegate.selection.is_multi_row(delegate.rows.len())
                        };
                        if multi {
                            state.clear_selection(cx);
                        } else {
                            cx.notify();
                        }
                    });
                    cx.notify();
                }
                TableEvent::SelectColumn(col) => {
                    this.selected_column = *col;
                    cx.notify();
                }
                TableEvent::SelectCell(row, col) => {
                    this.selected_row = *row;
                    this.selected_column = *col;
                    grid.update(cx, |state, cx| {
                        let multi = {
                            let delegate = state.delegate_mut();
                            let suppressed = std::mem::take(&mut delegate.selection.suppress_table_sync);
                            if !suppressed && !delegate.selection.dragging {
                                delegate.selection.select_single(*row);
                            }
                            delegate.selected = *row;
                            delegate.selection.is_multi_row(delegate.rows.len())
                        };
                        if multi {
                            state.clear_selection(cx);
                        } else {
                            cx.notify();
                        }
                    });
                    cx.notify();
                }
                TableEvent::DoubleClickedCell(row, col) => {
                    this.selected_row = *row;
                    this.selected_column = *col;
                    this.begin_cell_edit(*row, *col, grid, window, cx);
                }
                TableEvent::ColumnWidthsChanged(new_widths) => {
                    let zoom = grid.read(cx).delegate().zoom.max(0.1);
                    let mut map = widths.borrow_mut();
                    map.clear();
                    for (view, width) in new_widths.iter().enumerate().skip(1) {
                        if let Some(data) = grid.read(cx).delegate().view_to_data(view) {
                            map.insert(data, f32::from(*width) / zoom);
                        }
                    }
                    drop(map);
                    // Width changes (drag, fit, set) can change how much space
                    // the last column has to absorb. Rebuild once the current
                    // table update has finished to avoid re-entrant updates.
                    let grid = grid.clone();
                    cx.defer_in(window, move |_this, _window, cx| {
                        grid.update(cx, |state, cx| state.refresh(cx));
                    });
                }
                _ => {}
            },
        )
        .detach();
    }

    pub(crate) fn copy_grid_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(grid) = self.grid.as_ref() else {
            return false;
        };
        let (count, text) = {
            let delegate = grid.read(cx).delegate();
            (delegate.selected_row_count(), delegate.selected_tsv())
        };
        let Some(text) = text else {
            return false;
        };
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        if count > 1 {
            self.show_notice(
                &trf("已复制 {count} 行", &[("count", count.to_string())]),
                cx,
            );
        } else {
            self.show_notice(tr("已复制"), cx);
        }
        true
    }

    pub(crate) fn begin_cell_edit(
        &mut self,
        row: usize,
        col: usize,
        grid: &Entity<TableState<GridDelegate>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if col == 0 || !grid.read(cx).delegate().editable {
            return;
        }
        let Some(col) = grid.read(cx).delegate().view_to_data(col) else {
            return;
        };
        if self.pending_deletes.contains_key(&row) {
            return;
        }
        self.commit_editing(grid, cx);
        let Some(original) = self.rows.get(row).and_then(|cells| cells.get(col)).cloned() else {
            return;
        };
        if self.columns.get(col).is_none() {
            return;
        }
        let column_type = self
            .column_meta
            .get(col)
            .map(|meta| meta.data_type.clone())
            .unwrap_or_default();
        let kind = temporal_kind(&column_type);

        if kind == TemporalKind::Text {
            let input = cx.new(|cx| InputState::new(window, cx));
            input.update(cx, |state, cx| {
                // A real SQL NULL opens as an empty input (not the text
                // "NULL"): typing then stages text, leaving it untouched keeps
                // NULL through `finish_edit`.
                state.set_value(original.text_or_empty().to_string(), window, cx);
                state.select_all(window, cx);
            });
            grid.update(cx, |table, cx| {
                table.delegate_mut().editing = Some(EditingCell {
                    row,
                    col,
                    editor: CellEditor::Text(input.clone()),
                });
                cx.notify();
            });
            // The click that opened the editor continues to the table after
            // this handler, so focus the input once that event turn has finished.
            let focused = input.clone();
            window.defer(cx, move |window, cx| {
                focused.update(cx, |state, cx| state.focus(window, cx));
            });
            let grid = grid.clone();
            cx.subscribe_in(
                &input,
                window,
                move |this, input, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.finish_edit(&grid, input, cx);
                    }
                },
            )
            .detach();
            return;
        }

        if kind == TemporalKind::Time {
            let state = cx.new(|cx| TimeFieldState::new(window, cx));
            state.update(cx, |state, cx| {
                state.set_precision(TimePrecision::Second, window, cx);
                if let Some(value) = parse_time(&original) {
                    let time = civil::Time::new(
                        value.hour() as i8,
                        value.minute() as i8,
                        value.second() as i8,
                        value.nanosecond() as i32,
                    )
                    .expect("parsed chrono time is a valid civil time");
                    state.set_time(time, window, cx);
                }
            });
            grid.update(cx, |table, cx| {
                table.delegate_mut().editing = Some(EditingCell {
                    row,
                    col,
                    editor: CellEditor::Time(state.clone()),
                });
                cx.notify();
            });
            cx.subscribe_in(
                &state,
                window,
                move |this, _, event: &TimeFieldEvent, _, cx| {
                    let TimeFieldEvent::Change(value) = event;
                    let text = value.strftime("%H:%M:%S").to_string();
                    this.stage_cell_value(row, col, CellValue::text(text), cx);
                },
            )
            .detach();
            let state_id = state.entity_id();
            let focus = Focusable::focus_handle(&*state.read(cx), cx);
            cx.on_blur(&focus, window, move |this, _window, cx| {
                let clear = this.grid.as_ref().is_some_and(|grid| {
                    grid.read(cx)
                        .delegate()
                        .editing
                        .as_ref()
                        .is_some_and(|edit| {
                            edit.row == row
                                && edit.col == col
                                && matches!(
                                    &edit.editor,
                                    CellEditor::Time(current)
                                        if current.entity_id() == state_id
                                )
                        })
                });
                if clear {
                    if let Some(grid) = this.grid.clone() {
                        grid.update(cx, |table, cx| {
                            table.delegate_mut().editing = None;
                            cx.notify();
                        });
                    }
                }
            })
            .detach();
            let focused = state.clone();
            window.defer(cx, move |window, cx| {
                focused.update(cx, |state, cx| state.focus(window, cx));
            });
            return;
        }

        let with_time = kind == TemporalKind::DateTime;
        let format = date_picker_format(&self.language, with_time);
        let state = cx.new(|cx| {
            let mut state = DatePickerState::new(window, cx).date_format(format);
            if with_time {
                state = state.time_precision(TimePrecision::Second);
            }
            state
        });
        if let Some(value) = parse_datetime(&original) {
            let date = civil::Date::new(
                value.date().year() as i16,
                value.date().month() as i8,
                value.date().day() as i8,
            )
            .expect("parsed chrono date is a valid civil date");
            let time = civil::Time::new(
                value.time().hour() as i8,
                value.time().minute() as i8,
                value.time().second() as i8,
                value.time().nanosecond() as i32,
            )
            .expect("parsed chrono time is a valid civil time");
            let value = civil::DateTime::from_parts(date, time);
            state.update(cx, |state, cx| {
                state.set_date_time(DateTime::Single(Some(value)), window, cx)
            });
        }
        grid.update(cx, |table, cx| {
            table.delegate_mut().editing = Some(EditingCell {
                row,
                col,
                editor: CellEditor::Date(state.clone()),
            });
            cx.notify();
        });
        let grid_for_events = grid.clone();
        cx.subscribe_in(
            &state,
            window,
            move |this, _, event: &DatePickerEvent, _, cx| {
                let DatePickerEvent::Change(value) = event;
                if let Some(value) = value.start() {
                    let text = if with_time {
                        value.strftime("%Y-%m-%d %H:%M:%S").to_string()
                    } else {
                        value.strftime("%Y-%m-%d").to_string()
                    };
                    this.stage_cell_value(row, col, CellValue::text(text), cx);
                    if !with_time {
                        grid_for_events.update(cx, |table, cx| {
                            table.delegate_mut().editing = None;
                            cx.notify();
                        });
                    }
                }
            },
        )
        .detach();
        let focused = state.clone();
        window.defer(cx, move |window, cx| {
            focused.update(cx, |state, cx| {
                state.focus_handle(cx).focus(window, cx);
            });
        });
    }

    pub(crate) fn commit_editing(
        &mut self,
        grid: &Entity<TableState<GridDelegate>>,
        cx: &mut Context<Self>,
    ) {
        let editor = grid
            .read(cx)
            .delegate()
            .editing
            .as_ref()
            .map(|edit| edit.editor.clone());
        match editor {
            Some(CellEditor::Text(input)) => self.finish_edit(grid, &input, cx),
            Some(_) => {
                grid.update(cx, |table, cx| {
                    table.delegate_mut().editing = None;
                    cx.notify();
                });
            }
            None => {}
        }
    }

    pub(crate) fn finish_edit(
        &mut self,
        grid: &Entity<TableState<GridDelegate>>,
        input: &Entity<InputState>,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = ({
            let delegate = grid.read(cx).delegate();
            delegate
                .editing
                .as_ref()
                .filter(|edit| {
                    matches!(
                        &edit.editor,
                        CellEditor::Text(current) if current.entity_id() == input.entity_id()
                    )
                })
                .cloned()
        }) else {
            return;
        };
        let text = input.read(cx).value().to_string();
        grid.update(cx, |table, cx| {
            table.delegate_mut().editing = None;
            cx.notify();
        });
        // The inline editor opens a SQL NULL as an empty input; leaving it
        // empty keeps the cell NULL instead of silently turning it into "".
        let original_is_null = self
            .pending_edits
            .get(&(edit.row, edit.col))
            .map(|pending| pending.original.is_null())
            .unwrap_or_else(|| {
                self.rows
                    .get(edit.row)
                    .and_then(|cells| cells.get(edit.col))
                    .is_some_and(CellValue::is_null)
            });
        let value = if text.is_empty() && original_is_null {
            CellValue::Null
        } else {
            CellValue::text(text)
        };
        self.stage_cell_value(edit.row, edit.col, value, cx);
    }

    pub(crate) fn set_local_cell(
        &mut self,
        row: usize,
        col: usize,
        value: CellValue,
        cx: &mut Context<Self>,
    ) {
        if let Some(cell) = self.rows.get_mut(row).and_then(|cells| cells.get_mut(col)) {
            *cell = value.clone();
        }
        if let Some(grid) = self.grid.clone() {
            grid.update(cx, |table, cx| {
                let delegate = table.delegate_mut();
                if let Some(cell) = delegate
                    .rows
                    .get_mut(row)
                    .and_then(|cells| cells.get_mut(col))
                {
                    *cell = value;
                }
                delegate.clear_fit_widths();
                cx.notify();
            });
        }
        cx.notify();
    }

    pub(crate) fn sync_flags(&mut self, cx: &mut Context<Self>) {
        let Some(grid) = self.grid.clone() else {
            return;
        };
        let dirty: HashSet<(usize, usize)> = self.pending_edits.keys().copied().collect();
        let new_rows = self.new_rows.clone();
        let deleted_rows: HashSet<usize> = self.pending_deletes.keys().copied().collect();
        grid.update(cx, |table, cx| {
            let delegate = table.delegate_mut();
            delegate.dirty = dirty;
            delegate.new_rows = new_rows;
            delegate.deleted_rows = deleted_rows;
            cx.notify();
        });
    }

    pub(crate) fn has_pending_changes(&self) -> bool {
        !self.pending_edits.is_empty()
            || !self.new_rows.is_empty()
            || !self.pending_deletes.is_empty()
    }

    pub(crate) fn read_only_notice(&mut self, cx: &mut Context<Self>) {
        self.show_notice(tr("只读连接，禁止执行写操作"), cx);
    }

    /// Whether the surface currently in front belongs to a read-only
    /// connection. Used to block mutating gestures before any state changes.
    pub(crate) fn active_surface_read_only(&self) -> bool {
        if self.show_query {
            if let Some(target) = &self.query_edit {
                return target.connection.is_read_only();
            }
            return self
                .active_query
                .and_then(|index| self.queries.get(index))
                .and_then(|query| {
                    self.connections
                        .iter()
                        .find(|connection| connection.id == query.connection_id)
                })
                .is_some_and(Connection::is_read_only);
        }
        self.active
            .and_then(|index| self.tabs.get(index))
            .and_then(|tab| {
                self.connections
                    .iter()
                    .find(|connection| connection.id == tab.connection_id)
            })
            .is_some_and(Connection::is_read_only)
    }

    /// Dirty state of one table/designer tab, shared by the tab dot and the
    /// close prompts so they can never disagree.
    pub(crate) fn is_table_tab_dirty(&self, index: usize, cx: &App) -> bool {
        let Some(tab) = self.tabs.get(index) else {
            return false;
        };
        if tab.kind == TabKind::Table {
            let active_table_surface = !self.show_query && self.active == Some(index);
            let background_state_dirty = self
                .table_results
                .get(&tab.key)
                .is_some_and(table_result_state_dirty);
            return table_tab_dirty_from_flags(
                active_table_surface,
                self.has_pending_changes(),
                background_state_dirty,
            );
        }
        if tab.kind == TabKind::TableDesigner {
            return self
                .table_designer_tabs
                .get(&tab.key)
                .is_some_and(|view| view.read(cx).is_dirty(cx));
        }
        false
    }

    pub(crate) fn is_query_tab_dirty(&self, index: usize, cx: &App) -> bool {
        let Some(query) = self.queries.get(index) else {
            return false;
        };
        let has_pending =
            self.show_query && self.active_query == Some(index) && self.has_pending_changes();
        let current_sql = query.editor.read(cx).value().to_string();
        query_tab_dirty_flags(has_pending, &current_sql, &query.saved_sql)
    }

    fn bulk_close_anchor(&self, action: BulkCloseAction) -> Option<BulkCloseAnchor> {
        match action {
            BulkCloseAction::All => Some(BulkCloseAnchor::All),
            BulkCloseAction::Others(CloseTarget::Table(index)) => self
                .tabs
                .get(index)
                .map(|tab| BulkCloseAnchor::OthersTable(tab.key.clone())),
            BulkCloseAction::Others(CloseTarget::Query(index)) => self
                .queries
                .get(index)
                .map(|query| BulkCloseAnchor::OthersQuery(query.key.clone())),
            BulkCloseAction::Right(CloseTarget::Table(index)) => self
                .tabs
                .get(index)
                .map(|tab| BulkCloseAnchor::RightTable(tab.key.clone())),
            BulkCloseAction::Right(CloseTarget::Query(index)) => self
                .queries
                .get(index)
                .map(|query| BulkCloseAnchor::RightQuery(query.key.clone())),
        }
    }

    fn resolve_bulk_close_anchor(&self, anchor: &BulkCloseAnchor) -> Option<BulkCloseAction> {
        let tab_keys: Vec<String> = self.tabs.iter().map(|tab| tab.key.clone()).collect();
        let query_keys: Vec<String> = self.queries.iter().map(|query| query.key.clone()).collect();
        bulk_close_anchor_target(anchor, &tab_keys, &query_keys)
    }

    fn bulk_close_dirty_titles(&self, action: BulkCloseAction, cx: &App) -> Vec<String> {
        let tab_titles: Vec<String> = self.tabs.iter().map(|tab| tab.title.clone()).collect();
        let query_titles: Vec<String> = self
            .queries
            .iter()
            .map(|query| query.title.clone())
            .collect();
        dirty_titles_for_bulk_close(
            action,
            &tab_titles,
            &query_titles,
            |index| self.is_table_tab_dirty(index, cx),
            |index| self.is_query_tab_dirty(index, cx),
        )
    }

    fn retain_tab_state_by_keys(&mut self, keep: &HashSet<String>) {
        self.table_results.retain(|key, _| keep.contains(key));
        self.user_admin_tabs.retain(|key, _| keep.contains(key));
        self.keymap_tabs.retain(|key, _| keep.contains(key));
        self.mcp_history_tabs.retain(|key, _| keep.contains(key));
        self.query_history_tabs.retain(|key, _| keep.contains(key));
        self.schema_sync_tabs.retain(|key, _| keep.contains(key));
        self.data_sync_tabs.retain(|key, _| keep.contains(key));
        self.er_diagram_tabs.retain(|key, _| keep.contains(key));
        self.redis_tabs.retain(|key, _| keep.contains(key));
        self.table_designer_tabs.retain(|key, _| keep.contains(key));
    }

    /// Run a table reload/filter/sort/page action, asking first when the table
    /// in front has unsaved edits and the user opted into close/reload guards.
    /// Cancelling leaves rows, edits and filter/page inputs untouched.
    fn guard_table_reload(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.show_query || !self.has_pending_changes() || !self.confirm_close_dirty_tab {
            action(self, window, cx);
            return;
        }
        let app = cx.entity().downgrade();
        let action: Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)> = Rc::new(action);
        window.open_dialog(cx, move |dialog, _window, _cx| {
            let confirm_app = app.clone();
            let confirm_action = action.clone();
            let footer = gpui_kit::component::dialog::DialogFooter::new()
                .child(
                    Button::new("reload-dirty-cancel")
                        .outline()
                        .small()
                        .label(tr("取消"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    Button::new("reload-dirty-confirm")
                        .danger()
                        .small()
                        .label(tr("丢弃并继续"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let action = confirm_action.clone();
                            let _ = confirm_app.update(cx, |this, cx| {
                                if this.discard_pending_changes(cx) {
                                    this.show_notice(tr("未保存的修改已丢弃"), cx);
                                }
                                action(this, window, cx);
                            });
                        }),
                );
            dialog
                .title(tr("未保存的修改"))
                .w(px(400.))
                .child(
                    div()
                        .text_sm()
                        .child(tr("当前表有未提交的数据修改，继续将丢弃这些修改。确定继续吗？")),
                )
                .footer(footer)
        });
    }

    /// The table or query result that pending edits belong to.
    pub(crate) fn edit_target(&self) -> Option<EditTarget> {
        if self.show_query {
            let query = self
                .active_query
                .and_then(|index| self.queries.get(index))?;
            let target = self.query_edit.as_ref()?;
            if target.query_key != query.key {
                return None;
            }
            if target.connection.is_read_only() {
                return None;
            }
            return Some(EditTarget {
                tab_key: query.key.clone(),
                page: 0,
                connection: target.connection.clone(),
                database: target.database.clone(),
                schema: target.schema.clone(),
                table: target.table.clone(),
                is_query: true,
            });
        }
        let tab = self.active.and_then(|index| self.tabs.get(index))?;
        let connection = self
            .connections
            .iter()
            .find(|item| item.id == tab.connection_id)?
            .clone();
        if connection.is_read_only() {
            return None;
        }
        Some(EditTarget {
            tab_key: tab.key.clone(),
            page: self.table_page,
            connection,
            database: tab.database.clone(),
            schema: tab.schema.clone(),
            table: tab.table.clone(),
            is_query: false,
        })
    }

    pub(crate) fn add_row(&mut self, cx: &mut Context<Self>) {
        if self.active_surface_read_only() {
            self.read_only_notice(cx);
            return;
        }
        if self.columns.is_empty() || self.edit_target().is_none() {
            return;
        }
        let row = self.rows.len();
        let cells = vec![CellValue::default(); self.columns.len()];
        self.rows.push(cells.clone());
        self.new_rows.insert(row);
        if let Some(grid) = self.grid.clone() {
            grid.update(cx, |table, cx| {
                let delegate = table.delegate_mut();
                delegate.rows.push(cells);
                delegate.clear_fit_widths();
                table.set_selected_cell(row, 1, cx);
                cx.notify();
            });
        }
        self.sync_flags(cx);
        cx.notify();
    }

    pub(crate) fn paste_row(&mut self, row: usize, values: &[String], cx: &mut Context<Self>) {
        if self.active_surface_read_only() {
            self.read_only_notice(cx);
            return;
        }
        if self.rows.get(row).is_none() || self.edit_target().is_none() {
            return;
        }
        let mut count = 0;
        for (col, value) in values.iter().enumerate() {
            if col >= self.columns.len() {
                break;
            }
            self.stage_cell_value(row, col, CellValue::text(value.clone()), cx);
            count += 1;
        }
        if count > 0 {
            self.show_notice(&trf("已粘贴 {count} 列", &[("count", count.to_string())]), cx);
        }
    }

    /// Import rows from the clipboard: a paste of a rectangular block — a
    /// spreadsheet selection, a query result, a CSV opened in a text editor —
    /// becomes that many pending rows, which the check mark commits like any
    /// other edit.
    ///
    /// The clipboard rather than a file: a file dialog brings a platform
    /// dependency and a parser per format, and the block a database client is
    /// asked to import almost always started as a copy somewhere.
    pub(crate) fn import_rows(&mut self, cx: &mut Context<Self>) {
        if self.active_surface_read_only() {
            self.read_only_notice(cx);
            return;
        }
        if self.columns.is_empty() || self.edit_target().is_none() {
            self.show_notice(tr("先打开一张表"), cx);
            return;
        }
        let Some(text) = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| !text.trim().is_empty())
        else {
            self.show_notice(tr("剪贴板里没有可导入的内容"), cx);
            return;
        };
        // Tabs first: that is what a copied table is. Fall back to commas for a
        // CSV, so both ways of arriving here work.
        let separator = match text
            .lines()
            .next()
            .map(|line| line.contains('\t'))
            .unwrap_or(false)
        {
            true => '\t',
            false => ',',
        };
        let width = self.columns.len();
        let mut imported = 0;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let values: Vec<String> = line
                .split(separator)
                .map(|cell| cell.trim().trim_matches('"').to_string())
                .take(width)
                .collect();
            if values.is_empty() {
                continue;
            }
            let row = self.rows.len();
            self.add_row(cx);
            for (col, value) in values.iter().enumerate() {
                if !value.is_empty() {
                    self.stage_cell_value(row, col, CellValue::text(value.clone()), cx);
                }
            }
            imported += 1;
        }
        match imported {
            0 => self.show_notice(tr("没有识别到行"), cx),
            count => self.show_notice(&trf("已导入 {count} 行，按 ✓ 提交", &[("count", count.to_string())]), cx),
        }
    }

    pub(crate) fn delete_selected_row(&mut self, cx: &mut Context<Self>) {
        let Some(grid) = self.grid.clone() else {
            return;
        };
        let rows = grid.read(cx).delegate().effective_selected_rows();
        self.delete_rows(&rows, cx);
    }

    pub(crate) fn delete_row_at(&mut self, row: usize, cx: &mut Context<Self>) {
        self.delete_rows(&[row], cx);
    }

    pub(crate) fn delete_rows(&mut self, rows: &[usize], cx: &mut Context<Self>) {
        if self.active_surface_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let mut targets: Vec<usize> = rows
            .iter()
            .copied()
            .filter(|&row| row < self.rows.len())
            .collect();
        targets.sort_unstable_by(|a, b| b.cmp(a));
        targets.dedup();
        if targets.is_empty() {
            self.show_notice(tr("请先选择一行"), cx);
            return;
        }

        let mut removed_new = 0usize;
        let mut marked_existing = 0usize;
        for row in targets {
            if self.new_rows.contains(&row) {
                self.rows.remove(row);
                self.new_rows.remove(&row);
                self.new_rows = self
                    .new_rows
                    .drain()
                    .map(|index| if index > row { index - 1 } else { index })
                    .collect();
                self.new_row_staged = self
                    .new_row_staged
                    .drain()
                    .filter(|(row_ix, _)| *row_ix != row)
                    .map(|(row_ix, col_ix)| {
                        (if row_ix > row { row_ix - 1 } else { row_ix }, col_ix)
                    })
                    .collect();
                self.pending_deletes = self
                    .pending_deletes
                    .drain()
                    .filter(|(index, _)| *index != row)
                    .map(|(index, keys)| (if index > row { index - 1 } else { index }, keys))
                    .collect();
                self.pending_edits = self
                    .pending_edits
                    .drain()
                    .filter(|((row_ix, _), _)| *row_ix != row)
                    .map(|((row_ix, col_ix), edit)| {
                        ((if row_ix > row { row_ix - 1 } else { row_ix }, col_ix), edit)
                    })
                    .collect();
                if let Some(grid) = self.grid.clone() {
                    grid.update(cx, |table, _| {
                        let delegate = table.delegate_mut();
                        if row < delegate.rows.len() {
                            delegate.rows.remove(row);
                        }
                    });
                }
                removed_new += 1;
                continue;
            }
            if self.pending_deletes.contains_key(&row) {
                continue;
            }
            let Some(target) = self.edit_target() else {
                break;
            };
            let keys = match self.row_keys(row, &target.tab_key, target.page) {
                Ok(keys) => keys,
                Err(message) => {
                    self.show_notice(&message, cx);
                    break;
                }
            };
            self.pending_edits.retain(|(row_ix, _), _| *row_ix != row);
            self.pending_deletes.insert(row, keys);
            marked_existing += 1;
        }

        if removed_new > 0 {
            if self.rows.is_empty() {
                self.selected_row = 0;
            } else if self.selected_row >= self.rows.len() {
                self.selected_row = self.rows.len() - 1;
            }
            let clamped = self.selected_row;
            if let Some(grid) = self.grid.clone() {
                grid.update(cx, |table, cx| {
                    {
                        let delegate = table.delegate_mut();
                        delegate.selection.clear();
                        delegate.selected = clamped;
                    }
                    table.clear_selection(cx);
                });
            }
        }
        self.sync_flags(cx);
        if marked_existing > 1 {
            self.show_notice(
                &trf(
                    "已标记删除 {count} 行，按 ✓ 提交",
                    &[("count", marked_existing.to_string())],
                ),
                cx,
            );
        } else if removed_new > 1 && marked_existing == 0 {
            self.show_notice(
                &trf(
                    "已删除 {count} 行",
                    &[("count", removed_new.to_string())],
                ),
                cx,
            );
        }
        cx.notify();
    }

    pub(crate) fn discard_pending_changes(&mut self, cx: &mut Context<Self>) -> bool {
        let had_changes = self.has_pending_changes();
        if let Some(grid) = self.grid.clone() {
            grid.update(cx, |table, cx| {
                table.delegate_mut().editing = None;
                cx.notify();
            });
        }
        let target = self.edit_target();
        let edits: Vec<((usize, usize), PendingEdit)> = self.pending_edits.drain().collect();
        for ((row, col), edit) in edits {
            if target.as_ref().map_or(false, |target| {
                target.tab_key == edit.tab_key && target.page == edit.page
            }) {
                self.set_local_cell(row, col, edit.original.clone(), cx);
            }
        }
        let new_count = self.new_rows.len();
        if new_count > 0 {
            let keep = self.rows.len().saturating_sub(new_count);
            self.rows.truncate(keep);
            self.new_row_staged.retain(|(row, _)| *row < keep);
            if let Some(grid) = self.grid.clone() {
                grid.update(cx, |table, cx| {
                    let delegate = table.delegate_mut();
                    delegate.rows.truncate(keep);
                    delegate.clear_fit_widths();
                    cx.notify();
                });
            }
        }
        self.new_rows.clear();
        self.new_row_staged.clear();
        self.pending_deletes.clear();
        self.sync_flags(cx);
        cx.notify();
        had_changes
    }

    pub(crate) fn primary_key_values(
        &self,
        row: usize,
    ) -> Result<Vec<(String, String, CellValue)>, String> {
        let primary_count = self
            .column_meta
            .iter()
            .filter(|meta| meta.is_primary_key)
            .count();
        let mut keys = Vec::with_capacity(primary_count);
        for meta in self.column_meta.iter().filter(|meta| meta.is_primary_key) {
            let Some(index) = self.columns.iter().position(|name| name == &meta.name) else {
                continue;
            };
            let Some(value) = self
                .rows
                .get(row)
                .and_then(|cells| cells.get(index))
                .cloned()
            else {
                continue;
            };
            keys.push((meta.name.clone(), meta.data_type.clone(), value));
        }
        if primary_count == 0 || keys.len() != primary_count {
            return Err(tr("这张表没有主键，暂不支持编辑").to_string());
        }
        Ok(keys)
    }

    pub(crate) fn row_keys(
        &self,
        row: usize,
        tab_key: &str,
        page: usize,
    ) -> Result<Vec<(String, String, CellValue)>, String> {
        if let Some((_, edit)) = self.pending_edits.iter().find(|((row_ix, _), edit)| {
            *row_ix == row && edit.tab_key == tab_key && edit.page == page
        }) {
            return Ok(edit.keys.clone());
        }
        self.primary_key_values(row)
    }

    pub(crate) fn stage_cell_value(
        &mut self,
        row: usize,
        col: usize,
        value: CellValue,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.edit_target() else {
            return;
        };
        let tab_key = target.tab_key;
        let page = target.page;
        if self.pending_deletes.contains_key(&row) {
            return;
        }
        if self.new_rows.contains(&row) {
            self.new_row_staged.insert((row, col));
            self.set_local_cell(row, col, value, cx);
            cx.notify();
            return;
        }
        let Some(current) = self.rows.get(row).and_then(|cells| cells.get(col)).cloned() else {
            return;
        };
        let Some(column) = self.columns.get(col).cloned() else {
            return;
        };
        let column_type = self
            .column_meta
            .get(col)
            .map(|meta| meta.data_type.clone())
            .unwrap_or_default();
        let original = self
            .pending_edits
            .get(&(row, col))
            .filter(|edit| edit.tab_key == tab_key && edit.page == page)
            .map(|edit| edit.original.clone())
            .unwrap_or(current);
        let keys = match self.row_keys(row, &tab_key, page) {
            Ok(keys) => keys,
            Err(message) => {
                self.show_notice(&message, cx);
                return;
            }
        };
        self.pending_edits.remove(&(row, col));
        let display = if value == original {
            original
        } else {
            self.pending_edits.insert(
                (row, col),
                PendingEdit {
                    tab_key: tab_key.clone(),
                    page,
                    column,
                    column_type,
                    original: original.clone(),
                    value: value.clone(),
                    keys,
                },
            );
            value
        };
        self.set_local_cell(row, col, display, cx);
        self.sync_flags(cx);
        cx.notify();
    }

    pub(crate) fn cancel_pending_edits(&mut self, cx: &mut Context<Self>) {
        if self.discard_pending_changes(cx) {
            self.show_notice(tr("已取消修改"), cx);
        } else {
            self.show_notice(tr("没有待取消的修改"), cx);
        }
    }

    pub(crate) fn save_pending_edits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        if let Some(grid) = self.grid.clone() {
            self.commit_editing(&grid, cx);
        }
        let Some(target) = self.edit_target() else {
            if self.active_surface_read_only() {
                self.read_only_notice(cx);
            }
            return;
        };
        if target.connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        self.pending_edits
            .retain(|_, edit| edit.tab_key == target.tab_key && edit.page == target.page);
        if !self.has_pending_changes() {
            self.show_notice(tr("没有需要保存的修改"), cx);
            return;
        }
        let connection = target.connection.clone();
        let mut statements = Vec::new();

        let mut delete_rows: Vec<usize> = self.pending_deletes.keys().copied().collect();
        delete_rows.sort_unstable();
        for row in delete_rows {
            let Some(keys) = self.pending_deletes.get(&row) else {
                continue;
            };
            match delete_row_sql(&connection, &target.table, keys) {
                Ok(sql) => statements.push(sql),
                Err(message) => {
                    self.show_notice(&message, cx);
                    return;
                }
            }
        }

        let mut grouped: HashMap<
            usize,
            (Vec<(String, String, CellValue)>, Vec<(String, String, CellValue)>),
        > = HashMap::new();
        for ((row, _), edit) in &self.pending_edits {
            let group = grouped
                .entry(*row)
                .or_insert_with(|| (Vec::new(), edit.keys.clone()));
            group.0.push((
                edit.column.clone(),
                edit.column_type.clone(),
                edit.value.clone(),
            ));
        }
        for (_, (assignments, keys)) in grouped {
            match update_row_sql(&connection, &target.table, &assignments, &keys) {
                Ok(sql) => statements.push(sql),
                Err(message) => {
                    self.show_notice(&message, cx);
                    return;
                }
            }
        }

        let mut new_rows: Vec<usize> = self.new_rows.iter().copied().collect();
        new_rows.sort_unstable();
        for row in new_rows {
            let Some(values) = self.rows.get(row) else {
                continue;
            };
            let supplied: Vec<Option<CellValue>> = self
                .columns
                .iter()
                .enumerate()
                .map(|(col, _)| {
                    self.new_row_staged
                        .contains(&(row, col))
                        .then(|| values.get(col).cloned().unwrap_or_default())
                })
                .collect();
            match insert_row_sql_from_columns(
                &connection,
                &target.table,
                &self.columns,
                &self.column_meta,
                &supplied,
            ) {
                Ok(sql) => statements.push(sql),
                Err(message) => {
                    self.show_notice(&message, cx);
                    return;
                }
            }
        }

        let count = self.pending_edits.len() + self.pending_deletes.len() + self.new_rows.len();
        let statement_count = statements.len();
        let is_production = target.connection.is_production_database(&target.database);
        if self.preview_sql_before_save || is_production {
            let preview_text = statements
                .iter()
                .map(|stmt| format!("{stmt};"))
                .collect::<Vec<_>>()
                .join("\n");
            let app = cx.entity().downgrade();
            let database = target.database.clone();
            let schema = target.schema.clone();
            let table = target.table.clone();
            let connection_name = connection.name.clone();
            let is_query = target.is_query;
            window.open_dialog(cx, move |dialog, _window, cx| {
                let colors = cx.theme().colors;
                let fonts = crate::fonts::active(cx);
                let confirm_app = app.clone();
                let confirm_conn = connection.clone();
                let confirm_db = database.clone();
                let confirm_schema = schema.clone();
                let confirm_stmts = statements.clone();
                let target_line = format!("{connection_name} / {database} / {table}");
                let mut body = v_flex().gap_2().child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(target_line),
                );
                if is_production {
                    body = body.child(
                        div()
                            .w_full()
                            .p_2()
                            .rounded(px(ui::tokens::CONTROL_RADIUS))
                            .border_1()
                            .border_color(colors.danger.opacity(0.4))
                            .bg(colors.danger.opacity(0.08))
                            .text_xs()
                            .text_color(colors.danger)
                            .child(tr("警告：目标数据库位于生产环境，修改将立即生效。")),
                    );
                }
                body = body
                    .child(
                        div()
                            .text_sm()
                            .child(trf("即将执行以下 {count} 条修改语句，请确认：", &[("count", statement_count.to_string())])),
                    )
                    .child(
                        div()
                            .id("save-sql-preview")
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .p_2()
                            .rounded(px(ui::tokens::CONTROL_RADIUS))
                            .border_1()
                            .border_color(colors.border)
                            .bg(crate::theme::raised())
                            .font_family(fonts.query_family.clone())
                            .text_xs()
                            .child(preview_text.clone()),
                    );
                let footer = gpui_kit::component::dialog::DialogFooter::new()
                    .child(
                        Button::new("save-preview-cancel")
                            .outline()
                            .small()
                            .label(tr("取消"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("save-preview-confirm")
                            .primary()
                            .small()
                            .label(tr("确认提交"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let conn = confirm_conn.clone();
                                let db = confirm_db.clone();
                                let sc = confirm_schema.clone();
                                let stmts = confirm_stmts.clone();
                                let _ = confirm_app.update(cx, |this, cx| {
                                    this.execute_pending_statements(
                                        conn, db, sc, stmts, count, is_query, window, cx,
                                    );
                                });
                            }),
                    );
                dialog
                    .title(if is_production { tr("确认在生产环境保存修改") } else { tr("预览待提交 SQL") })
                    .w(px(520.))
                    .child(body)
                    .footer(footer)
            });
            return;
        }
        self.execute_pending_statements(
            connection,
            target.database,
            target.schema,
            statements,
            count,
            target.is_query,
            window,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_pending_statements(
        &mut self,
        connection: Connection,
        database: String,
        schema: String,
        statements: Vec<String>,
        count: usize,
        is_query: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let route = batch_save_route(statements.len());
        if route == BatchSaveRoute::Empty {
            return;
        }
        self.saving = true;
        let task_connection = connection.clone();
        let task_database = database.clone();
        let task_schema = schema.clone();
        let task_statements = statements.clone();
        let task = cx.background_executor().spawn(async move {
            match route {
                BatchSaveRoute::Single => {
                    let sql = task_statements.first().cloned().unwrap_or_default();
                    run_sql(&task_connection, &task_database, &task_schema, &sql, 1, None)?;
                    Ok::<(), String>(())
                }
                BatchSaveRoute::Transaction => {
                    // Atomic multi-row save: all statements commit or roll
                    // back together. Backends without rollbackable transactions
                    // are rejected by core, and we deliberately do NOT fall back
                    // to sequential auto-commit execution. Note that engines
                    // with implicit-commit DDL (for example MySQL) can still
                    // commit schema changes made inside a transaction even when
                    // a later statement fails; the batch is only atomic for
                    // engines whose transaction semantics cover these
                    // statements.
                    let payload = json!({
                        "connectionId": task_connection.id,
                        "database": task_database,
                        "schema": task_schema,
                        "statements": task_statements,
                    });
                    post_json(
                        &format!("{API}/api/query/execute-transaction"),
                        &payload,
                    )
                    .map(|_| ())
                }
                BatchSaveRoute::Empty => Ok(()),
            }
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        this.pending_edits.clear();
                        this.pending_deletes.clear();
                        this.new_rows.clear();
                        this.new_row_staged.clear();
                        this.sync_flags(cx);
                        this.show_notice(&trf("已保存 {count} 处修改", &[("count", count.to_string())]), cx);
                        if is_query {
                            this.run_query(window, cx);
                        } else {
                            this.load_active(window, cx);
                        }
                    }
                    // Pending edits and the staged grid values stay untouched
                    // so the person can fix the failing value and retry.
                    Err(error) => this.show_notice(&batch_save_error_message(&error), cx),
                }
            });
        })
        .detach();
    }

    pub(crate) fn filter_by_cell(
        &mut self,
        row: usize,
        col: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.show_query {
            return;
        }
        let Some(tab) = self.active.and_then(|index| self.tabs.get(index)).cloned() else {
            return;
        };
        let Some(connection) = self
            .connections
            .iter()
            .find(|item| item.id == tab.connection_id)
        else {
            return;
        };
        let Some(value) = self.rows.get(row).and_then(|cells| cells.get(col)).cloned() else {
            return;
        };
        let Some(column) = self.columns.get(col).cloned() else {
            return;
        };
        let column_type = self
            .column_meta
            .get(col)
            .map(|meta| meta.data_type.clone())
            .unwrap_or_default();
        let clause = filter_by_cell_clause(connection, &column, &column_type, &value);
        self.guard_table_reload(window, cx, move |this, window, cx| {
            this.filters_visible = true;
            this.table_where
                .update(cx, |state, cx| state.set_value(clause.clone(), window, cx));
            this.where_value = clause.clone();
            this.where_open = false;
            this.table_page = 1;
            this.load_active_inner(PageLoadMode::Current { preserve_total: false }, window, cx);
        });
    }

    pub(crate) fn sort_by_cell(
        &mut self,
        col: usize,
        ascending: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.show_query {
            return;
        }
        let Some(tab) = self.active.and_then(|index| self.tabs.get(index)).cloned() else {
            return;
        };
        let Some(connection) = self
            .connections
            .iter()
            .find(|item| item.id == tab.connection_id)
        else {
            return;
        };
        let Some(column) = self.columns.get(col).cloned() else {
            return;
        };
        let clause = format!(
            "{} {}",
            connection.quote(&column),
            if ascending { "ASC" } else { "DESC" }
        );
        self.guard_table_reload(window, cx, move |this, window, cx| {
            this.filters_visible = true;
            this.table_order
                .update(cx, |state, cx| state.set_value(clause.clone(), window, cx));
            this.order_value = clause.clone();
            this.order_open = false;
            this.table_page = 1;
            // The header draws its arrow from the delegate, so recording the key
            // here is what makes the column say it is the one in the ORDER BY. The
            // order clause is a single key, so this replaces rather than appends.
            if let Some(grid) = this.grid.clone() {
                grid.update(cx, |state, cx| {
                    state.delegate_mut().sort_keys = vec![(col, ascending)];
                    cx.notify();
                });
            }
            this.load_active_inner(PageLoadMode::Current { preserve_total: false }, window, cx);
        });
    }

    /// One click on a header's sort glyph walks default -> ascending ->
    /// descending -> default. The column header itself stays a selection
    /// target; only the glyph sorts.
    pub(crate) fn cycle_sort(&mut self, col: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_query {
            return;
        }
        let Some(grid) = self.grid.clone() else {
            return;
        };
        let current = grid
            .read(cx)
            .delegate()
            .sort_keys
            .iter()
            .rev()
            .find(|(key, _)| *key == col)
            .map(|(_, ascending)| *ascending);
        match current {
            None => self.sort_by_cell(col, true, window, cx),
            Some(true) => self.sort_by_cell(col, false, window, cx),
            Some(false) => self.clear_sort(window, cx),
        }
    }

    /// Return one table to its unsorted ORDER BY. The header's third glyph
    /// state is this, not a third SQL direction.
    pub(crate) fn clear_sort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_query {
            return;
        }
        self.guard_table_reload(window, cx, |this, window, cx| {
            this.table_order
                .update(cx, |state, cx| state.set_value("", window, cx));
            this.order_value.clear();
            this.order_open = false;
            this.table_page = 1;
            if let Some(grid) = this.grid.clone() {
                grid.update(cx, |state, cx| {
                    state.delegate_mut().sort_keys.clear();
                    cx.notify();
                });
            }
            this.load_active_inner(PageLoadMode::Current { preserve_total: false }, window, cx);
        });
    }

    pub(crate) fn clear_where(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_query {
            return;
        }
        self.guard_table_reload(window, cx, |this, window, cx| {
            this.table_where
                .update(cx, |state, cx| state.set_value("", window, cx));
            this.where_value.clear();
            this.where_open = false;
            this.table_page = 1;
            this.load_active_inner(PageLoadMode::Current { preserve_total: false }, window, cx);
        });
    }

    pub(crate) fn remove_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_query {
            return;
        }
        self.guard_table_reload(window, cx, |this, window, cx| {
            this.table_where
                .update(cx, |state, cx| state.set_value("", window, cx));
            this.table_order
                .update(cx, |state, cx| state.set_value("", window, cx));
            this.where_value.clear();
            this.order_value.clear();
            this.where_open = false;
            this.order_open = false;
            this.table_page = 1;
            this.table_has_more = false;
            this.table_total_rows = None;
            if let Some(grid) = this.grid.clone() {
                grid.update(cx, |state, cx| {
                    state.delegate_mut().sort_keys.clear();
                    cx.notify();
                });
            }
            this.load_active_inner(PageLoadMode::Current { preserve_total: false }, window, cx);
        });
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_epoch = self.load_epoch.wrapping_add(1);
        let epoch = self.load_epoch;
        let open_connections = self.open_connections.clone();
        let open_databases = self.open_databases.clone();
        let task = crate::api::spawn(cx, move || {
            let connections = fetch_connections()?;
            let valid: HashSet<String> = connections
                .iter()
                .map(|connection| connection.id.clone())
                .collect();
            let mut databases = HashMap::new();
            let mut schemas = HashMap::new();
            let mut tables = HashMap::new();
            let mut has_tables = HashMap::new();
            for connection_id in open_connections {
                if !valid.contains(&connection_id) {
                    continue;
                }
                if let Ok(list) = fetch_databases(&connection_id) {
                    databases.insert(connection_id, list);
                }
            }
            for key in open_databases {
                let Some((connection_id, database)) = key.split_once('|') else {
                    continue;
                };
                if !databases
                    .get(connection_id)
                    .is_some_and(|list| list.iter().any(|item| item == database))
                {
                    continue;
                }
                let default_schema = connections
                    .iter()
                    .find(|connection| connection.id == connection_id)
                    .and_then(|connection| connection.default_schema.clone());
                let schema_key = format!("{connection_id}|{database}");
                let schema = default_schema
                    .or_else(|| {
                        fetch_schemas(connection_id, database)
                            .ok()
                            .and_then(|list| list.into_iter().next())
                    })
                    .unwrap_or_else(|| database.to_string());
                if let Ok(list) = fetch_tables(connection_id, database, &schema) {
                    has_tables.insert(key.clone(), !list.is_empty());
                    tables.insert(key.clone(), list);
                }
                if let Ok(list) = fetch_schemas(connection_id, database) {
                    schemas.insert(schema_key, list);
                }
            }
            Ok::<_, String>((connections, databases, schemas, tables, has_tables))
        });
        crate::api::after(cx, task, move |this, cx, result| {
            if this.load_epoch != epoch {
                return;
            }
            match result {
                Ok((connections, databases, schemas, tables, has_tables)) => {
                    this.connections = connections;
                    this.error = None;
                    if crate::connections::ensure_default_connection_profiles(
                        &this.connections,
                        &mut this.connection_profiles,
                    ) {
                        this.persist_sidebar_layout(cx);
                    }
                    let valid: HashSet<String> = this
                        .connections
                        .iter()
                        .map(|connection| connection.id.clone())
                        .collect();
                    this.open_connections.retain(|id| valid.contains(id));
                    this.databases = databases;
                    this.schemas = schemas;
                    this.tables = tables;
                    this.database_has_tables = has_tables;
                }
                Err(message) => this.error = Some(message),
            }
            this.refresh_empty_database_status(cx);
            cx.notify();
        });
    }

    /// Section header above the connection tree: title on the left, search and
    /// connection actions on the right. Clicking search swaps the whole row for
    /// an input, matching the reference layout.
    /// One glyph in the search row. A `Button` rather than a bare div so the
    /// tooltip is anchored to the glyph and offset below it, the way the
    /// reference's hints sit.
    pub(crate) fn search_action(
        cx: &App,
        id: &'static str,
        label: impl Into<gpui_kit::SharedString>,
        glyph: Icon,
        on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> gpui_kit::AnyElement {
        ui::tooltip::tipped(
            id,
            label,
            ui::button::icon_button(
                id,
                glyph.with_size(px(16.)).into_any_element(),
                cx.theme().colors,
                on_click,
            ),
        )
    }

    /// Whether anything in the tree is expanded, which decides what the
    /// expand/collapse control does and which glyph it shows.
    pub(crate) fn tree_has_open_rows(&self) -> bool {
        !self.open_connections.is_empty() || !self.open_databases.is_empty()
    }

    /// Open every group and every connection at once.
    pub(crate) fn expand_all_tree(&mut self, cx: &mut Context<Self>) {
        self.open_folders = self
            .folders
            .iter()
            .map(|folder| folder.id.clone())
            .collect();
        for connection in &self.connections {
            self.open_connections.insert(connection.id.clone());
        }
        // A connection opened this way still needs its databases; the tree
        // asks for them the first time it draws the node.
        for connection in self.connections.clone() {
            if self.databases.contains_key(&connection.id) {
                continue;
            }
            let id = connection.id.clone();
            let fetch_id = id.clone();
            let task = crate::api::spawn(cx, move || fetch_databases(&fetch_id));
            crate::api::after(cx, task, move |this, cx, result| {
                if let Ok(list) = result {
                    this.databases.insert(id, list);
                    cx.notify();
                }
            });
        }
        cx.notify();
    }

    /// Close every open connection node, leaving groups and tabs alone.
    pub(crate) fn close_all_connections(&mut self, cx: &mut Context<Self>) {
        self.open_connections.clear();
        self.open_databases.clear();
        self.selected = None;
        self.cancel_running_query();
        cx.notify();
    }

    /// Fold every open connection and database back up.
    pub(crate) fn collapse_all_tree(&mut self, cx: &mut Context<Self>) {
        self.open_connections.clear();
        self.open_databases.clear();
        self.open_folders.clear();
        self.selected = None;
        cx.notify();
    }

    pub(crate) fn connections_header(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        // A flat row on the sidebar's own surface: no card, no rounded frame.
        h_flex()
            .w_full()
            .h_9()
            .flex_none()
            .items_center()
            .gap_2()
            .px_3()
            .border_b_1()
            .border_color(colors.border)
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
                        .text_sm()
                        .cleanable(false),
                ),
            )
            // Clear first, then the expand/collapse toggle, then the rest.
            .child(Self::search_action(
                cx,
                "sidebar-clear-filter",
                tr("清除筛选"),
                Icon::new(AssetIcon::X).text_color(muted),
                cx.listener(|this, _, window, cx| {
                    this.search
                        .update(cx, |state, cx| state.set_value("", window, cx));
                    this.filter.clear();
                    this.search_open = false;
                    cx.notify();
                }),
            ))
            // One control, two glyphs: the icon shows what the click will do.
            .child(if self.tree_has_open_rows() {
                Self::search_action(
                    cx,
                    "sidebar-collapse-tree",
                    tr("全部折叠"),
                    Icon::new(AssetIcon::ChevronsUpDown).text_color(muted),
                    cx.listener(|this, _, _, cx| this.collapse_all_tree(cx)),
                )
            } else {
                Self::search_action(
                    cx,
                    "sidebar-expand-tree",
                    tr("全部展开"),
                    Icon::new(AssetIcon::ChevronsDownUp).text_color(muted),
                    cx.listener(|this, _, _, cx| this.expand_all_tree(cx)),
                )
            })
            .child(Self::search_action(
                cx,
                "sidebar-new-connection",
                tr("新建连接"),
                Icon::new(AssetIcon::Plug).text_color(muted),
                cx.listener(|this, _, window, cx| this.open_connection_dialog(window, cx)),
            ))
            .into_any_element()
    }

    pub(crate) fn show_notice(&mut self, message: &str, cx: &mut Context<Self>) {
        self.notice = Some(message.to_string());
        self.notice_id = self.notice_id.wrapping_add(1);
        let id = self.notice_id;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = weak.update(cx, |this, cx| {
                if this.notice_id == id {
                    this.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_width_dialog(
        &mut self,
        target: WidthTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(grid) = self.grid.clone() else {
            return;
        };
        let value = {
            let table = grid.read(cx);
            let delegate = table.delegate();
            match target {
                WidthTarget::Column(data) => delegate.column_width(data, cx),
                WidthTarget::All => (0..delegate.columns.len())
                    .find(|data| !delegate.hidden.contains(data))
                    .map(|data| delegate.column_width(data, cx))
                    .unwrap_or(120.),
                WidthTarget::RowHeight => self.grid_row_height * self.grid_zoom,
            }
        };
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(format!("{:.0}", value), window, cx);
            state
        });
        input.update(cx, |state, cx| state.focus(window, cx));
        self.width_dialog = Some(WidthDialog {
            target,
            input,
            error: None,
        });
        self.open_width_dialog_window(window, cx);
        cx.notify();
    }

    pub(crate) fn apply_width_dialog(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(dialog) = self.width_dialog.as_ref() else {
            return false;
        };
        let target = dialog.target;
        let input = dialog.input.clone();
        let raw = input.read(cx).value().trim().to_string();
        let min = match target {
            WidthTarget::RowHeight => 16.,
            _ => 40.,
        };
        let parsed = raw.parse::<f32>().ok().filter(|value| *value >= min);
        let Some(value) = parsed else {
            if let Some(dialog) = self.width_dialog.as_mut() {
                dialog.error = Some(trf("请输入不小于 {min} 的数字", &[("min", min.to_string())]));
            }
            cx.notify();
            return false;
        };
        let zoom = self.grid_zoom.max(0.1);
        let base = value / zoom;
        if matches!(target, WidthTarget::RowHeight) {
            self.grid_row_height = base.clamp(16., 120.);
            cx.notify();
            return true;
        }
        let Some(grid) = self.grid.clone() else {
            return false;
        };
        grid.update(cx, |table, cx| {
            {
                let delegate = table.delegate();
                let zoom = delegate.zoom.max(0.1);
                // A typed width below the measured header would only be
                // ellipsized back to this floor, so store the floor itself.
                let floor = |data: usize| match delegate.show_types {
                    true => delegate.header_min_width(data, cx) / zoom,
                    false => 0.,
                };
                match target {
                    WidthTarget::Column(data) => {
                        delegate.widths.borrow_mut().insert(data, base.max(floor(data)));
                    }
                    WidthTarget::All => {
                        let visible: Vec<usize> = (0..delegate.columns.len())
                            .filter(|data| !delegate.hidden.contains(data))
                            .collect();
                        let mut widths = delegate.widths.borrow_mut();
                        for data in visible {
                            widths.insert(data, base.max(floor(data)));
                        }
                    }
                    WidthTarget::RowHeight => {}
                }
            }
            table.refresh(cx);
            cx.notify();
        });
        true
    }

    pub(crate) fn toggle_column_hidden(
        &mut self,
        data_col: usize,
        hidden: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(grid) = self.grid.clone() else {
            return;
        };
        let mut delegate = grid.read(cx).delegate().clone();
        // A hidden column cannot stay in the pinned block; the visible set is
        // captured before the column leaves the display so the block shrinks
        // by exactly that column.
        let mut pinned = delegate.frozen_visible();
        if hidden {
            pinned.retain(|index| *index != data_col);
            delegate.hidden.insert(data_col);
        } else {
            delegate.hidden.remove(&data_col);
            pinned = delegate.frozen_visible();
        }
        delegate.set_frozen(pinned);
        self.install_grid(delegate, window, cx);
        cx.notify();
    }

    pub(crate) fn export_selected_rows(
        &mut self,
        mut rows: Vec<usize>,
        format: ExportFormat,
        cx: &mut Context<Self>,
    ) {
        rows.sort_unstable();
        rows.dedup();
        let selected_rows: Vec<Vec<CellValue>> = rows
            .into_iter()
            .filter_map(|row| self.rows.get(row).cloned())
            .collect();
        if selected_rows.is_empty() || self.columns.is_empty() {
            self.show_notice(tr("没有可导出的数据"), cx);
            return;
        }
        let (connection, table) = if let Some(tab) = self
            .active
            .and_then(|index| self.tabs.get(index))
            .filter(|tab| tab.kind == TabKind::Table)
            .cloned()
        {
            let Some(connection) = self
                .connections
                .iter()
                .find(|item| item.id == tab.connection_id)
                .cloned()
            else {
                self.show_notice(tr("连接不可用"), cx);
                return;
            };
            (connection, tab.table)
        } else if let Some((connection, _, _)) = self.query_target() {
            let table = self
                .query_edit
                .as_ref()
                .map(|target| target.table.clone())
                .or_else(|| {
                    self.query_info
                        .as_ref()
                        .and_then(|info| sql_tables(&info.sql).into_iter().next())
                })
                .unwrap_or_else(|| "query_result".to_string());
            (connection, table)
        } else {
            self.show_notice(tr("连接不可用"), cx);
            return;
        };

        let data = TableData {
            columns: self.columns.clone(),
            column_types: self
                .column_meta
                .iter()
                .map(|meta| meta.data_type.clone())
                .collect(),
            rows: selected_rows,
            has_more: false,
            total_rows: None,
            affected_rows: None,
            truncated: false,
            messages: Vec::new(),
        };
        let file_name = format!("{}_selected.{}", safe_export_stem(&table), format.extension());
        let directory = export_directory();
        let receiver = cx.prompt_for_new_path(&directory, Some(&file_name));
        cx.spawn(async move |weak, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                Ok(Err(error)) => {
                    let _ = weak.update(cx, |this, cx| {
                        this.show_notice(&trf("导出失败: {error}", &[("error", error.to_string())]), cx)
                    });
                    return;
                }
                Err(_) => return,
            };
            let task = cx.background_executor().spawn(async move {
                let count = data.rows.len();
                write_export(&path, format, &data, &table, &connection)?;
                Ok::<usize, String>(count)
            });
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(count) => this.show_notice(&trf("已导出 {count} 行", &[("count", count.to_string())]), cx),
                Err(error) => this.show_notice(&trf("导出失败: {error}", &[("error", error.to_string())]), cx),
            });
        })
        .detach();
    }

    pub(crate) fn export_table(
        &mut self,
        format: ExportFormat,
        all_pages: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active.and_then(|index| self.tabs.get(index)).cloned() else {
            self.show_notice(tr("没有可导出的表"), cx);
            return;
        };
        if tab.kind != TabKind::Table {
            self.show_notice(tr("没有可导出的表"), cx);
            return;
        }
        let Some(connection) = self
            .connections
            .iter()
            .find(|item| item.id == tab.connection_id)
            .cloned()
        else {
            self.show_notice(tr("连接不可用"), cx);
            return;
        };
        let columns = self.columns.clone();
        let rows = self.rows.clone();
        let column_types = self
            .column_meta
            .iter()
            .map(|meta| meta.data_type.clone())
            .collect::<Vec<_>>();
        let table_columns = self
            .column_meta
            .iter()
            .map(|meta| meta.name.clone())
            .collect::<Vec<_>>();
        let where_clause = self.table_where.read(cx).value().trim().to_string();
        let order_clause = self.table_order.read(cx).value().trim().to_string();
        let page = self.table_page;
        let suffix = if all_pages {
            String::new()
        } else {
            format!("_page{page}")
        };
        let file_name = format!(
            "{}{}.{}",
            safe_export_stem(&tab.table),
            suffix,
            format.extension()
        );
        let directory = export_directory();
        let receiver = cx.prompt_for_new_path(&directory, Some(&file_name));
        cx.spawn(async move |weak, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                Ok(Err(error)) => {
                    let _ = weak.update(cx, |this, cx| {
                        this.show_notice(&trf("导出失败: {error}", &[("error", error.to_string())]), cx)
                    });
                    return;
                }
                Err(_) => return,
            };
            let table = tab.table.clone();
            let task = cx.background_executor().spawn(async move {
                let data = if all_pages {
                    fetch_all_rows(
                        &connection,
                        &tab.database,
                        &tab.schema,
                        &table,
                        &table_columns,
                        &where_clause,
                        &order_clause,
                    )?
                } else {
                    TableData {
                        columns,
                        column_types,
                        rows,
                        has_more: false,
                        total_rows: None,
                        affected_rows: None,
                        truncated: false,
                        messages: Vec::new(),
                    }
                };
                let count = data.rows.len();
                write_export(&path, format, &data, &table, &connection)?;
                Ok::<usize, String>(count)
            });
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(count) => this.show_notice(&trf("已导出 {count} 行", &[("count", count.to_string())]), cx),
                Err(error) => this.show_notice(&trf("导出失败: {error}", &[("error", error.to_string())]), cx),
            });
        })
        .detach();
    }

    pub(crate) fn export_query(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        if self.columns.is_empty() {
            self.show_notice(tr("没有可导出的查询结果"), cx);
            return;
        }
        let Some((connection, _, _)) = self.query_target() else {
            self.show_notice(tr("连接不可用"), cx);
            return;
        };
        let table = self
            .query_edit
            .as_ref()
            .map(|target| target.table.clone())
            .or_else(|| {
                self.query_info
                    .as_ref()
                    .and_then(|info| sql_tables(&info.sql).into_iter().next())
            })
            .unwrap_or_else(|| "query_result".to_string());
        let file_name = format!("{}.{}", safe_export_stem(&table), format.extension());
        let data = TableData {
            columns: self.columns.clone(),
            column_types: self
                .column_meta
                .iter()
                .map(|meta| meta.data_type.clone())
                .collect(),
            rows: self.rows.clone(),
            has_more: false,
            total_rows: None,
            affected_rows: None,
            truncated: false,
            messages: Vec::new(),
        };
        let directory = export_directory();
        let receiver = cx.prompt_for_new_path(&directory, Some(&file_name));
        cx.spawn(async move |weak, cx| {
            let path = match receiver.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                Ok(Err(error)) => {
                    let _ = weak.update(cx, |this, cx| {
                        this.show_notice(&trf("导出失败: {error}", &[("error", error.to_string())]), cx)
                    });
                    return;
                }
                Err(_) => return,
            };
            let count = data.rows.len();
            let task = cx.background_executor().spawn(async move {
                write_export(&path, format, &data, &table, &connection)?;
                Ok::<usize, String>(count)
            });
            let result = task.await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(count) => this.show_notice(&trf("已导出 {count} 行", &[("count", count.to_string())]), cx),
                Err(error) => this.show_notice(&trf("导出失败: {error}", &[("error", error.to_string())]), cx),
            });
        })
        .detach();
    }

    pub(crate) fn open_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_running_query();
        self.hide_props_now(cx);
        self.close_query_menus();
        let (connection_id, database, schema) = self.new_query_target(cx);
        self.push_query(connection_id, database, schema, tr("查询"), "", window, cx);
    }

    pub(crate) fn open_query_for_connection(
        &mut self,
        connection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_running_query();
        self.hide_props_now(cx);
        self.close_query_menus();
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            return;
        };
        let database = self
            .databases
            .get(connection_id)
            .and_then(|databases| databases.first())
            .cloned()
            .or_else(|| {
                connection
                    .config
                    .get("database")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let schema = connection
            .default_schema
            .clone()
            .unwrap_or_else(|| database.clone());
        self.push_query(connection.id, database, schema, tr("查询"), "", window, cx);
    }

    pub(crate) fn open_command_line(
        &mut self,
        connection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_running_query();
        self.hide_props_now(cx);
        self.close_query_menus();
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            return;
        };
        let database = self
            .databases
            .get(connection_id)
            .and_then(|databases| databases.first())
            .cloned()
            .or_else(|| {
                connection
                    .config
                    .get("database")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let schema = connection
            .default_schema
            .clone()
            .unwrap_or_else(|| database.clone());
        self.push_query(connection.id, database, schema, tr("命令行"), "", window, cx);
    }

    pub(crate) fn push_query(
        &mut self,
        connection_id: String,
        database: String,
        schema: String,
        title_prefix: &str,
        sql: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.next_query += 1;
        let number = self.next_query;
        // The surface in front is losing the shared result fields to this new
        // query; keep what it had before switching away.
        self.save_active_query_result();
        self.save_active_table_result();
        let sql = sql.to_string();
        let table_key = format!("{connection_id}|{database}");
        let needs_tables = !database.is_empty() && !self.tables.contains_key(&table_key);
        let fetch_id = connection_id.clone();
        let fetch_database = database.clone();
        let fetch_schema = schema.clone();
        // The query editor is the library's code editor with this app's SQL
        // completion list. The list is shared, not copied, so a table fetched
        // after this tab opened is completable without a message between them.
        self.refresh_sql_suggestions(cx);
        let suggestions = self.sql_suggestions.clone();
        let saved_sql = sql.clone();
        let editor = ui::sql_editor::new_state(
            sql,
            tr("写 SQL…"),
            Some(suggestions),
            true,
            window,
            cx,
        );
        let query_key = format!("query-{number}");
        let changed_key = query_key.clone();
        cx.subscribe(&editor, move |this, _state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && this.show_query
                && this
                    .active_query
                    .and_then(|index| this.queries.get(index))
                    .is_some_and(|query| query.key == changed_key)
            {
                this.prefetch_active_query_columns(cx);
                // Keep the tab strip's dirty dot in sync while typing.
                cx.notify();
            }
        })
        .detach();
        // The editor also emits the edit batch; using it as a second trigger
        // keeps table columns current even if a host only forwards this event.
        let edits_key = query_key.clone();
        cx.subscribe(&editor, move |this, _state, _event: &InputEditsEvent, cx| {
            if this.show_query
                && this
                    .active_query
                    .and_then(|index| this.queries.get(index))
                    .is_some_and(|query| query.key == edits_key)
            {
                this.prefetch_active_query_columns(cx);
            }
        })
        .detach();
        self.queries.push(QueryTab {
            key: query_key.clone(),
            title: format!("{title_prefix} {number}"),
            editor,
            connection_id,
            database,
            schema,
            table: String::new(),
            file_path: None,
            saved_sql,
            result: None,
        });
        self.active_query = Some(self.queries.len() - 1);
        let query_index = self.queries.len() - 1;
        self.show_query = true;
        self.apply_query_result(None);
        self.prefetch_active_query_columns(cx);
        self.tab_scroll
            .scroll_to_item(self.tabs.len() + self.queries.len() - 1);
        if needs_tables {
            let fetch_key = table_key.clone();
            let task = crate::api::spawn(cx, move || {
                fetch_tables(&fetch_id, &fetch_database, &fetch_schema)
            });
            crate::api::after(cx, task, move |this, cx, result| {
                if !this
                    .queries
                    .get(query_index)
                    .is_some_and(|query| query.key == query_key)
                {
                    return;
                }
                if let Ok(list) = result {
                    this.database_has_tables
                        .insert(fetch_key.clone(), !list.is_empty());
                    this.tables.insert(fetch_key, list.clone());
                    // The table list is what the editor completes from.
                    {
                        let mut suggestions = this.sql_suggestions.borrow_mut();
                        for table in &list {
                            if !suggestions.iter().any(|(text, _)| text == table) {
                                suggestions.push((table.clone(), "table".to_string()));
                            }
                        }
                    }
                    cx.notify();
                }
            });
        }
        cx.notify();
    }

    /// Connection the query runs against: the active query tab, else the
    /// active table tab, else the first connection.
    pub(crate) fn query_target(&self) -> Option<(Connection, String, String)> {
        if self.show_query {
            if let Some(query) = self.active_query.and_then(|index| self.queries.get(index)) {
                if !query.connection_id.is_empty() {
                    if let Some(connection) = self
                        .connections
                        .iter()
                        .find(|item| item.id == query.connection_id)
                    {
                        return Some((
                            connection.clone(),
                            query.database.clone(),
                            query.schema.clone(),
                        ));
                    }
                }
            }
        }
        let tab = self.active.and_then(|index| self.tabs.get(index));
        if let Some(tab) = tab {
            let connection = self
                .connections
                .iter()
                .find(|item| item.id == tab.connection_id)?
                .clone();
            return Some((connection, tab.database.clone(), tab.schema.clone()));
        }
        let connection = self.connections.first()?.clone();
        let database = self
            .databases
            .get(&connection.id)
            .and_then(|list| list.last())
            .cloned()
            .unwrap_or_default();
        let schema = connection
            .default_schema
            .clone()
            .unwrap_or_else(|| database.clone());
        Some((connection, database, schema))
    }

    pub(crate) fn ensure_databases(
        &mut self,
        connection_id: &str,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        if connection_id.is_empty() {
            return Vec::new();
        }
        if !self.databases.contains_key(connection_id) {
            let id = connection_id.to_string();
            let apply_id = id.clone();
            let task = crate::api::spawn(cx, move || fetch_databases(&id));
            crate::api::after(cx, task, move |this, cx, result| {
                if let Ok(list) = result {
                    this.databases.insert(apply_id, list);
                    cx.notify();
                }
            });
        }
        self.databases
            .get(connection_id)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn ensure_schemas(
        &mut self,
        connection_id: &str,
        database: &str,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        if connection_id.is_empty() || database.is_empty() {
            return Vec::new();
        }
        let key = format!("{connection_id}|{database}");
        if !self.schemas.contains_key(&key) {
            let fetch_id = connection_id.to_string();
            let fetch_database = database.to_string();
            let apply_key = key.clone();
            let task = crate::api::spawn(cx, move || fetch_schemas(&fetch_id, &fetch_database));
            crate::api::after(cx, task, move |this, cx, result| {
                if let Ok(list) = result {
                    this.schemas.insert(apply_key, list);
                    cx.notify();
                }
            });
        }
        self.schemas.get(&key).cloned().unwrap_or_default()
    }

    /// MySQL-style connections use the database name as the schema; others
    /// fall back to the connection default, then the first server schema.
    pub(crate) fn resolve_query_schema(
        &mut self,
        connection: &Connection,
        database: &str,
        cx: &mut Context<Self>,
    ) -> String {
        if database.is_empty() {
            return String::new();
        }
        let schemas = self.ensure_schemas(&connection.id, database, cx);
        if schemas.iter().any(|item| item == database) {
            return database.to_string();
        }
        connection
            .default_schema
            .clone()
            .filter(|schema| !schema.is_empty())
            .or_else(|| schemas.first().cloned())
            .unwrap_or_else(|| database.to_string())
    }

    pub(crate) fn new_query_target(&mut self, cx: &mut Context<Self>) -> (String, String, String) {
        let Some((connection, mut database, mut schema)) = self.query_target() else {
            return (String::new(), String::new(), String::new());
        };
        if database.is_empty() {
            database = self
                .ensure_databases(&connection.id, cx)
                .last()
                .cloned()
                .unwrap_or_default();
        } else {
            self.ensure_databases(&connection.id, cx);
        }
        self.ensure_schemas(&connection.id, &database, cx);
        if schema.is_empty() {
            schema = self.resolve_query_schema(&connection, &database, cx);
        }
        (connection.id, database, schema)
    }

    pub(crate) fn format_query_sql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(query) = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .cloned()
        else {
            return;
        };
        let sql = query.editor.read(cx).value().to_string();
        if sql.trim().is_empty() {
            return;
        }
        let db_type = self
            .connections
            .iter()
            .find(|item| item.id == query.connection_id)
            .map(|item| item.db_type.clone())
            .unwrap_or_default();
        let formatted = format_sql_text(&sql, &db_type);
        query.editor.update(cx, |state, cx| {
            state.set_value(&formatted, window, cx);
            let end = state.text().len();
            state.set_selected_range(end..end, cx);
        });
        self.result_tab = ResultTab::Results;
        cx.notify();
    }

    pub(crate) fn close_query_menus(&mut self) {
        self.query_connection_open = false;
        self.query_database_open = false;
        self.query_table_open = false;
    }

    pub(crate) fn set_query_connection(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.active_query else {
            return;
        };
        let Some(connection) = self
            .connections
            .iter()
            .find(|item| item.id == connection_id)
            .cloned()
        else {
            return;
        };
        let database = self
            .ensure_databases(&connection.id, cx)
            .last()
            .cloned()
            .unwrap_or_default();
        let schema = self.resolve_query_schema(&connection, &database, cx);
        let key = format!("{}|{}", connection.id, database);
        let fetch_key = key.clone();
        let fetch_id = connection.id.clone();
        let fetch_database = database.clone();
        let check_id = fetch_id.clone();
        let check_database = fetch_database.clone();
        let task_schema = schema.clone();
        if !self.tables.contains_key(&key) {
            let task = crate::api::spawn(cx, move || {
                fetch_tables(&fetch_id, &fetch_database, &task_schema)
            });
            crate::api::after(cx, task, move |this, cx, result| {
                if this.queries.get(index).is_some_and(|query| {
                    query.connection_id != check_id || query.database != check_database
                }) {
                    return;
                }
                if let Ok(list) = result {
                    this.database_has_tables
                        .insert(fetch_key.clone(), !list.is_empty());
                    this.tables.insert(fetch_key, list);
                    // Every table of the chosen database is completable, not
                    // only the ones already opened: a query is written before
                    // its tables are visited.
                    this.refresh_sql_suggestions(cx);
                    cx.notify();
                }
            });
        }
        if let Some(query) = self.queries.get_mut(index) {
            query.connection_id = connection.id;
            query.database = database;
            query.schema = schema;
            query.table = String::new();
        }
        self.prefetch_active_query_columns(cx);
        self.close_query_menus();
        cx.notify();
    }

    pub(crate) fn set_query_database(&mut self, database: &str, cx: &mut Context<Self>) {
        let Some(index) = self.active_query else {
            return;
        };
        let Some(query) = self.queries.get(index).cloned() else {
            return;
        };
        let Some(connection) = self
            .connections
            .iter()
            .find(|item| item.id == query.connection_id)
            .cloned()
        else {
            return;
        };
        let schema = self.resolve_query_schema(&connection, database, cx);
        let key = format!("{}|{}", query.connection_id, database);
        let fetch_key = key.clone();
        let fetch_id = query.connection_id.clone();
        let fetch_database = database.to_string();
        let check_id = fetch_id.clone();
        let check_database = fetch_database.clone();
        let task_schema = schema.clone();
        if !self.tables.contains_key(&key) {
            let task = crate::api::spawn(cx, move || {
                fetch_tables(&fetch_id, &fetch_database, &task_schema)
            });
            crate::api::after(cx, task, move |this, cx, result| {
                if this.queries.get(index).is_some_and(|query| {
                    query.connection_id != check_id || query.database != check_database
                }) {
                    return;
                }
                if let Ok(list) = result {
                    this.database_has_tables
                        .insert(fetch_key.clone(), !list.is_empty());
                    this.tables.insert(fetch_key, list);
                    this.refresh_sql_suggestions(cx);
                    cx.notify();
                }
            });
        }
        if let Some(query) = self.queries.get_mut(index) {
            query.database = database.to_string();
            query.schema = schema;
            query.table = String::new();
        }
        self.prefetch_active_query_columns(cx);
        self.close_query_menus();
        cx.notify();
    }

    pub(crate) fn set_query_table(&mut self, table: &str, cx: &mut Context<Self>) {
        let Some(index) = self.active_query else {
            return;
        };
        if let Some(query) = self.queries.get_mut(index) {
            query.table = table.to_string();
        }
        self.close_query_menus();
        cx.notify();
    }

    pub(crate) fn refresh_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_query {
            self.run_query(window, cx);
        } else {
            self.load_active(window, cx);
        }
    }

    pub(crate) fn run_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_query_inner(None, true, false, true, window, cx);
    }

    /// The vocabulary the SQL editor completes from: the language keywords,
    /// every table this session has listed, the columns of tables named in the
    /// active query, and the columns of the grid in front.
    pub(crate) fn sql_suggestion_items(&self, cx: &App) -> Vec<(String, String)> {
        fn push(
            items: &mut Vec<(String, String)>,
            seen: &mut HashSet<String>,
            label: &str,
            detail: String,
        ) {
            if seen.insert(label.to_string()) {
                items.push((label.to_string(), detail));
            }
        }

        let mut items = Vec::new();
        let mut seen = HashSet::new();
        for keyword in SQL_KEYWORDS {
            // The list repeats a word or two (ALL is a keyword in two clauses);
            // an offer list that shows one word twice reads as a bug.
            push(&mut items, &mut seen, keyword, "keyword".to_string());
        }
        for tables in self.tables.values() {
            for table in tables {
                push(&mut items, &mut seen, table, "table".to_string());
            }
        }
        if self.show_query {
            if let Some(query) = self.active_query.and_then(|index| self.queries.get(index)) {
                for table in ui::sql_editor::tables_for_editor(&query.editor, cx) {
                    let key = (
                        query.connection_id.clone(),
                        query.database.clone(),
                        query.schema.clone(),
                        table,
                    );
                    let Some(columns) = self.table_columns.get(&key) else {
                        continue;
                    };
                    for column in columns {
                        push(
                            &mut items,
                            &mut seen,
                            &column.name,
                            column.data_type.to_uppercase(),
                        );
                    }
                }
            }
        }
        for (index, column) in self.columns.iter().enumerate() {
            let detail = self
                .column_meta
                .get(index)
                .map(|meta| meta.data_type.to_uppercase())
                .unwrap_or_default();
            push(&mut items, &mut seen, column, detail);
        }
        items
    }

    /// Rebuild the shared completion list and remember its shape. Called when
    /// tables, columns or the active query change, and after a column fetch.
    pub(crate) fn refresh_sql_suggestions(&mut self, cx: &App) {
        let items = self.sql_suggestion_items(cx);
        if std::env::var_os("OMDB_KEY_TRACE").is_some() {
            let tables = items.iter().filter(|(_, detail)| detail == "table").count();
            let columns = items.iter().filter(|(_, detail)| detail != "table" && detail != "keyword").count();
            eprintln!(
                "suggestions rebuilt: {} items, {tables} tables, {columns} columns",
                items.len()
            );
        }
        *self.sql_suggestions.borrow_mut() = items;
    }

    /// Fetch the columns of every table named in the active query that are not
    /// cached yet, then refresh the completion list. Called on every edit, so
    /// `from manuscript` is enough to make `where` complete its fields.
    pub(crate) fn prefetch_active_query_columns(&mut self, cx: &mut Context<Self>) {
        let Some(query) = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .cloned()
        else {
            self.refresh_sql_suggestions(cx);
            return;
        };
        let tables = ui::sql_editor::tables_for_editor(&query.editor, cx);
        if std::env::var_os("OMDB_KEY_TRACE").is_some() {
            eprintln!(
                "query completion: key={} target={}/{}/{} tables={tables:?}",
                query.key, query.connection_id, query.database, query.schema
            );
        }
        for table in tables {
            self.ensure_table_columns(&query, &table, cx);
        }
        self.refresh_sql_suggestions(cx);
    }

    fn ensure_table_columns(
        &mut self,
        query: &QueryTab,
        table: &str,
        cx: &mut Context<Self>,
    ) {
        if table.is_empty() || query.database.is_empty() {
            return;
        }
        let key = (
            query.connection_id.clone(),
            query.database.clone(),
            query.schema.clone(),
            table.to_string(),
        );
        if self.table_columns.contains_key(&key) || !self.table_columns_loading.insert(key.clone())
        {
            return;
        }
        let (connection_id, database, schema, table) = key.clone();
        let query_key = query.key.clone();
        let editor = query.editor.clone();
        let task = crate::api::spawn(cx, move || {
            fetch_columns(&connection_id, &database, &schema, &table)
        });
        crate::api::after(cx, task, move |this, cx, result| {
            this.table_columns_loading.remove(&key);
            // Cache a failed lookup as empty too: a table name caught halfway
            // through typing is not a reason to retry on every next keystroke.
            let columns = match result {
                Ok(columns) => columns,
                Err(error) => {
                    if std::env::var_os("OMDB_KEY_TRACE").is_some() {
                        eprintln!("query columns failed: {}/{}: {error}", key.3, key.0);
                    }
                    Vec::new()
                }
            };
            let has_columns = !columns.is_empty();
            if std::env::var_os("OMDB_KEY_TRACE").is_some() {
                eprintln!(
                    "query columns: {}/{} -> {}",
                    key.3,
                    key.0,
                    columns.len()
                );
            }
            this.table_columns.insert(key, columns);
            let still_active = this.show_query
                && this
                    .active_query
                    .and_then(|index| this.queries.get(index))
                    .is_some_and(|query| query.key == query_key);
            if still_active {
                this.refresh_sql_suggestions(cx);
                // The menu may have opened while the fetch was in flight. Its
                // items are a snapshot, so reopen it with the list that now
                // includes the fields this fetch returned.
                if has_columns && editor.read(cx).completion_menu_state().open {
                    if let Some(handle) = cx.active_window() {
                        cx.defer(move |cx| {
                            let _ = handle.update(cx, |_, window, cx| {
                                editor.update(cx, |state, cx| {
                                    if state.completion_menu_state().open {
                                        state.dismiss_completion_overlay(cx);
                                        state.show_completions(window, cx);
                                    }
                                });
                            });
                        });
                    }
                }
                cx.notify();
            }
        });
    }

    /// Change how many rows the next run asks for.
    pub(crate) fn set_query_limit(&mut self, limit: usize, cx: &mut Context<Self>) {
        self.query_limit = limit;
        cx.notify();
    }

    pub(crate) fn set_table_page_size(
        &mut self,
        limit: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.table_page_size == limit {
            return;
        }
        self.guard_table_reload(window, cx, move |this, window, cx| {
            this.table_page_size = limit;
            this.table_page = 1;
            crate::update_settings(|settings| {
                settings.table_page_size = limit;
            });
            this.load_active_inner(PageLoadMode::Current { preserve_total: true }, window, cx);
            cx.notify();
        });
    }

    /// Copy the result currently on screen into the active query tab. Called
    /// before another surface (a table, another query) takes over the shared
    /// result fields.
    pub(crate) fn save_active_query_result(&mut self) {
        if !self.show_query {
            return;
        }
        let Some(index) = self.active_query else {
            return;
        };
        let state = QueryResultState {
            grid: self.grid.clone(),
            columns: self.columns.clone(),
            column_meta: self.column_meta.clone(),
            rows: self.rows.clone(),
            error: self.error.clone(),
            query_ms: self.query_ms,
            query_info: self.query_info.clone(),
            query_edit: self.query_edit.clone(),
            result_tab: self.result_tab,
            affected_rows: self.query_affected_rows,
            truncated: self.query_truncated,
            messages: self.query_messages.clone(),
            results: self.query_results.clone(),
            selected_result: self.query_selected_result,
        };
        if let Some(query) = self.queries.get_mut(index) {
            query.result = Some(state);
        }
    }

    /// Put one query tab's saved result back into the shared fields, or clear
    /// them for a query that has not run yet.
    pub(crate) fn apply_query_result(&mut self, state: Option<QueryResultState>) {
        match state {
            Some(state) => {
                self.grid = state.grid;
                self.columns = state.columns;
                self.column_meta = state.column_meta;
                self.rows = state.rows;
                self.error = state.error;
                self.query_ms = state.query_ms;
                self.query_info = state.query_info;
                self.query_edit = state.query_edit;
                self.result_tab = state.result_tab;
                self.query_affected_rows = state.affected_rows;
                self.query_truncated = state.truncated;
                self.query_messages = state.messages;
                self.query_results = state.results;
                self.query_selected_result = state.selected_result;
            }
            None => {
                self.grid = None;
                self.columns.clear();
                self.column_meta.clear();
                self.rows.clear();
                self.error = None;
                self.query_ms = None;
                self.query_info = None;
                self.query_edit = None;
                self.result_tab = ResultTab::Results;
                self.query_affected_rows = None;
                self.query_truncated = false;
                self.query_messages = Vec::new();
                self.query_results.clear();
                self.query_selected_result = 0;
            }
        }
    }

    /// Switch the multi-statement result selector and republish the chosen
    /// statement's grid / DML / error / summary / info surface.
    pub(crate) fn select_query_result(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.query_results.len() {
            return;
        }
        self.query_selected_result = index;
        self.apply_selected_statement_result(cx);
        cx.notify();
    }

    fn apply_selected_statement_result(&mut self, cx: &mut Context<Self>) {
        let Some(result) = self
            .query_results
            .get(self.query_selected_result)
            .cloned()
        else {
            return;
        };
        self.grid = result.grid.clone();
        self.columns = result.columns.clone();
        self.column_meta = result.column_meta.clone();
        self.rows = result.rows.clone();
        self.error = result.error.clone();
        self.query_ms = result.elapsed_ms;
        self.query_affected_rows = result.affected_rows;
        self.query_truncated = result.truncated;
        self.query_messages = result.messages.clone();
        self.query_edit = None;
        if let Some(info) = self.query_info.as_mut() {
            if !result.statement_sql.is_empty() {
                info.sql = result.statement_sql.clone();
            }
            info.elapsed_ms = result.elapsed_ms.or(info.elapsed_ms);
            info.rows = result.rows.len();
            info.columns = result.columns.len();
            info.status = result.status;
            info.error = result.error.clone();
            info.affected_rows = result.affected_rows;
            info.truncated = result.truncated;
            info.messages = result.messages.clone();
        }
        cx.notify();
    }

    /// Copy the table surface currently on screen into its tab. Called before
    /// another tab takes over the shared fields.
    pub(crate) fn save_active_table_result(&mut self) {
        if self.show_query || self.loading {
            return;
        }
        let Some(index) = self.active else {
            return;
        };
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if tab.kind != TabKind::Table || self.error.is_some() {
            return;
        }
        let Some(grid) = self.grid.clone() else {
            return;
        };
        let state = TableResultState {
            grid: Some(grid),
            columns: self.columns.clone(),
            column_meta: self.column_meta.clone(),
            rows: self.rows.clone(),
            table_has_more: self.table_has_more,
            table_page: self.table_page,
            table_total_rows: self.table_total_rows,
            selected_row: self.selected_row,
            selected_column: self.selected_column,
            where_value: self.where_value.clone(),
            order_value: self.order_value.clone(),
            filters_visible: self.filters_visible,
            query_ms: self.query_ms,
            pending_edits: self.pending_edits.clone(),
            new_rows: self.new_rows.clone(),
            new_row_staged: self.new_row_staged.clone(),
            pending_deletes: self.pending_deletes.clone(),
        };
        self.table_results.insert(tab.key.clone(), state);
    }

    /// Put a table tab's saved surface back into the shared fields. Returns
    /// false when the tab has never loaded, so the caller fetches it.
    pub(crate) fn restore_table_result(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(state) = self.table_results.get(key).cloned() else {
            return false;
        };
        let TableResultState {
            grid,
            columns,
            column_meta,
            rows,
            table_has_more,
            table_page,
            table_total_rows,
            selected_row,
            selected_column,
            where_value,
            order_value,
            filters_visible,
            query_ms,
            pending_edits,
            new_rows,
            new_row_staged,
            pending_deletes,
        } = state;

        self.grid = grid;
        self.columns = columns;
        self.column_meta = column_meta;
        self.rows = rows;
        self.table_has_more = table_has_more;
        self.table_page = table_page;
        self.table_total_rows = table_total_rows;
        self.selected_row = selected_row.min(self.rows.len().saturating_sub(1));
        self.selected_column = selected_column.min(self.columns.len().saturating_sub(1));
        self.where_value = where_value.clone();
        self.order_value = order_value.clone();
        self.filters_visible = filters_visible;
        self.where_open = false;
        self.order_open = false;
        self.where_suppress_open = false;
        self.order_suppress_open = false;
        self.where_selected = 0;
        self.order_selected = 0;
        self.pending_edits = pending_edits;
        self.new_rows = new_rows;
        self.new_row_staged = new_row_staged;
        self.pending_deletes = pending_deletes;
        self.error = None;
        self.query_edit = None;
        self.query_ms = query_ms;
        self.loading = false;
        self.running_query = None;
        self.cancel_requested = None;
        self.load_epoch = self.load_epoch.wrapping_add(1);
        self.table_where
            .update(cx, |input, cx| input.set_value(where_value, window, cx));
        self.table_order
            .update(cx, |input, cx| input.set_value(order_value, window, cx));
        self.sync_flags(cx);
        cx.notify();
        true
    }

    /// Show the table tab at `index`, restoring its last loaded page or
    /// fetching it when the tab has no saved surface yet.
    fn show_table_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index).cloned() else {
            return;
        };
        self.show_query = false;
        self.active = Some(index);
        self.focus_workspace(window, cx);
        if tab.kind == TabKind::Database {
            self.load_active(window, cx);
            return;
        }
        if matches!(
            tab.kind,
            TabKind::UserAdmin
                | TabKind::Keymap
                | TabKind::McpHistory
                | TabKind::QueryHistory
                | TabKind::SchemaSync
                | TabKind::DataSync
                | TabKind::ErDiagram
                | TabKind::Redis
                | TabKind::TableDesigner
        ) {
            self.loading = false;
            self.hide_props_now(cx);
            cx.notify();
            return;
        }
        if !self.restore_table_result(&tab.key, window, cx) {
            self.clear_table_filters(window, cx);
            self.load_active(window, cx);
        }
    }

    /// Switch to a table tab from the tab strip, keeping the table that is
    /// leaving the screen and restoring the one that is arriving.
    pub(crate) fn activate_table_tab(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.tabs.len() {
            return;
        }
        if !self.show_query && self.active == Some(index) {
            self.focus_workspace(window, cx);
            return;
        }
        self.save_active_query_result();
        self.save_active_table_result();
        self.cancel_running_query();
        self.close_query_menus();
        self.show_table_at(index, window, cx);
        self.sync_props_if_open(window, cx);
        cx.notify();
    }

    /// Switch to a query tab, saving the surface that is leaving the screen.
    pub(crate) fn activate_query_tab(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.queries.len() {
            return;
        }
        if self.show_query && self.active_query == Some(index) {
            self.focus_workspace(window, cx);
            return;
        }
        self.save_active_query_result();
        self.save_active_table_result();
        self.cancel_running_query();
        self.hide_props_now(cx);
        self.close_query_menus();
        self.show_query = true;
        self.active_query = Some(index);
        let result = self
            .queries
            .get(index)
            .and_then(|query| query.result.clone());
        self.apply_query_result(result);
        self.prefetch_active_query_columns(cx);
        self.focus_workspace(window, cx);
        cx.notify();
    }

    /// `NextTab` / `PrevTab`: cycle across the unified `[tabs..., queries...]`
    /// order with wrap-around, saving the active result before switching.
    pub(crate) fn cycle_tab(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = if self.show_query {
            self.active_query.map(UnifiedTab::Query)
        } else {
            self.active.map(UnifiedTab::Table)
        };
        let Some(target) =
            cycle_unified_tab(self.tabs.len(), self.queries.len(), current, forward)
        else {
            return;
        };
        if Some(target) == current {
            return;
        }
        self.save_active_query_result();
        self.save_active_table_result();
        match target {
            UnifiedTab::Table(index) => self.activate_table_tab(index, window, cx),
            UnifiedTab::Query(index) => self.activate_query_tab(index, window, cx),
        }
    }

    /// `FocusSidebarSearch`: open the sidebar if collapsed and focus its search
    /// input. A freshly mounted sidebar needs one deferred frame before the
    /// input exists to take focus.
    pub(crate) fn focus_sidebar_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_open = true;
        let already_open = self.sidebar_open && self.sidebar_mounted;
        self.set_sidebar_open(true, window, cx);
        if already_open {
            self.search
                .update(cx, |state, cx| state.focus(window, cx));
        } else {
            let search = self.search.clone();
            window.defer(cx, move |window, cx| {
                search.update(cx, |state, cx| state.focus(window, cx));
            });
        }
        cx.notify();
    }

    pub(crate) fn explain_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(query) = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .cloned()
        else {
            return;
        };
        let run_all = self.query_run_mode == "all";
        let sql = ui::sql_editor::sql_for_run(&query.editor, run_all, cx);
        if sql.trim().is_empty() {
            return;
        }
        let Some((connection, _, _)) = self.query_target() else {
            self.error = Some(tr("没有可用的连接").to_string());
            cx.notify();
            return;
        };
        if explain_requires_single_statement(&connection, &sql) {
            self.show_notice(
                tr("执行计划仅支持单条 SQL 语句，请先选中单条语句后再试"),
                cx,
            );
            return;
        }
        self.run_query_inner(Some(explain_sql(&connection, &sql)), false, true, false, window, cx);
    }

    /// Run the active query. `record_history` is true only for user editor
    /// runs (`run_query`); EXPLAIN, table browsing and internal/metadata
    /// queries stay out of desktop SQL history.
    fn run_query_inner(
        &mut self,
        sql_override: Option<String>,
        allow_edit: bool,
        bypass_danger_check: bool,
        record_history: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(query) = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .cloned()
        else {
            return;
        };
        let query_key = query.key.clone();
        let run_all = self.query_run_mode == "all";
        let sql = sql_override
            .unwrap_or_else(|| ui::sql_editor::sql_for_run(&query.editor, run_all, cx));
        if sql.trim().is_empty() {
            return;
        }
        let Some((connection, database, schema)) = self.query_target() else {
            self.error = Some(tr("没有可用的连接").to_string());
            cx.notify();
            return;
        };
        if !bypass_danger_check {
            let dangerous = dangerous_sql_reason(&connection, &sql);
            let dangerous_active = self.confirm_dangerous_sql && dangerous.is_some();
            let production_target = connection.targets_production_sql(&database, &sql);
            let production_needs_confirm =
                production_target && !sql_is_proven_read_only(&connection, &sql);
            if dangerous_active || production_needs_confirm {
                let app = cx.entity().downgrade();
                let sql_confirm = sql.clone();
                let snippet: String = sql.chars().take(800).collect();
                let reason = if dangerous_active { dangerous } else { None };
                let connection_name = connection.name.clone();
                let database_label = if database.is_empty() {
                    tr("（未选择数据库）").to_string()
                } else {
                    database.clone()
                };
                let title = if production_needs_confirm {
                    tr("生产环境 SQL 确认")
                } else {
                    tr("危险 SQL 确认")
                };
                window.open_dialog(cx, move |dialog, _window, cx| {
                    let colors = cx.theme().colors;
                    let fonts = crate::fonts::active(cx);
                    let confirm_app = app.clone();
                    let run_sql_copy = sql_confirm.clone();
                    let mut body = v_flex().gap_2().child(
                        div()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(format!("{connection_name} / {database_label}")),
                    );
                    if production_needs_confirm {
                        body = body.child(
                            div()
                                .w_full()
                                .p_2()
                                .rounded(px(ui::tokens::CONTROL_RADIUS))
                                .border_1()
                                .border_color(colors.danger.opacity(0.4))
                                .bg(colors.danger.opacity(0.08))
                                .text_xs()
                                .text_color(colors.danger)
                                .child(tr("警告：此 SQL 将写入或修改生产环境数据库，请确认后再继续。")),
                        );
                    }
                    if let Some(reason) = reason {
                        body = body.child(div().text_sm().text_color(colors.danger).child(reason));
                    }
                    body = body.child(
                        div()
                            .id("danger-sql-preview")
                            .max_h(px(200.))
                            .overflow_y_scroll()
                            .p_2()
                            .rounded(px(ui::tokens::CONTROL_RADIUS))
                            .border_1()
                            .border_color(colors.border)
                            .bg(crate::theme::raised())
                            .font_family(fonts.query_family.clone())
                            .text_xs()
                            .child(snippet.clone()),
                    );
                    let footer = gpui_kit::component::dialog::DialogFooter::new()
                        .child(
                            Button::new("danger-sql-cancel")
                                .outline()
                                .small()
                                .label(tr("取消"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("danger-sql-run")
                                .danger()
                                .small()
                                .label(tr("继续执行"))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    let sql = run_sql_copy.clone();
                                    let _ = confirm_app.update(cx, |this, cx| {
                                        this.run_query_inner(Some(sql), allow_edit, true, record_history, window, cx);
                                    });
                                }),
                        );
                    dialog
                        .title(title)
                        .w(px(520.))
                        .child(body)
                        .footer(footer)
                });
                return;
            }
        }
        // Statement count decides the route: one statement keeps the exact
        // single-statement endpoint; more than one goes to `/execute-multi`
        // with the full original SQL (never re-split and run in the desktop).
        let is_multi = sql_statement_count(&connection, &sql) > 1;
        if let Some(previous) = self.running_query.take() {
            Self::cancel_query_id(previous);
        }
        self.loading = true;
        let execution_id = uuid::Uuid::new_v4().to_string();
        self.running_query = Some(execution_id.clone());
        self.cancel_requested = None;
        self.result_tab = ResultTab::Results;
        self.query_edit = None;
        self.pending_edits.clear();
        self.new_rows.clear();
        self.new_row_staged.clear();
        self.pending_deletes.clear();
        self.query_info = Some(QueryInfo {
            sql: sql.clone(),
            connection: connection.name.clone(),
            database: database.clone(),
            schema: schema.clone(),
            elapsed_ms: None,
            rows: 0,
            columns: 0,
            status: QueryStatus::Running,
            error: None,
            affected_rows: None,
            truncated: false,
            messages: Vec::new(),
        });
        self.query_affected_rows = None;
        self.query_truncated = false;
        self.query_messages = Vec::new();
        self.query_results.clear();
        self.query_selected_result = 0;
        cx.notify();
        let started = std::time::Instant::now();
        let task_id = execution_id.clone();
        let sql_for_tables = sql.clone();
        let query_connection = connection.clone();
        let query_database = database.clone();
        let query_schema = schema.clone();
        let limit = self.query_limit;
        let history_sql = sql.clone();
        let history_connection_id = connection.id.clone();
        let history_connection_name = connection.name.clone();
        let history_database = database.clone();
        let task = cx.background_executor().spawn(async move {
            let tables = sql_tables(&sql_for_tables);
            let collect_schema_columns = || {
                let mut schema_columns: Vec<ColumnMeta> = Vec::new();
                for table in &tables {
                    if let Ok(columns) = fetch_columns(&connection.id, &database, &schema, table) {
                        for column in columns {
                            if !schema_columns.iter().any(|item| item.name == column.name) {
                                schema_columns.push(column);
                            }
                        }
                    }
                }
                schema_columns
            };
            if is_multi {
                let statements =
                    run_sql_multi(&connection, &database, &schema, &sql, limit, Some(&task_id))?;
                let schema_columns = collect_schema_columns();
                Ok::<QueryRunOutcome, String>(QueryRunOutcome::Multi {
                    statements,
                    schema_columns,
                })
            } else {
                // Exact single-statement path: execute first, then fetch
                // columns for metadata/edit detection as before.
                let data = run_sql(&connection, &database, &schema, &sql, limit, Some(&task_id))?;
                let edit_table = if tables.len() == 1 {
                    tables.first().cloned()
                } else {
                    None
                };
                let schema_columns = collect_schema_columns();
                Ok::<QueryRunOutcome, String>(QueryRunOutcome::Single {
                    data,
                    schema_columns,
                    edit_table,
                })
            }
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                if this.running_query.as_deref() != Some(execution_id.as_str()) {
                    return;
                }
                let cancelled = this.cancel_requested.as_deref() == Some(execution_id.as_str());
                this.running_query = None;
                this.cancel_requested = None;
                this.loading = false;
                let elapsed_ms = started.elapsed().as_millis();
                let mut history_success = false;
                let mut history_error: Option<String> = None;
                let mut history_affected: Option<i64> = None;
                match result {
                    Ok(QueryRunOutcome::Single {
                        data,
                        schema_columns,
                        edit_table,
                    }) => {
                        let rows_len = data.rows.len();
                        let columns_len = data.columns.len();
                        let affected_rows_raw = data.affected_rows;
                        let truncated = data.truncated;
                        let messages = data.messages.clone();
                        let unique_columns = {
                            let mut names = HashSet::new();
                            data.columns.iter().all(|name| names.insert(name.as_str()))
                        };
                        let all_mapped = unique_columns
                            && data.columns.iter().all(|name| {
                                schema_columns.iter().any(|column| &column.name == name)
                            });
                        let meta: Vec<ColumnMeta> = data
                            .columns
                            .iter()
                            .enumerate()
                            .map(|(index, name)| {
                                let mut column = schema_columns
                                    .iter()
                                    .find(|item| &item.name == name)
                                    .cloned()
                                    .unwrap_or_default();
                                column.name = name.clone();
                                if column.data_type.is_empty() {
                                    column.data_type =
                                        data.column_types.get(index).cloned().unwrap_or_default();
                                }
                                column
                            })
                            .collect();
                        let editable = allow_edit
                            && edit_table.is_some()
                            && all_mapped
                            && !query_connection.is_read_only()
                            && meta.iter().any(|column| column.is_primary_key);
                        this.query_edit = if editable {
                            edit_table.as_ref().map(|table| QueryEditTarget {
                                query_key: query_key.clone(),
                                connection: query_connection.clone(),
                                database: query_database.clone(),
                                schema: query_schema.clone(),
                                table: table.clone(),
                            })
                        } else {
                            None
                        };
                        let grid_connection = this
                            .query_edit
                            .as_ref()
                            .map(|target| target.connection.clone());
                        let grid_table =
                            this.query_edit.as_ref().map(|target| target.table.clone());
                        this.column_meta = meta.clone();
                        let delegate = GridDelegate {
                            columns: data.columns.clone(),
                            rows: data.rows.clone(),
                            meta,
                            show_comments: this.show_comments,
                            show_types: this.grid_show_types,
                            stripe: this.grid_stripe,
                            zoom: this.grid_zoom,
                            null_display_text: this.null_display_text.clone(),
                            hidden: HashSet::new(),
                            widths: Rc::new(RefCell::new(HashMap::new())),
                            viewport: this.grid_viewport.clone(),
                            order: (0..data.columns.len()).collect(),
                            frozen: 0,
                            app: cx.entity().downgrade(),
                            connection: grid_connection,
                            table_name: grid_table,
                            row_offset: 0,
                            selected: this.selected_row,
                            selection: crate::grid::GridSelection::default(),
                            editing: None,
                            dirty: HashSet::new(),
                            new_rows: HashSet::new(),
                            deleted_rows: HashSet::new(),
                            weak: Some(cx.entity().downgrade()),
                            editable,
                            sort_keys: Vec::new(),
                            fit_widths: RefCell::new(HashMap::new()),
                        };
                        this.install_grid(delegate, window, cx);
                        this.columns = data.columns;
                        this.rows = data.rows;
                        this.error = None;
                        this.refresh_sql_suggestions(cx);
                        this.query_ms = Some(elapsed_ms);
                        this.query_affected_rows = affected_rows_raw;
                        this.query_truncated = truncated;
                        this.query_messages = messages.clone();
                        if let Some(info) = this.query_info.as_mut() {
                            info.elapsed_ms = Some(elapsed_ms);
                            info.rows = rows_len;
                            info.columns = columns_len;
                            info.status = QueryStatus::Success;
                            info.error = None;
                            info.affected_rows = affected_rows_raw;
                            info.truncated = truncated;
                            info.messages = messages;
                        }
                        history_success = true;
                        history_affected = reportable_affected_rows(&history_sql, affected_rows_raw)
                            .and_then(|value| i64::try_from(value).ok());
                    }
                    Ok(QueryRunOutcome::Multi {
                        statements,
                        schema_columns,
                    }) => {
                        let mut results: Vec<StatementResult> = Vec::with_capacity(statements.len());
                        for (position, statement) in statements.iter().enumerate() {
                            let statement_index = statement.statement_index.unwrap_or(position);
                            let error = statement.error.clone();
                            let columns = statement.columns.clone();
                            let rows = statement.rows.clone();
                            let meta: Vec<ColumnMeta> = columns
                                .iter()
                                .enumerate()
                                .map(|(index, name)| {
                                    let mut column = schema_columns
                                        .iter()
                                        .find(|item| &item.name == name)
                                        .cloned()
                                        .unwrap_or_default();
                                    column.name = name.clone();
                                    if column.data_type.is_empty() {
                                        column.data_type = statement
                                            .column_types
                                            .get(index)
                                            .cloned()
                                            .unwrap_or_default();
                                    }
                                    column
                                })
                                .collect();
                            let status = if error.is_some() {
                                QueryStatus::Failed
                            } else {
                                QueryStatus::Success
                            };
                            // Inline grid editing is disabled for multi-statement runs.
                            let grid = if error.is_some() {
                                None
                            } else {
                                let delegate = GridDelegate {
                                    columns: columns.clone(),
                                    rows: rows.clone(),
                                    meta: meta.clone(),
                                    show_comments: this.show_comments,
                                    show_types: this.grid_show_types,
                                    stripe: this.grid_stripe,
                                    zoom: this.grid_zoom,
                                    null_display_text: this.null_display_text.clone(),
                                    hidden: HashSet::new(),
                                    widths: Rc::new(RefCell::new(HashMap::new())),
                                    viewport: this.grid_viewport.clone(),
                                    order: (0..columns.len()).collect(),
                                    frozen: 0,
                                    app: cx.entity().downgrade(),
                                    connection: None,
                                    table_name: None,
                                    row_offset: 0,
                                    selected: 0,
                                    selection: crate::grid::GridSelection::default(),
                                    editing: None,
                                    dirty: HashSet::new(),
                                    new_rows: HashSet::new(),
                                    deleted_rows: HashSet::new(),
                                    weak: Some(cx.entity().downgrade()),
                                    editable: false,
                                    sort_keys: Vec::new(),
                                    fit_widths: RefCell::new(HashMap::new()),
                                };
                                this.install_grid(delegate, window, cx);
                                this.grid.clone()
                            };
                            results.push(StatementResult {
                                grid,
                                columns,
                                column_meta: meta,
                                rows,
                                affected_rows: statement.affected_rows,
                                truncated: statement.truncated,
                                messages: statement.messages.clone(),
                                error,
                                elapsed_ms: statement.elapsed_ms,
                                statement_index,
                                statement_sql: statement.sql.clone(),
                                status,
                            });
                        }
                        let summary = summarize_batch_history(&statements);
                        this.query_results = results;
                        this.query_selected_result = 0;
                        this.query_edit = None;
                        if this.query_results.is_empty() {
                            if let Some(info) = this.query_info.as_mut() {
                                info.elapsed_ms = Some(elapsed_ms);
                                info.status = QueryStatus::Success;
                            }
                        } else {
                            this.apply_selected_statement_result(cx);
                        }
                        this.refresh_sql_suggestions(cx);
                        history_success = summary.success;
                        history_error = summary.error;
                        history_affected = summary.affected_rows;
                    }
                    Err(message) => {
                        this.query_edit = None;
                        if let Some(info) = this.query_info.as_mut() {
                            info.elapsed_ms = Some(elapsed_ms);
                            info.status = if cancelled {
                                QueryStatus::Cancelled
                            } else {
                                QueryStatus::Failed
                            };
                            info.error = if cancelled {
                                None
                            } else {
                                Some(message.clone())
                            };
                            info.affected_rows = None;
                            info.truncated = false;
                            info.messages = Vec::new();
                        }
                        if cancelled {
                            this.show_notice(tr("已停止查询"), cx);
                        } else {
                            this.grid = None;
                            this.columns = Vec::new();
                            this.rows = Vec::new();
                            this.error = Some(message.clone());
                        }
                        this.query_ms = None;
                        this.query_affected_rows = None;
                        this.query_truncated = false;
                        this.query_messages = Vec::new();
                        // Cancelled and failed runs are both recorded once, with
                        // a consistent error text so the history row explains
                        // why there is no result.
                        history_error = Some(if cancelled {
                            tr("查询已取消").to_string()
                        } else {
                            message
                        });
                    }
                }
                if record_history {
                    let payload = json!({
                        "connectionId": history_connection_id,
                        "connectionName": history_connection_name,
                        "database": history_database,
                        "sql": history_sql,
                        "executionTimeMs": u64::try_from(elapsed_ms).unwrap_or(u64::MAX),
                        "success": history_success,
                        "error": history_error,
                        "affectedRows": history_affected,
                    });
                    // Persist off the UI thread; history writing must never
                    // block the result from painting.
                    cx.background_executor()
                        .spawn(async move {
                            let _ = crate::backend::post(
                                &format!("{API}/api/query/history"),
                                &payload,
                            );
                        })
                        .detach();
                }
                // Keep this run with the query that started it. If the user
                // moved to another tab while it was in flight, the shared
                // fields now belong to that surface and must not be captured.
                let still_active = this.show_query
                    && this
                        .active_query
                        .and_then(|index| this.queries.get(index))
                        .is_some_and(|query| query.key == query_key);
                if still_active {
                    this.save_active_query_result();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Close the tab in front. The shell closes the active query or table
    /// tab; a detached window has no tab strip, so it closes itself.
    pub(crate) fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.detached {
            window.remove_window();
            return;
        }
        if self.show_query {
            if let Some(index) = self.active_query {
                self.close_query(index, window, cx);
            }
            return;
        }
        if let Some(index) = self.active {
            self.close_tab(index, window, cx);
        }
    }

    pub(crate) fn close_query(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_query_inner(index, false, window, cx);
    }

    fn close_query_inner(
        &mut self,
        index: usize,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.queries.len() {
            return;
        }
        let was_active = self.show_query && self.active_query == Some(index);
        let dirty = self.is_query_tab_dirty(index, cx);
        let has_pending = was_active && self.has_pending_changes();
        if !force && self.confirm_close_dirty_tab && dirty {
            let closing_key = self.queries[index].key.clone();
            let prompt_msg = if has_pending {
                tr("当前标签页有未提交的数据修改，确定丢弃并关闭吗？")
            } else {
                tr("当前查询有未保存的 SQL 修改，确定丢弃并关闭吗？")
            };
            let app = cx.entity().downgrade();
            window.open_dialog(cx, move |dialog, _window, _cx| {
                let confirm_app = app.clone();
                let closing_key = closing_key.clone();
                let footer = gpui_kit::component::dialog::DialogFooter::new()
                    .child(
                        Button::new("close-dirty-query-cancel")
                            .outline()
                            .small()
                            .label(tr("取消"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("close-dirty-query-confirm")
                            .danger()
                            .small()
                            .label(tr("丢弃并关闭"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let closing_key = closing_key.clone();
                                let _ = confirm_app.update(cx, |this, cx| {
                                    // Re-resolve by stable key: tabs may have
                                    // reordered while the dialog was open.
                                    let Some(current_index) = find_index_by_key(
                                        this.queries.iter().map(|query| query.key.as_str()),
                                        &closing_key,
                                    ) else {
                                        return;
                                    };
                                    let still_active =
                                        this.show_query && this.active_query == Some(current_index);
                                    if still_active && this.has_pending_changes() {
                                        this.discard_pending_changes(cx);
                                    }
                                    this.close_query_inner(current_index, true, window, cx);
                                });
                            }),
                    );
                dialog
                    .title(tr("未保存的修改"))
                    .w(px(380.))
                    .child(div().text_sm().child(prompt_msg))
                    .footer(footer)
            });
            return;
        }
        self.close_query_menus();
        self.queries.remove(index);
        self.active_query = match self.active_query {
            Some(active) if index < active => Some(active - 1),
            Some(active) if index == active => None,
            other => other,
        };
        if self.queries.is_empty() {
            self.active_query = None;
            self.show_query = false;
            if let Some(index) = self.active {
                self.cancel_running_query();
                self.show_table_at(index, window, cx);
                self.sync_props_if_open(window, cx);
            } else {
                self.apply_query_result(None);
                self.focus_workspace(window, cx);
                cx.notify();
            }
        } else if was_active {
            let next = index.min(self.queries.len() - 1);
            self.active_query = Some(next);
            self.show_query = true;
            let result = self
                .queries
                .get(next)
                .and_then(|query| query.result.clone());
            self.apply_query_result(result);
            self.prefetch_active_query_columns(cx);
            self.focus_workspace(window, cx);
            cx.notify();
        } else {
            cx.notify();
        }
    }

    /// The tab contents a new window needs, cloned out of this window's
    /// state. Query SQL lives in the editor entity, so the text is read now
    /// rather than trying to share the entity between windows.
    fn tab_initial(&self, target: CloseTarget, cx: &App) -> Option<InitialTab> {
        match target {
            CloseTarget::Table(index) => {
                let tab = self.tabs.get(index)?;
                match tab.kind {
                    TabKind::Database => Some(InitialTab::Database {
                        connection_id: tab.connection_id.clone(),
                        database: tab.database.clone(),
                    }),
                    TabKind::Table => Some(InitialTab::Table {
                        connection_id: tab.connection_id.clone(),
                        database: tab.database.clone(),
                        table: tab.table.clone(),
                    }),
                    TabKind::UserAdmin
                    | TabKind::Keymap
                    | TabKind::McpHistory
                    | TabKind::QueryHistory
                    | TabKind::SchemaSync
                    | TabKind::DataSync
                    | TabKind::ErDiagram
                    | TabKind::Redis
                    | TabKind::TableDesigner => None,
                }
            }
            CloseTarget::Query(index) => {
                let query = self.queries.get(index)?;
                Some(InitialTab::Query {
                    connection_id: query.connection_id.clone(),
                    database: query.database.clone(),
                    schema: query.schema.clone(),
                    title: query.title.clone(),
                    sql: query.editor.read(cx).value().to_string(),
                })
            }
        }
    }

    /// Open the tab content carried into a fresh window. Called by the new
    /// view's render once its connection list contains the target.
    pub(crate) fn open_initial_tab(
        &mut self,
        initial: InitialTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match initial {
            InitialTab::Table {
                connection_id,
                database,
                table,
            } => self.open_table(&connection_id, &database, &table, window, cx),
            InitialTab::Database {
                connection_id,
                database,
            } => self.open_database_objects(&connection_id, &database, cx),
            InitialTab::Query {
                connection_id,
                database,
                schema,
                title,
                sql,
            } => {
                self.push_query(
                    connection_id,
                    database,
                    schema,
                    &title,
                    &sql,
                    window,
                    cx,
                );
                // The SQL text is what matters; the title keeps this window's
                // numbering but must still name the query the user moved.
                if let Some(query) = self.active_query.and_then(|index| self.queries.get_mut(index))
                {
                    query.title = title;
                }
            }
        }
    }

    /// Open a window of its own for one tab and move the tab there. The
    /// window is created first; the tab is only closed once it exists, so a
    /// failed window leaves the work where it was.
    pub(crate) fn move_tab_to_new_window(
        &mut self,
        target: CloseTarget,
        cx: &mut Context<Self>,
    ) {
        let Some(initial) = self.tab_initial(target, cx) else {
            return;
        };
        let weak = cx.entity().downgrade();
        cx.defer(move |cx| {
            if !crate::open_shell_window(cx, Some(initial), true) {
                let _ = weak.update(cx, |this, cx| {
                    this.show_notice(tr("移动选项卡未完成"), cx);
                });
                return;
            }
            let _ = weak.update_in(cx, |this, window, cx| match target {
                CloseTarget::Table(index) => this.close_tab(index, window, cx),
                CloseTarget::Query(index) => this.close_query(index, window, cx),
            });
        });
    }

    pub(crate) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab_inner(index, false, window, cx);
    }

    fn close_tab_inner(
        &mut self,
        index: usize,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.tabs.len() {
            return;
        }
        let was_active = !self.show_query && self.active == Some(index);
        let dirty = self.is_table_tab_dirty(index, cx);
        let designer_dirty = self.tabs[index].kind == TabKind::TableDesigner;
        if !force && self.confirm_close_dirty_tab && dirty {
            let closing_key = self.tabs[index].key.clone();
            let app = cx.entity().downgrade();
            let prompt_msg = if designer_dirty {
                tr("当前标签页有未保存的设计修改，确定丢弃并关闭吗？")
            } else {
                tr("当前标签页有未提交的数据修改，确定丢弃并关闭吗？")
            };
            window.open_dialog(cx, move |dialog, _window, _cx| {
                let confirm_app = app.clone();
                let closing_key = closing_key.clone();
                let footer = gpui_kit::component::dialog::DialogFooter::new()
                    .child(
                        Button::new("close-dirty-tab-cancel")
                            .outline()
                            .small()
                            .label(tr("取消"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("close-dirty-tab-confirm")
                            .danger()
                            .small()
                            .label(tr("丢弃并关闭"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let closing_key = closing_key.clone();
                                let _ = confirm_app.update(cx, |this, cx| {
                                    let Some(current_index) = find_index_by_key(
                                        this.tabs.iter().map(|tab| tab.key.as_str()),
                                        &closing_key,
                                    ) else {
                                        return;
                                    };
                                    let still_active =
                                        !this.show_query && this.active == Some(current_index);
                                    if still_active
                                        && this.tabs[current_index].kind == TabKind::Table
                                        && this.has_pending_changes()
                                    {
                                        this.discard_pending_changes(cx);
                                    }
                                    this.close_tab_inner(current_index, true, window, cx);
                                });
                            }),
                    );
                dialog
                    .title(tr("未保存的修改"))
                    .w(px(380.))
                    .child(div().text_sm().child(prompt_msg))
                    .footer(footer)
            });
            return;
        }
        let had_active = self.active.is_some();
        if !self.show_query {
            self.save_active_table_result();
        }
        let closed_key = self.tabs[index].key.clone();
        self.tabs.remove(index);
        self.table_results.remove(&closed_key);
        self.user_admin_tabs.remove(&closed_key);
        self.keymap_tabs.remove(&closed_key);
        self.mcp_history_tabs.remove(&closed_key);
        self.query_history_tabs.remove(&closed_key);
        self.schema_sync_tabs.remove(&closed_key);
        self.data_sync_tabs.remove(&closed_key);
        self.er_diagram_tabs.remove(&closed_key);
        self.redis_tabs.remove(&closed_key);
        self.table_designer_tabs.remove(&closed_key);
        // Closing a background table while a query is in front must not load
        // that table into the shared result fields; only forget its tab.
        if self.show_query {
            self.active = match self.active {
                Some(active) if active > index => Some(active - 1),
                Some(active) if active == index => {
                    (!self.tabs.is_empty()).then(|| index.min(self.tabs.len() - 1))
                }
                other => other,
            };
            cx.notify();
            return;
        }
        if self.tabs.is_empty() {
            self.cancel_running_query();
            self.hide_props_now(cx);
            self.active = None;
            self.grid = None;
            self.columns.clear();
            self.column_meta.clear();
            self.rows.clear();
            self.table_results.clear();
            self.error = None;
            self.pending_edits.clear();
            self.new_rows.clear();
            self.new_row_staged.clear();
            self.pending_deletes.clear();
            self.focus_workspace(window, cx);
        } else if was_active || !had_active {
            let next = index.min(self.tabs.len() - 1);
            self.cancel_running_query();
            self.show_table_at(next, window, cx);
            self.sync_props_if_open(window, cx);
            return;
        } else {
            // A background tab closed; the table on screen stays.
            self.active = self
                .active
                .map(|active| if active > index { active - 1 } else { active });
        }
        cx.notify();
    }

    pub(crate) fn close_others(
        &mut self,
        target: CloseTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request_bulk_close(BulkCloseAction::Others(target), window, cx);
    }

    pub(crate) fn close_right(
        &mut self,
        target: CloseTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request_bulk_close(BulkCloseAction::Right(target), window, cx);
    }

    pub(crate) fn close_all_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request_bulk_close(BulkCloseAction::All, window, cx);
    }

    fn request_bulk_close(
        &mut self,
        action: BulkCloseAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(anchor) = self.bulk_close_anchor(action) else {
            return;
        };
        let titles = self.bulk_close_dirty_titles(action, cx);
        if titles.is_empty() || !self.confirm_close_dirty_tab {
            self.perform_bulk_close(action, window, cx);
            return;
        }
        let app = cx.entity().downgrade();
        let count = titles.len();
        let list = titles.join("、");
        let message = trf(
            "有 {count} 个标签页包含未保存的修改：{titles}。确定丢弃并关闭吗？",
            &[("count", count.to_string()), ("titles", list)],
        );
        window.open_dialog(cx, move |dialog, _window, _cx| {
            let confirm_app = app.clone();
            let message = message.clone();
            let anchor = anchor.clone();
            let footer = gpui_kit::component::dialog::DialogFooter::new()
                .child(
                    Button::new("close-dirty-bulk-cancel")
                        .outline()
                        .small()
                        .label(tr("取消"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    Button::new("close-dirty-bulk-confirm")
                        .danger()
                        .small()
                        .label(tr("丢弃并关闭"))
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            let anchor = anchor.clone();
                            let _ = confirm_app.update(cx, |this, cx| {
                                // Re-resolve target keys: tabs may have
                                // reordered while the confirm dialog was open.
                                let Some(action) = this.resolve_bulk_close_anchor(&anchor) else {
                                    return;
                                };
                                this.perform_bulk_close(action, window, cx);
                            });
                        }),
                );
            dialog
                .title(tr("未保存的修改"))
                .w(px(430.))
                .child(div().text_sm().child(message))
                .footer(footer)
        });
    }

    fn perform_bulk_close(
        &mut self,
        action: BulkCloseAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closes_active = {
            let (tabs, queries) =
                bulk_close_targets(action, self.tabs.len(), self.queries.len());
            if self.show_query {
                self.active_query
                    .is_some_and(|index| queries.contains(&index))
            } else {
                self.active.is_some_and(|index| tabs.contains(&index))
            }
        };
        if closes_active && self.has_pending_changes() {
            self.discard_pending_changes(cx);
        }
        match action {
            BulkCloseAction::Others(target) => self.close_others_confirmed(target, window, cx),
            BulkCloseAction::Right(target) => self.close_right_confirmed(target, window, cx),
            BulkCloseAction::All => self.close_all_tabs_confirmed(cx),
        }
    }

    fn close_others_confirmed(
        &mut self,
        target: CloseTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            CloseTarget::Table(index) => {
                if index >= self.tabs.len() {
                    return;
                }
                let was_active = !self.show_query && self.active == Some(index);
                if !self.show_query {
                    self.save_active_table_result();
                }
                self.cancel_running_query();
                let tab = self.tabs[index].clone();
                self.tabs = vec![tab];
                let keep: HashSet<String> = self.tabs.iter().map(|tab| tab.key.clone()).collect();
                self.retain_tab_state_by_keys(&keep);
                self.queries.clear();
                self.active = Some(0);
                self.active_query = None;
                self.show_query = false;
                if !was_active {
                    self.show_table_at(0, window, cx);
                }
                self.sync_props_if_open(window, cx);
            }
            CloseTarget::Query(index) => {
                if index >= self.queries.len() {
                    return;
                }
                let query = self.queries[index].clone();
                self.queries = vec![query];
                self.tabs.clear();
                let keep = HashSet::new();
                self.retain_tab_state_by_keys(&keep);
                self.active = None;
                self.active_query = Some(0);
                self.show_query = true;
                let result = self.queries.first().and_then(|query| query.result.clone());
                self.apply_query_result(result);
                self.prefetch_active_query_columns(cx);
                self.focus_workspace(window, cx);
                cx.notify();
            }
        }
    }

    fn close_right_confirmed(
        &mut self,
        target: CloseTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            CloseTarget::Table(index) => {
                if index >= self.tabs.len() {
                    return;
                }
                let active_table = if self.show_query { None } else { self.active };
                if !self.show_query {
                    self.save_active_table_result();
                }
                self.cancel_running_query();
                self.tabs.truncate(index + 1);
                let kept: HashSet<String> = self.tabs.iter().map(|tab| tab.key.clone()).collect();
                self.retain_tab_state_by_keys(&kept);
                self.queries.clear();
                self.active_query = None;
                if self.show_query || active_table.map_or(true, |active| active > index) {
                    self.show_table_at(index, window, cx);
                    self.sync_props_if_open(window, cx);
                } else {
                    cx.notify();
                }
            }
            CloseTarget::Query(index) => {
                if index >= self.queries.len() {
                    return;
                }
                self.queries.truncate(index + 1);
                if self.active_query.map_or(false, |active| active > index) {
                    self.active_query = Some(index);
                }
                if self.show_query && self.active_query.is_none() {
                    self.active_query = Some(index);
                }
                if self.show_query {
                    if let Some(active) = self.active_query {
                        let result = self
                            .queries
                            .get(active)
                            .and_then(|query| query.result.clone());
                        self.apply_query_result(result);
                        self.prefetch_active_query_columns(cx);
                    }
                }
                self.focus_workspace(window, cx);
                cx.notify();
            }
        }
    }

    fn close_all_tabs_confirmed(&mut self, cx: &mut Context<Self>) {
        self.cancel_running_query();
        self.hide_props_now(cx);
        self.close_query_menus();
        self.tabs.clear();
        self.queries.clear();
        let keep = HashSet::new();
        self.retain_tab_state_by_keys(&keep);
        self.active = None;
        self.active_query = None;
        self.show_query = false;
        self.apply_query_result(None);
        self.pending_edits.clear();
        self.new_rows.clear();
        self.new_row_staged.clear();
        self.pending_deletes.clear();
        self.sync_flags(cx);
        cx.notify();
    }

    pub(crate) fn reveal_in_tree(
        &mut self,
        target: CloseTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = match target {
            CloseTarget::Table(index) => self.tabs.get(index).cloned(),
            CloseTarget::Query(_) => None,
        };
        let Some(tab) = tab else {
            self.show_notice(tr("查询标签不在导航窗格中"), cx);
            return;
        };
        if tab.kind == TabKind::Database
            || (tab.kind == TabKind::TableDesigner && tab.table.is_empty())
        {
            self.locate_database(&tab.connection_id, &tab.database, window, cx);
        } else {
            self.locate_table(tab, window, cx);
        }
    }

    /// The database-row half of [`Self::reveal_in_tree`]. A database tab has
    /// no table to point at, so it opens the connection down to the database
    /// itself and marks that row.
    fn locate_database(
        &mut self,
        connection_id: &str,
        database: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search_open || !self.filter.is_empty() {
            self.search
                .update(cx, |state, cx| state.set_value("", window, cx));
            self.filter.clear();
            self.search_open = false;
        }
        self.set_sidebar_open(true, window, cx);
        self.selected = Some(TreeSelection::Database(
            connection_id.to_string(),
            database.to_string(),
        ));
        self.open_connections.insert(connection_id.to_string());
        if let Some(folder) = self
            .folders
            .iter()
            .find(|folder| folder.connections.iter().any(|id| id == connection_id))
        {
            self.open_folders.insert(folder.id.clone());
        }
        // Expanding through the normal toggle also starts the table fetch,
        // so the revealed database never sits open and empty.
        if !self
            .open_databases
            .contains(&format!("{connection_id}|{database}"))
        {
            self.toggle_database(connection_id, database, cx);
        }
        if self.databases.contains_key(connection_id) {
            if let Some(index) = self.tree_index_of_database(connection_id, database) {
                self.center_tree_row(index, cx);
            }
            cx.notify();
            return;
        }
        let fetch_id = connection_id.to_string();
        let apply_id = connection_id.to_string();
        let apply_db = database.to_string();
        let task = crate::api::spawn(cx, move || fetch_databases(&fetch_id));
        crate::api::after(cx, task, move |this, cx, result| {
            if let Ok(list) = result {
                this.databases.insert(apply_id.clone(), list);
            }
            if let Some(index) = this.tree_index_of_database(&apply_id, &apply_db) {
                this.center_tree_row(index, cx);
            }
            cx.notify();
        });
    }
}

fn set_config_string(config: &mut serde_json::Value, key: &str, value: &str) {
    if value.trim().is_empty() {
        if let Some(object) = config.as_object_mut() {
            object.remove(key);
        }
    } else {
        config[key] = json!(value);
    }
}

fn set_external_value(config: &mut serde_json::Value, key: &str, value: &str, editing: bool) {
    let Some(object) = config.as_object_mut() else {
        return;
    };
    if !object
        .get("external_config")
        .is_some_and(serde_json::Value::is_object)
    {
        object.insert("external_config".to_string(), json!({}));
    }
    let Some(external) = config
        .get_mut("external_config")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    if value.trim().is_empty() {
        if !editing {
            external.remove(key);
        }
    } else {
        external.insert(key.to_string(), json!(value));
    }
}

fn set_external_extra_value(
    config: &mut serde_json::Value,
    key: &str,
    value: &str,
    editing: bool,
) {
    let Some(object) = config.as_object_mut() else {
        return;
    };
    if !object
        .get("external_config")
        .is_some_and(serde_json::Value::is_object)
    {
        object.insert("external_config".to_string(), json!({}));
    }
    let Some(external) = config
        .get_mut("external_config")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    if !external
        .get("extra")
        .is_some_and(serde_json::Value::is_object)
    {
        external.insert("extra".to_string(), json!({}));
    }
    let Some(extra) = external
        .get_mut("extra")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    if value.trim().is_empty() {
        if !editing {
            extra.remove(key);
        }
    } else {
        extra.insert(key.to_string(), json!(value));
    }
}

fn merge_url_param(config: &mut serde_json::Value, key: &str, value: &str) {
    let existing = config
        .get("url_params")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim()
        .trim_start_matches('?')
        .to_string();
    let mut parts: Vec<String> = existing
        .split('&')
        .filter(|part| !part.is_empty())
        .filter(|part| {
            part.split_once('=')
                .map(|(name, _)| !name.eq_ignore_ascii_case(key))
                .unwrap_or(true)
        })
        .map(str::to_string)
        .collect();
    if !value.trim().is_empty() {
        parts.push(format!("{}={}", key, value.trim()));
    }
    if parts.is_empty() {
        if let Some(object) = config.as_object_mut() {
            object.remove("url_params");
        }
    } else {
        config["url_params"] = json!(parts.join("&"));
    }
}

fn set_optional_profile(config: &mut serde_json::Value, profile: &str, only_when_current: bool) {
    let current = config
        .get("driver_profile")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    if only_when_current && current != profile {
        return;
    }
    if profile.is_empty() {
        if let Some(object) = config.as_object_mut() {
            object.remove("driver_profile");
        }
    } else {
        config["driver_profile"] = json!(profile);
    }
}

fn apply_tunnel_fields(config: &mut serde_json::Value, dialog: &NewConnectionDialog, cx: &App) {
    let field = |key: &str| connection_field_value(dialog, key, cx);
    let existing_layers: Vec<serde_json::Value> = config
        .get("transport_layers")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let existing_ssh = existing_layers
        .iter()
        .find(|layer| layer.get("type").and_then(serde_json::Value::as_str) == Some("ssh"))
        .cloned();
    let existing_http = existing_layers
        .iter()
        .find(|layer| layer.get("type").and_then(serde_json::Value::as_str) == Some("http_tunnel"))
        .cloned();
    let mut layers: Vec<serde_json::Value> = existing_layers
        .into_iter()
        .filter(|layer| {
            !matches!(
                layer.get("type").and_then(serde_json::Value::as_str),
                Some("ssh" | "http_tunnel")
            )
        })
        .collect();

    if field("tunnel.ssh.enabled") == "true" {
        let mut layer = existing_ssh
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| json!({
                "id": format!("ssh-{}", dialog.id),
                "name": "SSH Tunnel",
            }));
        if !layer.get("id").is_some_and(|id| id.as_str().is_some_and(|id| !id.is_empty())) {
            layer["id"] = json!(format!("ssh-{}", dialog.id));
        }
        if !layer.get("name").is_some_and(|name| name.as_str().is_some_and(|name| !name.is_empty())) {
            layer["name"] = json!("SSH Tunnel");
        }
        if let Some(object) = layer.as_object_mut() {
            object.remove("profile_id");
        }
        let auth_method = {
            let method = field("tunnel.ssh.auth");
            if method.is_empty() {
                "password".to_string()
            } else {
                method
            }
        };
        let previous_password = layer
            .get("password")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let password = field("tunnel.ssh.password");
        let password = if password.is_empty() { previous_password } else { password };
        let previous_passphrase = layer
            .get("key_passphrase")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let passphrase = field("tunnel.ssh.keyPassphrase");
        let passphrase = if passphrase.is_empty() { previous_passphrase } else { passphrase };
        layer["type"] = json!("ssh");
        layer["enabled"] = json!(true);
        layer["host"] = json!(field("tunnel.ssh.host").trim());
        layer["port"] = json!(field("tunnel.ssh.port").trim().parse::<u16>().unwrap_or(22));
        layer["user"] = json!(field("tunnel.ssh.user").trim());
        layer["password"] = json!(password);
        layer["key_path"] = json!(field("tunnel.ssh.keyPath").trim());
        layer["key_passphrase"] = json!(passphrase);
        layer["connect_timeout_secs"] = json!(
            field("tunnel.ssh.timeout")
                .trim()
                .parse::<u64>()
                .unwrap_or(5)
        );
        layer["use_ssh_agent"] = json!(auth_method == "agent");
        layer["ssh_agent_sock_path"] = json!(field("tunnel.ssh.agentSock").trim());
        layer["auth_method"] = json!(auth_method);
        layer["allow_exec_channel_proxy"] = json!(field("tunnel.ssh.allowExec") == "true");
        layer["proxy_command"] = json!(field("tunnel.ssh.proxyCommand").trim());
        let local_port = field("tunnel.ssh.localPort").trim().parse::<u16>().ok();
        if let Some(port) = local_port.filter(|port| *port > 0) {
            layer["local_port"] = json!(port);
        } else if let Some(object) = layer.as_object_mut() {
            object.remove("local_port");
        }
        layers.push(layer);
    }

    if field("tunnel.http.enabled") == "true" {
        let mut layer = existing_http
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| json!({
                "id": format!("http-{}", dialog.id),
                "name": "HTTP Tunnel",
            }));
        if !layer.get("id").is_some_and(|id| id.as_str().is_some_and(|id| !id.is_empty())) {
            layer["id"] = json!(format!("http-{}", dialog.id));
        }
        if !layer.get("name").is_some_and(|name| name.as_str().is_some_and(|name| !name.is_empty())) {
            layer["name"] = json!("HTTP Tunnel");
        }
        if let Some(object) = layer.as_object_mut() {
            object.remove("profile_id");
        }
        let previous_token = layer
            .get("token")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let token = field("tunnel.http.token");
        let token = if token.is_empty() { previous_token } else { token };
        let protocol = field("tunnel.http.protocol");
        layer["type"] = json!("http_tunnel");
        layer["enabled"] = json!(true);
        layer["url"] = json!(field("tunnel.http.url").trim());
        layer["token"] = json!(token);
        layer["protocol"] = json!(if protocol.is_empty() {
            "omdb_tcp".to_string()
        } else {
            protocol
        });
        layer["connect_timeout_secs"] = json!(
            field("tunnel.http.timeout")
                .trim()
                .parse::<u64>()
                .unwrap_or(10)
        );
        layers.push(layer);
    }

    if layers.is_empty() {
        if let Some(object) = config.as_object_mut() {
            object.remove("transport_layers");
        }
    } else {
        config["transport_layers"] = json!(layers);
    }

    let editing = dialog.editing_config.is_some();
    for field in &dialog.fields {
        if (field.spec.key.starts_with("advanced.")
            || field.spec.key.starts_with("notes."))
            && connection_form::field_is_visible(field, dialog, cx)
        {
            let value = field.current_value(cx);
            apply_generic_connection_field(config, field, &value, editing);
        }
    }
}

fn apply_salesforce_auth(
    config: &mut serde_json::Value,
    dialog: &NewConnectionDialog,
    cx: &App,
) -> Result<(), String> {
    let field = |key: &str| connection_field_value(dialog, key, cx);
    let mode = {
        let mode = field("salesforce.auth");
        if mode.is_empty() {
            "token".to_string()
        } else {
            mode
        }
    };
    let mut auth = config
        .get("external_config")
        .and_then(|external| external.get("auth"))
        .cloned()
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| json!({}));
    auth["mode"] = json!(mode);
    let environment = field("salesforce.environment");
    auth["environment"] = json!(if environment.is_empty() {
        "production".to_string()
    } else {
        environment
    });
    let login_url = field("salesforce.loginUrl");
    if auth["environment"].as_str() == Some("custom") && !login_url.trim().is_empty() {
        auth["loginUrl"] = json!(login_url.trim());
    } else if let Some(object) = auth.as_object_mut() {
        object.remove("loginUrl");
    }
    let client_id = field("salesforce.clientId");
    if !client_id.trim().is_empty() {
        auth["clientId"] = json!(client_id.trim());
    }
    let client_secret = field("salesforce.clientSecret");
    if !client_secret.is_empty() {
        auth["clientSecret"] = json!(client_secret);
    }
    if mode == "password" {
        let username = field("salesforce.username");
        if !username.trim().is_empty() {
            auth["username"] = json!(username.trim());
        }
        let password = field("salesforce.password");
        if !password.is_empty() {
            auth["password"] = json!(password);
        }
    }
    if !dialog.salesforce_refresh_token.is_empty() {
        auth["refreshToken"] = json!(dialog.salesforce_refresh_token);
    }
    if mode == "token" {
        if let Some(object) = auth.as_object_mut() {
            object.remove("refreshToken");
            object.remove("username");
            object.remove("password");
        }
    } else {
        if dialog.salesforce_access_token.is_empty() {
            return Err(tr("请先完成 Salesforce 授权").to_string());
        }
        if matches!(mode.as_str(), "oauth" | "device")
            && dialog.salesforce_refresh_token.is_empty()
        {
            return Err(tr("请先完成 Salesforce 授权").to_string());
        }
        config["password"] = json!(dialog.salesforce_access_token);
    }
    if let Some(object) = config.as_object_mut() {
        if !object
            .get("external_config")
            .is_some_and(serde_json::Value::is_object)
        {
            object.insert("external_config".to_string(), json!({}));
        }
    }
    if let Some(external) = config
        .get_mut("external_config")
        .and_then(serde_json::Value::as_object_mut)
    {
        external.insert("auth".to_string(), auth);
    }
    Ok(())
}

fn connection_field_value(dialog: &NewConnectionDialog, key: &str, cx: &App) -> String {
    dialog
        .fields
        .iter()
        .find(|field| field.spec.key == key)
        .map(|field| field.current_value(cx))
        .unwrap_or_default()
}

fn connection_base_config(dialog: &NewConnectionDialog) -> serde_json::Value {
    let same_type = dialog.original.type_key == dialog.selected.key;
    let existing = dialog
        .editing_config
        .clone()
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| json!({}));
    if same_type {
        return existing;
    }
    let mut base = json!({ "id": dialog.id });
    for key in [
        "name",
        "color",
        "note",
        "transport_layers",
        "connect_timeout_secs",
        "query_timeout_secs",
        "idle_timeout_secs",
        "manual_transaction_timeout_secs",
        "idle_disconnect_secs",
        "keepalive_interval_secs",
        "read_only",
        "is_production",
        "production_databases",
        "production_badge_scope",
        "show_system_schemas",
        "sidebar_auto_load_all_tables",
        "show_database_links",
        "show_native_jobs",
        "show_user_admin",
        "default_schema",
    ] {
        if let Some(value) = existing.get(key) {
            base[key] = value.clone();
        }
    }
    base
}

fn dialog_name(dialog: &NewConnectionDialog, cx: &App) -> String {
    let name = dialog.name.read(cx).value().trim().to_string();
    if name.is_empty() {
        trf("{} 连接", &[("", dialog.selected.label.to_string())])
    } else {
        name
    }
}

fn parse_first_endpoint(endpoint: &str, default_port: u16) -> (String, u16) {
    let mut first = endpoint
        .split([',', ';', '\n', ' '])
        .map(str::trim)
        .find(|part| !part.is_empty())
        .unwrap_or("")
        .to_string();
    if let Some((_, rest)) = first.split_once("://") {
        first = rest.to_string();
    }
    if let Some((_, rest)) = first.rsplit_once('@') {
        first = rest.to_string();
    }
    if let Some((head, _)) = first.split_once('/') {
        first = head.to_string();
    }
    if first.starts_with('[') {
        if let Some(end) = first.find(']') {
            let host = first[1..end].to_string();
            let port = first
                .get(end + 1..)
                .and_then(|rest| rest.strip_prefix(':'))
                .and_then(|port| port.parse::<u16>().ok())
                .unwrap_or(default_port);
            return (host, port);
        }
    }
    match first.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() => (
            host.to_string(),
            port.parse::<u16>().unwrap_or(default_port),
        ),
        _ => (first, default_port),
    }
}

/// Apply the production-protection triad after every field, so the saved config
/// follows the canonical contract regardless of field iteration order:
/// - off: `is_production = false`, no `production_databases`;
/// - on + all: `is_production = true`, no `production_databases`;
/// - on + selected: `is_production = false`, the chosen `production_databases`.
fn apply_dialog_production_settings(
    config: &mut serde_json::Value,
    dialog: &NewConnectionDialog,
    cx: &App,
) -> Result<(), String> {
    let field = |key: &str| dialog.fields.iter().find(|field| field.spec.key == key);
    let enabled = field("advanced.production")
        .map(|field| field.current_value(cx) == "true")
        .unwrap_or(false);
    let scope = field("advanced.productionScope")
        .map(|field| field.current_value(cx))
        .unwrap_or_else(|| "all".to_string());
    let value = field("advanced.productionDatabases")
        .map(|field| field.current_value(cx))
        .unwrap_or_default();
    let (is_production, databases) =
        resolve_production_settings(enabled, &scope, &value).map_err(|message| tr(message).to_string())?;
    config["is_production"] = json!(is_production);
    if databases.is_empty() {
        if let Some(object) = config.as_object_mut() {
            object.remove("production_databases");
        }
    } else {
        config["production_databases"] = json!(databases);
    }
    Ok(())
}

fn apply_generic_connection_field(
    config: &mut serde_json::Value,
    field: &connection_form::FormFieldState,
    value: &str,
    editing: bool,
) {
    let secret = matches!(field.spec.kind, connection_form::ExtraKind::Password);
    match field.spec.target {
        connection_form::FieldTarget::Top(key) => match field.spec.kind {
            connection_form::ExtraKind::Checkbox => {
                // The production triad (`is_production`, scope and list) is
                // finalized once after every field is applied so their order
                // cannot wipe the selected database list.
                config[key] = json!(value == "true");
            }
            connection_form::ExtraKind::Number => {
                if let Ok(number) = value.trim().parse::<u64>() {
                    config[key] = json!(number);
                }
            }
            _ if key == "jdbc_driver_paths" => {
                let paths: Vec<String> = value
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_string)
                    .collect();
                if paths.is_empty() {
                    if let Some(object) = config.as_object_mut() {
                        object.remove(key);
                    }
                } else {
                    config[key] = json!(paths);
                }
            }
            _ => {
                if secret && value.is_empty() && editing {
                    return;
                }
                set_config_string(config, key, value);
            }
        },
        connection_form::FieldTarget::External(key) => match field.spec.kind {
            connection_form::ExtraKind::Checkbox => {
                set_external_value(config, key, if value == "true" { "true" } else { "false" }, true);
            }
            _ => set_external_value(config, key, value, editing && secret),
        },
        connection_form::FieldTarget::ExternalExtra(key) => match field.spec.kind {
            connection_form::ExtraKind::Checkbox => {
                set_external_extra_value(
                    config,
                    key,
                    if value == "true" { "true" } else { "false" },
                    true,
                );
            }
            _ => set_external_extra_value(config, key, value, editing && secret),
        },
        connection_form::FieldTarget::ExternalTls(key) => {
            set_external_tls_value(config, key, value, editing && secret);
        }
        connection_form::FieldTarget::Special(key) => match key {
            "advanced.connectScope" => {
                if value == "global" {
                    config["connect_timeout_secs"] =
                        json!(crate::load_settings().global_connect_timeout_secs);
                }
            }
            "advanced.connectTimeout" => {
                if let Ok(seconds) = value.trim().parse::<u64>() {
                    config["connect_timeout_secs"] = json!(seconds.clamp(1, 3600));
                }
            }
            "advanced.queryScope" => {
                if value == "global" {
                    config["query_timeout_secs"] =
                        json!(crate::load_settings().global_query_timeout_secs);
                }
            }
            "advanced.queryTimeout" => {
                if let Ok(seconds) = value.trim().parse::<u64>() {
                    config["query_timeout_secs"] = json!(seconds.min(86_400));
                }
            }
            "advanced.writeTimeout" => {
                let seconds = value.trim().parse::<u64>().unwrap_or(0);
                let Some(object) = config.as_object_mut() else {
                    return;
                };
                if !object
                    .get("external_config")
                    .is_some_and(serde_json::Value::is_object)
                {
                    object.insert("external_config".to_string(), json!({}));
                }
                if let Some(external) = config
                    .get_mut("external_config")
                    .and_then(serde_json::Value::as_object_mut)
                {
                    external.insert("writeTimeoutSecs".to_string(), json!(seconds));
                }
            }
            // Applied as one unit by `apply_dialog_production_settings`.
            "advanced.productionScope" | "advanced.productionDatabases" => {}
            "advanced.idleDisconnectEnabled" => {
                if value != "true" {
                    config["idle_disconnect_secs"] = json!(0);
                }
            }
            "advanced.keepaliveEnabled" => {
                if value != "true" {
                    config["keepalive_interval_secs"] = json!(0);
                }
            }
            "oceanbase.mode" => {
                if value == "oracle" {
                    config["db_type"] = json!("oceanbase-oracle");
                    if let Some(object) = config.as_object_mut() {
                        object.remove("driver_profile");
                    }
                } else {
                    config["db_type"] = json!("mysql");
                    config["driver_profile"] = json!("oceanbase");
                }
            }
            "gbase.version" => {
                config["db_type"] = json!(match value {
                    "gbase8s" => "gbase8s",
                    "gbase8c" => "gbase8c",
                    _ => "gbase",
                });
                if let Some(object) = config.as_object_mut() {
                    object.remove("driver_profile");
                }
            }
            "oracle.connectionType" => set_config_string(config, "oracle_connection_type", value),
            "oracle.driverMode" => {
                if value == "oci" {
                    config["driver_profile"] = json!("oci");
                } else {
                    set_optional_profile(config, "oci", true);
                }
            }
            "oracle.sysdba" => config["sysdba"] = json!(value == "true"),
            "oracle.tnsAdmin" => {
                set_config_string(config, "oracle_oci_tns_admin", value);
            }
            "sqlserver.driverMode" => {
                if value == "legacy" {
                    config["driver_profile"] = json!("sqlserver-legacy");
                } else {
                    set_optional_profile(config, "sqlserver-legacy", true);
                }
            }
            "dameng.driverMode" => {
                if value == "custom" {
                    config["driver_profile"] = json!("dameng-custom");
                } else {
                    set_optional_profile(config, "dameng-custom", true);
                }
            }
            "h2.mode" => {
                set_external_value(config, "h2Mode", value, false);
                if value == "file" {
                    config["port"] = json!(0);
                } else if config
                    .get("port")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0)
                    == 0
                {
                    config["port"] = json!(9092);
                }
            }
            "h2.profile" => match value {
                "auto" => set_optional_profile(config, "h2-auto", true),
                "h2-v1" | "h2-v2" | "h2-v3" => config["driver_profile"] = json!(value),
                "custom" => config["driver_profile"] = json!("h2-custom"),
                _ => {}
            },
            "h2.driverPaths" => {
                let paths: Vec<String> = value
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_string)
                    .collect();
                if paths.is_empty() {
                    if let Some(object) = config.as_object_mut() {
                        object.remove("jdbc_driver_paths");
                    }
                } else {
                    config["jdbc_driver_paths"] = json!(paths);
                }
            }
            "h2.driverClass" => set_config_string(config, "jdbc_driver_class", value),
            "etcd.api" => {
                if value == "v2" {
                    config["driver_profile"] = json!("etcd-v2");
                } else {
                    set_optional_profile(config, "etcd-v2", true);
                }
            }
            "firebird.charset" => merge_url_param(config, "charset", value),
            "mysql.charset" => merge_url_param(
                config,
                "charset",
                if value == "default" { "" } else { value },
            ),
            "nebula.version" => {
                if value == "v3" {
                    config["driver_profile"] = json!("nebula-v3");
                } else {
                    set_optional_profile(config, "nebula-v3", true);
                }
            }
            "es.mode" => set_external_value(config, "mode", value, false),
            "es.auth" => set_external_value(config, "authType", value, false),
            "es.kibanaBasePath" => set_external_value(config, "kibanaBasePath", value, editing),
            "es.connectivityPath" => {
                set_external_value(config, "connectivityCheckPath", value, editing)
            }
            "gaussdb.mode" => {
                let m_jdbc = value == "m-jdbc";
                let dws = value == "dws";
                let Some(object) = config.as_object_mut() else {
                    return;
                };
                object.insert("driver_label".to_string(), json!("GaussDB"));
                if m_jdbc {
                    object.insert("driver_profile".to_string(), json!("gaussdb-m"));
                } else {
                    object.remove("driver_profile");
                }
                if !object
                    .get("external_config")
                    .is_some_and(serde_json::Value::is_object)
                {
                    object.insert("external_config".to_string(), json!({}));
                }
                if let Some(external) = object
                    .get_mut("external_config")
                    .and_then(serde_json::Value::as_object_mut)
                {
                    if dws {
                        external.insert(
                            "gaussdbProductProfile".to_string(),
                            json!("huawei-dws"),
                        );
                    } else {
                        external.remove("gaussdbProductProfile");
                    }
                }
            }
            "gaussdb.targetServerType" => {
                set_external_value(config, "gaussdbTargetServerType", value, false)
            }
            "es.connectivityCheckDisabled" => {
                let Some(object) = config.as_object_mut() else {
                    return;
                };
                if !object
                    .get("external_config")
                    .is_some_and(serde_json::Value::is_object)
                {
                    object.insert("external_config".to_string(), json!({}));
                }
                if let Some(external) = config
                    .get_mut("external_config")
                    .and_then(serde_json::Value::as_object_mut)
                {
                    external.insert(
                        "connectivityCheckDisabled".to_string(),
                        json!(value == "true"),
                    );
                }
            }
            "es.indexGrouping" => {
                set_external_value(config, "indexGroupingPattern", value, editing)
            }
            "influx.version" => set_external_value(config, "version", value, false),
            "influx.basePath" => set_external_value(config, "basePath", value, editing),
            "influx.org" => set_external_value(config, "org", value, editing),
            "victoria.apiPath" => set_external_value(config, "apiPath", value, editing),
            "victoria.lookback" => set_external_value(config, "lookback", value, editing),
            "salesforce.auth" => set_salesforce_auth_field(config, "kind", value),
            "salesforce.token" => {
                if !value.is_empty() {
                    set_salesforce_auth_field(config, "accessToken", value);
                }
            }
            "salesforce.username" => {
                set_salesforce_auth_field(config, "username", value);
            }
            "salesforce.password" => {
                if !(value.is_empty() && editing) {
                    set_salesforce_auth_field(config, "password", value);
                }
            }
            _ => {}
        },
    }
}

fn set_external_tls_value(
    config: &mut serde_json::Value,
    key: &str,
    value: &str,
    preserve_empty: bool,
) {
    if preserve_empty && value.is_empty() {
        return;
    }
    let Some(object) = config.as_object_mut() else {
        return;
    };
    if !object
        .get("external_config")
        .is_some_and(serde_json::Value::is_object)
    {
        object.insert("external_config".to_string(), json!({}));
    }
    let Some(external) = object
        .get_mut("external_config")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    if !external.get("tls").is_some_and(serde_json::Value::is_object) {
        external.insert("tls".to_string(), json!({}));
    }
    if let Some(tls) = external
        .get_mut("tls")
        .and_then(serde_json::Value::as_object_mut)
    {
        tls.insert(key.to_string(), json!(value));
    }
}

fn set_salesforce_auth_field(config: &mut serde_json::Value, key: &str, value: &str) {
    let Some(object) = config.as_object_mut() else {
        return;
    };
    if !object
        .get("external_config")
        .is_some_and(serde_json::Value::is_object)
    {
        object.insert("external_config".to_string(), json!({}));
    }
    let Some(external) = config
        .get_mut("external_config")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    if !external
        .get("auth")
        .is_some_and(serde_json::Value::is_object)
    {
        external.insert("auth".to_string(), json!({}));
    }
    if let Some(auth) = external
        .get_mut("auth")
        .and_then(serde_json::Value::as_object_mut)
    {
        auth.insert(key.to_string(), json!(value));
    }
}

macro_rules! db_icon {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/db-icons/",
            $name,
            ".svg"
        )) as &[u8]
    };
}

#[cfg(test)]
mod batch_save_tests {
    use super::*;

    #[test]
    fn batch_save_routes_single_and_multi_statement_saves_differently() {
        assert_eq!(batch_save_route(0), BatchSaveRoute::Empty);
        assert_eq!(batch_save_route(1), BatchSaveRoute::Single);
        assert_eq!(batch_save_route(2), BatchSaveRoute::Transaction);
        assert_eq!(batch_save_route(7), BatchSaveRoute::Transaction);
    }

    #[test]
    fn unsupported_transaction_errors_fail_closed() {
        assert!(is_unsupported_transaction_error(
            "The active backend cannot provide a rollbackable transaction for a batch; run without use_transaction."
        ));
        assert!(is_unsupported_transaction_error(
            "ROLLBACK not supported: run without use_transaction"
        ));
        assert!(!is_unsupported_transaction_error("duplicate key value violates unique constraint"));
        assert!(!is_unsupported_transaction_error("Connection not found for transaction"));
    }
}
