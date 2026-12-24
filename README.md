<div align="center">

<img src="assets/logo.png" width="128" alt="Omdb icon" />

# Omdb · Oh My Database

**A native desktop database client built with Rust + GPUI**

Connect → schema tree → table browsing & editing → SQL editor → Redis browser → ER diagrams → schema & data sync → built-in MCP server.

[English](README.md) · [简体中文](docs/README.zh-CN.md) · [日本語](docs/README.ja.md) · [Русский](docs/README.ru.md) · [한국어](docs/README.ko.md)

<a href="https://github.com/Cenuon/omdb/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Cenuon/omdb?sort=semver&display_name=tag"></a>
<img alt="Platform" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey">
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.100.1-orange">
<a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>

[Website](https://cenuon.github.io/omdb) · [Download](https://github.com/Cenuon/omdb/releases) · [Issues](https://github.com/Cenuon/omdb/issues) · [Architecture](crates/ARCHITECTURE.md)

</div>

---

## Overview

- **Pure Rust + GPUI native UI**: launches directly as a GPU-accelerated desktop app with zero Electron, WebView, browser runtime, or Node.js dependencies.
- **Self-contained in-process database core**: `crates/omdb-core` is linked directly into the desktop executable (`apps/desktop-gpui/src/backend.rs`). Connections, metadata introspection, query execution, sync jobs, and MCP tooling run in-process without opening background daemons or required listening ports. (`crates/omdb-web` remains available as an optional standalone web server.)
- **Custom Metal rendering with glass themes**: built atop a vendored `gpui-pre` / `gpui-pre-apple` stack supporting frosted backdrop-blur glass surfaces alongside crisp opaque dark and light themes.
- **Real backend data**: every connection, database/schema, table, column type, constraint, Redis key, and query result comes directly from live drivers.

---

## Screenshots

The same demo table in six themes. All screenshots use a local sample database with fictional data.

<p align="center">
  <a href="assets/screenshots/theme-01.png"><img src="assets/screenshots/theme-01.png" width="49%" alt="Omdb data table in a light theme" /></a>
  <a href="assets/screenshots/theme-02.png"><img src="assets/screenshots/theme-02.png" width="49%" alt="Omdb data table in a dark glass theme" /></a>
  <br />
  <a href="assets/screenshots/theme-03.png"><img src="assets/screenshots/theme-03.png" width="49%" alt="Omdb data table in a dark theme" /></a>
  <a href="assets/screenshots/theme-04.png"><img src="assets/screenshots/theme-04.png" width="49%" alt="Omdb data table in a black theme" /></a>
  <br />
  <a href="assets/screenshots/theme-05.png"><img src="assets/screenshots/theme-05.png" width="49%" alt="Omdb data table in a light glass theme" /></a>
  <a href="assets/screenshots/theme-06.png"><img src="assets/screenshots/theme-06.png" width="49%" alt="Omdb data table in a cool light theme" /></a>
</p>

---

## Supported Data Sources (104 Presets)

| Category | Count | Engines & Platforms |
| --- | :---: | --- |
| **SQL / Relational** | 16 | MySQL, PostgreSQL, SQL Server, Oracle, MariaDB, Firebird, CockroachDB, DB2, Informix, Cloud Spanner, InterSystems IRIS, InterSystems Caché, Dolt, JDBCX, Custom (MySQL), Custom (PostgreSQL) |
| **Analytics & OLAP** | 25 | ClickHouse, Apache Cloudberry, Databend, Doris, SelectDB, StarRocks, SAP HANA, Teradata, Vertica, Exasol, Amazon Redshift, Snowflake, Trino, PrestoSQL, Hive, Apache Kyuubi, Apache Impala, Apache Spark, Dremio, Kylin, Apache Ignite, Apache Ignite 3, BigQuery, Databricks SQL, Salesforce |
| **Distributed & Enterprise SQL** | 22 | TiDB, OceanBase, OpenTenBase, GoldenDB, TDSQL, PolarDB (MySQL), GreatSQL, Dameng (DM), KingbaseES, openGauss, GaussDB, GBase, HighGo, KWDB, UXDB, YashanDB, Vastbase, Transwarp Inceptor, ArgoDB, SUNDB, OSCAR, XuguDB |
| **Lightweight & Embedded** | 7 | SQLite, DuckDB, Microsoft Access, H2, Turso, RQLite, Cloudflare D1 |
| **Document, KV, Search & Wide-Column** | 12 | MongoDB, Amazon DynamoDB, Redis, Valkey, Elasticsearch, Easysearch, Meilisearch, Apache Solr, Apache CouchDB, Cassandra, Apache HBase, Manticore Search |
| **Graph & Vector / AI** | 6 | Neo4j, NebulaGraph, Qdrant, Milvus, Weaviate, ChromaDB |
| **Time-Series** | 7 | InfluxDB, InfluxDB 3.x, TDengine, CnosDB, QuestDB, Apache IoTDB, VictoriaMetrics |
| **Message Queues** | 5 | Apache Pulsar, Apache Kafka, Apache RocketMQ, RabbitMQ, MQTT |
| **Registry & Config Centers** | 4 | etcd, Apache ZooKeeper, Nacos, Consul |

---

## Key Features

### Connection Management & Security
- **4-tab connection wizard**: data-driven schemas tailored to each engine across **Basic**, **TLS / SSL**, **Transport / SSH Tunnels**, and **Advanced** tabs, plus one-click connection testing.
- **Sidebar organization**: nested folders/groups, color tags, starred connections, named connection profiles, hide empty databases toggle, and quick tree filtering.
- **Production guardrails & driver management**: per-database production protection checks and a built-in Driver Store for managing external JDBC/sidecar drivers.

### Schema & Table Data Browser
- **Multi-tab workspace**: open multiple tables, queries, database overviews, ER diagrams, Redis browsers, or sync tools concurrently, with support for detaching tabs into separate windows.
- **Object & structure inspection**: expand databases and schemas to inspect tables, columns, primary keys, indexes, foreign keys, triggers, and generated DDL.
- **Interactive data grid**: live `WHERE` and `ORDER BY` filter bars with autocomplete, column visibility toggles, sorting, pagination, execution timing, row counts, inline cell editing, and a side row inspector.

### SQL Editor
- **Tree-sitter SQL highlighting** with keyword, table, and column autocompletion.
- **Statement-aware execution**: run the statement at the cursor or the current selection (`Cmd+Enter`), format SQL, and revisit saved/recent queries.

### Redis & Valkey Workspace
- **Database-aware tree**: lists logical databases (`db0..dbN`) with per-database key counts right in the sidebar.
- **Key scanner & inspector**: incremental `SCAN` with glob pattern and type filtering (`String`, `Hash`, `List`, `Set`, `ZSet`, `Stream`, `JSON`), TTL editor, key creation/renaming/deletion, and dedicated editors per value type (including JSON pretty-formatting).
- **Command Console**: interactive Redis command runner with history and safety confirmation prompts before destructive commands.

### Interactive ER Diagram
- **Visual schema canvas**: dotted workspace canvas with draggable table cards and orthogonal routed relationship lines covering both physical foreign keys and inferred links.
- **Navigation & layout persistence**: zoom (`25%–200%`), pan, search/focus tables, toggle column comments and inferred edges, undo/redo card moves, and persist layouts per database.
- **Export**: export diagrams cleanly as **SVG** or **Mermaid** ER definitions.

### Schema Sync & Data Sync
- **Schema Sync**: compare schemas across connections or databases for tables, functions, sequences, rules, and owners; filter by diff kind (`Added`, `Modified`, `Removed`), preview forward **Sync SQL** and **Rollback SQL**, and track execution in a live log pane.
- **Data Sync**: switch between **Row-level Diff Sync** (diff details, Sync SQL preview, execution logs) and **Bulk Table Transfer** (`Append`, `Upsert`, and `Overwrite` modes with configurable batch sizes `500 / 1000 / 2000 / 5000` and live progress).

### Data Import & Export
- **Export**: CSV, JSON, Markdown, HTML, SQL `INSERT`, TXT, and Excel (`XLSX`).
- **Import Wizard**: import CSV, TSV (`tab`), JSON, Excel (`.xlsx`, `.xls`, `.xlsm`, `.xlsb`, `.ods`), and SQL files directly into target tables.

### Built-in MCP (Model Context Protocol) Server
- **Transports**: local `stdio` (recommended) and local `HTTP` listener with bearer token generation and rotation.
- **Hierarchical policies**: scoped permissions (`Database > Connection > Group > Global`) controlling read-only access, writes, and dangerous SQL.
- **Human-in-the-loop approval & auditing**: high-risk SQL and tool calls block on an in-app approval dialog; every invocation is recorded in a dedicated **MCP Call History** tab with status/search filtering and configurable retention.

### User Administration & Customization
- **User & privilege management**: inspect, create, edit, duplicate users, and configure database grants.
- **Themes & typography**: Light, Dark, Glass Light, and Glass Dark modes; 15 built-in presets (`Omdb Black/Dark/Light`, `Gruvbox Dark/Light`, `Catppuccin Mocha/Latte`, `GitHub Dark/Light`, `Tokyo Night / Day`, `Dracula / Light`, `One Dark / Light`); **VS Code** & **Zed** theme import; independent UI / Data / Query font families & sizes; UI zoom (`75%–175%`).
- **Keymap editor & localization**: live-applied shortcut customization persisted to `keymap.json`; UI translations for English, Simplified Chinese, Japanese, Russian, and Korean (+ Follow System); startup GitHub Releases update check.

---

## Default Keyboard Shortcuts

| Action | Default Shortcut | Context |
| --- | --- | --- |
| Refresh current view & tree | `Cmd+R` | Global |
| New SQL query tab | `Cmd+Y` | Global |
| Run query | `Cmd+Enter` | Editor (`Input`) |
| Close current tab | `Cmd+W` | `Workspace` |
| Open Settings | `Cmd+,` | Global |
| Open Keymap Editor | `Cmd+K Cmd+S` | Global |
| Open Theme Picker | `Cmd+K Cmd+T` | Global |
| Quit Omdb | `Cmd+Q` | Global |

---

## Download & Install

Release packages are self-contained: the database core is compiled into the app binary, requiring no separate service, runtime, or open port.

- **macOS Apple Silicon**: `Omdb-<version>-arm64.dmg` (recommended) or `Omdb-<version>-arm64-mac.zip`.
- **macOS Intel**: `Omdb-<version>.dmg` or `Omdb-<version>-mac.zip`.
- **Windows x64**: `Omdb-<version>-windows-x64.zip`; extract it and run `Omdb.exe`.
- **Linux x64**: `Omdb-<version>-linux-x64.deb` for Debian/Ubuntu, or the portable `Omdb-<version>-linux-x64.tar.gz`.
- All packages are published on [GitHub Releases](https://github.com/Cenuon/omdb/releases), with every release's changes in the [changelog](CHANGELOG.md).

**First launch notes**

- macOS builds are ad-hoc signed rather than notarized with an Apple Developer ID; on first launch, right-click `Omdb.app` → **Open**.
- Windows builds are unsigned, so SmartScreen may ask you to confirm the first launch: **More info** → **Run anyway**.
- For the Linux tarball, extract it and run `./Omdb` from the extracted folder.

**Local data paths**

- macOS: `~/Library/Application Support/Omdb/omdb-web/`
- Windows: `%APPDATA%\Omdb\omdb-web\`
- Linux: `${XDG_DATA_HOME:-~/.local/share}/Omdb/omdb-web/`
- Connections, query history, and app state live in that directory. Keymap overrides are in `Omdb/keymap.json` beside it, and exports default to the system download folder. Set `OMDB_DATA_DIR` to override the data directory.

---

## Building, Running & Testing from Source

Requires **Rust 1.100+** (CI release builds pin **Rust 1.100.1**). The entire desktop app is pure Rust; Node.js is not needed.

```bash
# Build and launch the GPUI desktop app (release profile)
make dev

# Compile the desktop app only (release profile)
make build

# Package .app, .dmg, and .zip into dist/desktop-gpui/
make package-macos

# Windows: package a portable zip (run on Windows)
pwsh -File apps/desktop-gpui/scripts/package-windows.ps1

# Linux: package a tar.gz and .deb (run on Linux)
sh apps/desktop-gpui/scripts/package-linux.sh

# Run fast workspace checks / tests
make cargo-check-fast
make cargo-test-fast
```

Or invoke Cargo directly for the desktop app:

```bash
# Run release desktop app directly
cd apps/desktop-gpui
cargo run --release

# Run desktop unit tests
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --bin omdb -- --skip http_service_requires_token_and_serves_safe_tools

# Run headless Metal backdrop-blur & overlay pixel tests (macOS)
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --test backdrop_blur
```

Set `OMDB_DATA_DIR=/path/to/dir` if you want to isolate development data from your regular profile. `make dev-backend` launches the optional `omdb-web` service (`127.0.0.1:4225`), which the desktop app does not require.

### Packaging & Release

```bash
sh apps/desktop-gpui/scripts/package-macos.sh arm64
# Produces:
#   dist/desktop-gpui/Omdb.app
#   dist/desktop-gpui/Omdb-<version>-arm64.dmg
#   dist/desktop-gpui/Omdb-<version>-arm64-mac.zip
```

To cut a release:

1. Add a `## [<version>]` section to [CHANGELOG.md](CHANGELOG.md); the workflow uses it as the release body.
2. Bump `version` in `apps/desktop-gpui/Cargo.toml` (and sync `apps/desktop-gpui/Cargo.lock`).
3. Commit and tag: `git tag -a desktop-v<version> -m "Omdb <version>" && git push origin main desktop-v<version>`.
4. The [desktop-gpui-release](.github/workflows/desktop-gpui-release.yml) workflow builds macOS arm64 and Intel `.dmg`/`.zip`, a Windows x64 zip, and Linux x64 `.tar.gz`/`.deb`, then publishes them with the changelog section as release notes. A manual `workflow_dispatch` run builds all platforms without publishing.

---

## Architecture & Repository Layout

```text
desktop / web / cli / mcp
            │
         omdb-core
            ├── omdb-drivers ── omdb-sql ── omdb-types
            │       ├── omdb-types
            │       ├── omdb-platform
            │       └── omdb-sqlite-worker
            ├── omdb-plugin-runtime ── omdb-types + omdb-platform
            ├── omdb-ai-provider ── omdb-platform
            ├── omdb-formats
            ├── omdb-sql / omdb-types
            └── omdb-platform
```

See [crates/ARCHITECTURE.md](crates/ARCHITECTURE.md) for detailed crate boundaries and verification rules.

```text
apps/desktop-gpui/        Native Rust + GPUI desktop client (Metal renderer, UI views, sync, ER, Redis, MCP UI)
crates/omdb-core/         In-process database orchestration layer linked directly into the desktop binary
crates/omdb-drivers/      Native drivers, SSH/TLS tunnels, JDBC & sidecar agent runtime (`crates/omdb-driver-*`)
crates/omdb-sql/          SQL lexer/parser, dialect registry, risk analysis, DDL/DML & schema diff planner (`crates/omdb-sql-*`)
crates/omdb-formats/      CSV / XLSX / text / date formatters & ZIP encoders
crates/omdb-plugin-runtime/ Plugin manifests, signatures, Marketplace, and subprocess host bridge
crates/omdb-ai-provider/  AI provider & CLI adapters
crates/omdb-platform/     Process, paths, proxy, downloader, version checks & prompt gateway
crates/omdb-types/        Connection config, database identity, query/metadata DTOs
crates/omdb-mcp/          Model Context Protocol server crate
crates/omdb-cli/          Command-line client
crates/omdb-web/          Optional standalone web backend
docs/                     Localized README translations
plugins/                  Compile-time connection-type YAMLs, dialect YAMLs, and runtime DML mappings
skills/omdb/              Embedded CLI agent skill
vendor/                   Local compatibility patches (GPUI Metal stack & legacy driver fixes)
assets/                   Application artwork
tests/fixtures/           Rust test fixtures
```

---

## License & Acknowledgements

Licensed under the [Apache-2.0](LICENSE) License.

This project originally started from [t8y2/dbx](https://github.com/t8y2/dbx). Many thanks to its authors and contributors for building the foundation; the upstream `NOTICE` file is retained alongside this repository.
