//! Redis Key Browser and Command Console (`Redis`) main-window tab.
//!
//! Renders a split workspace over a single Redis logical database (`dbN`):
//! left key-space scanner (`SCAN` + type/pattern filtering), right value
//! inspector/editor (String, JSON, Hash, List, Set, ZSet, Stream) plus a
//! command console tab.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState, TabSize};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tab::{Tab as UiTab, TabBar};
use gpui_kit::component::{Disableable, FocusableExt as _, ThemeColor};
use gpui_kit::{Anchor, Subscription, WeakEntity};

use crate::redis_backend::{
    self, decode_blob, encode_key_raw, format_ttl, redis_console_command_policy, ListPushSide,
    RedisBulkAction, RedisBulkExecutionSummary, RedisBulkPreflight, RedisCommandSafety,
    RedisConsolePolicy, RedisDatabaseInfo, RedisKeyInfo, RedisKeyMetadata, RedisValue,
    RedisValueData,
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

/// One pending key mutation that must be confirmed because the selected
/// Redis logical database is marked production. The payload is snapshotted at
/// click time so the confirmed action matches what the user saw.
#[derive(Clone)]
enum RedisPendingMutation {
    CreateKey {
        key_raw: String,
        key_type: NewRedisKeyType,
        ttl: Option<i64>,
        field: String,
        value: String,
        score: f64,
    },
    SaveValue {
        key_raw: String,
        key_display: String,
        is_json: bool,
        text: String,
    },
    SetTtl {
        key_raw: String,
        key_display: String,
        ttl: i64,
    },
    Rename {
        old_raw: String,
        new_raw: String,
        old_display: String,
        new_name: String,
    },
    DeleteKey {
        key_raw: String,
        key_display: String,
    },
    Collection {
        key_raw: String,
        key_display: String,
        op: RedisCollectionOp,
    },
}

#[derive(Clone)]
enum RedisCollectionOp {
    HashSet { field: String, value: String },
    HashDel { field: String },
    ListPush { value: String, side: ListPushSide },
    ListRemove { index: i64 },
    SetAdd { member: String },
    SetRemove { member: String },
    Zadd { member: String, score: f64 },
    Zrem { member: String },
    StreamAdd { field: String, value: String },
}

impl RedisCollectionOp {
    fn label(&self) -> &'static str {
        match self {
            Self::HashSet { .. } => tr("更新 Hash 字段"),
            Self::HashDel { .. } => tr("删除 Hash 字段"),
            Self::ListPush { .. } => tr("写入列表元素"),
            Self::ListRemove { .. } => tr("移除列表元素"),
            Self::SetAdd { .. } => tr("添加集合成员"),
            Self::SetRemove { .. } => tr("移除集合成员"),
            Self::Zadd { .. } => tr("添加有序集合成员"),
            Self::Zrem { .. } => tr("移除有序集合成员"),
            Self::StreamAdd { .. } => tr("追加 Stream 消息"),
        }
    }

    fn success_notice(&self) -> &'static str {
        match self {
            Self::HashSet { .. } => tr("已更新 Hash 字段"),
            Self::HashDel { .. } => tr("已删除 Hash 字段"),
            Self::ListPush { .. } => tr("已写入列表元素"),
            Self::ListRemove { .. } => tr("已移除列表元素"),
            Self::SetAdd { .. } => tr("已添加成员"),
            Self::SetRemove { .. } => tr("已移除成员"),
            Self::Zadd { .. } => tr("已添加有序集合成员"),
            Self::Zrem { .. } => tr("已移除有序集合成员"),
            Self::StreamAdd { .. } => tr("已追加 Stream 消息"),
        }
    }
}

impl RedisPendingMutation {
    fn description(&self) -> String {
        match self {
            Self::CreateKey { key_raw, .. } => trf(
                "新建键「{key}」",
                &[("key", encode_key_display(key_raw))],
            ),
            Self::SaveValue { key_display, .. } => {
                trf("保存键「{key}」的值", &[("key", key_display.clone())])
            }
            Self::SetTtl { key_display, ttl, .. } => trf(
                "将键「{key}」的 TTL 设为 {ttl}",
                &[("key", key_display.clone()), ("ttl", ttl.to_string())],
            ),
            Self::Rename {
                old_display,
                new_name,
                ..
            } => trf(
                "将键「{old}」重命名为「{new}」",
                &[("old", old_display.clone()), ("new", new_name.clone())],
            ),
            Self::DeleteKey { key_display, .. } => {
                trf("删除键「{key}」", &[("key", key_display.clone())])
            }
            Self::Collection {
                key_display, op, ..
            } => trf(
                "{action}「{key}」",
                &[("action", op.label().to_string()), ("key", key_display.clone())],
            ),
        }
    }
}


// ---------------------------------------------------------------- sorting

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RedisKeySortField {
    Name,
    Type,
    Ttl,
}

impl RedisKeySortField {
    const ALL: [Self; 3] = [Self::Name, Self::Type, Self::Ttl];

    fn label(self) -> &'static str {
        match self {
            Self::Name => tr("名称"),
            Self::Type => tr("类型"),
            Self::Ttl => tr("TTL"),
        }
    }
}

fn ttl_sort_rank(ttl: i64) -> Option<(u8, i64)> {
    if ttl > 0 {
        Some((0, ttl))
    } else if ttl == -1 {
        Some((1, 0))
    } else {
        None
    }
}

fn compare_optional_rank(
    a: Option<(u8, i64)>,
    b: Option<(u8, i64)>,
    ascending: bool,
) -> std::cmp::Ordering {
    match (a, b) {
        (None, None) => std::cmp::Ordering::Equal,
        // Rows whose metadata has not arrived (or a missing key) stay last.
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(a), Some(b)) => {
            let ordering = a.cmp(&b);
            if ascending {
                ordering
            } else {
                ordering.reverse()
            }
        }
    }
}

/// Sort the loaded key rows by Name, Type, or TTL. Missing metadata (an empty
/// type or TTL -2) always sorts last, whichever direction is chosen.
pub(crate) fn sort_redis_keys(
    keys: &mut [RedisKeyInfo],
    field: RedisKeySortField,
    ascending: bool,
) {
    keys.sort_by(|a, b| {
        let name_ord = a
            .key_display
            .to_lowercase()
            .cmp(&b.key_display.to_lowercase())
            .then_with(|| a.key_raw.cmp(&b.key_raw));
        let ordering = match field {
            RedisKeySortField::Name => {
                if ascending {
                    name_ord
                } else {
                    name_ord.reverse()
                }
            }
            RedisKeySortField::Type => {
                let a_type = a.key_type.trim().to_ascii_lowercase();
                let b_type = b.key_type.trim().to_ascii_lowercase();
                let type_ord = match (a_type.is_empty(), b_type.is_empty()) {
                    (true, true) => std::cmp::Ordering::Equal,
                    (true, false) => std::cmp::Ordering::Greater,
                    (false, true) => std::cmp::Ordering::Less,
                    (false, false) => {
                        let ordering = a_type.cmp(&b_type);
                        if ascending {
                            ordering
                        } else {
                            ordering.reverse()
                        }
                    }
                };
                type_ord.then(name_ord)
            }
            RedisKeySortField::Ttl => {
                compare_optional_rank(ttl_sort_rank(a.ttl), ttl_sort_rank(b.ttl), ascending)
                    .then(name_ord)
            }
        };
        ordering
    });
}

// ------------------------------------------------------ visible-row metadata

/// Identifies the DB/pattern and scan generation a metadata batch belongs to.
/// A response whose guard no longer matches the view's current guard is
/// dropped instead of writing stale TTLs into a different DB or pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RedisMetadataGuard {
    epoch: u64,
    db: u32,
    pattern: String,
}

fn needs_key_metadata(key: &RedisKeyInfo) -> bool {
    key.key_type.trim().is_empty()
}

/// Apply one metadata batch only when its guard still matches. Returns whether
/// the response was accepted.
fn apply_metadata_if_current(
    keys: &mut [RedisKeyInfo],
    guard: &RedisMetadataGuard,
    current: &RedisMetadataGuard,
    metadata: &[RedisKeyMetadata],
) -> bool {
    if guard != current {
        return false;
    }
    let by_raw: HashMap<&str, &RedisKeyMetadata> = metadata
        .iter()
        .map(|item| (item.key_raw.as_str(), item))
        .collect();
    for key in keys.iter_mut() {
        if !needs_key_metadata(key) {
            continue;
        }
        if let Some(meta) = by_raw.get(key.key_raw.as_str()) {
            key.key_type = meta.key_type.clone();
            key.ttl = meta.ttl;
        }
    }
    true
}

// -------------------------------------------------------- bulk confirmation

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RedisBulkActionChoice {
    SetTtl,
    Persist,
    Delete,
}

impl RedisBulkActionChoice {
    const ALL: [Self; 3] = [Self::SetTtl, Self::Persist, Self::Delete];

    fn label(self) -> &'static str {
        match self {
            Self::SetTtl => tr("设置 TTL"),
            Self::Persist => tr("移除 TTL (PERSIST)"),
            Self::Delete => tr("删除匹配键 (DEL)"),
        }
    }

    fn description(self, ttl_seconds: Option<i64>) -> String {
        match self {
            Self::SetTtl => match ttl_seconds {
                Some(seconds) => trf(
                    "设置 TTL 为 {ttl} 秒 (EXPIRE)",
                    &[("ttl", seconds.to_string())],
                ),
                None => tr("设置 TTL（秒数无效）").to_string(),
            },
            Self::Persist => tr("移除过期时间 (PERSIST)").to_string(),
            Self::Delete => tr("删除匹配的键 (DEL)").to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RedisBulkBlock {
    ReadOnly,
    InvalidTtl,
    ProductionAckRequired,
    PreflightPending,
    PreflightCapExceeded,
    PreflightCancelled,
    PreflightFailed,
    NoMatches,
    AlreadyRunning,
    Finished,
}

fn parse_bulk_ttl_seconds(text: &str) -> Option<i64> {
    text.trim().parse::<i64>().ok().filter(|seconds| *seconds > 0)
}

/// The confirmation policy: read-only always blocks, Set TTL needs a positive
/// TTL, production requires an explicit acknowledgement, and only a Ready
/// preflight with at least one match may execute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RedisBulkConfirmation {
    pub(crate) action: RedisBulkActionChoice,
    pub(crate) ttl_seconds: Option<i64>,
    pub(crate) pattern: String,
    pub(crate) acknowledged: bool,
}

impl RedisBulkConfirmation {
    pub(crate) fn new(
        action: RedisBulkActionChoice,
        ttl_seconds: Option<i64>,
        pattern: String,
    ) -> Self {
        Self {
            action,
            ttl_seconds,
            pattern,
            acknowledged: false,
        }
    }

    /// Changing the action invalidates any production acknowledgement.
    pub(crate) fn set_action(&mut self, action: RedisBulkActionChoice) {
        if self.action != action {
            self.action = action;
            self.acknowledged = false;
        }
    }

    /// Changing the TTL changes exactly what will be written, so it also
    /// invalidates a production acknowledgement.
    pub(crate) fn set_ttl_seconds(&mut self, ttl_seconds: Option<i64>) {
        if self.ttl_seconds != ttl_seconds {
            self.ttl_seconds = ttl_seconds;
            self.acknowledged = false;
        }
    }

    /// Changing the pattern invalidates any production acknowledgement.
    pub(crate) fn set_pattern(&mut self, pattern: String) {
        if self.pattern != pattern {
            self.pattern = pattern;
            self.acknowledged = false;
        }
    }

    pub(crate) fn acknowledge(&mut self, acknowledged: bool) {
        self.acknowledged = acknowledged;
    }

    pub(crate) fn resolved_action(&self) -> Result<RedisBulkAction, RedisBulkBlock> {
        match self.action {
            RedisBulkActionChoice::SetTtl => self
                .ttl_seconds
                .filter(|seconds| *seconds > 0)
                .map(|seconds| RedisBulkAction::SetTtl { seconds })
                .ok_or(RedisBulkBlock::InvalidTtl),
            RedisBulkActionChoice::Persist => Ok(RedisBulkAction::Persist),
            RedisBulkActionChoice::Delete => Ok(RedisBulkAction::Delete),
        }
    }

    pub(crate) fn block_reason(
        &self,
        is_production: bool,
        read_only: bool,
        phase: &RedisBulkPhase,
    ) -> Option<RedisBulkBlock> {
        if read_only {
            return Some(RedisBulkBlock::ReadOnly);
        }
        if self.resolved_action().is_err() {
            return Some(RedisBulkBlock::InvalidTtl);
        }
        if is_production && !self.acknowledged {
            return Some(RedisBulkBlock::ProductionAckRequired);
        }
        match phase {
            RedisBulkPhase::Preflighting => Some(RedisBulkBlock::PreflightPending),
            RedisBulkPhase::CapExceeded { .. } => Some(RedisBulkBlock::PreflightCapExceeded),
            RedisBulkPhase::Cancelled { .. } => Some(RedisBulkBlock::PreflightCancelled),
            RedisBulkPhase::Failed { .. } => Some(RedisBulkBlock::PreflightFailed),
            RedisBulkPhase::Ready { count: 0 } => Some(RedisBulkBlock::NoMatches),
            RedisBulkPhase::Ready { .. } => None,
            RedisBulkPhase::Running { .. } => Some(RedisBulkBlock::AlreadyRunning),
            RedisBulkPhase::Completed { .. } => Some(RedisBulkBlock::Finished),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RedisBulkPhase {
    Preflighting,
    Ready { count: usize },
    CapExceeded { count: usize, limit: usize },
    Cancelled { scanned: usize },
    Failed { message: String },
    Running { processed: usize, total: usize },
    Completed { summary: RedisBulkExecutionSummary },
}

struct RedisBulkDialogState {
    generation: u64,
    connection_id: String,
    connection_name: String,
    db: u32,
    pattern: String,
    cluster: bool,
    is_production: bool,
    read_only: bool,
    confirmation: RedisBulkConfirmation,
    ttl_input: Entity<InputState>,
    ttl_text: String,
    phase: RedisBulkPhase,
    keys: Vec<String>,
    cancel_flag: Option<Arc<AtomicBool>>,
    cancel_requested: bool,
    _ttl_subscription: Subscription,
}

fn encode_key_display(key_raw: &str) -> String {
    match omdb_core::db::redis_driver::redis_key_raw_to_bytes(key_raw) {
        Ok(bytes) => omdb_core::db::redis_driver::redis_key_bytes_to_display(&bytes),
        Err(_) => key_raw.to_string(),
    }
}

fn first_command_token(command: &str) -> String {
    command
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase()
}

/// One step of console history navigation. `draft` carries the line that was
/// in the input before history browsing started.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConsoleHistoryStep {
    cursor: Option<usize>,
    draft: String,
    text: String,
}

/// Pure console Up/Down history navigation with draft preservation.
fn console_history_step(
    history: &[String],
    cursor: Option<usize>,
    draft: &str,
    current_input: &str,
    up: bool,
) -> Option<ConsoleHistoryStep> {
    if history.is_empty() {
        return None;
    }
    if up {
        match cursor {
            None => Some(ConsoleHistoryStep {
                cursor: Some(history.len() - 1),
                draft: current_input.to_string(),
                text: history[history.len() - 1].clone(),
            }),
            Some(0) => None,
            Some(index) => {
                let next = index.saturating_sub(1).min(history.len() - 1);
                Some(ConsoleHistoryStep {
                    cursor: Some(next),
                    draft: draft.to_string(),
                    text: history[next].clone(),
                })
            }
        }
    } else {
        match cursor {
            None => None,
            Some(index) if index + 1 < history.len() => Some(ConsoleHistoryStep {
                cursor: Some(index + 1),
                draft: draft.to_string(),
                text: history[index + 1].clone(),
            }),
            Some(_) => Some(ConsoleHistoryStep {
                cursor: None,
                draft: draft.to_string(),
                text: draft.to_string(),
            }),
        }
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
    connection: Connection,
    db: u32,
    databases: Vec<RedisDatabaseInfo>,

    mode: RedisViewMode,

    pattern_input: Entity<InputState>,
    pattern_text: String,
    type_filter: RedisTypeFilter,
    keys: Vec<RedisKeyInfo>,
    key_sort: RedisKeySortField,
    sort_ascending: bool,
    cursor: u64,
    total_keys: u64,
    loading_keys: bool,
    loading_more: bool,
    /// Bumped whenever a scan replaces the loaded page; stale scan replies are
    /// dropped instead of repopulating an older DB/pattern.
    scan_epoch: u64,
    /// Bumped whenever the metadata target (DB/pattern/scan) changes.
    metadata_epoch: u64,
    metadata_in_flight: HashSet<String>,
    metadata_in_flight_batches: usize,
    bulk_generation: u64,
    bulk_dialog: Option<RedisBulkDialogState>,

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
    console_history_draft: String,
    console_entries: Vec<ConsoleEntry>,
    pending_confirm_command: Option<String>,
    running_command: bool,

    /// Production confirmation for a pending key mutation, if any.
    pending_mutation: Option<RedisPendingMutation>,

    saving: bool,
    error: Option<String>,
    notice: Option<String>,
    _subscriptions: Vec<Subscription>,
}


fn bulk_detail_row(
    colors: ThemeColor,
    label: &'static str,
    value: String,
    mono: Option<SharedString>,
) -> gpui_kit::AnyElement {
    h_flex()
        .w_full()
        .items_start()
        .gap_2()
        .child(
            div()
                .w(px(76.))
                .flex_none()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(colors.foreground)
                .when_some(mono, |this, mono| this.font_family(mono))
                .child(value),
        )
        .into_any_element()
}

fn bulk_notice_row(colors: ThemeColor, text: String, danger: bool) -> gpui_kit::AnyElement {
    let tone = if danger { colors.danger } else { colors.warning };
    div()
        .w_full()
        .px_2()
        .py_1p5()
        .rounded(px(ui::tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(tone.opacity(0.4))
        .bg(tone.opacity(0.08))
        .text_xs()
        .line_height(px(18.))
        .text_color(if danger { colors.danger } else { colors.foreground })
        .child(text)
        .into_any_element()
}

impl RedisBrowserView {
    pub(crate) fn new(
        main_app: WeakEntity<Omdb>,
        connection_id: String,
        connection_name: String,
        connection: Connection,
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
                    // A confirmation is scoped to the pattern it was opened
                    // for; editing the pattern closes it and resets any
                    // production acknowledgement with it.
                    if this.bulk_dialog.is_some() {
                        let pattern = this.effective_pattern();
                        if let Some(dialog) = this.bulk_dialog.as_mut() {
                            dialog.confirmation.set_pattern(pattern);
                        }
                        this.close_bulk_dialog(cx);
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.pattern_text = state.read(cx).value().to_string();
                    this.reload_keys(window, cx);
                }
                _ => {}
            }
        });
        let console_sub = cx.subscribe_in(&console_input, window, |this, state, event: &InputEvent, window, cx| {
            match event {
                InputEvent::PressEnter { .. } => {
                    this.run_console_input(false, window, cx);
                }
                InputEvent::Change => {
                    // A value written by history navigation equals the entry
                    // the cursor points at; anything else is a manual edit and
                    // leaves history browsing.
                    let value = state.read(cx).value().to_string();
                    let matches_history = this
                        .console_history_cursor
                        .and_then(|index| this.console_history.get(index))
                        .is_some_and(|entry| *entry == value);
                    if !matches_history {
                        this.console_history_cursor = None;
                        this.console_history_draft.clear();
                    }
                }
                _ => {}
            }
        });

        let mut view = Self {
            main_app,
            connection_id,
            connection_name,
            connection,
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
            key_sort: RedisKeySortField::Name,
            sort_ascending: true,
            cursor: 0,
            total_keys: 0,
            loading_keys: false,
            loading_more: false,
            scan_epoch: 0,
            metadata_epoch: 0,
            metadata_in_flight: HashSet::new(),
            metadata_in_flight_batches: 0,
            bulk_generation: 0,
            bulk_dialog: None,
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
            console_history_draft: String::new(),
            console_entries: Vec::new(),
            pending_confirm_command: None,
            running_command: false,
            pending_mutation: None,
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
        self.reload_keys_inner(false, window, cx);
    }

    /// Reload the visible page even when a previous scan is still in flight.
    /// The older response is dropped by `scan_epoch`.
    fn force_reload_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload_keys_inner(true, window, cx);
    }

    fn reload_keys_inner(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading_keys && !force {
            return;
        }
        self.scan_epoch = self.scan_epoch.wrapping_add(1);
        let epoch = self.scan_epoch;
        self.metadata_epoch = self.metadata_epoch.wrapping_add(1);
        self.loading_keys = true;
        self.loading_more = false;
        self.error = None;
        cx.notify();

        let conn_id = self.connection_id.clone();
        let db = self.db;
        let pattern = self.effective_pattern();
        let task = cx.background_executor().spawn(async move {
            // Key names only: TYPE/TTL for the rows that end up on screen is
            // fetched lazily in bounded metadata batches afterwards.
            redis_backend::scan_keys_batch(
                conn_id,
                db,
                0,
                pattern,
                SCAN_BATCH_COUNT,
                SCAN_MAX_ITERATIONS,
                false,
            )
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                if this.scan_epoch != epoch {
                    return;
                }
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
                        this.request_missing_metadata(window, cx);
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

    fn load_more_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading_keys || self.loading_more || self.cursor == 0 {
            return;
        }
        self.loading_more = true;
        self.error = None;
        let epoch = self.scan_epoch;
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
                false,
            )
        });
        cx.spawn_in(window, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                if this.scan_epoch != epoch {
                    return;
                }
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
                        this.request_missing_metadata(window, cx);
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

    /// Lazily fetch TYPE/TTL for loaded rows that lack it, in bounded batches.
    /// In-flight key raws are deduplicated and at most
    /// `REDIS_METADATA_MAX_IN_FLIGHT` batches run concurrently. Every response
    /// is checked against the DB/pattern/epoch guard before it is applied.
    fn request_missing_metadata(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while self.metadata_in_flight_batches < redis_backend::REDIS_METADATA_MAX_IN_FLIGHT {
            let batch: Vec<String> = self
                .keys
                .iter()
                .filter(|key| {
                    needs_key_metadata(key) && !self.metadata_in_flight.contains(&key.key_raw)
                })
                .take(redis_backend::REDIS_METADATA_BATCH_SIZE)
                .map(|key| key.key_raw.clone())
                .collect();
            if batch.is_empty() {
                break;
            }
            for raw in &batch {
                self.metadata_in_flight.insert(raw.clone());
            }
            self.metadata_in_flight_batches += 1;
            let guard = RedisMetadataGuard {
                epoch: self.metadata_epoch,
                db: self.db,
                pattern: self.effective_pattern(),
            };
            let conn_id = self.connection_id.clone();
            let db = self.db;
            let batch_for_cleanup = batch.clone();
            let task = cx.background_executor().spawn(async move {
                redis_backend::key_metadata_batch(conn_id, db, batch)
            });
            cx.spawn_in(window, async move |weak, cx| {
                let result = task.await;
                let _ = weak.update_in(cx, |this, window, cx| {
                    this.metadata_in_flight_batches =
                        this.metadata_in_flight_batches.saturating_sub(1);
                    for raw in &batch_for_cleanup {
                        this.metadata_in_flight.remove(raw);
                    }
                    let current = RedisMetadataGuard {
                        epoch: this.metadata_epoch,
                        db: this.db,
                        pattern: this.effective_pattern(),
                    };
                    match result {
                        Ok(metadata) => {
                            apply_metadata_if_current(
                                &mut this.keys,
                                &guard,
                                &current,
                                &metadata,
                            );
                        }
                        Err(err) => {
                            if guard == current {
                                this.error.get_or_insert(err);
                            }
                        }
                    }
                    // Keep filling rows that still lack metadata for the
                    // current DB/pattern; stale responses simply free a slot.
                    this.request_missing_metadata(window, cx);
                    cx.notify();
                });
            })
            .detach();
        }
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
        self.pending_mutation = None;
        self.pending_confirm_command = None;
        // The confirmation is scoped to one logical DB; switching closes it.
        self.close_bulk_dialog(cx);
        self.reload_keys_inner(true, window, cx);
    }

    fn select_key(&mut self, key_raw: String, window: &mut Window, cx: &mut Context<Self>) {
        self.creating_key = false;
        self.renaming = false;
        self.confirm_delete_key = false;
        self.pending_mutation = None;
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
        self.force_reload_keys(window, cx);
    }

    // ---------------------------------------------------------- bulk actions

    /// Open the confirmation for a bulk pattern action. Read-only connections
    /// are refused here with the existing notice; the bridge functions refuse
    /// them again so the UI guard is not the only barrier.
    fn begin_bulk_action(
        &mut self,
        choice: RedisBulkActionChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(message) = redis_backend::bulk_write_rejection(self.is_read_only()) {
            self.error = Some(message.to_string());
            self.notice = None;
            self.bulk_dialog = None;
            cx.notify();
            return;
        }
        if let Some(previous) = self.bulk_dialog.as_ref() {
            if matches!(previous.phase, RedisBulkPhase::Running { .. }) {
                return;
            }
            if let Some(flag) = &previous.cancel_flag {
                flag.store(true, Ordering::SeqCst);
            }
        }
        self.bulk_generation = self.bulk_generation.wrapping_add(1);
        let generation = self.bulk_generation;
        let pattern = self.effective_pattern();
        let db = self.db;
        let connection_id = self.connection_id.clone();
        let connection_name = self.connection_name.clone();
        let cluster = redis_backend::connection_is_redis_cluster(&self.connection);
        let is_production = self.is_production_db();
        let read_only = self.is_read_only();

        let ttl_default = "3600";
        let ttl_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(tr("TTL 秒数"));
            state.set_value(ttl_default, window, cx);
            state
        });
        let ttl_text = ttl_default.to_string();
        let ttl_seconds = parse_bulk_ttl_seconds(&ttl_text);
        let ttl_subscription =
            cx.subscribe_in(&ttl_input, window, |this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = state.read(cx).value().to_string();
                    if let Some(dialog) = this.bulk_dialog.as_mut() {
                        dialog.ttl_text = text.clone();
                        dialog.confirmation.set_ttl_seconds(parse_bulk_ttl_seconds(&text));
                        cx.notify();
                    }
                }
            });

        let cancel = Arc::new(AtomicBool::new(false));
        let confirmation = RedisBulkConfirmation::new(choice, ttl_seconds, pattern.clone());
        self.bulk_dialog = Some(RedisBulkDialogState {
            generation,
            connection_id: connection_id.clone(),
            connection_name,
            db,
            pattern: pattern.clone(),
            cluster,
            is_production,
            read_only,
            confirmation,
            ttl_input,
            ttl_text,
            phase: RedisBulkPhase::Preflighting,
            keys: Vec::new(),
            cancel_flag: Some(cancel.clone()),
            cancel_requested: false,
            _ttl_subscription: ttl_subscription,
        });
        self.error = None;
        self.notice = None;
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            redis_backend::bulk_preflight_scan(connection_id, db, pattern, cancel)
        });
        cx.spawn_in(window, async move |weak, cx| {
            let outcome = task.await;
            let _ = weak.update_in(cx, |this, _window, cx| {
                if this.apply_bulk_preflight(generation, outcome) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn apply_bulk_preflight(&mut self, generation: u64, outcome: RedisBulkPreflight) -> bool {
        let Some(dialog) = self.bulk_dialog.as_mut() else {
            return false;
        };
        if dialog.generation != generation {
            return false;
        }
        dialog.cancel_flag = None;
        // A cancel clicked while the scan was finishing still means "no writes".
        if dialog.cancel_requested {
            if let RedisBulkPreflight::Ready { keys } = &outcome {
                let scanned = keys.len();
                dialog.keys.clear();
                dialog.phase = RedisBulkPhase::Cancelled { scanned };
                return true;
            }
        }
        match outcome {
            RedisBulkPreflight::Ready { keys } => {
                let count = keys.len();
                dialog.keys = keys;
                dialog.phase = RedisBulkPhase::Ready { count };
            }
            RedisBulkPreflight::CapExceeded { limit, count } => {
                dialog.keys.clear();
                dialog.phase = RedisBulkPhase::CapExceeded { limit, count };
            }
            RedisBulkPreflight::Cancelled { scanned } => {
                dialog.keys.clear();
                dialog.phase = RedisBulkPhase::Cancelled { scanned };
            }
            RedisBulkPreflight::Failed { message, .. } => {
                dialog.keys.clear();
                dialog.phase = RedisBulkPhase::Failed { message };
            }
        }
        true
    }

    fn request_bulk_cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = self.bulk_dialog.as_mut() {
            dialog.cancel_requested = true;
            if let Some(flag) = &dialog.cancel_flag {
                flag.store(true, Ordering::SeqCst);
            }
            cx.notify();
        }
    }

    fn close_bulk_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = self.bulk_dialog.as_ref() {
            if matches!(dialog.phase, RedisBulkPhase::Running { .. }) {
                return;
            }
            if matches!(dialog.phase, RedisBulkPhase::Preflighting) {
                if let Some(flag) = &dialog.cancel_flag {
                    flag.store(true, Ordering::SeqCst);
                }
            }
        }
        self.bulk_dialog = None;
        cx.notify();
    }

    fn confirm_bulk_execution(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.bulk_dialog.as_ref() else {
            return;
        };
        if let Some(message) = redis_backend::bulk_write_rejection(dialog.read_only) {
            self.error = Some(message.to_string());
            cx.notify();
            return;
        }
        let block = dialog
            .confirmation
            .block_reason(dialog.is_production, dialog.read_only, &dialog.phase);
        if block.is_some() {
            return;
        }
        let Ok(action) = dialog.confirmation.resolved_action() else {
            return;
        };
        if !matches!(dialog.phase, RedisBulkPhase::Ready { .. }) {
            return;
        }
        let keys = dialog.keys.clone();
        if let Err(message) = redis_backend::validate_bulk_request(action, keys.len()) {
            self.error = Some(message);
            cx.notify();
            return;
        }
        let generation = dialog.generation;
        let connection_id = dialog.connection_id.clone();
        let db = dialog.db;
        let cancel = Arc::new(AtomicBool::new(false));
        if let Some(dialog) = self.bulk_dialog.as_mut() {
            dialog.cancel_flag = Some(cancel.clone());
            dialog.cancel_requested = false;
            dialog.phase = RedisBulkPhase::Running {
                processed: 0,
                total: keys.len(),
            };
        }
        cx.notify();

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(usize, usize)>();
        let task = cx.background_executor().spawn(async move {
            redis_backend::bulk_execute_keys(
                &connection_id,
                db,
                &keys,
                action,
                cancel,
                move |processed, total| {
                    let _ = tx.send((processed, total));
                },
            )
        });
        cx.spawn_in(window, async move |weak, cx| {
            while let Some((processed, total)) = rx.recv().await {
                let _ = weak.update_in(cx, |this, _window, cx| {
                    if this.update_bulk_progress(generation, processed, total) {
                        cx.notify();
                    }
                });
            }
            let result = task.await;
            let _ = weak.update_in(cx, |this, window, cx| {
                this.finish_bulk_execution(generation, result, window, cx);
            });
        })
        .detach();
    }

    fn update_bulk_progress(&mut self, generation: u64, processed: usize, total: usize) -> bool {
        let Some(dialog) = self.bulk_dialog.as_mut() else {
            return false;
        };
        if dialog.generation != generation
            || !matches!(dialog.phase, RedisBulkPhase::Running { .. })
        {
            return false;
        }
        dialog.phase = RedisBulkPhase::Running { processed, total };
        true
    }

    fn finish_bulk_execution(
        &mut self,
        generation: u64,
        result: Result<RedisBulkExecutionSummary, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.bulk_dialog.as_mut() else {
            self.refresh_after_mutation(window, cx);
            return;
        };
        if dialog.generation != generation {
            return;
        }
        dialog.cancel_flag = None;
        dialog.cancel_requested = false;
        match result {
            Ok(summary) => {
                dialog.phase = RedisBulkPhase::Completed { summary };
            }
            Err(message) => {
                dialog.phase = RedisBulkPhase::Failed { message };
            }
        }
        // Refresh the key browser cleanly after completion or cancellation.
        self.refresh_after_mutation(window, cx);
        cx.notify();
    }

    fn is_read_only(&self) -> bool {
        self.connection.is_read_only()
    }

    fn is_production_db(&self) -> bool {
        let db_name = format!("db{}", self.db);
        self.connection.is_production_database(&db_name)
            || self.connection.is_production_database(&self.db.to_string())
    }

    /// Gate every key mutation: read-only refuses immediately, production asks
    /// for explicit confirmation through the inline confirm bar, otherwise the
    /// mutation runs. Snapshots live in `RedisPendingMutation`.
    fn request_mutation(
        &mut self,
        mutation: RedisPendingMutation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            self.error = Some(tr("只读连接，禁止执行写操作").to_string());
            self.notice = None;
            self.pending_mutation = None;
            cx.notify();
            return;
        }
        if self.saving {
            return;
        }
        if self.is_production_db() {
            self.pending_mutation = Some(mutation);
            self.error = None;
            self.notice = None;
            cx.notify();
            return;
        }
        self.perform_mutation(mutation, window, cx);
    }

    fn perform_collection_op(
        &mut self,
        key_raw: String,
        op: RedisCollectionOp,
        notice: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let conn_id = self.connection_id.clone();
        let db = self.db;
        self.saving = true;
        self.error = None;
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            match op {
                RedisCollectionOp::HashSet { field, value } => {
                    redis_backend::hash_set(conn_id, db, key_raw, field, value, None)
                }
                RedisCollectionOp::HashDel { field } => {
                    redis_backend::hash_del(conn_id, db, key_raw, field)
                }
                RedisCollectionOp::ListPush { value, side } => {
                    redis_backend::list_push(conn_id, db, key_raw, value, side, None)
                }
                RedisCollectionOp::ListRemove { index } => {
                    redis_backend::list_remove(conn_id, db, key_raw, index)
                }
                RedisCollectionOp::SetAdd { member } => {
                    redis_backend::set_add(conn_id, db, key_raw, member, None)
                }
                RedisCollectionOp::SetRemove { member } => {
                    redis_backend::set_remove(conn_id, db, key_raw, member)
                }
                RedisCollectionOp::Zadd { member, score } => {
                    redis_backend::zadd(conn_id, db, key_raw, member, score, None)
                }
                RedisCollectionOp::Zrem { member } => {
                    redis_backend::zrem(conn_id, db, key_raw, member)
                }
                RedisCollectionOp::StreamAdd { field, value } => redis_backend::stream_add(
                    conn_id,
                    db,
                    key_raw,
                    "*".to_string(),
                    vec![(field, value)],
                    None,
                ),
            }
        });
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

    fn perform_mutation(
        &mut self,
        mutation: RedisPendingMutation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match mutation {
            RedisPendingMutation::SaveValue {
                key_raw,
                key_display: _,
                is_json,
                text,
            } => {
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
            RedisPendingMutation::SetTtl {
                key_raw,
                key_display: _,
                ttl,
            } => {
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
            RedisPendingMutation::Rename {
                old_raw,
                new_raw,
                old_display: _,
                new_name: _,
            } => {
                let conn_id = self.connection_id.clone();
                let db = self.db;
                self.saving = true;
                self.error = None;
                cx.notify();
                let next_raw = new_raw.clone();
                let task = cx.background_executor().spawn(async move {
                    redis_backend::rename_key(conn_id, db, old_raw, new_raw)
                });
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
            RedisPendingMutation::DeleteKey {
                key_raw,
                key_display: _,
            } => {
                let conn_id = self.connection_id.clone();
                let db = self.db;
                self.saving = true;
                self.confirm_delete_key = false;
                self.error = None;
                cx.notify();
                let task = cx.background_executor().spawn(async move {
                    redis_backend::delete_keys(conn_id, db, vec![key_raw])
                });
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
            RedisPendingMutation::CreateKey {
                key_raw,
                key_type,
                ttl,
                field,
                value,
                score,
            } => {
                let conn_id = self.connection_id.clone();
                let db = self.db;
                let select_raw = key_raw.clone();
                self.saving = true;
                self.error = None;
                cx.notify();
                let task = cx.background_executor().spawn(async move {
                    match key_type {
                        NewRedisKeyType::String => {
                            redis_backend::set_string(conn_id, db, key_raw, value, ttl)
                        }
                        NewRedisKeyType::Json => {
                            redis_backend::set_json(conn_id, db, key_raw, value, ttl)
                        }
                        NewRedisKeyType::Hash => {
                            redis_backend::hash_set(conn_id, db, key_raw, field, value, ttl)
                        }
                        NewRedisKeyType::List => redis_backend::list_push(
                            conn_id,
                            db,
                            key_raw,
                            value,
                            ListPushSide::Right,
                            ttl,
                        ),
                        NewRedisKeyType::Set => {
                            redis_backend::set_add(conn_id, db, key_raw, value, ttl)
                        }
                        NewRedisKeyType::Zset => {
                            redis_backend::zadd(conn_id, db, key_raw, value, score, ttl)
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
            RedisPendingMutation::Collection {
                key_raw,
                key_display: _,
                op,
            } => {
                let notice = op.success_notice();
                self.perform_collection_op(key_raw, op, notice, window, cx);
            }
        }
    }

    fn perform_pending_mutation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mutation) = self.pending_mutation.take() {
            self.perform_mutation(mutation, window, cx);
        }
    }

    fn request_collection_op(
        &mut self,
        op: RedisCollectionOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(value) = self.selected_value.as_ref() else {
            return;
        };
        let key_raw = value.key_raw.clone();
        let key_display = value.key_display.clone();
        self.request_mutation(
            RedisPendingMutation::Collection {
                key_raw,
                key_display,
                op,
            },
            window,
            cx,
        );
    }

    fn save_string_or_json(&mut self, is_json: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(value) = self.selected_value.as_ref() else {
            return;
        };
        if self.saving {
            return;
        }
        let key_raw = value.key_raw.clone();
        let key_display = value.key_display.clone();
        let text = self.string_editor.read(cx).value().to_string();
        self.request_mutation(
            RedisPendingMutation::SaveValue {
                key_raw,
                key_display,
                is_json,
                text,
            },
            window,
            cx,
        );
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
        let key_display = value.key_display.clone();
        self.request_mutation(
            RedisPendingMutation::SetTtl {
                key_raw,
                key_display,
                ttl,
            },
            window,
            cx,
        );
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
        let old_display = value.key_display.clone();
        let new_raw = encode_key_raw(&new_name);
        if old_raw == new_raw {
            self.renaming = false;
            cx.notify();
            return;
        }
        self.request_mutation(
            RedisPendingMutation::Rename {
                old_raw,
                new_raw,
                old_display,
                new_name,
            },
            window,
            cx,
        );
    }

    fn delete_selected_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(value) = self.selected_value.as_ref() else {
            return;
        };
        let key_raw = value.key_raw.clone();
        let key_display = value.key_display.clone();
        self.request_mutation(
            RedisPendingMutation::DeleteKey {
                key_raw,
                key_display,
            },
            window,
            cx,
        );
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

        self.request_mutation(
            RedisPendingMutation::CreateKey {
                key_raw,
                key_type,
                ttl,
                field,
                value,
                score: zset_score,
            },
            window,
            cx,
        );
    }

    fn navigate_console_history(
        &mut self,
        up: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.console_input.read(cx).value().to_string();
        let Some(step) = console_history_step(
            &self.console_history,
            self.console_history_cursor,
            &self.console_history_draft,
            &current,
            up,
        ) else {
            return false;
        };
        self.console_history_cursor = step.cursor;
        self.console_history_draft = step.draft;
        self.console_input
            .update(cx, |state, cx| state.set_value(step.text, window, cx));
        true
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
            self.console_history_draft.clear();
            self.console_input
                .update(cx, |state, cx| state.set_value("", window, cx));
        }

        let read_only = self.is_read_only();
        let is_production = self.is_production_db();
        let policy = redis_console_command_policy(&cmd, read_only, is_production);
        match policy {
            RedisConsolePolicy::Blocked => {
                let command = first_command_token(&cmd);
                let message = trf(
                    "该 Redis 命令因安全策略被禁止执行：{command}",
                    &[("command", command)],
                );
                self.error = Some(message.clone());
                self.console_entries.push(ConsoleEntry {
                    db: self.db,
                    command: cmd,
                    output: message,
                    safety: Some(RedisCommandSafety::Blocked),
                    elapsed_ms: 0,
                    is_error: true,
                });
                cx.notify();
                return;
            }
            RedisConsolePolicy::Rejected => {
                let message = tr("只读连接，禁止执行写操作").to_string();
                self.error = Some(message.clone());
                self.console_entries.push(ConsoleEntry {
                    db: self.db,
                    command: cmd,
                    output: message,
                    safety: None,
                    elapsed_ms: 0,
                    is_error: true,
                });
                cx.notify();
                return;
            }
            // Never dispatch a production write/confirm command without an
            // explicit confirmation, and never let it become confirmable when
            // blocked or read-only (handled above).
            RedisConsolePolicy::RequiresConfirmation if !skip_safety_check => {
                let output = if is_production {
                    trf(
                        "警告：此命令将修改生产环境连接「{connection}」的 db{db}，请在上方确认后执行。",
                        &[
                            ("connection", self.connection_name.clone()),
                            ("db", self.db.to_string()),
                        ],
                    )
                } else {
                    tr("此命令可能影响大量数据，请在上方确认后执行。").to_string()
                };
                self.pending_confirm_command = Some(cmd.clone());
                self.console_entries.push(ConsoleEntry {
                    db: self.db,
                    command: cmd,
                    output,
                    safety: Some(RedisCommandSafety::Confirm),
                    elapsed_ms: 0,
                    is_error: false,
                });
                cx.notify();
                return;
            }
            RedisConsolePolicy::Allowed | RedisConsolePolicy::RequiresConfirmation => {}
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

        let is_production = self.is_production_db();
        let is_read_only = self.is_read_only();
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
                    ))
                    .when(is_production, |this| {
                        this.child(status_tag("PROD", colors.danger, colors))
                    })
                    .when(is_read_only, |this| {
                        this.child(status_tag(tr("只读"), colors.warning, colors))
                    }),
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
                        .disabled(is_read_only)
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
        let mut filtered_keys: Vec<RedisKeyInfo> = self
            .keys
            .iter()
            .filter(|item| {
                self.type_filter.matches(&item.key_type)
                    && (local_filter.is_empty()
                        || item.key_display.to_ascii_lowercase().contains(&local_filter))
            })
            .cloned()
            .collect();
        sort_redis_keys(&mut filtered_keys, self.key_sort, self.sort_ascending);

        let weak_sort = cx.entity().downgrade();
        let active_sort = self.key_sort;
        let sort_select = compact_select(
            "redis-sort-field",
            active_sort.label(),
            true,
            None,
            cx,
        )
        .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for field in RedisKeySortField::ALL {
                let w = weak_sort.clone();
                menu = menu.item(
                    PopupMenuItem::new(field.label())
                        .checked(field == active_sort)
                        .on_click(move |_, _, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.key_sort = field;
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        });
        let weak_direction = cx.entity().downgrade();
        let direction_button = Button::new("redis-sort-direction")
            .ghost()
            .xsmall()
            .label(if self.sort_ascending {
                tr("升序")
            } else {
                tr("降序")
            })
            .on_click(move |_, _, cx| {
                let _ = weak_direction.update(cx, |this, cx| {
                    this.sort_ascending = !this.sort_ascending;
                    cx.notify();
                });
            });

        let weak_bulk = cx.entity().downgrade();
        let bulk_read_only = self.is_read_only();
        let bulk_button = Button::new("redis-bulk-menu")
            .ghost()
            .xsmall()
            .label(tr("批量操作"))
            .disabled(bulk_read_only)
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
                let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
                for choice in RedisBulkActionChoice::ALL {
                    let w = weak_bulk.clone();
                    menu = menu.item(PopupMenuItem::new(choice.label()).on_click(
                        move |_, window, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.begin_bulk_action(choice, window, cx)
                            });
                        },
                    ));
                }
                menu
            });
        let list_controls = h_flex()
            .w_full()
            .px_2()
            .py_1()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(sort_select)
            .child(direction_button)
            .child(div().flex_1())
            .child(bulk_button);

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
                .children(filtered_keys.into_iter().map(|item| {
                    let selected = !self.creating_key
                        && self.selected_key_raw.as_deref() == Some(item.key_raw.as_str());
                    let bg = if selected {
                        crate::theme::tree_selection()
                    } else {
                        gpui_kit::transparent_black()
                    };
                    let pending_metadata = needs_key_metadata(&item);
                    let badge_color = if pending_metadata {
                        colors.muted_foreground
                    } else {
                        type_accent_color(&item.key_type, colors)
                    };
                    let badge_text = if pending_metadata {
                        "…"
                    } else {
                        short_type_badge(&item.key_type)
                    };
                    let ttl_text = format_ttl(item.ttl);
                    let raw = item.key_raw.clone();
                    let w = weak_select.clone();
                    // Stable domain-derived identity: connection, DB, and key.
                    Button::new(SharedString::from(format!(
                        "redis-key-{}|{}|{}",
                        self.connection_id, self.db, item.key_raw
                    )))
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
                        .on_click(move |_, window, cx| {
                            let _ = weak_more
                                .update(cx, |this, cx| this.load_more_keys(window, cx));
                        }),
                )
            });

        v_flex()
            .w_full()
            .h_full()
            .min_h_0()
            .child(search_header)
            .child(list_controls)
            .child(list_body)
            .child(footer)
    }

    fn render_new_key_panel(
        &self,
        colors: ThemeColor,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let read_only = self.is_read_only();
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
                                    .disabled(self.saving || read_only)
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
        let read_only = self.is_read_only();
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
                                    .disabled(self.saving || read_only)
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
                                .disabled(read_only)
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
                                    .disabled(self.saving || read_only)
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
                            .disabled(read_only)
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
                            .disabled(self.saving || read_only)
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
                            .disabled(self.saving || read_only)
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
        disabled: bool,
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
                    .disabled(disabled)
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
        let read_only = self.is_read_only();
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
                                    .disabled(self.saving || read_only)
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
                                    .disabled(self.saving || read_only)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_add.update(cx, |this, cx| {
                                            let field = this.item_field_input.read(cx).value().to_string();
                                            let val = this.item_value_input.read(cx).value().to_string();
                                            if field.is_empty() {
                                                this.error = Some(tr("请输入字段名").to_string());
                                                cx.notify();
                                                return;
                                            }
                                            this.request_collection_op(
                                                RedisCollectionOp::HashSet { field, value: val },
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
                                    read_only,
                                    move |_, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            this.copy_text(copy_val.clone(), cx)
                                        });
                                    },
                                    move |window, cx| {
                                        let field = del_field.clone();
                                        let _ = w_del.update(cx, |this, cx| {
                                            let f = field.clone();
                                            this.request_collection_op(
                                                RedisCollectionOp::HashDel { field: f },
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
                                    .disabled(self.saving || read_only)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_lpush.update(cx, |this, cx| {
                                            let val = this.item_value_input.read(cx).value().to_string();
                                            this.request_collection_op(
                                                RedisCollectionOp::ListPush {
                                                    value: val,
                                                    side: ListPushSide::Left,
                                                },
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
                                    .disabled(self.saving || read_only)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_rpush.update(cx, |this, cx| {
                                            let val = this.item_value_input.read(cx).value().to_string();
                                            this.request_collection_op(
                                                RedisCollectionOp::ListPush {
                                                    value: val,
                                                    side: ListPushSide::Right,
                                                },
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
                                    read_only,
                                    move |_, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            this.copy_text(copy_val.clone(), cx)
                                        });
                                    },
                                    move |window, cx| {
                                        let _ = w_del.update(cx, |this, cx| {
                                            let index_i64 = idx as i64;
                                            this.request_collection_op(
                                                RedisCollectionOp::ListRemove { index: index_i64 },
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
                                    .disabled(self.saving || read_only)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_add.update(cx, |this, cx| {
                                            let member = this.item_value_input.read(cx).value().to_string();
                                            this.request_collection_op(
                                                RedisCollectionOp::SetAdd { member },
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
                                    read_only,
                                    move |_, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            this.copy_text(copy_val.clone(), cx)
                                        });
                                    },
                                    move |window, cx| {
                                        let m = del_member.clone();
                                        let _ = w_del.update(cx, |this, cx| {
                                            let member = m.clone();
                                            this.request_collection_op(
                                                RedisCollectionOp::SetRemove { member },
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
                                    .disabled(self.saving || read_only)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_add.update(cx, |this, cx| {
                                            let score_raw = this.item_field_input.read(cx).value().to_string();
                                            let Ok(score) = score_raw.trim().parse::<f64>() else {
                                                this.error = Some(tr("分值必须为数字").to_string());
                                                cx.notify();
                                                return;
                                            };
                                            let member = this.item_value_input.read(cx).value().to_string();
                                            this.request_collection_op(
                                                RedisCollectionOp::Zadd { member, score },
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
                                    read_only,
                                    move |_, cx| {
                                        let _ = w_copy.update(cx, |this, cx| {
                                            this.copy_text(copy_val.clone(), cx)
                                        });
                                    },
                                    move |window, cx| {
                                        let m = del_member.clone();
                                        let _ = w_del.update(cx, |this, cx| {
                                            let member = m.clone();
                                            this.request_collection_op(
                                                RedisCollectionOp::Zrem { member },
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
                                    .disabled(self.saving || read_only)
                                    .on_click(move |_, window, cx| {
                                        let _ = w_add.update(cx, |this, cx| {
                                            let field = this.item_field_input.read(cx).value().to_string();
                                            let val = this.item_value_input.read(cx).value().to_string();
                                            if field.is_empty() {
                                                this.error = Some(tr("请输入字段名").to_string());
                                                cx.notify();
                                                return;
                                            }
                                            this.request_collection_op(
                                                RedisCollectionOp::StreamAdd {
                                                    field,
                                                    value: val,
                                                },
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
                    {
                        let is_production = self.is_production_db();
                        let confirm_text = if is_production {
                            trf(
                                "警告：确认在生产环境「{connection} / db{db}」执行命令「{cmd}」？",
                                &[
                                    ("connection", self.connection_name.clone()),
                                    ("db", self.db.to_string()),
                                    ("cmd", pending),
                                ],
                            )
                        } else {
                            trf("确认执行高风险命令「{cmd}」？", &[("cmd", pending)])
                        };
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
                                .child(confirm_text),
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
                        )
                    }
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
                    .child({
                        let weak_history = cx.entity().downgrade();
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(mono)
                            .on_key_down(move |event, window, cx| {
                                let key = event.keystroke.key.as_str();
                                if (key == "up" || key == "down")
                                    && !event.keystroke.modifiers.modified()
                                {
                                    let up = key == "up";
                                    let handled = weak_history
                                        .update(cx, |this, cx| {
                                            this.navigate_console_history(up, window, cx)
                                        })
                                        .unwrap_or(false);
                                    if handled {
                                        cx.stop_propagation();
                                    }
                                }
                            })
                            .child(Input::new(&self.console_input).small())
                    })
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

    fn render_bulk_overlay(
        &self,
        colors: ThemeColor,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let Some(dialog) = self.bulk_dialog.as_ref() else {
            return div().into_any_element();
        };
        let weak_close = cx.entity().downgrade();
        let weak_cancel = cx.entity().downgrade();
        let weak_execute = cx.entity().downgrade();
        let weak_action = cx.entity().downgrade();

        let active_action = dialog.confirmation.action;
        let action_select = compact_select(
            "redis-bulk-action-select",
            active_action.label(),
            false,
            Some(gpui_kit::rems(13.)),
            cx,
        )
        .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, cx| {
            let mut menu = crate::ui::menu::compact_select_menu(menu, cx);
            for choice in RedisBulkActionChoice::ALL {
                let w = weak_action.clone();
                menu = menu.item(
                    PopupMenuItem::new(choice.label())
                        .checked(choice == active_action)
                        .on_click(move |_, _, cx| {
                            let _ = w.update(cx, |this, cx| {
                                if let Some(dialog) = this.bulk_dialog.as_mut() {
                                    dialog.confirmation.set_action(choice);
                                }
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        });

        let phase = &dialog.phase;
        let editable = matches!(phase, RedisBulkPhase::Ready { .. });
        let ttl_value = dialog.ttl_text.clone();
        let preflight_count = match phase {
            RedisBulkPhase::Ready { count } => Some(*count),
            RedisBulkPhase::CapExceeded { count, .. } => Some(*count),
            RedisBulkPhase::Running { total, .. } => Some(*total),
            RedisBulkPhase::Completed { summary } => Some(summary.preflight_count),
            _ => None,
        };

        let mut details = v_flex().w_full().gap_1p5();
        details = details
            .child(bulk_detail_row(
                colors,
                tr("连接"),
                dialog.connection_name.clone(),
                None,
            ))
            .child(bulk_detail_row(
                colors,
                tr("逻辑库"),
                format!("db{}", dialog.db),
                Some(mono.clone()),
            ))
            .child(bulk_detail_row(
                colors,
                tr("匹配模式"),
                dialog.pattern.clone(),
                Some(mono.clone()),
            ))
            .child(bulk_detail_row(
                colors,
                tr("操作"),
                dialog
                    .confirmation
                    .action
                    .description(dialog.confirmation.ttl_seconds),
                None,
            ));
        if let Some(count) = preflight_count {
            details = details.child(bulk_detail_row(
                colors,
                tr("预检匹配"),
                count.to_string(),
                Some(mono.clone()),
            ));
        }
        if editable {
            details = details.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(76.))
                            .flex_none()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child(tr("操作类型")),
                    )
                    .child(action_select),
            );
            if dialog.confirmation.action == RedisBulkActionChoice::SetTtl {
                details = details.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(76.))
                                .flex_none()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(tr("TTL (秒)")),
                        )
                        .child(
                            div().w(px(140.)).child(
                                Input::new(&dialog.ttl_input)
                                    .small()
                                    .appearance(true)
                                    .bordered(true),
                            ),
                        ),
                );
            }
        } else if dialog.confirmation.action == RedisBulkActionChoice::SetTtl {
            details = details.child(bulk_detail_row(
                colors,
                tr("TTL (秒)"),
                ttl_value,
                Some(mono.clone()),
            ));
        }

        let mut notices = v_flex().w_full().gap_1();
        if dialog.cluster {
            notices = notices.child(bulk_notice_row(
                colors,
                tr("集群模式：每个键按槽位单独路由，批量执行可能较慢。").to_string(),
                false,
            ));
        }
        if matches!(phase, RedisBulkPhase::Ready { .. } | RedisBulkPhase::Running { .. }) {
            notices = notices.child(bulk_notice_row(
                colors,
                tr("实际执行时的键数量可能因并发的增删而变化。").to_string(),
                false,
            ));
        }
        notices = notices.child(bulk_notice_row(
            colors,
            tr("取消或部分失败后，已执行的写入无法回滚。").to_string(),
            false,
        ));
        if dialog.is_production && matches!(phase, RedisBulkPhase::Ready { .. }) {
            let weak_ack = cx.entity().downgrade();
            let acknowledged = dialog.confirmation.acknowledged;
            notices = notices.child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(bulk_notice_row(
                        colors,
                        trf(
                            "警告：此批量操作将修改生产环境连接「{connection}」的 db{db}。",
                            &[
                                ("connection", dialog.connection_name.clone()),
                                ("db", dialog.db.to_string()),
                            ],
                        ),
                        true,
                    ))
                    .child(
                        Checkbox::new("redis-bulk-prod-ack")
                            .checked(acknowledged)
                            .label(tr("我确认在生产环境执行此批量操作"))
                            .on_click(move |checked, _, cx| {
                                let checked = *checked;
                                let _ = weak_ack.update(cx, |this, cx| {
                                    if let Some(dialog) = this.bulk_dialog.as_mut() {
                                        dialog.confirmation.acknowledge(checked);
                                    }
                                    cx.notify();
                                });
                            }),
                    ),
            );
        }

        let phase_body: gpui_kit::AnyElement = match phase {
            RedisBulkPhase::Preflighting => h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(Spinner::new().with_size(gpui_kit::component::Size::Small))
                .child(tr("正在统计匹配键…"))
                .into_any_element(),
            RedisBulkPhase::Ready { count: 0 } => bulk_notice_row(
                colors,
                tr("没有匹配的键，无法执行此批量操作。").to_string(),
                false,
            ),
            RedisBulkPhase::Ready { .. } => div().into_any_element(),
            RedisBulkPhase::CapExceeded { count, limit } => bulk_notice_row(
                colors,
                trf(
                    "匹配键数量 {count} 超过单次上限 {limit}，已中止且未执行任何写入。请缩小匹配模式后重试。",
                    &[
                        ("count", count.to_string()),
                        ("limit", limit.to_string()),
                    ],
                ),
                true,
            ),
            RedisBulkPhase::Cancelled { scanned } => bulk_notice_row(
                colors,
                trf(
                    "预检已取消，已扫描 {scanned} 个匹配键，未执行任何写入。",
                    &[("scanned", scanned.to_string())],
                ),
                false,
            ),
            RedisBulkPhase::Failed { message } => {
                bulk_notice_row(colors, message.clone(), true)
            }
            RedisBulkPhase::Running { processed, total } => h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .text_xs()
                .child(Spinner::new().with_size(gpui_kit::component::Size::Small))
                .child(trf(
                    "正在执行：{processed} / {total}",
                    &[
                        ("processed", processed.to_string()),
                        ("total", total.to_string()),
                    ],
                ))
                .into_any_element(),
            RedisBulkPhase::Completed { summary } => {
                let remaining = summary
                    .preflight_count
                    .saturating_sub(summary.processed);
                let mut body = v_flex().w_full().gap_1().text_xs();
                body = body
                    .child(trf(
                        "预检匹配：{n}",
                        &[("n", summary.preflight_count.to_string())],
                    ))
                    .child(trf(
                        "已处理：{processed} / {total}",
                        &[
                            ("processed", summary.processed.to_string()),
                            ("total", summary.preflight_count.to_string()),
                        ],
                    ))
                    .child(trf("成功：{n}", &[("n", summary.succeeded.to_string())]))
                    .child(trf("已消失：{n}", &[("n", summary.disappeared.to_string())]))
                    .child(trf("失败：{n}", &[("n", summary.failed.to_string())]));
                if summary.cancelled {
                    body = body.child(
                        div().text_color(colors.warning).child(trf(
                            "已取消：剩余 {remaining} 个键未处理，已执行的写入无法回滚。",
                            &[("remaining", remaining.to_string())],
                        )),
                    );
                } else if summary.processed > 0 {
                    body = body.child(
                        div()
                            .text_color(colors.muted_foreground)
                            .child(tr("已完成，已执行的写入无法回滚。")),
                    );
                }
                if !summary.failures.is_empty() {
                    body = body.child(
                        v_flex().w_full().gap(px(2.)).children(summary.failures.iter().map(
                            |failure| {
                                div()
                                    .text_color(colors.danger)
                                    .child(trf(
                                        "{count} 个键失败：{message}",
                                        &[
                                            ("count", failure.key_count.to_string()),
                                            ("message", failure.message.clone()),
                                        ],
                                    ))
                            },
                        )),
                    );
                }
                body.into_any_element()
            }
        };

        let block_hint: Option<&'static str> = if editable {
            match dialog.confirmation.block_reason(
                dialog.is_production,
                dialog.read_only,
                phase,
            ) {
                Some(RedisBulkBlock::InvalidTtl) => Some(tr("TTL 必须为正整数秒")),
                Some(RedisBulkBlock::ProductionAckRequired) => {
                    Some(tr("请先勾选生产环境确认"))
                }
                Some(RedisBulkBlock::NoMatches) => Some(tr("没有匹配的键，无法执行")),
                Some(RedisBulkBlock::ReadOnly) => Some(tr("只读连接，禁止执行写操作")),
                _ => None,
            }
        } else {
            None
        };

        let footer = match phase {
            RedisBulkPhase::Ready { .. } => {
                let executable = dialog
                    .confirmation
                    .block_reason(dialog.is_production, dialog.read_only, phase)
                    .is_none();
                let cancel = Button::new("redis-bulk-cancel")
                    .ghost()
                    .small()
                    .label(tr("取消"))
                    .on_click(move |_, _, cx| {
                        let _ = weak_close.update(cx, |this, cx| this.close_bulk_dialog(cx));
                    });
                let execute = if dialog.confirmation.action == RedisBulkActionChoice::Delete {
                    Button::new("redis-bulk-execute").danger().small()
                } else {
                    Button::new("redis-bulk-execute").primary().small()
                }
                .label(tr("执行"))
                .disabled(!executable)
                .on_click(move |_, window, cx| {
                    let _ = weak_execute
                        .update(cx, |this, cx| this.confirm_bulk_execution(window, cx));
                });
                h_flex().w_full().justify_end().gap_2().child(cancel).child(execute)
            }
            RedisBulkPhase::Preflighting | RedisBulkPhase::Running { .. } => {
                let label = if dialog.cancel_requested {
                    tr("正在取消…")
                } else {
                    tr("取消")
                };
                let cancel = Button::new("redis-bulk-cancel-running")
                    .ghost()
                    .small()
                    .label(label)
                    .disabled(dialog.cancel_requested)
                    .on_click(move |_, _, cx| {
                        let _ = weak_cancel
                            .update(cx, |this, cx| this.request_bulk_cancel(cx));
                    });
                h_flex().w_full().justify_end().gap_2().child(cancel)
            }
            _ => {
                let close = Button::new("redis-bulk-close")
                    .ghost()
                    .small()
                    .label(tr("关闭"))
                    .on_click(move |_, _, cx| {
                        let _ = weak_close.update(cx, |this, cx| this.close_bulk_dialog(cx));
                    });
                h_flex().w_full().justify_end().gap_2().child(close)
            }
        };

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(colors.overlay)
                    .occlude(),
            )
            .child(
                v_flex()
                    .id("redis-bulk-overlay")
                    .debug_selector(|| "redis-bulk-overlay".to_string())
                    .relative()
                    .occlude()
                    .w(px(540.))
                    .max_h(px(640.))
                    .overflow_y_scroll()
                    .gap_3()
                    .p_4()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.popover)
                    .text_color(colors.popover_foreground)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(trf(
                                "批量操作确认 · {action}",
                                &[("action", active_action.label().to_string())],
                            )),
                    )
                    .child(details)
                    .child(notices)
                    .child(phase_body)
                    .when_some(block_hint, |this, hint| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(colors.warning)
                                .child(hint),
                        )
                    })
                    .child(footer),
            )
            .into_any_element()
    }
}

impl Render for RedisBrowserView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mono = crate::fonts::active(cx).data_family.clone();

        let bulk_overlay = if self.bulk_dialog.is_some() {
            Some(self.render_bulk_overlay(colors, mono.clone(), cx))
        } else {
            None
        };
        v_flex()
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .bg(crate::theme::grid_surface(cx))
            .child(self.render_toolbar(colors, cx))
            .when_some(self.pending_mutation.clone(), |this, pending| {
                let weak_confirm = cx.entity().downgrade();
                let weak_cancel = cx.entity().downgrade();
                let message = trf(
                    "警告：此操作将修改生产环境连接「{connection}」的 db{db}：{action}。确认后再继续。",
                    &[
                        ("connection", self.connection_name.clone()),
                        ("db", self.db.to_string()),
                        ("action", pending.description()),
                    ],
                );
                this.child(
                    h_flex()
                        .id("redis-prod-confirm-bar")
                        .px_3()
                        .py_2()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(colors.danger.opacity(0.4))
                        .bg(colors.danger.opacity(0.08))
                        .text_xs()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(colors.danger)
                                .child(message),
                        )
                        .child(
                            Button::new("redis-prod-confirm")
                                .danger()
                                .small()
                                .label(tr("确认执行"))
                                .disabled(self.saving)
                                .on_click(move |_, window, cx| {
                                    let _ = weak_confirm.update(cx, |this, cx| {
                                        this.perform_pending_mutation(window, cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("redis-prod-cancel")
                                .ghost()
                                .small()
                                .label(tr("取消"))
                                .on_click(move |_, _, cx| {
                                    let _ = weak_cancel.update(cx, |this, cx| {
                                        this.pending_mutation = None;
                                        cx.notify();
                                    });
                                }),
                        ),
                )
            })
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
            .when_some(bulk_overlay, |this, overlay| this.child(overlay))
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
                    connection.clone(),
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
        let connection = self
            .connections
            .iter()
            .find(|c| c.id == connection_id)
            .cloned();
        if connection.as_ref().is_some_and(Connection::is_read_only) {
            self.read_only_notice(cx);
            return;
        }
        let conn_name = connection
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| connection_id.to_string());
        let db_name = format!("db{db}");
        let warning = connection.as_ref().and_then(|connection| {
            // Redis databases are listed as `db0`, `db1`, ...; accept a bare
            // numeric marker too so a hand-typed production list still warns.
            if connection.is_production_database(&db_name)
                || connection.is_production_database(&db.to_string())
            {
                Some(trf(
                    "警告：逻辑库「{db}」位于生产环境（连接「{connection}」）。此操作会立即删除生产数据，请确认后再继续。",
                    &[("db", db_name), ("connection", connection.name.clone())],
                ))
            } else {
                None
            }
        });
        self.confirm_dialog = Some(ConfirmDialog {
            title: trf(
                "清空 {name} 的 db{db}？",
                &[("name", conn_name), ("db", db.to_string())],
            ),
            message: tr("FLUSHDB 将永久删除当前逻辑库中的所有键。").to_string(),
            warning,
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
        if self
            .connections
            .iter()
            .find(|c| c.id == connection_id)
            .is_some_and(Connection::is_read_only)
        {
            self.read_only_notice(cx);
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_history_up_down_preserves_draft_and_restores_it() {
        let history = vec!["PING".to_string(), "GET a".to_string(), "SET b c".to_string()];
        // Up from a fresh line saves the draft and lands on the newest entry.
        let step = console_history_step(&history, None, "", "GET draft", true).unwrap();
        assert_eq!(step.cursor, Some(2));
        assert_eq!(step.text, "SET b c");
        assert_eq!(step.draft, "GET draft");

        // Subsequent Up walks toward 0 and stops there.
        let step = console_history_step(&history, Some(2), &step.draft, "SET b c", true).unwrap();
        assert_eq!(step.cursor, Some(1));
        assert_eq!(step.text, "GET a");
        let step = console_history_step(&history, Some(1), &step.draft, "GET a", true).unwrap();
        assert_eq!(step.cursor, Some(0));
        assert_eq!(step.text, "PING");
        assert!(console_history_step(&history, Some(0), &step.draft, "PING", true).is_none());

        // Down walks forward, and past the newest entry restores the draft.
        let step = console_history_step(&history, Some(0), "GET draft", "PING", false).unwrap();
        assert_eq!(step.cursor, Some(1));
        assert_eq!(step.text, "GET a");
        let step = console_history_step(&history, Some(2), "GET draft", "SET b c", false).unwrap();
        assert_eq!(step.cursor, None);
        assert_eq!(step.text, "GET draft");
        assert_eq!(step.draft, "GET draft");

        // Down with no cursor and empty history are no-ops.
        assert!(console_history_step(&history, None, "GET draft", "GET draft", false).is_none());
        assert!(console_history_step(&[], None, "", "x", true).is_none());
    }

    fn key(name: &str, key_type: &str, ttl: i64) -> RedisKeyInfo {
        RedisKeyInfo {
            key_display: name.to_string(),
            key_raw: name.to_string(),
            key_type: key_type.to_string(),
            ttl,
            size: 0,
            value_preview: String::new(),
        }
    }

    #[test]
    fn key_sort_orders_by_name_type_and_ttl_with_pending_last() {
        let make = || {
            vec![
                key("b", "string", 60),
                key("a", "hash", 5),
                key("c", "", -2),
                key("d", "string", -1),
            ]
        };
        let names = |keys: Vec<RedisKeyInfo>| {
            keys.into_iter()
                .map(|item| item.key_display)
                .collect::<Vec<_>>()
        };

        let mut keys = make();
        sort_redis_keys(&mut keys, RedisKeySortField::Name, true);
        assert_eq!(names(keys), ["a", "b", "c", "d"]);

        let mut keys = make();
        sort_redis_keys(&mut keys, RedisKeySortField::Name, false);
        assert_eq!(names(keys), ["d", "c", "b", "a"]);

        let mut keys = make();
        sort_redis_keys(&mut keys, RedisKeySortField::Type, true);
        // Keys still waiting for their TYPE badge sort last, not first.
        assert!(keys.last().is_some_and(needs_key_metadata));
        assert_eq!(names(keys), ["a", "b", "d", "c"]);

        let mut keys = make();
        sort_redis_keys(&mut keys, RedisKeySortField::Ttl, true);
        assert_eq!(names(keys), ["a", "b", "d", "c"]);

        let mut keys = make();
        sort_redis_keys(&mut keys, RedisKeySortField::Ttl, false);
        // Persistent (-1) outranks finite TTLs; missing (-2) stays last.
        assert_eq!(names(keys), ["d", "b", "a", "c"]);
    }

    #[test]
    fn stale_generation_metadata_is_dropped_and_current_metadata_applies() {
        let guard = RedisMetadataGuard {
            epoch: 4,
            db: 2,
            pattern: "user:*".to_string(),
        };
        let metadata = vec![
            RedisKeyMetadata {
                key_raw: "a".to_string(),
                key_type: "string".to_string(),
                ttl: 60,
            },
            RedisKeyMetadata {
                key_raw: "b".to_string(),
                key_type: "hash".to_string(),
                ttl: -1,
            },
        ];

        // Responses from an earlier epoch, DB, or pattern are discarded.
        let mut keys = vec![key("a", "", -2), key("b", "", -2)];
        for stale in [
            RedisMetadataGuard {
                epoch: 3,
                ..guard.clone()
            },
            RedisMetadataGuard {
                db: 1,
                ..guard.clone()
            },
            RedisMetadataGuard {
                pattern: "other:*".to_string(),
                ..guard.clone()
            },
        ] {
            assert!(!apply_metadata_if_current(
                &mut keys,
                &guard,
                &stale,
                &metadata
            ));
            assert!(keys.iter().all(needs_key_metadata));
        }

        // A current response fills exactly the rows that lacked metadata.
        let mut keys = vec![key("a", "", -2), key("b", "", -2), key("c", "list", 30)];
        assert!(apply_metadata_if_current(
            &mut keys,
            &guard,
            &guard,
            &metadata
        ));
        assert_eq!(keys[0].key_type, "string");
        assert_eq!(keys[0].ttl, 60);
        assert_eq!(keys[1].key_type, "hash");
        assert_eq!(keys[1].ttl, -1);
        // Already-resolved rows are left untouched.
        assert_eq!(keys[2].key_type, "list");
        assert_eq!(keys[2].ttl, 30);
    }

    #[test]
    fn bulk_confirmation_policy_requires_production_ack_and_resets_on_changes() {
        let ready = RedisBulkPhase::Ready { count: 3 };
        let mut confirmation = RedisBulkConfirmation::new(
            RedisBulkActionChoice::SetTtl,
            Some(60),
            "user:*".to_string(),
        );
        assert!(!confirmation.acknowledged);
        assert_eq!(confirmation.block_reason(false, false, &ready), None);
        // Read-only blocks regardless of production acknowledgement.
        assert_eq!(
            confirmation.block_reason(false, true, &ready),
            Some(RedisBulkBlock::ReadOnly)
        );
        // Production requires the explicit unchecked acknowledgment.
        assert_eq!(
            confirmation.block_reason(true, false, &ready),
            Some(RedisBulkBlock::ProductionAckRequired)
        );
        confirmation.acknowledge(true);
        assert_eq!(confirmation.block_reason(true, false, &ready), None);

        // Changing the action resets the acknowledgement.
        confirmation.set_action(RedisBulkActionChoice::Persist);
        assert!(!confirmation.acknowledged);
        assert_eq!(
            confirmation.block_reason(true, false, &ready),
            Some(RedisBulkBlock::ProductionAckRequired)
        );

        // Changing the pattern resets it again.
        confirmation.acknowledge(true);
        confirmation.set_pattern("session:*".to_string());
        assert!(!confirmation.acknowledged);
        assert_eq!(
            confirmation.block_reason(true, false, &ready),
            Some(RedisBulkBlock::ProductionAckRequired)
        );

        // Changing the TTL resets it as well, and an invalid TTL blocks.
        confirmation.set_action(RedisBulkActionChoice::SetTtl);
        confirmation.acknowledge(true);
        confirmation.set_ttl_seconds(Some(120));
        assert!(!confirmation.acknowledged);
        confirmation.acknowledge(true);
        confirmation.set_ttl_seconds(Some(0));
        assert_eq!(
            confirmation.block_reason(false, false, &ready),
            Some(RedisBulkBlock::InvalidTtl)
        );

        // Reopening the dialog creates a fresh unacknowledged confirmation.
        let reopened = RedisBulkConfirmation::new(
            RedisBulkActionChoice::Persist,
            None,
            "session:*".to_string(),
        );
        assert!(!reopened.acknowledged);
        assert_eq!(
            reopened.block_reason(true, false, &ready),
            Some(RedisBulkBlock::ProductionAckRequired)
        );
    }

    #[test]
    fn bulk_confirmation_blocks_every_non_ready_phase() {
        let confirmation = RedisBulkConfirmation::new(
            RedisBulkActionChoice::Delete,
            None,
            "user:*".to_string(),
        );
        let cases = [
            (RedisBulkPhase::Preflighting, RedisBulkBlock::PreflightPending),
            (
                RedisBulkPhase::CapExceeded {
                    count: 5001,
                    limit: 5000,
                },
                RedisBulkBlock::PreflightCapExceeded,
            ),
            (
                RedisBulkPhase::Cancelled { scanned: 12 },
                RedisBulkBlock::PreflightCancelled,
            ),
            (
                RedisBulkPhase::Failed {
                    message: "boom".to_string(),
                },
                RedisBulkBlock::PreflightFailed,
            ),
            (
                RedisBulkPhase::Ready { count: 0 },
                RedisBulkBlock::NoMatches,
            ),
            (
                RedisBulkPhase::Running {
                    processed: 1,
                    total: 2,
                },
                RedisBulkBlock::AlreadyRunning,
            ),
            (
                RedisBulkPhase::Completed {
                    summary: RedisBulkExecutionSummary::default(),
                },
                RedisBulkBlock::Finished,
            ),
        ];
        for (phase, expected) in cases {
            assert_eq!(
                confirmation.block_reason(false, false, &phase),
                Some(expected),
                "{phase:?}"
            );
        }
        assert_eq!(
            confirmation.block_reason(
                false,
                false,
                &RedisBulkPhase::Ready { count: 2 }
            ),
            None
        );
    }

    #[test]
    fn bulk_confirmation_ttl_parse_and_action_resolution() {
        assert_eq!(parse_bulk_ttl_seconds(" 60 "), Some(60));
        assert_eq!(parse_bulk_ttl_seconds("0"), None);
        assert_eq!(parse_bulk_ttl_seconds("-1"), None);
        assert_eq!(parse_bulk_ttl_seconds("abc"), None);

        let set_ttl = RedisBulkConfirmation::new(
            RedisBulkActionChoice::SetTtl,
            Some(45),
            "*".to_string(),
        );
        assert_eq!(
            set_ttl.resolved_action(),
            Ok(RedisBulkAction::SetTtl { seconds: 45 })
        );
        let persist = RedisBulkConfirmation::new(
            RedisBulkActionChoice::Persist,
            None,
            "*".to_string(),
        );
        assert_eq!(persist.resolved_action(), Ok(RedisBulkAction::Persist));
        let delete = RedisBulkConfirmation::new(
            RedisBulkActionChoice::Delete,
            None,
            "*".to_string(),
        );
        assert_eq!(delete.resolved_action(), Ok(RedisBulkAction::Delete));
    }
}
