<div align="center">

<img src="../assets/logo.png" width="128" alt="Omdb 图标" />

# Omdb · Oh My Database

**Rust + GPUI 原生桌面数据库客户端**

连接 → Schema 树 → 表数据浏览与编辑 → SQL 编辑器 → Redis 浏览器 → ER 关系图 → 结构与数据同步 → 内置 MCP 服务。

[English](../README.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [Русский](README.ru.md) · [한국어](README.ko.md)

<a href="https://github.com/Cenuon/omdb/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/Cenuon/omdb?sort=semver&display_name=tag"></a>
<img alt="平台" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey">
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.100.1-orange">
<a href="../LICENSE"><img alt="许可证" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>

[官网介绍](https://cenuon.github.io/omdb) · [下载安装包](https://github.com/Cenuon/omdb/releases) · [问题反馈](https://github.com/Cenuon/omdb/issues) · [架构说明](../crates/ARCHITECTURE.md)

</div>

---

## 项目简介

- **纯 Rust + GPUI 原生桌面端**：GPU 加速的原生桌面应用，不依赖 Electron、WebView、浏览器运行时或 Node.js。
- **进程内自包含数据库内核**：`crates/omdb-core` 直接编译链接进桌面进程（`apps/desktop-gpui/src/backend.rs`）。连接管理、元数据读取、SQL 执行、同步任务与 MCP 工具全部在应用进程内完成，无需后台守护进程或额外监听端口（`crates/omdb-web` 仅作为可选 Web 服务保留）。
- **定制 Metal 渲染与玻璃主题**：基于本地定制的 `gpui-pre` / `gpui-pre-apple` 渲染栈，支持真实毛玻璃（`BackdropBlur`）半透明效果与多种明暗/高对比主题。
- **真实数据库驱动**：界面呈现的所有连接、库/Schema、表、字段类型、约束、Redis 键与查询结果均由真实驱动层实时返回。

---

## 界面截图

同一张演示数据表在六种主题下的效果。截图使用本地示例数据库，数据均为虚构。

<p align="center">
  <a href="../assets/screenshots/theme-01.png"><img src="../assets/screenshots/theme-01.png" width="49%" alt="Omdb 数据表（浅色主题）" /></a>
  <a href="../assets/screenshots/theme-02.png"><img src="../assets/screenshots/theme-02.png" width="49%" alt="Omdb 数据表（深色玻璃主题）" /></a>
  <br />
  <a href="../assets/screenshots/theme-03.png"><img src="../assets/screenshots/theme-03.png" width="49%" alt="Omdb 数据表（深色主题）" /></a>
  <a href="../assets/screenshots/theme-04.png"><img src="../assets/screenshots/theme-04.png" width="49%" alt="Omdb 数据表（黑色主题）" /></a>
  <br />
  <a href="../assets/screenshots/theme-05.png"><img src="../assets/screenshots/theme-05.png" width="49%" alt="Omdb 数据表（浅色玻璃主题）" /></a>
  <a href="../assets/screenshots/theme-06.png"><img src="../assets/screenshots/theme-06.png" width="49%" alt="Omdb 数据表（冷色浅色主题）" /></a>
</p>

---

## 支持的数据源（104 种预设）

| 分类 | 数量 | 支持的数据库与组件 |
| --- | :---: | --- |
| **SQL / 关系型** | 16 | MySQL、PostgreSQL、SQL Server、Oracle、MariaDB、Firebird、CockroachDB、DB2、Informix、Cloud Spanner、InterSystems IRIS、InterSystems Caché、Dolt、JDBCX、Custom (MySQL)、Custom (PostgreSQL) |
| **分析型与 OLAP** | 25 | ClickHouse、Apache Cloudberry、Databend、Doris、SelectDB、StarRocks、SAP HANA、Teradata、Vertica、Exasol、Amazon Redshift、Snowflake、Trino、PrestoSQL、Hive、Apache Kyuubi、Apache Impala、Apache Spark、Dremio、Kylin、Apache Ignite、Apache Ignite 3、BigQuery、Databricks SQL、Salesforce |
| **分布式与国产企业级** | 22 | TiDB、OceanBase、OpenTenBase、金篆 GoldenDB、TDSQL、PolarDB (MySQL)、GreatSQL、达梦 Dameng、金仓 KingbaseES、openGauss、GaussDB、南大通用 GBase、瀚高 HighGo、KWDB、优炫 UXDB、崖山 YashanDB、海量 Vastbase、星环 Inceptor、ArgoDB、科蓝 SUNDB、神通 OSCAR、虚谷 XuguDB |
| **轻量与嵌入式** | 7 | SQLite、DuckDB、Microsoft Access、H2、Turso、RQLite、Cloudflare D1 |
| **文档 / KV / 搜索 / 宽列** | 12 | MongoDB、Amazon DynamoDB、Redis、Valkey、Elasticsearch、Easysearch、Meilisearch、Apache Solr、Apache CouchDB、Cassandra、Apache HBase、Manticore Search |
| **图数据库与向量 / AI** | 6 | Neo4j、NebulaGraph、Qdrant、Milvus、Weaviate、ChromaDB |
| **时序数据库** | 7 | InfluxDB、InfluxDB 3.x、TDengine、CnosDB、QuestDB、Apache IoTDB、VictoriaMetrics |
| **消息队列** | 5 | Apache Pulsar、Apache Kafka、Apache RocketMQ、RabbitMQ、MQTT |
| **注册与配置中心** | 4 | etcd、Apache ZooKeeper、Nacos、Consul |

---

## 核心功能

### 连接管理与安全
- **4 标签连接向导**：按数据库类型动态生成 **基础**、**TLS / SSL**、**传输与 SSH 隧道**、**高级** 表单，并支持一键连接测试。
- **侧边栏组织**：多级分组文件夹、颜色标签、星标置顶、多套已保存连接配置文件（Profile）切换、隐藏空数据库开关与快速检索过滤。
- **生产保护与驱动管理**：内置生产库保护校验与 Driver Store（可安装/管理外部 JDBC 与 sidecar 驱动）。

### Schema 与表数据浏览
- **多标签工作区**：可同时打开表数据、SQL 查询、数据库概览、ER 关系图、Redis 浏览器与同步面板，并支持将标签页分离到独立窗口。
- **对象结构查看**：展开数据库/Schema 浏览表列表，查看列定义、主键、索引、外键、触发器与 DDL。
- **交互式数据表格**：支持带自动补全的 `WHERE` / `ORDER BY` 筛选栏、列显示/隐藏切换、排序、分页、查询耗时与行数统计、单元格内联编辑及侧边行详情检查器。

### SQL 编辑器
- **Tree-sitter SQL 语法高亮**：支持关键字、表名与列名自动补全。
- **智能语句执行**：支持运行光标所在语句或选中 SQL（`Cmd+Enter`）、SQL 格式化与查询历史回溯。

### Redis / Valkey 工作区
- **逻辑库集成**：激活连接后直接在侧边栏列出 `db0..dbN` 及各库 Key 数量，双击打开对应库的键浏览器。
- **键空间扫描与值编辑**：增量 `SCAN` 扫描、通配符过滤与类型筛选（`String`、`Hash`、`List`、`Set`、`ZSet`、`Stream`、`JSON`）；支持 TTL 修改、新建/重命名/删除键，以及按类型定制的值编辑器（支持 JSON 格式化）。
- **命令控制台**：交互式执行 Redis 命令、支持历史记录回溯，并对危险命令弹出安全确认提示。

### 交互式 ER 关系图
- **可视化画布**：带点阵背景的无限画布，支持拖拽表卡片、自动正交路由物理外键与推断关联连线。
- **交互与布局持久化**：支持 `25%–200%` 缩放、画布平移、表搜索聚焦、注释/推断关系开关、卡片移动撤销与重做（Undo/Redo），以及按数据库持久化卡片位置。
- **导出能力**：支持导出为 **SVG** 矢量图或 **Mermaid** ER 定义文本。

### 结构同步与数据同步
- **结构同步（Schema Sync）**：跨连接/跨库比对表、函数、序列、规则与所有者差异，支持按 **新增 / 修改 / 删除** 过滤、自定义对比选项、预览正向同步 SQL 与回滚 SQL，并实时输出执行日志。
- **数据同步（Data Sync）**：同时提供 **行级差异对比同步**（差异明细 + 同步 SQL 预览 + 执行日志）与 **整表批量传输**（`追加` / `按主键更新插入` / `清空重写` 三种模式，`500 / 1000 / 2000 / 5000` 批量大小与实时进度条）。

### 数据导入与导出
- **多格式导出**：CSV、JSON、Markdown、HTML、SQL `INSERT`、TXT、Excel（`XLSX`）。
- **导入向导**：支持将 CSV、TSV（`tab`）、JSON、Excel（`.xlsx` / `.xls` / `.xlsm` / `.xlsb` / `.ods`）与 SQL 文件导入到目标表。

### 内置 MCP（Model Context Protocol）服务
- **双接入方式**：支持本地 `stdio`（推荐）与本机 `HTTP` 监听（支持 Bearer Token 生成与轮换）。
- **层级权限策略**：支持按 `数据库 > 连接 > 分组 > 全局` 四级继承控制只读、写入及高危 SQL 权限。
- **交互审批与调用审计**：高风险 SQL 或工具调用会在应用内弹出阻塞式审批窗口；提供独立 **MCP 调用记录** 标签页，支持状态/关键字筛选、保留条数配置与清理。

### 用户权限与个性化
- **用户与授权管理**：支持查看、新建、编辑、复制数据库用户及管理授权。
- **主题与排版**：内置浅色、深色、浅色玻璃、深色玻璃模式及 15 套精选预设（`Omdb Black/Dark/Light`、`Gruvbox Dark/Light`、`Catppuccin Mocha/Latte`、`GitHub Dark/Light`、`Tokyo Night / Day`、`Dracula / Light`、`One Dark / Light`），支持导入 **VS Code** 与 **Zed** 主题；支持独立配置界面 / 数据 / 查询字体、字号与 `75%–175%` 界面缩放。
- **快捷键与多语言**：内置键位映射编辑器（修改即时生效并保存至 `keymap.json`）；支持 简体中文 / English / 日本語 / Русский / 한국어（及跟随系统）；启动时自动检查 GitHub Releases 更新。

---

## 默认快捷键

| 操作 | 默认快捷键 | 生效上下文 |
| --- | --- | --- |
| 刷新当前视图与连接树 | `Cmd+R` | 全局 |
| 新建 SQL 查询标签页 | `Cmd+Y` | 全局 |
| 运行查询 | `Cmd+Enter` | 编辑器 (`Input`) |
| 关闭当前标签页 | `Cmd+W` | 工作区 (`Workspace`) |
| 打开设置 | `Cmd+,` | 全局 |
| 打开键位映射编辑器 | `Cmd+K Cmd+S` | 全局 |
| 打开主题选择器 | `Cmd+K Cmd+T` | 全局 |
| 退出 Omdb | `Cmd+Q` | 全局 |

---

## 下载与安装

安装包完全自包含：数据库核心直接编入应用进程，无需安装额外数据库服务或开启后台端口。

- **macOS Apple Silicon**：`Omdb-<版本>-arm64.dmg`（推荐）或 `Omdb-<版本>-arm64-mac.zip`。
- **macOS Intel**：`Omdb-<版本>.dmg` 或 `Omdb-<版本>-mac.zip`。
- **Windows x64**：`Omdb-<版本>-windows-x64.zip`，解压后运行 `Omdb.exe`。
- **Linux x64**：Debian/Ubuntu 使用 `Omdb-<版本>-linux-x64.deb`，免安装版为 `Omdb-<版本>-linux-x64.tar.gz`。
- 所有安装包均发布在 [GitHub Releases](https://github.com/Cenuon/omdb/releases)，每个版本的改动见[更新日志](../CHANGELOG.md)。

**首次启动说明**

- macOS 发行包采用本地 Ad-hoc 签名（未使用 Apple Developer ID 公证），首次运行请右键点击 `Omdb.app` → **打开**。
- Windows 发行包未签名，SmartScreen 可能要求确认：点击**更多信息** → **仍要运行**。
- Linux 免安装版解压后，在目录中运行 `./Omdb`。

**本地数据目录**

- macOS：`~/Library/Application Support/Omdb/omdb-web/`
- Windows：`%APPDATA%\Omdb\omdb-web\`
- Linux：`${XDG_DATA_HOME:-~/.local/share}/Omdb/omdb-web/`
- 连接配置、查询历史与应用状态保存在该目录；键位映射在相邻的 `Omdb/keymap.json`，导出文件默认写入系统下载目录。可通过 `OMDB_DATA_DIR` 环境变量覆盖数据目录。

---

## 从源码构建与测试

需要 **Rust 1.100+**（CI 发布构建固定为 **Rust 1.100.1**）。整个桌面客户端完全由 Rust 实现，无需 Node.js。

```bash
# 构建并运行桌面端应用（release 模式）
make dev

# 仅编译桌面端应用（release 模式）
make build

# 生成 .app / .dmg / .zip（输出至 dist/desktop-gpui/）
make package-macos

# 快速检查与工作区测试
make cargo-check-fast
make cargo-test-fast
```

也可以直接使用 Cargo 运行或测试桌面端：

```bash
# 直接运行 release 桌面应用
cd apps/desktop-gpui
cargo run --release

# 运行桌面端单元测试
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --bin omdb -- --skip http_service_requires_token_and_serves_safe_tools

# 运行无头 Metal 模糊与遮挡像素回归测试（macOS）
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --test backdrop_blur
```

调试开发时可设置 `OMDB_DATA_DIR=/path/to/dir` 隔离数据目录。`make dev-backend` 可单独启动可选的 `omdb-web` 服务（`127.0.0.1:4225`），桌面端不依赖该服务。

### 打包与发版

```bash
sh apps/desktop-gpui/scripts/package-macos.sh arm64
# 产物：
#   dist/desktop-gpui/Omdb.app
#   dist/desktop-gpui/Omdb-<版本>-arm64.dmg
#   dist/desktop-gpui/Omdb-<版本>-arm64-mac.zip

# Windows：生成免安装 zip（在 Windows 上运行）
pwsh -File apps/desktop-gpui/scripts/package-windows.ps1

# Linux：生成 tar.gz 与 .deb（在 Linux 上运行）
sh apps/desktop-gpui/scripts/package-linux.sh
```

发版流程：

1. 在 [CHANGELOG.md](../CHANGELOG.md) 中添加 `## [<版本>]` 小节；工作流会用它作为发布说明。
2. 更新 `apps/desktop-gpui/Cargo.toml` 中的 `version`（并同步 `apps/desktop-gpui/Cargo.lock`）。
3. 提交并打标推送：`git tag -a desktop-v<版本> -m "Omdb <版本>" && git push origin main desktop-v<版本>`。
4. GitHub Actions 的 [desktop-gpui-release](../.github/workflows/desktop-gpui-release.yml) 工作流会构建并发布 macOS arm64/Intel 的 `.dmg` 与 `.zip`、Windows x64 zip、Linux x64 `.tar.gz` 与 `.deb`，并用更新日志作为发布说明。手动触发 `workflow_dispatch` 只会构建，不会发布。

---

## 架构与目录结构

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

各 crate 的依赖边界与验证规范详见 [crates/ARCHITECTURE.md](../crates/ARCHITECTURE.md)。

```text
apps/desktop-gpui/        Rust + GPUI 原生桌面客户端（Metal 渲染、界面视图、同步、ER 图、Redis、MCP 设置）
crates/omdb-core/         进程内数据库业务编排层，直接链接进桌面端二进制
crates/omdb-drivers/      原生驱动、SSH/TLS 隧道、JDBC 与 sidecar 运行时（crates/omdb-driver-*）
crates/omdb-sql/          SQL 词法与语法解析、方言注册、风险分析、DDL/DML 与结构比对（crates/omdb-sql-*）
crates/omdb-formats/      CSV / XLSX / 文本 / 时间格式化与 ZIP 编码
crates/omdb-plugin-runtime/ 插件清单、签名、Marketplace 与子进程宿主桥接
crates/omdb-ai-provider/  AI 模型与 CLI 适配器
crates/omdb-platform/     进程、路径、代理、下载、版本比较与共享提示网关
crates/omdb-types/        连接配置、数据库身份、查询与元数据 DTO
crates/omdb-mcp/          Model Context Protocol 服务实现
crates/omdb-cli/          命令行工具
crates/omdb-web/          可选独立 Web 后端
docs/                     多语言 README 文档
plugins/                  编译期连接类型 YAML、方言 YAML 与运行时 DML 映射规则
skills/omdb/              CLI 内嵌 agent skill
vendor/                   本地兼容性补丁（GPUI Metal 渲染与旧版驱动兼容）
assets/                   应用图标与文档素材
tests/fixtures/           Rust 测试夹具
```

---

## 开源协议与致谢

本项目基于 [Apache-2.0](../LICENSE) 协议开源。

项目早期衍生自 [t8y2/dbx](https://github.com/t8y2/dbx)，感谢原作者及贡献者打下的基础；上游 `NOTICE` 文件已完整保留在仓库根目录。
