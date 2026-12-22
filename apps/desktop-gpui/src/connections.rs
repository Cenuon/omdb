use crate::*;
use gpui_kit::component::WindowExt as _;

pub(crate) fn load_sidebar_layout_root() -> serde_json::Value {
    get_json(&format!("{API}/api/layout/sidebar"))
        .ok()
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// Keep one baseline snapshot per connection so the profile submenu has a
/// useful entry even before the user saves a named variant.
pub(crate) fn ensure_default_connection_profiles(
    connections: &[Connection],
    profiles: &mut HashMap<String, Vec<ConnectionProfile>>,
) -> bool {
    let mut changed = false;
    for connection in connections {
        if !profiles.contains_key(&connection.id) {
            profiles.insert(
                connection.id.clone(),
                vec![ConnectionProfile {
                    id: "default".to_string(),
                    name: tr("默认配置").to_string(),
                    config: sanitized_connection_config(connection.full_config()),
                }],
            );
            changed = true;
        }
    }
    changed
}

pub(crate) fn sanitized_connection_config(mut config: serde_json::Value) -> serde_json::Value {
    if let Some(object) = config.as_object_mut() {
        object.retain(|key, _| {
            let key = key.to_ascii_lowercase();
            !key.contains("password")
                && !key.contains("secret")
                && !key.contains("token")
                && key != "connection_string"
                && key != "transport_layers"
                && key != "init_script"
                && key != "database_info"
        });
    }
    config
}

impl Omdb {
    pub(crate) fn persist_sidebar_layout(&self, cx: &gpui_kit::Context<Self>) {
        let settings_root = if self.sidebar_layout_root.is_object() {
            self.sidebar_layout_root.clone()
        } else {
            json!({})
        };
        let settings = OmdbSidebarSettings {
            folders: self.folders.clone(),
            connection_order: self.connection_order.clone(),
            stars: self.stars.clone(),
            profiles: self.connection_profiles.clone(),
            active_profiles: self.active_profiles.clone(),
            show_empty_databases: self.show_empty_databases,
        };
        let settings = serde_json::to_value(settings).unwrap_or_else(|_| json!({}));
        crate::api::spawn(cx, move || {
            let mut stored = load_sidebar_layout_root();
            if !stored.is_object() {
                stored = settings_root;
            }
            stored["omdb"] = settings;
            let _ = post_json(
                &format!("{API}/api/layout/sidebar"),
                &json!({ "layout": stored }),
            );
        })
        .detach();
    }

    pub(crate) fn open_redis_tab_if_none(
        &mut self,
        connection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let already_open = self
            .tabs
            .iter()
            .any(|tab| tab.kind == TabKind::Redis && tab.connection_id == connection_id);
        if already_open {
            return;
        }
        let db = self
            .databases
            .get(connection_id)
            .and_then(|dbs| {
                dbs.iter().find_map(|name| {
                    let count = self
                        .redis_db_key_counts
                        .get(&format!("{connection_id}|{name}"))
                        .copied()
                        .flatten();
                    count
                        .filter(|&c| c > 0)
                        .map(|_| crate::redis_backend::parse_redis_db_index(name))
                })
            })
            .unwrap_or(0);
        self.open_redis_tab(connection_id, db, false, window, cx);
    }

    pub(crate) fn activate_redis_after_load(
        &mut self,
        connection_id: &str,
        databases: Vec<String>,
        counts: Vec<(String, Option<u64>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_redis_databases(connection_id, databases, counts, cx);
        self.open_redis_tab_if_none(connection_id, window, cx);
    }

    pub(crate) fn open_connection(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_connections.insert(id.to_string());
        if let Some(name) = self
            .connections
            .iter()
            .find(|connection| connection.id == id)
            .map(|connection| connection.name.clone())
        {
            self.show_notice(&trf("已打开 {name}", &[("name", name.to_string())]), cx);
        }
        let is_redis = self.is_redis_connection(id);
        if self.databases.contains_key(id) {
            if is_redis {
                self.open_redis_tab_if_none(id, window, cx);
            } else {
                self.refresh_empty_database_status(cx);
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
                            &trf("打开连接失败: {message}", &[("message", message.to_string())]),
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

    pub(crate) fn toggle_star(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        if let Some(index) = self.stars.iter().position(|id| id == connection_id) {
            self.stars.remove(index);
        } else {
            self.stars.push(connection_id.to_string());
        }
        self.persist_sidebar_layout(cx);
        let starred = self.stars.iter().any(|id| id == connection_id);
        self.show_notice(
            if starred {
                tr("已添加星标")
            } else {
                tr("已取消星标")
            },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn set_connection_color(
        &mut self,
        connection_id: &str,
        color: Option<&str>,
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
        let mut config = connection.full_config();
        match color {
            Some(color) if !color.is_empty() => config["color"] = json!(color),
            _ => {
                if let Some(object) = config.as_object_mut() {
                    object.remove("color");
                }
            }
        }
        match save_connection_config(&config) {
            Ok(()) => {
                self.active_profiles.remove(connection_id);
                self.reload(cx);
                self.show_notice(tr("连接颜色已更新"), cx);
            }
            Err(message) => self.show_notice(&trf("设置颜色失败: {message}", &[("message", message.to_string())]), cx),
        }
    }

    pub(crate) fn add_folder(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let folder = SidebarFolder {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            connections: Vec::new(),
        };
        self.open_folders.insert(folder.id.clone());
        self.folders.push(folder);
        self.persist_sidebar_layout(cx);
        self.show_notice(&trf("已新建组「{name}」", &[("name", name.to_string())]), cx);
        cx.notify();
    }

    pub(crate) fn rename_folder(&mut self, folder_id: &str, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(folder) = self
            .folders
            .iter_mut()
            .find(|folder| folder.id == folder_id)
        {
            folder.name = name.to_string();
            self.persist_sidebar_layout(cx);
            self.show_notice(&trf("组已重命名为「{name}」", &[("name", name.to_string())]), cx);
            cx.notify();
        }
    }

    pub(crate) fn delete_folder(&mut self, folder_id: &str, cx: &mut Context<Self>) {
        self.folders.retain(|folder| folder.id != folder_id);
        self.open_folders.remove(folder_id);
        self.persist_sidebar_layout(cx);
        self.show_notice(tr("已删除组，连接仍保留在列表中"), cx);
        cx.notify();
    }

    pub(crate) fn move_connection_to_folder(
        &mut self,
        connection_id: &str,
        folder_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let outcome = match folder_id {
            Some(folder_id) => move_or_reorder_connection(
                &mut self.folders,
                &mut self.connection_order,
                &self.connections,
                connection_id,
                ConnectionDropTarget::Folder(folder_id),
            ),
            None => move_or_reorder_connection(
                &mut self.folders,
                &mut self.connection_order,
                &self.connections,
                connection_id,
                ConnectionDropTarget::Root,
            ),
        };
        if let Some(folder_id) = folder_id {
            if self.folders.iter().any(|folder| folder.id == folder_id) {
                self.open_folders.insert(folder_id.to_string());
            }
        }
        self.persist_sidebar_layout(cx);
        match outcome {
            ConnectionMoveOutcome::MovedToFolder => self.show_notice(tr("已移动到组"), cx),
            ConnectionMoveOutcome::MovedToRoot => self.show_notice(tr("已移出组"), cx),
            ConnectionMoveOutcome::Reordered | ConnectionMoveOutcome::NoOp => {
                if folder_id.is_some() {
                    self.show_notice(tr("已移动到组"), cx);
                } else {
                    self.show_notice(tr("已移出组"), cx);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn reorder_folder(
        &mut self,
        dragged_folder_id: &str,
        target_folder_id: &str,
        cx: &mut Context<Self>,
    ) {
        if reorder_folder_list(&mut self.folders, dragged_folder_id, target_folder_id) {
            self.persist_sidebar_layout(cx);
            cx.notify();
        }
    }

    pub(crate) fn reorder_folder_to_end(
        &mut self,
        dragged_folder_id: &str,
        cx: &mut Context<Self>,
    ) {
        if reorder_folder_list_to_end(&mut self.folders, dragged_folder_id) {
            self.persist_sidebar_layout(cx);
            cx.notify();
        }
    }

    pub(crate) fn drop_connection_on_folder(
        &mut self,
        connection_id: &str,
        folder_id: &str,
        cx: &mut Context<Self>,
    ) {
        let outcome = move_or_reorder_connection(
            &mut self.folders,
            &mut self.connection_order,
            &self.connections,
            connection_id,
            ConnectionDropTarget::Folder(folder_id),
        );
        if outcome == ConnectionMoveOutcome::NoOp {
            return;
        }
        self.open_folders.insert(folder_id.to_string());
        self.persist_sidebar_layout(cx);
        if outcome == ConnectionMoveOutcome::MovedToFolder {
            self.show_notice(tr("已移动到组"), cx);
        }
        cx.notify();
    }

    pub(crate) fn drop_connection_on_connection(
        &mut self,
        connection_id: &str,
        target_connection_id: &str,
        cx: &mut Context<Self>,
    ) {
        let outcome = move_or_reorder_connection(
            &mut self.folders,
            &mut self.connection_order,
            &self.connections,
            connection_id,
            ConnectionDropTarget::Connection(target_connection_id),
        );
        if outcome == ConnectionMoveOutcome::NoOp {
            return;
        }
        self.persist_sidebar_layout(cx);
        match outcome {
            ConnectionMoveOutcome::MovedToFolder => self.show_notice(tr("已移动到组"), cx),
            ConnectionMoveOutcome::MovedToRoot => self.show_notice(tr("已移出组"), cx),
            ConnectionMoveOutcome::Reordered | ConnectionMoveOutcome::NoOp => {}
        }
        cx.notify();
    }

    pub(crate) fn drop_connection_to_root(
        &mut self,
        connection_id: &str,
        cx: &mut Context<Self>,
    ) {
        let outcome = move_or_reorder_connection(
            &mut self.folders,
            &mut self.connection_order,
            &self.connections,
            connection_id,
            ConnectionDropTarget::Root,
        );
        if outcome == ConnectionMoveOutcome::NoOp {
            return;
        }
        self.persist_sidebar_layout(cx);
        if outcome == ConnectionMoveOutcome::MovedToRoot {
            self.show_notice(tr("已移出组"), cx);
        }
        cx.notify();
    }

    pub(crate) fn open_new_folder_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_text_prompt(
            tr("新建组"),
            tr("输入组名，用来整理侧边栏连接"),
            tr("组名"),
            PromptAction::NewFolder,
            window,
            cx,
        );
    }

    pub(crate) fn confirm_delete_connection(
        &mut self,
        connection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .map(|connection| connection.name.clone())
            .unwrap_or_else(|| tr("连接").to_string());
        self.confirm_dialog = Some(ConfirmDialog {
            title: trf("删除连接「{name}」？", &[("name", name.to_string())]),
            message: tr("保存的密码、颜色、分组和配置文件会一并移除。").to_string(),
            warning: None,
            confirm_label: tr("删除").to_string(),
            action: ConfirmAction::DeleteConnection(connection_id.to_string()),
        });
        self.open_confirm_dialog(window, cx);
        cx.notify();
    }

    pub(crate) fn confirm_delete_folder(
        &mut self,
        folder_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .folders
            .iter()
            .find(|folder| folder.id == folder_id)
            .map(|folder| folder.name.clone())
            .unwrap_or_else(|| tr("组").to_string());
        self.confirm_dialog = Some(ConfirmDialog {
            title: trf("删除组「{name}」？", &[("name", name.to_string())]),
            message: tr("组内连接会保留，只移除这个分组。").to_string(),
            warning: None,
            confirm_label: tr("删除组").to_string(),
            action: ConfirmAction::DeleteFolder(folder_id.to_string()),
        });
        self.open_confirm_dialog(window, cx);
        cx.notify();
    }

    pub(crate) fn submit_confirm_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.confirm_dialog.as_ref() else {
            return;
        };
        let action = dialog.action.clone();
        match action {
            ConfirmAction::DeleteConnection(id) => self.delete_connection(&id, cx),
            ConfirmAction::DeleteFolder(id) => self.delete_folder(&id, cx),
            ConfirmAction::DeleteDatabase(connection_id, database) => {
                self.drop_database(&connection_id, &database, cx)
            }
            ConfirmAction::DeleteTable(connection_id, database, table) => {
                self.drop_table(&connection_id, &database, &table, cx)
            }
            ConfirmAction::ClearTable(connection_id, database, table) => {
                self.clear_table(&connection_id, &database, &table, window, cx)
            }
            ConfirmAction::TruncateTable(connection_id, database, table) => {
                self.truncate_table(&connection_id, &database, &table, window, cx)
            }
            ConfirmAction::FlushRedisDb(connection_id, db) => {
                self.flush_redis_db(&connection_id, db, window, cx)
            }
        }
    }

    fn drop_database(&mut self, connection_id: &str, database: &str, cx: &mut Context<Self>) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            self.show_notice(tr("连接不可用"), cx);
            return;
        };
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let schema = self.database_schema(&connection, database);
        let sql = format!("DROP DATABASE {}", connection.quote(database));
        let call_id = connection_id.to_string();
        let call_database = database.to_string();
        crate::api::run_sql(
            cx,
            connection,
            call_database.clone(),
            schema,
            sql,
            move |this, cx, result| match result {
                Ok(_) => {
                    this.close_database(&call_id, &call_database, cx);
                    this.reload(cx);
                    this.show_notice(&trf("已删除数据库「{call_database}」", &[("call_database", call_database.to_string())]), cx);
                }
                Err(message) => {
                    this.show_notice(&trf("删除数据库失败: {message}", &[("message", message.to_string())]), cx);
                }
            },
        );
    }

    pub(crate) fn open_rename_folder_prompt(
        &mut self,
        folder_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self
            .folders
            .iter()
            .find(|folder| folder.id == folder_id)
            .cloned()
        else {
            return;
        };
        self.open_text_prompt(
            tr("重命名组"),
            tr("修改侧边栏中的组名"),
            tr("组名"),
            PromptAction::RenameFolder(folder.id),
            window,
            cx,
        );
        if let Some(prompt) = self.text_prompt.as_mut() {
            prompt.input.update(cx, |input, cx| {
                input.set_value(folder.name, window, cx);
            });
        }
    }

    pub(crate) fn open_new_profile_prompt(
        &mut self,
        connection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_text_prompt(
            tr("保存连接配置文件"),
            tr("保存当前主机、端口和数据库等非敏感设置，后续可一键切换"),
            tr("配置文件名称"),
            PromptAction::NewProfile(connection_id.to_string()),
            window,
            cx,
        );
    }

    fn open_text_prompt(
        &mut self,
        title: &str,
        subtitle: &str,
        placeholder: &str,
        action: PromptAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        self.text_prompt = Some(TextPromptDialog {
            title: title.to_string(),
            subtitle: subtitle.to_string(),
            input,
            action,
            error: None,
        });
        self.open_text_prompt_window(window, cx);
        cx.notify();
    }

    pub(crate) fn prompt_new_database(
        &mut self,
        connection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .is_some_and(Connection::is_read_only)
        {
            self.read_only_notice(cx);
            return;
        }
        self.open_text_prompt(
            tr("新建数据库"),
            tr("输入要创建的数据库名称"),
            tr("数据库名"),
            PromptAction::NewDatabase(connection_id.to_string()),
            window,
            cx,
        );
    }

    pub(crate) fn confirm_delete_database(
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
            self.show_notice(tr("连接不可用"), cx);
            return;
        };
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        self.confirm_dialog = Some(ConfirmDialog {
            title: trf("删除数据库「{database}」？", &[("database", database.to_string())]),
            message: tr("该库中的所有表和数据都会被永久删除。").to_string(),
            warning: production_confirm_warning(&connection, database),
            confirm_label: tr("删除数据库").to_string(),
            action: ConfirmAction::DeleteDatabase(connection_id.to_string(), database.to_string()),
        });
        self.open_confirm_dialog(window, cx);
        cx.notify();
    }

    pub(crate) fn confirm_delete_table(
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
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        self.confirm_dialog = Some(ConfirmDialog {
            title: trf("删除表「{table}」？", &[("table", table.to_string())]),
            message: tr("表结构和数据都会被永久删除。").to_string(),
            warning: production_confirm_warning(&connection, database),
            confirm_label: tr("删除表").to_string(),
            action: ConfirmAction::DeleteTable(
                connection_id.to_string(),
                database.to_string(),
                table.to_string(),
            ),
        });
        self.open_confirm_dialog(window, cx);
        cx.notify();
    }

    pub(crate) fn confirm_clear_table(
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
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let quoted = connection.quote(table);
        let message = trf(
            "将对「{connection}」/「{database}」中的表「{table}」执行 DELETE FROM {table_sql}。这会删除表中的全部行；事务回滚和自增值重置的行为因数据库引擎而异。",
            &[
                ("connection", connection.name.clone()),
                ("database", database.to_string()),
                ("table", table.to_string()),
                ("table_sql", quoted),
            ],
        );
        self.confirm_dialog = Some(ConfirmDialog {
            title: trf("清空表「{table}」？", &[("table", table.to_string())]),
            message,
            warning: production_confirm_warning(&connection, database),
            confirm_label: tr("清空表").to_string(),
            action: ConfirmAction::ClearTable(
                connection_id.to_string(),
                database.to_string(),
                table.to_string(),
            ),
        });
        self.open_confirm_dialog(window, cx);
        cx.notify();
    }

    pub(crate) fn confirm_truncate_table(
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
        if connection.is_read_only() {
            self.read_only_notice(cx);
            return;
        }
        let quoted = connection.quote(table);
        let message = trf(
            "将对「{connection}」/「{database}」中的表「{table}」执行 TRUNCATE TABLE {table_sql}。这会删除表中的全部行；事务回滚和自增值重置的行为因数据库引擎而异。",
            &[
                ("connection", connection.name.clone()),
                ("database", database.to_string()),
                ("table", table.to_string()),
                ("table_sql", quoted),
            ],
        );
        self.confirm_dialog = Some(ConfirmDialog {
            title: trf("截断表「{table}」？", &[("table", table.to_string())]),
            message,
            warning: production_confirm_warning(&connection, database),
            confirm_label: tr("截断表").to_string(),
            action: ConfirmAction::TruncateTable(
                connection_id.to_string(),
                database.to_string(),
                table.to_string(),
            ),
        });
        self.open_confirm_dialog(window, cx);
        cx.notify();
    }

    pub(crate) fn prompt_find_in_database(
        &mut self,
        connection_id: &str,
        database: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_text_prompt(
            tr("在数据库中查找"),
            tr("输入关键词，匹配的表会显示在侧栏"),
            tr("查找内容"),
            PromptAction::FindInDatabase(connection_id.to_string(), database.to_string()),
            window,
            cx,
        );
    }

    pub(crate) fn prompt_rename_table(
        &mut self,
        connection_id: &str,
        database: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .is_some_and(Connection::is_read_only)
        {
            self.read_only_notice(cx);
            return;
        }
        self.open_text_prompt(
            tr("重命名表"),
            tr("修改表名"),
            tr("表名"),
            PromptAction::RenameTable(
                connection_id.to_string(),
                database.to_string(),
                table.to_string(),
            ),
            window,
            cx,
        );
        if let Some(prompt) = self.text_prompt.as_mut() {
            prompt.input.update(cx, |input, cx| {
                input.set_value(table, window, cx);
            });
        }
    }

    pub(crate) fn submit_text_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.text_prompt.as_ref() else {
            return;
        };
        let value = prompt.input.read(cx).value().trim().to_string();
        if value.is_empty() {
            if let Some(prompt) = self.text_prompt.as_mut() {
                prompt.error = Some(tr("名称不能为空").to_string());
            }
            cx.notify();
            return;
        }
        let action = match &prompt.action {
            PromptAction::NewFolder => PromptAction::NewFolder,
            PromptAction::RenameFolder(id) => PromptAction::RenameFolder(id.clone()),
            PromptAction::NewProfile(id) => PromptAction::NewProfile(id.clone()),
            PromptAction::NewDatabase(id) => PromptAction::NewDatabase(id.clone()),
            PromptAction::FindInDatabase(id, database) => {
                PromptAction::FindInDatabase(id.clone(), database.clone())
            }
            PromptAction::RenameTable(id, database, table) => {
                PromptAction::RenameTable(id.clone(), database.clone(), table.clone())
            }
        };
        match action {
            PromptAction::NewFolder => self.add_folder(&value, cx),
            PromptAction::RenameFolder(id) => self.rename_folder(&id, &value, cx),
            PromptAction::NewProfile(id) => self.save_connection_profile(&id, &value, cx),
            PromptAction::NewDatabase(connection_id) => {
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
                } else {
                    let database = self
                        .databases
                        .get(&connection_id)
                        .and_then(|databases| databases.first())
                        .cloned()
                        .or_else(|| connection.default_schema.clone())
                        .unwrap_or_default();
                    let schema = self.database_schema(&connection, &database);
                    let sql = format!("CREATE DATABASE {}", connection.quote(&value));
                    let apply_value = value.clone();
                    crate::api::run_sql(
                        cx,
                        connection,
                        database,
                        schema,
                        sql,
                        move |this, cx, result| {
                            if let Err(message) = result {
                                this.show_notice(&trf("操作失败: {message}", &[("message", message.to_string())]), cx);
                                return;
                            }
                            this.open_connections.insert(connection_id);
                            this.reload(cx);
                            this.show_notice(&trf("已创建数据库「{apply_value}」", &[("apply_value", apply_value.to_string())]), cx);
                        },
                    );
                }
            }
            PromptAction::FindInDatabase(connection_id, database) => {
                let key = format!("{connection_id}|{database}");
                if let Some(connection) = self
                    .connections
                    .iter()
                    .find(|connection| connection.id == connection_id)
                    .cloned()
                {
                    if !self.tables.contains_key(&key) {
                        let schema = self.database_schema(&connection, &database);
                        let fetch_key = key.clone();
                        let fetch_id = connection_id.clone();
                        let fetch_database = database.clone();
                        let task = crate::api::spawn(cx, move || {
                            fetch_tables(&fetch_id, &fetch_database, &schema)
                        });
                        crate::api::after(cx, task, move |this, cx, result| {
                            if let Ok(list) = result {
                                this.tables.insert(fetch_key, list);
                                cx.notify();
                            }
                        });
                    }
                    self.open_connections.insert(connection_id.clone());
                    if let Some(folder) = self
                        .folders
                        .iter()
                        .find(|folder| folder.connections.contains(&connection_id))
                    {
                        self.open_folders.insert(folder.id.clone());
                    }
                    self.open_databases.insert(key);
                    self.filter = value.clone();
                    self.search_open = true;
                    self.search
                        .update(cx, |state, cx| state.set_value(value.clone(), window, cx));
                    cx.notify();
                }
            }
            PromptAction::RenameTable(connection_id, database, table) => {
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
                } else {
                    let schema = self.database_schema(&connection, &database);
                    let sql = format!(
                        "RENAME TABLE {} TO {}",
                        connection.quote(&table),
                        connection.quote(&value)
                    );
                    let call_id = connection_id.clone();
                    let call_database = database.clone();
                    let call_table = table.clone();
                    let call_value = value.clone();
                    crate::api::run_sql(
                        cx,
                        connection,
                        database,
                        schema,
                        sql,
                        move |this, cx, result| {
                            if let Err(message) = result {
                                this.show_notice(&trf("操作失败: {message}", &[("message", message.to_string())]), cx);
                                return;
                            }
                            this.close_table_tabs(&call_id, &call_database, &call_table, cx);
                            this.refresh_database(&call_id, &call_database, cx);
                            this.show_notice(&trf("已将表重命名为「{call_value}」", &[("call_value", call_value.to_string())]), cx);
                        },
                    );
                }
            }
        }
        self.text_prompt = None;
        window.close_dialog(cx);
        cx.notify();
    }

    pub(crate) fn save_connection_profile(
        &mut self,
        connection_id: &str,
        name: &str,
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
        self.connection_profiles
            .entry(connection_id.to_string())
            .or_default()
            .push(ConnectionProfile {
                id: uuid::Uuid::new_v4().to_string(),
                name: name.to_string(),
                config: sanitized_connection_config(connection.full_config()),
            });
        self.persist_sidebar_layout(cx);
        self.show_notice(&trf("已保存配置文件「{name}」", &[("name", name.to_string())]), cx);
        cx.notify();
    }

    pub(crate) fn switch_connection_profile(
        &mut self,
        connection_id: &str,
        profile_id: &str,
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
        let Some(profile) = self
            .connection_profiles
            .get(connection_id)
            .and_then(|profiles| profiles.iter().find(|profile| profile.id == profile_id))
            .cloned()
        else {
            return;
        };
        let mut config = connection.full_config();
        if let Some(object) = profile.config.as_object() {
            for (key, value) in object {
                if key == "id" || key == "name" {
                    continue;
                }
                config[key] = value.clone();
            }
        }
        config["id"] = json!(connection.id);
        config["name"] = json!(connection.name);
        match save_connection_config(&config) {
            Ok(()) => {
                self.active_profiles
                    .insert(connection_id.to_string(), profile_id.to_string());
                self.persist_sidebar_layout(cx);
                self.reload(cx);
                self.show_notice(&trf("已切换到「{}」", &[("", profile.name.to_string())]), cx);
            }
            Err(message) => self.show_notice(&trf("切换配置失败: {message}", &[("message", message.to_string())]), cx),
        }
    }

    pub(crate) fn delete_active_profile(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let Some(profile_id) = self.active_profiles.remove(connection_id) else {
            return;
        };
        if let Some(profiles) = self.connection_profiles.get_mut(connection_id) {
            profiles.retain(|profile| profile.id != profile_id);
        }
        self.persist_sidebar_layout(cx);
        self.show_notice(tr("已删除当前配置文件"), cx);
        cx.notify();
    }

    pub(crate) fn share_connection(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
        else {
            return;
        };
        let config = sanitized_connection_config(connection.full_config());
        let text = serde_json::to_string_pretty(&config).unwrap_or_default();
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.show_notice(tr("已复制脱敏连接配置到剪贴板"), cx);
    }

    pub(crate) fn duplicate_connection(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .cloned()
        else {
            return;
        };
        let mut copy_name = trf("{} 副本", &[("", connection.name.to_string())]);
        let mut suffix = 2;
        while self.connections.iter().any(|item| item.name == copy_name) {
            copy_name = trf("{} 副本 {}", &[("", connection.name.to_string()), ("", suffix.to_string())]);
            suffix += 1;
        }
        let copy_id = uuid::Uuid::new_v4().to_string();
        let source_id = connection.id.clone();
        let payload = json!({
            "sourceId": connection.id,
            "copyId": copy_id,
            "copyName": copy_name,
        });
        let name = copy_name.clone();
        let id = copy_id.clone();
        let task = crate::api::spawn(cx, move || {
            post_json(&format!("{API}/api/connection/mcp/duplicate"), &payload)
        });
        crate::api::after(cx, task, move |this, cx, result| match result {
            Ok(_) => {
                let folder_id = this
                    .folders
                    .iter()
                    .find(|folder| folder.connections.contains(&source_id))
                    .map(|folder| folder.id.clone());
                if let Some(folder_id) = folder_id {
                    if let Some(folder) = this
                        .folders
                        .iter_mut()
                        .find(|folder| folder.id == folder_id)
                    {
                        folder.connections.push(id.clone());
                    }
                }
                if this.stars.contains(&source_id) {
                    this.stars.push(id.clone());
                }
                if let Some(profiles) = this.connection_profiles.get(&source_id).cloned() {
                    this.connection_profiles.insert(id.clone(), profiles);
                }
                if let Some(active) = this.active_profiles.get(&source_id).cloned() {
                    this.active_profiles.insert(id.clone(), active);
                }
                this.persist_sidebar_layout(cx);
                this.reload(cx);
                this.show_notice(&trf("已复制为「{name}」", &[("name", name.to_string())]), cx);
            }
            Err(message) => this.show_notice(&trf("复制连接失败: {message}", &[("message", message.to_string())]), cx),
        });
    }

    pub(crate) fn delete_connection(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let removed_id = connection_id.to_string();
        let payload = json!({ "configs": [], "removedIds": [connection_id] });
        let task = crate::api::spawn(cx, move || {
            post_json(&format!("{API}/api/connection/save"), &payload)
        });
        crate::api::after(cx, task, move |this, cx, result| {
            if let Err(message) = result {
                this.show_notice(&trf("删除连接失败: {message}", &[("message", message.to_string())]), cx);
                return;
            }
            this.finish_delete_connection(&removed_id, cx);
        });
    }

    fn finish_delete_connection(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let removed_name = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .map(|connection| connection.name.clone())
            .unwrap_or_else(|| tr("连接").to_string());
        self.connections
            .retain(|connection| connection.id != connection_id);
        self.open_connections.remove(connection_id);
        self.databases.remove(connection_id);
        let prefix = format!("{connection_id}|");
        self.open_databases.retain(|key| !key.starts_with(&prefix));
        self.tables.retain(|key, _| !key.starts_with(&prefix));
        self.schemas.retain(|key, _| !key.starts_with(&prefix));
        self.database_has_tables
            .retain(|key, _| !key.starts_with(&prefix));
        for folder in &mut self.folders {
            folder.connections.retain(|id| id != connection_id);
        }
        self.stars.retain(|id| id != connection_id);
        self.connection_profiles.remove(connection_id);
        self.active_profiles.remove(connection_id);

        let active_tab_key = self
            .active
            .and_then(|index| self.tabs.get(index))
            .map(|tab| tab.key.clone());
        let active_query_key = self
            .active_query
            .and_then(|index| self.queries.get(index))
            .map(|query| query.key.clone());
        let active_table_removed = active_tab_key
            .as_ref()
            .is_some_and(|key| !self.tabs.iter().any(|tab| &tab.key == key));
        let active_query_removed = active_query_key
            .as_ref()
            .is_some_and(|key| !self.queries.iter().any(|query| &query.key == key));
        self.tabs.retain(|tab| tab.connection_id != connection_id);
        self.queries
            .retain(|query| query.connection_id != connection_id);
        self.active =
            active_tab_key.and_then(|key| self.tabs.iter().position(|tab| tab.key == key));
        self.active_query =
            active_query_key.and_then(|key| self.queries.iter().position(|query| query.key == key));
        if self.active.is_none() && !self.tabs.is_empty() {
            self.active = Some(0);
        }
        if self.active_query.is_none() && !self.queries.is_empty() {
            self.active_query = Some(0);
        }
        if self.queries.is_empty() {
            self.show_query = false;
        }
        if active_table_removed || active_query_removed {
            self.grid = None;
            self.columns.clear();
            self.rows.clear();
        }

        self.persist_sidebar_layout(cx);
        self.reload(cx);
        self.show_notice(&trf("已删除连接「{removed_name}」", &[("removed_name", removed_name.to_string())]), cx);
    }

    pub(crate) fn toggle_show_empty_databases(&mut self, show: bool, cx: &mut Context<Self>) {
        self.show_empty_databases = show;
        self.persist_sidebar_layout(cx);
        if !show {
            self.refresh_empty_database_status(cx);
            self.show_notice(tr("正在检测空数据库"), cx);
        } else {
            self.show_notice(tr("已显示空数据库"), cx);
        }
        cx.notify();
    }

    pub(crate) fn refresh_empty_database_status(&mut self, cx: &mut Context<Self>) {
        if self.show_empty_databases {
            return;
        }
        let mut targets = Vec::new();
        for connection_id in &self.open_connections {
            let Some(connection) = self
                .connections
                .iter()
                .find(|connection| &connection.id == connection_id)
                .filter(|connection| !connection.skip_empty_database_probe())
                .cloned()
            else {
                continue;
            };
            let Some(databases) = self.databases.get(connection_id).cloned() else {
                continue;
            };
            targets.push((connection, databases));
        }
        if targets.is_empty() {
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let mut statuses = HashMap::new();
            for (connection, databases) in targets {
                for database in databases {
                    let key = format!("{}|{}", connection.id, database);
                    let schema = pick_preferred_schema(
                        &connection,
                        &fetch_schemas(&connection.id, &database).unwrap_or_default(),
                    )
                    .unwrap_or_else(|| database.clone());
                    let has_tables = fetch_tables(&connection.id, &database, &schema)
                        .map(|tables| !tables.is_empty())
                        .unwrap_or(true);
                    statuses.insert(key, has_tables);
                }
            }
            statuses
        });
        cx.spawn(async move |weak, cx| {
            let statuses = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.database_has_tables.extend(statuses);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refresh_connection(&mut self, connection_id: &str, cx: &mut Context<Self>) {
        let name = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id)
            .map(|connection| connection.name.clone())
            .unwrap_or_else(|| tr("连接").to_string());
        self.reload(cx);
        self.refresh_empty_database_status(cx);
        self.show_notice(&trf("已刷新 {name}", &[("name", name.to_string())]), cx);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConnectionDropTarget<'a> {
    Folder(&'a str),
    Connection(&'a str),
    Root,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConnectionMoveOutcome {
    MovedToFolder,
    MovedToRoot,
    Reordered,
    NoOp,
}

pub(crate) fn ordered_ungrouped_connections<'a>(
    connections: &'a [Connection],
    placed: &HashSet<String>,
    connection_order: &[String],
) -> Vec<&'a Connection> {
    let mut by_id: HashMap<&str, &'a Connection> = connections
        .iter()
        .filter(|connection| !placed.contains(&connection.id))
        .map(|connection| (connection.id.as_str(), connection))
        .collect();
    let mut ordered = Vec::with_capacity(by_id.len());
    for id in connection_order {
        if let Some(connection) = by_id.remove(id.as_str()) {
            ordered.push(connection);
        }
    }
    for connection in connections {
        if let Some(connection) = by_id.remove(connection.id.as_str()) {
            ordered.push(connection);
        }
    }
    ordered
}

pub(crate) fn reorder_folder_list(
    folders: &mut Vec<SidebarFolder>,
    dragged_id: &str,
    target_id: &str,
) -> bool {
    if dragged_id == target_id {
        return false;
    }
    let Some(from_idx) = folders.iter().position(|folder| folder.id == dragged_id) else {
        return false;
    };
    let Some(to_idx) = folders.iter().position(|folder| folder.id == target_id) else {
        return false;
    };
    let item = folders.remove(from_idx);
    folders.insert(to_idx, item);
    true
}

pub(crate) fn reorder_folder_list_to_end(
    folders: &mut Vec<SidebarFolder>,
    dragged_id: &str,
) -> bool {
    let Some(from_idx) = folders.iter().position(|folder| folder.id == dragged_id) else {
        return false;
    };
    if from_idx + 1 >= folders.len() {
        return false;
    }
    let item = folders.remove(from_idx);
    folders.push(item);
    true
}

fn current_ungrouped_ids(
    folders: &[SidebarFolder],
    connection_order: &[String],
    all_connections: &[Connection],
) -> Vec<String> {
    let mut placed = HashSet::new();
    for folder in folders {
        for id in &folder.connections {
            placed.insert(id.clone());
        }
    }
    ordered_ungrouped_connections(all_connections, &placed, connection_order)
        .into_iter()
        .map(|connection| connection.id.clone())
        .collect()
}

pub(crate) fn move_or_reorder_connection(
    folders: &mut [SidebarFolder],
    connection_order: &mut Vec<String>,
    all_connections: &[Connection],
    dragged_id: &str,
    target: ConnectionDropTarget<'_>,
) -> ConnectionMoveOutcome {
    if let ConnectionDropTarget::Connection(target_id) = target {
        if target_id == dragged_id {
            return ConnectionMoveOutcome::NoOp;
        }
    }
    let prev_folder = folders
        .iter()
        .find(|folder| folder.connections.iter().any(|id| id == dragged_id))
        .map(|folder| folder.id.clone());

    match target {
        ConnectionDropTarget::Folder(folder_id) => {
            let Some(target_folder_idx) = folders.iter().position(|folder| folder.id == folder_id)
            else {
                return ConnectionMoveOutcome::NoOp;
            };
            if prev_folder.as_deref() == Some(folder_id)
                && folders[target_folder_idx].connections.last().map(String::as_str)
                    == Some(dragged_id)
            {
                return ConnectionMoveOutcome::NoOp;
            }
            for folder in folders.iter_mut() {
                folder.connections.retain(|id| id != dragged_id);
            }
            connection_order.retain(|id| id != dragged_id);
            folders[target_folder_idx]
                .connections
                .push(dragged_id.to_string());
            if prev_folder.as_deref() == Some(folder_id) {
                ConnectionMoveOutcome::Reordered
            } else {
                ConnectionMoveOutcome::MovedToFolder
            }
        }
        ConnectionDropTarget::Root => {
            let mut order = current_ungrouped_ids(folders, connection_order, all_connections);
            if prev_folder.is_none() && order.last().map(String::as_str) == Some(dragged_id) {
                return ConnectionMoveOutcome::NoOp;
            }
            for folder in folders.iter_mut() {
                folder.connections.retain(|id| id != dragged_id);
            }
            order.retain(|id| id != dragged_id);
            order.push(dragged_id.to_string());
            *connection_order = order;
            if prev_folder.is_some() {
                ConnectionMoveOutcome::MovedToRoot
            } else {
                ConnectionMoveOutcome::Reordered
            }
        }
        ConnectionDropTarget::Connection(target_id) => {
            let target_folder_idx = folders
                .iter()
                .position(|folder| folder.connections.iter().any(|id| id == target_id));
            if let Some(tf_idx) = target_folder_idx {
                let target_folder_id = folders[tf_idx].id.clone();
                let same_folder = prev_folder.as_deref() == Some(target_folder_id.as_str());
                let from_idx = folders[tf_idx]
                    .connections
                    .iter()
                    .position(|id| id == dragged_id);
                let orig_to_idx = folders[tf_idx]
                    .connections
                    .iter()
                    .position(|id| id == target_id)
                    .unwrap_or(0);
                for folder in folders.iter_mut() {
                    folder.connections.retain(|id| id != dragged_id);
                }
                connection_order.retain(|id| id != dragged_id);
                let new_target_idx = folders[tf_idx]
                    .connections
                    .iter()
                    .position(|id| id == target_id)
                    .unwrap_or(folders[tf_idx].connections.len());
                let insert_at = if same_folder && from_idx.is_some_and(|from| from < orig_to_idx) {
                    (new_target_idx + 1).min(folders[tf_idx].connections.len())
                } else {
                    new_target_idx
                };
                folders[tf_idx]
                    .connections
                    .insert(insert_at, dragged_id.to_string());
                if same_folder {
                    ConnectionMoveOutcome::Reordered
                } else {
                    ConnectionMoveOutcome::MovedToFolder
                }
            } else {
                let mut order = current_ungrouped_ids(folders, connection_order, all_connections);
                let same_root = prev_folder.is_none();
                let from_idx = order.iter().position(|id| id == dragged_id);
                let orig_to_idx = order.iter().position(|id| id == target_id);
                for folder in folders.iter_mut() {
                    folder.connections.retain(|id| id != dragged_id);
                }
                order.retain(|id| id != dragged_id);
                let new_target_idx = order
                    .iter()
                    .position(|id| id == target_id)
                    .unwrap_or(order.len());
                let insert_at =
                    if same_root && from_idx.is_some() && orig_to_idx.is_some() && from_idx < orig_to_idx {
                        (new_target_idx + 1).min(order.len())
                    } else {
                        new_target_idx
                    };
                order.insert(insert_at, dragged_id.to_string());
                *connection_order = order;
                if prev_folder.is_some() {
                    ConnectionMoveOutcome::MovedToRoot
                } else {
                    ConnectionMoveOutcome::Reordered
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(id: &str) -> Connection {
        Connection {
            id: id.to_string(),
            name: id.to_string(),
            db_type: "mysql".to_string(),
            driver_profile: None,
            default_schema: None,
            config: serde_json::json!({}),
        }
    }

    fn folder(id: &str, connections: &[&str]) -> SidebarFolder {
        SidebarFolder {
            id: id.to_string(),
            name: id.to_string(),
            connections: connections.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn reorder_folders_moves_forward_and_backward() {
        let mut folders = vec![folder("f1", &[]), folder("f2", &[]), folder("f3", &[])];
        assert!(reorder_folder_list(&mut folders, "f1", "f3"));
        let ids: Vec<&str> = folders.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, vec!["f2", "f3", "f1"]);

        assert!(reorder_folder_list(&mut folders, "f1", "f2"));
        let ids: Vec<&str> = folders.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, vec!["f1", "f2", "f3"]);

        assert!(!reorder_folder_list(&mut folders, "f2", "f2"));

        assert!(reorder_folder_list_to_end(&mut folders, "f1"));
        let ids: Vec<&str> = folders.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, vec!["f2", "f3", "f1"]);
        assert!(!reorder_folder_list_to_end(&mut folders, "f1"));
    }

    #[test]
    fn ordered_ungrouped_respects_saved_order_and_appends_new() {
        let conns = vec![conn("c1"), conn("c2"), conn("c3"), conn("c4")];
        let mut placed = HashSet::new();
        placed.insert("c2".to_string());
        let order = vec!["c4".to_string(), "c1".to_string()];
        let ordered = ordered_ungrouped_connections(&conns, &placed, &order);
        let ids: Vec<&str> = ordered.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["c4", "c1", "c3"]);
    }

    #[test]
    fn move_and_reorder_connections_across_groups_and_root() {
        let conns = vec![conn("c1"), conn("c2"), conn("c3"), conn("c4")];
        let mut folders = vec![folder("f1", &["c1", "c2"]), folder("f2", &[])];
        let mut order = Vec::new();

        // Reorder c1 after c2 inside f1.
        assert_eq!(
            move_or_reorder_connection(
                &mut folders,
                &mut order,
                &conns,
                "c1",
                ConnectionDropTarget::Connection("c2"),
            ),
            ConnectionMoveOutcome::Reordered
        );
        assert_eq!(folders[0].connections, vec!["c2", "c1"]);

        // Move c3 into f1 before c1.
        assert_eq!(
            move_or_reorder_connection(
                &mut folders,
                &mut order,
                &conns,
                "c3",
                ConnectionDropTarget::Connection("c1"),
            ),
            ConnectionMoveOutcome::MovedToFolder
        );
        assert_eq!(folders[0].connections, vec!["c2", "c3", "c1"]);

        // Move c2 out of f1 to root.
        assert_eq!(
            move_or_reorder_connection(
                &mut folders,
                &mut order,
                &conns,
                "c2",
                ConnectionDropTarget::Root,
            ),
            ConnectionMoveOutcome::MovedToRoot
        );
        assert_eq!(folders[0].connections, vec!["c3", "c1"]);
        assert_eq!(order, vec!["c4", "c2"]);

        // Reorder c2 before c4 at root.
        assert_eq!(
            move_or_reorder_connection(
                &mut folders,
                &mut order,
                &conns,
                "c2",
                ConnectionDropTarget::Connection("c4"),
            ),
            ConnectionMoveOutcome::Reordered
        );
        assert_eq!(order, vec!["c2", "c4"]);

        // Drop c3 onto folder f2.
        assert_eq!(
            move_or_reorder_connection(
                &mut folders,
                &mut order,
                &conns,
                "c3",
                ConnectionDropTarget::Folder("f2"),
            ),
            ConnectionMoveOutcome::MovedToFolder
        );
        assert_eq!(folders[0].connections, vec!["c1"]);
        assert_eq!(folders[1].connections, vec!["c3"]);
    }
}
