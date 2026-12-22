//! Context menus for sidebar nodes: a database and a connection group.

use crate::*;

pub(crate) fn folder_context_menu(
    menu: PopupMenu,
    cx: &mut Context<PopupMenu>,
    app: gpui_kit::WeakEntity<Omdb>,
    folder_id: String,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx);

    let weak = app.clone();
    let folder = folder_id.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("新建连接")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_connection_dialog_in_folder(&folder, window, cx)
            });
        }),
    );
    menu = menu.separator();

    let weak = app.clone();
    menu = menu.item(PopupMenuItem::new(tr("新建组")).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| this.open_new_folder_prompt(window, cx));
    }));
    let weak = app.clone();
    let folder = folder_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("删除组")).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| this.confirm_delete_folder(&folder, window, cx));
    }));
    let weak = app.clone();
    let folder = folder_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("重命名")).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| {
            this.open_rename_folder_prompt(&folder, window, cx)
        });
    }));
    menu = menu.separator();

    let weak = app.clone();
    menu.item(
        PopupMenuItem::new(tr("刷新"))
            .action(Box::new(RefreshConnections))
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| this.reload(cx));
            }),
    )
}

pub(crate) fn database_context_menu(
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
    app: gpui_kit::WeakEntity<Omdb>,
    connection_id: String,
    database: String,
    read_only: bool,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx);

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(PopupMenuItem::new(tr("关闭数据库")).on_click(move |_, _, cx| {
        let _ = weak.update(cx, |this, cx| this.close_database(&conn, &db, cx));
    }));
    menu = menu.separator();

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("编辑数据库…"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| this.edit_database(&conn, &db, window, cx));
            }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("新建数据库…"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| this.prompt_new_database(&conn, window, cx));
            }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("删除数据库"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| this.confirm_delete_database(&conn, &db, window, cx));
            }),
    );
    menu = menu.separator();

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("新建表"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.open_new_table_tab(&conn, &db, window, cx)
                });
            }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("新建查询"))
            .action(Box::new(NewQuery))
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.open_query_for_database(&conn, &db, tr("查询"), "", window, cx)
                });
            }),
    );
    menu = menu.separator();

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("命令列界面")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_command_line_for_database(&conn, &db, window, cx)
            });
        }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("运行 SQL 文件…")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.run_sql_file_dialog(&conn, &db, window, cx)
            });
        }),
    );

    let dump_app = app.clone();
    let dump_conn = connection_id.clone();
    let dump_db = database.clone();
    menu = menu.submenu(tr("转储 SQL 文件"), window, cx, move |menu, _, cx| {
        let mut menu = app_menu(menu, cx);
        let weak = dump_app.clone();
        let conn = dump_conn.clone();
        let db = dump_db.clone();
        menu = menu.item(PopupMenuItem::new(tr("仅结构")).on_click(move |_, _, cx| {
            let _ = weak.update(cx, |this, cx| this.dump_database(&conn, &db, false, cx));
        }));
        let weak = dump_app.clone();
        let conn = dump_conn.clone();
        let db = dump_db.clone();
        menu.item(PopupMenuItem::new(tr("结构与数据")).on_click(move |_, _, cx| {
            let _ = weak.update(cx, |this, cx| this.dump_database(&conn, &db, true, cx));
        }))
    });

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("关系图 (ER)")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_er_diagram_tab(&conn, &db, None, window, cx)
            });
        }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("数据字典…")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_data_dictionary(&conn, &db, window, cx)
            });
        }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("逆向数据库到模型…")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_er_diagram_tab(&conn, &db, None, window, cx)
            });
        }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("在数据库中查找…")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.prompt_find_in_database(&conn, &db, window, cx)
            });
        }),
    );
    menu = menu.separator();

    let weak = app.clone();
    let conn = connection_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("共享…")).on_click(move |_, _, cx| {
        let _ = weak.update(cx, |this, cx| this.share_connection(&conn, cx));
    }));
    menu = menu.separator();

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu.item(
        PopupMenuItem::new(tr("刷新"))
            .action(Box::new(RefreshConnections))
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| this.refresh_database(&conn, &db, cx));
            }),
    )
}

pub(crate) fn redis_database_context_menu(
    menu: PopupMenu,
    cx: &mut Context<PopupMenu>,
    app: gpui_kit::WeakEntity<Omdb>,
    connection_id: String,
    database: String,
    read_only: bool,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx);
    let db_idx = crate::redis_backend::parse_redis_db_index(&database);

    let weak = app.clone();
    let conn = connection_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("打开键浏览器")).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| {
            this.open_redis_tab(&conn, db_idx, false, window, cx)
        });
    }));

    let weak = app.clone();
    let conn = connection_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("命令控制台")).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| {
            this.open_redis_tab(&conn, db_idx, true, window, cx)
        });
    }));
    menu = menu.separator();

    let weak = app.clone();
    let conn = connection_id.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("刷新"))
            .action(Box::new(RefreshConnections))
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| this.refresh_redis_connection(&conn, cx));
            }),
    );
    menu = menu.separator();

    let weak = app.clone();
    let conn = connection_id.clone();
    menu.item(
        PopupMenuItem::new(tr("清空当前库…"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.confirm_flush_redis_db(&conn, db_idx, window, cx)
                });
            }),
    )
}
pub(crate) fn table_context_menu(
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
    app: gpui_kit::WeakEntity<Omdb>,
    connection_id: String,
    database: String,
    table: String,
    profiles: Vec<ConnectionProfile>,
    active_profile: Option<String>,
    read_only: bool,
    db_type: String,
) -> PopupMenu {
    let mut menu = app_menu(menu, cx);

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(PopupMenuItem::new(tr("打开表")).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| {
            this.open_table(&conn, &db, &name, window, cx)
        });
    }));

    let profile_app = app.clone();
    let profile_conn = connection_id.clone();
    let profile_db = database.clone();
    let profile_table = table.clone();
    menu = menu.submenu(
        tr("通过配置文件打开表"),
        window,
        cx,
        move |menu, _, cx| {
            let mut menu = app_menu(menu, cx);
            if profiles.is_empty() {
                return menu.item(PopupMenuItem::new(tr("暂无配置文件")).disabled(true));
            }
            for profile in &profiles {
                let weak = profile_app.clone();
                let conn = profile_conn.clone();
                let db = profile_db.clone();
                let table = profile_table.clone();
                let profile_id = profile.id.clone();
                let selected = active_profile.as_deref() == Some(profile.id.as_str());
                menu = menu.item(
                    PopupMenuItem::new(profile.name.clone())
                        .checked(selected)
                        .on_click(move |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.open_table_with_profile(
                                    &conn,
                                    &profile_id,
                                    &db,
                                    &table,
                                    window,
                                    cx,
                                )
                            });
                        }),
                );
            }
            menu
        },
    );

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(PopupMenuItem::new(tr("设计表")).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| {
            this.design_table(&conn, &db, &name, window, cx)
        });
    }));
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("删除表"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.confirm_delete_table(&conn, &db, &name, window, cx)
                });
            }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("清空表"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.confirm_clear_table(&conn, &db, &name, window, cx)
                });
            }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("截断表"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.confirm_truncate_table(&conn, &db, &name, window, cx)
                });
            }),
    );

    let copy_app = app.clone();
    let copy_conn = connection_id.clone();
    let copy_db = database.clone();
    let copy_table = table.clone();
    menu = menu.submenu(tr("复制表"), window, cx, move |menu, _, cx| {
        let mut menu = app_menu(menu, cx);
        let weak = copy_app.clone();
        let conn = copy_conn.clone();
        let db = copy_db.clone();
        let table = copy_table.clone();
        menu = menu.item(
            PopupMenuItem::new(tr("仅结构"))
                .disabled(read_only)
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.copy_table(&conn, &db, &table, false, cx)
                    });
                }),
        );
        let weak = copy_app.clone();
        let conn = copy_conn.clone();
        let db = copy_db.clone();
        let table = copy_table.clone();
        menu.item(
            PopupMenuItem::new(tr("结构与数据"))
                .disabled(read_only)
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.copy_table(&conn, &db, &table, true, cx));
                }),
        )
    });

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("设置权限")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_table_privileges(&conn, &db, &name, window, cx)
            });
        }),
    );
    menu = menu.separator();

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("导入向导…"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.open_import_wizard_for_table(&conn, &db, &name, window, cx)
                });
            }),
    );

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("导出向导…")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.export_table_quick(&conn, &db, &name, window, cx)
            });
        }),
    );
    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("数据字典…")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_table_dictionary(&conn, &db, &name, window, cx)
            });
        }),
    );
    menu = menu.separator();

    let dump_app = app.clone();
    let dump_conn = connection_id.clone();
    let dump_db = database.clone();
    let dump_table = table.clone();
    menu = menu.submenu(tr("转储 SQL 文件"), window, cx, move |menu, _, cx| {
        let mut menu = app_menu(menu, cx);
        let weak = dump_app.clone();
        let conn = dump_conn.clone();
        let db = dump_db.clone();
        let table = dump_table.clone();
        menu = menu.item(PopupMenuItem::new(tr("仅结构")).on_click(move |_, _, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.dump_table(&conn, &db, &table, false, cx)
            });
        }));
        let weak = dump_app.clone();
        let conn = dump_conn.clone();
        let db = dump_db.clone();
        let table = dump_table.clone();
        menu.item(PopupMenuItem::new(tr("结构与数据")).on_click(move |_, _, cx| {
            let _ = weak.update(cx, |this, cx| this.dump_table(&conn, &db, &table, true, cx));
        }))
    });

    let maintain_app = app.clone();
    let maintain_conn = connection_id.clone();
    let maintain_db = database.clone();
    let maintain_table = table.clone();
    let maintain_db_type = db_type.clone();
    let has_maintain = ["OPTIMIZE", "ANALYZE", "CHECK"].iter().any(|command| {
        crate::dialect_ops::maintain_table_sql(&db_type, "", &table, command).is_some()
    });
    if has_maintain {
        menu = menu.submenu(tr("维护"), window, cx, move |menu, _, cx| {
            let mut menu = app_menu(menu, cx);
            for (label, command) in [
                (tr("优化表"), "OPTIMIZE"),
                (tr("分析表"), "ANALYZE"),
                (tr("检查表"), "CHECK"),
            ] {
                // Dialect mapping decides both availability and whether the
                // command is safe on a read-only connection (not a blanket
                // `command == "CHECK"` rule).
                let Some(spec) = crate::dialect_ops::maintain_table_sql(
                    &maintain_db_type,
                    "",
                    &maintain_table,
                    command,
                ) else {
                    continue;
                };
                let weak = maintain_app.clone();
                let conn = maintain_conn.clone();
                let db = maintain_db.clone();
                let table = maintain_table.clone();
                let disabled = read_only && !spec.is_read_only_safe;
                menu = menu.item(
                    PopupMenuItem::new(label)
                        .disabled(disabled)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.maintain_table(&conn, &db, &table, command, cx)
                            });
                        }),
                );
            }
            menu
        });
    }

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("逆向表到模型…")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_er_diagram_tab(&conn, &db, Some(&name), window, cx)
            });
        }),
    );
    menu = menu.separator();

    let weak = app.clone();
    let name = table.clone();
    menu = menu.item(PopupMenuItem::new(tr("复制")).on_click(move |_, _, cx| {
        let _ = weak.update(cx, |this, cx| this.copy_table_name(&name, cx));
    }));

    let weak = app.clone();
    let conn = connection_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("共享…")).on_click(move |_, _, cx| {
        let _ = weak.update(cx, |this, cx| this.share_connection(&conn, cx));
    }));

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    let name = table.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("重命名"))
            .disabled(read_only)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.prompt_rename_table(&conn, &db, &name, window, cx)
                });
            }),
    );
    menu = menu.separator();

    let weak = app.clone();
    let conn = connection_id.clone();
    let db = database.clone();
    menu.item(
        PopupMenuItem::new(tr("刷新"))
            .action(Box::new(RefreshConnections))
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| this.refresh_database(&conn, &db, cx));
            }),
    )
}
