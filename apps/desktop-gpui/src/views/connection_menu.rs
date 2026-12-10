use crate::*;

#[derive(Clone)]
pub(crate) struct ConnectionMenuState {
    pub connection: Connection,
    pub folders: Vec<SidebarFolder>,
    pub stars: Vec<String>,
    pub profiles: Vec<ConnectionProfile>,
    pub active_profile: Option<String>,
    pub show_empty_databases: bool,
}

const MENU_COLORS: [(&str, &str); 7] = [
    ("红", "#E5534B"),
    ("橙", "#E08C3C"),
    ("黄", "#D9B23C"),
    ("绿", "#4F9D69"),
    ("蓝", "#3F7FD0"),
    ("紫", "#8A6BD1"),
    ("灰", "#8A8A84"),
];

fn custom_swatch() -> impl IntoElement {
    // One dot like the fixed colours above it. The six stripes it replaced
    // could not be clipped to a circle — this GPUI's overflow clip is a
    // rectangle — so the "any colour" meaning is carried by a two-tone
    // gradient in the same circular swatch instead. `rounded_full` is the
    // only radius that is a circle at any size: the theme's `radius_full`
    // follows the control radius here (2.5px), which only rounds the corners.
    div()
        .w(gpui_kit::rems(0.75))
        .h(gpui_kit::rems(0.75))
        .rounded_full()
        .bg(gpui_kit::linear_gradient(
            45.,
            gpui_kit::linear_color_stop(gpui_kit::rgb(0xE5534B), 0.),
            gpui_kit::linear_color_stop(gpui_kit::rgb(0x8A6BD1), 1.),
        ))
}

fn color_swatch(value: &str) -> gpui_kit::AnyElement {
    let color = connection_color_value(value).unwrap_or_else(|| gpui_kit::rgb(0x8A8A84).into());
    div()
        .w(gpui_kit::rems(0.75))
        .h(gpui_kit::rems(0.75))
        // A colour dot, not a chip: `rounded_full` makes a true circle, while
        // the theme's `radius_full` is the 2.5px control radius.
        .rounded_full()
        .bg(color)
        .into_any_element()
}

pub(crate) fn connection_context_menu(
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
    app: gpui_kit::WeakEntity<Omdb>,
    state: ConnectionMenuState,
) -> PopupMenu {
    let connection_id = state.connection.id.clone();
    let starred = state.stars.iter().any(|id| id == &connection_id);
    let color = state.connection.color().map(str::to_string);
    let mut menu = app_menu(menu, cx).max_w(px(320.));

    let is_redis = state.connection.db_type.eq_ignore_ascii_case("redis");
    let weak = app.clone();
    let id = connection_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("打开连接")).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| this.open_connection(&id, window, cx));
    }));
    if is_redis {
        let weak = app.clone();
        let id = connection_id.clone();
        menu = menu.item(PopupMenuItem::new(tr("打开键浏览器")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_redis_tab(&id, 0, false, window, cx)
            });
        }));
        let weak = app.clone();
        let id = connection_id.clone();
        menu = menu.item(PopupMenuItem::new(tr("命令控制台")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_redis_tab(&id, 0, true, window, cx)
            });
        }));
    }
    menu = menu.separator();

    let profile_app = app.clone();
    let profile_connection = connection_id.clone();
    let profiles = state.profiles.clone();
    let active_profile = state.active_profile.clone();
    menu = menu.submenu(
        tr("切换连接配置文件"),
        window,
        cx,
        move |menu, _, cx| {
            let mut menu = app_menu(menu, cx);
            if profiles.is_empty() {
                menu = menu.item(PopupMenuItem::new(tr("暂无已保存的配置文件")).disabled(true));
            }
            for profile in &profiles {
                let weak = profile_app.clone();
                let connection_id = profile_connection.clone();
                let profile_id = profile.id.clone();
                let selected = active_profile.as_deref() == Some(profile.id.as_str());
                menu = menu.item(
                    PopupMenuItem::new(profile.name.clone())
                        .checked(selected)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.switch_connection_profile(&connection_id, &profile_id, cx)
                            });
                        }),
                );
            }
            menu = menu.separator();
            let weak = profile_app.clone();
            let connection_id = profile_connection.clone();
            menu = menu.item(PopupMenuItem::new(tr("保存当前配置为文件…")).on_click(
                move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.open_new_profile_prompt(&connection_id, window, cx)
                    });
                },
            ));
            if let Some(active) = active_profile.clone() {
                let weak = profile_app.clone();
                let connection_id = profile_connection.clone();
                menu = menu.item(PopupMenuItem::new(tr("删除当前配置文件")).on_click(
                    move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if this.active_profiles.get(&connection_id) == Some(&active) {
                                this.delete_active_profile(&connection_id, cx);
                            }
                        });
                    },
                ));
            }
            menu
        },
    );

    let weak = app.clone();
    let id = connection_id.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("编辑连接…")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.open_edit_connection_dialog(&id, window, cx)
            });
        }),
    );
    let weak = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("新建连接")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| this.open_connection_dialog(window, cx));
        }),
    );
    let weak = app.clone();
    let id = connection_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("删除连接")).on_click(move |_, window, cx| {
        let _ = weak.update(cx, |this, cx| this.confirm_delete_connection(&id, window, cx));
    }));
    let weak = app.clone();
    let id = connection_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("复制连接…")).on_click(move |_, _, cx| {
        let _ = weak.update(cx, |this, cx| this.duplicate_connection(&id, cx));
    }));
    menu = menu.separator();

    let weak = app.clone();
    let id = connection_id.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("新建查询"))
            .action(Box::new(NewQuery))
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.open_query_for_connection(&id, window, cx)
                });
            }),
    );
    let weak = app.clone();
    let id = connection_id.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("命令列界面")).on_click(move |_, window, cx| {
            let _ = weak.update(cx, |this, cx| this.open_command_line(&id, window, cx));
        }),
    );
    menu = menu
        .item(PopupMenuItem::new(tr("命令监控")).disabled(true))
        .item(PopupMenuItem::new(tr("运行命令文件…")).disabled(true))
        .separator();

    let weak = app.clone();
    menu = menu.item(
        PopupMenuItem::new(tr("显示空数据库"))
            .checked(state.show_empty_databases)
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    let show = !this.show_empty_databases;
                    this.toggle_show_empty_databases(show, cx);
                });
            }),
    );
    let weak = app.clone();
    let id = connection_id.clone();
    menu = menu.item(
        PopupMenuItem::new(if starred {
            tr("取消星标")
        } else {
            tr("添加星标")
        })
        .on_click(move |_, _, cx| {
            let _ = weak.update(cx, |this, cx| this.toggle_star(&id, cx));
        }),
    );

    let color_app = app.clone();
    let color_connection = connection_id.clone();
    let selected_color = color.clone();
    menu = menu.submenu(tr("颜色"), window, cx, move |menu, _, cx| {
        let mut menu = app_menu(menu, cx);
        for (label, value) in MENU_COLORS {
            let weak = color_app.clone();
            let connection_id = color_connection.clone();
            let selected = selected_color.as_deref() == Some(value);
            menu = menu.item(
                PopupMenuItem::element(move |_, _| {
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(color_swatch(value))
                        .child(tr(label))
                })
                .checked(selected)
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.set_connection_color(&connection_id, Some(value), cx)
                    });
                }),
            );
        }
        let custom_selected = selected_color.as_deref().is_some_and(|value| {
            !MENU_COLORS.iter().any(|(_, fixed)| *fixed == value)
        });
        let custom_app = color_app.clone();
        let custom_connection = color_connection.clone();
        menu = menu.item(
            PopupMenuItem::element(move |_, _| {
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(custom_swatch())
                    .child(tr("自定义"))
            })
            .checked(custom_selected)
            .on_click(move |_, window, cx| {
                let _ = custom_app.update(cx, |this, cx| {
                    this.open_connection_color_dialog(&custom_connection, window, cx)
                });
            }),
        );
        menu = menu.separator();
        let weak = color_app.clone();
        let connection_id = color_connection.clone();
        menu = menu.item(
            PopupMenuItem::new(tr("清除颜色"))
                .checked(selected_color.is_none())
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.set_connection_color(&connection_id, None, cx)
                    });
                }),
        );
        menu
    });

    let group_app = app.clone();
    let group_connection = connection_id.clone();
    let folders = state.folders.clone();
    let current_folder = folders
        .iter()
        .find(|folder| folder.connections.contains(&connection_id))
        .map(|folder| folder.id.clone());
    menu = menu.submenu(tr("管理组"), window, cx, move |menu, _, cx| {
        let mut menu = app_menu(menu, cx);
        let weak = group_app.clone();
        menu = menu.item(
            PopupMenuItem::new(tr("新建组…")).on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| this.open_new_folder_prompt(window, cx));
            }),
        );
        if !folders.is_empty() {
            menu = menu.separator();
            for folder in &folders {
                let weak = group_app.clone();
                let connection_id = group_connection.clone();
                let folder_id = folder.id.clone();
                let selected = current_folder.as_deref() == Some(folder.id.as_str());
                menu = menu.item(
                    PopupMenuItem::new(trf("移入「{}」", &[("", folder.name.to_string())]))
                        .checked(selected)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.move_connection_to_folder(&connection_id, Some(&folder_id), cx)
                            });
                        }),
                );
            }
        }
        if let Some(folder_id) = current_folder.clone() {
            menu = menu.separator();
            let weak = group_app.clone();
            let connection_id = group_connection.clone();
            menu = menu.item(PopupMenuItem::new(tr("移出分组")).on_click(move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.move_connection_to_folder(&connection_id, None, cx)
                });
            }));
            let weak = group_app.clone();
            let id = folder_id.clone();
            menu = menu.item(
                PopupMenuItem::new(tr("重命名组…")).on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.open_rename_folder_prompt(&id, window, cx)
                    });
                }),
            );
            let weak = group_app.clone();
            let id = folder_id;
            menu = menu.item(PopupMenuItem::new(tr("删除组…")).on_click(move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| this.confirm_delete_folder(&id, window, cx));
            }));
        }
        menu
    });

    menu = menu.separator();
    let weak = app.clone();
    let id = connection_id.clone();
    menu = menu.item(PopupMenuItem::new(tr("共享…")).on_click(move |_, _, cx| {
        let _ = weak.update(cx, |this, cx| this.share_connection(&id, cx));
    }));
    let weak = app;
    let id = connection_id;
    menu.item(
        PopupMenuItem::new(tr("刷新"))
            .action(Box::new(RefreshConnections))
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| this.refresh_connection(&id, cx));
            }),
    )
}
