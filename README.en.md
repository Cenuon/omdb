<div align="center">

<img src="assets/logo.png" width="128" alt="Omdb icon" />

# Omdb · Oh My Database

**A native desktop database client built with Rust + GPUI**

Connect → schema tree → table browsing → SQL queries, all driven by a real backend.

[简体中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [Русский](README.ru.md) · [한국어](README.ko.md)

<a href="https://github.com/Cenuon/omdb/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Cenuon/omdb?sort=semver&display_name=tag"></a>
<img alt="Platform" src="https://img.shields.io/badge/platform-macOS%20Apple%20Silicon-lightgrey">
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.100.1-orange">
<a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>

[Download](https://github.com/Cenuon/omdb/releases) · [Issues](https://github.com/Cenuon/omdb/issues)

</div>

---

## What is it

- **Desktop app**: a native Rust + GPUI interface that starts ready to use, with no browser runtime.
- **Database layer**: `crates/omdb-core` is linked directly into the app process (`apps/desktop-gpui/src/backend.rs`); connections, schemas, and queries all run in-process, with no local port and no subprocess. `crates/omdb-web` is an optional Rust web service; the desktop app does not depend on it.
- **Data source**: every connection, database/schema, table, column, and row shown in the UI comes from the real database layer.

Supported database types include MySQL / PostgreSQL / SQLite / Redis / MongoDB / DuckDB / SQL Server / Dameng and more.

## Features

- **Connection management**: create, edit, duplicate, and delete connections; switch connection profiles, groups, color tags, stars, and hide empty databases.
- **Schema browsing**: expand databases/schemas into tables; inspect table structure, columns, indexes, foreign keys, and triggers.
- **Data browsing**: real column types and primary keys, show/hide columns, sorting and paging, row counts and query timings.
- **SQL editor**: syntax highlighting, keyword and table-name completion, run selected statements.
- **Result export**: CSV / JSON / Markdown / HTML / SQL INSERT / TXT / XLSX.
- **Import wizard**: import data from local files into tables.
- **Keymap editor**: search actions inside the main window tabs, record new shortcuts, detect conflicts, filter by context; changes apply immediately and are written to `keymap.json`.
- **Settings**: connection, general, appearance, MCP, drivers, and about pages.
- **MCP server**: local stdio and HTTP transports, with capabilities and permissions managed inside the app.
- **User management**: view, edit, and authorize users.
- **Themes and languages**: multiple light, dark, and glass themes; follow system / Simplified Chinese / English / Japanese / Russian / Korean.
- **Update check**: checks GitHub Releases on startup.

## Download and install

The package is self-contained: the database layer is linked into the app process, so it starts ready to use with no extra service to install or start and no listening port.

- macOS Apple Silicon: `Omdb-<version>-arm64.dmg` (recommended) or `Omdb-<version>-arm64-mac.zip`
- The package is not signed with an Apple Developer ID. On first launch, right-click the app icon → Open.
- Connections, query history, and other data are stored in `~/Library/Application Support/Omdb/omdb-web/`, migrated from the legacy directory.
- Keymap overrides are stored in `~/Library/Application Support/Omdb/keymap.json`.

## Run from source

Rust 1.100+ is required (release builds use 1.100.1). The whole app is written in Rust; Node is not required.

```bash
# Build and run the desktop app (release)
make dev

# Build the desktop app only
make build

# Build the current Mac architecture's .app / .dmg / zip (output in dist/desktop-gpui/)
make package-macos
```

Or run cargo directly:

```bash
cd apps/desktop-gpui
cargo run --release
```

Both development runs and packaged builds store connections and history in `~/Library/Application Support/Omdb/omdb-web/`; set `OMDB_DATA_DIR` to another directory to isolate development data.

`make dev-backend` runs the optional `omdb-web` web service separately (`127.0.0.1:4225`); the desktop app does not use it.

## Packaging and release

```bash
sh apps/desktop-gpui/scripts/package-macos.sh arm64
# Outputs:
#   dist/desktop-gpui/Omdb.app
#   dist/desktop-gpui/Omdb-<version>-arm64.dmg
#   dist/desktop-gpui/Omdb-<version>-arm64-mac.zip
```

To publish a release:

1. Update `version` in `apps/desktop-gpui/Cargo.toml`;
2. Commit, push, and tag: `git tag desktop-v<version> && git push origin main desktop-v<version>`;
3. The `desktop-gpui-release` GitHub Actions workflow builds arm64 `.dmg` / `.zip` assets and publishes the Release.

## Repository layout

```
apps/desktop-gpui/        Rust + GPUI desktop app
crates/omdb-core/         database core, linked into the desktop process
crates/omdb-*             Rust crates for drivers, SQL dialects, optional web service
plugins/connection-types/ connection-type YAML (build-time input)
plugins/dialects/         dialect YAML (build-time input)
plugins/mappings/         DML mapping rules (runtime input)
skills/omdb/              agent skill embedded in the CLI
vendor/                   local patches for dependencies
assets/                   README artwork
tests/fixtures/           Rust test fixtures
```

## License and acknowledgements

This project is licensed under [Apache-2.0](LICENSE).

The project started from [t8y2/dbx](https://github.com/t8y2/dbx). Thanks to its authors and contributors for the foundation; the upstream `NOTICE` is retained.