# Changelog

All notable changes to the Omdb desktop app are documented here, in English
and Simplified Chinese. The app is versioned as `MAJOR.MINOR.PATCH`; every
entry corresponds to a `desktop-vX.Y.Z` GitHub tag and release.

## [Unreleased]

## [0.1.16] - 2026-12-14

### English

#### Added

- Windows x64 and Linux x64 release packages, plus a macOS Intel build next to
  the existing Apple Silicon one.
- Changelog-driven release notes, so every GitHub release carries a readable
  summary instead of only a compare link.

#### Fixed

- External links and folders open with the platform's native handler on
  Windows and Linux instead of relying on macOS `open`.
- Windows release builds no longer open a console window behind the app.

### 中文

#### 新增

- 新增 Windows x64 与 Linux x64 发行包，并在 Apple Silicon 之外增加 macOS
  Intel 构建。
- 发布说明改为由更新日志生成，每个 GitHub Release 都有可读的变更摘要，
  不再只有对比链接。

#### 修复

- Windows 与 Linux 上使用系统默认程序打开外部链接和文件夹，不再依赖
  macOS 的 `open`。
- Windows 发行版不再在应用后面弹出控制台窗口。

## [0.1.15] - 2026-12-14

### English

#### Added

- Dedicated brand icons for the remaining connection presets: Kyuubi, Spark,
  GoldenDB, PolarDB, GreatSQL, YashanDB, Transwarp Inceptor, Oscar, Xugu,
  Milvus, VictoriaMetrics, Nacos, rqlite, Manticore Search, and Turso.

#### Fixed

- The sidebar and connection overlays now use the same icon resolver as the
  connection dialog, so engines without a built-in glyph no longer fall back
  to a generic box or database icon.

### 中文

#### 新增

- 为剩余连接预设补充品牌图标：Kyuubi、Spark、GoldenDB、PolarDB、GreatSQL、
  YashanDB、Transwarp Inceptor、Oscar、Xugu、Milvus、VictoriaMetrics、
  Nacos、rqlite、Manticore Search 与 Turso。

#### 修复

- 侧边栏与连接浮层改为使用与连接对话框相同的图标解析器，缺少内置图标的
  数据库不再回退到通用方框或数据库图标。

## [0.1.14] - 2026-12-14

### English

#### Fixed

- Switching from one table tab to another no longer keeps the previous table's
  filter and sort values.

#### Documentation

- Added six theme screenshots to the README and the localized docs, using
  fictional demo connections and data.

### 中文

#### 修复

- 从一个表标签切换到另一个表标签时，不再保留上一个表的筛选和排序值。

#### 文档

- 在 README 与本地化文档中加入六张主题截图，全部使用虚构的演示连接与数据。

## [0.1.13] - 2026-12-11

### English

#### Added

- The sidebar is resizable and can be collapsed, with `Cmd+B` / `Ctrl+B` as
  the default toggle shortcut.
- Updated the SQL Server icon and added localized strings for the sidebar
  actions.

#### Changed

- Polished the shell layout, sidebar animation, and window chrome.

### 中文

#### 新增

- 侧边栏支持调整宽度与折叠，默认快捷键为 `Cmd+B` / `Ctrl+B`。
- 更新 SQL Server 图标，并为侧边栏操作补充本地化文案。

#### 变更

- 优化外壳布局、侧边栏动画与窗口外观。

## [0.1.12] - 2026-12-10

### English

#### Documentation

- Rewrote the README with a feature tour, architecture overview, and build and
  release instructions.
- Added localized READMEs for Simplified Chinese, Japanese, Korean, and
  Russian.

### 中文

#### 文档

- 重写 README，加入功能导览、架构概览以及构建与发布说明。
- 新增简体中文、日文、韩文与俄文本地化 README。

## [0.1.11] - 2026-12-10

### English

#### Added

- ER diagrams generated from live schemas.
- Data sync and schema sync tools for moving rows and structures between
  databases.
- Redis key browser with key inspection and a command console.
- Full UI localization for English, Simplified Chinese, Japanese, Korean, and
  Russian.
- User administration and richer connection management flows.

### 中文

#### 新增

- 根据实时数据库结构生成 ER 图。
- 数据同步与结构同步工具，可在数据库之间迁移行与表结构。
- Redis 键浏览器，支持查看键内容与命令控制台。
- 完整的界面本地化：英文、简体中文、日文、韩文与俄文。
- 用户管理以及更完整的连接管理流程。

## [0.1.10] - 2026-12-09

### English

#### Added

- Dedicated SVG icons for the broader database catalog, including Access,
  Cloudberry, CnosDB, Doris, Dremio, DynamoDB, Exasol, GaussDB, GBase, HBase,
  and HighGo.

#### Changed

- Updated the GaussDB PostgreSQL fork and the MySQL compatibility fork, along
  with workspace dependencies.

### 中文

#### 新增

- 为更广泛的数据库目录补充专用 SVG 图标，包括 Access、Cloudberry、CnosDB、
  Doris、Dremio、DynamoDB、Exasol、GaussDB、GBase、HBase 与 HighGo。

#### 变更

- 更新 GaussDB PostgreSQL 分支与 MySQL 兼容分支，并更新工作区依赖。

## [0.1.9] - 2026-12-08

### English

#### Fixed

- Release CI now installs Rust 1.100.1 through the stable rust-toolchain action
  so the pinned toolchain resolves reliably.

### 中文

#### 修复

- 发布 CI 改用 stable rust-toolchain action 安装 Rust 1.100.1，确保固定
  工具链可靠解析。

## [0.1.8] - 2026-12-07

### English

#### Added

- Remember the main window size across launches.
- `Cmd+W` closes the active tab and `Cmd+R` refreshes the current view.
- Multilingual READMEs.

#### Fixed

- Context menus no longer clip their item list.
- The status bar stays inside the window.

#### Changed

- Removed the remaining upstream desktop, agent, and JavaScript tooling, and
  reused CI caches across release tags.

### 中文

#### 新增

- 记住主窗口大小，下次启动时恢复。
- `Cmd+W` 关闭当前标签，`Cmd+R` 刷新当前视图。
- 多语言 README。

#### 修复

- 上下文菜单不再裁掉部分菜单项。
- 状态栏保持在窗口内部。

#### 变更

- 移除残留的上游 desktop、agent 与 JavaScript 工具，并在发布标签之间复用
  CI 缓存。

## [0.1.7] - 2026-12-07

### English

#### Changed

- Cached data-grid fit widths, stopping the grid from rescanning cell text for
  every visible row while scrolling.
- Added in-process backend documentation and removed the unused sidecar from
  the development and packaging scripts.

### 中文

#### 变更

- 缓存数据表格的适配宽度，滚动时不再对每个可见行重新测量单元格文本。
- 补充进程内后端文档，并从开发与打包脚本中移除未使用的 sidecar。

## [0.1.6] - 2026-12-04

### English

#### Changed

- Rebranded as Omdb and replaced the previous frontend with a native Rust +
  GPUI desktop app running `omdb-core` in-process, without a localhost
  sidecar.

### 中文

#### 变更

- 更名为 Omdb，并用原生 Rust + GPUI 桌面应用替换此前的前端；`omdb-core`
  在进程内运行，不需要本地 sidecar。