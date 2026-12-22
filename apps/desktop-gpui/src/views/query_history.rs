//! Desktop SQL query history, shown as a main-window tab.
//!
//! Records come from the desktop query runner (`source = "sql"`) so they are
//! isolated from MCP call history. Opening a row in a new query preloads its
//! SQL and target connection/database but never auto-executes it.

use gpui_kit::component::Disableable;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::Subscription;

use super::settings::compact_select;
use crate::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum QueryHistoryStatusFilter {
    All,
    Success,
    Failed,
}

impl QueryHistoryStatusFilter {
    const ALL: [Self; 3] = [Self::All, Self::Success, Self::Failed];

    fn label(self) -> &'static str {
        match self {
            Self::All => tr("全部状态"),
            Self::Success => tr("成功"),
            Self::Failed => tr("失败"),
        }
    }

    fn query_value(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Success => Some("success"),
            Self::Failed => Some("failed"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct QueryHistoryConnectionOption {
    pub(crate) connection_id: String,
    pub(crate) connection_name: String,
    pub(crate) databases: Vec<String>,
}

impl QueryHistoryConnectionOption {
    fn label(&self) -> String {
        if self.connection_name.trim().is_empty() {
            self.connection_id.clone()
        } else {
            self.connection_name.clone()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QueryHistoryEntry {
    pub(crate) id: String,
    pub(crate) connection_id: String,
    pub(crate) connection_name: String,
    pub(crate) database: String,
    pub(crate) sql: String,
    pub(crate) executed_at: String,
    pub(crate) execution_time_ms: u64,
    pub(crate) success: bool,
    pub(crate) error: Option<String>,
    pub(crate) affected_rows: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QueryHistoryCursor {
    pub(crate) executed_at: String,
    pub(crate) id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct QueryHistoryPayload {
    pub(crate) entries: Vec<QueryHistoryEntry>,
    pub(crate) next_cursor: Option<QueryHistoryCursor>,
    pub(crate) total: usize,
}

fn parse_query_history_payload(value: &serde_json::Value) -> QueryHistoryPayload {
    let entries = value
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    Some(QueryHistoryEntry {
                        id: entry
                            .get("id")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        connection_id: entry
                            .get("connectionId")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        connection_name: entry
                            .get("connectionName")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        database: entry
                            .get("database")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        sql: entry
                            .get("sql")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        // Keep the exact stored string; only the view
                        // abbreviates it for display.
                        executed_at: entry
                            .get("executedAt")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        execution_time_ms: entry
                            .get("executionTimeMs")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                        success: entry
                            .get("success")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                        error: entry
                            .get("error")
                            .and_then(serde_json::Value::as_str)
                            .map(ToOwned::to_owned),
                        affected_rows: entry
                            .get("affectedRows")
                            .and_then(serde_json::Value::as_i64),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let next_cursor = value.get("nextCursor").and_then(|cursor| {
        let executed_at = cursor.get("executedAt").and_then(serde_json::Value::as_str)?;
        let id = cursor.get("id").and_then(serde_json::Value::as_str)?;
        Some(QueryHistoryCursor {
            executed_at: executed_at.to_string(),
            id: id.to_string(),
        })
    });
    QueryHistoryPayload {
        entries,
        next_cursor,
        total: value
            .get("total")
            .and_then(serde_json::Value::as_u64)
            .and_then(|total| usize::try_from(total).ok())
            .unwrap_or_default(),
    }
}

fn parse_query_history_connections(
    value: &serde_json::Value,
) -> Vec<QueryHistoryConnectionOption> {
    value
        .as_array()
        .map(|options| {
            options
                .iter()
                .map(|option| QueryHistoryConnectionOption {
                    connection_id: option
                        .get("connectionId")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    connection_name: option
                        .get("connectionName")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    databases: option
                        .get("databases")
                        .and_then(serde_json::Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(serde_json::Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Failure modes when resolving a history row back to a live connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HistoryOpenError {
    MissingConnection,
    AmbiguousConnectionName,
}

/// Resolve where a history row should open. A recorded connection id must
/// still exist; we never silently retarget another connection. Legacy rows
/// without an id fall back to a unique exact name match only.
pub(crate) fn resolve_history_open_target(
    connections: &[Connection],
    entry_connection_id: &str,
    entry_connection_name: &str,
    database: &str,
) -> Result<(Connection, String, String), HistoryOpenError> {
    let connection = if !entry_connection_id.trim().is_empty() {
        connections
            .iter()
            .find(|connection| connection.id == entry_connection_id)
            .cloned()
            .ok_or(HistoryOpenError::MissingConnection)?
    } else if !entry_connection_name.trim().is_empty() {
        let matches: Vec<&Connection> = connections
            .iter()
            .filter(|connection| connection.name == entry_connection_name)
            .collect();
        match matches.as_slice() {
            [only] => (*only).clone(),
            [] => return Err(HistoryOpenError::MissingConnection),
            _ => return Err(HistoryOpenError::AmbiguousConnectionName),
        }
    } else {
        return Err(HistoryOpenError::MissingConnection);
    };
    let schema = connection
        .default_schema
        .clone()
        .unwrap_or_else(|| database.to_string());
    Ok((connection, database.to_string(), schema))
}

pub(crate) struct QueryHistoryView {
    main: gpui_kit::WeakEntity<Omdb>,
    search: Entity<InputState>,
    query: String,
    connection_filter: Option<QueryHistoryConnectionOption>,
    connection_options: Vec<QueryHistoryConnectionOption>,
    status_filter: QueryHistoryStatusFilter,
    entries: Vec<QueryHistoryEntry>,
    next_cursor: Option<QueryHistoryCursor>,
    total: usize,
    loading: bool,
    loading_more: bool,
    error: Option<String>,
    notice: Option<String>,
    request_epoch: u64,
    _search: Subscription,
}

impl QueryHistoryView {
    pub(crate) fn new(
        main: gpui_kit::WeakEntity<Omdb>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("搜索 SQL…")));
        let search_subscription = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = this.search.read(cx).value().to_string();
                this.load_history(false, cx);
            }
        });
        let mut view = Self {
            main,
            search,
            query: String::new(),
            connection_filter: None,
            connection_options: Vec::new(),
            status_filter: QueryHistoryStatusFilter::All,
            entries: Vec::new(),
            next_cursor: None,
            total: 0,
            loading: false,
            loading_more: false,
            error: None,
            notice: None,
            request_epoch: 0,
            _search: search_subscription,
        };
        view.reload(cx);
        view
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_connections(cx);
        self.load_history(false, cx);
    }

    fn load_connections(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            backend::get(&format!("{API}/api/query/history/connections"))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            if let Ok(value) = result {
                let options = parse_query_history_connections(&value);
                let _ = weak.update(cx, |this, cx| {
                    this.connection_options = options;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn history_path(&self, cursor: Option<&QueryHistoryCursor>) -> String {
        let mut params: Vec<(&str, String)> = vec![("limit", "50".to_string())];
        let search = self.query.trim();
        if !search.is_empty() {
            params.push(("search", search.to_string()));
        }
        if let Some(connection) = &self.connection_filter {
            if !connection.connection_id.is_empty() {
                params.push(("connection_id", connection.connection_id.clone()));
            }
            if !connection.connection_name.is_empty() {
                params.push(("connection_name", connection.connection_name.clone()));
            }
        }
        if let Some(status) = self.status_filter.query_value() {
            params.push(("status", status.to_string()));
        }
        if let Some(cursor) = cursor {
            params.push(("cursor_executed_at", cursor.executed_at.clone()));
            params.push(("cursor_id", cursor.id.clone()));
        }
        let query = params
            .into_iter()
            .map(|(key, value)| format!("{key}={}", encode(&value)))
            .collect::<Vec<_>>()
            .join("&");
        format!("{API}/api/query/history?{query}")
    }

    fn load_history(&mut self, append: bool, cx: &mut Context<Self>) {
        if append && self.loading_more {
            return;
        }
        let cursor = if append {
            self.next_cursor.clone()
        } else {
            None
        };
        if append && cursor.is_none() {
            return;
        }
        let path = self.history_path(cursor.as_ref());
        // A newer filter/search makes any in-flight older response stale.
        self.request_epoch = self.request_epoch.wrapping_add(1);
        let epoch = self.request_epoch;
        if append {
            self.loading_more = true;
        } else {
            self.loading = true;
        }
        self.error = None;
        self.notice = None;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { backend::get(&path) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.request_epoch != epoch {
                    return;
                }
                this.loading = false;
                this.loading_more = false;
                match result {
                    Ok(value) => {
                        let payload = parse_query_history_payload(&value);
                        if append {
                            for entry in payload.entries {
                                if !this.entries.iter().any(|item| item.id == entry.id) {
                                    this.entries.push(entry);
                                }
                            }
                        } else {
                            this.entries = payload.entries;
                        }
                        this.next_cursor = payload.next_cursor;
                        this.total = payload.total;
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_in_new_query(
        &mut self,
        entry: &QueryHistoryEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let main = self.main.clone();
        let connection_id = entry.connection_id.clone();
        let connection_name = entry.connection_name.clone();
        let database = entry.database.clone();
        let sql = entry.sql.clone();
        let _ = main.update(cx, |this, cx| {
            // Opens a preloaded editor tab only — never auto-executes.
            this.open_query_from_history(
                &connection_id,
                &connection_name,
                &database,
                &sql,
                window,
                cx,
            )
        });
    }
}

impl Render for QueryHistoryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let status_filter = self.status_filter;

        let weak_filter = cx.entity().downgrade();
        let status_btn = compact_select(
            "query-history-status",
            status_filter.label(),
            false,
            None,
            cx,
        )
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for option in QueryHistoryStatusFilter::ALL {
                let weak = weak_filter.clone();
                menu = menu.item(
                    PopupMenuItem::new(option.label())
                        .checked(status_filter == option)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.status_filter = option;
                                this.load_history(false, cx);
                            });
                        }),
                );
            }
            menu
        });

        let weak_connection = cx.entity().downgrade();
        let connection_label = self
            .connection_filter
            .as_ref()
            .map(QueryHistoryConnectionOption::label)
            .unwrap_or_else(|| tr("全部连接").to_string());
        let connection_options = self.connection_options.clone();
        let selected_connection = self.connection_filter.clone();
        let connection_btn = compact_select(
            "query-history-connection",
            &connection_label,
            false,
            None,
            cx,
        )
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            let weak_clear = weak_connection.clone();
            menu = menu.item(
                PopupMenuItem::new(tr("全部连接"))
                    .checked(selected_connection.is_none())
                    .on_click(move |_, _, cx| {
                        let _ = weak_clear.update(cx, |this, cx| {
                            this.connection_filter = None;
                            this.load_history(false, cx);
                        });
                    }),
            );
            for option in &connection_options {
                let weak = weak_connection.clone();
                let selected = selected_connection.as_ref().is_some_and(|selected| {
                    selected.connection_id == option.connection_id
                        && selected.connection_name == option.connection_name
                });
                let option_for_click = option.clone();
                menu = menu.item(
                    PopupMenuItem::new(option.label())
                        .checked(selected)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.connection_filter = Some(option_for_click.clone());
                                this.load_history(false, cx);
                            });
                        }),
                );
            }
            menu
        });

        let toolbar = h_flex()
            .h_9()
            .px_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(
                div().w(px(280.)).child(
                    Input::new(&self.search)
                        .appearance(false)
                        .bordered(true)
                        .small(),
                ),
            )
            .child(connection_btn)
            .child(status_btn)
            .child(div().flex_1())
            .child(
                Button::new("query-history-reload")
                    .ghost()
                    .small()
                    .label(tr("刷新"))
                    .loading(self.loading)
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            );

        let header = h_flex()
            .h_7()
            .px_3()
            .gap_4()
            .items_center()
            .bg(crate::theme::raised())
            .border_b_1()
            .border_color(colors.border)
            .text_xs()
            .text_color(colors.muted_foreground)
            .child(div().w(px(148.)).child(tr("时间")))
            .child(div().w(px(168.)).child(tr("连接 / 数据库")))
            .child(div().flex_1().min_w_0().child(tr("SQL")))
            .child(div().w(px(56.)).child(tr("状态")))
            .child(div().w(px(72.)).text_right().child(tr("耗时")))
            .child(div().w(px(84.)).text_right().child(tr("受影响行数")))
            .child(div().w(px(190.)).text_right().child(tr("操作")));

        let list = if self.entries.is_empty() {
            v_flex()
                .id("query-history-rows")
                .flex_1()
                .min_h_0()
                .w_full()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .child(if self.loading {
                            tr("正在读取…")
                        } else {
                            tr("暂无查询历史。")
                        }),
                )
        } else {
            v_flex()
                .id("query-history-rows")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .children(self.entries.iter().map(|entry| {
                    let open_entry = entry.clone();
                    let copy_sql = entry.sql.clone();
                    let status_color = if entry.success {
                        colors.success
                    } else {
                        colors.danger
                    };
                    let status_text = if entry.success {
                        tr("成功")
                    } else {
                        tr("失败")
                    };
                    let display_time = entry
                        .executed_at
                        .replace('T', " ")
                        .chars()
                        .take(19)
                        .collect::<String>();
                    let mut conn_parts: Vec<&str> = Vec::new();
                    if !entry.connection_name.is_empty() {
                        conn_parts.push(&entry.connection_name);
                    }
                    if !entry.database.is_empty() {
                        conn_parts.push(&entry.database);
                    }
                    let conn_text = if conn_parts.is_empty() {
                        tr("—").to_string()
                    } else {
                        conn_parts.join(" / ")
                    };
                    let affected_text = entry
                        .affected_rows
                        .map(|rows| rows.to_string())
                        .unwrap_or_else(|| "—".to_string());
                    let row = h_flex()
                        .id(SharedString::from(format!("query-history-row-{}", entry.id)))
                        .min_h(px(36.))
                        .px_3()
                        .py_1()
                        .gap_4()
                        .items_center()
                        .border_b_1()
                        .border_color(colors.border.opacity(0.6))
                        .child(
                            div()
                                .w(px(148.))
                                .flex_none()
                                .truncate()
                                .font_family(mono.clone())
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(display_time),
                        )
                        .child(
                            div()
                                .w(px(168.))
                                .flex_none()
                                .truncate()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(conn_text),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .font_family(mono.clone())
                                        .text_sm()
                                        .text_color(colors.foreground)
                                        .child(entry.sql.replace('\n', " ")),
                                )
                                .when_some(entry.error.clone(), |this, error| {
                                    this.child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_xs()
                                            .text_color(colors.danger)
                                            .child(error),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .w(px(56.))
                                .flex_none()
                                .gap_1()
                                .items_center()
                                .child(
                                    div()
                                        .w(px(6.))
                                        .h(px(6.))
                                        .rounded_full()
                                        .bg(status_color),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(status_color)
                                        .child(status_text),
                                ),
                        )
                        .child(
                            div()
                                .w(px(72.))
                                .flex_none()
                                .text_right()
                                .font_family(mono.clone())
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(format!("{} ms", entry.execution_time_ms)),
                        )
                        .child(
                            div()
                                .w(px(84.))
                                .flex_none()
                                .text_right()
                                .font_family(mono.clone())
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(affected_text),
                        )
                        .child(
                            h_flex()
                                .w(px(190.))
                                .flex_none()
                                .gap_1()
                                .justify_end()
                                .items_center()
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "query-history-open-{}",
                                        entry.id
                                    )))
                                    .ghost()
                                    .small()
                                    .label(tr("在新查询中打开"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_in_new_query(&open_entry, window, cx);
                                    })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "query-history-copy-{}",
                                        entry.id
                                    )))
                                    .ghost()
                                    .small()
                                    .label(tr("复制 SQL"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(
                                            gpui_kit::ClipboardItem::new_string(copy_sql.clone()),
                                        );
                                        this.notice = Some(tr("已复制 SQL").to_string());
                                        cx.notify();
                                    })),
                                ),
                        );
                    row
                }))
        };

        let can_load_more = self.next_cursor.is_some();
        let status = h_flex()
            .h_7()
            .px_3()
            .flex_none()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(colors.border)
            .text_xs()
            .text_color(colors.muted_foreground)
            .child(crate::trf(
                "共 {total} 条，已加载 {shown} 条",
                &[
                    ("total", self.total.to_string()),
                    ("shown", self.entries.len().min(self.total).to_string()),
                ],
            ))
            .child(
                Button::new("query-history-load-more")
                    .ghost()
                    .small()
                    .label(tr("加载更多"))
                    .disabled(!can_load_more || self.loading_more)
                    .loading(self.loading_more)
                    .on_click(cx.listener(|this, _, _, cx| this.load_history(true, cx))),
            );

        let mut root = v_flex()
            .size_full()
            .min_h_0()
            .bg(crate::theme::grid_surface(cx))
            .text_color(colors.foreground)
            .child(toolbar);
        if let Some(notice) = &self.notice {
            root = root.child(
                div()
                    .px_3()
                    .py_1()
                    .border_b_1()
                    .border_color(colors.border)
                    .text_xs()
                    .text_color(colors.success)
                    .child(notice.clone()),
            );
        }
        if let Some(error) = &self.error {
            root = root.child(
                div()
                    .px_3()
                    .py_1()
                    .border_b_1()
                    .border_color(colors.border)
                    .text_xs()
                    .text_color(colors.danger)
                    .child(error.clone()),
            );
        }
        root.child(header).child(list).child(status)
    }
}

impl Omdb {
    pub(crate) fn open_query_from_history(
        &mut self,
        connection_id: &str,
        connection_name: &str,
        database: &str,
        sql: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), HistoryOpenError> {
        let resolved =
            resolve_history_open_target(&self.connections, connection_id, connection_name, database);
        match resolved {
            Ok((connection, database, schema)) => {
                self.cancel_running_query();
                self.hide_props_now(cx);
                self.close_query_menus();
                // Preload only. push_query creates the editor with the SQL
                // and does not run it; the DBA decides when to execute.
                self.push_query(connection.id, database, schema, tr("查询"), sql, window, cx);
                Ok(())
            }
            Err(error) => {
                let message = match error {
                    HistoryOpenError::AmbiguousConnectionName => {
                        tr("无法在新查询中打开：存在多条同名连接，请先确认目标连接")
                    }
                    HistoryOpenError::MissingConnection => {
                        tr("无法在新查询中打开：记录对应的连接不存在或不可用")
                    }
                };
                self.show_notice(message, cx);
                Err(error)
            }
        }
    }

    pub(crate) fn open_query_history_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = "query-history".to_string();
        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            if let Some(view) = self.query_history_tabs.get(&key) {
                view.update(cx, |view, cx| view.reload(cx));
            }
            index
        } else {
            let main = cx.entity().downgrade();
            let view = cx.new(|cx| QueryHistoryView::new(main, window, cx));
            self.query_history_tabs.insert(key.clone(), view);
            self.tabs.push(Tab {
                kind: TabKind::QueryHistory,
                key,
                title: tr("查询历史").to_string(),
                connection_id: String::new(),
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

    pub(crate) fn query_history_pane(
        &self,
        tab: &Tab,
        _cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match self.query_history_tabs.get(&tab.key) {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn connection(id: &str, name: &str) -> Connection {
        Connection {
            id: id.into(),
            name: name.into(),
            db_type: "mysql".into(),
            driver_profile: None,
            default_schema: None,
            config: json!({}),
        }
    }

    #[test]
    fn payload_parser_preserves_executed_at_and_cursor() {
        let payload = parse_query_history_payload(&json!({
            "entries": [{
                "id": "h1",
                "connectionId": "c1",
                "connectionName": "prod",
                "database": "shop",
                "sql": "SELECT 1",
                "executedAt": "2026-12-20T08:15:42.123456Z",
                "executionTimeMs": 12,
                "success": true,
                "error": null,
                "affectedRows": null
            }],
            "nextCursor": {"executedAt": "2026-12-20T08:15:42.123456Z", "id": "h1"},
            "total": 2
        }));
        assert_eq!(payload.entries[0].executed_at, "2026-12-20T08:15:42.123456Z");
        assert_eq!(
            payload.next_cursor,
            Some(QueryHistoryCursor {
                executed_at: "2026-12-20T08:15:42.123456Z".into(),
                id: "h1".into(),
            })
        );
        assert_eq!(payload.total, 2);
    }

    #[test]
    fn open_target_resolution_rejects_deleted_ambiguous_or_missing_connections() {
        let connections = vec![connection("c1", "prod"), connection("c2", "dup"), connection("c3", "dup")];
        let (resolved, database, _schema) =
            resolve_history_open_target(&connections, "c1", "renamed", "shop").unwrap();
        assert_eq!(resolved.id, "c1");
        assert_eq!(database, "shop");

        assert_eq!(
            resolve_history_open_target(&connections, "deleted-id", "prod", "shop").unwrap_err(),
            HistoryOpenError::MissingConnection
        );
        // Legacy entries (no id) match by exact unique name only.
        let (legacy, _, _) = resolve_history_open_target(&connections, "", "prod", "shop").unwrap();
        assert_eq!(legacy.id, "c1");
        assert_eq!(
            resolve_history_open_target(&connections, "", "dup", "shop").unwrap_err(),
            HistoryOpenError::AmbiguousConnectionName
        );
        assert_eq!(
            resolve_history_open_target(&connections, "", "missing", "shop").unwrap_err(),
            HistoryOpenError::MissingConnection
        );
        assert_eq!(
            resolve_history_open_target(&connections, "", "", "shop").unwrap_err(),
            HistoryOpenError::MissingConnection
        );
    }

    #[test]
    fn connection_options_parser_reads_camel_case_payload() {
        let options = parse_query_history_connections(&json!([{
            "connectionId": "c1",
            "connectionName": "prod",
            "databases": ["shop", "billing"]
        }]));
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].connection_id, "c1");
        assert_eq!(options[0].connection_name, "prod");
        assert_eq!(options[0].databases, vec!["shop", "billing"]);
    }
}
