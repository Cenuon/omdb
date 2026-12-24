<div align="center">

<img src="../assets/logo.png" width="128" alt="Значок Omdb" />

# Omdb · Oh My Database

**Нативный десктопный клиент баз данных на Rust + GPUI**

Подключение → дерево схем → просмотр и редактирование таблиц → SQL-редактор → Redis-браузер → ER-диаграммы → синхронизация схем и данных → встроенный MCP-сервер.

[English](../README.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [Русский](README.ru.md) · [한국어](README.ko.md)

<a href="https://github.com/Cenuon/omdb/releases/latest"><img alt="Последний релиз" src="https://img.shields.io/github/v/release/Cenuon/omdb?sort=semver&display_name=tag"></a>
<img alt="Платформа" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey">
<img alt="Rust" src="https://img.shields.io/badge/Rust-1.100.1-orange">
<a href="../LICENSE"><img alt="Лицензия" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>

[Сайт](https://cenuon.github.io/omdb) · [Скачать](https://github.com/Cenuon/omdb/releases) · [Сообщить о проблеме](https://github.com/Cenuon/omdb/issues) · [Архитектура](../crates/ARCHITECTURE.md)

</div>

---

## Обзор

- **Чистый нативный UI на Rust + GPUI**: запускается как десктопное приложение с GPU-ускорением без Electron, WebView, браузерного рантайма и Node.js.
- **Самодостаточное ядро БД внутри процесса**: `crates/omdb-core` напрямую слинкован с исполняемым файлом (`apps/desktop-gpui/src/backend.rs`). Подключения, метаданные, запросы, синхронизация и инструменты MCP работают внутри процесса без фоновых демонов и открытых портов (`crates/omdb-web` доступен как опциональный веб-сервер).
- **Кастомный Metal-рендеринг и стеклянные темы**: локально модифицированный стек `gpui-pre` / `gpui-pre-apple` обеспечивает размытие фона (`BackdropBlur`) для стеклянных тем наряду со светлыми и тёмными темами.
- **Реальные драйверы**: все подключения, базы данных, схемы, таблицы, типы столбцов, ограничения, ключи Redis и результаты запросов поступают напрямую от живых драйверов.

---

## Скриншоты

Одна и та же демонстрационная таблица в шести темах. На скриншотах используется локальная тестовая база данных, все данные вымышлены.

<p align="center">
  <a href="../assets/screenshots/theme-01.png"><img src="../assets/screenshots/theme-01.png" width="49%" alt="Таблица данных Omdb в светлой теме" /></a>
  <a href="../assets/screenshots/theme-02.png"><img src="../assets/screenshots/theme-02.png" width="49%" alt="Таблица данных Omdb в тёмной стеклянной теме" /></a>
  <br />
  <a href="../assets/screenshots/theme-03.png"><img src="../assets/screenshots/theme-03.png" width="49%" alt="Таблица данных Omdb в тёмной теме" /></a>
  <a href="../assets/screenshots/theme-04.png"><img src="../assets/screenshots/theme-04.png" width="49%" alt="Таблица данных Omdb в чёрной теме" /></a>
  <br />
  <a href="../assets/screenshots/theme-05.png"><img src="../assets/screenshots/theme-05.png" width="49%" alt="Таблица данных Omdb в светлой стеклянной теме" /></a>
  <a href="../assets/screenshots/theme-06.png"><img src="../assets/screenshots/theme-06.png" width="49%" alt="Таблица данных Omdb в холодной светлой теме" /></a>
</p>

---

## Поддерживаемые источники данных (104 пресета)

| Категория | Кол-во | Движки и платформы |
| --- | :---: | --- |
| **SQL / Реляционные** | 16 | MySQL, PostgreSQL, SQL Server, Oracle, MariaDB, Firebird, CockroachDB, DB2, Informix, Cloud Spanner, InterSystems IRIS, InterSystems Caché, Dolt, JDBCX, Custom (MySQL), Custom (PostgreSQL) |
| **Аналитика и OLAP** | 25 | ClickHouse, Apache Cloudberry, Databend, Doris, SelectDB, StarRocks, SAP HANA, Teradata, Vertica, Exasol, Amazon Redshift, Snowflake, Trino, PrestoSQL, Hive, Apache Kyuubi, Apache Impala, Apache Spark, Dremio, Kylin, Apache Ignite, Apache Ignite 3, BigQuery, Databricks SQL, Salesforce |
| **Распределённые и Enterprise SQL** | 22 | TiDB, OceanBase, OpenTenBase, GoldenDB, TDSQL, PolarDB (MySQL), GreatSQL, Dameng (DM), KingbaseES, openGauss, GaussDB, GBase, HighGo, KWDB, UXDB, YashanDB, Vastbase, Transwarp Inceptor, ArgoDB, SUNDB, OSCAR, XuguDB |
| **Лёгкие и встраиваемые** | 7 | SQLite, DuckDB, Microsoft Access, H2, Turso, RQLite, Cloudflare D1 |
| **Документные / KV / Поиск / Широкие столбцы** | 12 | MongoDB, Amazon DynamoDB, Redis, Valkey, Elasticsearch, Easysearch, Meilisearch, Apache Solr, Apache CouchDB, Cassandra, Apache HBase, Manticore Search |
| **Графовые и векторные / AI** | 6 | Neo4j, NebulaGraph, Qdrant, Milvus, Weaviate, ChromaDB |
| **Временные ряды** | 7 | InfluxDB, InfluxDB 3.x, TDengine, CnosDB, QuestDB, Apache IoTDB, VictoriaMetrics |
| **Очереди сообщений** | 5 | Apache Pulsar, Apache Kafka, Apache RocketMQ, RabbitMQ, MQTT |
| **Реестры и центры конфигураций** | 4 | etcd, Apache ZooKeeper, Nacos, Consul |

---

## Основные возможности

### Управление подключениями и безопасность
- **Мастер подключений с 4 вкладками**: **Основные**, **TLS / SSL**, **Транспорт / SSH-туннели** и **Дополнительно** с динамическими формами под каждый движок и проверкой подключения в один клик.
- **Организация боковой панели**: вложенные папки/группы, цветовые метки, звёзды, переключение сохранённых профилей, скрытие пустых баз и быстрая фильтрация дерева.
- **Защита продакшена и менеджер драйверов**: проверки безопасности для production-БД и встроенный Driver Store для JDBC/sidecar-драйверов.

### Обзор схем и табличных данных
- **Многовкладочное пространство**: одновременная работа с таблицами, SQL-запросами, обзором БД, ER-диаграммами, Redis и инструментами синхронизации, с возможностью открепления вкладок в отдельные окна.
- **Инспекция структуры**: просмотр таблиц, столбцов, первичных ключей, индексов, внешних ключей, триггеров и DDL.
- **Интерактивная сетка данных**: панели фильтрации `WHERE` / `ORDER BY` с автодополнением, управление видимостью столбцов, сортировка, постраничный вывод, счётчик строк и время выполнения, встроенное редактирование ячеек и боковой инспектор строки.

### Редактор SQL
- **Подсветка синтаксиса на Tree-sitter** с автодополнением ключевых слов, имён таблиц и столбцов.
- **Умное выполнение**: запуск выделенного фрагмента или текущего выражения (`Cmd+Enter`), форматирование SQL и история запросов.

### Рабочее пространство Redis и Valkey
- **Дерево логических баз**: отображение `db0..dbN` и количества ключей в боковой панели с открытием браузера ключей по двойному клику.
- **Сканер ключей и редактор значений**: инкрементальный `SCAN` с фильтрацией по маске и типу (`String`, `Hash`, `List`, `Set`, `ZSet`, `Stream`, `JSON`), редактирование TTL, создание/переименование/удаление ключей, специализированные редакторы и форматирование JSON.
- **Консоль команд**: интерактивный запуск команд Redis с историей и подтверждением для потенциально разрушительных команд.

### Интерактивные ER-диаграммы
- **Визуальный холст**: бесконечный холст с точечной сеткой, перетаскиваемыми карточками таблиц и ортогональной маршрутизацией связей по физическим внешним ключам и выведенным отношениям.
- **Навигация и сохранение раскладки**: масштабирование (`25%–200%`), панорамирование, поиск/фокус таблицы, переключение комментариев и выведенных связей, отмена/повтор (Undo/Redo) перемещения карточек и сохранение раскладки для каждой БД.
- **Экспорт**: сохранение диаграмм в форматах **SVG** и **Mermaid**.

### Синхронизация схем и данных
- **Синхронизация схем (Schema Sync)**: сравнение таблиц, функций, последовательностей, правил и владельцев между подключениями или базами; фильтрация (`Добавлено`, `Изменено`, `Удалено`), предпросмотр прямого **Sync SQL** и **Rollback SQL**, а также живой журнал выполнения.
- **Синхронизация данных (Data Sync)**: **Построчное сравнение и синхронизация** и **Пакетная передача таблиц** (режимы `Append`, `Upsert`, `Overwrite`, размер пакета `500 / 1000 / 2000 / 5000`, прогресс в реальном времени).

### Импорт и экспорт данных
- **Экспорт**: CSV, JSON, Markdown, HTML, SQL `INSERT`, TXT и Excel (`XLSX`).
- **Мастер импорта**: загрузка CSV, TSV (`tab`), JSON, Excel (`.xlsx`, `.xls`, `.xlsm`, `.xlsb`, `.ods`) и SQL-файлов в таблицы.

### Встроенный MCP-сервер (Model Context Protocol)
- **Транспорты**: локальный `stdio` (рекомендуется) и локальный `HTTP` с генерацией и ротацией Bearer-токена.
- **Иерархические политики**: наследование прав `База данных > Подключение > Группа > Глобально` для режима «только чтение», записи и опасного SQL.
- **Подтверждение и аудит**: опасные SQL-запросы и вызовы инструментов требуют подтверждения в модальном окне внутри приложения; отдельная вкладка **История вызовов MCP** позволяет фильтровать, задавать лимит хранения и очищать журнал.

### Пользователи и персонализация
- **Администрирование пользователей**: просмотр, создание, редактирование, дублирование пользователей и управление правами.
- **Темы и типографика**: светлая, тёмная, стеклянная светлая и стеклянная тёмная темы, 15 встроенных пресетов (`Omdb Black/Dark/Light`, `Gruvbox`, `Catppuccin`, `GitHub`, `Tokyo Night`, `Dracula`, `One`), импорт тем **VS Code** и **Zed**, раздельные шрифты и размеры для интерфейса, данных и запросов, масштаб `75%–175%`.
- **Раскладки и локализация**: интерактивный редактор горячих клавиш (`keymap.json`), 5 языков интерфейса (Русский, English, 简体中文, 日本語, 한국어 + системный) и проверка обновлений на GitHub Releases.

---

## Горячие клавиши по умолчанию

| Действие | Сочетание | Контекст |
| --- | --- | --- |
| Обновить текущий вид и дерево | `Cmd+R` | Глобально |
| Новая вкладка SQL-запроса | `Cmd+Y` | Глобально |
| Выполнить запрос | `Cmd+Enter` | Редактор (`Input`) |
| Закрыть текущую вкладку | `Cmd+W` | Рабочая область (`Workspace`) |
| Открыть настройки | `Cmd+,` | Глобально |
| Редактор раскладок | `Cmd+K Cmd+S` | Глобально |
| Выбор темы | `Cmd+K Cmd+T` | Глобально |
| Выход | `Cmd+Q` | Глобально |

---

## Загрузка и установка

Пакеты полностью самодостаточны: ядро базы данных встроено в бинарный файл, поэтому не требуются отдельные сервисы или открытые порты.

- **macOS Apple Silicon**: `Omdb-<version>-arm64.dmg` (рекомендуется) или `Omdb-<version>-arm64-mac.zip`.
- **macOS Intel**: `Omdb-<version>.dmg` или `Omdb-<version>-mac.zip`.
- **Windows x64**: `Omdb-<version>-windows-x64.zip` — распакуйте и запустите `Omdb.exe`.
- **Linux x64**: для Debian/Ubuntu — `Omdb-<version>-linux-x64.deb`, переносная версия — `Omdb-<version>-linux-x64.tar.gz`.
- Все пакеты публикуются на [GitHub Releases](https://github.com/Cenuon/omdb/releases); изменения каждой версии описаны в [CHANGELOG](../CHANGELOG.md).

**Первый запуск**

- Сборки macOS подписаны локально (без Apple Developer ID notarization), поэтому при первом запуске нажмите правой кнопкой по `Omdb.app` → **Открыть**.
- Сборки Windows не подписаны, поэтому SmartScreen может запросить подтверждение: **Подробнее** → **Выполнить в любом случае**.
- Архив Linux распакуйте и запустите `./Omdb` из папки.

**Пути хранения данных**

- macOS: `~/Library/Application Support/Omdb/omdb-web/`
- Windows: `%APPDATA%\Omdb\omdb-web\`
- Linux: `${XDG_DATA_HOME:-~/.local/share}/Omdb/omdb-web/`
- Подключения, история запросов и состояние приложения хранятся в этом каталоге. Пользовательские клавиши — в соседнем `Omdb/keymap.json`, экспорт по умолчанию идёт в системную папку загрузок. Каталог данных можно переопределить переменной `OMDB_DATA_DIR`.

---

## Сборка и тестирование из исходников

Требуется **Rust 1.100+** (релизные сборки CI используют **Rust 1.100.1**). Приложение полностью написано на Rust; Node.js не требуется.

```bash
# Собрать и запустить десктопное приложение (release)
make dev

# Только собрать десктопное приложение (release)
make build

# Собрать .app / .dmg / .zip в dist/desktop-gpui/
make package-macos

# Быстрая проверка и тесты рабочего пространства
make cargo-check-fast
make cargo-test-fast
```

Или напрямую через `cargo`:

```bash
cd apps/desktop-gpui
cargo run --release

# Модульные тесты десктопного клиента
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --bin omdb -- --skip http_service_requires_token_and_serves_safe_tools

# Headless-тесты Metal для BackdropBlur и перекрытий (macOS)
cargo test --manifest-path apps/desktop-gpui/Cargo.toml --test backdrop_blur
```

Для изоляции тестовых данных задайте `OMDB_DATA_DIR`. Команда `make dev-backend` запускает опциональный веб-сервис `omdb-web` (`127.0.0.1:4225`), который не используется десктопным клиентом.

### Упаковка и релиз

```bash
sh apps/desktop-gpui/scripts/package-macos.sh arm64

# Windows: портативный zip (запускать на Windows)
pwsh -File apps/desktop-gpui/scripts/package-windows.ps1

# Linux: tar.gz и .deb (запускать на Linux)
sh apps/desktop-gpui/scripts/package-linux.sh
```

Публикация релиза:

1. Добавьте раздел `## [<version>]` в [CHANGELOG.md](../CHANGELOG.md) — workflow использует его как описание релиза.
2. Обновите `version` в `apps/desktop-gpui/Cargo.toml` и синхронизируйте `apps/desktop-gpui/Cargo.lock`.
3. Закоммитьте и отправьте тег: `git tag -a desktop-v<version> -m "Omdb <version>" && git push origin main desktop-v<version>`.
4. Workflow [desktop-gpui-release](../.github/workflows/desktop-gpui-release.yml) соберёт `.dmg`/`.zip` для macOS arm64/Intel, zip для Windows x64 и `.tar.gz`/`.deb` для Linux x64, а затем опубликует их с описанием из CHANGELOG. Ручной запуск `workflow_dispatch` только собирает пакеты, но не публикует релиз.

---

## Архитектура и структура репозитория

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

Границы крейтов и правила проверки описаны в [crates/ARCHITECTURE.md](../crates/ARCHITECTURE.md).

```text
apps/desktop-gpui/        Нативный клиент Rust + GPUI (Metal-рендерер, экраны, синхронизация, ER, Redis, MCP UI)
crates/omdb-core/         Встроенный в процесс слой оркестрации БД
crates/omdb-drivers/      Нативные драйверы, SSH/TLS-туннели, JDBC и sidecar-агенты
crates/omdb-sql/          Лексер/парсер SQL, диалекты, анализ рисков, DDL/DML и планировщик сравнения схем
crates/omdb-formats/      Форматтеры CSV / XLSX / текст / даты и кодировщик ZIP
crates/omdb-plugin-runtime/ Манифесты плагинов, подписи, Marketplace и мост подпроцессов
crates/omdb-ai-provider/  Адаптеры AI-провайдеров и CLI
crates/omdb-platform/     Процессы, пути, прокси, загрузки, сравнение версий и шлюз запросов к пользователю
crates/omdb-types/        Конфигурации подключений, идентификаторы БД и DTO запросов/метаданных
crates/omdb-mcp/          Серверный крейт Model Context Protocol
crates/omdb-cli/          CLI-клиент
crates/omdb-web/          Опциональный веб-бэкенд
docs/                     Переводы README
plugins/                  YAML типов подключений, диалектов и правила DML-маппинга
skills/omdb/              Встроенный agent skill для CLI
vendor/                   Локальные патчи (стек GPUI Metal и совместимость драйверов)
assets/                   Иконка и графика приложения
tests/fixtures/           Тестовые фикстуры Rust
```

---

## Лицензия и благодарности

Распространяется по лицензии [Apache-2.0](../LICENSE).

Проект изначально основан на [t8y2/dbx](https://github.com/t8y2/dbx). Благодарим авторов и участников за заложенную основу; оригинальный файл `NOTICE` сохранён в корне репозитория.
