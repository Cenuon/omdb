<div align="center">

<img src="docs/assets/logo.png" width="128" alt="Omdb 图标" />

# Omdb · Oh My Database

**Rust + GPUI 原生桌面数据库客户端**

连接 → schema 树 → 表数据浏览 → SQL 查询，全部由真实后端驱动。

<a href="https://github.com/Cenuon/omdbx/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/Cenuon/omdbx?sort=semver&display_name=tag"></a>
<img alt="平台" src="https://img.shields.io/badge/platform-macOS%20Apple%20Silicon-lightgrey">
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.99.1-orange">
<a href="LICENSE"><img alt="许可证" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>

[下载安装包](https://github.com/Cenuon/omdbx/releases) · [上游 t8y2/dbx](https://github.com/t8y2/dbx) · [问题反馈](https://github.com/Cenuon/omdbx/issues)

</div>

---

> **这是 [t8y2/dbx](https://github.com/t8y2/dbx) 的个人 fork。**
> 本仓库把上游的 `dbx-*` 统一重命名为 `omdb-*`（`crates/omdb-web` 对应上游的 `dbx-web`）。桌面端换成自研的 Rust + GPUI 界面（`apps/desktop-gpui/`），数据库层 `crates/omdb-core` 直接链接进应用进程，不跑单独的本地服务。

## 这是什么

- **上游**：[t8y2/dbx](https://github.com/t8y2/dbx)。本 fork 在其基础上完成了 `dbx` → `omdb` 的整体重命名，所以本仓库里看到的 `omdb-*` 都对应上游的 `dbx-*`。
- **数据库层**：本仓库 `crates/omdb-core`（上游 `dbx-core` 的重命名版本）直接编进桌面应用进程（`apps/desktop-gpui/src/backend.rs`），连接、schema 与查询都在进程内执行，没有本地端口，也没有子进程。`crates/omdb-web` 是上游的 Web 服务（重命名自 `dbx-web`），桌面端不依赖它。
- **前端**：本 fork 自研的 Rust + GPUI 桌面界面（`apps/desktop-gpui/`），直接调用进程内的数据库层，不重复实现连接层。
- **数据来源**：界面显示的连接、库/schema、表、列、行都是数据库层真实返回。

数据库类型由数据库层支持：MySQL / PostgreSQL / SQLite / Redis / MongoDB / DuckDB / SQL Server / 达梦 等，完整列表见 [上游 README](https://github.com/t8y2/dbx#readme)。

## 功能一览

- **连接管理**：新建 / 编辑 / 复制 / 删除连接，连接配置文件切换、分组、颜色标记、星标、隐藏空数据库。
- **结构浏览**：按数据库 / schema 展开表列表，查看表结构、字段、索引、外键与触发器。
- **数据浏览**：真实列类型与主键，列显示 / 隐藏，排序与分页，行数与查询耗时。
- **SQL 编辑器**：语法高亮、关键字与表名补全、运行选中语句。
- **结果导出**：CSV / JSON / Markdown / HTML / SQL INSERT / TXT / XLSX。
- **导入向导**：把本地文件的数据导入到表。
- **键位映射编辑器**：主窗口标签页内搜索操作、录制新快捷键、提示按键冲突、按上下文过滤；修改即时生效并写入 `keymap.json`。
- **设置**：连接、通用、外观、MCP、驱动与关于页。
- **MCP 服务**：本地 stdio 与 HTTP 服务两种接入方式，能力与权限在应用内管理。
- **用户管理**：查看、编辑用户与授权。
- **主题与语言**：多套明暗与玻璃主题；跟随系统 / 简体中文 / English / 日本語 / Русский / 한국어。
- **更新检查**：启动时检查 GitHub Releases。

## 下载安装

安装包是自包含的：数据库层直接编进应用进程，启动即用，不需要另外安装或启动服务，也没有监听端口。

- macOS Apple Silicon：`Omdb-<版本>-arm64.dmg`（推荐）或 `Omdb-<版本>-arm64-mac.zip`
- 安装包未使用 Apple Developer ID 签名；首次打开请右键应用图标 →「打开」。
- 连接、查询历史等数据保存在 `~/Library/Application Support/Omdb/omdb-web/`，已从旧版目录迁移。
- 键位映射的覆盖项保存在 `~/Library/Application Support/Omdb/keymap.json`。

## 从源码运行

需要 Rust 1.97+（CI 使用 1.99.1）。应用全部由 Rust 实现，不需要 Node。

```bash
# 构建并运行桌面应用（release）
make dev

# 只编译桌面应用
make build

# 生成当前 Mac 架构的 .app / .dmg / zip（产物在 dist/desktop-gpui/）
make package-macos
```

也可以直接 cargo：

```bash
cd apps/desktop-gpui
cargo run --release
```

开发运行与打包后的应用都使用 `~/Library/Application Support/Omdb/omdb-web/` 保存连接与历史；需要隔离开发数据时，用 `OMDB_DATA_DIR` 指向别的目录。

`make dev-backend` 仍然可以单独跑上游的 `omdb-web` Web 服务（`127.0.0.1:4225`），桌面端不使用它。

## 打包与发布

```bash
sh apps/desktop-gpui/scripts/package-macos.sh arm64
# 产物：
#   dist/desktop-gpui/Omdb.app
#   dist/desktop-gpui/Omdb-<版本>-arm64.dmg
#   dist/desktop-gpui/Omdb-<版本>-arm64-mac.zip
```

发布新版本：

1. 修改 `apps/desktop-gpui/Cargo.toml` 的 `version`；
2. 提交并推送后打标签：`git tag desktop-v<版本> && git push origin main desktop-v<版本>`；
3. GitHub Actions 的 `desktop-gpui-release` 工作流会构建 arm64 的 `.dmg` / `.zip` 并自动发布 Release。

## 目录结构

```
apps/desktop-gpui/       本 fork 的 Rust + GPUI 前端
crates/omdb-web/          上游 Web 服务（桌面端不依赖）
crates/omdb-*             驱动与核心库（上游 dbx-* 的重命名版本）
plugins/                 插件（驱动方言等）
vendor/                  依赖的本地补丁
docs/assets/             README 使用的图标等素材
```

## 跟随上游升级

```bash
git remote add upstream https://github.com/t8y2/dbx.git   # 只需一次
git fetch upstream
git merge upstream/main
```

本 fork 对全仓库做了 `dbx` → `omdb` 重命名，合并上游时的冲突通常集中在 crate 名、二进制名与它们的引用处；前端改动全部在 `apps/desktop-gpui/`。

## 许可与致谢

本项目基于 [t8y2/dbx](https://github.com/t8y2/dbx)，遵循 [Apache-2.0](LICENSE)；上游的 `NOTICE` 一并保留。

- 上游项目：<https://github.com/t8y2/dbx>
- 上游文档与完整功能说明：<https://github.com/t8y2/dbx#readme>
