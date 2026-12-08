<div align="center">

<img src="assets/logo.png" width="128" alt="Omdb アイコン" />

# Omdb · Oh My Database

**Rust + GPUI 製のネイティブデスクトップデータベースクライアント**

接続 → スキーマツリー → テーブルデータ閲覧 → SQL クエリ。すべて実バックエンドで動作します。

[简体中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [Русский](README.ru.md) · [한국어](README.ko.md)

<a href="https://github.com/Cenuon/omdb/releases/latest"><img alt="最新リリース" src="https://img.shields.io/github/v/release/Cenuon/omdb?sort=semver&display_name=tag"></a>
<img alt="プラットフォーム" src="https://img.shields.io/badge/platform-macOS%20Apple%20Silicon-lightgrey">
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.100.1-orange">
<a href="LICENSE"><img alt="ライセンス" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>

[ダウンロード](https://github.com/Cenuon/omdb/releases) · [問題報告](https://github.com/Cenuon/omdb/issues)

</div>

---

## これは何か

- **デスクトップアプリ**：Rust + GPUI のネイティブ UI。ブラウザランタイムなしで起動後すぐに使えます。
- **データベース層**：`crates/omdb-core` をアプリプロセスに直接リンクします（`apps/desktop-gpui/src/backend.rs`）。接続・スキーマ・クエリはすべてプロセス内で実行され、ローカルポートもサブプロセスもありません。`crates/omdb-web` はオプションの Rust Web サービスで、デスクトップアプリはこれに依存しません。
- **データの出所**：UI に表示される接続、データベース/スキーマ、テーブル、カラム、行はすべて実際のデータベース層から返されたものです。

対応データベース：MySQL / PostgreSQL / SQLite / Redis / MongoDB / DuckDB / SQL Server / Dameng など。

## 機能

- **接続管理**：接続の新規作成・編集・複製・削除、接続プロファイルの切り替え、グループ、色タグ、スター、空データベースの非表示。
- **構造閲覧**：データベース/スキーマからテーブル一覧を展開し、テーブル構造、カラム、インデックス、外部キー、トリガーを表示。
- **データ閲覧**：実際のカラム型と主キー、カラムの表示/非表示、並べ替えとページング、行数とクエリ時間。
- **SQL エディタ**：シンタックスハイライト、キーワードとテーブル名の補完、選択範囲の実行。
- **結果エクスポート**：CSV / JSON / Markdown / HTML / SQL INSERT / TXT / XLSX。
- **インポートウィザード**：ローカルファイルのデータをテーブルへインポート。
- **キーマップエディタ**：メインウィンドウのタブ内でアクションを検索、新しいショートカットを記録、キー競合を検出、コンテキストで絞り込み。変更は即時反映され `keymap.json` に保存されます。
- **設定**：接続、一般、外観、MCP、ドライバー、このアプリについて。
- **MCP サービス**：ローカル stdio と HTTP の2種類。機能と権限はアプリ内で管理します。
- **ユーザー管理**：ユーザーと権限の表示・編集。
- **テーマと言語**：複数のライト/ダーク/グラステーマ。システムに従う / 簡体字中国語 / English / 日本語 / Русский / 한국어。
- **更新確認**：起動時に GitHub Releases を確認します。

## ダウンロードとインストール

インストールパッケージは自己完結型です。データベース層はアプリプロセスに組み込まれており、追加のサービスをインストール・起動する必要も、待ち受けるポートもありません。

- macOS Apple Silicon：`Omdb-<バージョン>-arm64.dmg`（推奨）または `Omdb-<バージョン>-arm64-mac.zip`
- Apple Developer ID 署名はありません。初回起動時はアプリアイコンを右クリック →「開く」を選択してください。
- 接続やクエリ履歴などのデータは `~/Library/Application Support/Omdb/omdb-web/` に保存されます（旧ディレクトリから移行済み）。
- キーマップの上書き設定は `~/Library/Application Support/Omdb/keymap.json` に保存されます。

## ソースから実行

Rust 1.100 以上が必要です（リリースビルドは 1.100.1）。アプリはすべて Rust 製で、Node は不要です。

```bash
# デスクトップアプリをビルドして実行（release）
make dev

# デスクトップアプリのみビルド
make build

# 現在の Mac アーキテクチャ向け .app / .dmg / zip を生成（出力は dist/desktop-gpui/）
make package-macos
```

cargo を直接使う場合：

```bash
cd apps/desktop-gpui
cargo run --release
```

開発実行とパッケージ版のアプリはいずれも `~/Library/Application Support/Omdb/omdb-web/` に接続と履歴を保存します。開発データを分離したい場合は `OMDB_DATA_DIR` を別のディレクトリに設定してください。

`make dev-backend` はオプションの `omdb-web` Web サービスを単独で起動します（`127.0.0.1:4225`）。デスクトップアプリはこれを使用しません。

## パッケージとリリース

```bash
sh apps/desktop-gpui/scripts/package-macos.sh arm64
# 出力：
#   dist/desktop-gpui/Omdb.app
#   dist/desktop-gpui/Omdb-<バージョン>-arm64.dmg
#   dist/desktop-gpui/Omdb-<バージョン>-arm64-mac.zip
```

新バージョンの公開：

1. `apps/desktop-gpui/Cargo.toml` の `version` を更新；
2. コミット・プッシュ後にタグを付与：`git tag desktop-v<バージョン> && git push origin main desktop-v<バージョン>`；
3. GitHub Actions の `desktop-gpui-release` ワークフローが arm64 の `.dmg` / `.zip` をビルドし、Release を公開します。

## ディレクトリ構成

```
apps/desktop-gpui/        Rust + GPUI デスクトップアプリ
crates/omdb-core/         データベースコア（デスクトッププロセスにリンク）
crates/omdb-*             ドライバー、SQL 方言、オプションの Web サービスなどの Rust crate
plugins/connection-types/ 接続タイプ YAML（ビルド時入力）
plugins/dialects/         方言 YAML（ビルド時入力）
plugins/mappings/         DML マッピング規則（実行時入力）
skills/omdb/              CLI に組み込まれた agent skill
vendor/                   依存関係のローカルパッチ
assets/                   README 用画像
tests/fixtures/           Rust テストフィクスチャ
```

## ライセンスと謝辞

本プロジェクトは [Apache-2.0](LICENSE) に従います。

プロジェクトは [t8y2/dbx](https://github.com/t8y2/dbx) から始まりました。土台を築いた作者とコントリビューターに感謝します。アップストリームの `NOTICE` も保持しています。