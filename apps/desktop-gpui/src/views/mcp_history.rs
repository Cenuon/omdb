//! MCP invocation history, shown as a main-window tab.
//!
//! Opened from Settings → MCP → 调用记录 ("查看调用记录"), closing the narrow
//! settings window so the log table has full workspace width, matching `KeymapView`.

use std::collections::HashSet;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::Disableable;
use gpui_kit::Subscription;

use super::settings::compact_select;
use crate::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum McpHistoryStatusFilter {
    All,
    Success,
    Failed,
}

impl McpHistoryStatusFilter {
    const ALL: [Self; 3] = [Self::All, Self::Success, Self::Failed];

    fn label(self) -> &'static str {
        match self {
            Self::All => tr("全部状态"),
            Self::Success => tr("成功"),
            Self::Failed => tr("失败"),
        }
    }
}

#[derive(Clone)]
struct McpHistoryEntry {
    tool: String,
    connection_name: String,
    database: String,
    success: bool,
    executed_at: String,
    execution_time_ms: u64,
    error: Option<String>,
    target: String,
}

#[derive(Clone, Default)]
struct McpHistoryPayload {
    limit: u32,
    total: usize,
    entries: Vec<McpHistoryEntry>,
}

fn parse_history(value: &serde_json::Value) -> McpHistoryPayload {
    let entries = value
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    Some(McpHistoryEntry {
                        tool: entry
                            .get("tool")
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
                        success: entry
                            .get("success")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                        executed_at: entry
                            .get("executedAt")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        execution_time_ms: entry
                            .get("executionTimeMs")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                        error: entry
                            .get("error")
                            .and_then(serde_json::Value::as_str)
                            .map(ToOwned::to_owned),
                        target: entry
                            .get("target")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    McpHistoryPayload {
        limit: value
            .get("limit")
            .and_then(serde_json::Value::as_u64)
            .and_then(|limit| u32::try_from(limit).ok())
            .unwrap_or(1000),
        total: value
            .get("total")
            .and_then(serde_json::Value::as_u64)
            .and_then(|total| usize::try_from(total).ok())
            .unwrap_or_default(),
        entries,
    }
}

pub(crate) struct McpHistoryView {
    search: Entity<InputState>,
    query: String,
    status_filter: McpHistoryStatusFilter,
    limit: u32,
    total: usize,
    entries: Vec<McpHistoryEntry>,
    expanded: HashSet<usize>,
    loading: bool,
    saving: bool,
    error: Option<String>,
    notice: Option<String>,
    _search: Subscription,
}

impl McpHistoryView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("筛选工具、连接或错误…")));
        let search_subscription = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = this.search.read(cx).value().to_string();
                cx.notify();
            }
        });
        let mut view = Self {
            search,
            query: String::new(),
            status_filter: McpHistoryStatusFilter::All,
            limit: 1000,
            total: 0,
            entries: Vec::new(),
            expanded: HashSet::new(),
            loading: false,
            saving: false,
            error: None,
            notice: None,
            _search: search_subscription,
        };
        view.reload(cx);
        view
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.error = None;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { backend::get(&format!("{API}/api/mcp/history")) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(value) => {
                        let payload = parse_history(&value);
                        this.limit = payload.limit;
                        this.total = payload.total;
                        this.entries = payload.entries;
                        this.expanded.clear();
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cleanup(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        self.notice = None;
        self.error = None;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            backend::post(
                &format!("{API}/api/mcp/history/cleanup"),
                &serde_json::json!({}),
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(value) => {
                        let removed = value
                            .get("removed")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or_default();
                        this.notice = Some(trf(
                            "已清理 {count} 条历史",
                            &[("count", removed.to_string())],
                        ));
                        this.reload(cx);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for McpHistoryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).query_family;
        let query = self.query.trim().to_lowercase();
        let status_filter = self.status_filter;

        let filtered: Vec<(usize, &McpHistoryEntry)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let status_ok = match status_filter {
                    McpHistoryStatusFilter::All => true,
                    McpHistoryStatusFilter::Success => entry.success,
                    McpHistoryStatusFilter::Failed => !entry.success,
                };
                status_ok
                    && (query.is_empty()
                        || entry.tool.to_lowercase().contains(&query)
                        || entry.connection_name.to_lowercase().contains(&query)
                        || entry.database.to_lowercase().contains(&query)
                        || entry.target.to_lowercase().contains(&query)
                        || entry
                            .error
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&query))
            })
            .collect();
        let total = self.total;
        let shown = filtered.len();

        let weak_filter = cx.entity().downgrade();
        let filter_btn = compact_select(
            "mcp-history-tab-status",
            status_filter.label(),
            false,
            None,
            cx,
        )
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for option in McpHistoryStatusFilter::ALL {
                let weak = weak_filter.clone();
                menu = menu.item(
                    PopupMenuItem::new(option.label())
                        .checked(status_filter == option)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.status_filter = option;
                                cx.notify();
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
                div().w(px(300.)).child(
                    Input::new(&self.search)
                        .appearance(false)
                        .bordered(true)
                        .small(),
                ),
            )
            .child(div().flex_1())
            .child(filter_btn)
            .child(
                Button::new("mcp-history-tab-reload")
                    .ghost()
                    .small()
                    .label(tr("刷新"))
                    .loading(self.loading)
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            )
            .child(
                Button::new("mcp-history-tab-cleanup")
                    .outline()
                    .small()
                    .label(tr("清理"))
                    .disabled(self.saving || self.limit == 0)
                    .on_click(cx.listener(|this, _, _, cx| this.cleanup(cx))),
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
            .child(div().w(px(164.)).child(tr("时间")))
            .child(div().w(px(190.)).child(tr("工具")))
            .child(div().w(px(190.)).child(tr("连接")))
            .child(div().flex_1().min_w_0().child(tr("详情")))
            .child(div().w(px(76.)).text_right().child(tr("耗时")));

        let list = if filtered.is_empty() {
            v_flex()
                .id("mcp-history-rows")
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
                            tr("暂无 MCP 调用记录。")
                        }),
                )
        } else {
            let view_weak = cx.entity().downgrade();
            v_flex()
                .id("mcp-history-rows")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .children(filtered.into_iter().map(|(entry_ix, entry)| {
                    let expanded = self.expanded.contains(&entry_ix);
                    let weak = view_weak.clone();
                    let status_color = if entry.success {
                        colors.success
                    } else {
                        colors.danger
                    };
                    let full_time = entry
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
                        conn_parts.join(" · ")
                    };
                    let detail_preview = if let Some(err) = &entry.error {
                        err.clone()
                    } else if !entry.target.is_empty() {
                        entry.target.clone()
                    } else {
                        tr("—").to_string()
                    };
                    let tool_name = if entry.tool.is_empty() {
                        tr("MCP 调用").to_string()
                    } else {
                        entry.tool.clone()
                    };

                    let row = h_flex()
                        .id(SharedString::from(format!("mcp-history-row-{entry_ix}")))
                        .h_8()
                        .px_3()
                        .gap_4()
                        .items_center()
                        .border_b_1()
                        .border_color(colors.border.opacity(0.6))
                        .cursor_pointer()
                        .hover(|this| this.bg(colors.sidebar_accent))
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if !this.expanded.remove(&entry_ix) {
                                    this.expanded.insert(entry_ix);
                                }
                                cx.notify();
                            });
                        })
                        .child(
                            h_flex()
                                .w(px(164.))
                                .gap_2()
                                .items_center()
                                .child(
                                    div()
                                        .w(px(6.))
                                        .h(px(6.))
                                        .flex_none()
                                        .rounded(px(3.))
                                        .bg(status_color),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(mono.clone())
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child(full_time.clone()),
                                ),
                        )
                        .child(
                            div()
                                .w(px(190.))
                                .min_w_0()
                                .truncate()
                                .font_family(mono.clone())
                                .text_sm()
                                .child(tool_name.clone()),
                        )
                        .child(
                            div()
                                .w(px(190.))
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(conn_text),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(if entry.error.is_some() {
                                    colors.danger
                                } else {
                                    colors.muted_foreground
                                })
                                .child(detail_preview),
                        )
                        .child(
                            div()
                                .w(px(76.))
                                .text_right()
                                .font_family(mono.clone())
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(format!("{} ms", entry.execution_time_ms)),
                        );

                    let mut container = v_flex().w_full().child(row);
                    if expanded {
                        let mut detail = v_flex()
                            .w_full()
                            .gap_1()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(colors.border.opacity(0.6))
                            .bg(crate::theme::raised())
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(format!(
                                        "{}: {full_time}  ·  {}: {tool_name}  ·  {}: {} ms",
                                        tr("时间"),
                                        tr("工具"),
                                        tr("耗时"),
                                        entry.execution_time_ms
                                    )),
                            );
                        if !entry.target.is_empty() {
                            detail = detail.child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(format!("{}: {}", tr("对象"), entry.target)),
                            );
                        }
                        if let Some(error) = &entry.error {
                            detail = detail.child(
                                div()
                                    .w_full()
                                    .text_xs()
                                    .text_color(colors.danger)
                                    .child(error.clone()),
                            );
                        }
                        container = container.child(detail);
                    }
                    container
                }))
        };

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
                "共 {total} 条，显示 {shown} 条",
                &[
                    ("total", total.to_string()),
                    ("shown", shown.to_string()),
                ],
            ))
            .child(tr("点击一行查看详情"));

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
    pub(crate) fn open_mcp_history_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = "mcp-history".to_string();
        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            if let Some(view) = self.mcp_history_tabs.get(&key) {
                view.update(cx, |view, cx| view.reload(cx));
            }
            index
        } else {
            let view = cx.new(|cx| McpHistoryView::new(window, cx));
            self.mcp_history_tabs.insert(key.clone(), view);
            self.tabs.push(Tab {
                kind: TabKind::McpHistory,
                key,
                title: tr("MCP 调用记录").to_string(),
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

    pub(crate) fn mcp_history_pane(
        &self,
        tab: &Tab,
        _cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match self.mcp_history_tabs.get(&tab.key) {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        }
    }
}
