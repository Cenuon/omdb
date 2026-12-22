use super::common::*;
use gpui_kit::component::FocusableExt as _;
use super::connection_menu::{connection_context_menu, ConnectionMenuState};
use super::database_menu::{
    database_context_menu, folder_context_menu, redis_database_context_menu, table_context_menu,
};
use crate::*;

const TREE_INDENT_STEP: f32 = 16.;
/// The connection's chevron, its gap and its database icon.
const CONNECTION_GLYPH_INSET: f32 = 33.;
const DATABASE_INDENT: f32 = CONNECTION_GLYPH_INSET + TREE_INDENT_STEP;
const TABLE_INDENT: f32 = DATABASE_INDENT + TREE_INDENT_STEP;

fn text_matches(filter: &str, text: &str) -> bool {
    filter.is_empty() || text.to_lowercase().contains(filter)
}

impl Omdb {
    pub(crate) fn connection_row(
        &self,
        connection: &Connection,
        depth: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_open =
            self.open_connections.contains(&connection.id) || !self.filter.trim().is_empty();
        let id = connection.id.clone();
        let colors = cx.theme().colors;
        let starred = self.stars.iter().any(|id| id == &connection.id);
        let selected =
            self.selected.as_ref() == Some(&TreeSelection::Connection(connection.id.clone()));
        let tint = connection_tint(connection);
        let background = if selected {
            crate::theme::tree_selection()
        } else {
            tint.unwrap_or_else(gpui_kit::transparent_black)
        };
        let hover = if selected {
            background
        } else {
            colors.sidebar_accent
        };
        let mut row = Button::new(SharedString::from(format!("conn-{}", connection.id)))
            .custom(gpui_kit::component::button::ButtonCustomVariant::from_colors(
                background,
                colors.foreground,
                hover,
                hover,
            ))
            .relative()
            .focus_ring(false)
            .w_full()
            .h_8()
            .flex_none()
            .pl(px(12. + depth * TREE_INDENT_STEP))
            .pr_2()
            .gap_2()
            .justify_start()
            .items_center()
            .rounded(px(1.))
            .text_sm()
            .accessibility_label(connection.name.clone())
            .child(
                Icon::new(if is_open {
                    AssetIcon::ChevronDown
                } else {
                    AssetIcon::ChevronRight
                })
                .with_size(px(16.))
                .text_color(colors.muted_foreground),
            )
            .child({
                let engine = connection
                    .driver_profile
                    .clone()
                    .unwrap_or_else(|| connection.db_type.clone());
                connection_icon(&engine, is_open, colors.muted_foreground)
            })
            .child(div().min_w_0().truncate().child(connection.name.clone()));
        if connection.is_read_only() {
            row = row.child(ui::controls::status_tag(tr("只读"), colors.warning, colors));
        }
        if connection.production_badge_scope() == "connection"
            && connection.has_production_protection()
        {
            row = row.child(ui::controls::status_tag("PROD", colors.danger, colors));
        }
        if starred {
            row = row.child(div().flex_1()).child(
                Icon::new(AssetIcon::StarFill)
                    .with_size(px(16.))
                    .text_color(crate::theme::mark_ink()),
            );
        } else {
            row = row.child(div().flex_1());
        }
        let menu_state = ConnectionMenuState {
            connection: connection.clone(),
            folders: self.folders.clone(),
            stars: self.stars.clone(),
            profiles: self
                .connection_profiles
                .get(&connection.id)
                .cloned()
                .unwrap_or_default(),
            active_profile: self.active_profiles.get(&connection.id).cloned(),
            show_empty_databases: self.show_empty_databases,
        };
        let app = cx.entity().downgrade();
        row.on_click(
            cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                if event.click_count() >= 2 || event.mouse_position().is_none() {
                    this.toggle_connection(&id, window, cx);
                } else {
                    this.selected = Some(TreeSelection::Connection(id.clone()));
                    cx.notify();
                }
            }),
        )
        .on_key_down(|event, window, cx| match event.keystroke.key.as_str() {
            "down" => window.focus_next(cx),
            "up" => window.focus_prev(cx),
            _ => {}
        })
        .context_menu(move |menu, window, cx| {
            connection_context_menu(menu, window, cx, app.clone(), menu_state.clone())
        })
    }

    pub(crate) fn database_row(
        &self,
        connection_id: &str,
        database: &str,
        depth: f32,
        tint: Option<Hsla>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors;
        let conn_id = connection_id.to_string();
        let db_name = database.to_string();
        let selected = self.selected.as_ref()
            == Some(&TreeSelection::Database(
                connection_id.to_string(),
                database.to_string(),
            ));
        let selected_bg = selected.then(crate::theme::tree_selection);
        let open_key = format!("{connection_id}|{database}");
        let open_now = self.open_databases.contains(&open_key);
        let is_redis = self.is_redis_connection(connection_id);
        let redis_count = is_redis
            .then(|| self.redis_db_key_counts.get(&open_key).copied().flatten())
            .flatten();
        let data_family = crate::fonts::active(cx).data_family.clone();
        let menu_app = cx.entity().downgrade();
        let menu_conn = conn_id.clone();
        let menu_db = db_name.clone();
        let connection = self
            .connections
            .iter()
            .find(|connection| connection.id == connection_id);
        let menu_read_only = connection.is_some_and(Connection::is_read_only);
        let show_production = connection.is_some_and(|connection| {
            connection.production_badge_scope() == "database"
                && connection.is_production_database(database)
        });
        // A connection starts its glyph at 12 + 13 (chevron) + 8 (gap) = 33.
        // A database is its child, so it starts one whole tree step further
        // in. The sticky copy calls this with the same depth, so scrolling
        // keeps the row at exactly the same horizontal position.
        tree_row_tinted(
            format!("db-{connection_id}|{database}"),
            DATABASE_INDENT + depth * TREE_INDENT_STEP,
            crate::ui::icons::database(open_now, 16.),
            database.to_string(),
            colors,
            tint,
            selected_bg,
            cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                if event.click_count() >= 2 || event.mouse_position().is_none() {
                    if is_redis {
                        let db_idx = crate::redis_backend::parse_redis_db_index(&db_name);
                        this.open_redis_tab(&conn_id, db_idx, false, window, cx);
                    } else {
                        let was_open = this.open_databases.contains(&open_key);
                        this.toggle_database(&conn_id, &db_name, cx);
                        if !was_open && this.open_databases.contains(&open_key) {
                            this.open_database_objects(&conn_id, &db_name, cx);
                        }
                    }
                } else {
                    this.selected = Some(TreeSelection::Database(conn_id.clone(), db_name.clone()));
                    cx.notify();
                }
            }),
        )
        .when(show_production, |this| {
            this.child(ui::controls::status_tag("PROD", colors.danger, colors))
        })
        .when_some(redis_count, |this, count| {
            this.child(
                div()
                    .flex_none()
                    .text_xs()
                    .font_family(data_family.clone())
                    .text_color(colors.muted_foreground)
                    .child(count.to_string()),
            )
        })
        .context_menu(move |menu, window, cx| {
            let read_only = menu_read_only;
            if is_redis {
                redis_database_context_menu(
                    menu,
                    cx,
                    menu_app.clone(),
                    menu_conn.clone(),
                    menu_db.clone(),
                    read_only,
                )
            } else {
                database_context_menu(
                    menu,
                    window,
                    cx,
                    menu_app.clone(),
                    menu_conn.clone(),
                    menu_db.clone(),
                    read_only,
                )
            }
        })
    }

    fn folder_row(&self, folder: &SidebarFolder, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let open = self.open_folders.contains(&folder.id);
        let id = folder.id.clone();
        let selected = self.selected.as_ref() == Some(&TreeSelection::Folder(folder.id.clone()));
        let menu_app = cx.entity().downgrade();
        let menu_folder = folder.id.clone();
        let background = if selected {
            crate::theme::tree_selection()
        } else {
            gpui_kit::transparent_black()
        };
        let hover = if selected {
            background
        } else {
            colors.sidebar_accent
        };
        Button::new(SharedString::from(format!("folder-{}", folder.id)))
            .custom(gpui_kit::component::button::ButtonCustomVariant::from_colors(
                background,
                colors.foreground,
                hover,
                hover,
            ))
            .relative()
            .focus_ring(false)
            .w_full()
            .h_8()
            .flex_none()
            .pl(px(12.))
            .pr_2()
            .gap_2()
            .justify_start()
            .items_center()
            .rounded(px(1.))
            .text_sm()
            .accessibility_label(folder.name.clone())
            .child(
                Icon::new(if open {
                    AssetIcon::ChevronDown
                } else {
                    AssetIcon::ChevronRight
                })
                .with_size(px(16.))
                .text_color(colors.muted_foreground),
            )
            .child(
                Icon::new(if open {
                    AssetIcon::FolderOpen
                } else {
                    AssetIcon::Folder
                })
                .with_size(px(16.))
                .text_color(colors.muted_foreground),
            )
            .child(div().min_w_0().truncate().child(folder.name.clone()))
            .child(div().flex_1())
            .on_click(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                    if event.click_count() >= 2 || event.mouse_position().is_none() {
                        if !this.open_folders.remove(&id) {
                            this.open_folders.insert(id.clone());
                        }
                        cx.notify();
                    } else {
                        this.selected = Some(TreeSelection::Folder(id.clone()));
                        cx.notify();
                    }
                }),
            )
            .on_key_down(|event, window, cx| match event.keystroke.key.as_str() {
                "down" => window.focus_next(cx),
                "up" => window.focus_prev(cx),
                _ => {}
            })
            .context_menu(move |menu, _, cx| {
                folder_context_menu(menu, cx, menu_app.clone(), menu_folder.clone())
            })
    }

    fn folder_drag_row(
        &self,
        folder: &SidebarFolder,
        folder_index: usize,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let colors = cx.theme().colors;
        let drop_tint = crate::theme::tree_selection();
        let accent_border = colors.primary;
        let folder_payload = DragFolder {
            id: folder.id.clone(),
            name: folder.name.clone(),
            index: folder_index,
        };
        let hover_folder_id = folder.id.clone();
        let drop_folder_id_for_folder = folder.id.clone();
        let drop_folder_id_for_conn = folder.id.clone();
        div()
            .id(SharedString::from(format!("drag-folder-{}", folder.id)))
            .w_full()
            .on_drag(folder_payload, |drag, _, _, cx| {
                cx.new(|_| SidebarDragPreview {
                    label: drag.name.clone(),
                    is_folder: true,
                })
            })
            .drag_over::<DragFolder>(move |style, drag, _, _| {
                if drag.id == hover_folder_id {
                    style
                } else if drag.index < folder_index {
                    style
                        .bg(drop_tint)
                        .border_b_2()
                        .border_color(accent_border)
                } else {
                    style
                        .bg(drop_tint)
                        .border_t_2()
                        .border_color(accent_border)
                }
            })
            .drag_over::<DragConnection>(move |style, _, _, _| {
                style
                    .bg(drop_tint)
                    .border_1()
                    .border_color(accent_border)
            })
            .on_drop(cx.listener(move |this, drag: &DragFolder, _, cx| {
                this.reorder_folder(&drag.id, &drop_folder_id_for_folder, cx);
            }))
            .on_drop(cx.listener(move |this, drag: &DragConnection, _, cx| {
                this.drop_connection_on_folder(&drag.id, &drop_folder_id_for_conn, cx);
            }))
            .child(self.folder_row(folder, cx))
            .into_any_element()
    }

    fn append_connection_rows(
        &self,
        connection: &Connection,
        depth: f32,
        owner_folder: Option<(String, usize)>,
        searching: bool,
        filter: &str,
        rows: &mut Vec<gpui_kit::AnyElement>,
        entries: &mut Vec<TreeEntry>,
        cx: &mut Context<Self>,
    ) {
        let colors = cx.theme().colors;
        let child_tint = connection_child_tint(connection);
        let conn_match =
            text_matches(filter, &connection.name) || text_matches(filter, &connection.db_type);
        let mut children = Vec::new();
        let mut child_entries = Vec::new();

        let is_redis = connection.db_type.eq_ignore_ascii_case("redis");
        let object_group_label = connection.sidebar_object_group_label();
        let mut visible_databases = 0usize;
        for database in self
            .databases
            .get(&connection.id)
            .cloned()
            .unwrap_or_default()
        {
            let key = format!("{}|{}", connection.id, database);
            if !searching
                && !self.show_empty_databases
                && self.database_has_tables.get(&key) == Some(&false)
            {
                continue;
            }
            let db_match = text_matches(filter, &database);
            let tables = if is_redis {
                Vec::new()
            } else {
                self.tables.get(&key).cloned().unwrap_or_default()
            };
            let any_table_match = tables.iter().any(|table| text_matches(filter, table));
            if searching && !conn_match && !db_match && !any_table_match {
                continue;
            }

            let db_open = !is_redis && (self.open_databases.contains(&key) || searching);
            visible_databases += 1;
            children.push(
                self.database_row(&connection.id, &database, depth, child_tint, cx)
                    .into_any_element(),
            );
            child_entries.push(TreeEntry::Database(connection.id.clone(), database.clone()));
            if !db_open {
                continue;
            }

            children.push(
                div()
                    .w_full()
                    .pl(px(TABLE_INDENT + depth * TREE_INDENT_STEP))
                    .pt_1()
                    .pb_1()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(object_group_label)
                    .into_any_element(),
            );

            if !searching && !self.tables.contains_key(&key) {
                children.push(
                    div()
                        .w_full()
                        .pl(px(TABLE_INDENT + depth * TREE_INDENT_STEP))
                        .py_1()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(tr("正在加载…"))
                        .into_any_element(),
                );
                continue;
            }

            if !searching && tables.is_empty() {
                children.push(
                    div()
                        .w_full()
                        .pl(px(TABLE_INDENT + depth * TREE_INDENT_STEP))
                        .py_1()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(tr("暂无对象"))
                        .into_any_element(),
                );
                continue;
            }

            for table in tables {
                if searching && !conn_match && !db_match && !text_matches(filter, &table) {
                    continue;
                }
                let conn_id = connection.id.clone();
                let db_name = database.clone();
                let table_name = table.clone();
                let selected = self.selected.as_ref()
                    == Some(&TreeSelection::Table(
                        connection.id.clone(),
                        database.clone(),
                        table.clone(),
                    ));
                let selected_bg = selected.then(crate::theme::tree_selection);
                let size_text = self
                    .table_sizes
                    .get(&format!("{}|{}|{}", connection.id, database, table))
                    .cloned()
                    .unwrap_or_default();
                let menu_app = cx.entity().downgrade();
                let menu_conn = connection.id.clone();
                let menu_db = database.clone();
                let table_read_only = connection.is_read_only();
                let menu_table = table.clone();
                let menu_profiles = self
                    .connection_profiles
                    .get(&connection.id)
                    .cloned()
                    .unwrap_or_default();
                let menu_active = self.active_profiles.get(&connection.id).cloned();
                let menu_db_type = connection.db_type.clone();
                children.push(
                    tree_row_tinted(
                        format!("t-{}|{}|{}", connection.id, database, table),
                        TABLE_INDENT + depth * TREE_INDENT_STEP,
                        crate::ui::icons::table(selected, 16.),
                        table.clone(),
                        colors,
                        child_tint,
                        selected_bg,
                        cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                            if event.click_count() >= 2 {
                                this.open_table(&conn_id, &db_name, &table_name, window, cx);
                            } else {
                                this.selected = Some(TreeSelection::Table(
                                    conn_id.clone(),
                                    db_name.clone(),
                                    table_name.clone(),
                                ));
                                cx.notify();
                            }
                        }),
                    )
                    .when(
                        connection.production_badge_scope() == "table"
                            && connection.is_production_database(&database),
                        |this| this.child(ui::controls::status_tag("PROD", colors.danger, colors)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .font_family(crate::fonts::active(cx).data_family.clone())
                            .text_color(colors.muted_foreground)
                            .child(size_text),
                    )
                    .context_menu(move |menu, window, cx| {
                        table_context_menu(
                            menu,
                            window,
                            cx,
                            menu_app.clone(),
                            menu_conn.clone(),
                            menu_db.clone(),
                            menu_table.clone(),
                            menu_profiles.clone(),
                            menu_active.clone(),
                            table_read_only,
                            menu_db_type.clone(),
                        )
                    })
                    .into_any_element(),
                );
                child_entries.push(TreeEntry::Table(connection.id.clone(), database.clone()));
            }
        }

        if !searching && self.open_connections.contains(&connection.id) && visible_databases == 0
        {
            let placeholder = if !self.databases.contains_key(&connection.id) {
                tr("正在加载…")
            } else {
                tr("暂无对象")
            };
            children.push(
                div()
                    .w_full()
                    .pl(px(DATABASE_INDENT + depth * TREE_INDENT_STEP))
                    .py_1()
                    .text_xs()
                    .text_color(colors.muted_foreground)
                    .child(placeholder)
                    .into_any_element(),
            );
        }

        if !searching && crate::views::user_admin::entry_visible(connection) {
            let conn_id = connection.id.clone();
            children.push(
                tree_row_tinted(
                    format!("user-admin-{}", connection.id),
                    DATABASE_INDENT + depth * TREE_INDENT_STEP,
                    Icon::new(AssetIcon::UserGroup),
                    tr("用户与权限").to_string(),
                    colors,
                    child_tint,
                    None,
                    cx.listener(move |this, _, window, cx| {
                        this.open_user_admin_tab(&conn_id, window, cx);
                    }),
                )
                .into_any_element(),
            );
            child_entries.push(TreeEntry::UserAdmin(connection.id.clone()));
        }

        if searching && !conn_match && children.is_empty() {
            return;
        }
        let conn_row = self.connection_row(connection, depth, cx);
        let row_el = if searching {
            conn_row.into_any_element()
        } else {
            let drag_payload = DragConnection {
                id: connection.id.clone(),
                label: connection.name.clone(),
            };
            let hover_target_id = connection.id.clone();
            let drop_target_id = connection.id.clone();
            let drop_tint = crate::theme::tree_selection();
            let accent_border = colors.primary;
            let drag_wrapper = div()
                .id(SharedString::from(format!("drag-conn-{}", connection.id)))
                .w_full()
                .on_drag(drag_payload, |drag, _, _, cx| {
                    cx.new(|_| SidebarDragPreview {
                        label: drag.label.clone(),
                        is_folder: false,
                    })
                })
                .drag_over::<DragConnection>(move |style, drag, _, _| {
                    if drag.id == hover_target_id {
                        style
                    } else {
                        style
                            .bg(drop_tint)
                            .border_t_2()
                            .border_color(accent_border)
                    }
                })
                .on_drop(cx.listener(move |this, drag: &DragConnection, _, cx| {
                    this.drop_connection_on_connection(&drag.id, &drop_target_id, cx);
                }));
            let drag_wrapper = match owner_folder {
                Some((owner_id, owner_idx)) => {
                    let hover_owner_id = owner_id.clone();
                    drag_wrapper
                        .drag_over::<DragFolder>(move |style, drag, _, _| {
                            if drag.id == hover_owner_id {
                                style
                            } else if drag.index < owner_idx {
                                style
                                    .bg(drop_tint)
                                    .border_b_2()
                                    .border_color(accent_border)
                            } else {
                                style
                                    .bg(drop_tint)
                                    .border_t_2()
                                    .border_color(accent_border)
                            }
                        })
                        .on_drop(cx.listener(move |this, drag: &DragFolder, _, cx| {
                            this.reorder_folder(&drag.id, &owner_id, cx);
                        }))
                }
                None => drag_wrapper
                    .drag_over::<DragFolder>(move |style, _, _, _| {
                        style
                            .bg(drop_tint)
                            .border_t_2()
                            .border_color(accent_border)
                    })
                    .on_drop(cx.listener(|this, drag: &DragFolder, _, cx| {
                        this.reorder_folder_to_end(&drag.id, cx);
                    })),
            };
            drag_wrapper.child(conn_row).into_any_element()
        };
        rows.push(row_el);
        entries.push(TreeEntry::Connection(connection.id.clone()));
        if self.open_connections.contains(&connection.id) || searching {
            rows.extend(children);
            entries.extend(child_entries);
        }
    }

    /// Sidebar tree, narrowed to rows matching the search field. While a query
    /// is active the matching branches are shown expanded and every other row
    /// is dropped, so the tree reads as a flat result list.
    pub(crate) fn tree(
        &self,
        cx: &mut Context<Self>,
    ) -> (Vec<gpui_kit::AnyElement>, Vec<TreeEntry>) {
        let filter = self.filter.trim().to_lowercase();
        let searching = !filter.is_empty();
        let mut rows = Vec::new();
        let mut entries = Vec::new();

        if searching {
            for connection in &self.connections {
                self.append_connection_rows(
                    connection,
                    0.0,
                    None,
                    true,
                    &filter,
                    &mut rows,
                    &mut entries,
                    cx,
                );
            }
            return (rows, entries);
        }

        let mut placed = HashSet::new();
        // A folder is a row of its own now: it can be collapsed, and its
        // connections are one tree step in. Even a collapsed folder still
        // claims its connections so they do not fall through to the ungrouped
        // list at the bottom.
        for (folder_index, folder) in self.folders.iter().enumerate() {
            let open = self.open_folders.contains(&folder.id);
            rows.push(self.folder_drag_row(folder, folder_index, cx));
            entries.push(TreeEntry::Folder(folder.id.clone()));
            for connection_id in &folder.connections {
                if !placed.insert(connection_id.clone()) {
                    continue;
                }
                if open {
                    if let Some(connection) = self
                        .connections
                        .iter()
                        .find(|connection| &connection.id == connection_id)
                    {
                        self.append_connection_rows(
                            connection,
                            1.0,
                            Some((folder.id.clone(), folder_index)),
                            false,
                            &filter,
                            &mut rows,
                            &mut entries,
                            cx,
                        );
                    }
                }
            }
        }
        for connection in crate::connections::ordered_ungrouped_connections(
            &self.connections,
            &placed,
            &self.connection_order,
        ) {
            self.append_connection_rows(
                connection,
                0.0,
                None,
                false,
                &filter,
                &mut rows,
                &mut entries,
                cx,
            );
        }
        (rows, entries)
    }

    /// Index of the row at the top of the tree viewport, with the scroll
    /// offset clamped to its valid range. `ScrollHandle::top_item` follows the
    /// elastic overscroll past the end, which used to make the sticky row jump
    /// to the last group while the list itself had nowhere left to go.
    fn tree_top_index(&self, count: usize) -> usize {
        if count == 0 {
            return 0;
        }
        let handle = &self.tree_scroll;
        let max = f32::from(handle.max_offset().y).max(0.);
        let scrolled = (-f32::from(handle.offset().y)).clamp(0., max);
        let top = f32::from(handle.bounds().top()) + scrolled;
        for index in 0..count {
            let Some(bounds) = handle.bounds_for_item(index) else {
                continue;
            };
            if top < f32::from(bounds.bottom()) {
                return index;
            }
        }
        self.tree_scroll.top_item().min(count - 1)
    }

    /// Rows pinned above the scrolling tree: the open connection, plus its
    /// database when the visible list is inside that database.
    pub(crate) fn sticky_rows(
        &self,
        entries: &[TreeEntry],
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        if !self.filter.trim().is_empty() || self.tree_scroll.max_offset().y <= px(0.) {
            return Vec::new();
        }
        // Nothing is scrolled past the first row: keep the list unadorned.
        let top_index = self.tree_top_index(entries.len());
        if top_index == 0 {
            return Vec::new();
        }
        if let Some(TreeEntry::Folder(folder_id)) = entries.get(top_index) {
            let Some((folder_index, folder)) = self
                .folders
                .iter()
                .enumerate()
                .find(|(_, folder)| &folder.id == folder_id)
            else {
                return Vec::new();
            };
            return vec![self.folder_drag_row(folder, folder_index, cx)];
        }
        let (connection_id, database) = match entries.get(top_index) {
            Some(TreeEntry::Connection(connection_id)) => (connection_id, None),
            Some(TreeEntry::Database(connection_id, database)) => (connection_id, Some(database)),
            Some(TreeEntry::Table(connection_id, database)) => (connection_id, Some(database)),
            Some(TreeEntry::UserAdmin(connection_id)) => (connection_id, None),
            Some(TreeEntry::Folder(_)) => return Vec::new(),
            None => return Vec::new(),
        };
        let Some(connection) = self
            .connections
            .iter()
            .find(|connection| &connection.id == connection_id)
        else {
            return Vec::new();
        };
        // Keep the pinned connection at the same indent it has in the tree:
        // one step in when it belongs to a group.
        let depth = if self
            .folders
            .iter()
            .any(|folder| folder.connections.contains(connection_id))
        {
            1.0
        } else {
            0.0
        };
        let child_tint = connection_child_tint(connection);
        let mut rows = vec![self
            .connection_row(connection, depth, cx)
            .into_any_element()];
        if let Some(database) = database {
            rows.push(
                self.database_row(connection_id, database, depth, child_tint, cx)
                    .into_any_element(),
            );
        }
        rows
    }

    pub(crate) fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let menu_app = cx.entity().downgrade();
        v_flex()
            .w_full()
            .h_full()
            .bg(colors.sidebar)
            .child(self.connections_header(cx))
            .child({
                let (mut tree_rows, tree_entries) = self.tree(cx);
                // Leave one row of breathing room under the last item. Without
                // it the final row can stop half-clipped at the viewport edge
                // when the scroll metrics settle a frame before the new rows.
                let ungrouped_drop_accent = colors.primary;
                tree_rows.push(
                    div()
                        .id("sidebar-ungrouped-drop-zone")
                        .h(px(96.))
                        .w_full()
                        .flex_none()
                        .drag_over::<DragConnection>(move |style, _, _, _| {
                            style
                                .bg(crate::theme::tree_selection())
                                .border_t_2()
                                .border_color(ungrouped_drop_accent)
                        })
                        .drag_over::<DragFolder>(move |style, _, _, _| {
                            style
                                .bg(crate::theme::tree_selection())
                                .border_t_2()
                                .border_color(ungrouped_drop_accent)
                        })
                        .on_drop(cx.listener(|this, drag: &DragConnection, _, cx| {
                            this.drop_connection_to_root(&drag.id, cx);
                        }))
                        .on_drop(cx.listener(|this, drag: &DragFolder, _, cx| {
                            this.reorder_folder_to_end(&drag.id, cx);
                        }))
                        .into_any_element(),
                );
                if self.tree_row_count.get() != tree_rows.len() {
                    self.tree_row_count.set(tree_rows.len());
                    // Scroll metrics come from the previous frame's prepaint;
                    // render once more after the new rows settle so the sticky
                    // and bottom fade appear with the expand/collapse.
                    cx.spawn(async move |weak, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(16))
                            .await;
                        let _ = weak.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
                let sticky = self.sticky_rows(&tree_entries, cx);
                div()
                    .relative()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    // The pinned rows float over the list instead of reserving a
                    // band above it. Reserving one made every row below jump by
                    // 32px the moment the first sticky row appeared (a one-pixel
                    // scroll was enough), which read as the tree moving under
                    // the pointer. The band carries the frost so the rows
                    // behind it do not show through.
                    .child(
                        v_flex()
                            .id("sidebar-tree")
                            .w_full()
                            .h_full()
                            .overflow_y_scroll()
                            // A tree never scrolls sideways. Without this a
                            // stray horizontal trackpad delta could slide the
                            // whole list right under the pointer, header
                            // staying put, which reads as rows changing place.
                            .overflow_x_hidden()
                            // No gutter either: a scrollbar appearing after
                            // the first scroll must not narrow the viewport,
                            // because the fixed-width rows would then appear
                            // to move sideways.
                            .scrollbar_width(px(0.))
                            .track_scroll(&self.tree_scroll)
                            .on_scroll(cx.listener(|this, _, _, cx| {
                                let offset = this.tree_scroll.offset();
                                if offset.x != px(0.) {
                                    this.tree_scroll
                                        .set_offset(gpui_kit::point(px(0.), offset.y));
                                }
                                cx.notify();
                            }))
                            .context_menu(move |menu, window, cx| {
                                sidebar_context_menu(menu, window, cx, menu_app.clone())
                            })
                            // The rows must stay direct children of the scroll
                            // surface: the sticky computation looks up their
                            // bounds by index, and an extra wrapper makes every
                            // index resolve to the whole list (so nothing is
                            // ever reported as scrolled past).
                            .children(tree_rows),
                    )
                    .when(!sticky.is_empty(), |this| {
                        this.child(
                            v_flex()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .child(
                                    v_flex()
                                        // The band is an overlay now, so it
                                        // needs a fill: frost is the sidebar
                                        // tone at mask strength.
                                        .w_full()
                                        .bg(crate::theme::frost())
                                        .border_b_1()
                                        .border_color(colors.border.opacity(0.4))
                                        .children(sticky),
                                )
                                .child(div().h(px(6.)).w_full().bg(gpui_kit::linear_gradient(
                                    180.,
                                    gpui_kit::linear_color_stop(
                                        gpui_kit::hsla(0., 0., 0., 0.06),
                                        0.,
                                    ),
                                    gpui_kit::linear_color_stop(gpui_kit::hsla(0., 0., 0., 0.), 1.),
                                ))),
                        )
                    })
                // The bottom fade is gone: on a glass theme the wash it
                // paints is a tint of its own over the frost, so it reads as
                // a floating strip at the foot of the tree rather than as
                // the list ending.
            })
    }
}


/// Right-click menu for the empty part of the sidebar tree. Row menus are
/// attached to the rows themselves and take precedence; this one only runs
/// when the pointer is over the list's background.
fn sidebar_context_menu(
    menu: PopupMenu,
    _window: &mut Window,
    cx: &mut Context<PopupMenu>,
    app: gpui_kit::WeakEntity<Omdb>,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx).max_w(px(240.));

    let weak = app.clone();
    menu = menu.item(PopupMenuItem::new(tr("新建连接")).on_click(
        move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| this.open_connection_dialog(window, cx));
        },
    ));
    let weak = app.clone();
    menu = menu.item(PopupMenuItem::new(tr("关闭所有连接")).on_click(
        move |_, _, cx| {
            let _ = weak.update(cx, |this, cx| this.close_all_connections(cx));
        },
    ));
    let weak = app.clone();
    menu = menu.item(PopupMenuItem::new(tr("管理连接…")).on_click(
        move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| this.open_connection_manager(window, cx));
        },
    ));
    menu = menu.separator();
    let weak = app.clone();
    menu = menu.item(PopupMenuItem::new(tr("新建组")).on_click(
        move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| this.open_new_folder_prompt(window, cx));
        },
    ));
    menu = menu.separator();
    menu.item(
        PopupMenuItem::new(tr("刷新")).action(Box::new(RefreshConnections)),
    )
}

struct SidebarDragPreview {
    label: String,
    is_folder: bool,
}

impl Render for SidebarDragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        h_flex()
            .px_2p5()
            .py_1()
            .gap_1p5()
            .items_center()
            .rounded(px(4.))
            .border_1()
            .border_color(colors.primary)
            .bg(colors.sidebar)
            .text_sm()
            .text_color(colors.foreground)
            .shadow_md()
            .child(
                Icon::new(if self.is_folder {
                    AssetIcon::Folder
                } else {
                    AssetIcon::Database
                })
                .with_size(px(14.))
                .text_color(colors.primary),
            )
            .child(self.label.clone())
    }
}
