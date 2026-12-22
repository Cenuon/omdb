//! Domain model, metadata adapters, validation, and dialect-aware DDL
//! generation for the Navicat-style Table Designer (`新建表` / `设计表`).

use std::collections::{HashMap, HashSet};

use crate::{ColumnMeta, ForeignKeyInfo, IndexInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DesignerDialect {
    MySql,
    Postgres,
    Sqlite,
    SqlServer,
    Oracle,
}

impl DesignerDialect {
    pub(crate) fn from_db_type(db_type: &str) -> Self {
        match db_type.to_ascii_lowercase().as_str() {
            "mysql" | "mariadb" | "tidb" | "oceanbase" | "polardb" | "greatsql" | "goldendb"
            | "tdsql" | "doris" | "starrocks" | "selectdb" | "databend" => Self::MySql,
            "postgres" | "postgresql" | "cockroachdb" | "kingbase" | "opengauss" | "gaussdb"
            | "highgo" | "vastbase" | "uxdb" | "opentenbase" | "cloudberry" | "greenplum"
            | "redshift" => Self::Postgres,
            "sqlite" | "turso" | "rqlite" | "d1" | "duckdb" => Self::Sqlite,
            "sqlserver" | "mssql" => Self::SqlServer,
            "oracle" | "dm" | "dameng" | "yashandb" | "oscar" | "oceanbase-oracle" => {
                Self::Oracle
            }
            _ => Self::Postgres,
        }
    }

    pub(crate) fn quote_ident(self, name: &str) -> String {
        let trimmed = name.trim();
        match self {
            Self::MySql => format!("`{}`", trimmed.replace('`', "``")),
            Self::SqlServer => format!("[{}]", trimmed.replace(']', "]]")),
            Self::Postgres | Self::Sqlite | Self::Oracle => {
                format!("\"{}\"", trimmed.replace('"', "\"\""))
            }
        }
    }

    pub(crate) fn qualify_table(self, schema: &str, table: &str) -> String {
        let quoted_table = self.quote_ident(table);
        let schema = schema.trim();
        if schema.is_empty() || matches!(self, Self::Sqlite) {
            quoted_table
        } else {
            format!("{}.{}", self.quote_ident(schema), quoted_table)
        }
    }

    pub(crate) fn common_types(self) -> &'static [&'static str] {
        match self {
            Self::MySql => &[
                "bigint",
                "int",
                "tinyint",
                "varchar",
                "char",
                "text",
                "longtext",
                "decimal",
                "double",
                "datetime",
                "timestamp",
                "date",
                "boolean",
                "json",
                "blob",
            ],
            Self::Postgres => &[
                "bigint",
                "bigserial",
                "integer",
                "serial",
                "smallint",
                "varchar",
                "text",
                "numeric",
                "double precision",
                "boolean",
                "timestamptz",
                "timestamp",
                "date",
                "uuid",
                "jsonb",
                "bytea",
            ],
            Self::Sqlite => &["INTEGER", "TEXT", "REAL", "BLOB", "NUMERIC"],
            Self::SqlServer => &[
                "bigint",
                "int",
                "smallint",
                "bit",
                "nvarchar",
                "varchar",
                "text",
                "decimal",
                "float",
                "datetime2",
                "date",
                "uniqueidentifier",
                "varbinary",
            ],
            Self::Oracle => &[
                "NUMBER",
                "INTEGER",
                "VARCHAR2",
                "NVARCHAR2",
                "CLOB",
                "DATE",
                "TIMESTAMP",
                "BLOB",
            ],
        }
    }

    pub(crate) fn index_kinds(self) -> &'static [IndexKind] {
        match self {
            Self::MySql => &[
                IndexKind::Normal,
                IndexKind::Unique,
                IndexKind::Fulltext,
                IndexKind::Spatial,
            ],
            Self::Postgres | Self::Sqlite | Self::SqlServer | Self::Oracle => {
                &[IndexKind::Normal, IndexKind::Unique]
            }
        }
    }

    pub(crate) fn index_methods(self) -> &'static [&'static str] {
        match self {
            Self::MySql => &["", "BTREE", "HASH"],
            Self::Postgres => &["", "BTREE", "HASH", "GIN", "GIST", "BRIN"],
            Self::Sqlite | Self::SqlServer | Self::Oracle => &[""],
        }
    }

    pub(crate) fn supports_unsigned(self) -> bool {
        matches!(self, Self::MySql)
    }

    pub(crate) fn supports_mysql_options(self) -> bool {
        matches!(self, Self::MySql)
    }

    pub(crate) fn supports_foreign_keys(self) -> bool {
        true
    }

    pub(crate) fn default_pk_column(self, row_id: u64) -> ColumnSpec {
        match self {
            Self::MySql => ColumnSpec {
                row_id,
                name: "id".to_string(),
                data_type: "bigint".to_string(),
                length: String::new(),
                decimals: String::new(),
                not_null: true,
                primary_key: true,
                auto_increment: true,
                unsigned: true,
                default_value: String::new(),
                comment: String::new(),
                extra: String::new(),
            },
            Self::Postgres => ColumnSpec {
                row_id,
                name: "id".to_string(),
                data_type: "bigserial".to_string(),
                length: String::new(),
                decimals: String::new(),
                not_null: true,
                primary_key: true,
                auto_increment: true,
                unsigned: false,
                default_value: String::new(),
                comment: String::new(),
                extra: String::new(),
            },
            Self::Sqlite => ColumnSpec {
                row_id,
                name: "id".to_string(),
                data_type: "INTEGER".to_string(),
                length: String::new(),
                decimals: String::new(),
                not_null: true,
                primary_key: true,
                auto_increment: true,
                unsigned: false,
                default_value: String::new(),
                comment: String::new(),
                extra: String::new(),
            },
            Self::SqlServer => ColumnSpec {
                row_id,
                name: "id".to_string(),
                data_type: "bigint".to_string(),
                length: String::new(),
                decimals: String::new(),
                not_null: true,
                primary_key: true,
                auto_increment: true,
                unsigned: false,
                default_value: String::new(),
                comment: String::new(),
                extra: String::new(),
            },
            Self::Oracle => ColumnSpec {
                row_id,
                name: "id".to_string(),
                data_type: "NUMBER".to_string(),
                length: "19".to_string(),
                decimals: String::new(),
                not_null: true,
                primary_key: true,
                auto_increment: true,
                unsigned: false,
                default_value: String::new(),
                comment: String::new(),
                extra: String::new(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IndexKind {
    Normal,
    Unique,
    Fulltext,
    Spatial,
}

impl IndexKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Unique => "UNIQUE",
            Self::Fulltext => "FULLTEXT",
            Self::Spatial => "SPATIAL",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ColumnSpec {
    pub row_id: u64,
    pub name: String,
    pub data_type: String,
    pub length: String,
    pub decimals: String,
    pub not_null: bool,
    pub primary_key: bool,
    pub auto_increment: bool,
    pub unsigned: bool,
    pub default_value: String,
    pub comment: String,
    pub extra: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IndexSpec {
    pub row_id: u64,
    pub name: String,
    pub columns: Vec<String>,
    pub index_kind: IndexKind,
    pub method: String,
    pub comment: String,
    pub is_primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ForeignKeySpec {
    pub row_id: u64,
    pub name: String,
    pub column: String,
    pub ref_table: String,
    pub ref_column: String,
    pub on_delete: String,
    pub on_update: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TableOptionsSpec {
    pub comment: String,
    pub engine: String,
    pub charset: String,
    pub collation: String,
    pub auto_increment: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TableDesignSpec {
    pub table_name: String,
    pub columns: Vec<ColumnSpec>,
    pub indexes: Vec<IndexSpec>,
    pub foreign_keys: Vec<ForeignKeySpec>,
    pub options: TableOptionsSpec,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DdlPlan {
    pub statements: Vec<String>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

pub(crate) const FK_ACTIONS: &[&str] = &[
    "",
    "RESTRICT",
    "CASCADE",
    "SET NULL",
    "NO ACTION",
    "SET DEFAULT",
];

pub(crate) const MYSQL_ENGINES: &[&str] = &["", "InnoDB", "MyISAM", "MEMORY", "ARCHIVE"];

pub(crate) const MYSQL_CHARSETS: &[&str] = &["", "utf8mb4", "utf8mb3", "latin1", "ascii"];

fn escape_sql_str(value: &str) -> String {
    value.replace('\'', "''")
}

/// Parses a column data type string like `decimal(10, 2) unsigned` or
/// `varchar(255)` into `(base_type, length, decimals, unsigned)`.
/// Complex parameterized types such as `enum('a','b')` or `set(...)` are kept
/// verbatim in `base_type`.
pub(crate) fn parse_column_type(raw: &str) -> (String, String, String, bool) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), String::new(), String::new(), false);
    }

    let lower = trimmed.to_ascii_lowercase();
    let (without_unsigned, unsigned) = if let Some(prefix) = lower.strip_suffix(" unsigned") {
        (trimmed[..prefix.len()].trim(), true)
    } else if let Some(prefix) = lower.strip_suffix(" zerofill") {
        let sub = trimmed[..prefix.len()].trim();
        let sub_lower = sub.to_ascii_lowercase();
        if let Some(p2) = sub_lower.strip_suffix(" unsigned") {
            (sub[..p2.len()].trim(), true)
        } else {
            (sub, false)
        }
    } else {
        (trimmed, false)
    };

    let lower_wu = without_unsigned.to_ascii_lowercase();
    if lower_wu.starts_with("enum(") || lower_wu.starts_with("set(") {
        return (without_unsigned.to_string(), String::new(), String::new(), unsigned);
    }

    if let (Some(open), Some(close)) = (without_unsigned.find('('), without_unsigned.find(')')) {
        if open < close {
            let inside = without_unsigned[open + 1..close].trim();
            let parts: Vec<&str> = inside.split(',').map(str::trim).collect();
            let numeric_args = !parts.is_empty()
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
            if numeric_args && parts.len() <= 2 {
                let head = without_unsigned[..open].trim();
                let tail = without_unsigned[close + 1..].trim();
                let base = if tail.is_empty() {
                    head.to_string()
                } else {
                    format!("{head} {tail}")
                };
                let length = parts[0].to_string();
                let decimals = parts.get(1).copied().unwrap_or("").to_string();
                return (base, length, decimals, unsigned);
            }
        }
    }

    (
        without_unsigned.to_string(),
        String::new(),
        String::new(),
        unsigned,
    )
}

pub(crate) fn format_column_type(col: &ColumnSpec, dialect: DesignerDialect) -> String {
    let base = col.data_type.trim();
    if base.is_empty() {
        return String::new();
    }

    let mut ty = if !col.length.trim().is_empty() && !base.contains('(') {
        let len = col.length.trim();
        let dec = col.decimals.trim();
        if dec.is_empty() {
            format!("{base}({len})")
        } else {
            format!("{base}({len},{dec})")
        }
    } else {
        base.to_string()
    };

    if dialect.supports_unsigned()
        && col.unsigned
        && !ty.to_ascii_lowercase().contains("unsigned")
    {
        ty.push_str(" UNSIGNED");
    }

    ty
}

pub(crate) fn column_spec_from_meta(
    row_id: u64,
    meta: &ColumnMeta,
    dialect: DesignerDialect,
) -> ColumnSpec {
    let (data_type, length, decimals, unsigned) = parse_column_type(&meta.data_type);
    let extra = meta.extra.clone().unwrap_or_default();
    let default_raw = meta.column_default.clone().unwrap_or_default();
    let extra_lower = extra.to_ascii_lowercase();
    let default_lower = default_raw.to_ascii_lowercase();
    let auto_increment = extra_lower.contains("auto_increment")
        || extra_lower.contains("identity")
        || (dialect == DesignerDialect::Postgres && default_lower.starts_with("nextval("));

    let default_value = if dialect == DesignerDialect::Postgres && auto_increment {
        String::new()
    } else {
        default_raw
    };

    ColumnSpec {
        row_id,
        name: meta.name.clone(),
        data_type,
        length,
        decimals,
        not_null: !meta.is_nullable.unwrap_or(false) || meta.is_primary_key,
        primary_key: meta.is_primary_key,
        auto_increment,
        unsigned,
        default_value,
        comment: meta.comment.clone(),
        extra,
    }
}

pub(crate) fn index_spec_from_info(row_id: u64, info: &IndexInfo) -> IndexSpec {
    let kind = if info
        .index_type
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("FULLTEXT"))
    {
        IndexKind::Fulltext
    } else if info
        .index_type
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("SPATIAL"))
    {
        IndexKind::Spatial
    } else if info.is_unique {
        IndexKind::Unique
    } else {
        IndexKind::Normal
    };

    let method = info
        .index_type
        .as_deref()
        .map(str::trim)
        .filter(|t| {
            !t.is_empty()
                && !t.eq_ignore_ascii_case("FULLTEXT")
                && !t.eq_ignore_ascii_case("SPATIAL")
        })
        .map(str::to_ascii_uppercase)
        .unwrap_or_default();

    IndexSpec {
        row_id,
        name: info.name.clone(),
        columns: info.columns.clone(),
        index_kind: kind,
        method,
        comment: info.comment.clone().unwrap_or_default(),
        is_primary: info.is_primary,
    }
}

pub(crate) fn fk_spec_from_info(row_id: u64, info: &ForeignKeyInfo) -> ForeignKeySpec {
    ForeignKeySpec {
        row_id,
        name: info.name.clone(),
        column: info.column.clone(),
        ref_table: info.ref_table.clone(),
        ref_column: info.ref_column.clone(),
        on_delete: info.on_delete.clone().unwrap_or_default(),
        on_update: info.on_update.clone().unwrap_or_default(),
    }
}

pub(crate) fn extract_table_options_from_ddl(
    ddl: &str,
    dialect: DesignerDialect,
) -> TableOptionsSpec {
    if dialect != DesignerDialect::MySql || ddl.trim().is_empty() {
        return TableOptionsSpec::default();
    }
    let tail = ddl
        .rsplit_once(')')
        .map(|(_, after)| after)
        .unwrap_or(ddl);
    TableOptionsSpec {
        engine: extract_kv_token(tail, "ENGINE="),
        charset: extract_kv_token(tail, "CHARSET="),
        collation: extract_kv_token(tail, "COLLATE="),
        auto_increment: extract_kv_token(tail, "AUTO_INCREMENT="),
        comment: extract_quoted_kv(tail, "COMMENT="),
    }
}

fn extract_kv_token(haystack: &str, key: &str) -> String {
    let lower = haystack.to_ascii_lowercase();
    let key_lower = key.to_ascii_lowercase();
    let Some(idx) = lower.find(&key_lower) else {
        return String::new();
    };
    let rest = haystack[idx + key.len()..].trim_start();
    rest.split(|c: char| c.is_whitespace() || c == ';')
        .next()
        .unwrap_or("")
        .to_string()
}

fn extract_quoted_kv(haystack: &str, key: &str) -> String {
    let lower = haystack.to_ascii_lowercase();
    let key_lower = key.to_ascii_lowercase();
    let Some(idx) = lower.find(&key_lower) else {
        return String::new();
    };
    let rest = haystack[idx + key.len()..].trim_start();
    if let Some(after_quote) = rest.strip_prefix('\'') {
        let mut out = String::new();
        let mut chars = after_quote.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    out.push('\'');
                } else {
                    break;
                }
            } else {
                out.push(ch);
            }
        }
        out
    } else {
        String::new()
    }
}

pub(crate) fn validate_design(spec: &TableDesignSpec) -> Vec<String> {
    let mut errors = Vec::new();
    if spec.table_name.trim().is_empty() {
        errors.push("表名不能为空".to_string());
    }
    if spec.columns.is_empty() {
        errors.push("至少需要定义一个字段".to_string());
    }
    let mut seen_cols = HashSet::new();
    for (idx, col) in spec.columns.iter().enumerate() {
        let name = col.name.trim();
        if name.is_empty() {
            errors.push(format!("第 {} 个字段名称不能为空", idx + 1));
        } else if !seen_cols.insert(name.to_ascii_lowercase()) {
            errors.push(format!("字段名「{name}」重复"));
        }
        if col.data_type.trim().is_empty() {
            errors.push(format!("字段「{}」缺少类型", if name.is_empty() { "?" } else { name }));
        }
    }
    for (idx, index) in spec.indexes.iter().enumerate() {
        if index.is_primary {
            continue;
        }
        if index.columns.is_empty() {
            let label = if index.name.trim().is_empty() {
                format!("#{}", idx + 1)
            } else {
                index.name.clone()
            };
            errors.push(format!("索引「{label}」未选择任何字段"));
        }
    }
    for (idx, fk) in spec.foreign_keys.iter().enumerate() {
        let label = if fk.name.trim().is_empty() {
            format!("#{}", idx + 1)
        } else {
            fk.name.clone()
        };
        if fk.column.trim().is_empty()
            || fk.ref_table.trim().is_empty()
            || fk.ref_column.trim().is_empty()
        {
            errors.push(format!("外键「{label}」的字段、参考表和参考字段均不能为空"));
        }
    }
    errors
}

fn format_default_clause(default_raw: &str) -> Option<String> {
    let trimmed = default_raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper == "NULL"
        || upper == "CURRENT_TIMESTAMP"
        || upper == "CURRENT_TIMESTAMP()"
        || upper == "CURRENT_DATE"
        || upper == "CURRENT_TIME"
        || upper == "TRUE"
        || upper == "FALSE"
        || upper.starts_with("CURRENT_TIMESTAMP(")
        || upper.starts_with("NOW(")
        || upper.starts_with("GEN_RANDOM_UUID(")
        || upper.starts_with("UUID(")
        || trimmed.starts_with('(')
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        return Some(format!("DEFAULT {trimmed}"));
    }
    if trimmed.parse::<f64>().is_ok() {
        return Some(format!("DEFAULT {trimmed}"));
    }
    Some(format!("DEFAULT '{}'", escape_sql_str(trimmed)))
}

fn format_column_def(
    col: &ColumnSpec,
    dialect: DesignerDialect,
    inline_sqlite_pk: bool,
) -> String {
    let mut parts = Vec::new();
    parts.push(dialect.quote_ident(&col.name));

    let ty = if dialect == DesignerDialect::Postgres && col.auto_increment {
        let base_lower = col.data_type.trim().to_ascii_lowercase();
        if base_lower == "bigint" || base_lower == "int8" {
            "bigserial".to_string()
        } else if base_lower == "int" || base_lower == "integer" || base_lower == "int4" {
            "serial".to_string()
        } else if base_lower == "smallint" || base_lower == "int2" {
            "smallserial".to_string()
        } else {
            format_column_type(col, dialect)
        }
    } else {
        format_column_type(col, dialect)
    };
    parts.push(ty);

    if col.not_null || col.primary_key {
        parts.push("NOT NULL".to_string());
    } else if dialect == DesignerDialect::MySql {
        parts.push("NULL".to_string());
    }

    if col.auto_increment {
        match dialect {
            DesignerDialect::MySql => parts.push("AUTO_INCREMENT".to_string()),
            DesignerDialect::Sqlite => {
                if inline_sqlite_pk {
                    parts.push("PRIMARY KEY AUTOINCREMENT".to_string());
                }
            }
            DesignerDialect::SqlServer => parts.push("IDENTITY(1,1)".to_string()),
            DesignerDialect::Oracle => parts.push("GENERATED BY DEFAULT AS IDENTITY".to_string()),
            DesignerDialect::Postgres => {
                let lower = col.data_type.trim().to_ascii_lowercase();
                if !matches!(lower.as_str(), "serial" | "bigserial" | "smallserial") {
                    parts.push("GENERATED BY DEFAULT AS IDENTITY".to_string());
                }
            }
        }
    } else if inline_sqlite_pk && dialect == DesignerDialect::Sqlite {
        parts.push("PRIMARY KEY".to_string());
    }

    if let Some(def) = format_default_clause(&col.default_value) {
        if !(dialect == DesignerDialect::Postgres && col.auto_increment) {
            parts.push(def);
        }
    }

    // MySQL stores `ON UPDATE CURRENT_TIMESTAMP[(fsp)]` in EXTRA, not in the
    // default expression. Preserve it in generated column definitions and in
    // the change detector below so a designer round-trip does not drop it.
    if dialect == DesignerDialect::MySql {
        if let Some(clause) = crate::dialect_ops::mysql_on_update_clause(&col.extra) {
            parts.push(clause);
        }
    }

    if dialect == DesignerDialect::MySql && !col.comment.trim().is_empty() {
        parts.push(format!("COMMENT '{}'", escape_sql_str(col.comment.trim())));
    }

    parts.join(" ")
}

fn default_index_name(table: &str, idx: &IndexSpec) -> String {
    if !idx.name.trim().is_empty() {
        return idx.name.trim().to_string();
    }
    let prefix = match idx.index_kind {
        IndexKind::Unique => "uk",
        IndexKind::Fulltext => "ft",
        IndexKind::Spatial => "sp",
        IndexKind::Normal => "idx",
    };
    format!("{prefix}_{}_{}", table.trim(), idx.columns.join("_"))
}

fn default_fk_name(table: &str, fk: &ForeignKeySpec) -> String {
    if !fk.name.trim().is_empty() {
        return fk.name.trim().to_string();
    }
    format!("fk_{}_{}", table.trim(), fk.column.trim())
}

fn format_fk_clause(fk: &ForeignKeySpec, table: &str, schema: &str, dialect: DesignerDialect) -> String {
    let name = default_fk_name(table, fk);
    let ref_target = if schema.trim().is_empty() || fk.ref_table.contains('.') || dialect == DesignerDialect::Sqlite {
        dialect.quote_ident(&fk.ref_table)
    } else {
        format!(
            "{}.{}",
            dialect.quote_ident(schema),
            dialect.quote_ident(&fk.ref_table)
        )
    };
    let mut sql = format!(
        "CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})",
        dialect.quote_ident(&name),
        dialect.quote_ident(&fk.column),
        ref_target,
        dialect.quote_ident(&fk.ref_column),
    );
    if !fk.on_delete.trim().is_empty() {
        sql.push_str(&format!(" ON DELETE {}", fk.on_delete.trim()));
    }
    if !fk.on_update.trim().is_empty() {
        sql.push_str(&format!(" ON UPDATE {}", fk.on_update.trim()));
    }
    sql
}

fn format_mysql_index_clause(idx: &IndexSpec, table: &str) -> String {
    let name = default_index_name(table, idx);
    let cols = idx
        .columns
        .iter()
        .map(|c| DesignerDialect::MySql.quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let prefix = match idx.index_kind {
        IndexKind::Normal => "INDEX",
        IndexKind::Unique => "UNIQUE INDEX",
        IndexKind::Fulltext => "FULLTEXT INDEX",
        IndexKind::Spatial => "SPATIAL INDEX",
    };
    let mut clause = format!("{prefix} {} ({cols})", DesignerDialect::MySql.quote_ident(&name));
    if !idx.method.trim().is_empty()
        && matches!(idx.index_kind, IndexKind::Normal | IndexKind::Unique)
    {
        clause.push_str(&format!(" USING {}", idx.method.trim().to_ascii_uppercase()));
    }
    if !idx.comment.trim().is_empty() {
        clause.push_str(&format!(" COMMENT '{}'", escape_sql_str(idx.comment.trim())));
    }
    clause
}

fn format_create_index_stmt(
    idx: &IndexSpec,
    table: &str,
    schema: &str,
    dialect: DesignerDialect,
) -> String {
    let name = default_index_name(table, idx);
    let qualified = dialect.qualify_table(schema, table);
    let cols = idx
        .columns
        .iter()
        .map(|c| dialect.quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let unique = if idx.index_kind == IndexKind::Unique {
        "UNIQUE "
    } else {
        ""
    };
    match dialect {
        DesignerDialect::MySql => {
            let kind = match idx.index_kind {
                IndexKind::Normal => "",
                IndexKind::Unique => "UNIQUE ",
                IndexKind::Fulltext => "FULLTEXT ",
                IndexKind::Spatial => "SPATIAL ",
            };
            let mut stmt = format!(
                "CREATE {kind}INDEX {} ON {qualified} ({cols})",
                dialect.quote_ident(&name)
            );
            if !idx.method.trim().is_empty()
                && matches!(idx.index_kind, IndexKind::Normal | IndexKind::Unique)
            {
                stmt.push_str(&format!(" USING {}", idx.method.trim().to_ascii_uppercase()));
            }
            if !idx.comment.trim().is_empty() {
                stmt.push_str(&format!(" COMMENT '{}'", escape_sql_str(idx.comment.trim())));
            }
            stmt
        }
        DesignerDialect::Postgres => {
            let using = if !idx.method.trim().is_empty() {
                format!(" USING {}", idx.method.trim().to_ascii_lowercase())
            } else {
                String::new()
            };
            format!(
                "CREATE {unique}INDEX {} ON {qualified}{using} ({cols})",
                dialect.quote_ident(&name)
            )
        }
        DesignerDialect::Sqlite | DesignerDialect::SqlServer | DesignerDialect::Oracle => {
            format!(
                "CREATE {unique}INDEX {} ON {qualified} ({cols})",
                dialect.quote_ident(&name)
            )
        }
    }
}

pub(crate) fn generate_create_ddl(
    dialect: DesignerDialect,
    schema: &str,
    spec: &TableDesignSpec,
) -> DdlPlan {
    let errors = validate_design(spec);
    if !errors.is_empty() {
        return DdlPlan {
            statements: Vec::new(),
            warnings: Vec::new(),
            errors,
        };
    }

    let table = spec.table_name.trim();
    let qualified = dialect.qualify_table(schema, table);
    let pk_cols: Vec<&ColumnSpec> = spec.columns.iter().filter(|c| c.primary_key).collect();
    let sqlite_inline_pk =
        dialect == DesignerDialect::Sqlite && pk_cols.len() == 1 && pk_cols[0].auto_increment;

    let mut lines: Vec<String> = spec
        .columns
        .iter()
        .map(|col| {
            let inline = sqlite_inline_pk && col.primary_key;
            format!("  {}", format_column_def(col, dialect, inline))
        })
        .collect();

    if !pk_cols.is_empty() && !sqlite_inline_pk {
        let cols_sql = pk_cols
            .iter()
            .map(|c| dialect.quote_ident(&c.name))
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("  PRIMARY KEY ({cols_sql})"));
    }

    if dialect == DesignerDialect::MySql {
        for idx in &spec.indexes {
            if idx.is_primary {
                continue;
            }
            lines.push(format!("  {}", format_mysql_index_clause(idx, table)));
        }
    }

    for fk in &spec.foreign_keys {
        lines.push(format!(
            "  {}",
            format_fk_clause(fk, table, schema, dialect)
        ));
    }

    let mut create_stmt = format!("CREATE TABLE {qualified} (\n{}\n)", lines.join(",\n"));
    if dialect == DesignerDialect::MySql {
        let mut opts = Vec::new();
        if !spec.options.engine.trim().is_empty() {
            opts.push(format!("ENGINE={}", spec.options.engine.trim()));
        }
        if !spec.options.auto_increment.trim().is_empty() {
            opts.push(format!(
                "AUTO_INCREMENT={}",
                spec.options.auto_increment.trim()
            ));
        }
        if !spec.options.charset.trim().is_empty() {
            opts.push(format!("DEFAULT CHARSET={}", spec.options.charset.trim()));
        }
        if !spec.options.collation.trim().is_empty() {
            opts.push(format!("COLLATE={}", spec.options.collation.trim()));
        }
        if !spec.options.comment.trim().is_empty() {
            opts.push(format!(
                "COMMENT='{}'",
                escape_sql_str(spec.options.comment.trim())
            ));
        }
        if !opts.is_empty() {
            create_stmt.push(' ');
            create_stmt.push_str(&opts.join(" "));
        }
    }

    let mut statements = vec![create_stmt];

    if dialect != DesignerDialect::MySql {
        for idx in &spec.indexes {
            if idx.is_primary {
                continue;
            }
            statements.push(format_create_index_stmt(idx, table, schema, dialect));
        }
    }

    if matches!(dialect, DesignerDialect::Postgres | DesignerDialect::Oracle) {
        if !spec.options.comment.trim().is_empty() {
            statements.push(format!(
                "COMMENT ON TABLE {qualified} IS '{}'",
                escape_sql_str(spec.options.comment.trim())
            ));
        }
        for col in &spec.columns {
            if !col.comment.trim().is_empty() {
                statements.push(format!(
                    "COMMENT ON COLUMN {qualified}.{} IS '{}'",
                    dialect.quote_ident(&col.name),
                    escape_sql_str(col.comment.trim())
                ));
            }
        }
    }

    DdlPlan {
        statements,
        warnings: Vec::new(),
        errors: Vec::new(),
    }
}

fn col_definition_changed(a: &ColumnSpec, b: &ColumnSpec, dialect: DesignerDialect) -> bool {
    format_column_type(a, dialect).to_ascii_lowercase()
        != format_column_type(b, dialect).to_ascii_lowercase()
        || a.not_null != b.not_null
        || a.auto_increment != b.auto_increment
        || a.default_value.trim() != b.default_value.trim()
        || (dialect == DesignerDialect::MySql
            && (a.comment.trim() != b.comment.trim()
                || crate::dialect_ops::mysql_on_update_clause(&a.extra)
                    != crate::dialect_ops::mysql_on_update_clause(&b.extra)))
}

fn index_changed(a: &IndexSpec, b: &IndexSpec) -> bool {
    a.name.trim() != b.name.trim()
        || a.columns != b.columns
        || a.index_kind != b.index_kind
        || a.method.trim() != b.method.trim()
        || a.comment.trim() != b.comment.trim()
}

fn fk_changed(a: &ForeignKeySpec, b: &ForeignKeySpec) -> bool {
    a.name.trim() != b.name.trim()
        || a.column.trim() != b.column.trim()
        || a.ref_table.trim() != b.ref_table.trim()
        || a.ref_column.trim() != b.ref_column.trim()
        || a.on_delete.trim() != b.on_delete.trim()
        || a.on_update.trim() != b.on_update.trim()
}

pub(crate) fn generate_alter_ddl(
    dialect: DesignerDialect,
    schema: &str,
    original: &TableDesignSpec,
    draft: &TableDesignSpec,
) -> DdlPlan {
    let errors = validate_design(draft);
    if !errors.is_empty() {
        return DdlPlan {
            statements: Vec::new(),
            warnings: Vec::new(),
            errors,
        };
    }

    let mut statements = Vec::new();
    let mut warnings = Vec::new();

    let orig_table = original.table_name.trim();
    let new_table = draft.table_name.trim();
    let qualified = dialect.qualify_table(schema, orig_table);

    let orig_fks: HashMap<u64, &ForeignKeySpec> =
        original.foreign_keys.iter().map(|f| (f.row_id, f)).collect();
    let draft_fks: HashMap<u64, &ForeignKeySpec> =
        draft.foreign_keys.iter().map(|f| (f.row_id, f)).collect();

    // 1. Drop removed or modified foreign keys
    for fk in &original.foreign_keys {
        let dropped = match draft_fks.get(&fk.row_id) {
            None => true,
            Some(next) => fk_changed(fk, next),
        };
        if dropped {
            if dialect == DesignerDialect::Sqlite {
                warnings.push("SQLite 不支持直接 ALTER DROP FOREIGN KEY，请新建表或导出结构后重建".to_string());
            } else {
                let fk_name = default_fk_name(orig_table, fk);
                let stmt = match dialect {
                    DesignerDialect::MySql => format!(
                        "ALTER TABLE {qualified} DROP FOREIGN KEY {}",
                        dialect.quote_ident(&fk_name)
                    ),
                    DesignerDialect::Postgres | DesignerDialect::SqlServer | DesignerDialect::Oracle => {
                        format!(
                            "ALTER TABLE {qualified} DROP CONSTRAINT {}",
                            dialect.quote_ident(&fk_name)
                        )
                    }
                    DesignerDialect::Sqlite => unreachable!(),
                };
                statements.push(stmt);
            }
        }
    }

    // 2. Drop removed or modified non-primary indexes
    let orig_idxs: HashMap<u64, &IndexSpec> = original
        .indexes
        .iter()
        .filter(|i| !i.is_primary)
        .map(|i| (i.row_id, i))
        .collect();
    let draft_idxs: HashMap<u64, &IndexSpec> = draft
        .indexes
        .iter()
        .filter(|i| !i.is_primary)
        .map(|i| (i.row_id, i))
        .collect();

    for idx in original.indexes.iter().filter(|i| !i.is_primary) {
        let dropped = match draft_idxs.get(&idx.row_id) {
            None => true,
            Some(next) => index_changed(idx, next),
        };
        if dropped {
            let idx_name = default_index_name(orig_table, idx);
            let stmt = match dialect {
                DesignerDialect::MySql => format!(
                    "ALTER TABLE {qualified} DROP INDEX {}",
                    dialect.quote_ident(&idx_name)
                ),
                DesignerDialect::Postgres => {
                    format!("DROP INDEX {}", dialect.qualify_table(schema, &idx_name))
                }
                DesignerDialect::Sqlite | DesignerDialect::Oracle => {
                    format!("DROP INDEX {}", dialect.quote_ident(&idx_name))
                }
                DesignerDialect::SqlServer => {
                    format!("DROP INDEX {} ON {qualified}", dialect.quote_ident(&idx_name))
                }
            };
            statements.push(stmt);
        }
    }

    // 3. Drop removed columns
    let orig_cols: HashMap<u64, &ColumnSpec> =
        original.columns.iter().map(|c| (c.row_id, c)).collect();
    let draft_cols: HashMap<u64, &ColumnSpec> =
        draft.columns.iter().map(|c| (c.row_id, c)).collect();

    for col in &original.columns {
        if !draft_cols.contains_key(&col.row_id) {
            statements.push(format!(
                "ALTER TABLE {qualified} DROP COLUMN {}",
                dialect.quote_ident(&col.name)
            ));
        }
    }

    // 4. Rename or modify existing columns
    for col in &draft.columns {
        let Some(prev) = orig_cols.get(&col.row_id) else {
            continue;
        };
        let renamed = prev.name.trim() != col.name.trim();
        let changed = col_definition_changed(prev, col, dialect);
        let comment_changed = prev.comment.trim() != col.comment.trim();

        match dialect {
            DesignerDialect::MySql => {
                if renamed {
                    statements.push(format!(
                        "ALTER TABLE {qualified} CHANGE COLUMN {} {}",
                        dialect.quote_ident(&prev.name),
                        format_column_def(col, dialect, false)
                    ));
                } else if changed {
                    statements.push(format!(
                        "ALTER TABLE {qualified} MODIFY COLUMN {}",
                        format_column_def(col, dialect, false)
                    ));
                }
            }
            DesignerDialect::Postgres => {
                if renamed {
                    statements.push(format!(
                        "ALTER TABLE {qualified} RENAME COLUMN {} TO {}",
                        dialect.quote_ident(&prev.name),
                        dialect.quote_ident(&col.name)
                    ));
                }
                let qcol = dialect.quote_ident(&col.name);
                if format_column_type(prev, dialect).to_ascii_lowercase()
                    != format_column_type(col, dialect).to_ascii_lowercase()
                {
                    statements.push(format!(
                        "ALTER TABLE {qualified} ALTER COLUMN {qcol} TYPE {}",
                        format_column_type(col, dialect)
                    ));
                }
                if (prev.not_null || prev.primary_key) != (col.not_null || col.primary_key) {
                    let op = if col.not_null || col.primary_key {
                        "SET NOT NULL"
                    } else {
                        "DROP NOT NULL"
                    };
                    statements.push(format!("ALTER TABLE {qualified} ALTER COLUMN {qcol} {op}"));
                }
                if prev.default_value.trim() != col.default_value.trim() {
                    if let Some(def) = format_default_clause(&col.default_value) {
                        statements.push(format!(
                            "ALTER TABLE {qualified} ALTER COLUMN {qcol} SET {def}"
                        ));
                    } else {
                        statements.push(format!(
                            "ALTER TABLE {qualified} ALTER COLUMN {qcol} DROP DEFAULT"
                        ));
                    }
                }
                if comment_changed {
                    statements.push(format!(
                        "COMMENT ON COLUMN {qualified}.{qcol} IS '{}'",
                        escape_sql_str(col.comment.trim())
                    ));
                }
            }
            DesignerDialect::Sqlite => {
                if renamed {
                    statements.push(format!(
                        "ALTER TABLE {qualified} RENAME COLUMN {} TO {}",
                        dialect.quote_ident(&prev.name),
                        dialect.quote_ident(&col.name)
                    ));
                }
                if changed {
                    warnings.push(format!(
                        "SQLite 不支持直接 ALTER 修改字段「{}」的类型或约束",
                        col.name.trim()
                    ));
                }
            }
            DesignerDialect::SqlServer => {
                if renamed {
                    statements.push(crate::dialect_ops::sqlserver_sp_rename_sql(
                        &dialect.qualify_table(schema, orig_table),
                        col.name.trim(),
                        "COLUMN",
                    ));
                }
                if changed {
                    let nullability = if col.not_null || col.primary_key {
                        "NOT NULL"
                    } else {
                        "NULL"
                    };
                    statements.push(format!(
                        "ALTER TABLE {qualified} ALTER COLUMN {} {} {nullability}",
                        dialect.quote_ident(&col.name),
                        format_column_type(col, dialect)
                    ));
                }
            }
            DesignerDialect::Oracle => {
                if renamed {
                    statements.push(format!(
                        "ALTER TABLE {qualified} RENAME COLUMN {} TO {}",
                        dialect.quote_ident(&prev.name),
                        dialect.quote_ident(&col.name)
                    ));
                }
                if changed {
                    statements.push(format!(
                        "ALTER TABLE {qualified} MODIFY ({})",
                        format_column_def(col, dialect, false)
                    ));
                }
                if comment_changed {
                    statements.push(format!(
                        "COMMENT ON COLUMN {qualified}.{} IS '{}'",
                        dialect.quote_ident(&col.name),
                        escape_sql_str(col.comment.trim())
                    ));
                }
            }
        }
    }

    // 5. Add new columns
    for col in &draft.columns {
        if orig_cols.contains_key(&col.row_id) {
            continue;
        }
        let add_column = format_column_def(col, dialect, false);
        statements.push(if dialect == DesignerDialect::Oracle {
            // Oracle's ALTER TABLE ADD syntax takes the definition in
            // parentheses; `ADD COLUMN` is not valid Oracle DDL.
            format!("ALTER TABLE {qualified} ADD ({add_column})")
        } else {
            format!("ALTER TABLE {qualified} ADD COLUMN {add_column}")
        });
        if matches!(dialect, DesignerDialect::Postgres | DesignerDialect::Oracle)
            && !col.comment.trim().is_empty()
        {
            statements.push(format!(
                "COMMENT ON COLUMN {qualified}.{} IS '{}'",
                dialect.quote_ident(&col.name),
                escape_sql_str(col.comment.trim())
            ));
        }
    }

    // 6. Primary key changes
    let orig_pk: Vec<String> = original
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| {
            draft_cols
                .get(&c.row_id)
                .map(|next| next.name.trim().to_string())
                .unwrap_or_else(|| c.name.trim().to_string())
        })
        .collect();
    let draft_pk: Vec<String> = draft
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.trim().to_string())
        .collect();

    if orig_pk != draft_pk {
        if dialect == DesignerDialect::Sqlite {
            warnings.push("SQLite 不支持通过 ALTER TABLE 修改主键".to_string());
        } else {
            if !orig_pk.is_empty() {
                match dialect {
                    DesignerDialect::MySql => {
                        statements.push(format!("ALTER TABLE {qualified} DROP PRIMARY KEY"));
                    }
                    DesignerDialect::Postgres | DesignerDialect::SqlServer | DesignerDialect::Oracle => {
                        let pk_name = original
                            .indexes
                            .iter()
                            .find(|i| i.is_primary && !i.name.trim().is_empty())
                            .map(|i| i.name.clone())
                            .unwrap_or_else(|| format!("{orig_table}_pkey"));
                        statements.push(format!(
                            "ALTER TABLE {qualified} DROP CONSTRAINT {}",
                            dialect.quote_ident(&pk_name)
                        ));
                    }
                    DesignerDialect::Sqlite => {}
                }
            }
            if !draft_pk.is_empty() {
                let cols_sql = draft_pk
                    .iter()
                    .map(|c| dialect.quote_ident(c))
                    .collect::<Vec<_>>()
                    .join(", ");
                statements.push(format!("ALTER TABLE {qualified} ADD PRIMARY KEY ({cols_sql})"));
            }
        }
    }

    // 7. Create added or modified indexes
    for idx in draft.indexes.iter().filter(|i| !i.is_primary) {
        let created = match orig_idxs.get(&idx.row_id) {
            None => true,
            Some(prev) => index_changed(prev, idx),
        };
        if created {
            statements.push(format_create_index_stmt(idx, orig_table, schema, dialect));
        }
    }

    // 8. Add new or modified foreign keys
    for fk in &draft.foreign_keys {
        let created = match orig_fks.get(&fk.row_id) {
            None => true,
            Some(prev) => fk_changed(prev, fk),
        };
        if created {
            if dialect == DesignerDialect::Sqlite {
                warnings.push("SQLite 不支持直接 ALTER ADD FOREIGN KEY".to_string());
            } else {
                statements.push(format!(
                    "ALTER TABLE {qualified} ADD {}",
                    format_fk_clause(fk, orig_table, schema, dialect)
                ));
            }
        }
    }

    // 9. Table options
    match dialect {
        DesignerDialect::MySql => {
            let mut opts = Vec::new();
            if original.options.engine.trim() != draft.options.engine.trim()
                && !draft.options.engine.trim().is_empty()
            {
                opts.push(format!("ENGINE={}", draft.options.engine.trim()));
            }
            if original.options.charset.trim() != draft.options.charset.trim()
                && !draft.options.charset.trim().is_empty()
            {
                opts.push(format!("DEFAULT CHARSET={}", draft.options.charset.trim()));
            }
            if original.options.collation.trim() != draft.options.collation.trim()
                && !draft.options.collation.trim().is_empty()
            {
                opts.push(format!("COLLATE={}", draft.options.collation.trim()));
            }
            if original.options.auto_increment.trim() != draft.options.auto_increment.trim()
                && !draft.options.auto_increment.trim().is_empty()
            {
                opts.push(format!(
                    "AUTO_INCREMENT={}",
                    draft.options.auto_increment.trim()
                ));
            }
            if original.options.comment.trim() != draft.options.comment.trim() {
                opts.push(format!(
                    "COMMENT='{}'",
                    escape_sql_str(draft.options.comment.trim())
                ));
            }
            if !opts.is_empty() {
                statements.push(format!("ALTER TABLE {qualified} {}", opts.join(" ")));
            }
        }
        DesignerDialect::Postgres | DesignerDialect::Oracle => {
            if original.options.comment.trim() != draft.options.comment.trim() {
                statements.push(format!(
                    "COMMENT ON TABLE {qualified} IS '{}'",
                    escape_sql_str(draft.options.comment.trim())
                ));
            }
        }
        DesignerDialect::Sqlite | DesignerDialect::SqlServer => {}
    }

    // 10. Table rename
    if orig_table != new_table {
        let stmt = match dialect {
            DesignerDialect::MySql => format!(
                "RENAME TABLE {qualified} TO {}",
                dialect.qualify_table(schema, new_table)
            ),
            DesignerDialect::Postgres | DesignerDialect::Sqlite | DesignerDialect::Oracle => {
                format!(
                    "ALTER TABLE {qualified} RENAME TO {}",
                    dialect.quote_ident(new_table)
                )
            }
            DesignerDialect::SqlServer => crate::dialect_ops::sqlserver_sp_rename_sql(
                &dialect.qualify_table(schema, orig_table),
                new_table,
                "",
            ),
        };
        statements.push(stmt);
    }

    DdlPlan {
        statements,
        warnings,
        errors: Vec::new(),
    }
}

pub(crate) fn is_dirty(is_create: bool, original: &TableDesignSpec, draft: &TableDesignSpec) -> bool {
    if is_create {
        return true;
    }
    original != draft
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_col(row_id: u64, name: &str, data_type: &str, length: &str) -> ColumnSpec {
        ColumnSpec {
            row_id,
            name: name.to_string(),
            data_type: data_type.to_string(),
            length: length.to_string(),
            decimals: String::new(),
            not_null: false,
            primary_key: false,
            auto_increment: false,
            unsigned: false,
            default_value: String::new(),
            comment: String::new(),
            extra: String::new(),
        }
    }

    #[test]
    fn parses_and_formats_column_types() {
        assert_eq!(
            parse_column_type("varchar(255)"),
            ("varchar".into(), "255".into(), "".into(), false)
        );
        assert_eq!(
            parse_column_type("decimal(10, 2) unsigned"),
            ("decimal".into(), "10".into(), "2".into(), true)
        );
        assert_eq!(
            parse_column_type("bigint(20) unsigned"),
            ("bigint".into(), "20".into(), "".into(), true)
        );
        assert_eq!(
            parse_column_type("enum('draft','published')"),
            ("enum('draft','published')".into(), "".into(), "".into(), false)
        );
        assert_eq!(
            parse_column_type("timestamp(6) with time zone"),
            ("timestamp with time zone".into(), "6".into(), "".into(), false)
        );

        let mut col = sample_col(1, "amount", "decimal", "10");
        col.decimals = "2".into();
        col.unsigned = true;
        assert_eq!(
            format_column_type(&col, DesignerDialect::MySql),
            "decimal(10,2) UNSIGNED"
        );
        assert_eq!(
            format_column_type(&col, DesignerDialect::Postgres),
            "decimal(10,2)"
        );
    }

    #[test]
    fn generates_mysql_create_table_ddl() {
        let pk = DesignerDialect::MySql.default_pk_column(1);
        let mut title = sample_col(2, "title", "varchar", "128");
        title.not_null = true;
        title.comment = "文章标题".into();

        let spec = TableDesignSpec {
            table_name: "articles".into(),
            columns: vec![pk, title],
            indexes: vec![IndexSpec {
                row_id: 10,
                name: "idx_title".into(),
                columns: vec!["title".into()],
                index_kind: IndexKind::Normal,
                method: "BTREE".into(),
                comment: String::new(),
                is_primary: false,
            }],
            foreign_keys: vec![ForeignKeySpec {
                row_id: 20,
                name: "fk_articles_user".into(),
                column: "id".into(),
                ref_table: "users".into(),
                ref_column: "id".into(),
                on_delete: "CASCADE".into(),
                on_update: String::new(),
            }],
            options: TableOptionsSpec {
                comment: "文章表".into(),
                engine: "InnoDB".into(),
                charset: "utf8mb4".into(),
                collation: String::new(),
                auto_increment: String::new(),
            },
        };

        let plan = generate_create_ddl(DesignerDialect::MySql, "blog", &spec);
        assert!(plan.errors.is_empty());
        assert_eq!(plan.statements.len(), 1);
        let sql = &plan.statements[0];
        assert!(sql.contains("CREATE TABLE `blog`.`articles`"));
        assert!(sql.contains("`id` bigint UNSIGNED NOT NULL AUTO_INCREMENT"));
        assert!(sql.contains("`title` varchar(128) NOT NULL COMMENT '文章标题'"));
        assert!(sql.contains("PRIMARY KEY (`id`)"));
        assert!(sql.contains("INDEX `idx_title` (`title`) USING BTREE"));
        assert!(sql.contains("CONSTRAINT `fk_articles_user` FOREIGN KEY (`id`) REFERENCES `blog`.`users` (`id`) ON DELETE CASCADE"));
        assert!(sql.contains("ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COMMENT='文章表'"));
    }

    #[test]
    fn generates_postgres_create_and_alter_ddl() {
        let pk = DesignerDialect::Postgres.default_pk_column(1);
        let mut email = sample_col(2, "email", "varchar", "255");
        email.not_null = true;
        email.comment = "User email".into();

        let original = TableDesignSpec {
            table_name: "users".into(),
            columns: vec![pk.clone(), email.clone()],
            indexes: vec![IndexSpec {
                row_id: 10,
                name: "uk_users_email".into(),
                columns: vec!["email".into()],
                index_kind: IndexKind::Unique,
                method: "BTREE".into(),
                comment: String::new(),
                is_primary: false,
            }],
            foreign_keys: Vec::new(),
            options: TableOptionsSpec {
                comment: "Users".into(),
                ..Default::default()
            },
        };

        let create_plan = generate_create_ddl(DesignerDialect::Postgres, "public", &original);
        assert!(create_plan.errors.is_empty());
        assert_eq!(create_plan.statements.len(), 4);
        assert!(create_plan.statements[0].contains("CREATE TABLE \"public\".\"users\""));
        assert!(create_plan.statements[1].contains("CREATE UNIQUE INDEX \"uk_users_email\""));
        assert!(create_plan.statements[2].contains("COMMENT ON TABLE \"public\".\"users\" IS 'Users'"));
        assert!(create_plan.statements[3].contains("COMMENT ON COLUMN \"public\".\"users\".\"email\" IS 'User email'"));

        // Modify email length & rename to contact_email, add status column, drop index
        let mut next = original.clone();
        next.columns[1].name = "contact_email".into();
        next.columns[1].length = "320".into();
        let mut status = sample_col(3, "status", "varchar", "32");
        status.default_value = "active".into();
        next.columns.push(status);
        next.indexes.clear();

        let alter_plan = generate_alter_ddl(DesignerDialect::Postgres, "public", &original, &next);
        assert!(alter_plan.errors.is_empty());
        assert!(alter_plan
            .statements
            .iter()
            .any(|s| s == "DROP INDEX \"public\".\"uk_users_email\""));
        assert!(alter_plan
            .statements
            .iter()
            .any(|s| s == "ALTER TABLE \"public\".\"users\" RENAME COLUMN \"email\" TO \"contact_email\""));
        assert!(alter_plan
            .statements
            .iter()
            .any(|s| s == "ALTER TABLE \"public\".\"users\" ALTER COLUMN \"contact_email\" TYPE varchar(320)"));
        assert!(alter_plan
            .statements
            .iter()
            .any(|s| s == "ALTER TABLE \"public\".\"users\" ADD COLUMN \"status\" varchar(32) DEFAULT 'active'"));
    }

    #[test]
    fn generates_mysql_alter_for_pk_and_rename() {
        let col1 = DesignerDialect::MySql.default_pk_column(1);
        let col2 = sample_col(2, "code", "varchar", "64");
        let original = TableDesignSpec {
            table_name: "items".into(),
            columns: vec![col1.clone(), col2.clone()],
            ..Default::default()
        };

        let mut next = original.clone();
        next.table_name = "items_v2".into();
        next.columns[0].primary_key = false;
        next.columns[1].primary_key = true;
        next.columns[1].not_null = true;

        let plan = generate_alter_ddl(DesignerDialect::MySql, "app", &original, &next);
        assert!(plan.errors.is_empty());
        assert!(plan
            .statements
            .iter()
            .any(|s| s == "ALTER TABLE `app`.`items` DROP PRIMARY KEY"));
        assert!(plan
            .statements
            .iter()
            .any(|s| s == "ALTER TABLE `app`.`items` ADD PRIMARY KEY (`code`)"));
        assert!(plan
            .statements
            .iter()
            .any(|s| s == "RENAME TABLE `app`.`items` TO `app`.`items_v2`"));
    }

    #[test]
    fn oracle_new_column_uses_add_parenthesized_definition() {
        let id = DesignerDialect::Oracle.default_pk_column(1);
        let original = TableDesignSpec {
            table_name: "emp".into(),
            columns: vec![id],
            ..Default::default()
        };
        let mut next = original.clone();
        let mut email = sample_col(2, "email", "VARCHAR2", "120");
        email.not_null = true;
        next.columns.push(email);

        let plan = generate_alter_ddl(DesignerDialect::Oracle, "HR", &original, &next);
        assert!(plan.errors.is_empty());
        assert!(
            plan.statements
                .iter()
                .any(|s| s == "ALTER TABLE \"HR\".\"emp\" ADD (\"email\" VARCHAR2(120) NOT NULL)"),
            "statements: {:?}",
            plan.statements
        );
        assert!(!plan.statements.iter().any(|s| s.contains("ADD COLUMN")));
    }

    #[test]
    fn mysql_on_update_current_timestamp_is_preserved_and_diffed() {
        let id = DesignerDialect::MySql.default_pk_column(1);
        let mut updated = sample_col(2, "updated_at", "timestamp", "");
        updated.default_value = "CURRENT_TIMESTAMP".into();
        updated.extra = "DEFAULT_GENERATED on update CURRENT_TIMESTAMP(3)".into();
        let original = TableDesignSpec {
            table_name: "items".into(),
            columns: vec![id, updated.clone()],
            ..Default::default()
        };
        let create = generate_create_ddl(DesignerDialect::MySql, "app", &original);
        let sql = &create.statements[0];
        assert!(
            sql.contains("`updated_at` timestamp NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP(3)"),
            "create sql: {sql}"
        );

        // A change to only EXTRA's ON UPDATE clause must be detected.
        let mut next = original.clone();
        next.columns[1].extra = "on update CURRENT_TIMESTAMP(6)".into();
        assert!(col_definition_changed(&original.columns[1], &next.columns[1], DesignerDialect::MySql));
        let plan = generate_alter_ddl(DesignerDialect::MySql, "app", &original, &next);
        assert!(
            plan.statements
                .iter()
                .any(|s| s.contains("MODIFY COLUMN `updated_at` timestamp NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP(6)")),
            "statements: {:?}",
            plan.statements
        );

        // Normalized whitespace/case is not a change.
        let mut same = original.clone();
        same.columns[1].extra = "ON UPDATE current_timestamp(3)".into();
        assert!(!col_definition_changed(&original.columns[1], &same.columns[1], DesignerDialect::MySql));
    }

    #[test]
    fn sqlserver_sp_rename_qualifies_and_escapes_identifiers() {
        let original = TableDesignSpec {
            table_name: "user's".into(),
            columns: vec![sample_col(1, "id", "int", "")],
            ..Default::default()
        };
        let mut next = original.clone();
        next.columns.push(sample_col(2, "old'col", "nvarchar", "50"));
        // Rename the new column by changing its name on the same row_id is
        // awkward with sample_col's fresh row ids, so build the rename case
        // directly.
        let mut renamed = original.clone();
        renamed.columns[0].name = "new'col".into();

        let column_plan = generate_alter_ddl(DesignerDialect::SqlServer, "dbo", &original, &renamed);
        assert!(
            column_plan
                .statements
                .iter()
                .any(|s| s == "EXEC sp_rename '[dbo].[user''s]', 'new''col', 'COLUMN'"),
            "statements: {:?}",
            column_plan.statements
        );

        let mut table_renamed = original.clone();
        table_renamed.table_name = "next's".into();
        let table_plan = generate_alter_ddl(DesignerDialect::SqlServer, "dbo", &original, &table_renamed);
        assert!(
            table_plan
                .statements
                .iter()
                .any(|s| s == "EXEC sp_rename '[dbo].[user''s]', 'next''s'"),
            "statements: {:?}",
            table_plan.statements
        );
    }
}
