<div align="center">

<img src="../assets/logo.png" width="128" alt="Omdb アイコン" />

# Omdb · Oh My Database

**Rust + GPUI 製のネイティブデスクトップデータベースクライアント**

接続 → スキーマツリー → テーブル閲覧・編集 → SQL エディタ → Redis ブラウザ → ER 図 → 構造・データ同期 → 内蔵 MCP サーバー。

[English](../README.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [Русский](README.ru.md) · [한국어](README.ko.md)

<a href="https://github.com/Cenuon/omdb/releases/latest"><img alt="最新リリース" src="https://img.shields.io/github/v/release/Cenuon/omdb?sort=semver&display_name=tag"></a>
<img alt="プラットフォーム" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey">
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.100.1-orange">
<a href="../LICENSE"><img alt="ライセンス" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>

[公式サイト](https://cenuon.github.io/omdb) · [ダウンロード](https://github.com/Cenuon/omdb/releases) · [問題報告](https://github.com/Cenuon/omdb/issues) · [アーキテクチャ](../crates/ARCHITECTURE.md)

</div>

---

## 概要

- **純粋な Rust + GPUI ネイティブ UI**：GPU アクセラレーションを備えたデスクトップアプリとして起動し、Electron・WebView・Node.js を一切不要とします。
- **自己完結型のインプロセス・データベースコア**：`crates/omdb-core` がデスクトップバイナリへ直接リンクされます（`apps/desktop-gpui/src/backend.rs`）。接続管理、メタデータ取得、クエリ実行、同期処理、MCP ツールはすべてプロセス内で動作し、常駐デーモンや待機ポートは不要です（`crates/omdb-web` は任意の独立 Web サーバーとして提供）。
- **カスタム Metal レンダリングとグラステーマ**：ローカルでカスタマイズされた `gpui-pre` / `gpui-pre-apple` スタックにより、すりガラス効果（`BackdropBlur`）のグラステーマと明瞭なライト/ダークテーマをサポートします。
- **実ドライバーによるリアルタイム取得**：UI に表示される接続、DB/スキーマ、テーブル、カラム型、制約、Redis キー、クエリ結果はすべて実バックエンドから取得されます。

---

## スクリーンショット

同じデモテーブルを 6 つのテーマで表示したものです。スクリーンショットはローカルのサンプルデータベースを使用しており、データはすべて架空のものです。

<p align="center">
  <a href="../assets/screenshots/theme-01.png"><img src="../assets/screenshots/theme-01.png" width="49%" alt="Omdb データテーブル（ライトテーマ）" /></a>
  <a href="../assets/screenshots/theme-02.png"><img src="../assets/screenshots/theme-02.png" width="49%" alt="Omdb データテーブル（ダークグラステーマ）" /></a>
  <br />
  <a href="../assets/screenshots/theme-03.png"><img src="../assets/screenshots/theme-03.png" width="49%" alt="Omdb データテーブル（ダークテーマ）" /></a>
  <a href="../assets/screenshots/theme-04.png"><img src="../assets/screenshots/theme-04.png" width="49%" alt="Omdb データテーブル（ブラックテーマ）" /></a>
  <br />
  <a href="../assets/screenshots/theme-05.png"><img src="../assets/screenshots/theme-05.png" width="49%" alt="Omdb データテーブル（ライトグラステーマ）" /></a>
  <a href="../assets/screenshots/theme-06.png"><img src="../assets/screenshots/theme-06.png" width="49%" alt="Omdb データテーブル（クールライトテーマ）" /></a>
</p>

---

## 対応データソース（104 種類のプリセット）

| カテゴリ | 数 | 対応エンジン・プラットフォーム |
| --- | :---: | --- |
| **SQL / リレーショナル** | 16 | MySQL、PostgreSQL、SQL Server、Oracle、MariaDB、Firebird、CockroachDB、DB2、Informix、Cloud Spanner、InterSystems IRIS、InterSystems Caché、Dolt、JDBCX、Custom (MySQL)、Custom (PostgreSQL) |
| **分析・OLAP** | 25 | ClickHouse、Apache Cloudberry、Databend、Doris、SelectDB、StarRocks、SAP HANA、Teradata、Vertica、Exasol、Amazon Redshift、Snowflake、Trino、PrestoSQL、Hive、Apache Kyuubi、Apache Impala、Apache Spark、Dremio、Kylin、Apache Ignite、Apache Ignite 3、BigQuery、Databricks SQL、Salesforce |
| **分散・エンタープライズ SQL** | 22 | TiDB、OceanBase、OpenTenBase、GoldenDB、TDSQL、PolarDB (MySQL)、GreatSQL、Dameng (DM)、KingbaseES、openGauss、GaussDB、GBase、HighGo、KWDB、UXDB、YashanDB、Vastbase、Transwarp Inceptor、ArgoDB、SUNDB、OSCAR、XuguDB |
| **軽量・組み込み** | 7 | SQLite、DuckDB、Microsoft Access、H2、Turso、RQLite、Cloudflare D1 |
| **ドキュメント / KV / 検索 / ワイドカラム** | 12 | MongoDB、Amazon DynamoDB、Redis、Valkey、Elasticsearch、Easysearch、Meilisearch、Apache Solr、Apache CouchDB、Cassandra、Apache HBase、Manticore Search |
| **グラフ・ベクトル / AI** | 6 | Neo4j、NebulaGraph、Qdrant、Milvus、Weaviate、ChromaDB |
| **時系列** | 7 | InfluxDB、InfluxDB 3.x、TDengine、CnosDB、QuestDB、Apache IoTDB、VictoriaMetrics |
| **メッセージキュー** | 5 | Apache Pulsar、Apache Kafka、Apache RocketMQ、RabbitMQ、MQTT |
| **レジストリ・設定管理** | 4 | etcd、Apache ZooKeeper、Nacos、Consul |

---

## 主な機能

### 接続管理とセキュリティ
- **4 タブ構成の接続ウィザード**：エンジンごとに動的生成される **基本**・**TLS / SSL**・**トランスポート / SSH トンネル**・**詳細** タブ、およびワンクリック接続テスト。
- **サイドバー整理**：ネストされたフォルダ/グループ、カラーラベル、スター固定、保存済みプロファイル切り替え、空データベース非表示トグル、高速ツリーフィルタ。
- **本番保護とドライバー管理**：本番 DB 保護チェックと、JDBC / sidecar ドライバーを管理する内蔵 Driver Store。

### スキーマ・テーブルデータブラウザ
- **マルチタブワークスペース**：テーブル、SQL クエリ、DB 概要、ER 図、Redis ブラウザ、同期画面を同時に開き、タブを別ウィンドウへ切り離し可能。
- **構造検査**：DB / スキーマを展開し、テーブル、カラム、主キー、インデックス、外部キー、トリガー、DDL を確認。
- **インタラクティブデータグリッド**：補完付きの `WHERE` / `ORDER BY` フィルタバー、カラム表示切替、ソート、ページング、実行時間・行数表示、セルのインライン編集、サイド行インスペクタ。

### SQL エディタ
- **Tree-sitter SQL シンタックスハイライト**：キーワード、テーブル名、カラム名の補完に対応。
- **スマート実行**：カーソル位置のステートメントまたは選択範囲を実行（`Cmd+Enter`）、SQL 整形、履歴の参照が可能。

### Redis & Valkey ワークスペース
- **論理 DB ツリー連携**：サイドバーに `db0..dbN` と各 DB のキー数を一覧表示し、ダブルクリックで対象 DB を開きます。
- **キースキャナと値エディタ**：`SCAN` による増分スキャン、ワイルドカード・型フィルタ（`String`、`Hash`、`List`、`Set`、`ZSet`、`Stream`、`JSON`）、TTL 変更、キーの作成/名前変更/削除、JSON 整形を含む型別エディタを搭載。
- **コマンドコンソール**：履歴付きの対話型 Redis コマンド実行環境と、破壊的コマンド実行前の確認ダイアログ。

### インタラクティブ ER 図
- **ビジュアルキャンバス**：ドット背景の無限キャンバス上でテーブルカードをドラッグ配置し、物理外部キーおよび推定関連の直交ルーティング線を描画。
- **操作とレイアウト保存**：`25%–200%` ズーム、パン、テーブル検索フォーカス、コメント・推定線トグル、Undo/Redo、DB ごとのレイアウト永続化に対応。
- **エクスポート**：**SVG** および **Mermaid** ER 記法での出力に対応。

### スキーマ同期・データ同期
- **スキーマ同期（Schema Sync）**：接続/DB 間でテーブル、関数、シーケンス、ルール、所有者の差分を比較し、追加・変更・削除で絞り込み、同期 SQL とロールバック SQL のプレビュー、実行ログの確認が可能。
- **データ同期（Data Sync）**：**行単位差分同期**（差分詳細・同期 SQL・実行ログ）と **テーブル一括転送**（`追加` / `Upsert` / `上書き`、バッチサイズ `500 / 1000 / 2000 / 5000`、リアルタイム進捗）を切り替え可能。

### インポート / エクスポート
- **エクスポート**：CSV、JSON、Markdown、HTML、SQL `INSERT`、TXT、Excel（`XLSX`）。
- **インポートウィザード**：CSV、TSV（`tab`）、JSON、Excel（`.xlsx`, `.xls`, `.xlsm`, `.xlsb`, `.ods`）、SQL ファイルをテーブルへ取り込み。

### 内蔵 MCP（Model Context Protocol）サーバー
- **トランスポート**：ローカル `stdio`（推奨）および Bearer トークン管理/ローテーション付きローカル `HTTP`。
- **階層型ポリシー**：`データベース > 接続 > グループ > グローバル` の継承ルールで読み取り専用・書き込み・危険 SQL を制御。
- **承認と監査ログ**：高リスクの SQL/ツール実行はアプリ内の確認ダイアログで承認を要求し、専用の **MCP 呼び出し履歴** タブで検索・保持件数管理・削除が可能。

### ユーザー管理とカスタマイズ
- **ユーザーと権限**：ユーザーの参照、作成、編集、複製、および権限設定。
- **テーマとフォント**：ライト・ダーク・グラスライト・グラスダーク、15 種類のプリセット（`Omdb Black/Dark/Light`、`Gruvbox`、`Catppuccin`、`GitHub`、`Tokyo Night`、`Dracula`、`One`）、**VS Code** / **Zed** テーマのインポート、UI/データ/クエリ別のフォント設定と `75%–175%` ズーム。
- **キーマップと多言語**：`keymap.json` へ保存されるライブキーマップエディタ、日本語・英語・簡体字中国語・ロシア語・韓国語（+ システム設定に従う）の UI、起動時のリリース確認。

---

## デフォルトのキーボードショートカット

| 操作 | ショートカット | コンテキスト |
| --- | --- | --- |
| 現在のビュー・ツリーを更新 | `Cmd+R` | グローバル |
| 新規 SQL クエリタブ | `Cmd+Y` | グローバル |
| クエリを実行 | `Cmd+Enter` | エディタ (`Input`) |
| 現在のタブを閉じる | `Cmd+W` | ワークスペース (`Workspace`) |
| 設定を開く | `Cmd+,` | グローバル |
| キーマップエディタを開く | `Cmd+K Cmd+S` | グローバル |
| テーマピッカーを開く | `Cmd+K Cmd+T` | グローバル |
| Omdb を終了 | `Cmd+Q` | グローバル |

---

## ダウンロードとインストール

リリースバイナリは自己完結型であり、データベースコアがアプリ本体に組み込まれているため追加サービスや待機ポートは不要です。

- **macOS Apple Silicon**：`Omdb-<version>-arm64.dmg`（推奨）または `Omdb-<version>-arm64-mac.zip`。
- **macOS Intel**：`Omdb-<version>.dmg` または `Omdb-<version>-mac.zip`。
- **Windows x64**：`Omdb-<version>-windows-x64.zip` を展開し、`Omdb.exe` を実行します。
- **Linux x64**：Debian/Ubuntu は `Omdb-<version>-linux-x64.deb`、ポータブル版は `Omdb-<version>-linux-x64.tar.gz` です。
- すべてのパッケージは [GitHub Releases](https://github.com/Cenuon/omdb/releases) で公開され、各バージョンの変更点は[変更履歴](../CHANGELOG.md)に記載しています。

**初回起動時の注意**

- macOS は Apple Developer ID による公証ではなくローカル署名のため、初回は `Omdb.app` を右クリック → **開く** で起動してください。
- Windows は未署名のため、SmartScreen が確認を求める場合があります：**詳細情報** → **実行**。
- Linux の tar.gz は展開し、フォルダー内で `./Omdb` を実行します。

**データ保存先**

- macOS：`~/Library/Application Support/Omdb/omdb-web/`
- Windows：`%APPDATA%\Omdb\omdb-web\`
- Linux：`${XDG_DATA_HOME:-~/.local/share}/Omdb/omdb-web/`
- 接続設定・クエリ履歴・アプリ状態はこのディレクトリに保存されます。キーマップは隣の `Omdb/keymap.json`、エクスポートはシステムのダウンロードフォルダーが既定です。`OMDB_DATA_DIR` でデータディレクトリを上書きできます。

---

## ソースからのビルドとテスト

**Rust 1.100+** が必要です（CI のリリースビルドは **Rust 1.100.1** を使用）。アプリ全体が Rust で実装されており、Node.js は不要です。

```bash
# デスクトップアプリをビルドして起動（release）
make dev

# デスクトップアプリのみビルド（release）
make build

# dist/desktop-gpui/ に .app / .dmg / .zip を生成
make package-macos

# ワークスペースの高速チェックとテスト
make cargo-check-fast
make cargo-test-fast
```

`cargo` を直接使う場合：

```bash
cd apps/desktop-gpui
cargo run --release

# デスクトップ単体テスト
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --bin omdb -- --skip http_service_requires_token_and_serves_safe_tools

# ヘッドレス Metal すりガラス/オーバーレイ描画テスト（macOS）
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --test backdrop_blur
```

開発データを分離したい場合は `OMDB_DATA_DIR` を指定してください。`make dev-backend` は任意の `omdb-web` サービス（`127.0.0.1:4225`）を単独起動しますが、デスクトップ版はこれを使用しません。

### パッケージ化とリリース

```bash
sh apps/desktop-gpui/scripts/package-macos.sh arm64

# Windows：ポータブル zip を生成（Windows 上で実行）
pwsh -File apps/desktop-gpui/scripts/package-windows.ps1

# Linux：tar.gz と .deb を生成（Linux 上で実行）
sh apps/desktop-gpui/scripts/package-linux.sh
```

リリースの公開手順：

1. [CHANGELOG.md](../CHANGELOG.md) に `## [<version>]` セクションを追加します。ワークフローがこれをリリースノートとして使用します。
2. `apps/desktop-gpui/Cargo.toml` の `version` を更新し、`apps/desktop-gpui/Cargo.lock` を同期。
3. コミットしてタグを作成・プッシュ：`git tag -a desktop-v<version> -m "Omdb <version>" && git push origin main desktop-v<version>`。
4. GitHub Actions の [desktop-gpui-release](../.github/workflows/desktop-gpui-release.yml) が macOS arm64/Intel の `.dmg` / `.zip`、Windows x64 zip、Linux x64 `.tar.gz` / `.deb` をビルドし、変更履歴をリリースノートとして公開します。手動の `workflow_dispatch` はビルドのみ行い、公開しません。

---

## アーキテクチャとディレクトリ構成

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

各 crate の境界と検証ルールの詳細は [crates/ARCHITECTURE.md](../crates/ARCHITECTURE.md) を参照してください。

```text
apps/desktop-gpui/        Rust + GPUI デスクトップクライアント（Metal 描画、各画面、同期、ER、Redis、MCP UI）
crates/omdb-core/         アプリプロセスにリンクされるインプロセス・データベースコア
crates/omdb-drivers/      ネイティブドライバー、SSH/TLS トンネル、JDBC / sidecar ランタイム
crates/omdb-sql/          SQL 字句/構文解析、方言、リスク解析、DDL/DML・構造差分プランナ
crates/omdb-formats/      CSV / XLSX / テキスト / 日時フォーマッタと ZIP エンコーダ
crates/omdb-plugin-runtime/ プラグインマニフェスト、署名、Marketplace、サブプロセスホスト連携
crates/omdb-ai-provider/  AI プロバイダ・CLI アダプタ
crates/omdb-platform/     プロセス、パス、プロキシ、ダウンロード、バージョン比較、プロンプトゲートウェイ
crates/omdb-types/        接続設定・DB ID・クエリ/メタデータ DTO
crates/omdb-mcp/          Model Context Protocol サーバー crate
crates/omdb-cli/          CLI クライアント
crates/omdb-web/          任意のスタンドアロン Web バックエンド
docs/                     多言語 README ドキュメント
plugins/                  接続タイプ YAML、方言 YAML、実行時 DML マッピング
skills/omdb/              CLI 組み込み agent skill
vendor/                   ローカルパッチ（GPUI Metal スタックおよび互換性修正）
assets/                   アプリアイコン・アセット
tests/fixtures/           Rust テストフィクスチャ
```

---

## ライセンスと謝辞

本プロジェクトは [Apache-2.0](../LICENSE) ライセンスで公開されています。

初期実装は [t8y2/dbx](https://github.com/t8y2/dbx) をベースとしています。基盤を築いた作者およびコントリビューターに深く感謝します。アップストリームの `NOTICE` はリポジトリ内にそのまま保持されています。
