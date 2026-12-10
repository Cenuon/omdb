//! Redis Key Browser and Command Console (`Redis`) main-window tab.
//!
//! Renders a split workspace over a single Redis logical database (`dbN`):
//! left key-space scanner (`SCAN` + type/pattern filtering), right value
//! inspector/editor (String, JSON, Hash, List, Set, ZSet, Stream) plus a
//! command console tab.

use std::time::Instant;

use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState, TabSize};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tab::{Tab as UiTab, TabBar};
use gpui_kit::component::{Disableable, FocusableExt as _, ThemeColor};
use gpui_kit::{Anchor, Subscription, WeakEntity};

use crate::redis_backend::{
    self, decode_blob, encode_key_raw, format_ttl, ListPushSide, RedisCommandSafety,
    RedisDatabaseInfo, RedisKeyInfo, RedisValue, RedisValueData,
};
use crate::ui::controls::{compact_select, integrated_search_header, status_tag};
use crate::*;

const SCAN_BATCH_COUNT: usize = 200;
const SCAN_MAX_ITERATIONS: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RedisViewMode {
    Browser,
    Console,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RedisTypeFilter {
    All,
    String,
    Hash,
    List,
    Set,
    Zset,
    Stream,
    Json,
}

impl RedisTypeFilter {
    const ALL: [Self; 8] = [
        Self::All,
        Self::String,
        Self::Hash,
        Self::List,
        Self::Set,
        Self::Zset,
        Self::Stream,
        Self::Json,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => tr("全部类型"),
            Self::String => "String",
            Self::Hash => "Hash",
            Self::List => "List",
            Self::Set => "Set",
            Self::Zset => "ZSet",
            Self::Stream => "Stream",
            Self::Json => "JSON",
        }
    }

    fn matches(self, key_type: &str) -> bool {
        let lower = key_type.trim().to_ascii_lowercase();
        match self {
            Self::All => true,
            Self::String => lower == "string",
            Self::Hash => lower == "hash",
            Self::List => lower == "list",
            Self::Set => lower == "set",
            Self::Zset => lower == "zset",
            Self::Stream => lower == "stream",
            Self::Json => lower.contains("json"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NewRedisKeyType {
    String,
    Hash,
    List,
    Set,
    Zset,
    Stream,
    Json,
}

impl NewRedisKeyType {
    const ALL: [Self; 7] = [
        Self::String,
        Self::Hash,
        Self::List,
        Self::Set,
        Self::Zset,
        Self::Stream,
        Self::Json,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::String => "String",
            Self::Hash => "Hash",
            Self::List => "List",
            Self::Set => "Set",
            Self::Zset => "ZSet",
            Self::Stream => "Stream",
            Self::Json => "JSON",
        }
    }

    fn needs_field(self) -> bool {
        matches!(self, Self::Hash | Self::Zset | Self::Stream)
    }
}

#[derive(Clone)]
struct ConsoleEntry {
    db: u32,
    command: String,
    output: String,
    safety: Option<RedisCommandSafety>,
    elapsed_ms: u64,
    is_error: bool,
}

fn short_type_badge(key_type: &str) -> &'static str {
    let lower = key_type.trim().to_ascii_lowercase();
    if lower == "string" {
        "STR"
    } else if lower == "hash" {
        "HASH"
    } else if lower == "list" {
        "LIST"
    } else if lower == "set" {
        "SET"
    } else if lower == "zset" {
        "ZSET"
    } else if lower == "stream" {
        "STRM"
    } else if lower.contains("json") {
        "JSON"
    } else if lower == "bitmap" {
        "BITS"
    } else if lower == "hyperloglog" {
        "HLL"
    } else {
        "KEY"
    }
}

fn type_accent_color(key_type: &str, colors: ThemeColor) -> Hsla {
    let lower = key_type.trim().to_ascii_lowercase();
    if lower == "string" || lower.contains("json") {
        colors.blue
    } else if lower == "hash" {
        colors.info
    } else if lower == "list" {
        colors.success
    } else if lower == "set" || lower == "zset" {
        colors.warning
    } else if lower == "stream" {
        colors.primary
    } else {
        colors.muted_foreground
    }
}

fn format_db_option(info: &RedisDatabaseInfo) -> String {
    match info.keys {
        Some(count) => format!("db{} ({})", info.db, count),
        None => format!("db{}", info.db),
    }
}

fn new_multiline_editor(
    initial: impl Into<SharedString>,
    placeholder: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<EditorState> {
    cx.new(|cx| {
        EditorState::new(window, cx)
            .line_number(true)
            .folding(false)
            .soft_wrap(true)
            .tab_size(TabSize {
                tab_size: 2,
                hard_tabs: false,
            })
            .placeholder(placeholder)
            .default_value(initial)
    })
}

fn format_command_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "(nil)".to_string(),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        serde_json::Value::Number(num) => num.to_string(),
        _ => serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string()),
    }
}

pub(crate) struct RedisBrowserView {
    main_app: WeakEntity<Omdb>,
    connection_id: String,
    connection_name: String,
    db: u32,
    databases: Vec<RedisDatabaseInfo>,

    mode: RedisViewMode,

    pattern_input: Entity<InputState>,
    pattern_text: String,
    type_filter: RedisTypeFilter,
    keys: Vec<RedisKeyInfo>,
    cursor: u64,
    total_keys: u64,
    loading_keys: bool,
    loading_more: bool,

    selected_key_raw: Option<String>,
    selected_value: Option<RedisValue>,
    loading_value: bool,

    string_editor: Entity<EditorState>,
    ttl_input: Entity<InputState>,
    renaming: bool,
    rename_input: Entity<InputState>,
    confirm_delete_key: bool,

    item_field_input: Entity<InputState>,
    item_value_input: Entity<InputState>,

    creating_key: bool,
    new_key_name: Entity<InputState>,
    new_key_type: NewRedisKeyType,
    new_key_ttl: Entity<InputState>,
    new_key_field: Entity<InputState>,
    new_key_value: Entity<EditorState>,

    console_input: Entity<InputState>,
    console_history: Vec<String>,
    console_history_cursor: Option<usize>,
    console_entries: Vec<ConsoleEntry>,
    pending_confirm_command: Option<String>,
    running_command: bool,

    saving: bool,
    error: Option<String>,
    notice: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl RedisBrowserView {
    pub(crate) fn new(
        main_app: WeakEntity<Omdb>,
        connection_id: String,
        connection_name: String,
        db: u32,
        databases: Vec<RedisDatabaseInfo>,
        initial_console: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pattern_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tr("搜索键模式，如 user:* (回车扫描)"));
            state.set_value("*", window, cx);
            state
        });
        let ttl_input = cx.new(|cx| InputState::new(window, cx).placeholder("-1"));
        let rename_input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("输入新键名")));
        let item_field_input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("字段 / 分值")));
        let item_value_input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("成员 / 值")));
        let new_key_name = cx.new(|cx| InputState::new(window, cx).placeholder(tr("输入新键名，如 session:1001")));
        let new_key_ttl = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("-1");
            state.set_value("-1", window, cx);
            state
        });
        let new_key_field = cx.new(|cx| InputState::new(window, cx).placeholder(tr("字段名 / 分值")));
        let new_key_value = new_multiline_editor("", tr("输入键值"), window, cx);
        let string_editor = new_multiline_editor("", tr("键值内容"), window, cx);
        let console_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("输入 Redis 命令，如 PING / INFO / GET key…"))
        });

        let pattern_sub = cx.subscribe_in(&pattern_input, window, |this, state, event: &InputEvent, window, cx| {
            match event {
                InputEvent::Change => {
                    this.pattern_text = state.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.pattern_text = state.read(cx).value().to_string();
                    this.reload_keys(window, cx);
                }
                _ => {}
            }
        });
        let console_sub = cx.subscribe_in(&console_input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.run_console_input(false, window, cx);
            }
        });

        let mut view = Self {
            main_app,
            connection_id,
            connection_name,
            db,
            databases,
            mode: if initial_console {
                RedisViewMode::Console
            } else {
                RedisViewMode::Browser
            },
            pattern_input,
            pattern_text: "*".to_string(),
            type_filter: RedisTypeFilter::All,
            keys: Vec::new(),
            cursor: 0,
            total_keys: 0,
            loading_keys: false,
            loading_more: false,
            selected_key_raw: None,
            selected_value: None,
            loading_value: false,
            string_editor,
            ttl_input,
            renaming: false,
            rename_input,
            confirm_delete_key: false,
            item_field_input,
            item_value_input,
            creating_key: false,
            new_key_name,
            new_key_type: NewRedisKeyType::String,
            new_key_ttl,
            new_key_field,
            new_key_value,
            console_input,
            console_history: Vec::new(),
            console_history_cursor: None,
            console_entries: Vec::new(),
            pending_confirm_command: None,
            running_command: false,
            saving: false,
            error: None,
            notice: None,
            _subscriptions: vec![pattern_sub, console_sub],
        };

        view.reload_databases(cx);
        view.reload_keys(window, cx);
        view
    }

    pub(crate) fn set_mode(&mut self, console: bool, cx: &mut Context<Self>) {
        self.mode = if console {
            RedisViewMode::Console
        } else {
            RedisViewMode::Browser
        };
        cx.notify();
    }

    fn effective_pattern(&self) -> String {
        let raw = self.pattern_text.trim();
        if raw.is_empty() {
            "*".to_string()
        } else {
            raw.to_string()
        }
    }

    fn reload_databases(&mut self, cx: &mut Context<Self>) {
        let conn_id = self.connection_id.clone();
        let main_app = self.main_app.clone();
        let task = cx
            .background_executor()
            .spawn(async move { redis_backend::list_databases(conn_id) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if let Ok(list) = result {
                    let db_names: Vec<String> = list.iter().map(|d| format!("db{}", d.db)).collect();
                    let counts: Vec<(String, Option<u64>)> = list
                        .iter()
                        .map(|d| (format!("db{}", d.db), d.keys))
                        .collect();
                    let conn_id = this.connection_id.clone();
                    let _ = main_app.update(cx, |app, cx| {
                        app.apply_redis_databases(&conn_id, db_names, counts, cx);
                    });
                    this.databases = list;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn reload_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading_keys {
            return;
        }
        self.loading_keys = true;
        self.loading_more = false;
        self.error = None;
        cx.notify();

        let conn_id = self.connection_id.clone();
        let db = self.db;
        let pattern = self.effective_pattern();
        let task = cx.background_executor().spawn(async move {
            redis_backend::scan_keys_batch(
                conn_id,
                db,
                0,
                pattern,
                SCAN_BATCH_COUNT,
                SCAN_MAX_ITERATIONS,
                true,
            )
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.loading_keys = false;
                match result {
                    Ok(page) => {
                        this.cursor = page.cursor;
                        this.total_keys = page.total_keys;
                        this.keys = page.keys;
                        this.error = None;
                        if let Some(selected) = this.selected_key_raw.clone() {
                            if this.keys.iter().any(|k| k.key_raw == selected) {
                                this.load_selected_key_value(&selected, window, cx);
                            } else {
                                this.selected_key_raw = None;
                                this.selected_value = None;
                            }
                        } else if let Some(first) = this.keys.first().cloned() {
                            this.select_key(first.key_raw, window, cx);
                        }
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

    fn load_more_keys(&mut self, cx: &mut Context<Self>) {
        if self.loading_keys || self.loading_more || self.cursor == 0 {
            return;
        }
        self.loading_more = true;
        self.error = None;
        cx.notify();

        let conn_id = self.connection_id.clone();
        let db = self.db;
        let cursor = self.cursor;
        let pattern = self.effective_pattern();
        let task = cx.background_executor().spawn(async move {
            redis_backend::scan_keys_batch(
                conn_id,
                db,
                cursor,
                pattern,
                SCAN_BATCH_COUNT,
                SCAN_MAX_ITERATIONS,
                true,
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.loading_more = false;
                match result {
                    Ok(page) => {
                        this.cursor = page.cursor;
                        this.total_keys = page.total_keys;
                        for key in page.keys {
                            if !this.keys.iter().any(|existing| existing.key_raw == key.key_raw) {
                                this.keys.push(key);
                            }
                        }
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

    fn switch_db(&mut self, db: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.db == db {
            return;
        }
        self.db = db;
        self.keys.clear();
        self.cursor = 0;
        self.total_keys = 0;
        self.selected_key_raw = None;
        self.selected_value = None;
        self.creating_key = false;
        self.renaming = false;
        self.confirm_delete_key = false;
        self.pending_confirm_command = None;
        self.reload_keys(window, cx);
    }

    fn select_key(&mut self, key_raw: String, window: &mut Window, cx: &mut Context<Self>) {
        self.creating_key = false;
        self.renaming = false;
        self.confirm_delete_key = false;
        self.selected_key_raw = Some(key_raw.clone());
        self.load_selected_key_value(&key_raw, window, cx);
    }

    fn load_selected_key_value(
        &mut self,
        key_raw: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.loading_value = true;
        self.error = None;
        let expected_key = key_raw.to_string();
        let conn_id = self.connection_id.clone();
        let db = self.db;
        cx.notify();

        let task = cx
            .background_executor()
            .spawn(async move { redis_backend::get_value(conn_id, db, expected_key) });
        let requested_key = key_raw.to_string();
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                if this.selected_key_raw.as_deref() != Some(requested_key.as_str()) {
                    return;
                }
                this.loading_value = false;
                match result {
                    Ok(value) => {
                        this.sync_detail_inputs(&value, window, cx);
                        this.selected_value = Some(value);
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

    fn sync_detail_inputs(
        &mut self,
        value: &RedisValue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ttl_str = value.ttl.to_string();
        self.ttl_input
            .update(cx, |state, cx| state.set_value(ttl_str, window, cx));
        self.rename_input
            .update(cx, |state, cx| state.set_value(value.key_display.clone(), window, cx));
        self.item_field_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.item_value_input
            .update(cx, |state, cx| state.set_value("", window, cx));

        match &value.data {
            RedisValueData::String { content, .. } => {
                let (text, _) = decode_blob(content);
                self.string_editor = new_multiline_editor(text, tr("键值内容"), window, cx);
            }
            RedisValueData::Json { value: json_text } => {
                self.string_editor =
                    new_multiline_editor(json_text.clone(), tr("JSON 内容"), window, cx);
            }
            _ => {}
        }
    }

    fn refresh_after_mutation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload_databases(cx);
        if let Some(key_raw) = self.selected_key_raw.clone() {
            self.load_selected_key_value(&key_raw, window, cx);
        }
        self.reload_keys(window, cx);
    }

    fn save_string_or_json(&mut self, is_json: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(value) = self.selected_value.as_ref() else {
            return;
        };
        if self.saving {
            return;
        }
        let key_raw = value.key_raw.clone();
        let text = self.string_editor.read(cx).value().to_string();
        let conn_id = self.connection_id.clone();
        let db = self.db;
        self.saving = true;
        self.error = None;
        self.notice = None;
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            if is_json {
                redis_backend::set_json(conn_id, db, key_raw, text, None)
            } else {
                redis_backend::set_string(conn_id, db, key_raw, text, None)
            }
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        this.notice = Some(tr("已保存").to_string());
                        this.refresh_after_mutation(window, cx);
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

    fn format_json_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.string_editor.read(cx).value().to_string();
        match serde_json::from_str::<serde_json::Value>(&current) {
            Ok(parsed) => match serde_json::to_string_pretty(&parsed) {
                Ok(pretty) => {
                    self.string_editor = new_multiline_editor(pretty, tr("JSON 内容"), window, cx);
                    self.notice = Some(tr("已格式化 JSON").to_string());
                    self.error = None;
                }
                Err(err) => {
                    self.error = Some(err.to_string());
                }
            },
            Err(err) => {
                self.error = Some(trf("JSON 解析失败: {err}", &[("err", err.to_string())]));
            }
        }
        cx.notify();
    }

    fn save_ttl(&mut self, override_ttl: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(value) = self.selected_value.as_ref() else {
            return;
        };
        let ttl = match override_ttl {
            Some(ttl) => ttl,
            None => {
                let raw = self.ttl_input.read(cx).value().trim().to_string();
                match raw.parse::<i64>() {
                    Ok(parsed) => parsed,
                    Err(_) => {
                        self.error = Some(tr("TTL 必须为整数（-1 表示永不过期）").to_string());
                        cx.notify();
                        return;
                    }
                }
            }
        };

        let key_raw = value.key_raw.clone();
        let conn_id = self.connection_id.clone();
        let db = self.db;
        self.saving = true;
        self.error = None;
        cx.notify();

        let task = cx
            .background_executor()
            .spawn(async move { redis_backend::set_ttl(conn_id, db, key_raw, ttl) });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        this.notice = Some(tr("TTL 已更新").to_string());
                        this.refresh_after_mutation(window, cx);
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

    fn submit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(value) = self.selected_value.as_ref() else {
            return;
        };
        let new_name = self.rename_input.read(cx).value().trim().to_string();
        if new_name.is_empty() {
            self.error = Some(tr("键名不能为空").to_string());
            cx.notify();
            return;
        }
        let old_raw = value.key_raw.clone();
        let new_raw = encode_key_raw(&new_name);
        if old_raw == new_raw {
            self.renaming = false;
            cx.notify();
            return;
        }

        let conn_id = self.connection_id.clone();
        let db = self.db;
        self.saving = true;
        self.error = None;
        cx.notify();

        let next_raw = new_raw.clone();
        let task = cx
            .background_executor()
            .spawn(async move { redis_backend::rename_key(conn_id, db, old_raw, new_raw) });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.saving = false;
                this.renaming = false;
                match result {
                    Ok(()) => {
                        this.selected_key_raw = Some(next_raw);
                        this.notice = Some(tr("已重命名键").to_string());
                        this.refresh_after_mutation(window, cx);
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

    fn delete_selected_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key_raw) = self.selected_key_raw.clone() else {
            return;
        };
        let conn_id = self.connection_id.clone();
        let db = self.db;
        self.saving = true;
        self.confirm_delete_key = false;
        self.error = None;
        cx.notify();

        let task = cx
            .background_executor()
            .spawn(async move { redis_backend::delete_keys(conn_id, db, vec![key_raw]) });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(_) => {
                        this.selected_key_raw = None;
                        this.selected_value = None;
                        this.notice = Some(tr("已删除键").to_string());
                        this.reload_databases(cx);
                        this.reload_keys(window, cx);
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

    fn submit_new_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let key_name = self.new_key_name.read(cx).value().trim().to_string();
        if key_name.is_empty() {
            self.error = Some(tr("请输入键名").to_string());
            cx.notify();
            return;
        }
        let ttl_str = self.new_key_ttl.read(cx).value().trim().to_string();
        let ttl = if ttl_str.is_empty() || ttl_str == "-1" {
            None
        } else {
            match ttl_str.parse::<i64>() {
                Ok(v) if v > 0 => Some(v),
                Ok(_) => None,
                Err(_) => {
                    self.error = Some(tr("TTL 必须为整数（-1 表示永不过期）").to_string());
                    cx.notify();
                    return;
                }
            }
        };
        let field = self.new_key_field.read(cx).value().trim().to_string();
        let value = self.new_key_value.read(cx).value().to_string();
        let key_type = self.new_key_type;
        let key_raw = encode_key_raw(&key_name);
        let select_raw = key_raw.clone();

        if matches!(key_type, NewRedisKeyType::Hash | NewRedisKeyType::Stream) && field.is_empty() {
            self.error = Some(tr("请输入字段名").to_string());
            cx.notify();
            return;
        }
        let zset_score = if key_type == NewRedisKeyType::Zset {
            match field.parse::<f64>() {
                Ok(score) => score,
                Err(_) => {
                    self.error = Some(tr("分值必须为数字").to_string());
                    cx.notify();
                    return;
                }
            }
        } else {
            0.0
        };

        let conn_id = self.connection_id.clone();
        let db = self.db;
        self.saving = true;
        self.error = None;
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            match key_type {
                NewRedisKeyType::String => {
                    redis_backend::set_string(conn_id, db, key_raw, value, ttl)
                }
                NewRedisKeyType::Json => redis_backend::set_json(conn_id, db, key_raw, value, ttl),
                NewRedisKeyType::Hash => {
                    redis_backend::hash_set(conn_id, db, key_raw, field, value, ttl)
                }
                NewRedisKeyType::List => {
                    redis_backend::list_push(conn_id, db, key_raw, value, ListPushSide::Right, ttl)
                }
                NewRedisKeyType::Set => redis_backend::set_add(conn_id, db, key_raw, value, ttl),
                NewRedisKeyType::Zset => {
                    redis_backend::zadd(conn_id, db, key_raw, value, zset_score, ttl)
                }
                NewRedisKeyType::Stream => redis_backend::stream_add(
                    conn_id,
                    db,
                    key_raw,
                    "*".to_string(),
                    vec![(field, value)],
                    ttl,
                ),
            }
        });

        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        this.creating_key = false;
                        this.new_key_name
                            .update(cx, |s, cx| s.set_value("", window, cx));
                        this.new_key_field
                            .update(cx, |s, cx| s.set_value("", window, cx));
                        this.new_key_value = new_multiline_editor("", tr("输入键值"), window, cx);
                        this.selected_key_raw = Some(select_raw);
                        this.notice = Some(tr("已创建键").to_string());
                        this.refresh_after_mutation(window, cx);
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

    fn mutate_collection_item(
        &mut self,
        op: impl FnOnce(String, u32, String) -> Result<(), String> + Send + 'static,
        notice: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key_raw) = self.selected_key_raw.clone() else {
            return;
        };
        if self.saving {
            return;
        }
        let conn_id = self.connection_id.clone();
        let db = self.db;
        self.saving = true;
        self.error = None;
        cx.notify();

        let task = cx
            .background_executor()
            .spawn(async move { op(conn_id, db, key_raw) });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.saving = false;
                match result {
                    Ok(()) => {
                        this.notice = Some(notice.to_string());
                        this.refresh_after_mutation(window, cx);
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

    fn run_console_input(&mut self, skip_safety_check: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.running_command {
            return;
        }
        let cmd = if skip_safety_check {
            self.pending_confirm_command
                .take()
                .unwrap_or_else(|| self.console_input.read(cx).value().trim().to_string())
        } else {
            self.console_input.read(cx).value().trim().to_string()
        };
        if cmd.is_empty() {
            return;
        }
        if !skip_safety_check {
            self.console_history.push(cmd.clone());
            self.console_history_cursor = None;
            self.console_input
                .update(cx, |state, cx| state.set_value("", window, cx));
        }

        self.running_command = true;
        self.error = None;
        let conn_id = self.connection_id.clone();
        let db = self.db;
        let run_cmd = cmd.clone();
        let started = Instant::now();
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            redis_backend::execute_command(conn_id, db, run_cmd, skip_safety_check)
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _ = weak.update_in(cx, |this, window, cx| {
                this.running_command = false;
                match result {
                    Ok(res) => {
                        if res.safety == RedisCommandSafety::Confirm && !skip_safety_check {
                            this.pending_confirm_command = Some(cmd.clone());
                            this.console_entries.push(ConsoleEntry {
                                db: this.db,
                                command: cmd,
                                output: tr("此命令可能影响大量数据，请在上方确认后执行。").to_string(),
                                safety: Some(res.safety),
                                elapsed_ms,
                                is_error: false,
                            });
                        } else {
                            let is_write = res.safety == RedisCommandSafety::Write;
                            let is_blocked = res.safety == RedisCommandSafety::Blocked;
                            this.console_entries.push(ConsoleEntry {
                                db: this.db,
                                command: cmd,
                                output: format_command_value(&res.value),
                                safety: Some(res.safety),
                                elapsed_ms,
                                is_error: is_blocked,
                            });
                            if is_write {
                                this.reload_databases(cx);
                                this.reload_keys(window, cx);
                            }
                        }
                    }
                    Err(err) => {
                        this.console_entries.push(ConsoleEntry {
                            db: this.db,
                            command: cmd,
                            output: err,
                            safety: None,
                            elapsed_ms,
                            is_error: true,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_text(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.notice = Some(tr("已复制到剪贴板").to_string());
        cx.notify();
    }

    fn render_toolbar(&self, colors: ThemeColor, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let db_options = if self.databases.is_empty() {
            vec![RedisDatabaseInfo {
                db: self.db,
                keys: None,
            }]
        } else {
            self.databases.clone()
        };
        let current_db_label = db_options
            .iter()
            .find(|info| info.db == self.db)
            .map(format_db_option)
            .unwrap_or_else(|| format!("db{}", self.db));
        let active_db = self.db;

        let db_picker = compact_select(
            "redis-db-select",
            current_db_label,
            false,
            Some(gpui_kit::rems(7.5)),
            cx,
        )
        .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for info in &db_options {
                let db_idx = info.db;
                let w = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(format_db_option(info))
                        .checked(db_idx == active_db)
                        .on_click(move |_, window, cx| {
                            let _ = w.update(cx, |this, cx| this.switch_db(db_idx, window, cx));
                        }),
                );
            }
            menu
        });

        let selected_mode_idx = match self.mode {
            RedisViewMode::Browser => 0,
            RedisViewMode::Console => 1,
        };
        let weak_mode = cx.entity().downgrade();
        let weak_new = cx.entity().downgrade();
        let weak_refresh = cx.entity().downgrade();

        h_flex()
            .h_10()
            .flex_none()
            .px_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(
                        crate::ui::icons::engine("redis", 16., true).unwrap_or_else(|| {
                            Icon::new(AssetIcon::Database).with_size(px(16.))
                        }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(self.connection_name.clone()),
                    )
                    .child(db_picker)
                    .child(status_tag(
                        trf("共 {n} 个键", &[("n", self.total_keys.to_string())]),
                        colors.blue,
                        colors,
                    )),
            )
            .child(div().flex_1())
            .child(
                TabBar::new("redis-mode-tabs")
                    .segmented()
                    .with_size(gpui_kit::component::Size::Small)
                    .selected_index(selected_mode_idx)
                    .on_click(move |index, _, cx| {
                        let console = *index == 1;
                        let _ = weak_mode.update(cx, |this, cx| this.set_mode(console, cx));
                    })
                    .child(UiTab::new().label(tr("键值浏览")))
                    .child(UiTab::new().label(tr("命令控制台"))),
            )
            .when(self.mode == RedisViewMode::Browser, |this| {
                this.child(
                    Button::new("redis-new-key")
                        .outline()
                        .small()
                        .label(tr("新建键"))
                        .on_click(move |_, window, cx| {
                            let _ = weak_new.update(cx, |this, cx| {
                                this.creating_key = true;
                                this.confirm_delete_key = false;
                                this.error = None;
                                this.new_key_name.update(cx, |s, cx| s.focus(window, cx));
                                cx.notify();
                            });
                        }),
                )
            })
            .child(
                Button::new("redis-refresh")
                    .ghost()
                    .small()
                    .label(tr("刷新"))
                    .disabled(self.loading_keys)
                    .on_click(move |_, window, cx| {
                        let _ = weak_refresh.update(cx, |this, cx| {
                            this.reload_databases(cx);
                            this.reload_keys(window, cx);
                        });
                    }),
            )
    }

    fn render_key_list_pane(
        &self,
        colors: ThemeColor,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let weak_filter = cx.entity().downgrade();
        let active_filter = self.type_filter;
        let type_select = compact_select(
            "redis-type-filter",
            active_filter.label(),
            true,
            None,
            cx,
        )
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for option in RedisTypeFilter::ALL {
                let w = weak_filter.clone();
                menu = menu.item(
                    PopupMenuItem::new(option.label())
                        .checked(option == active_filter)
                        .on_click(move |_, _, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.type_filter = option;
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        });

        let weak_clear = cx.entity().downgrade();
        let search_header = integrated_search_header(
            "redis-pattern-clear",
            &self.pattern_input,
            Some(type_select.into_any_element()),
            move |window, cx| {
                let _ = weak_clear.update(cx, |this, cx| {
                    this.pattern_text = "*".to_string();
                    this.pattern_input
                        .update(cx, |s, cx| s.set_value("*", window, cx));
                    this.reload_keys(window, cx);
                });
            },
            colors,
            cx,
        );

        let local_filter = self.pattern_text.trim().replace('*', "").to_ascii_lowercase();
        let filtered_keys: Vec<RedisKeyInfo> = self
            .keys
            .iter()
            .filter(|item| {
                self.type_filter.matches(&item.key_type)
                    && (local_filter.is_empty()
                        || item.key_display.to_ascii_lowercase().contains(&local_filter))
            })
            .cloned()
            .collect();

        let list_body = if self.loading_keys && self.keys.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(Spinner::new().with_size(gpui_kit::component::Size::Small))
                .child(tr("正在扫描键空间…"))
                .into_any_element()
        } else if filtered_keys.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_1()
                .p_4()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(tr("当前库没有匹配的键"))
                .into_any_element()
        } else {
            let weak_select = cx.entity().downgrade();
            v_flex()
                .id("redis-key-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_1()
                .gap(px(2.))
                .children(filtered_keys.into_iter().enumerate().map(|(idx, item)| {
                    let selected = !self.creating_key
                        && self.selected_key_raw.as_deref() == Some(item.key_raw.as_str());
                    let bg = if selected {
                        crate::theme::tree_selection()
                    } else {
                        gpui_kit::transparent_black()
                    };
                    let badge_color = type_accent_color(&item.key_type, colors);
                    let badge_text = short_type_badge(&item.key_type);
                    let ttl_text = format_ttl(item.ttl);
                    let raw = item.key_raw.clone();
                    let w = weak_select.clone();
                    Button::new(SharedString::from(format!("redis-key-{idx}")))
                        .custom(gpui_kit::component::button::ButtonCustomVariant::from_colors(
                            bg,
                            colors.foreground,
                            if selected { bg } else { colors.sidebar_accent },
                            if selected { bg } else { colors.sidebar_accent },
                        ))
                        .focus_ring(false)
                        .w_full()
                        .h_7()
                        .px_2()
                        .gap_2()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .justify_start()
                        .items_center()
                        .on_click(move |_, window, cx| {
                            let _ = w.update(cx, |this, cx| this.select_key(raw.clone(), window, cx));
                        })
                        .child(
                            div()
                                .flex_none()
                                .px_1()
                                .py(px(1.))
                                .rounded(px(ui::tokens::CONTROL_RADIUS))
                                .bg(badge_color.opacity(0.16))
                                .border_1()
                                .border_color(badge_color.opacity(0.4))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.foreground)
                                .child(badge_text),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(mono.clone())
                                .text_xs()
                                .child(item.key_display),
                        )
                        .when(ttl_text != "-", |this| {
                            this.child(
                                div()
                                    .flex_none()
                                    .font_family(mono.clone())
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(ttl_text),
                            )
                        })
                }))
                .into_any_element()
        };

        let weak_more = cx.entity().downgrade();
        let footer = h_flex()
            .h_8()
            .flex_none()
            .px_2p5()
            .border_t_1()
            .border_color(colors.border)
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(colors.muted_foreground)
            .child(trf(
                "已加载 {loaded} / {total}",
                &[
                    ("loaded", self.keys.len().to_string()),
                    ("total", self.total_keys.max(self.keys.len() as u64).to_string()),
                ],
            ))
            .when(self.cursor != 0, |this| {
                this.child(
                    Button::new("redis-load-more")
                        .ghost()
                        .xsmall()
                        .label(if self.loading_more {
                            tr("加载中…")
                        } else {
                            tr("加载更多")
                        })
                        .disabled(self.loading_more)
                        .on_click(move |_, _, cx| {
                            let _ = weak_more.update(cx, |this, cx| this.load_more_keys(cx));
                        }),
                )
            });

        v_flex()
            .w_full()
            .h_full()
            .min_h_0()
            .child(search_header)
            .child(list_body)
            .child(footer)
    }

    fn render_new_key_panel(
        &self,
        colors: ThemeColor,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let weak_type = cx.entity().downgrade();
        let selected_type = self.new_key_type;
        let type_picker = compact_select(
            "redis-new-key-type",
            selected_type.label(),
            false,
            Some(gpui_kit::rems(7.5)),
            cx,
        )
        .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for kind in NewRedisKeyType::ALL {
                let w = weak_type.clone();
                menu = menu.item(
                    PopupMenuItem::new(kind.label())
                        .checked(kind == selected_type)
                        .on_click(move |_, _, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.new_key_type = kind;
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        });

        let weak_cancel = cx.entity().downgrade();
        let weak_save = cx.entity().downgrade();

        v_flex()
            .flex_1()
            .h_full()
            .min_h_0()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("新建 Redis 键")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("redis-create-cancel")
                                    .ghost()
                                    .small()
                                    .label(tr("取消"))
                                    .on_click(move |_, _, cx| {
                                        let _ = weak_cancel.update(cx, |this, cx| {
                                            this.creating_key = false;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Button::new("redis-create-submit")
                                    .primary()
                                    .small()
                                    .label(tr("创建并保存"))
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = weak_save
                                            .update(cx, |this, cx| this.submit_new_key(window, cx));
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().w_16().text_xs().text_color(colors.muted_foreground).child(tr("键名")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(mono.clone())
                            .child(Input::new(&self.new_key_name).small()),
                    )
                    .child(type_picker)
                    .child(div().text_xs().text_color(colors.muted_foreground).child("TTL"))
                    .child(
                        div()
                            .w(px(88.))
                            .font_family(mono.clone())
                            .child(Input::new(&self.new_key_ttl).small()),
                    ),
            )
            .when(selected_type.needs_field(), |this| {
                this.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .w_16()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(if selected_type == NewRedisKeyType::Zset {
                                    "Score"
                                } else {
                                    "Field"
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(mono.clone())
                                .child(Input::new(&self.new_key_field).small()),
                        ),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_1p5()
                    .child(div().text_xs().text_color(colors.muted_foreground).child(tr("键值内容")))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .rounded(px(ui::tokens::CONTROL_RADIUS))
                            .border_1()
                            .border_color(colors.border)
                            .bg(crate::theme::editor_plane())
                            .overflow_hidden()
                            .child(
                                Editor::new(&self.new_key_value)
                                    .appearance(false)
                                    .bordered(false)
                                    .h(gpui_kit::relative(1.))
                                    .font_family(mono),
                            ),
                    ),
            )
    }

    fn render_detail_header(
        &self,
        value: &RedisValue,
        colors: ThemeColor,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let w_copy = weak.clone();
        let w_rename = weak.clone();
        let w_rename_ok = weak.clone();
        let w_rename_cancel = weak.clone();
        let w_refresh = weak.clone();
        let w_del = weak.clone();
        let w_del_yes = weak.clone();
        let w_del_no = weak.clone();
        let w_ttl = weak.clone();
        let w_persist = weak.clone();

        let key_display = value.key_display.clone();
        let key_raw = value.key_raw.clone();
        let badge_color = type_accent_color(&value.redis_type, colors);
        let ttl_label = format_ttl(value.ttl);

        v_flex()
            .flex_none()
            .px_4()
            .py_2p5()
            .gap_2()
            .border_b_1()
            .border_color(colors.border)
            .bg(crate::theme::raised())
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .min_w_0()
                    .child(status_tag(value.redis_type.to_uppercase(), badge_color, colors))
                    .child(if self.renaming {
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.rename_input).small()),
                            )
                            .child(
                                Button::new("redis-rename-save")
                                    .primary()
                                    .small()
                                    .label(tr("确认"))
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_rename_ok.update(cx, |this, cx| {
                                            this.submit_rename(window, cx)
                                        });
                                    }),
                            )
                            .child(
                                Button::new("redis-rename-cancel")
                                    .ghost()
                                    .small()
                                    .label(tr("取消"))
                                    .on_click(move |_, _, cx| {
                                        let _ = w_rename_cancel.update(cx, |this, cx| {
                                            this.renaming = false;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(key_display.clone())
                            .into_any_element()
                    })
                    .when(!self.renaming, |this| {
                        this.child(
                            Button::new("redis-copy-key")
                                .ghost()
                                .small()
                                .label(tr("复制键名"))
                                .on_click(move |_, _, cx| {
                                    let _ = w_copy.update(cx, |this, cx| {
                                        this.copy_text(key_display.clone(), cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("redis-rename-btn")
                                .ghost()
                                .small()
                                .label(tr("重命名"))
                                .on_click(move |_, window, cx| {
                                    let _ = w_rename.update(cx, |this, cx| {
                                        this.renaming = true;
                                        this.rename_input.update(cx, |s, cx| s.focus(window, cx));
                                        cx.notify();
                                    });
                                }),
                        )
                    })
                    .child(
                        Button::new("redis-key-refresh")
                            .ghost()
                            .small()
                            .label(tr("刷新"))
                            .on_click(move |_, window, cx| {
                                let _ = w_refresh.update(cx, |this, cx| {
                                    this.load_selected_key_value(&key_raw, window, cx)
                                });
                            }),
                    )
                    .child(if self.confirm_delete_key {
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("redis-delete-confirm")
                                    .danger()
                                    .small()
                                    .label(tr("确认删除"))
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_del_yes.update(cx, |this, cx| {
                                            this.delete_selected_key(window, cx)
                                        });
                                    }),
                            )
                            .child(
                                Button::new("redis-delete-cancel")
                                    .ghost()
                                    .small()
                                    .label(tr("取消"))
                                    .on_click(move |_, _, cx| {
                                        let _ = w_del_no.update(cx, |this, cx| {
                                            this.confirm_delete_key = false;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .into_any_element()
                    } else {
                        Button::new("redis-delete-key")
                            .ghost()
                            .small()
                            .label(tr("删除"))
                            .on_click(move |_, _, cx| {
                                let _ = w_del.update(cx, |this, cx| {
                                    this.confirm_delete_key = true;
                                    cx.notify();
                                });
                            })
                            .into_any_element()
                    }),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .child(div().text_color(colors.muted_foreground).child("TTL (s)"))
                    .child(
                        div()
                            .w(px(96.))
                            .font_family(mono.clone())
                            .child(Input::new(&self.ttl_input).small()),
                    )
                    .child(
                        Button::new("redis-save-ttl")
                            .outline()
                            .xsmall()
                            .label(tr("设置 TTL"))
                            .disabled(self.saving)
                            .on_click(move |_, window, cx| {
                                let _ = w_ttl.update(cx, |this, cx| {
                                    this.save_ttl(None, window, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new("redis-persist-ttl")
                            .ghost()
                            .xsmall()
                            .label(tr("永不过期"))
                            .disabled(self.saving)
                            .on_click(move |_, window, cx| {
                                let _ = w_persist.update(cx, |this, cx| {
                                    this.save_ttl(Some(-1), window, cx)
                                });
                            }),
                    )
                    .child(
                        div()
                            .font_family(mono)
                            .text_color(colors.muted_foreground)
                            .child(ttl_label),
                    ),
            )
    }

    fn render_collection_row(
        id: impl Into<SharedString>,
        lead: gpui_kit::AnyElement,
        content: String,
        trailing: Option<gpui_kit::AnyElement>,
        mono: SharedString,
        colors: ThemeColor,
        on_copy: impl Fn(&mut Window, &mut App) + 'static,
        on_delete: impl Fn(&mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let base_id: SharedString = id.into();
        let copy_id = SharedString::from(format!("{base_id}-copy"));
        let del_id = SharedString::from(format!("{base_id}-del"));
        h_flex()
            .w_full()
            .px_3()
            .py_1p5()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(colors.border.opacity(0.6))
            .child(lead)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(mono)
                    .text_xs()
                    .child(content),
            )
            .when_some(trailing, |this, extra| this.child(extra))
            .child(
                Button::new(copy_id)
                    .ghost()
                    .xsmall()
                    .label(tr("复制"))
                    .on_click(move |_, window, cx| on_copy(window, cx)),
            )
            .child(
                Button::new(del_id)
                    .ghost()
                    .xsmall()
                    .label(tr("删除"))
                    .on_click(move |_, window, cx| on_delete(window, cx)),
            )
    }

    fn render_value_body(
        &self,
        value: &RedisValue,
        colors: ThemeColor,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let weak = cx.entity().downgrade();
        match &value.data {
            RedisValueData::String {
                total_bytes,
                truncated,
                content,
            } => {
                let (_, is_bin) = decode_blob(content);
                let byte_count = total_bytes.unwrap_or_else(|| content.raw_base64.len() as u64);
                let w_fmt = weak.clone();
                let w_copy = weak.clone();
                let w_save = weak.clone();

                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        h_flex()
                            .h_9()
                            .flex_none()
                            .px_4()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border)
                            .text_xs()
                            .child(status_tag(
                                if is_bin { "Binary" } else { "UTF-8" },
                                colors.muted_foreground,
                                colors,
                            ))
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_color(colors.muted_foreground)
                                    .child(format!("{byte_count} bytes")),
                            )
                            .when(*truncated, |this| {
                                this.child(status_tag(
                                    tr("仅显示前 256 KB 预览"),
                                    colors.warning,
                                    colors,
                                ))
                            })
                            .child(div().flex_1())
                            .child(
                                Button::new("redis-str-format")
                                    .ghost()
                                    .small()
                                    .label(tr("格式化 JSON"))
                                    .on_click(move |_, window, cx| {
                                        let _ = w_fmt.update(cx, |this, cx| {
                                            this.format_json_editor(window, cx)
                                        });
                                    }),
                            )
                            .child(
                                Button::new("redis-str-copy")
                                    .ghost()
                                    .small()
                                    .label(tr("复制值"))
                                    .on_click(move |_, _, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            let text = this.string_editor.read(cx).value().to_string();
                                            this.copy_text(text, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("redis-str-save")
                                    .primary()
                                    .small()
                                    .label(tr("保存"))
                                    .disabled(self.saving || *truncated)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_save.update(cx, |this, cx| {
                                            this.save_string_or_json(false, window, cx)
                                        });
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .p_2()
                            .bg(crate::theme::editor_plane())
                            .child(
                                Editor::new(&self.string_editor)
                                    .appearance(false)
                                    .bordered(false)
                                    .h(gpui_kit::relative(1.))
                                    .font_family(mono),
                            ),
                    )
                    .into_any_element()
            }
            RedisValueData::Json { .. } => {
                let w_fmt = weak.clone();
                let w_copy = weak.clone();
                let w_save = weak.clone();

                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        h_flex()
                            .h_9()
                            .flex_none()
                            .px_4()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border)
                            .child(status_tag("RedisJSON", colors.blue, colors))
                            .child(div().flex_1())
                            .child(
                                Button::new("redis-json-format")
                                    .ghost()
                                    .small()
                                    .label(tr("格式化 JSON"))
                                    .on_click(move |_, window, cx| {
                                        let _ = w_fmt.update(cx, |this, cx| {
                                            this.format_json_editor(window, cx)
                                        });
                                    }),
                            )
                            .child(
                                Button::new("redis-json-copy")
                                    .ghost()
                                    .small()
                                    .label(tr("复制值"))
                                    .on_click(move |_, _, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            let text = this.string_editor.read(cx).value().to_string();
                                            this.copy_text(text, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("redis-json-save")
                                    .primary()
                                    .small()
                                    .label(tr("保存"))
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_save.update(cx, |this, cx| {
                                            this.save_string_or_json(true, window, cx)
                                        });
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .p_2()
                            .bg(crate::theme::editor_plane())
                            .child(
                                Editor::new(&self.string_editor)
                                    .appearance(false)
                                    .bordered(false)
                                    .h(gpui_kit::relative(1.))
                                    .font_family(mono),
                            ),
                    )
                    .into_any_element()
            }
            RedisValueData::Hash { items, total, .. } => {
                let w_add = weak.clone();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        h_flex()
                            .flex_none()
                            .px_4()
                            .py_2()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border)
                            .child(
                                div()
                                    .w(px(180.))
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.item_field_input).small()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.item_value_input).small()),
                            )
                            .child(
                                Button::new("redis-hash-add")
                                    .outline()
                                    .small()
                                    .label(tr("添加/更新"))
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_add.update(cx, |this, cx| {
                                            let field = this.item_field_input.read(cx).value().to_string();
                                            let val = this.item_value_input.read(cx).value().to_string();
                                            if field.is_empty() {
                                                this.error = Some(tr("请输入字段名").to_string());
                                                cx.notify();
                                                return;
                                            }
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::hash_set(
                                                        conn_id, db, key_raw, field, val, None,
                                                    )
                                                },
                                                tr("已更新 Hash 字段"),
                                                window,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(trf("共 {n} 项", &[("n", total.to_string())])),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("redis-hash-rows")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(items.iter().enumerate().map(|(idx, item)| {
                                let (field_text, _) = decode_blob(&item.field);
                                let (val_text, _) = decode_blob(&item.value);
                                let copy_val = val_text.clone();
                                let del_field = field_text.clone();
                                let w_copy = weak.clone();
                                let w_del = weak.clone();
                                let ttl_tag = item.field_ttl.map(|t| {
                                    status_tag(format!("TTL {}", format_ttl(t)), colors.muted_foreground, colors)
                                });
                                Self::render_collection_row(
                                    format!("redis-hash-{idx}"),
                                    div()
                                        .w(px(180.))
                                        .flex_none()
                                        .truncate()
                                        .font_family(mono.clone())
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(field_text)
                                        .into_any_element(),
                                    val_text,
                                    ttl_tag,
                                    mono.clone(),
                                    colors,
                                    move |_, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            this.copy_text(copy_val.clone(), cx)
                                        });
                                    },
                                    move |window, cx| {
                                        let field = del_field.clone();
                                        let _ = w_del.update(cx, |this, cx| {
                                            let f = field.clone();
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::hash_del(conn_id, db, key_raw, f)
                                                },
                                                tr("已删除 Hash 字段"),
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                )
                            })),
                    )
                    .into_any_element()
            }
            RedisValueData::List { items, total, .. } => {
                let w_lpush = weak.clone();
                let w_rpush = weak.clone();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        h_flex()
                            .flex_none()
                            .px_4()
                            .py_2()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.item_value_input).small()),
                            )
                            .child(
                                Button::new("redis-list-lpush")
                                    .outline()
                                    .small()
                                    .label("LPUSH")
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_lpush.update(cx, |this, cx| {
                                            let val = this.item_value_input.read(cx).value().to_string();
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::list_push(
                                                        conn_id,
                                                        db,
                                                        key_raw,
                                                        val,
                                                        ListPushSide::Left,
                                                        None,
                                                    )
                                                },
                                                tr("已插入列表头部"),
                                                window,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                Button::new("redis-list-rpush")
                                    .outline()
                                    .small()
                                    .label("RPUSH")
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_rpush.update(cx, |this, cx| {
                                            let val = this.item_value_input.read(cx).value().to_string();
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::list_push(
                                                        conn_id,
                                                        db,
                                                        key_raw,
                                                        val,
                                                        ListPushSide::Right,
                                                        None,
                                                    )
                                                },
                                                tr("已追加列表尾部"),
                                                window,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(trf("共 {n} 项", &[("n", total.to_string())])),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("redis-list-rows")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(items.iter().map(|item| {
                                let (val_text, _) = decode_blob(&item.value);
                                let copy_val = val_text.clone();
                                let idx = item.index;
                                let w_copy = weak.clone();
                                let w_del = weak.clone();
                                Self::render_collection_row(
                                    format!("redis-list-{idx}"),
                                    div()
                                        .w_12()
                                        .flex_none()
                                        .font_family(mono.clone())
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child(format!("#{idx}"))
                                        .into_any_element(),
                                    val_text,
                                    None,
                                    mono.clone(),
                                    colors,
                                    move |_, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            this.copy_text(copy_val.clone(), cx)
                                        });
                                    },
                                    move |window, cx| {
                                        let _ = w_del.update(cx, |this, cx| {
                                            let index_i64 = idx as i64;
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::list_remove(
                                                        conn_id, db, key_raw, index_i64,
                                                    )
                                                },
                                                tr("已移除列表元素"),
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                )
                            })),
                    )
                    .into_any_element()
            }
            RedisValueData::Set { items, total, .. } => {
                let w_add = weak.clone();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        h_flex()
                            .flex_none()
                            .px_4()
                            .py_2()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.item_value_input).small()),
                            )
                            .child(
                                Button::new("redis-set-add")
                                    .outline()
                                    .small()
                                    .label("SADD")
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_add.update(cx, |this, cx| {
                                            let member = this.item_value_input.read(cx).value().to_string();
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::set_add(
                                                        conn_id, db, key_raw, member, None,
                                                    )
                                                },
                                                tr("已添加成员"),
                                                window,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(trf("共 {n} 项", &[("n", total.to_string())])),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("redis-set-rows")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(items.iter().enumerate().map(|(idx, item)| {
                                let (member_text, _) = decode_blob(&item.member);
                                let copy_val = member_text.clone();
                                let del_member = member_text.clone();
                                let w_copy = weak.clone();
                                let w_del = weak.clone();
                                Self::render_collection_row(
                                    format!("redis-set-{idx}"),
                                    div()
                                        .w_8()
                                        .flex_none()
                                        .font_family(mono.clone())
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child(format!("{idx}"))
                                        .into_any_element(),
                                    member_text,
                                    None,
                                    mono.clone(),
                                    colors,
                                    move |_, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            this.copy_text(copy_val.clone(), cx)
                                        });
                                    },
                                    move |window, cx| {
                                        let m = del_member.clone();
                                        let _ = w_del.update(cx, |this, cx| {
                                            let member = m.clone();
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::set_remove(
                                                        conn_id, db, key_raw, member,
                                                    )
                                                },
                                                tr("已移除成员"),
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                )
                            })),
                    )
                    .into_any_element()
            }
            RedisValueData::Zset { items, total, .. } => {
                let w_add = weak.clone();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        h_flex()
                            .flex_none()
                            .px_4()
                            .py_2()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border)
                            .child(
                                div()
                                    .w(px(120.))
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.item_field_input).small()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.item_value_input).small()),
                            )
                            .child(
                                Button::new("redis-zset-add")
                                    .outline()
                                    .small()
                                    .label("ZADD")
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_add.update(cx, |this, cx| {
                                            let score_raw = this.item_field_input.read(cx).value().to_string();
                                            let Ok(score) = score_raw.trim().parse::<f64>() else {
                                                this.error = Some(tr("分值必须为数字").to_string());
                                                cx.notify();
                                                return;
                                            };
                                            let member = this.item_value_input.read(cx).value().to_string();
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::zadd(
                                                        conn_id, db, key_raw, member, score, None,
                                                    )
                                                },
                                                tr("已添加有序集合成员"),
                                                window,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(trf("共 {n} 项", &[("n", total.to_string())])),
                            ),
                    )
                    .child(
                        v_flex()
                            .id("redis-zset-rows")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(items.iter().enumerate().map(|(idx, item)| {
                                let (member_text, _) = decode_blob(&item.member);
                                let copy_val = member_text.clone();
                                let del_member = member_text.clone();
                                let w_copy = weak.clone();
                                let w_del = weak.clone();
                                Self::render_collection_row(
                                    format!("redis-zset-{idx}"),
                                    status_tag(item.score.clone(), colors.warning, colors),
                                    member_text,
                                    None,
                                    mono.clone(),
                                    colors,
                                    move |_, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            this.copy_text(copy_val.clone(), cx)
                                        });
                                    },
                                    move |window, cx| {
                                        let m = del_member.clone();
                                        let _ = w_del.update(cx, |this, cx| {
                                            let member = m.clone();
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::zrem(
                                                        conn_id, db, key_raw, member,
                                                    )
                                                },
                                                tr("已移除有序集合成员"),
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                )
                            })),
                    )
                    .into_any_element()
            }
            RedisValueData::Stream { entries, total, .. } => {
                let w_add = weak.clone();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        h_flex()
                            .flex_none()
                            .px_4()
                            .py_2()
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(colors.border)
                            .child(
                                div()
                                    .w(px(160.))
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.item_field_input).small()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.item_value_input).small()),
                            )
                            .child(
                                Button::new("redis-stream-add")
                                    .outline()
                                    .small()
                                    .label("XADD *")
                                    .disabled(self.saving)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_add.update(cx, |this, cx| {
                                            let field = this.item_field_input.read(cx).value().to_string();
                                            let val = this.item_value_input.read(cx).value().to_string();
                                            if field.is_empty() {
                                                this.error = Some(tr("请输入字段名").to_string());
                                                cx.notify();
                                                return;
                                            }
                                            this.mutate_collection_item(
                                                move |conn_id, db, key_raw| {
                                                    redis_backend::stream_add(
                                                        conn_id,
                                                        db,
                                                        key_raw,
                                                        "*".to_string(),
                                                        vec![(field, val)],
                                                        None,
                                                    )
                                                },
                                                tr("已追加 Stream 消息"),
                                                window,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .when_some(*total, |this, count| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child(trf("共 {n} 项", &[("n", count.to_string())])),
                                )
                            }),
                    )
                    .child(
                        v_flex()
                            .id("redis-stream-rows")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(entries.iter().map(|entry| {
                                v_flex()
                                    .w_full()
                                    .px_4()
                                    .py_2()
                                    .gap_1()
                                    .border_b_1()
                                    .border_color(colors.border.opacity(0.6))
                                    .child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(colors.blue)
                                            .child(entry.id.clone()),
                                    )
                                    .child(
                                        h_flex()
                                            .flex_wrap()
                                            .gap_2()
                                            .children(entry.fields.iter().map(|f| {
                                                div()
                                                    .px_2()
                                                    .py(px(2.))
                                                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                                                    .bg(crate::theme::raised())
                                                    .border_1()
                                                    .border_color(colors.border)
                                                    .font_family(mono.clone())
                                                    .text_xs()
                                                    .child(format!("{} = {}", f.field, f.value))
                                            })),
                                    )
                            })),
                    )
                    .into_any_element()
            }
            RedisValueData::Bitmap {
                content,
                total_bytes,
                set_bits,
                ..
            } => {
                let (preview, _) = decode_blob(content);
                v_flex()
                    .p_4()
                    .gap_2()
                    .text_xs()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(status_tag(
                                format!("Bytes: {}", total_bytes.unwrap_or(0)),
                                colors.blue,
                                colors,
                            ))
                            .when_some(*set_bits, |this, bits| {
                                this.child(status_tag(
                                    format!("BITCOUNT: {bits}"),
                                    colors.success,
                                    colors,
                                ))
                            }),
                    )
                    .child(div().font_family(mono).child(preview))
                    .into_any_element()
            }
            RedisValueData::HyperLogLog { count } => v_flex()
                .p_4()
                .gap_2()
                .text_xs()
                .child(status_tag(
                    format!("PFCOUNT: {}", count.map(|c| c.to_string()).unwrap_or_else(|| "-".into())),
                    colors.info,
                    colors,
                ))
                .into_any_element(),
            RedisValueData::Unknown { redis_type } => v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(trf("暂不支持直接编辑此 Redis 类型: {kind}", &[("kind", redis_type.clone())]))
                .into_any_element(),
        }
    }

    fn render_browser_workspace(
        &self,
        colors: ThemeColor,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let left_pane = self.render_key_list_pane(colors, mono.clone(), cx);
        let right_pane = if self.creating_key {
            self.render_new_key_panel(colors, mono.clone(), cx)
                .into_any_element()
        } else if self.loading_value {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(Spinner::new().with_size(gpui_kit::component::Size::Small))
                .child(tr("正在读取键值…"))
                .into_any_element()
        } else if let Some(value) = &self.selected_value {
            v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(self.render_detail_header(value, colors, mono.clone(), cx))
                .child(self.render_value_body(value, colors, mono, cx))
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_1()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.foreground)
                        .child(tr("选择一个键查看详情")),
                )
                .child(tr("点击左侧列表中的键名，或点击「新建键」添加数据"))
                .into_any_element()
        };

        div().flex_1().min_h_0().w_full().child(
            gpui_kit::component::h_resizable("redis-browser-split")
                .child(
                    resizable_panel()
                        .size(px(300.))
                        .size_range(px(220.)..px(520.))
                        .fixed()
                        .child(left_pane),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .min_h_0()
                        .child(right_pane)
                        .into_any_element(),
                ),
        )
    }

    fn render_console_workspace(
        &self,
        colors: ThemeColor,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let weak_confirm = cx.entity().downgrade();
        let weak_cancel = cx.entity().downgrade();
        let weak_run = cx.entity().downgrade();
        let weak_clear = cx.entity().downgrade();

        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                v_flex()
                    .id("redis-console-log")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(crate::theme::editor_plane())
                    .p_3()
                    .gap_2p5()
                    .when(self.console_entries.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(tr("输入任意 Redis 命令执行，例如 PING、INFO server、GET key")),
                        )
                    })
                    .children(self.console_entries.iter().map(|entry| {
                        v_flex()
                            .gap_1()
                            .pb_2()
                            .border_b_1()
                            .border_color(colors.border.opacity(0.4))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .font_family(mono.clone())
                                    .text_xs()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(colors.blue)
                                            .child(format!("db{}>", entry.db)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(entry.command.clone()),
                                    )
                                    .when_some(entry.safety.clone(), |this, safety| match safety {
                                        RedisCommandSafety::Write => this.child(status_tag("WRITE", colors.warning, colors)),
                                        RedisCommandSafety::Confirm => this.child(status_tag("CONFIRM", colors.warning, colors)),
                                        RedisCommandSafety::Blocked => this.child(status_tag("BLOCKED", colors.danger, colors)),
                                        RedisCommandSafety::Allowed => this,
                                    })
                                    .child(
                                        div()
                                            .text_color(colors.muted_foreground)
                                            .child(format!("{} ms", entry.elapsed_ms)),
                                    ),
                            )
                            .child(
                                div()
                                    .pl_4()
                                    .font_family(mono.clone())
                                    .text_xs()
                                    .text_color(if entry.is_error {
                                        colors.danger
                                    } else {
                                        colors.foreground
                                    })
                                    .child(entry.output.clone()),
                            )
                    })),
            )
            .when_some(self.pending_confirm_command.clone(), |this, pending| {
                this.child(
                    h_flex()
                        .px_3()
                        .py_2()
                        .gap_2()
                        .items_center()
                        .border_t_1()
                        .border_color(colors.warning.opacity(0.45))
                        .bg(colors.warning.opacity(0.12))
                        .text_xs()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(trf("确认执行高风险命令「{cmd}」？", &[("cmd", pending)])),
                        )
                        .child(
                            Button::new("redis-cmd-confirm")
                                .danger()
                                .small()
                                .label(tr("确认执行"))
                                .on_click(move |_, window, cx| {
                                    let _ = weak_confirm.update(cx, |this, cx| {
                                        this.run_console_input(true, window, cx)
                                    });
                                }),
                        )
                        .child(
                            Button::new("redis-cmd-cancel")
                                .ghost()
                                .small()
                                .label(tr("取消"))
                                .on_click(move |_, _, cx| {
                                    let _ = weak_cancel.update(cx, |this, cx| {
                                        this.pending_confirm_command = None;
                                        cx.notify();
                                    });
                                }),
                        ),
                )
            })
            .child(
                h_flex()
                    .h_10()
                    .flex_none()
                    .px_3()
                    .gap_2()
                    .items_center()
                    .border_t_1()
                    .border_color(colors.border)
                    .child(status_tag(format!("db{}>", self.db), colors.blue, colors))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(mono)
                            .child(Input::new(&self.console_input).small()),
                    )
                    .child(
                        Button::new("redis-cmd-run")
                            .primary()
                            .small()
                            .label(if self.running_command {
                                tr("执行中…")
                            } else {
                                tr("执行")
                            })
                            .disabled(self.running_command)
                            .on_click(move |_, window, cx| {
                                let _ = weak_run.update(cx, |this, cx| {
                                    this.run_console_input(false, window, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new("redis-cmd-clear")
                            .ghost()
                            .small()
                            .label(tr("清空输出"))
                            .on_click(move |_, _, cx| {
                                let _ = weak_clear.update(cx, |this, cx| {
                                    this.console_entries.clear();
                                    cx.notify();
                                });
                            }),
                    ),
            )
    }
}

impl Render for RedisBrowserView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).data_family.clone();

        v_flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .bg(crate::theme::grid_surface(cx))
            .child(self.render_toolbar(colors, cx))
            .when(self.error.is_some() || self.notice.is_some(), |this| {
                let is_err = self.error.is_some();
                let message = self
                    .error
                    .clone()
                    .or_else(|| self.notice.clone())
                    .unwrap_or_default();
                let banner_color = if is_err { colors.danger } else { colors.blue };
                let weak_close = cx.entity().downgrade();
                this.child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(banner_color.opacity(0.4))
                        .bg(banner_color.opacity(0.1))
                        .text_xs()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(if is_err { colors.danger } else { colors.foreground })
                                .child(message),
                        )
                        .child(
                            Button::new("redis-dismiss-banner")
                                .ghost()
                                .xsmall()
                                .icon(
                                    Icon::new(AssetIcon::X)
                                        .with_size(px(12.))
                                        .text_color(colors.muted_foreground),
                                )
                                .on_click(move |_, _, cx| {
                                    let _ = weak_close.update(cx, |this, cx| {
                                        this.error = None;
                                        this.notice = None;
                                        cx.notify();
                                    });
                                }),
                        ),
                )
            })
            .child(match self.mode {
                RedisViewMode::Browser => self
                    .render_browser_workspace(colors, mono, cx)
                    .into_any_element(),
                RedisViewMode::Console => self
                    .render_console_workspace(colors, mono, cx)
                    .into_any_element(),
            })
    }
}

impl Omdb {
    pub(crate) fn apply_redis_databases(
        &mut self,
        connection_id: &str,
        databases: Vec<String>,
        counts: Vec<(String, Option<u64>)>,
        cx: &mut Context<Self>,
    ) {
        self.databases.insert(connection_id.to_string(), databases);
        for (db_name, count) in counts {
            let key = format!("{connection_id}|{db_name}");
            let has_keys = db_name == "db0" || count.map(|c| c > 0).unwrap_or(true);
            self.database_has_tables.insert(key.clone(), has_keys);
            self.redis_db_key_counts.insert(key, count);
        }
        cx.notify();
    }

    pub(crate) fn open_redis_tab(
        &mut self,
        connection_id: &str,
        db: u32,
        initial_console: bool,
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
        let db_name = format!("db{db}");
        let key = format!("redis:{connection_id}:{db_name}");
        let databases: Vec<RedisDatabaseInfo> = self
            .databases
            .get(connection_id)
            .cloned()
            .unwrap_or_else(|| vec![db_name.clone()])
            .into_iter()
            .map(|name| {
                let idx = redis_backend::parse_redis_db_index(&name);
                let keys = self
                    .redis_db_key_counts
                    .get(&format!("{connection_id}|{name}"))
                    .copied()
                    .flatten();
                RedisDatabaseInfo { db: idx, keys }
            })
            .collect();

        self.save_active_query_result();
        self.save_active_table_result();
        let tab_index = if let Some(index) = self.tabs.iter().position(|tab| tab.key == key) {
            if let Some(view) = self.redis_tabs.get(&key) {
                view.update(cx, |v, cx| {
                    if initial_console {
                        v.set_mode(true, cx);
                    }
                });
            }
            index
        } else {
            let main_weak = cx.entity().downgrade();
            let conn_id_owned = connection_id.to_string();
            let conn_name_owned = connection.name.clone();
            let view = cx.new(|cx| {
                RedisBrowserView::new(
                    main_weak,
                    conn_id_owned,
                    conn_name_owned,
                    db,
                    databases,
                    initial_console,
                    window,
                    cx,
                )
            });
            self.redis_tabs.insert(key.clone(), view);
            self.tabs.push(Tab {
                kind: TabKind::Redis,
                key,
                title: format!("{} · {}", connection.name, db_name),
                connection_id: connection_id.to_string(),
                database: db_name,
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

    pub(crate) fn redis_pane(&self, tab: &Tab, _cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        match self.redis_tabs.get(&tab.key) {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        }
    }

    pub(crate) fn confirm_flush_redis_db(
        &mut self,
        connection_id: &str,
        db: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let conn_name = self
            .connections
            .iter()
            .find(|c| c.id == connection_id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| connection_id.to_string());
        self.confirm_dialog = Some(ConfirmDialog {
            title: trf(
                "清空 {name} 的 db{db}？",
                &[("name", conn_name), ("db", db.to_string())],
            ),
            message: tr("FLUSHDB 将永久删除当前逻辑库中的所有键。").to_string(),
            confirm_label: tr("清空").to_string(),
            action: ConfirmAction::FlushRedisDb(connection_id.to_string(), db),
        });
        self.open_confirm_dialog(window, cx);
        cx.notify();
    }

    pub(crate) fn flush_redis_db(
        &mut self,
        connection_id: &str,
        db: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let conn_id = connection_id.to_string();
        let refresh_conn = conn_id.clone();
        let task = crate::api::spawn(cx, move || redis_backend::flush_db(conn_id, db));
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                match result {
                    Ok(()) => {
                        let tab_key = format!("redis:{refresh_conn}:db{db}");
                        if let Some(view) = this.redis_tabs.get(&tab_key).cloned() {
                            view.update(cx, |v, cx| {
                                v.selected_key_raw = None;
                                v.selected_value = None;
                                v.reload_databases(cx);
                                v.reload_keys(window, cx);
                            });
                        } else {
                            this.refresh_redis_connection(&refresh_conn, cx);
                        }
                        this.show_notice(
                            &trf("已清空 db{db}", &[("db", db.to_string())]),
                            cx,
                        );
                    }
                    Err(err) => {
                        this.show_notice(
                            &trf("清空失败: {err}", &[("err", err)]),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn refresh_redis_connection(
        &mut self,
        connection_id: &str,
        cx: &mut Context<Self>,
    ) {
        let conn_id = connection_id.to_string();
        let apply_id = conn_id.clone();
        let task = crate::api::spawn(cx, move || fetch_databases_with_counts(&conn_id));
        crate::api::after(cx, task, move |this, cx, result| {
            match result {
                Ok((list, counts)) => {
                    this.apply_redis_databases(&apply_id, list, counts, cx);
                }
                Err(message) => {
                    this.error = Some(message.clone());
                    this.show_notice(
                        &trf("刷新失败: {message}", &[("message", message)]),
                        cx,
                    );
                }
            }
            cx.notify();
        });
    }
}
