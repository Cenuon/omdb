(() => {
  "use strict";

  const DEFAULT_VERSION = "0.1.20";

  const I18N = {
    "zh-CN": {
      _title: "Omdb · Oh My Database — Rust + GPUI 原生桌面数据库客户端",
      "nav.pillars": "核心优势",
      "nav.features": "功能特性",
      "nav.sources": "104 数据源",
      "nav.shortcuts": "快捷键与主题",
      "nav.download": "下载",
      "nav.getApp": "立即下载",
      "hero.title": '原生 GPU 渲染的<br /><span class="gradient-text">全能数据库工作台</span>',
      "hero.subtitle":
        "告别 Electron 内存膨胀与浏览器卡顿。基于 Rust 与定制 GPUI Metal 渲染栈，将 104 种数据源、Tree-sitter SQL 编辑器、Redis 空间、ER 图、结构/数据同步与内置 MCP 服务凝聚于单一自包含原生进程。",
      "hero.ctaGithub": "查看源码与文档",
      "hero.metric1": "纯 Rust + GPUI 原生进程",
      "hero.metric2": "开箱即用数据源预设",
      "hero.metric3": "内置主题含真实毛玻璃",
      "hero.metric4": "内置 AI 协议与审批审计",
      "showcase.note": "使用本地示例数据库截取 · 数据均为虚构",
      "pillars.eyebrow": "架构哲学",
      "pillars.title": "为什么是 Rust + GPUI，而不是又一个 Web 套壳",
      "pillars.desc":
        "从进程架构到 GPU 着色管线全面重构，兼顾瞬时响应、本地隐私与 AI 时代的数据库安全治理。",
      "pillars.p1Title": "纯 Rust + GPUI Metal 原生渲染",
      "pillars.p1Desc":
        "零 Electron、零 WebView、零 Node.js 运行时。基于定制 gpui-pre / gpui-pre-apple 渲染栈，直接调用 Metal GPU 绘制高帧率大表滚动与真实毛玻璃（BackdropBlur）窗口。",
      "pillars.p2Title": "进程内自包含数据库内核",
      "pillars.p2Desc":
        "crates/omdb-core 直接静态编译链接进桌面可执行文件。连接、SSH/TLS 隧道、元数据内省、SQL 解析与同步任务全部在进程内完成，无需后台守护进程或额外监听端口。",
      "pillars.p3Title": "内置 MCP 服务与人工审批审计",
      "pillars.p3Desc":
        "同时支持本地 stdio 与带 Bearer Token 的 HTTP 接入。通过 数据库 > 连接 > 分组 > 全局 四级策略管控只读与写入，高危 SQL 阻塞弹窗人工确认并留存完整调用日志。",
      "features.eyebrow": "全流程工作流",
      "features.title": "从连接、查询到同步与 AI 协作，一站闭环",
      "features.f1Tag": "交互式数据表格",
      "features.f1Title": "多标签工作区与批量行管理",
      "features.f1Desc":
        "支持分离独立窗口的多标签页；带自动补全的 WHERE / ORDER BY 筛选栏、列显隐、分页、内联单元格编辑与侧边行检查器；支持拖动/连选整行，Cmd+C 或右键复制为 TSV / CSV / JSON / INSERT / UPDATE 语句并批量导出或删除。",
      "features.f2Tag": "Tree-sitter 驱动",
      "features.f2Title": "智能 SQL 编辑器",
      "features.f2Desc":
        "Tree-sitter SQL 语法高亮，关键字/表名/列名自动补全；支持语句感知执行（光标所在语句或选区 Cmd+Enter）、SQL 格式化与查询历史回溯。",
      "features.f3Tag": "键值与命令行",
      "features.f3Title": "Redis / Valkey 专用工作区",
      "features.f3Desc":
        "侧边栏直接展示 db0..dbN 键数量；增量 SCAN、通配符与类型筛选（String/Hash/List/Set/ZSet/Stream/JSON）、TTL 修改与带危险命令确认的交互控制台。",
      "features.f4Tag": "可视化建模",
      "features.f4Title": "交互式 ER 关系图",
      "features.f4Desc":
        "点阵无限画布、正交路由物理外键与推断关联、25%–200% 缩放、卡片移动 Undo/Redo 与按库持久化布局，一键导出 SVG 矢量图或 Mermaid 定义。",
      "features.f5Tag": "跨库比对与迁移",
      "features.f5Title": "结构同步（Schema Sync）与数据同步（Data Sync）",
      "features.f5Desc":
        "跨连接比对表、函数、序列、规则与所有者差异，预览正向同步 SQL 与回滚 SQL；数据同步兼顾行级差异对比与整表批量传输（追加 / 主键更新插入 / 清空重写，500–5000 批量可控）。",
      "features.f6Tag": "7 种导出 · 6 种导入",
      "features.f6Title": "多格式数据导入与导出",
      "features.f6Desc":
        "支持导出 CSV、JSON、Markdown、HTML、SQL INSERT、TXT 与 Excel（XLSX）；导入向导支持 CSV、TSV、JSON、Excel（.xlsx/.xls/.ods）与 SQL 文件。",
      "features.f7Tag": "安全与组织",
      "features.f7Title": "4 标签连接向导与生产保护",
      "features.f7Desc":
        "基础 / TLS SSL / SSH 隧道 / 高级参数四页向导与一键测连；多级分组文件夹、颜色标签、Profile 切换、Driver Store 与生产库安全防护校验。",
      "features.f8Tag": "高度个性化",
      "features.f8Title": "主题生态、键位定制与 5 种语言",
      "features.f8Desc":
        "15 套内置主题并支持导入 VS Code / Zed 主题；独立配置 UI/数据/查询字体与 75%–175% 缩放；内置 keymap.json 编辑器，支持简中、英、日、俄、韩五语界面。",
      "sources.eyebrow": "全生态兼容",
      "sources.title": "104 种数据源预设，开箱即连",
      "sources.desc":
        "覆盖主流关系型、分析型 OLAP、国产分布式企业库、嵌入式、文档/搜索、图/向量、时序、消息队列及注册配置中心。",
      "keys.eyebrow": "键盘优先",
      "keys.title": "默认快捷键一览",
      "keys.desc": "可在设置中随时自定义并即时生效，持久化保存于 keymap.json。",
      "keys.r": "刷新当前视图与连接树",
      "keys.y": "新建 SQL 查询标签页",
      "keys.enter": "运行当前语句或选区",
      "keys.w": "关闭当前工作区标签页",
      "keys.comma": "打开偏好设置",
      "keys.ks": "打开键位映射编辑器",
      "keys.kt": "打开主题选择器",
      "keys.q": "退出 Omdb",
      "themes.eyebrow": "主题工坊",
      "themes.title": "15 套精选预设 + VS Code / Zed 主题导入",
      "themes.desc": "支持 Light、Dark、Glass Light 与 Glass Dark 四种视觉模式，字体与缩放独立调节。",
      "themes.importNote": "已配置顺手的编辑器配色？直接在 设置 → 外观 导入本地 VS Code 或 Zed 主题 JSON。",
      "dl.eyebrow": "获取 Omdb",
      "dl.title": "下载自包含桌面客户端",
      "dl.desc": "数据库内核已直接编译进单一可执行文件，下载即可运行，无需安装额外运行时或后台服务。",
      "dl.changelog": "查看完整更新日志 (CHANGELOG.md) →",
      "dl.recommended": "推荐",
      "dl.installer": "安装包",
      "dl.archive": "压缩包",
      "dl.portable": "便携版",
      "dl.macNote": "本地 Ad-hoc 签名：首次打开请右键 Omdb.app → 打开。",
      "dl.winNote": "解压后运行 Omdb.exe；SmartScreen 提示请点 更多信息 → 仍要运行。",
      "dl.linuxNote": "tar.gz 解压后运行 ./Omdb；支持 X11 / Wayland。",
      "dl.buildTitle": "从源码构建（需要 Rust 1.100+，无需 Node.js）",
      "dl.buildDesc": "克隆仓库后一条命令即可编译并启动 Release 桌面客户端。",
      "dl.copyBtn": "复制命令",
      "dl.copiedBtn": "已复制 ✓",
      "footer.ack": "最初衍生自 t8y2/dbx，感谢原作者及所有开源贡献者。"
    },
    en: {
      _title: "Omdb · Oh My Database — Native Desktop Database Client in Rust + GPUI",
      "nav.pillars": "Architecture",
      "nav.features": "Features",
      "nav.sources": "104 Sources",
      "nav.shortcuts": "Keymap & Themes",
      "nav.download": "Download",
      "nav.getApp": "Download",
      "hero.title": 'GPU-Accelerated<br /><span class="gradient-text">Native Database Workbench</span>',
      "hero.subtitle":
        "Zero Electron bloat, zero WebView lag. Built with pure Rust and a custom GPUI Metal renderer—combining 104 data source presets, Tree-sitter SQL editor, Redis browser, ER diagrams, schema & data sync, and a built-in MCP server in one self-contained binary.",
      "hero.ctaGithub": "Source & Docs",
      "hero.metric1": "Pure Rust + GPUI native app",
      "hero.metric2": "Ready-to-connect presets",
      "hero.metric3": "Themes with real BackdropBlur",
      "hero.metric4": "Built-in AI protocol & audit",
      "showcase.note": "Captured on a local sample database with fictional data",
      "pillars.eyebrow": "Architecture",
      "pillars.title": "Why Rust + GPUI Instead of Another Web Wrapper",
      "pillars.desc":
        "Engineered from the process model up to Metal shaders for instant startup, local privacy, and safe AI-assisted database operations.",
      "pillars.p1Title": "Pure Rust + GPUI Metal Rendering",
      "pillars.p1Desc":
        "Zero Electron, WebView, or Node.js runtime. Powered by a vendored gpui-pre / gpui-pre-apple stack for smooth high-refresh grid scrolling and true frosted BackdropBlur surfaces.",
      "pillars.p2Title": "Self-Contained In-Process Core",
      "pillars.p2Desc":
        "crates/omdb-core compiles directly into the desktop binary. Connections, SSH/TLS tunnels, metadata introspection, SQL analysis, and sync run in-process with zero background daemons.",
      "pillars.p3Title": "Built-in MCP Server & Approval Audit",
      "pillars.p3Desc":
        "Supports local stdio and Bearer-authenticated HTTP transport. Four-tier policies (Database > Connection > Group > Global) gate dangerous SQL behind human-in-the-loop approval and full call logs.",
      "features.eyebrow": "Complete Workflow",
      "features.title": "From Connection & Querying to Sync and AI Collaboration",
      "features.f1Tag": "Interactive Data Grid",
      "features.f1Title": "Multi-Tab Workspace & Batch Row Ops",
      "features.f1Desc":
        "Detachable tabs across windows; live WHERE/ORDER BY filter bar with autocomplete, inline cell editing, and side row inspector; drag or Shift/Cmd-click whole rows to Copy As TSV/CSV/JSON/INSERT/UPDATE or batch export & delete.",
      "features.f2Tag": "Tree-sitter Powered",
      "features.f2Title": "Smart SQL Editor",
      "features.f2Desc":
        "Tree-sitter SQL highlighting with keyword, table, and column autocompletion; statement-aware execution (cursor or selection via Cmd+Enter), SQL formatting, and saved/recent query history.",
      "features.f3Tag": "KV & Console",
      "features.f3Title": "Redis & Valkey Workspace",
      "features.f3Desc":
        "Sidebar lists db0..dbN with live key counts; incremental SCAN with glob/type filters (String, Hash, List, Set, ZSet, Stream, JSON), TTL editor, and interactive console with destructive-command confirmation.",
      "features.f4Tag": "Visual Schema",
      "features.f4Title": "Interactive ER Diagram",
      "features.f4Desc":
        "Dotted canvas with draggable table cards, orthogonal routed FK and inferred relationships, 25%–200% zoom, move Undo/Redo, persisted per-database layouts, and clean SVG or Mermaid export.",
      "features.f5Tag": "Cross-DB Diff",
      "features.f5Title": "Schema Sync & Data Sync",
      "features.f5Desc":
        "Compare tables, functions, sequences, rules, and owners with forward Sync SQL & Rollback SQL preview; run row-level diff sync or bulk transfer (Append, Upsert, Overwrite) with 500–5000 batch sizes.",
      "features.f6Tag": "7 Exports · 6 Imports",
      "features.f6Title": "Multi-Format Import & Export",
      "features.f6Desc":
        "Export tables or selected rows to CSV, JSON, Markdown, HTML, SQL INSERT, TXT, and Excel (XLSX); import CSV, TSV, JSON, Excel (.xlsx/.xls/.ods), and SQL scripts via wizard.",
      "features.f7Tag": "Security & Organization",
      "features.f7Title": "4-Tab Connection Wizard & Guardrails",
      "features.f7Desc":
        "Dynamic Basic, TLS/SSL, SSH Tunnel, and Advanced tabs with one-click test; nested groups, color tags, Profiles, Driver Store, and production protection checks.",
      "features.f8Tag": "Tailored to You",
      "features.f8Title": "Themes, Keymap & 5 Languages",
      "features.f8Desc":
        "15 built-in presets plus VS Code & Zed theme import; independent UI/Data/Query fonts and 75%–175% zoom; live keymap.json editor and English, Chinese, Japanese, Russian, and Korean UI.",
      "sources.eyebrow": "Broad Compatibility",
      "sources.title": "104 Data Source Presets Out of the Box",
      "sources.desc":
        "Covering relational SQL, analytics/OLAP, distributed enterprise SQL, embedded engines, document/search/KV, graph & vector AI, time-series, queues, and registries.",
      "keys.eyebrow": "Keyboard-First",
      "keys.title": "Default Keyboard Shortcuts",
      "keys.desc": "Customize any binding in Settings with instant live reload, persisted in keymap.json.",
      "keys.r": "Refresh current view & tree",
      "keys.y": "New SQL query tab",
      "keys.enter": "Run statement or selection",
      "keys.w": "Close current tab",
      "keys.comma": "Open Settings",
      "keys.ks": "Open Keymap Editor",
      "keys.kt": "Open Theme Picker",
      "keys.q": "Quit Omdb",
      "themes.eyebrow": "Theme Studio",
      "themes.title": "15 Curated Presets + VS Code / Zed Import",
      "themes.desc": "Light, Dark, Glass Light, and Glass Dark modes with independent font & zoom controls.",
      "themes.importNote": "Already tuned your editor palette? Import any VS Code or Zed theme JSON directly under Settings → Appearance.",
      "dl.eyebrow": "Get Omdb",
      "dl.title": "Download Self-Contained Desktop Client",
      "dl.desc": "The database core compiles directly into the app executable—launch immediately with zero external runtime or daemon.",
      "dl.changelog": "View Full Release Notes (CHANGELOG.md) →",
      "dl.recommended": "Recommended",
      "dl.installer": "Installer",
      "dl.archive": "Archive",
      "dl.portable": "Portable",
      "dl.macNote": "Ad-hoc signed: on first launch, right-click Omdb.app → Open.",
      "dl.winNote": "Extract and run Omdb.exe; click More info → Run anyway if SmartScreen prompts.",
      "dl.linuxNote": "Extract tar.gz and run ./Omdb; supports X11 & Wayland.",
      "dl.buildTitle": "Build from Source (Rust 1.100+, no Node.js required)",
      "dl.buildDesc": "Clone the repo and run a single command to compile and launch the release desktop app.",
      "dl.copyBtn": "Copy Command",
      "dl.copiedBtn": "Copied ✓",
      "footer.ack": "Originally derived from t8y2/dbx. Many thanks to its authors and contributors."
    }
  };

  // Exact 104 Data Sources matching README.md / docs/README.zh-CN.md (16+25+22+7+12+6+7+5+4 = 104)
  const CATEGORIES = [
    { id: "all", zh: "全部", en: "All" },
    { id: "sql", zh: "SQL / 关系型", en: "SQL / Relational" },
    { id: "olap", zh: "分析型与 OLAP", en: "Analytics & OLAP" },
    { id: "dist", zh: "分布式与国产企业级", en: "Distributed & Enterprise" },
    { id: "embedded", zh: "轻量与嵌入式", en: "Lightweight & Embedded" },
    { id: "nosql", zh: "文档 / KV / 搜索 / 宽列", en: "Document / KV / Search" },
    { id: "graph_ai", zh: "图数据库与向量 / AI", en: "Graph & Vector / AI" },
    { id: "timeseries", zh: "时序数据库", en: "Time-Series" },
    { id: "mq", zh: "消息队列", en: "Message Queues" },
    { id: "registry", zh: "注册与配置中心", en: "Registry & Config" }
  ];

  const DATA_SOURCES = [
    // SQL / Relational (16)
    { name: "MySQL", zhAlias: "mysql", cat: "sql", icon: "mysql" },
    { name: "PostgreSQL", zhAlias: "pg postgres", cat: "sql", icon: "postgres" },
    { name: "SQL Server", zhAlias: "mssql sqlserver", cat: "sql", icon: "sqlserver" },
    { name: "Oracle", zhAlias: "oracle", cat: "sql", icon: "oracle" },
    { name: "MariaDB", zhAlias: "mariadb", cat: "sql", icon: "mariadb" },
    { name: "Firebird", zhAlias: "firebird", cat: "sql", icon: "firebird" },
    { name: "CockroachDB", zhAlias: "cockroachdb", cat: "sql", icon: "cockroachdb" },
    { name: "DB2", zhAlias: "ibm db2", cat: "sql", icon: "db2" },
    { name: "Informix", zhAlias: "informix", cat: "sql", icon: "informix", darkTile: true },
    { name: "Cloud Spanner", zhAlias: "google spanner", cat: "sql", icon: "spanner" },
    { name: "InterSystems IRIS", zhAlias: "iris", cat: "sql", icon: "iris" },
    { name: "InterSystems Caché", zhAlias: "cache", cat: "sql", icon: "iris" },
    { name: "Dolt", zhAlias: "dolt git sql", cat: "sql", icon: "dolt" },
    { name: "JDBCX", zhAlias: "jdbcx jdbc", cat: "sql", icon: "jdbcx" },
    { name: "Custom (MySQL)", zhAlias: "自定义 mysql", cat: "sql", icon: "mysql" },
    { name: "Custom (PostgreSQL)", zhAlias: "自定义 postgresql", cat: "sql", icon: "postgres" },

    // Analytics & OLAP (25)
    { name: "ClickHouse", zhAlias: "clickhouse ch", cat: "olap", icon: "clickhouse" },
    { name: "Apache Cloudberry", zhAlias: "cloudberry", cat: "olap", icon: "cloudberry" },
    { name: "Databend", zhAlias: "databend", cat: "olap", icon: "databend" },
    { name: "Doris", zhAlias: "apache doris", cat: "olap", icon: "doris" },
    { name: "SelectDB", zhAlias: "selectdb", cat: "olap", icon: "selectdb" },
    { name: "StarRocks", zhAlias: "starrocks", cat: "olap", icon: "starrocks" },
    { name: "SAP HANA", zhAlias: "saphana", cat: "olap", icon: "saphana" },
    { name: "Teradata", zhAlias: "teradata", cat: "olap", icon: "teradata" },
    { name: "Vertica", zhAlias: "vertica", cat: "olap", icon: "vertica", darkTile: true },
    { name: "Exasol", zhAlias: "exasol", cat: "olap", icon: "exasol" },
    { name: "Amazon Redshift", zhAlias: "aws redshift", cat: "olap", icon: "redshift" },
    { name: "Snowflake", zhAlias: "snowflake", cat: "olap", icon: "snowflake" },
    { name: "Trino", zhAlias: "trino", cat: "olap", icon: "trino" },
    { name: "PrestoSQL", zhAlias: "presto", cat: "olap", icon: "presto" },
    { name: "Hive", zhAlias: "apache hive", cat: "olap", icon: "hive" },
    { name: "Apache Kyuubi", zhAlias: "kyuubi", cat: "olap", icon: "kyuubi" },
    { name: "Apache Impala", zhAlias: "impala", cat: "olap", icon: "impala" },
    { name: "Apache Spark", zhAlias: "spark sql", cat: "olap", icon: "spark" },
    { name: "Dremio", zhAlias: "dremio", cat: "olap", icon: "dremio" },
    { name: "Kylin", zhAlias: "apache kylin", cat: "olap", icon: "kylin" },
    { name: "Apache Ignite", zhAlias: "ignite", cat: "olap", icon: "ignite" },
    { name: "Apache Ignite 3", zhAlias: "ignite 3", cat: "olap", icon: "ignite" },
    { name: "BigQuery", zhAlias: "google bigquery", cat: "olap", icon: "bigquery" },
    { name: "Databricks SQL", zhAlias: "databricks", cat: "olap", icon: "databricks" },
    { name: "Salesforce", zhAlias: "salesforce", cat: "olap", icon: "salesforce" },

    // Distributed & Enterprise SQL (22)
    { name: "TiDB", zhAlias: "pingcap tidb", cat: "dist", icon: "tidb" },
    { name: "OceanBase", zhAlias: "oceanbase ob", cat: "dist", icon: "oceanbase" },
    { name: "OpenTenBase", zhAlias: "opentenbase", cat: "dist", icon: "opentenbase" },
    { name: "GoldenDB", zhAlias: "金篆 goldendb", cat: "dist", icon: "goldendb" },
    { name: "TDSQL", zhAlias: "腾讯 tdsql", cat: "dist", icon: "tdsql" },
    { name: "PolarDB (MySQL)", zhAlias: "阿里 polardb", cat: "dist", icon: "polardb" },
    { name: "GreatSQL", zhAlias: "万里开源 greatsql", cat: "dist", icon: "greatsql" },
    { name: "Dameng (DM)", zhAlias: "达梦 dm8", cat: "dist", icon: "dm" },
    { name: "KingbaseES", zhAlias: "人大金仓 kingbase", cat: "dist", icon: "kingbase" },
    { name: "openGauss", zhAlias: "opengauss", cat: "dist", icon: "opengauss" },
    { name: "GaussDB", zhAlias: "华为 gaussdb", cat: "dist", icon: "gaussdb" },
    { name: "GBase", zhAlias: "南大通用 gbase", cat: "dist", icon: "gbase" },
    { name: "HighGo", zhAlias: "瀚高 highgo", cat: "dist", icon: "highgo" },
    { name: "KWDB", zhAlias: "浪潮 kwdb", cat: "dist", icon: "kwdb" },
    { name: "UXDB", zhAlias: "优炫 uxdb", cat: "dist", icon: "uxdb" },
    { name: "YashanDB", zhAlias: "崖山 yashandb", cat: "dist", icon: "yashandb" },
    { name: "Vastbase", zhAlias: "海量 vastbase", cat: "dist", icon: "vastbase" },
    { name: "Transwarp Inceptor", zhAlias: "星环 inceptor", cat: "dist", icon: "transwarp-inceptor" },
    { name: "ArgoDB", zhAlias: "星环 argodb", cat: "dist", icon: "database" },
    { name: "SUNDB", zhAlias: "科蓝 sundb", cat: "dist", icon: "sundb" },
    { name: "OSCAR", zhAlias: "神通 oscar", cat: "dist", icon: "oscar" },
    { name: "XuguDB", zhAlias: "虚谷 xugu", cat: "dist", icon: "xugu" },

    // Lightweight & Embedded (7)
    { name: "SQLite", zhAlias: "sqlite", cat: "embedded", icon: "sqlite" },
    { name: "DuckDB", zhAlias: "duckdb", cat: "embedded", icon: "duckdb" },
    { name: "Microsoft Access", zhAlias: "access mdb accdb", cat: "embedded", icon: "access" },
    { name: "H2", zhAlias: "h2 database", cat: "embedded", icon: "h2" },
    { name: "Turso", zhAlias: "libsql turso", cat: "embedded", icon: "turso" },
    { name: "RQLite", zhAlias: "rqlite", cat: "embedded", icon: "rqlite" },
    { name: "Cloudflare D1", zhAlias: "d1 cloudflare", cat: "embedded", icon: "cloudflare-d1" },

    // Document, KV, Search & Wide-Column (12)
    { name: "MongoDB", zhAlias: "mongo mongodb", cat: "nosql", icon: "mongodb" },
    { name: "Amazon DynamoDB", zhAlias: "dynamodb", cat: "nosql", icon: "dynamodb" },
    { name: "Redis", zhAlias: "redis", cat: "nosql", icon: "redis" },
    { name: "Valkey", zhAlias: "valkey", cat: "nosql", icon: "valkey" },
    { name: "Elasticsearch", zhAlias: "es elasticsearch", cat: "nosql", icon: "elasticsearch" },
    { name: "Easysearch", zhAlias: "easysearch", cat: "nosql", icon: "easysearch" },
    { name: "Meilisearch", zhAlias: "meilisearch", cat: "nosql", icon: "meilisearch" },
    { name: "Apache Solr", zhAlias: "solr", cat: "nosql", icon: "solr" },
    { name: "Apache CouchDB", zhAlias: "couchdb", cat: "nosql", icon: "couchdb" },
    { name: "Cassandra", zhAlias: "cassandra", cat: "nosql", icon: "cassandra" },
    { name: "Apache HBase", zhAlias: "hbase", cat: "nosql", icon: "hbase" },
    { name: "Manticore Search", zhAlias: "manticore", cat: "nosql", icon: "manticoresearch" },

    // Graph & Vector / AI (6)
    { name: "Neo4j", zhAlias: "neo4j cypher 图", cat: "graph_ai", icon: "neo4j" },
    { name: "NebulaGraph", zhAlias: "nebula 图数据库", cat: "graph_ai", icon: "nebula" },
    { name: "Qdrant", zhAlias: "qdrant vector 向量", cat: "graph_ai", icon: "qdrant" },
    { name: "Milvus", zhAlias: "milvus vector 向量", cat: "graph_ai", icon: "milvus" },
    { name: "Weaviate", zhAlias: "weaviate vector", cat: "graph_ai", icon: "weaviate" },
    { name: "ChromaDB", zhAlias: "chroma chromadb", cat: "graph_ai", icon: "chromadb" },

    // Time-Series (7)
    { name: "InfluxDB", zhAlias: "influxdb 时序", cat: "timeseries", icon: "influxdb" },
    { name: "InfluxDB 3.x", zhAlias: "influxdb3", cat: "timeseries", icon: "influxdb" },
    { name: "TDengine", zhAlias: "涛思 tdengine", cat: "timeseries", icon: "tdengine" },
    { name: "CnosDB", zhAlias: "cnosdb", cat: "timeseries", icon: "cnosdb" },
    { name: "QuestDB", zhAlias: "questdb", cat: "timeseries", icon: "questdb" },
    { name: "Apache IoTDB", zhAlias: "iotdb", cat: "timeseries", icon: "iotdb" },
    { name: "VictoriaMetrics", zhAlias: "victoriametrics", cat: "timeseries", icon: "victoriametrics" },

    // Message Queues (5)
    { name: "Apache Pulsar", zhAlias: "pulsar mq", cat: "mq", icon: "pulsar" },
    { name: "Apache Kafka", zhAlias: "kafka mq", cat: "mq", icon: "kafka" },
    { name: "Apache RocketMQ", zhAlias: "rocketmq", cat: "mq", icon: "rocketmq" },
    { name: "RabbitMQ", zhAlias: "rabbitmq amqp", cat: "mq", icon: "rabbitmq" },
    { name: "MQTT", zhAlias: "mqtt broker", cat: "mq", icon: "mqtt" },

    // Registry & Config Centers (4)
    { name: "etcd", zhAlias: "etcd k8s", cat: "registry", icon: "etcd" },
    { name: "Apache ZooKeeper", zhAlias: "zookeeper zk", cat: "registry", icon: "zookeeper" },
    { name: "Nacos", zhAlias: "nacos 配置中心", cat: "registry", icon: "nacos" },
    { name: "Consul", zhAlias: "consul", cat: "registry", icon: "consul" }
  ];

  const SCREENSHOTS = {
    "theme-02": {
      src: "assets/screenshots/theme-02.png",
      zh: "深色玻璃主题",
      en: "Dark Glass Theme",
      zhShort: "深色玻璃",
      enShort: "Dark Glass"
    },
    "theme-03": {
      src: "assets/screenshots/theme-03.png",
      zh: "深色主题",
      en: "Dark Theme",
      zhShort: "深色主题",
      enShort: "Dark"
    },
    "theme-04": {
      src: "assets/screenshots/theme-04.png",
      zh: "黑色主题",
      en: "Black Theme",
      zhShort: "黑色主题",
      enShort: "Black"
    },
    "theme-05": {
      src: "assets/screenshots/theme-05.png",
      zh: "浅色玻璃主题",
      en: "Light Glass Theme",
      zhShort: "浅色玻璃",
      enShort: "Light Glass"
    },
    "theme-01": {
      src: "assets/screenshots/theme-01.png",
      zh: "浅色主题",
      en: "Light Theme",
      zhShort: "浅色主题",
      enShort: "Light"
    },
    "theme-06": {
      src: "assets/screenshots/theme-06.png",
      zh: "冷色浅色主题",
      en: "Cool Light Theme",
      zhShort: "冷色浅色",
      enShort: "Cool Light"
    }
  };

  const state = {
    lang: localStorage.getItem("omdb_site_lang") || "zh-CN",
    siteTheme: localStorage.getItem("omdb_site_theme") || "dark",
    activeShot: "theme-02",
    shotManuallySelected: false,
    activeCategory: "all",
    searchQuery: "",
    sourcesExpanded: false,
    latestVersion: DEFAULT_VERSION
  };

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

  function t(key) {
    return (I18N[state.lang] && I18N[state.lang][key]) || I18N["zh-CN"][key] || key;
  }

  function renderScreenshotShowcase() {
    const shot = SCREENSHOTS[state.activeShot] || SCREENSHOTS["theme-02"];
    const img = $("#hero-screenshot-img");
    const link = $("#hero-screenshot-link");
    const title = $("#hero-screenshot-title");
    const isZh = state.lang === "zh-CN";

    if (img) {
      img.src = shot.src;
      img.alt = isZh ? `Omdb 原生桌面应用真实截图（${shot.zh}）` : `Omdb native desktop screenshot (${shot.en})`;
    }
    if (link) {
      link.href = shot.src;
      link.title = isZh ? "点击查看原尺寸截图" : "Open full resolution screenshot";
    }
    if (title) {
      title.textContent = isZh ? `${shot.zh} · ${shot.enShort}` : `${shot.en}`;
    }

    $$(".screenshot-thumb").forEach((btn) => {
      const id = btn.getAttribute("data-shot");
      btn.classList.toggle("is-active", id === state.activeShot);
      const labelEl = btn.querySelector("[data-shot-label]");
      const meta = SCREENSHOTS[id];
      if (labelEl && meta) {
        labelEl.textContent = isZh ? meta.zhShort : meta.enShort;
      }
    });
  }

  function applySiteTheme(theme, syncShot = false) {
    state.siteTheme = theme === "light" ? "light" : "dark";
    document.documentElement.setAttribute("data-theme", state.siteTheme);
    localStorage.setItem("omdb_site_theme", state.siteTheme);

    if (syncShot && !state.shotManuallySelected) {
      state.activeShot = state.siteTheme === "light" ? "theme-05" : "theme-02";
      renderScreenshotShowcase();
    }
  }

  function applyLanguage(lang) {
    state.lang = lang === "en" ? "en" : "zh-CN";
    document.documentElement.lang = state.lang;
    document.title = t("_title");
    localStorage.setItem("omdb_site_lang", state.lang);

    const langBtn = $("#lang-toggle .pill-text");
    if (langBtn) {
      langBtn.textContent = state.lang === "zh-CN" ? "EN" : "中文";
    }

    $$("[data-i18n]").forEach((el) => {
      const key = el.getAttribute("data-i18n");
      const val = t(key);
      if (val.includes("<br") || val.includes("<span")) {
        el.innerHTML = val;
      } else {
        el.textContent = val;
      }
    });

    const searchInput = $("#source-search-input");
    if (searchInput) {
      searchInput.placeholder =
        state.lang === "zh-CN"
          ? "搜索数据库，如 PostgreSQL / ClickHouse / 达梦 / Milvus..."
          : "Search 104 engines, e.g. PostgreSQL, ClickHouse, Dameng, Milvus...";
    }

    updateHeroDownloadButton();
    renderScreenshotShowcase();
    renderCategoryTabs();
    renderSourcesGrid();
  }

  function renderCategoryTabs() {
    const container = $("#source-category-tabs");
    if (!container) return;

    const counts = { all: DATA_SOURCES.length };
    DATA_SOURCES.forEach((s) => {
      counts[s.cat] = (counts[s.cat] || 0) + 1;
    });

    container.innerHTML = CATEGORIES.map((c) => {
      const label = state.lang === "zh-CN" ? c.zh : c.en;
      const active = state.activeCategory === c.id ? "is-active" : "";
      return `
        <button type="button" class="cat-pill ${active}" role="tab" data-cat="${c.id}">
          <span>${label}</span>
          <span class="cat-count">${counts[c.id] || 0}</span>
        </button>
      `;
    }).join("");

    $$(".cat-pill", container).forEach((btn) => {
      btn.addEventListener("click", () => {
        state.activeCategory = btn.getAttribute("data-cat") || "all";
        renderCategoryTabs();
        renderSourcesGrid();
      });
    });
  }

  function renderSourcesGrid() {
    const grid = $("#sources-grid");
    const statusEl = $("#sources-count-status");
    const expandBtn = $("#sources-toggle-expand");
    if (!grid) return;

    const q = state.searchQuery.trim().toLowerCase();
    const catMap = Object.fromEntries(CATEGORIES.map((c) => [c.id, state.lang === "zh-CN" ? c.zh : c.en]));

    const filtered = DATA_SOURCES.filter((item) => {
      if (state.activeCategory !== "all" && item.cat !== state.activeCategory) {
        return false;
      }
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.zhAlias.toLowerCase().includes(q) ||
        (catMap[item.cat] || "").toLowerCase().includes(q)
      );
    });

    const isLimited = state.activeCategory === "all" && !q && !state.sourcesExpanded;
    const visible = isLimited ? filtered.slice(0, 30) : filtered;

    grid.innerHTML = visible
      .map(
        (item) => `
        <div class="source-item">
          <div class="source-icon-box${item.darkTile ? " is-dark-tile" : ""}">
            <img src="assets/db-icons/${item.icon}.svg" alt="${item.name}" loading="lazy" width="18" height="18" />
          </div>
          <div class="source-info">
            <div class="source-name" title="${item.name}">${item.name}</div>
            <div class="source-cat">${catMap[item.cat] || item.cat}</div>
          </div>
        </div>
      `
      )
      .join("");

    if (statusEl) {
      statusEl.textContent =
        state.lang === "zh-CN"
          ? `当前显示 ${visible.length} / ${filtered.length} 种（共 ${DATA_SOURCES.length} 种预设）`
          : `Showing ${visible.length} of ${filtered.length} (${DATA_SOURCES.length} presets total)`;
    }

    if (expandBtn) {
      if (state.activeCategory !== "all" || q) {
        expandBtn.style.display = "none";
      } else {
        expandBtn.style.display = "inline-flex";
        expandBtn.textContent = state.sourcesExpanded
          ? state.lang === "zh-CN"
            ? "收起列表"
            : "Show Less"
          : state.lang === "zh-CN"
            ? `展开全部 ${DATA_SOURCES.length} 项`
            : `Show All ${DATA_SOURCES.length}`;
      }
    }
  }

  function detectClientOS() {
    const ua = navigator.userAgent || "";
    const platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
    const combined = `${ua} ${platform}`.toLowerCase();

    if (combined.includes("win")) return "windows-x64";
    if (combined.includes("linux") && !combined.includes("android")) return "linux-x64";
    if (combined.includes("mac")) {
      // Modern Apple Silicon Safari/Chromium still often reports MacIntel in navigator.platform; highlight arm64 by default on macOS
      return "macos-arm64";
    }
    return "macos-arm64";
  }

  function updateHeroDownloadButton() {
    const os = detectClientOS();
    const labelEl = $("#hero-download-label");
    if (!labelEl) return;
    const isZh = state.lang === "zh-CN";
    const labels = {
      "macos-arm64": isZh ? `下载 macOS 版 (v${state.latestVersion})` : `Download for macOS (v${state.latestVersion})`,
      "macos-x64": isZh ? `下载 macOS Intel 版 (v${state.latestVersion})` : `Download for macOS Intel (v${state.latestVersion})`,
      "windows-x64": isZh ? `下载 Windows 版 (v${state.latestVersion})` : `Download for Windows (v${state.latestVersion})`,
      "linux-x64": isZh ? `下载 Linux 版 (v${state.latestVersion})` : `Download for Linux (v${state.latestVersion})`
    };
    labelEl.textContent = labels[os] || (isZh ? "下载桌面版" : "Download Desktop");
  }

  function updateReleaseLinks(version) {
    state.latestVersion = version;
    const tag = `desktop-v${version}`;
    const base = `https://github.com/Cenuon/omdb/releases/download/${tag}`;

    const map = {
      "#dl-mac-arm-dmg": `${base}/Omdb-${version}-arm64.dmg`,
      "#dl-mac-arm-zip": `${base}/Omdb-${version}-arm64-mac.zip`,
      "#dl-mac-x64-dmg": `${base}/Omdb-${version}.dmg`,
      "#dl-mac-x64-zip": `${base}/Omdb-${version}-mac.zip`,
      "#dl-win-zip": `${base}/Omdb-${version}-windows-x64.zip`,
      "#dl-linux-deb": `${base}/Omdb-${version}-linux-x64.deb`,
      "#dl-linux-tar": `${base}/Omdb-${version}-linux-x64.tar.gz`
    };

    Object.entries(map).forEach(([sel, href]) => {
      const el = $(sel);
      if (el) el.setAttribute("href", href);
    });

    const heroBadge = $("#hero-version-text");
    if (heroBadge) heroBadge.textContent = `v${version} · Pure Rust + GPUI · Apache-2.0`;

    const dlBadge = $("#dl-latest-badge");
    if (dlBadge) dlBadge.textContent = `Latest Release: ${tag}`;

    updateHeroDownloadButton();
  }

  async function refreshLatestReleaseFromGitHub() {
    try {
      const resp = await fetch("https://api.github.com/repos/Cenuon/omdb/releases/latest", {
        headers: { Accept: "application/vnd.github+json" }
      });
      if (!resp.ok) return;
      const data = await resp.json();
      if (data && typeof data.tag_name === "string" && data.tag_name.startsWith("desktop-v")) {
        const ver = data.tag_name.slice("desktop-v".length).trim();
        if (/^\d+\.\d+\.\d+/.test(ver)) {
          updateReleaseLinks(ver);
        }
      }
    } catch (_err) {
      // Silently keep default version links offline or when rate-limited
    }
  }

  function bindEvents() {
    const langBtn = $("#lang-toggle");
    if (langBtn) {
      langBtn.addEventListener("click", () => {
        applyLanguage(state.lang === "zh-CN" ? "en" : "zh-CN");
      });
    }

    const themeBtn = $("#site-theme-toggle");
    if (themeBtn) {
      themeBtn.addEventListener("click", () => {
        applySiteTheme(state.siteTheme === "dark" ? "light" : "dark", true);
      });
    }

    $$(".screenshot-thumb").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = btn.getAttribute("data-shot");
        if (id && SCREENSHOTS[id]) {
          state.activeShot = id;
          state.shotManuallySelected = true;
          renderScreenshotShowcase();
        }
      });
    });

    const searchInput = $("#source-search-input");
    if (searchInput) {
      searchInput.addEventListener("input", (e) => {
        state.searchQuery = e.target.value || "";
        renderSourcesGrid();
      });
    }

    const expandBtn = $("#sources-toggle-expand");
    if (expandBtn) {
      expandBtn.addEventListener("click", () => {
        state.sourcesExpanded = !state.sourcesExpanded;
        renderSourcesGrid();
      });
    }

    const copyBuildBtn = $("#copy-build-cmd");
    if (copyBuildBtn) {
      copyBuildBtn.addEventListener("click", async () => {
        const code = $("#build-cmd-code")?.textContent || "";
        try {
          await navigator.clipboard.writeText(code);
          copyBuildBtn.textContent = t("dl.copiedBtn");
          setTimeout(() => {
            copyBuildBtn.textContent = t("dl.copyBtn");
          }, 1500);
        } catch (_err) {
          // Clipboard fallback ignored
        }
      });
    }
  }

  function highlightDetectedOSCard() {
    const os = detectClientOS();
    $$(".download-card").forEach((card) => {
      card.classList.toggle("is-detected", card.getAttribute("data-os") === os);
    });
  }

  function init() {
    state.activeShot = state.siteTheme === "light" ? "theme-05" : "theme-02";
    applySiteTheme(state.siteTheme);
    bindEvents();
    highlightDetectedOSCard();
    applyLanguage(state.lang);
    refreshLatestReleaseFromGitHub();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
