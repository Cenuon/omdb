//! Shared UI building blocks for Schema Sync (`结构同步`) and Data Sync (`数据同步`).

use std::sync::Arc;

use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Disableable, ThemeColor};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::sync_backend::{self, SqlExecEvent, SyncConnectionItem, SyncEndpoint};
use crate::ui::controls::{compact_select, status_tag};
use crate::*;

#[derive(Clone, Default)]
pub(crate) struct SyncEndpointPickerState {
    pub connection_id: String,
    pub database: String,
    pub schema: String,
    pub databases: Vec<String>,
    pub schemas: Vec<String>,
    pub loading_databases: bool,
    pub loading_schemas: bool,
}

impl SyncEndpointPickerState {
    pub fn to_endpoint(&self) -> SyncEndpoint {
        SyncEndpoint {
            connection_id: self.connection_id.clone(),
            database: self.database.clone(),
            schema: self.schema.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SqlLogItem {
    pub index: usize,
    pub sql: String,
    pub ok: bool,
    pub error: Option<String>,
}

impl From<&SqlExecEvent> for SqlLogItem {
    fn from(ev: &SqlExecEvent) -> Self {
        Self {
            index: ev.index,
            sql: ev.sql.clone(),
            ok: ev.ok,
            error: ev.error.clone(),
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct SyncEndpointsState {
    pub connections: Vec<SyncConnectionItem>,
    pub source: SyncEndpointPickerState,
    pub target: SyncEndpointPickerState,
}

pub(crate) trait SyncHost: Sized + 'static {
    fn endpoints(&self) -> &SyncEndpointsState;
    fn endpoints_mut(&mut self) -> &mut SyncEndpointsState;
    fn on_endpoints_error(&mut self, err: String);
    fn on_connection_will_change(&mut self, _is_source: bool) {}
    fn on_database_or_schema_will_change(&mut self, _is_source: bool) {}
    fn on_endpoint_ready(&mut self, _is_source: bool, _cx: &mut Context<Self>) {}
}

pub(crate) fn reload_connections<V: SyncHost>(
    initial_source: Option<SyncEndpoint>,
    cx: &mut Context<V>,
) {
    let task = cx
        .background_executor()
        .spawn(async move { sync_backend::list_connections() });
    cx.spawn(async move |weak, cx| {
        let result = task.await;
        let _ = weak.update(cx, |this, cx| {
            match result {
                Ok(conns) => {
                    this.endpoints_mut().connections = conns;
                    let first = this.endpoints().connections.first().cloned();
                    let second = this.endpoints().connections.get(1).cloned();
                    if let Some(ep) = initial_source {
                        select_connection(
                            this,
                            true,
                            ep.connection_id,
                            Some(ep.database),
                            Some(ep.schema),
                            cx,
                        );
                    } else if this.endpoints().source.connection_id.is_empty() {
                        if let Some(first_conn) = first.clone() {
                            select_connection(
                                this,
                                true,
                                first_conn.id,
                                first_conn.default_database,
                                first_conn.default_schema,
                                cx,
                            );
                        }
                    }
                    if this.endpoints().target.connection_id.is_empty() {
                        if let Some(target_conn) = second.or(first) {
                            select_connection(
                                this,
                                false,
                                target_conn.id,
                                target_conn.default_database,
                                target_conn.default_schema,
                                cx,
                            );
                        }
                    }
                }
                Err(err) => this.on_endpoints_error(err),
            }
            cx.notify();
        });
    })
    .detach();
}

pub(crate) fn select_connection<V: SyncHost>(
    view: &mut V,
    is_source: bool,
    conn_id: String,
    preferred_db: Option<String>,
    preferred_schema: Option<String>,
    cx: &mut Context<V>,
) {
    let conn_defaults = find_connection(&view.endpoints().connections, &conn_id).cloned();
    let fallback_db = preferred_db
        .filter(|s| !s.is_empty())
        .or_else(|| conn_defaults.as_ref().and_then(|c| c.default_database.clone()));
    let fallback_schema = preferred_schema
        .filter(|s| !s.is_empty())
        .or_else(|| conn_defaults.as_ref().and_then(|c| c.default_schema.clone()));

    {
        let eps = view.endpoints_mut();
        let state = if is_source {
            &mut eps.source
        } else {
            &mut eps.target
        };
        state.connection_id = conn_id.clone();
        state.database = fallback_db.clone().unwrap_or_default();
        state.schema = fallback_schema.clone().unwrap_or_default();
        state.databases.clear();
        state.schemas.clear();
        state.loading_databases = true;
        state.loading_schemas = false;
    }
    view.on_connection_will_change(is_source);
    cx.notify();

    let task = cx
        .background_executor()
        .spawn(async move { sync_backend::list_databases(conn_id.clone()).map(|dbs| (conn_id, dbs)) });
    cx.spawn(async move |weak, cx| {
        let res = task.await;
        let _ = weak.update(cx, |this, cx| {
            let chosen = {
                let eps = this.endpoints_mut();
                let state = if is_source {
                    &mut eps.source
                } else {
                    &mut eps.target
                };
                state.loading_databases = false;
                match res {
                    Ok((cid, dbs)) if state.connection_id == cid => {
                        state.databases = dbs;
                        if !state.database.is_empty()
                            && state.databases.iter().any(|d| d == &state.database)
                        {
                            Some(Ok(state.database.clone()))
                        } else {
                            state.databases.first().cloned().map(Ok)
                        }
                    }
                    Ok(_) => None,
                    Err(err) => Some(Err(err)),
                }
            };
            match chosen {
                Some(Ok(db)) => select_database(this, is_source, db, fallback_schema, cx),
                Some(Err(err)) => this.on_endpoints_error(err),
                None => {}
            }
            cx.notify();
        });
    })
    .detach();
}

pub(crate) fn select_database<V: SyncHost>(
    view: &mut V,
    is_source: bool,
    database: String,
    preferred_schema: Option<String>,
    cx: &mut Context<V>,
) {
    let conn_id = {
        let eps = view.endpoints_mut();
        let state = if is_source {
            &mut eps.source
        } else {
            &mut eps.target
        };
        state.database = database.clone();
        state.schemas.clear();
        state.loading_schemas = true;
        state.connection_id.clone()
    };
    view.on_database_or_schema_will_change(is_source);
    cx.notify();

    let db_for_task = database;
    let conn_for_task = conn_id;
    let task = cx.background_executor().spawn(async move {
        let schemas = sync_backend::list_schemas(conn_for_task.clone(), db_for_task.clone())
            .unwrap_or_default();
        (conn_for_task, db_for_task, schemas)
    });
    cx.spawn(async move |weak, cx| {
        let (cid, db, schemas) = task.await;
        let _ = weak.update(cx, |this, cx| {
            let matched = {
                let eps = this.endpoints_mut();
                let state = if is_source {
                    &mut eps.source
                } else {
                    &mut eps.target
                };
                if state.connection_id == cid && state.database == db {
                    state.loading_schemas = false;
                    state.schemas = schemas;
                    if state.schemas.is_empty() {
                        state.schema.clear();
                    } else if let Some(pref) = preferred_schema
                        .filter(|s| !s.is_empty() && state.schemas.iter().any(|item| item == s))
                    {
                        state.schema = pref;
                    } else if state.schema.is_empty()
                        || !state.schemas.iter().any(|item| item == &state.schema)
                    {
                        state.schema = state
                            .schemas
                            .iter()
                            .find(|s| s.eq_ignore_ascii_case("public"))
                            .cloned()
                            .unwrap_or_else(|| state.schemas[0].clone());
                    }
                    true
                } else {
                    false
                }
            };
            if matched {
                this.on_endpoint_ready(is_source, cx);
            }
            cx.notify();
        });
    })
    .detach();
}

pub(crate) fn select_schema<V: SyncHost>(
    view: &mut V,
    is_source: bool,
    schema: String,
    cx: &mut Context<V>,
) {
    {
        let eps = view.endpoints_mut();
        let state = if is_source {
            &mut eps.source
        } else {
            &mut eps.target
        };
        state.schema = schema;
    }
    view.on_database_or_schema_will_change(is_source);
    view.on_endpoint_ready(is_source, cx);
    cx.notify();
}

pub(crate) fn swap_endpoints<V: SyncHost>(view: &mut V, cx: &mut Context<V>) {
    {
        let eps = view.endpoints_mut();
        std::mem::swap(&mut eps.source, &mut eps.target);
    }
    view.on_connection_will_change(true);
    view.on_connection_will_change(false);
    view.on_endpoint_ready(true, cx);
    view.on_endpoint_ready(false, cx);
    cx.notify();
}

pub(crate) fn spawn_channel_loop<V: 'static, T: Send + 'static>(
    cx: &mut Context<V>,
    mut rx: UnboundedReceiver<T>,
    is_terminal: impl Fn(&T) -> bool + 'static,
    on_item: impl Fn(&mut V, T, &mut Context<V>) + 'static,
    on_closed: impl Fn(&mut V, &mut Context<V>) + 'static,
) {
    cx.spawn(async move |weak, cx| {
        loop {
            let ev = cx
                .background_executor()
                .spawn(async move {
                    let item = rx.blocking_recv();
                    (rx, item)
                })
                .await;
            rx = ev.0;
            let Some(item) = ev.1 else {
                let _ = weak.update(cx, |this, cx| {
                    on_closed(this, cx);
                    cx.notify();
                });
                break;
            };
            let done = is_terminal(&item);
            let _ = weak.update(cx, |this, cx| {
                on_item(this, item, cx);
                cx.notify();
            });
            if done {
                break;
            }
        }
    })
    .detach();
}

pub(crate) fn find_connection<'a>(
    connections: &'a [SyncConnectionItem],
    id: &str,
) -> Option<&'a SyncConnectionItem> {
    connections.iter().find(|c| c.id == id)
}

pub(crate) fn endpoint_strip_for<V: SyncHost>(
    id_prefix: &'static str,
    view: &V,
    entity: Entity<V>,
    busy: bool,
    colors: ThemeColor,
    cx: &App,
) -> gpui_kit::Div {
    let eps = view.endpoints();
    let e_sc = entity.clone();
    let e_sd = entity.clone();
    let e_ss = entity.clone();
    let e_tc = entity.clone();
    let e_td = entity.clone();
    let e_ts = entity.clone();
    let e_sw = entity;
    endpoint_strip(
        id_prefix,
        &eps.connections,
        &eps.source,
        &eps.target,
        busy,
        move |id, _, cx| e_sc.update(cx, |v, cx| select_connection(v, true, id, None, None, cx)),
        move |db, _, cx| e_sd.update(cx, |v, cx| select_database(v, true, db, None, cx)),
        move |s, _, cx| e_ss.update(cx, |v, cx| select_schema(v, true, s, cx)),
        move |id, _, cx| e_tc.update(cx, |v, cx| select_connection(v, false, id, None, None, cx)),
        move |db, _, cx| e_td.update(cx, |v, cx| select_database(v, false, db, None, cx)),
        move |s, _, cx| e_ts.update(cx, |v, cx| select_schema(v, false, s, cx)),
        move |_, cx| {
            e_sw.update(cx, |v, cx| {
                swap_endpoints(v, cx);
            });
        },
        colors,
        cx,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn endpoint_strip(
    id_prefix: &'static str,
    connections: &[SyncConnectionItem],
    source: &SyncEndpointPickerState,
    target: &SyncEndpointPickerState,
    busy: bool,
    on_pick_source_conn: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
    on_pick_source_db: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
    on_pick_source_schema: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
    on_pick_target_conn: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
    on_pick_target_db: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
    on_pick_target_schema: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
    on_swap: impl Fn(&mut Window, &mut App) + 'static,
    colors: ThemeColor,
    cx: &App,
) -> gpui_kit::Div {
    let source_conn = find_connection(connections, &source.connection_id);
    let target_conn = find_connection(connections, &target.connection_id);

    let render_side = |side: &'static str,
                       label: &'static str,
                       state: &SyncEndpointPickerState,
                       conn_info: Option<&SyncConnectionItem>,
                       is_target: bool,
                       on_conn: Box<dyn Fn(String, &mut Window, &mut App) + 'static>,
                       on_db: Box<dyn Fn(String, &mut Window, &mut App) + 'static>,
                       on_schema: Box<dyn Fn(String, &mut Window, &mut App) + 'static>| {
        let conn_label = conn_info
            .map(|c| c.name.clone())
            .unwrap_or_else(|| tr("选择连接…").to_string());
        let db_label = if state.loading_databases {
            tr("加载中…").to_string()
        } else if state.database.is_empty() {
            tr("选择数据库…").to_string()
        } else {
            state.database.clone()
        };
        let schema_label = if state.loading_schemas {
            tr("加载中…").to_string()
        } else if state.schema.is_empty() {
            if state.schemas.is_empty() {
                tr("默认模式").to_string()
            } else {
                tr("选择模式…").to_string()
            }
        } else {
            state.schema.clone()
        };

        let conns_for_menu = connections.to_vec();
        let active_conn_id = state.connection_id.clone();
        let on_conn = Arc::new(on_conn);
        let conn_btn = compact_select(
            format!("{id_prefix}-{side}-conn"),
            conn_label,
            false,
            Some(gpui_kit::rems(8.5)),
            cx,
        )
        .disabled(busy || connections.is_empty())
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for conn in &conns_for_menu {
                let id = conn.id.clone();
                let name = conn.name.clone();
                let checked = active_conn_id == id;
                let cb = on_conn.clone();
                menu = menu.item(PopupMenuItem::new(name).checked(checked).on_click(
                    move |_, window, cx| {
                        cb(id.clone(), window, cx);
                    },
                ));
            }
            menu
        });

        let dbs_for_menu = state.databases.clone();
        let active_db = state.database.clone();
        let on_db = Arc::new(on_db);
        let db_btn = compact_select(
            format!("{id_prefix}-{side}-db"),
            db_label,
            false,
            Some(gpui_kit::rems(8.0)),
            cx,
        )
        .disabled(busy || state.connection_id.is_empty() || state.databases.is_empty())
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for db in &dbs_for_menu {
                let db_name = db.clone();
                let checked = active_db == db_name;
                let cb = on_db.clone();
                menu = menu.item(
                    PopupMenuItem::new(db_name.clone())
                        .checked(checked)
                        .on_click(move |_, window, cx| {
                            cb(db_name.clone(), window, cx);
                        }),
                );
            }
            menu
        });

        let schemas_for_menu = state.schemas.clone();
        let active_schema = state.schema.clone();
        let on_schema = Arc::new(on_schema);
        let schema_btn = compact_select(
            format!("{id_prefix}-{side}-schema"),
            schema_label,
            false,
            Some(gpui_kit::rems(6.5)),
            cx,
        )
        .disabled(busy || state.schemas.is_empty())
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopLeft, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for schema in &schemas_for_menu {
                let s = schema.clone();
                let checked = active_schema == s;
                let cb = on_schema.clone();
                menu = menu.item(PopupMenuItem::new(s.clone()).checked(checked).on_click(
                    move |_, window, cx| {
                        cb(s.clone(), window, cx);
                    },
                ));
            }
            menu
        });

        h_flex()
            .flex_1()
            .min_w_0()
            .gap_1p5()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted_foreground)
                    .child(label),
            )
            .child(conn_btn)
            .child(db_btn)
            .when(!state.schemas.is_empty() || state.loading_schemas, |this| {
                this.child(schema_btn)
            })
            .when(is_target && conn_info.is_some_and(|c| c.read_only), |this| {
                this.child(status_tag(tr("只读"), colors.danger, colors))
            })
            .when(
                is_target && conn_info.is_some_and(|c| !c.read_only && c.is_production),
                |this| this.child(status_tag(tr("生产"), colors.warning, colors)),
            )
    };

    h_flex()
        .w_full()
        .px_4()
        .py_2()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(colors.border)
        .bg(crate::theme::raised())
        .child(render_side(
            "src",
            tr("源端"),
            source,
            source_conn,
            false,
            Box::new(on_pick_source_conn),
            Box::new(on_pick_source_db),
            Box::new(on_pick_source_schema),
        ))
        .child(
            Button::new(format!("{id_prefix}-swap-endpoints"))
                .ghost()
                .xsmall()
                .disabled(busy)
                .icon(
                    crate::ui::icons::lucide(icondata_lu::LuArrowLeftRight, 14.)
                        .text_color(colors.muted_foreground),
                )
                .omdb_tooltip(tr("交换源端与目标端"))
                .on_click(move |_, window, cx| on_swap(window, cx)),
        )
        .child(render_side(
            "dst",
            tr("目标端"),
            target,
            target_conn,
            true,
            Box::new(on_pick_target_conn),
            Box::new(on_pick_target_db),
            Box::new(on_pick_target_schema),
        ))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sql_preview_panel(
    id_prefix: &'static str,
    sql: &str,
    statement_count: usize,
    copied: bool,
    empty_hint: &'static str,
    on_copy: impl Fn(String, &mut Window, &mut App) + 'static,
    mono: &str,
    colors: ThemeColor,
) -> gpui_kit::Div {
    let trimmed = sql.trim();
    let sql_for_copy = sql.to_string();
    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(
            h_flex()
                .h_9()
                .px_3()
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(colors.border)
                .child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(trf(
                            "共 {count} 条 SQL 语句",
                            &[("count", statement_count.to_string())],
                        )),
                )
                .child(div().flex_1())
                .child(
                    Button::new(format!("{id_prefix}-copy-sql"))
                        .outline()
                        .xsmall()
                        .disabled(trimmed.is_empty())
                        .icon(
                            Icon::new(if copied {
                                AssetIcon::Check
                            } else {
                                AssetIcon::Copy
                            })
                            .with_size(px(12.)),
                        )
                        .label(if copied {
                            tr("已复制")
                        } else {
                            tr("复制 SQL")
                        })
                        .on_click(move |_, window, cx| on_copy(sql_for_copy.clone(), window, cx)),
                ),
        )
        .child(if trimmed.is_empty() {
            v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .p_4()
                .child(
                    div()
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .child(empty_hint),
                )
                .into_any_element()
        } else {
            v_flex()
                .id(SharedString::from(format!("{id_prefix}-sql-scroll")))
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .p_3()
                .child(
                    div()
                        .w_full()
                        .p_3()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.border)
                        .bg(crate::theme::editor_plane())
                        .font_family(SharedString::from(mono.to_string()))
                        .text_xs()
                        .line_height(px(18.))
                        .text_color(colors.foreground)
                        .child(trimmed.to_string()),
                )
                .into_any_element()
        })
}

pub(crate) fn exec_log_panel(
    id_prefix: &'static str,
    logs: &[SqlLogItem],
    running: bool,
    total: usize,
    empty_hint: &'static str,
    mono: &str,
    colors: ThemeColor,
) -> gpui_kit::Div {
    let completed = logs.len();
    let ratio = if total == 0 {
        0.0
    } else {
        (completed as f32 / total as f32).clamp(0.0, 1.0)
    };
    let has_err = logs.iter().any(|item| !item.ok);

    v_flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .when(total > 0, |this| {
            this.child(
                v_flex()
                    .px_3()
                    .py_2()
                    .gap_1p5()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(if running {
                                tr("正在执行目标 SQL…")
                            } else if has_err {
                                tr("执行中止（存在错误）")
                            } else {
                                tr("执行完成")
                            })
                            .child(format!("{completed} / {total}")),
                    )
                    .child(
                        Progress::new(format!("{id_prefix}-progress"))
                            .value(ratio * 100.0)
                            .color(if has_err {
                                colors.danger
                            } else {
                                colors.success
                            }),
                    ),
            )
        })
        .child(if logs.is_empty() {
            v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .p_4()
                .child(
                    div()
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .child(empty_hint),
                )
                .into_any_element()
        } else {
            v_flex()
                .id(SharedString::from(format!("{id_prefix}-log-scroll")))
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .children(logs.iter().map(|item| {
                    let preview: String = item
                        .sql
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let clipped: String = if preview.chars().count() > 220 {
                        let mut s: String = preview.chars().take(220).collect();
                        s.push('…');
                        s
                    } else {
                        preview
                    };
                    v_flex()
                        .px_3()
                        .py_2()
                        .gap_1()
                        .border_b_1()
                        .border_color(colors.border.opacity(0.55))
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .w(px(7.))
                                        .h(px(7.))
                                        .rounded(px(99.))
                                        .flex_none()
                                        .bg(if item.ok {
                                            colors.success
                                        } else {
                                            colors.danger
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child(format!("#{}", item.index + 1)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .font_family(SharedString::from(mono.to_string()))
                                        .text_xs()
                                        .text_color(colors.foreground)
                                        .truncate()
                                        .child(clipped),
                                ),
                        )
                        .when_some(item.error.clone(), |this, err| {
                            this.child(
                                div()
                                    .pl_4()
                                    .text_xs()
                                    .text_color(colors.danger)
                                    .child(err),
                            )
                        })
                }))
                .into_any_element()
        })
}
