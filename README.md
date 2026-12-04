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
> 本仓库把上游的 `dbx-*` 统一重命名为 `omdb-*`：`crates/omdb-web` 就是上游的 `dbx-web`，并不是另一个后端。桌面端换成自研的 Rust + GPUI 界面，放在 `apps/desktop-gpui/`。

## 这是什么

- **上游**：[t8y2/dbx](https://github.com/t8y2/dbx)。本 fork 在其基础上完成了 `dbx` → `omdb` 的整体重命名，所以本仓库里看到的 `omdb-*` 都对应上游的 `dbx-*`。
- **后端**：本仓库 `crates/omdb-web` 的 Web 服务（由上游 `dbx-web` 重命名而来，Rust），以独立进程运行，监听 `127.0.0.1:4225`。
- **前端**：本 fork 自研的 Rust + GPUI 桌面界面（`apps/desktop-gpui/`），通过 HTTP 调用后端，不重复实现连接层。
- **数据来源**：界面显示的连接、库/schema、表、列、行都是后端真实返回。

数据库类型由后端支持：MySQL / PostgreSQL / SQLite / Redis / MongoDB / DuckDB / SQL Server / 达梦 等，完整列表见 [上游 README](https://github.com/t8y2/dbx#readme)。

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

Release 中的 macOS 安装包已经内置 `omdb-web`：启动应用会自动拉起后端，退出时自动回收，不需要另外安装或启动服务。

- macOS Apple Silicon：`Omdb-<版本>-arm64.dmg`（推荐）或 `Omdb-<版本>-arm64-mac.zip`
- 安装包未使用 Apple Developer ID 签名；首次打开请右键应用图标 →「打开」。
- 连接、查询历史等数据保存在 `~/Library/Application Support/Omdb/omdb-web/`，已从旧版目录迁移。
- 键位映射的覆盖项保存在 `~/Library/Application Support/Omdb/keymap.json`。

## 从源码运行

需要 Rust 1.97+（CI 使用 1.99.1）。后端与前端都是 Rust，不需要 Node。

```bash
# 一条命令：编译后端 → 起 sidecar（127.0.0.1:4225）→ 起 GPUI 窗口
make dev

# 只起后端
make dev-backend

# 只编译
make build

# 生成当前 Mac 架构的 .app / .dmg / zip（产物在 dist/desktop-gpui/）
make package-macos
```

也可以手动来：

```bash
cargo build --release -p omdb-web \
  --no-default-features \
  --features duckdb-sidecar,dynamodb,mq-admin,omdb-core/sqlite-bundled

sh apps/desktop-gpui/run-backend.sh          # 终端 1
cd apps/desktop-gpui && cargo run --release  # 终端 2
```

本地开发的数据目录：`apps/desktop-gpui/.omdb-web-data/`（连接与历史保存在这里）。打包后的应用使用上面的 `~/Library/Application Support/Omdb/omdb-web/`。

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
2. 提交并推送后打标签：`git tag desktop-v0.1.6 && git push origin main desktop-v0.1.6`；
3. GitHub Actions 的 `desktop-gpui-release` 工作流会构建 arm64 的 `.dmg` / `.zip` 并自动发布 Release。

## 目录结构

```
apps/desktop-gpui/       本 fork 的 Rust + GPUI 前端
crates/omdb-web/          后端 Web 服务（上游 dbx-web 的重命名版本）
crates/omdb-*             驱动与核心库（上游 dbx-* 的重命名版本）
plugins/                 后端插件（驱动方言等）
vendor/                  后端依赖的本地补丁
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
