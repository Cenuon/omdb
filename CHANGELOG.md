# Changelog

All notable changes to the Omdb desktop app are documented here. The app is
versioned as `MAJOR.MINOR.PATCH`; every entry corresponds to a
`desktop-vX.Y.Z` GitHub tag and release.

## [Unreleased]

## [0.1.16] - 2026-12-14

### Added

- Windows x64 and Linux x64 release packages, plus a macOS Intel build next to
  the existing Apple Silicon one.
- Changelog-driven release notes, so every GitHub release carries a readable
  summary instead of only a compare link.

### Fixed

- External links and folders open with the platform's native handler on
  Windows and Linux instead of relying on macOS `open`.
- Windows release builds no longer open a console window behind the app.

## [0.1.15] - 2026-12-14

### Added

- Dedicated brand icons for the remaining connection presets: Kyuubi, Spark,
  GoldenDB, PolarDB, GreatSQL, YashanDB, Transwarp Inceptor, Oscar, Xugu,
  Milvus, VictoriaMetrics, Nacos, rqlite, Manticore Search, and Turso.

### Fixed

- The sidebar and connection overlays now use the same icon resolver as the
  connection dialog, so engines without a built-in glyph no longer fall back
  to a generic box or database icon.

## [0.1.14] - 2026-12-14

### Fixed

- Switching from one table tab to another no longer keeps the previous table's
  filter and sort values.

### Documentation

- Added six theme screenshots to the README and the localized docs, using
  fictional demo connections and data.

## [0.1.13] - 2026-12-11

### Added

- The sidebar is resizable and can be collapsed, with `Cmd+B` / `Ctrl+B` as
  the default toggle shortcut.
- Updated the SQL Server icon and added localized strings for the sidebar
  actions.

### Changed

- Polished the shell layout, sidebar animation, and window chrome.

## [0.1.12] - 2026-12-10

### Documentation

- Rewrote the README with a feature tour, architecture overview, and build and
  release instructions.
- Added localized READMEs for Simplified Chinese, Japanese, Korean, and
  Russian.

## [0.1.11] - 2026-12-10

### Added

- ER diagrams generated from live schemas.
- Data sync and schema sync tools for moving rows and structures between
  databases.
- Redis key browser with key inspection and a command console.
- Full UI localization for English, Simplified Chinese, Japanese, Korean, and
  Russian.
- User administration and richer connection management flows.

## [0.1.10] - 2026-12-09

### Added

- Dedicated SVG icons for the broader database catalog, including Access,
  Cloudberry, CnosDB, Doris, Dremio, DynamoDB, Exasol, GaussDB, GBase, HBase,
  and HighGo.

### Changed

- Updated the GaussDB PostgreSQL fork and the MySQL compatibility fork, along
  with workspace dependencies.

## [0.1.9] - 2026-12-08

### Fixed

- Release CI now installs Rust 1.100.1 through the stable rust-toolchain action
  so the pinned toolchain resolves reliably.

## [0.1.8] - 2026-12-07

### Added

- Remember the main window size across launches.
- `Cmd+W` closes the active tab and `Cmd+R` refreshes the current view.
- Multilingual READMEs.

### Fixed

- Context menus no longer clip their item list.
- The status bar stays inside the window.

### Changed

- Removed the remaining upstream desktop, agent, and JavaScript tooling, and
  reused CI caches across release tags.

## [0.1.7] - 2026-12-07

### Changed

- Cached data-grid fit widths, stopping the grid from rescanning cell text for
  every visible row while scrolling.
- Added in-process backend documentation and removed the unused sidecar from
  the development and packaging scripts.

## [0.1.6] - 2026-12-04

### Changed

- Rebranded as Omdb and replaced the previous frontend with a native Rust +
  GPUI desktop app running `omdb-core` in-process, without a localhost
  sidecar.