# Changelog

All notable changes to the Omdb desktop app are documented here, in English
and Simplified Chinese. The app is versioned as `MAJOR.MINOR.PATCH`; every
entry corresponds to a `desktop-vX.Y.Z` GitHub tag and release.

## [Unreleased]

## [0.1.25] - 2026-12-23

### English

#### Fixed

- Fixed manually resized main window dimensions being reset after fully
  quitting and relaunching the app: `observe_window_bounds` now uses a
  250ms trailing debounce instead of dropping the final drag frames,
  `quit` / `on_app_quit` / `on_window_should_close` / `on_window_closed`
  synchronously flush the tracked main window size (using `viewport_size`
  while skipping fullscreen and detached windows), ultrawide displays up to
  8192px are preserved, and `cargo test` isolates `settings.json` from the
  real user profile.

### 中文

#### 修复

- 修复完全退出应用后重新启动时手动调整的窗口大小被重置的问题：将窗口缩放监听从
  会丢弃尾帧的 500ms 节流改为 250ms 尾沿防抖，在 `quit`、`on_app_quit`、
  `on_window_should_close` 与 `on_window_closed` 均同步落盘主窗口有效内容区尺寸
  （跳过全屏与独立子窗口，避免隐藏态回落到默认尺寸），放宽超宽屏宽度上限至
  8192px，并在测试环境下隔离 `settings.json` 避免覆盖真实用户配置。

## [0.1.24] - 2026-12-23

### English

#### Fixed

- Fixed empty horizontal grid lines and zebra stripes filling the unused
  space below the last data row when a table or query result has fewer rows
  than the viewport height: `DataTable` now renders real rows only,
  `GridDelegate::render_tr` applies the subtle alternating row tint
  (`table_even`) exclusively to real odd rows, and toggling zebra striping
  in Settings updates both active and cached tab grids.

### 中文

#### 修复

- 修复表格或查询结果数据不足一屏（如仅有一条数据）时，下方空白区域仍绘制多余
  水平表格线与占位斑马纹的问题：关闭组件内置占位行渲染，改为仅对真实奇数数据行
  应用柔和的隔行底色（`table_even`），并在切换设置时同步刷新当前与后台缓存的
  表格视图。

## [0.1.23] - 2026-12-22

### English

#### Added

- Dedicated **Table Export** dialog (`views/export_dialog.rs`) with target/format/scope configuration isolated from active-tab switches.
- **SQL Query History** tab (`Query → Query History`, `views/query_history.rs`) recording user-initiated SQL runs (`source: "sql"`) with connection/status/keyword filters, cursor pagination, and **Open in New Query** without auto-execution.
- Multi-line & JSON **Cell Viewer / Editor** dialog (`views/cell_editor.rs`) always available for inspection (including read-only, non-PK, and pending-delete rows), separating `Set NULL`, `Set Empty String`, and literal text editing with client-side `NOT NULL` metadata validation.
- **Multi-statement SQL execution** (`/api/query/execute-multi`) with a per-statement result-set switcher, execution result metadata cards (`affected_rows`, `truncated`, `QueryMessage` severity/code/detail/hint), and refusal of multi-statement `EXPLAIN`.
- Cross-connection **Quick-Open Palette** (`Cmd+P`, `views/quick_palette.rs`) indexing local in-memory connections, databases, tables, and workspace actions with explicit unloaded-tree load triggers, `PROD` / read-only badges, and workspace focus restoration so `Cmd+W` remains reliable after `Escape`.
- **SQL file workflow & shortcut refinements**: SQL file dirty tracking, context-aware `Cmd+S` (`Save`) and `Shift+Cmd+S` (`Save As`), and conflict-free bindings (`Ctrl+Tab` / `Ctrl+Shift+Tab`, `Cmd+.`, `Alt+Cmd+F`, `Cmd+P`).
- **Redis browser diagnostics & bulk pattern actions**: lazy visible-row `TYPE`/`TTL` metadata loading with Name/Type/TTL sorting, plus bounded, cancellable bulk Set TTL / Persist / Delete by pattern with preflight count caps (`5,000`), cluster/drift/no-rollback notices, production acknowledgment, live progress, and partial-failure reporting. (Key size / collection length diagnostics remain deferred pending core API support.)

#### Changed

- Unified canonical production protection (`is_production` / `production_databases`) backed by `omdb_core::production_safety` across connection form validation (requiring at least one database when selected-scope is active), scope-aware `PROD` and read-only badges, SQL/grid/designer/destructive confirmations, user administration, schema/data sync, import wizard, and Redis browser & console.
- Multi-statement inline grid saves now execute atomically inside a transaction (`/api/query/execute-transaction`) and fail closed on engines without transaction support.
- Expanded multi-dialect table operations (`dialect_ops.rs`) for Copy Table, Maintain Table, Privileges, and raw-JSON SQL dump with `DUMP_ROW_LIMIT` truncation warnings, alongside Table Designer DDL fixes for Oracle `ADD (...)`, MySQL `ON UPDATE CURRENT_TIMESTAMP`, and SQL Server `sp_rename`.

#### Fixed

- Fixed SQL `NULL` vs literal string `"NULL"` conflation by introducing an explicit `CellValue` representation across result tables, grid rendering, caches, pending edits, single/composite PK predicates, copy helpers, cell editor, and all export formats (JSON, SQL, CSV with configurable null marker, Markdown, HTML, TXT, XLSX), while keeping untouched new-row defaults distinct from explicit empty strings.
- Fixed Clear Table and Truncate Table running without confirmation or leaving active table tabs empty and columnless, and enforced fail-closed read-only guards across SQL, table menu, table designer, import wizard, and all Redis bridge mutations (including preventing `skip_safety_check` from overriding read-only connections).
- Fixed background/bulk tab closes and reloads silently discarding unsaved grid edits, SQL file edits, or Table Designer changes, and tightened Import Wizard post-import refresh/invalidation to match full table identity.
- Fixed Redis console `Up` / `Down` history navigation to preserve and restore the in-progress draft.

### 中文

#### 新增

- 新增独立 **表数据导出弹窗**（`views/export_dialog.rs`），支持独立配置导出目标、格式与范围，避免切换标签页导致的竞态错导。
- 新增 **SQL 查询历史** 标签页（`查询 → 查询历史`，`views/query_history.rs`），记录用户发起的 SQL 执行（`source: "sql"`），支持按连接/状态/关键字检索、游标分页加载，以及「在新查询中打开」（仅填充不自动执行）。
- 新增多行与 JSON **单元格查看 / 编辑器**（`views/cell_editor.rs`），任意单元格（含只读连接、无主键结果集、待删除行）均可查看；严格区分「设为 NULL」「设为空字符串」与字面量文本编辑，并结合列元数据提供已知 `NOT NULL` 客户端校验。
- 新增 **多语句 SQL 执行**（`/api/query/execute-multi`）与多结果集切换栏，保留 `affected_rows`、`truncated` 与 `QueryMessage`（级别/错误码/详情/提示）执行卡片，并对多语句 `EXPLAIN` 显式拒绝提示。
- 新增跨连接 **快速打开面板**（`Cmd+P`，`views/quick_palette.rs`），仅索引本地内存已加载的连接、数据库、表与工作区动作（输入过程零网络请求），为未加载连接/库提供显式加载入口、展示 `PROD` / `只读` 徽标，并在 `Esc` 关闭后恢复工作区焦点以保证 `Cmd+W` 正常响应。
- 完善 **SQL 文件与快捷键体验**：支持 SQL 文件脏状态追踪、上下文感知的 `Cmd+S` 保存与 `Shift+Cmd+S` 另存为，以及无冲突快捷键（`Ctrl+Tab` / `Ctrl+Shift+Tab`、`Cmd+.`、`Alt+Cmd+F`、`Cmd+P`）。
- 增强 **Redis 浏览器诊断与批量模式操作**：对可见行分批懒加载 `TYPE` / `TTL` 元数据并支持按名称/类型/TTL 排序；新增按当前 Pattern 的有界、可取消批量「设置 TTL / PERSIST / 删除」（上限 `5,000` 个 Key），提供预检计数、Cluster 逐 Key 路由与预检漂移/不可回滚提示、生产库强制勾选确认、实时进度取消与部分失败汇总。（大 Key 体积/集合长度诊断待核心安全 API 支持后补齐。）

#### 优化

- 统一基于 `omdb_core::production_safety` 的生产保护契约（`is_production` / `production_databases`），贯通连接表单校验（按库保护未选库时阻止保存）、按作用域展示的 `PROD` 与 `只读` 徽标、SQL/网格/表设计器/高危操作确认、用户权限管理、结构/数据同步、导入向导及 Redis 浏览器与控制台。
- 网格多语句批量保存改为通过事务接口（`/api/query/execute-transaction`）原子提交，对不支持事务的引擎 fail-closed 拒执行并给出明确提示。
- 抽取多方言表操作层（`dialect_ops.rs`），完善复制表、维护表、权限查询及原始 JSON SQL 转储（含 `DUMP_ROW_LIMIT` 截断提示），并修复表设计器中 Oracle `ADD (...)`、MySQL `ON UPDATE CURRENT_TIMESTAMP` 及 SQL Server `sp_rename` 的 DDL 生成。

#### 修复

- 修复 SQL `NULL` 与字面量字符串 `"NULL"` 混淆问题：引入显式 `CellValue` 类型贯通结果集、网格渲染、缓存、暂存编辑、单/联合主键谓词、复制、单元格编辑器及全部导出格式（JSON/SQL/CSV/Markdown/HTML/TXT/XLSX），同时区分新增行未编辑默认列与显式空字符串。
- 修复「清空表」「截断表」缺少二次确认及清空后活动表标签页空白无列的问题，并在 SQL、表菜单、表设计器、导入向导及全部 Redis 桥接写入口强制落库只读拦截（禁止 `skip_safety_check` 绕过只读策略）。
- 修复后台标签页/批量关闭及重载静默丢弃未保存网格编辑、SQL 文件或表设计器修改的问题，并修正导入向导完成后的精确表身份刷新与缓存失效逻辑。
- 修复 Redis 控制台 `↑`/`↓` 历史翻阅，保留并在返回底部时恢复当前未提交草稿。

## [0.1.22] - 2026-12-21

### English

#### Fixed

- Fixed `Cmd+W` (`CloseTab`) not responding after clicking a tab in the tab
  strip, closing a tab consecutively, or reloading a table grid: tab clicks,
  tab switches/closes, grid replacements, detached windows, and GPUI's
  `on_focus_lost` fallback now keep workspace focus inside `Omdb` instead of
  letting orphaned focus handles fall back to `Root`.

### 中文

#### 修复

- 修复鼠标点击标签、连续关闭标签或重新加载表数据后按 `Cmd+W`（关闭标签页）
  无反应的问题：在标签点击、切换/关闭标签、表格重建、独立窗口以及
  `on_focus_lost` 兜底中保持工作区焦点归属 `Omdb`，避免失效焦点回落至根节点
  导致 `Workspace` 快捷键失效。

## [0.1.21] - 2026-12-17

### English

#### Added

- Table pagination **First Page** and **Last Page** controls alongside
  Previous/Next, with on-demand total row counting across SQL dialects,
  Cypher, nGQL, SOQL, and structured stores (`/api/table/count`), cancellable
  Last Page loading, `Page X / Y` display when total rows are known, and
  per-tab total count persistence across tab switches.

#### Changed

- On macOS, closing the main window now hides the app instead of destroying the
  window (exiting native fullscreen first when needed), preserving open tabs and
  workspace state until Quit (`Cmd+Q`) and restoring the tracked main window on
  Dock reopen or Bring All to Front.
- Redesigned the GitHub Pages product website (`site/`) with Apple Liquid Glass
  UI, floating glass navigation, and refined hero, FAQ, and release header
  styling.

### 中文

#### 新增

- 表数据分页栏新增 **首页** 与 **尾页** 按钮，支持按需查询总行数（覆盖 SQL 方言、
  Cypher、nGQL、SOQL 及 MongoDB/ES/Solr/CouchDB/Meilisearch/Nacos/Consul 结构化计数
  端点 `/api/table/count`）、可中断的末页跳转、已知总行数时展示 `第 X / Y 页`，
  以及跨标签页保存与恢复总行数状态。

#### 优化

- 在 macOS 上点击主窗口关闭按钮改为隐藏应用而非销毁窗口（全屏状态下会先退出
  原生全屏再隐藏），保留打开的标签页与工作区状态直至主动退出（`Cmd+Q`），点击
  Dock 图标或「前置全部窗口」时直接恢复原主窗口。
- 使用 Apple Liquid Glass UI 视觉风格重塑 GitHub Pages 产品官网（`site/`），
  优化悬浮玻璃导航栏、首屏指标、FAQ 与版本徽章排版。

## [0.1.20] - 2026-12-16

### English

#### Added

- Dedicated Navicat-style Table Designer tab (`TabKind::TableDesigner`) for
  both **New Table** and **Design Table**, supporting inline column editing
  (name, type/length/decimals, `Not Null`, primary key, comment, plus default
  value presets, `AUTO_INCREMENT`, and `UNSIGNED` in the field inspector),
  indexes, foreign keys, table options, and live `CREATE` / `ALTER` SQL preview
  across MySQL, PostgreSQL, SQLite, SQL Server, and Oracle/Dameng dialects.
- Static product website in `site/` (with real theme screenshots, 104 data
  source explorer, bilingual ZH/EN UI, and smart release download links) plus
  automated GitHub Pages deployment via `.github/workflows/pages.yml`.

#### Changed

- Moved **New Table** from the table context menu to the database context menu,
  replacing the single-line prompt and read-only props sidebar flow with the
  full Table Designer tab.

### 中文

#### 新增

- 新增 Navicat 风格的独立 **表设计器** 标签页（`TabKind::TableDesigner`），统一承载
  「新建表」与「设计表」，支持字段行内编辑（名称、类型/长度/小数点、非空、主键、
  注释及底部默认值预设/自增/无符号属性面板）、索引、外键、表选项及实时
  `CREATE` / `ALTER` SQL 预览（适配 MySQL、PostgreSQL、SQLite、SQL Server 与
  Oracle/达梦方言）。
- 新增 GitHub Pages 产品官网（`site/`，包含 6 套主题真实应用截图、104 种数据源
  分类检索、中英双语与自动识别系统下载）及 `.github/workflows/pages.yml` 自动部署
  工作流。

#### 优化

- 将「新建表」从表右键菜单移动至数据库右键菜单中，替代原先单行弹窗与只读属性面板，
  新建表与设计表均在新开标签页中完成字段、索引与外键修改。

## [0.1.19] - 2026-12-16

### English

#### Added

- Conditional version-colored update indicator beside the top-right Settings
  button (`Patch` blue, `Minor` amber, `Major` red) that opens the release
  notes and download dialog on click.
- Batch row management for selected grid rows: `Cmd+C`, right-click Copy /
  Copy As (TSV, CSV, JSON, Insert SQL, Update SQL), `Export Selected Rows` in
  all export formats for both table and query results, batch row deletion, and
  a status-bar selected-row count indicator.

#### Changed

- Switched update checking from upstream `t8y2/dbx` to `Cenuon/omdb` GitHub
  Releases with `desktop-v` tag parsing, redirect fallback, and locale-aware
  bilingual release notes extraction.
- Converted grid drag selection (`Drag`, `Shift + Click`, `Cmd/Ctrl + Click`)
  to whole-row selection using the same row selection background color as
  single-row clicks.
- Unified Settings window controls to `Size::Small` (`h_6`) with aligned
  column widths across General, Appearance, Data & Editor, MCP, Connections,
  Drivers, and About pages.

#### Fixed

- Enhanced sidebar group drag-and-drop reordering across group headers, sticky
  headers, grouped/ungrouped connections, and the bottom drop zone with
  direction-aware insertion borders.

### 中文

#### 新增

- 右上角设置按钮旁新增条件显示的更新图标，仅在有新版本时出现，并按版本跨度显示不同颜色（补丁/默认蓝色、次版本黄色、主版本红色），点击可直接打开更新日志与下载弹窗。
- 数据表格选中的多行支持批量管理：`Cmd+C` 与右键「复制」「复制为」（TSV / CSV / JSON / Insert 语句 / Update 语句）、「导出选中行」（覆盖全部导出格式，支持表浏览与查询结果）、批量删除行，以及底部状态栏「已选 N 行」计数提示。

#### 优化

- 将版本更新检查从上游 `t8y2/dbx` 切换至本仓库 `Cenuon/omdb` GitHub Releases，支持 `desktop-v` 标签解析、重定向回退及按界面语言自动提取中英文发行说明。
- 将数据表格左键拖动、连选与多选改为整行选中，并与单击选中行统一使用相同的选中背景色。
- 统一设置窗口内输入框、下拉选择框、开关与按钮的控件尺寸为 `Size::Small`，并对齐右栏控件宽度。

#### 修复

- 完善侧边栏分组拖拽排序，支持拖放至目标组标题（含吸顶组标题）、组内连接、未分组连接及底部放置区，按拖拽方向显示上下插入提示线并持久化排序。

## [0.1.18] - 2026-12-16

### English

#### Added

- Enriched Settings window organized into 7 pages (`General`, `Appearance`,
  `Data & Editor`, `MCP`, `Connections & Proxy`, `Drivers`, `About`) with
  default page size, custom `NULL` placeholder, grid stripe/density/row height
  controls, SQL editor and destructive-mutation confirmation settings, proxy mode
  overrides (`System` / `Direct` / `Custom`), update channel/mirror selection,
  and quick links to the data folder, themes folder, and changelog.
- Native application menu bar (`Omdb`, `File`, `Edit`, `Query`, `Tools`,
  `View`, `Window`, `Help`) with synced toggle checkmarks and shortcuts.
- Sidebar connection tree drag-and-drop: reorder folders and connections, move
  connections into or across groups, and drag connections out to the root list
  with persisted ungrouped ordering.
- Data grid mouse drag/sweep selection across cells and the row-number gutter,
  `Shift + Click` range extension, highlight tint with perimeter borders, and
  multi-cell copy (`Cmd+C` TSV and right-click Copy / Copy As CSV & JSON).

### 中文

#### 新增

- 全面充实应用设置，拆分为 7 个页面（通用、外观、数据与编辑器、MCP、连接与代理、
  驱动商店、关于），支持默认分页条数、`NULL` 占位文本、表格斑马纹/行高与紧凑度、
  SQL 编辑器与危险写操作确认开关、代理模式覆盖（系统/直连/自定义）、更新通道与
  下载源切换，以及数据目录、主题目录与更新日志快捷入口。
- 新增桌面端顶部原生菜单栏（`Omdb`、文件、编辑、查询、工具、视图、窗口、帮助），
  支持快捷键及视图勾选状态同步。
- 左侧连接树支持鼠标拖拽排序（分组与连接）、拖入分组、跨组移动以及拖回未分组
  根目录并持久化顺序。
- 数据表格支持鼠标左键滑动框选单元格与行号列整行连选、`Shift + 单击` 扩展选区、
  高亮外框绘制，以及多格矩阵复制（`Cmd+C` TSV 与右键「复制」「复制为 CSV / JSON」）。

## [0.1.17] - 2026-12-15

### English

#### Added

- Database and object browsing for Etcd, ZooKeeper, MongoDB, DynamoDB,
  Elasticsearch, Easysearch, Solr, CouchDB, Meilisearch, Message Queues
  (Pulsar, Kafka, RocketMQ, RabbitMQ), Nacos, Consul, and MQTT, with
  engine-specific sidebar group labels and loading/empty states.
- Structured table data browsing (`POST /api/table/data`) for non-SQL
  document, search, vector, HBase, message-queue, registry, and KV engines,
  with inline SQL editing disabled on non-relational grids.
- Engine-adapted table properties inspector (`GET /api/schema/object-definition`),
  with tailored tab titles, JSON/SQL definition viewer, and per-tab error
  recovery so one unsupported metadata endpoint never blocks the whole panel.
- In-place **Install Driver** action inside connection test error cards when a
  managed driver is missing or corrupt.

#### Fixed

- Cold connections now initialize their pool on sidebar expand, and database
  expansion/table opening resolve preferred default schemas (`public`, `dbo`,
  `main`, `default`) while skipping system schemas.
- Driver, plugin marketplace, changelog, and update downloads now honor the
  system HTTP/HTTPS proxy while keeping database and local connections direct,
  and official download/update endpoints are restored.

### 中文

#### 新增

- 补齐 Etcd、ZooKeeper、MongoDB、DynamoDB、Elasticsearch、Easysearch、Solr、
  CouchDB、Meilisearch、消息队列（Pulsar / Kafka / RocketMQ / RabbitMQ）、
  Nacos、Consul 与 MQTT 的库与对象枚举，并适配侧边栏分组标题及加载中/空列表提示。
- 新增非 SQL 引擎结构化数据读取接口（`POST /api/table/data`），支持文档、
  检索、向量、HBase、消息队列、配置注册中心与 KV 对象直接打开表数据，并在非关系型
  网格中禁用无效的行内 SQL 编辑。
- 数据表属性面板按数据库与连接类型适配（`GET /api/schema/object-definition`），
  支持差异化标签页标题、JSON/SQL 只读定义视图以及单标签页独立容错与重试。
- 连接测试因托管驱动缺失或损坏失败时，错误卡片支持直接点击**安装驱动**。

#### 修复

- 冷连接首次展开时自动初始化连接池；展开数据库和打开数据表时自动优选默认
  Schema（`public` / `dbo` / `main` / `default`）并跳过系统 Schema。
- 驱动下载、插件市场、更新检查与更新日志请求支持遵循系统 HTTP/HTTPS 代理，同时
  保持数据库连接与本地连接直连，并修复官方下载与更新地址。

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