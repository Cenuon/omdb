//! In-process backend bridge for the Redis key browser and command console.
//!
//! All async Redis operations run on [`crate::backend::runtime_handle`] so
//! deep futures never execute on GPUI's small GCD worker stacks.

use std::future::Future;

pub(crate) use omdb_core::db::redis_driver::{
    redis_key_bytes_to_display, redis_key_bytes_to_raw, redis_key_raw_to_bytes, ListPushSide,
    RedisBlob, RedisBlobEncoding, RedisCommandResult, RedisCommandSafety, RedisDatabaseInfo,
    RedisKeyInfo, RedisScanResult, RedisValue, RedisValueData,
};
use omdb_core::query::redis_ops;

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
    fn format_ttl_formats_compact_durations() {
        assert_eq!(format_ttl(-1), "∞");
        assert_eq!(format_ttl(-2), "-");
        assert_eq!(format_ttl(45), "45s");
        assert_eq!(format_ttl(725), "12m 5s");
        assert_eq!(format_ttl(7800), "2h 10m");
        assert_eq!(format_ttl(273_600), "3d 4h");
    }
}
