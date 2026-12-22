//! Dialect-specific SQL helpers for table actions and SQL dumps.
//!
//! The desktop historically assumed MySQL syntax (`CREATE TABLE ... LIKE`,
//! `{command} TABLE ...`, backtick-backed GRANT templates, and string-only dump
//! literals). Every helper here is pure and unit-tested so the UI actions can
//! stay thin and the dialect rules can be verified without a live database.

/// SQL dialect families that share table-copy / maintenance syntax.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DialectFamily {
    MySql,
    Postgres,
    Sqlite,
    SqlServer,
    Oracle,
}

/// Map a connection's `db_type` onto the SQL family whose DDL syntax we emit.
/// Non-SQL engines return `None`; callers show a localized unsupported notice.
pub(crate) fn dialect_family(db_type: &str) -> Option<DialectFamily> {
    match db_type.trim().to_ascii_lowercase().as_str() {
        "mysql" | "mariadb" | "tidb" | "oceanbase" | "polardb" | "greatsql" | "goldendb"
        | "tdsql" | "doris" | "starrocks" | "selectdb" | "databend" => {
            Some(DialectFamily::MySql)
        }
        "postgres" | "postgresql" | "cockroachdb" | "kingbase" | "opengauss" | "gaussdb"
        | "highgo" | "vastbase" | "uxdb" | "opentenbase" | "cloudberry" | "greenplum"
        | "redshift" => Some(DialectFamily::Postgres),
        "sqlite" | "turso" | "rqlite" | "d1" | "duckdb" => Some(DialectFamily::Sqlite),
        "sqlserver" | "mssql" => Some(DialectFamily::SqlServer),
        "oracle" | "dm" | "dameng" | "yashandb" | "oscar" | "oceanbase-oracle" => {
            Some(DialectFamily::Oracle)
        }
        _ => None,
    }
}

/// Dialect-aware identifier quoting. Falls back to the connection's historical
/// quote rules for engines we do not classify as SQL.
pub(crate) fn quote_ident(db_type: &str, name: &str) -> String {
    match dialect_family(db_type) {
        Some(DialectFamily::MySql) => format!("`{}`", name.replace('`', "``")),
        Some(DialectFamily::SqlServer) => format!("[{}]", name.replace(']', "]]")),
        Some(_) => format!("\"{}\"", name.replace('"', "\"\"")),
        None => match db_type.trim().to_ascii_lowercase().as_str() {
            "mysql" | "goldendb" | "databend" => format!("`{}`", name.replace('`', "``")),
            "sqlserver" => format!("[{}]", name.replace(']', "]]")),
            _ => format!("\"{}\"", name.replace('"', "\"\"")),
        },
    }
}

/// Schema-qualified table reference. SQLite has no separate schema namespace.
pub(crate) fn qualify_table(db_type: &str, schema: &str, table: &str) -> String {
    let quoted_table = quote_ident(db_type, table);
    let schema = schema.trim();
    if schema.is_empty() || dialect_family(db_type) == Some(DialectFamily::Sqlite) {
        quoted_table
    } else {
        format!("{}.{}", quote_ident(db_type, schema), quoted_table)
    }
}

// ---------------------------------------------------------------- copy table

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CopyTablePlan {
    pub(crate) create_sql: String,
    pub(crate) copy_data_sql: Option<String>,
    /// Statement that removes the newly created table if a second statement in
    /// a two-step copy (`CREATE` + `INSERT`) fails.
    pub(crate) cleanup_drop_sql: Option<String>,
    /// True when the dialect's `AS SELECT` / `SELECT INTO` copy only carries
    /// columns and data — indexes, constraints and triggers are not copied.
    pub(crate) loses_secondary_objects: bool,
}

/// Build the copy-table statements for the connection's dialect. Returns `None`
/// for engines without SQL table-copy syntax so the action can say so plainly.
pub(crate) fn copy_table_plan(
    db_type: &str,
    schema: &str,
    table: &str,
    new_name: &str,
    with_data: bool,
) -> Option<CopyTablePlan> {
    let family = dialect_family(db_type)?;
    let source = qualify_table(db_type, schema, table);
    let target = qualify_table(db_type, schema, new_name);
    let cleanup_if_exists = Some(format!("DROP TABLE IF EXISTS {target}"));
    match family {
        DialectFamily::MySql => Some(CopyTablePlan {
            create_sql: format!("CREATE TABLE {target} LIKE {source}"),
            copy_data_sql: with_data.then(|| format!("INSERT INTO {target} SELECT * FROM {source}")),
            cleanup_drop_sql: cleanup_if_exists,
            loses_secondary_objects: false,
        }),
        DialectFamily::Postgres => Some(CopyTablePlan {
            create_sql: format!("CREATE TABLE {target} (LIKE {source} INCLUDING ALL)"),
            copy_data_sql: with_data.then(|| format!("INSERT INTO {target} SELECT * FROM {source}")),
            cleanup_drop_sql: cleanup_if_exists,
            loses_secondary_objects: false,
        }),
        DialectFamily::Sqlite => Some(CopyTablePlan {
            create_sql: if with_data {
                format!("CREATE TABLE {target} AS SELECT * FROM {source}")
            } else {
                format!("CREATE TABLE {target} AS SELECT * FROM {source} WHERE 1 = 0")
            },
            copy_data_sql: None,
            cleanup_drop_sql: cleanup_if_exists,
            loses_secondary_objects: true,
        }),
        DialectFamily::SqlServer => Some(CopyTablePlan {
            create_sql: if with_data {
                format!("SELECT * INTO {target} FROM {source}")
            } else {
                format!("SELECT * INTO {target} FROM {source} WHERE 1 = 0")
            },
            copy_data_sql: None,
            cleanup_drop_sql: cleanup_if_exists,
            loses_secondary_objects: true,
        }),
        DialectFamily::Oracle => Some(CopyTablePlan {
            create_sql: if with_data {
                format!("CREATE TABLE {target} AS SELECT * FROM {source}")
            } else {
                format!("CREATE TABLE {target} AS SELECT * FROM {source} WHERE 1 = 0")
            },
            copy_data_sql: None,
            // Oracle has no DROP TABLE IF EXISTS; the table is known to exist
            // because the CREATE AS SELECT just created it.
            cleanup_drop_sql: Some(format!("DROP TABLE {target}")),
            loses_secondary_objects: true,
        }),
    }
}

// ------------------------------------------------------------ maintain table

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MaintainSpec {
    pub(crate) sql: String,
    /// Whether the statement is safe on a read-only connection.
    pub(crate) is_read_only_safe: bool,
}

/// Resolve a maintenance command (`OPTIMIZE` / `ANALYZE` / `CHECK`) to
/// dialect-specific SQL. `None` means the engine has no equivalent command.
pub(crate) fn maintain_table_sql(
    db_type: &str,
    schema: &str,
    table: &str,
    command: &str,
) -> Option<MaintainSpec> {
    let family = dialect_family(db_type)?;
    let qualified = qualify_table(db_type, schema, table);
    match (family, command.trim().to_ascii_uppercase().as_str()) {
        (DialectFamily::MySql, "OPTIMIZE") => Some(MaintainSpec {
            sql: format!("OPTIMIZE TABLE {qualified}"),
            is_read_only_safe: false,
        }),
        (DialectFamily::MySql, "ANALYZE") => Some(MaintainSpec {
            sql: format!("ANALYZE TABLE {qualified}"),
            is_read_only_safe: false,
        }),
        (DialectFamily::MySql, "CHECK") => Some(MaintainSpec {
            sql: format!("CHECK TABLE {qualified}"),
            is_read_only_safe: true,
        }),
        (DialectFamily::Postgres, "OPTIMIZE") => Some(MaintainSpec {
            sql: format!("VACUUM {qualified}"),
            is_read_only_safe: false,
        }),
        (DialectFamily::Postgres, "ANALYZE") => Some(MaintainSpec {
            sql: format!("ANALYZE {qualified}"),
            is_read_only_safe: false,
        }),
        (DialectFamily::Postgres, "CHECK") => None,
        (DialectFamily::Sqlite, "OPTIMIZE") => Some(MaintainSpec {
            sql: "VACUUM".to_string(),
            is_read_only_safe: false,
        }),
        (DialectFamily::Sqlite, "ANALYZE") => Some(MaintainSpec {
            sql: format!("ANALYZE {qualified}"),
            is_read_only_safe: false,
        }),
        (DialectFamily::Sqlite, "CHECK") => Some(MaintainSpec {
            sql: "PRAGMA integrity_check".to_string(),
            is_read_only_safe: true,
        }),
        (DialectFamily::SqlServer, "OPTIMIZE") => Some(MaintainSpec {
            sql: format!("ALTER INDEX ALL ON {qualified} REBUILD"),
            is_read_only_safe: false,
        }),
        (DialectFamily::SqlServer, "ANALYZE") => Some(MaintainSpec {
            sql: format!("UPDATE STATISTICS {qualified}"),
            is_read_only_safe: false,
        }),
        (DialectFamily::SqlServer, "CHECK") => Some(MaintainSpec {
            // DBCC CHECKTABLE requires VIEW DEFINITION / admin-level rights
            // and can take locks, so it is NOT treated as read-only safe.
            sql: format!("DBCC CHECKTABLE ('{}')", qualified.replace('\'', "''")),
            is_read_only_safe: false,
        }),
        (DialectFamily::Oracle, "ANALYZE") => Some(MaintainSpec {
            sql: format!("ANALYZE TABLE {qualified} COMPUTE STATISTICS"),
            is_read_only_safe: false,
        }),
        (DialectFamily::Oracle, "OPTIMIZE") | (DialectFamily::Oracle, "CHECK") => None,
        _ => None,
    }
}

// --------------------------------------------------------- privileges script

/// Dialect-appropriate GRANT template. Uses neutral placeholders instead of
/// inventing a MySQL-only `'user'@'%'` account; the SQL preview marks the
/// placeholder so the operator replaces it before running.
pub(crate) fn table_privileges_sql(db_type: &str, schema: &str, table: &str) -> Option<String> {
    let family = dialect_family(db_type)?;
    let qualified = qualify_table(db_type, schema, table);
    match family {
        DialectFamily::MySql => Some(format!(
            "-- 请将 <role_or_user> 与 <host> 替换为实际账号后再执行\nGRANT SELECT, INSERT, UPDATE, DELETE ON {qualified} TO '<role_or_user>'@'<host>';\n"
        )),
        DialectFamily::Postgres => Some(format!(
            "-- 请将 <role_or_user> 替换为实际角色后再执行\nGRANT SELECT, INSERT, UPDATE, DELETE ON TABLE {qualified} TO <role_or_user>;\n"
        )),
        DialectFamily::SqlServer => Some(format!(
            "-- 请将 <role_or_user> 替换为实际登录名或角色后再执行\nGRANT SELECT, INSERT, UPDATE, DELETE ON {qualified} TO [<role_or_user>];\n"
        )),
        DialectFamily::Oracle => Some(format!(
            "-- 请将 <role_or_user> 替换为实际用户或角色后再执行\nGRANT SELECT, INSERT, UPDATE, DELETE ON {qualified} TO <role_or_user>;\n"
        )),
        DialectFamily::Sqlite => None,
    }
}

// ---------------------------------------------------------------- SQL dumps

fn family_bool_literal(family: Option<DialectFamily>, value: bool) -> &'static str {
    match family {
        Some(DialectFamily::MySql) | Some(DialectFamily::Sqlite) | Some(DialectFamily::SqlServer) => {
            if value {
                "1"
            } else {
                "0"
            }
        }
        _ => {
            if value {
                "TRUE"
            } else {
                "FALSE"
            }
        }
    }
}

fn is_numeric_column_type(column_type: &str) -> bool {
    let ty = column_type.to_ascii_lowercase();
    [
        "int", "numeric", "decimal", "number", "float", "double", "real", "serial", "money",
        "dec",
    ]
    .iter()
    .any(|needle| ty.contains(needle))
}

fn is_boolean_column_type(column_type: &str) -> bool {
    let ty = column_type.to_ascii_lowercase();
    ty == "bool" || ty == "boolean" || ty == "bit" || ty.starts_with("bit(")
}

fn is_plain_number_literal(text: &str) -> bool {
    if text.is_empty() || text.trim() != text {
        return false;
    }
    // Integers (including big decimals carried as strings by the JS-safe
    // serializer) and finite floats are emitted unquoted; everything else stays
    // a quoted string so identifiers that happen to look numeric keep their
    // original text.
    if text.parse::<i128>().is_ok() || text.parse::<u128>().is_ok() {
        return true;
    }
    text.parse::<f64>().is_ok_and(|value| value.is_finite())
        && text
            .bytes()
            .any(|byte| byte.is_ascii_digit())
}

/// SQL string literal escaping for the target dialect. MySQL-family servers
/// interpret backslash escapes, so every backslash is doubled there; other
/// engines only need standard `''` quote doubling.
pub(crate) fn quote_sql_string(text: &str, db_type: &str) -> String {
    let is_mysql = dialect_family(db_type) == Some(DialectFamily::MySql);
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for ch in text.chars() {
        match ch {
            '\'' => out.push_str("''"),
            '\\' if is_mysql => out.push_str("\\\\"),
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

/// Format one raw JSON cell as a dialect- and type-aware SQL literal.
///
/// Taking the raw `serde_json::Value` (instead of the grid's display string) is
/// deliberate: a real SQL NULL stays `NULL`, while the three-character string
/// `"NULL"` is emitted as `'NULL'`.
pub(crate) fn dump_literal(value: &serde_json::Value, column_type: &str, db_type: &str) -> String {
    let family = dialect_family(db_type);
    match value {
        serde_json::Value::Null => "NULL".to_string(),
        serde_json::Value::Bool(flag) => family_bool_literal(family, *flag).to_string(),
        serde_json::Value::Number(number) => number.to_string(),
        serde_json::Value::String(text) => {
            if is_numeric_column_type(column_type) && is_plain_number_literal(text) {
                return text.clone();
            }
            if is_boolean_column_type(column_type) {
                let lower = text.trim().to_ascii_lowercase();
                if matches!(lower.as_str(), "true" | "t") {
                    return family_bool_literal(family, true).to_string();
                }
                if matches!(lower.as_str(), "false" | "f") {
                    return family_bool_literal(family, false).to_string();
                }
            }
            quote_sql_string(text, db_type)
        }
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
            let rendered = serde_json::to_string(value).unwrap_or_else(|_| value.to_string());
            quote_sql_string(&rendered, db_type)
        }
    }
}

/// One `INSERT` statement for a raw JSON row.
pub(crate) fn dump_insert_sql(
    db_type: &str,
    schema: &str,
    table: &str,
    columns: &[String],
    column_types: &[String],
    row: &[serde_json::Value],
) -> String {
    let qualified = qualify_table(db_type, schema, table);
    let column_list = columns
        .iter()
        .map(|column| quote_ident(db_type, column))
        .collect::<Vec<_>>()
        .join(", ");
    let values = row
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let column_type = column_types.get(index).map(String::as_str).unwrap_or("");
            dump_literal(value, column_type, db_type)
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("INSERT INTO {qualified} ({column_list}) VALUES ({values});")
}

/// Dialect-valid drop statement for a dump. Oracle lacks `DROP TABLE IF EXISTS`
/// in older versions, so the statement is emitted commented with an explanation
/// rather than producing a script that fails to parse.
pub(crate) fn dump_drop_table_sql(db_type: &str, schema: &str, table: &str) -> String {
    let qualified = qualify_table(db_type, schema, table);
    match dialect_family(db_type) {
        Some(DialectFamily::Oracle) => format!(
            "-- Oracle 旧版本不支持 DROP TABLE IF EXISTS，请确认表不存在后手动执行:\n-- DROP TABLE {qualified};\n"
        ),
        _ => format!("DROP TABLE IF EXISTS {qualified};\n"),
    }
}

/// Whether a dump fetch was truncated: either the server said so, or asking
/// for `limit + 1` rows returned the extra sentinel row.
pub(crate) fn dump_rows_truncated(fetched_rows: usize, limit: usize, response_truncated: bool) -> bool {
    response_truncated || fetched_rows > limit
}

// ------------------------------------------------------ table designer DDL

/// Extract a MySQL `ON UPDATE CURRENT_TIMESTAMP[(fsp)]` clause from the
/// column's `EXTRA` metadata. Returns the normalized `ON UPDATE ...` text.
pub(crate) fn mysql_on_update_clause(extra: &str) -> Option<String> {
    let lower = extra.to_ascii_lowercase();
    let index = lower.find("on update")?;
    let tail = extra[index..].trim();
    let upper = tail.to_ascii_uppercase();
    if !upper.starts_with("ON UPDATE") {
        return None;
    }
    let rest = tail["ON UPDATE".len()..].trim();
    let rest_upper = rest.to_ascii_uppercase();
    if !rest_upper.starts_with("CURRENT_TIMESTAMP") {
        return None;
    }
    let after = &rest["CURRENT_TIMESTAMP".len()..];
    let fsp = if let Some(open) = after.find('(') {
        let close = after[open..].find(')')?;
        Some(&after[open..=open + close])
    } else {
        None
    };
    let clause = match fsp {
        Some(fsp) if fsp.chars().skip(1).take_while(|c| c.is_ascii_digit()).count() > 0 => {
            format!("ON UPDATE CURRENT_TIMESTAMP{fsp}")
        }
        _ => "ON UPDATE CURRENT_TIMESTAMP".to_string(),
    };
    Some(clause)
}

/// Escape single quotes for a T-SQL string literal passed to `EXEC sp_rename`.
/// The object identifier is schema-qualified and bracket-quoted by the caller;
/// the new name is the bare name (no quoting) as SQL Server expects.
pub(crate) fn sqlserver_sp_rename_sql(qualified_object: &str, new_name: &str, kind: &str) -> String {
    let escaped_object = qualified_object.replace('\'', "''");
    let escaped_new = new_name.replace('\'', "''");
    if kind.is_empty() {
        format!("EXEC sp_rename '{escaped_object}', '{escaped_new}'")
    } else {
        format!("EXEC sp_rename '{escaped_object}', '{escaped_new}', '{kind}'")
    }
}

/// Schema-qualified, bracket-quoted SQL Server object name for `sp_rename`.
#[cfg(test)]
pub(crate) fn sqlserver_object_name(schema: &str, object: &str) -> String {
    let schema = schema.trim();
    if schema.is_empty() {
        quote_ident("sqlserver", object)
    } else {
        format!(
            "{}.{}",
            quote_ident("sqlserver", schema),
            quote_ident("sqlserver", object)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn copy_table_sql_matches_each_dialect() {
        let mysql = copy_table_plan("mysql", "shop", "orders", "orders_copy", true).unwrap();
        assert_eq!(mysql.create_sql, "CREATE TABLE `shop`.`orders_copy` LIKE `shop`.`orders`");
        assert_eq!(
            mysql.copy_data_sql.as_deref(),
            Some("INSERT INTO `shop`.`orders_copy` SELECT * FROM `shop`.`orders`")
        );
        assert_eq!(mysql.cleanup_drop_sql.as_deref(), Some("DROP TABLE IF EXISTS `shop`.`orders_copy`"));
        assert!(!mysql.loses_secondary_objects);

        let mysql_schema_only = copy_table_plan("mysql", "shop", "orders", "orders_copy", false).unwrap();
        assert_eq!(mysql_schema_only.copy_data_sql, None);

        let pg = copy_table_plan("postgres", "public", "users", "users_copy", true).unwrap();
        assert_eq!(
            pg.create_sql,
            "CREATE TABLE \"public\".\"users_copy\" (LIKE \"public\".\"users\" INCLUDING ALL)"
        );
        assert_eq!(
            pg.copy_data_sql.as_deref(),
            Some("INSERT INTO \"public\".\"users_copy\" SELECT * FROM \"public\".\"users\"")
        );

        let sqlite = copy_table_plan("sqlite", "main", "items", "items_copy", false).unwrap();
        assert_eq!(sqlite.create_sql, "CREATE TABLE \"items_copy\" AS SELECT * FROM \"items\" WHERE 1 = 0");
        assert_eq!(sqlite.copy_data_sql, None);
        assert!(sqlite.loses_secondary_objects);
        let sqlite_data = copy_table_plan("sqlite", "", "items", "items_copy", true).unwrap();
        assert_eq!(sqlite_data.create_sql, "CREATE TABLE \"items_copy\" AS SELECT * FROM \"items\"");

        let sqlserver = copy_table_plan("sqlserver", "dbo", "items", "items_copy", true).unwrap();
        assert_eq!(sqlserver.create_sql, "SELECT * INTO [dbo].[items_copy] FROM [dbo].[items]");
        let sqlserver_schema = copy_table_plan("sqlserver", "dbo", "items", "items_copy", false).unwrap();
        assert_eq!(
            sqlserver_schema.create_sql,
            "SELECT * INTO [dbo].[items_copy] FROM [dbo].[items] WHERE 1 = 0"
        );

        let oracle = copy_table_plan("oracle", "HR", "EMP", "EMP_COPY", false).unwrap();
        assert_eq!(
            oracle.create_sql,
            "CREATE TABLE \"HR\".\"EMP_COPY\" AS SELECT * FROM \"HR\".\"EMP\" WHERE 1 = 0"
        );
        assert_eq!(oracle.cleanup_drop_sql.as_deref(), Some("DROP TABLE \"HR\".\"EMP_COPY\""));

        assert!(copy_table_plan("mongodb", "", "items", "items_copy", true).is_none());
        assert!(copy_table_plan("redis", "", "items", "items_copy", true).is_none());
    }

    #[test]
    fn maintain_table_sql_and_read_only_safety_follow_dialect() {
        let mysql_opt = maintain_table_sql("mysql", "shop", "orders", "OPTIMIZE").unwrap();
        assert_eq!(mysql_opt.sql, "OPTIMIZE TABLE `shop`.`orders`");
        assert!(!mysql_opt.is_read_only_safe);
        let mysql_check = maintain_table_sql("mysql", "shop", "orders", "CHECK").unwrap();
        assert_eq!(mysql_check.sql, "CHECK TABLE `shop`.`orders`");
        assert!(mysql_check.is_read_only_safe);

        let pg_opt = maintain_table_sql("postgres", "public", "users", "OPTIMIZE").unwrap();
        assert_eq!(pg_opt.sql, "VACUUM \"public\".\"users\"");
        let pg_check = maintain_table_sql("postgres", "public", "users", "CHECK");
        assert!(pg_check.is_none());

        let sqlite_opt = maintain_table_sql("sqlite", "", "items", "OPTIMIZE").unwrap();
        assert_eq!(sqlite_opt.sql, "VACUUM");
        assert!(!sqlite_opt.is_read_only_safe);
        let sqlite_check = maintain_table_sql("sqlite", "", "items", "CHECK").unwrap();
        assert_eq!(sqlite_check.sql, "PRAGMA integrity_check");
        assert!(sqlite_check.is_read_only_safe);

        let mssql_opt = maintain_table_sql("sqlserver", "dbo", "items", "OPTIMIZE").unwrap();
        assert_eq!(mssql_opt.sql, "ALTER INDEX ALL ON [dbo].[items] REBUILD");
        let mssql_analyze = maintain_table_sql("sqlserver", "dbo", "items", "ANALYZE").unwrap();
        assert_eq!(mssql_analyze.sql, "UPDATE STATISTICS [dbo].[items]");
        let mssql_check = maintain_table_sql("sqlserver", "dbo", "items", "CHECK").unwrap();
        assert_eq!(mssql_check.sql, "DBCC CHECKTABLE ('[dbo].[items]')");
        assert!(!mssql_check.is_read_only_safe);

        let oracle_analyze = maintain_table_sql("oracle", "HR", "EMP", "ANALYZE").unwrap();
        assert_eq!(oracle_analyze.sql, "ANALYZE TABLE \"HR\".\"EMP\" COMPUTE STATISTICS");
        assert!(!oracle_analyze.is_read_only_safe);
        assert!(maintain_table_sql("oracle", "HR", "EMP", "OPTIMIZE").is_none());
        assert!(maintain_table_sql("oracle", "HR", "EMP", "CHECK").is_none());
        assert!(maintain_table_sql("mongodb", "", "items", "CHECK").is_none());
    }

    #[test]
    fn privileges_template_uses_placeholder_per_dialect() {
        let mysql = table_privileges_sql("mysql", "shop", "orders").unwrap();
        assert!(mysql.contains("ON `shop`.`orders` TO '<role_or_user>'@'<host>'"));
        assert!(!mysql.contains("'user'@'%'"));
        let pg = table_privileges_sql("postgres", "public", "users").unwrap();
        assert!(pg.contains("ON TABLE \"public\".\"users\" TO <role_or_user>"));
        let mssql = table_privileges_sql("sqlserver", "dbo", "items").unwrap();
        assert!(mssql.contains("ON [dbo].[items] TO [<role_or_user>]"));
        let oracle = table_privileges_sql("oracle", "HR", "EMP").unwrap();
        assert!(oracle.contains("ON \"HR\".\"EMP\" TO <role_or_user>"));
        assert!(table_privileges_sql("sqlite", "", "items").is_none());
        assert!(table_privileges_sql("mongodb", "", "items").is_none());
    }

    #[test]
    fn dump_literals_distinguish_null_from_null_string_and_escape_per_dialect() {
        assert_eq!(dump_literal(&json!(null), "varchar", "mysql"), "NULL");
        assert_eq!(dump_literal(&json!("NULL"), "varchar", "mysql"), "'NULL'");
        assert_eq!(dump_literal(&json!("O'Brien"), "varchar", "postgres"), "'O''Brien'");
        assert_eq!(dump_literal(&json!("a\\b"), "varchar", "mysql"), "'a\\\\b'");
        assert_eq!(dump_literal(&json!("a\\b"), "varchar", "postgres"), "'a\\b'");
        assert_eq!(dump_literal(&json!(42), "int", "mysql"), "42");
        assert_eq!(dump_literal(&json!("123456789012345678901234"), "bigint", "mysql"), "123456789012345678901234");
        assert_eq!(dump_literal(&json!("not-a-number"), "int", "mysql"), "'not-a-number'");
        assert_eq!(dump_literal(&json!(true), "boolean", "postgres"), "TRUE");
        assert_eq!(dump_literal(&json!(true), "boolean", "mysql"), "1");
        assert_eq!(dump_literal(&json!([1, 2]), "json", "postgres"), "'[1,2]'");
        assert_eq!(
            dump_literal(&json!("a\'b\\c"), "varchar", "mariadb"),
            "'a''b\\\\c'"
        );
    }

    #[test]
    fn dump_truncation_detects_sentinel_row_and_server_flag() {
        assert!(!dump_rows_truncated(10, 10, false));
        assert!(dump_rows_truncated(11, 10, false));
        assert!(dump_rows_truncated(10, 10, true));
        assert!(!dump_rows_truncated(3, 10, false));
    }

    #[test]
    fn dump_insert_and_drop_statements_are_qualified_per_dialect() {
        let columns = vec!["id".to_string(), "name".to_string()];
        let types = vec!["int".to_string(), "varchar".to_string()];
        let row = vec![json!(1), json!("NULL")];
        assert_eq!(
            dump_insert_sql("mysql", "shop", "orders", &columns, &types, &row),
            "INSERT INTO `shop`.`orders` (`id`, `name`) VALUES (1, 'NULL');"
        );
        assert_eq!(
            dump_insert_sql("postgres", "public", "orders", &columns, &types, &row),
            "INSERT INTO \"public\".\"orders\" (\"id\", \"name\") VALUES (1, 'NULL');"
        );
        assert_eq!(
            dump_drop_table_sql("mysql", "shop", "orders"),
            "DROP TABLE IF EXISTS `shop`.`orders`;\n"
        );
        let oracle_drop = dump_drop_table_sql("oracle", "HR", "EMP");
        assert!(oracle_drop.contains("-- DROP TABLE \"HR\".\"EMP\";"));
    }

    #[test]
    fn mysql_on_update_clause_and_sp_rename_helpers() {
        assert_eq!(
            mysql_on_update_clause("DEFAULT_GENERATED on update CURRENT_TIMESTAMP(3)"),
            Some("ON UPDATE CURRENT_TIMESTAMP(3)".to_string())
        );
        assert_eq!(
            mysql_on_update_clause("auto_increment"),
            None
        );
        assert_eq!(
            sqlserver_sp_rename_sql("[dbo].[it's]", "new'name", "COLUMN"),
            "EXEC sp_rename '[dbo].[it''s]', 'new''name', 'COLUMN'"
        );
        assert_eq!(
            sqlserver_sp_rename_sql("[dbo].[it's]", "new'name", ""),
            "EXEC sp_rename '[dbo].[it''s]', 'new''name'"
        );
        assert_eq!(sqlserver_object_name("dbo", "users"), "[dbo].[users]");
        assert_eq!(sqlserver_object_name("", "users"), "[users]");
    }
}
