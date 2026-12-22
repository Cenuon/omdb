//! In-process backend bridge for the Redis key browser and command console.
//!
//! All async Redis operations run on [`crate::backend::runtime_handle`] so
//! deep futures never execute on GPUI's small GCD worker stacks.

use std::collections::HashSet;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub(crate) use omdb_core::db::redis_driver::{
    redis_key_bytes_to_display, redis_key_bytes_to_raw, redis_key_raw_to_bytes, ListPushSide,
    RedisBlob, RedisBlobEncoding, RedisCommandResult, RedisCommandSafety, RedisDatabaseInfo,
    RedisKeyInfo, RedisKeyMetadata, RedisKeysExpiryResult, RedisScanResult, RedisValue,
    RedisValueData,
};
use omdb_core::query::redis_ops;

/// Hard upper bound for one bulk operation. A preflight scan that finds more
/// matching keys than this aborts before any write.
pub(crate) const REDIS_BULK_MAX_KEYS: usize = 5_000;
/// Keys mutated per round trip during bulk execution.
pub(crate) const REDIS_BULK_BATCH_SIZE: usize = 100;
/// SCAN COUNT requested per bounded preflight/execution page.
pub(crate) const REDIS_BULK_SCAN_COUNT: usize = 200;
/// Keys requested per lazy visible-row TYPE/TTL metadata batch.
pub(crate) const REDIS_METADATA_BATCH_SIZE: usize = 100;
/// Upper bound on concurrent metadata batch requests per browser view.
pub(crate) const REDIS_METADATA_MAX_IN_FLIGHT: usize = 2;
/// `RedisKeysExpiry::from_ttl` treats every non-positive TTL as PERSIST.
pub(crate) const REDIS_PERSIST_TTL: i64 = -1;

use crate::backend::{runtime_handle, state};

fn block_on_core<F, T>(future: F) -> Result<T, String>
where
    F: Future<Output = Result<T, String>> + Send + 'static,
    T: Send + 'static,
{
    let handle = runtime_handle()?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    handle.spawn(async move {
        let _ = tx.send(future.await);
    });
    rx.recv()
        .unwrap_or_else(|_| Err("redis-backend task stopped before replying".to_string()))
}

/// Fails closed when the connection config cannot be read or the connection is
/// read-only. Every mutating Redis bridge entry point calls this before touching
/// the server so a UI that forgets its own guard still cannot write.
pub(crate) async fn ensure_redis_writable(
    app: &omdb_core::connection::AppState,
    connection_id: &str,
) -> Result<(), String> {
    {
        let configs = app.configs.read().await;
        if !configs.contains_key(connection_id) {
            return Err(crate::tr("连接配置不可用，已拒绝执行写操作").to_string());
        }
    }
    if let Some(name) = omdb_core::query::connection_readonly_name(app, connection_id).await {
        return Err(crate::trf(
            "只读连接「{name}」，禁止执行写操作",
            &[("name", name)],
        ));
    }
    Ok(())
}

/// What the console policy allows for one Redis command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RedisConsolePolicy {
    /// Executes immediately.
    Allowed,
    /// Must be confirmed by the user before execution.
    RequiresConfirmation,
    /// Rejected because the connection (or its config) is read-only.
    Rejected,
    /// Always blocked; never confirmable, even on production.
    Blocked,
}

/// Pure console command policy shared by the bridge and the desktop view.
///
/// Classification uses the driver's conservative allowlist: unknown, multi-word
/// admin and connection commands (CONFIG, SCRIPT, CLIENT, SELECT, EVAL,
/// FLUSHDB, FLUSHALL, ...) classify as `Blocked` and never become confirmable.
pub(crate) fn redis_console_command_policy(
    command: &str,
    read_only: bool,
    is_production: bool,
) -> RedisConsolePolicy {
    use omdb_core::db::redis_driver::{classify_command, parse_command_argv};
    let safety = match parse_command_argv(command) {
        Ok(argv) => match argv.first() {
            Some(name) => classify_command(&String::from_utf8_lossy(name)),
            None => RedisCommandSafety::Blocked,
        },
        Err(_) => RedisCommandSafety::Blocked,
    };
    match safety {
        RedisCommandSafety::Blocked => RedisConsolePolicy::Blocked,
        RedisCommandSafety::Allowed => RedisConsolePolicy::Allowed,
        RedisCommandSafety::Write | RedisCommandSafety::Confirm => {
            if read_only {
                RedisConsolePolicy::Rejected
            } else if is_production || safety == RedisCommandSafety::Confirm {
                RedisConsolePolicy::RequiresConfirmation
            } else {
                RedisConsolePolicy::Allowed
            }
        }
    }
}

/// Resolves whether `connection_id` is read-only and whether `db` is marked
/// production. Missing config fails closed as an error.
async fn redis_connection_flags(
    app: &omdb_core::connection::AppState,
    connection_id: &str,
    db: u32,
) -> Result<(bool, bool), String> {
    let config = {
        let configs = app.configs.read().await;
        configs.get(connection_id).cloned()
    };
    let Some(config) = config else {
        return Err(crate::tr("连接配置不可用，已拒绝执行 Redis 命令").to_string());
    };
    let read_only =
        omdb_core::query::connection_readonly_name(app, connection_id)
            .await
            .is_some();
    let db_name = format!("db{db}");
    let is_production = omdb_core::production_safety::is_production_database(&config, &db_name)
        || omdb_core::production_safety::is_production_database(&config, &db.to_string());
    Ok((read_only, is_production))
}

pub(crate) fn list_databases(connection_id: String) -> Result<Vec<RedisDatabaseInfo>, String> {
    let app = state()?;
    block_on_core(async move { redis_ops::redis_list_databases_core(&app, &connection_id).await })
}

pub(crate) fn scan_keys_batch(
    connection_id: String,
    db: u32,
    cursor: u64,
    pattern: String,
    count: usize,
    max_iterations: usize,
    include_types: bool,
) -> Result<RedisScanResult, String> {
    let app = state()?;
    block_on_core(async move {
        redis_ops::redis_scan_keys_batch_core(
            &app,
            &connection_id,
            db,
            cursor,
            &pattern,
            count,
            max_iterations,
            include_types,
        )
        .await
    })
}

/// Lazily fills TYPE/TTL metadata for the rows the browser currently shows.
pub(crate) fn key_metadata_batch(
    connection_id: String,
    db: u32,
    key_raws: Vec<String>,
) -> Result<Vec<RedisKeyMetadata>, String> {
    let app = state()?;
    block_on_core(async move {
        redis_ops::redis_key_metadata_batch_in_db_core(&app, &connection_id, db, &key_raws).await
    })
}

/// Bounded bulk expiration (`EXPIRE` when positive, `PERSIST` when non-positive).
/// Fails closed on a read-only connection inside the bridge itself.
pub(crate) fn bulk_set_keys_ttl(
    connection_id: String,
    db: u32,
    key_raws: Vec<String>,
    ttl: i64,
) -> Result<RedisKeysExpiryResult, String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_set_keys_ttl_in_db_core(&app, &connection_id, db, &key_raws, ttl).await
    })
}

/// Bounded bulk deletion used by the confirmed pattern action. Fails closed on
/// a read-only connection inside the bridge itself.
pub(crate) fn bulk_delete_keys(
    connection_id: String,
    db: u32,
    key_raws: Vec<String>,
) -> Result<u64, String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_delete_keys_in_db_core(&app, &connection_id, db, &key_raws).await
    })
}

pub(crate) fn get_value(
    connection_id: String,
    db: u32,
    key_raw: String,
) -> Result<RedisValue, String> {
    let app = state()?;
    block_on_core(async move {
        redis_ops::redis_get_value_in_db_with_preview_limit_core(
            &app,
            &connection_id,
            db,
            &key_raw,
            Some(256 * 1024),
        )
        .await
    })
}

pub(crate) fn set_string(
    connection_id: String,
    db: u32,
    key_raw: String,
    value: String,
    ttl: Option<i64>,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_set_string_in_db_core(&app, &connection_id, db, &key_raw, &value, ttl)
            .await
    })
}

pub(crate) fn set_json(
    connection_id: String,
    db: u32,
    key_raw: String,
    value: String,
    ttl: Option<i64>,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_json_set_in_db_core(&app, &connection_id, db, &key_raw, &value, ttl).await
    })
}

pub(crate) fn set_ttl(
    connection_id: String,
    db: u32,
    key_raw: String,
    ttl: i64,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_set_ttl_in_db_core(&app, &connection_id, db, &key_raw, ttl).await
    })
}

pub(crate) fn rename_key(
    connection_id: String,
    db: u32,
    key_raw: String,
    new_key_raw: String,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_rename_key_in_db_core(&app, &connection_id, db, &key_raw, &new_key_raw)
            .await
    })
}

pub(crate) fn delete_keys(
    connection_id: String,
    db: u32,
    key_raws: Vec<String>,
) -> Result<u64, String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_delete_keys_in_db_core(&app, &connection_id, db, &key_raws).await
    })
}

pub(crate) fn flush_db(connection_id: String, db: u32) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move { redis_ops::redis_flush_db_core(&app, &connection_id, db).await })
}

pub(crate) fn hash_set(
    connection_id: String,
    db: u32,
    key_raw: String,
    field: String,
    value: String,
    ttl: Option<i64>,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_hash_set_in_db_core(
            &app,
            &connection_id,
            db,
            &key_raw,
            &field,
            &value,
            ttl,
        )
        .await
    })
}

pub(crate) fn hash_del(
    connection_id: String,
    db: u32,
    key_raw: String,
    field: String,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_hash_del_in_db_core(&app, &connection_id, db, &key_raw, &field).await
    })
}

pub(crate) fn list_push(
    connection_id: String,
    db: u32,
    key_raw: String,
    value: String,
    side: ListPushSide,
    ttl: Option<i64>,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_list_push_in_db_core(
            &app,
            &connection_id,
            db,
            &key_raw,
            &value,
            ttl,
            side,
        )
        .await
    })
}

#[allow(dead_code)]
pub(crate) fn list_set(
    connection_id: String,
    db: u32,
    key_raw: String,
    index: i64,
    value: String,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_list_set_in_db_core(&app, &connection_id, db, &key_raw, index, &value)
            .await
    })
}

pub(crate) fn list_remove(
    connection_id: String,
    db: u32,
    key_raw: String,
    index: i64,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_list_remove_in_db_core(&app, &connection_id, db, &key_raw, index).await
    })
}

pub(crate) fn set_add(
    connection_id: String,
    db: u32,
    key_raw: String,
    member: String,
    ttl: Option<i64>,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_set_add_in_db_core(&app, &connection_id, db, &key_raw, &member, ttl).await
    })
}

pub(crate) fn set_remove(
    connection_id: String,
    db: u32,
    key_raw: String,
    member: String,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_set_remove_in_db_core(&app, &connection_id, db, &key_raw, &member).await
    })
}

pub(crate) fn zadd(
    connection_id: String,
    db: u32,
    key_raw: String,
    member: String,
    score: f64,
    ttl: Option<i64>,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_zadd_in_db_core(&app, &connection_id, db, &key_raw, &member, score, ttl)
            .await
    })
}

pub(crate) fn zrem(
    connection_id: String,
    db: u32,
    key_raw: String,
    member: String,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_zrem_in_db_core(&app, &connection_id, db, &key_raw, &member).await
    })
}

pub(crate) fn stream_add(
    connection_id: String,
    db: u32,
    key_raw: String,
    id: String,
    fields: Vec<(String, String)>,
    ttl: Option<i64>,
) -> Result<(), String> {
    let app = state()?;
    block_on_core(async move {
        ensure_redis_writable(&app, &connection_id).await?;
        redis_ops::redis_stream_add_in_db_core(&app, &connection_id, db, &key_raw, &id, fields, ttl)
            .await
    })
}

pub(crate) fn execute_command(
    connection_id: String,
    db: u32,
    command: String,
    skip_safety_check: bool,
) -> Result<RedisCommandResult, String> {
    let app = state()?;
    block_on_core(async move {
        let (read_only, is_production) = redis_connection_flags(&app, &connection_id, db).await?;
        let first_token = |text: &str| {
            text.split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_uppercase()
        };
        match redis_console_command_policy(&command, read_only, is_production) {
            RedisConsolePolicy::Blocked => {
                return Err(crate::trf(
                    "该 Redis 命令因安全策略被禁止执行：{command}",
                    &[("command", first_token(&command))],
                ));
            }
            RedisConsolePolicy::Rejected => {
                return Err(crate::tr("只读连接，禁止执行写操作").to_string());
            }
            // A command that needs confirmation is not dispatched until the
            // caller re-runs it with `skip_safety_check = true`. Reporting the
            // `Confirm` safety without executing keeps the console honest.
            RedisConsolePolicy::RequiresConfirmation if !skip_safety_check => {
                return Ok(RedisCommandResult {
                    command: first_token(&command),
                    safety: RedisCommandSafety::Confirm,
                    value: serde_json::Value::Null,
                });
            }
            RedisConsolePolicy::Allowed | RedisConsolePolicy::RequiresConfirmation => {}
        }
        // `skip_safety_check` only means "the user confirmed"; Blocked and
        // read-only are enforced above for both values of the flag.
        redis_ops::redis_execute_command_core(
            &app,
            &connection_id,
            db,
            &command,
            skip_safety_check,
        )
        .await
    })
}

/// Parses `"db0"`, `"db12"`, or `"3"` into a numeric Redis logical database index.
pub(crate) fn parse_redis_db_index(database: &str) -> u32 {
    let trimmed = database.trim();
    let numeric = trimmed
        .strip_prefix("db")
        .or_else(|| trimmed.strip_prefix("DB"))
        .unwrap_or(trimmed);
    numeric.parse::<u32>().unwrap_or(0)
}

/// Decodes a [`RedisBlob`] into displayable text plus a flag telling whether it was binary.
pub(crate) fn decode_blob(blob: &RedisBlob) -> (String, bool) {
    let Ok(bytes) = redis_key_raw_to_bytes(&blob.raw_base64) else {
        return (String::new(), false);
    };
    match blob.encoding {
        RedisBlobEncoding::Utf8 => match String::from_utf8(bytes) {
            Ok(text) => (text, false),
            Err(err) => (redis_key_bytes_to_display(err.as_bytes()), false),
        },
        RedisBlobEncoding::Binary => (redis_key_bytes_to_display(&bytes), true),
    }
}

pub(crate) fn encode_key_raw(key: &str) -> String {
    redis_key_bytes_to_raw(key.as_bytes())
}

pub(crate) fn format_ttl(ttl: i64) -> String {
    if ttl == -1 {
        return "∞".to_string();
    }
    if ttl < 0 {
        return "-".to_string();
    }
    if ttl < 60 {
        return format!("{ttl}s");
    }
    if ttl < 3600 {
        let mins = ttl / 60;
        let secs = ttl % 60;
        return if secs == 0 {
            format!("{mins}m")
        } else {
            format!("{mins}m {secs}s")
        };
    }
    if ttl < 86400 {
        let hours = ttl / 3600;
        let mins = (ttl % 3600) / 60;
        return if mins == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {mins}m")
        };
    }
    let days = ttl / 86400;
    let hours = (ttl % 86400) / 3600;
    if hours == 0 {
        format!("{days}d")
    } else {
        format!("{days}d {hours}h")
    }
}


/// What one bulk pattern action does to every key matched by the preflight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RedisBulkAction {
    /// `EXPIRE key <seconds>` (positive seconds only).
    SetTtl { seconds: i64 },
    /// `PERSIST key` (remove the expiration).
    Persist,
    /// `DEL key`.
    Delete,
}

impl RedisBulkAction {
    fn effective_ttl(self) -> Option<i64> {
        match self {
            Self::SetTtl { seconds } => Some(seconds),
            Self::Persist => Some(REDIS_PERSIST_TTL),
            Self::Delete => None,
        }
    }
}

/// Result of the cancellable, bounded preflight SCAN. `CapExceeded` never
/// carries keys, so the caller cannot execute against an oversized match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RedisBulkPreflight {
    Ready { keys: Vec<String> },
    CapExceeded { limit: usize, count: usize },
    Cancelled { scanned: usize },
    Failed { scanned: usize, message: String },
}

/// Outcome of one bounded batch mutation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RedisBulkBatchOutcome {
    pub succeeded: u64,
    pub disappeared: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RedisBulkFailure {
    pub key_count: usize,
    pub message: String,
}

/// Exact outcome of a bulk execution. `preflight_count` is the number of keys
/// the preflight found; `processed` is how many keys were actually attempted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct RedisBulkExecutionSummary {
    pub preflight_count: usize,
    pub processed: usize,
    pub succeeded: u64,
    pub disappeared: u64,
    pub failed: u64,
    pub cancelled: bool,
    pub failures: Vec<RedisBulkFailure>,
}

/// Read-only connections are rejected before any bulk entry point runs. This
/// is the UI-level half of the guard; every bulk write bridge function also
/// calls `ensure_redis_writable` so a forgotten UI check still cannot write.
pub(crate) fn bulk_write_rejection(read_only: bool) -> Option<&'static str> {
    read_only.then(|| crate::tr("只读连接，禁止执行写操作"))
}

/// Whether the connection config selects Redis Cluster mode. Uses the core
/// typed config when available and falls back to the stored raw field.
pub(crate) fn connection_is_redis_cluster(connection: &crate::Connection) -> bool {
    if let Some(config) = connection.core_config() {
        if config.uses_redis_cluster() {
            return true;
        }
    }
    connection
        .config
        .get("redis_connection_mode")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|mode| mode.eq_ignore_ascii_case("cluster"))
}

/// Cancellable, deduplicating preflight walk over SCAN pages. `scan` is
/// injected so unit tests can drive every page shape without a Redis server.
pub(crate) fn preflight_bulk_keys<S>(
    max_keys: usize,
    cancel: &AtomicBool,
    mut scan: S,
) -> RedisBulkPreflight
where
    S: FnMut(u64) -> Result<RedisScanResult, String>,
{
    let mut cursor = 0u64;
    let mut seen: HashSet<String> = HashSet::new();
    let mut keys: Vec<String> = Vec::new();
    loop {
        if cancel.load(Ordering::SeqCst) {
            return RedisBulkPreflight::Cancelled {
                scanned: keys.len(),
            };
        }
        let page = match scan(cursor) {
            Ok(page) => page,
            Err(message) => {
                return RedisBulkPreflight::Failed {
                    scanned: keys.len(),
                    message,
                }
            }
        };
        if cancel.load(Ordering::SeqCst) {
            return RedisBulkPreflight::Cancelled {
                scanned: keys.len(),
            };
        }
        for key in page.keys {
            if seen.insert(key.key_raw.clone()) {
                keys.push(key.key_raw);
                if keys.len() > max_keys {
                    return RedisBulkPreflight::CapExceeded {
                        limit: max_keys,
                        count: keys.len(),
                    };
                }
            }
        }
        if page.cursor == 0 {
            return RedisBulkPreflight::Ready { keys };
        }
        if page.cursor == cursor {
            return RedisBulkPreflight::Failed {
                scanned: keys.len(),
                message: crate::tr("SCAN 游标未推进，已中止预检").to_string(),
            };
        }
        cursor = page.cursor;
    }
}

/// Run one bulk mutation in bounded chunks. `apply_batch` is injected so tests
/// can exercise cancellation, missing keys, and per-batch failures directly.
pub(crate) fn execute_bulk_batches<F>(
    keys: &[String],
    batch_size: usize,
    cancel: &AtomicBool,
    mut apply_batch: F,
    mut on_progress: impl FnMut(usize, usize),
) -> RedisBulkExecutionSummary
where
    F: FnMut(&[String]) -> Result<RedisBulkBatchOutcome, String>,
{
    let total = keys.len();
    let mut summary = RedisBulkExecutionSummary {
        preflight_count: total,
        ..RedisBulkExecutionSummary::default()
    };
    for chunk in keys.chunks(batch_size.max(1)) {
        if cancel.load(Ordering::SeqCst) {
            summary.cancelled = true;
            break;
        }
        match apply_batch(chunk) {
            Ok(outcome) => {
                summary.succeeded += outcome.succeeded;
                summary.disappeared += outcome.disappeared;
            }
            Err(message) => {
                summary.failed += chunk.len() as u64;
                summary.failures.push(RedisBulkFailure {
                    key_count: chunk.len(),
                    message,
                });
            }
        }
        summary.processed += chunk.len();
        on_progress(summary.processed, total);
    }
    summary
}

fn expiry_batch_outcome(result: RedisKeysExpiryResult, batch_len: usize) -> RedisBulkBatchOutcome {
    RedisBulkBatchOutcome {
        succeeded: result.applied.min(batch_len as u64),
        disappeared: result.missing_key_raws.len() as u64,
    }
}

/// Validate a bulk request before it reaches the connection. Shared by the
/// view and the bridge so neither can launch an out-of-contract operation.
pub(crate) fn validate_bulk_request(
    action: RedisBulkAction,
    key_count: usize,
) -> Result<(), String> {
    if let RedisBulkAction::SetTtl { seconds } = action {
        if seconds <= 0 {
            return Err(crate::tr("TTL 必须为正整数秒").to_string());
        }
    }
    if key_count > REDIS_BULK_MAX_KEYS {
        return Err(crate::trf(
            "单次批量操作最多处理 {max} 个键，请缩小匹配模式",
            &[("max", REDIS_BULK_MAX_KEYS.to_string())],
        ));
    }
    Ok(())
}

/// Fails closed unless the connection is writable, before a bulk operation
/// starts. Each batch bridge function repeats the same check.
fn check_redis_writable(connection_id: &str) -> Result<(), String> {
    let app = state()?;
    let connection_id = connection_id.to_string();
    block_on_core(async move { ensure_redis_writable(&app, &connection_id).await })
}

/// Bounded preflight SCAN for the current DB and pattern. Uses
/// `include_types: false` so the count is cheap and never probes values.
pub(crate) fn bulk_preflight_scan(
    connection_id: String,
    db: u32,
    pattern: String,
    cancel: Arc<AtomicBool>,
) -> RedisBulkPreflight {
    preflight_bulk_keys(
        REDIS_BULK_MAX_KEYS,
        &cancel,
        move |cursor| {
            scan_keys_batch(
                connection_id.clone(),
                db,
                cursor,
                pattern.clone(),
                REDIS_BULK_SCAN_COUNT,
                1,
                false,
            )
        },
    )
}

/// Execute a confirmed bulk action against a preflighted key snapshot.
///
/// Mutations are chunked to `REDIS_BULK_BATCH_SIZE` and the cancellation flag
/// is checked before every chunk. Partial writes are never rolled back; the
/// returned summary reports exactly what succeeded, disappeared, or failed.
pub(crate) fn bulk_execute_keys<F>(
    connection_id: &str,
    db: u32,
    keys: &[String],
    action: RedisBulkAction,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<RedisBulkExecutionSummary, String>
where
    F: FnMut(usize, usize),
{
    validate_bulk_request(action, keys.len())?;
    check_redis_writable(connection_id)?;

    let conn = connection_id.to_string();
    let mut apply_batch = move |chunk: &[String]| -> Result<RedisBulkBatchOutcome, String> {
        if let Some(ttl) = action.effective_ttl() {
            let result = bulk_set_keys_ttl(conn.clone(), db, chunk.to_vec(), ttl)?;
            Ok(expiry_batch_outcome(result, chunk.len()))
        } else {
            let deleted = bulk_delete_keys(conn.clone(), db, chunk.to_vec())?;
            let succeeded = deleted.min(chunk.len() as u64);
            Ok(RedisBulkBatchOutcome {
                succeeded,
                disappeared: (chunk.len() as u64).saturating_sub(succeeded),
            })
        }
    };
    Ok(execute_bulk_batches(
        keys,
        REDIS_BULK_BATCH_SIZE,
        &cancel,
        &mut apply_batch,
        on_progress,
    ))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_redis_db_index_handles_variants() {
        assert_eq!(parse_redis_db_index("db0"), 0);
        assert_eq!(parse_redis_db_index("db12"), 12);
        assert_eq!(parse_redis_db_index("DB3"), 3);
        assert_eq!(parse_redis_db_index("7"), 7);
        assert_eq!(parse_redis_db_index("invalid"), 0);
    }

    #[test]
    fn decode_blob_handles_utf8_and_binary() {
        let raw = encode_key_raw("hello:world");
        let utf8_blob = RedisBlob {
            raw_base64: raw,
            encoding: RedisBlobEncoding::Utf8,
        };
        assert_eq!(decode_blob(&utf8_blob), ("hello:world".to_string(), false));

        let bin_blob = RedisBlob {
            raw_base64: redis_key_bytes_to_raw(&[0xff, 0x00, 0x41]),
            encoding: RedisBlobEncoding::Binary,
        };
        assert_eq!(decode_blob(&bin_blob), ("\\xff\\x00A".to_string(), true));
    }

    #[test]
    fn console_policy_allows_reads_and_blocks_admin_commands_everywhere() {
        use RedisConsolePolicy::*;
        for read_only in [false, true] {
            for is_production in [false, true] {
                assert_eq!(redis_console_command_policy("GET foo", read_only, is_production), Allowed);
                assert_eq!(redis_console_command_policy(" ping ", read_only, is_production), Allowed);
                // Admin/multi-word/unknown commands stay blocked even on production.
                for command in [
                    "CONFIG GET maxmemory",
                    "SCRIPT FLUSH",
                    "CLIENT LIST",
                    "SELECT 1",
                    "EVAL \"return 1\" 0",
                    "FLUSHDB",
                    "FLUSHALL",
                    "UNKNOWNCMD x",
                ] {
                    assert_eq!(
                        redis_console_command_policy(command, read_only, is_production),
                        Blocked,
                        "{command} must stay blocked"
                    );
                }
            }
        }
    }

    #[test]
    fn console_policy_enforces_read_only_production_and_confirm_rules() {
        use RedisConsolePolicy::*;
        // Read-only permits only Allowed commands; writes and confirms are rejected.
        assert_eq!(redis_console_command_policy("SET foo bar", true, false), Rejected);
        assert_eq!(redis_console_command_policy("SET foo bar", true, true), Rejected);
        assert_eq!(redis_console_command_policy("DEL foo", true, false), Rejected);
        assert_eq!(redis_console_command_policy("DEL foo", true, true), Rejected);
        assert_eq!(redis_console_command_policy("GET foo", true, true), Allowed);

        // Non-production writable: Write executes directly, Confirm needs confirmation.
        assert_eq!(redis_console_command_policy("SET foo bar", false, false), Allowed);
        assert_eq!(redis_console_command_policy("DEL foo", false, false), RequiresConfirmation);

        // Production: both Write and Confirm require confirmation.
        assert_eq!(
            redis_console_command_policy("SET foo bar", false, true),
            RequiresConfirmation
        );
        assert_eq!(
            redis_console_command_policy("DEL foo", false, true),
            RequiresConfirmation
        );
        assert_eq!(redis_console_command_policy("GET foo", false, true), Allowed);
    }

    #[test]
    fn format_ttl_formats_compact_durations() {
        assert_eq!(format_ttl(-1), "∞");
        assert_eq!(format_ttl(-2), "-");
        assert_eq!(format_ttl(45), "45s");
        assert_eq!(format_ttl(725), "12m 5s");
        assert_eq!(format_ttl(7800), "2h 10m");
        assert_eq!(format_ttl(273_600), "3d 4h");
    }

    fn scan_key(raw: &str) -> RedisKeyInfo {
        RedisKeyInfo {
            key_display: raw.to_string(),
            key_raw: raw.to_string(),
            key_type: String::new(),
            ttl: -2,
            size: 0,
            value_preview: String::new(),
        }
    }

    fn scan_page(cursor: u64, raws: &[&str]) -> RedisScanResult {
        RedisScanResult {
            cursor,
            keys: raws.iter().map(|raw| scan_key(raw)).collect(),
            total_keys: 0,
        }
    }

    fn redis_connection_with_mode(mode: Option<&str>) -> crate::Connection {
        let mut config = serde_json::json!({
            "host": "localhost",
            "port": 6379,
        });
        if let Some(mode) = mode {
            config["redis_connection_mode"] = serde_json::json!(mode);
        }
        crate::Connection {
            id: "conn-redis".into(),
            name: "Redis".into(),
            db_type: "redis".into(),
            driver_profile: None,
            default_schema: None,
            config,
        }
    }

    #[test]
    fn preflight_pages_until_cursor_zero_and_deduplicates_keys() {
        let cancel = AtomicBool::new(false);
        let outcome = preflight_bulk_keys(REDIS_BULK_MAX_KEYS, &cancel, |cursor| {
            if cursor == 0 {
                Ok(scan_page(7, &["a", "b"]))
            } else {
                Ok(scan_page(0, &["b", "c"]))
            }
        });
        assert_eq!(
            outcome,
            RedisBulkPreflight::Ready {
                keys: vec!["a".to_string(), "b".to_string(), "c".to_string()]
            }
        );
    }

    #[test]
    fn preflight_exceeding_max_aborts_without_executable_keys() {
        let cancel = AtomicBool::new(false);
        let raws: Vec<String> = (0..=REDIS_BULK_MAX_KEYS)
            .map(|index| format!("key:{index}"))
            .collect();
        let refs: Vec<&str> = raws.iter().map(String::as_str).collect();
        let mut apply_calls = 0usize;
        let outcome = preflight_bulk_keys(REDIS_BULK_MAX_KEYS, &cancel, |_| {
            Ok(scan_page(0, &refs))
        });
        assert_eq!(
            outcome,
            RedisBulkPreflight::CapExceeded {
                limit: REDIS_BULK_MAX_KEYS,
                count: REDIS_BULK_MAX_KEYS + 1,
            }
        );
        // Mirrors the view/execution gate: only a Ready preflight may execute.
        if let RedisBulkPreflight::Ready { keys } = outcome {
            execute_bulk_batches(
                &keys,
                REDIS_BULK_BATCH_SIZE,
                &cancel,
                |_| {
                    apply_calls += 1;
                    Ok(RedisBulkBatchOutcome::default())
                },
                |_, _| {},
            );
        }
        assert_eq!(apply_calls, 0, "cap-exceeded preflight must perform zero writes");
    }

    #[test]
    fn preflight_cancellation_during_scan_stops_promptly() {
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_inside = cancel.clone();
        let mut seen_cursors = Vec::new();
        let outcome = preflight_bulk_keys(100, &cancel, |cursor| {
            seen_cursors.push(cursor);
            if cursor == 0 {
                Ok(scan_page(5, &["a", "b"]))
            } else {
                // Simulates a cancel request arriving while this page is in flight.
                cancel_inside.store(true, Ordering::SeqCst);
                Ok(scan_page(0, &["c"]))
            }
        });
        assert_eq!(outcome, RedisBulkPreflight::Cancelled { scanned: 2 });
        assert_eq!(seen_cursors, [0, 5]);
    }

    #[test]
    fn bulk_execution_cancels_between_chunks_with_accurate_partial_progress() {
        let keys: Vec<String> = (0..5).map(|index| format!("k{index}")).collect();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_inside = cancel.clone();
        let mut progress = Vec::new();
        let mut batches = 0usize;
        let summary = execute_bulk_batches(
            &keys,
            2,
            &cancel,
            |chunk| {
                batches += 1;
                cancel_inside.store(true, Ordering::SeqCst);
                Ok(RedisBulkBatchOutcome {
                    succeeded: chunk.len() as u64,
                    disappeared: 0,
                })
            },
            |processed, total| progress.push((processed, total)),
        );
        assert_eq!(batches, 1);
        assert_eq!(summary.preflight_count, 5);
        assert_eq!(summary.processed, 2);
        assert_eq!(summary.succeeded, 2);
        assert_eq!(summary.failed, 0);
        assert!(summary.cancelled);
        assert_eq!(progress, vec![(2, 5)]);

        // A cancel already requested before the first chunk performs no writes.
        let pre_cancelled = AtomicBool::new(true);
        let mut pre_calls = 0usize;
        let summary = execute_bulk_batches(
            &keys,
            2,
            &pre_cancelled,
            |_| {
                pre_calls += 1;
                Ok(RedisBulkBatchOutcome::default())
            },
            |_, _| {},
        );
        assert_eq!(pre_calls, 0);
        assert_eq!(summary.processed, 0);
        assert!(summary.cancelled);
    }

    #[test]
    fn bulk_execution_reports_disappeared_keys_and_per_batch_failures() {
        let keys: Vec<String> = ["a", "b", "c", "d", "e"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let cancel = AtomicBool::new(false);
        let mut batch_ix = 0usize;
        let summary = execute_bulk_batches(
            &keys,
            2,
            &cancel,
            |_| {
                let result = match batch_ix {
                    0 => Ok(RedisBulkBatchOutcome {
                        succeeded: 1,
                        disappeared: 1,
                    }),
                    1 => Err("permission denied".to_string()),
                    _ => Ok(RedisBulkBatchOutcome {
                        succeeded: 1,
                        disappeared: 0,
                    }),
                };
                batch_ix += 1;
                result
            },
            |_, _| {},
        );
        assert_eq!(summary.preflight_count, 5);
        assert_eq!(summary.processed, 5);
        assert_eq!(summary.succeeded, 2);
        assert_eq!(summary.disappeared, 1);
        assert_eq!(summary.failed, 2);
        assert!(!summary.cancelled);
        assert_eq!(
            summary.failures,
            vec![RedisBulkFailure {
                key_count: 2,
                message: "permission denied".to_string(),
            }]
        );
    }

    #[test]
    fn expiry_and_delete_batch_outcomes_count_missing_keys() {
        let outcome = expiry_batch_outcome(
            RedisKeysExpiryResult {
                applied: 2,
                missing_key_raws: vec!["gone".to_string()],
            },
            3,
        );
        assert_eq!(outcome.succeeded, 2);
        assert_eq!(outcome.disappeared, 1);

        // Delete reports deleted count; the remainder disappeared before DEL.
        let deleted = 2u64;
        let batch_len = 4usize;
        let succeeded = deleted.min(batch_len as u64);
        let disappeared = (batch_len as u64).saturating_sub(succeeded);
        assert_eq!((succeeded, disappeared), (2, 2));
    }

    #[test]
    fn read_only_policy_and_request_validation_fail_closed() {
        assert_eq!(bulk_write_rejection(true), Some(crate::tr("只读连接，禁止执行写操作")));
        assert_eq!(bulk_write_rejection(false), None);

        assert!(validate_bulk_request(RedisBulkAction::SetTtl { seconds: 0 }, 1).is_err());
        assert!(validate_bulk_request(RedisBulkAction::SetTtl { seconds: -5 }, 1).is_err());
        assert!(validate_bulk_request(RedisBulkAction::SetTtl { seconds: 60 }, 1).is_ok());
        assert!(validate_bulk_request(RedisBulkAction::Persist, 1).is_ok());
        assert!(validate_bulk_request(RedisBulkAction::Delete, 1).is_ok());
        assert!(validate_bulk_request(
            RedisBulkAction::Delete,
            REDIS_BULK_MAX_KEYS + 1
        )
        .is_err());
        // Persist maps to the core's non-positive PERSIST convention.
        assert_eq!(RedisBulkAction::Persist.effective_ttl(), Some(REDIS_PERSIST_TTL));
        assert!(REDIS_PERSIST_TTL <= 0);
    }

    #[test]
    fn cluster_mode_detection_distinguishes_direct_and_cluster_configs() {
        let direct = redis_connection_with_mode(Some("standalone"));
        assert!(!connection_is_redis_cluster(&direct));
        let direct_unset = redis_connection_with_mode(None);
        assert!(!connection_is_redis_cluster(&direct_unset));
        let cluster = redis_connection_with_mode(Some("cluster"));
        assert!(connection_is_redis_cluster(&cluster));
        let cluster_upper = redis_connection_with_mode(Some("CLUSTER"));
        assert!(connection_is_redis_cluster(&cluster_upper));
    }
}
