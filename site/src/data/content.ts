export type Lang = "zh-CN" | "en";
export type SiteTheme = "light" | "dark";
export type ClientOS = "macos-arm64" | "macos-x64" | "windows-x64" | "linux-x64";

export const DEFAULT_VERSION = "0.1.20";

export type ShotId =
  | "theme-05"
  | "theme-02"
  | "theme-01"
  | "theme-03"
  | "theme-04"
  | "theme-06";

export interface ScreenshotMeta {
  id: ShotId;
  src: string;
  zh: string;
  en: string;
  zhShort: string;
  enShort: string;
}

export const SCREENSHOTS: ScreenshotMeta[] = [
  {
    id: "theme-05",
    src: "./assets/screenshots/theme-05.png",
    zh: "浅色玻璃主题",
    en: "Light Glass Theme",
    zhShort: "浅色玻璃",
    enShort: "Light Glass",
  },
  {
    id: "theme-02",
    src: "./assets/screenshots/theme-02.png",
    zh: "深色玻璃主题",
    en: "Dark Glass Theme",
    zhShort: "深色玻璃",
    enShort: "Dark Glass",
  },
  {
    id: "theme-01",
    src: "./assets/screenshots/theme-01.png",
    zh: "浅色主题",
    en: "Light Theme",
    zhShort: "浅色",
    enShort: "Light",
  },
  {
    id: "theme-03",
    src: "./assets/screenshots/theme-03.png",
    zh: "深色主题",
    en: "Dark Theme",
    zhShort: "深色",
    enShort: "Dark",
  },
  {
    id: "theme-04",
    src: "./assets/screenshots/theme-04.png",
    zh: "黑色主题",
    en: "Black Theme",
    zhShort: "纯黑",
    enShort: "Black",
  },
  {
    id: "theme-06",
    src: "./assets/screenshots/theme-06.png",
    zh: "冷色浅色主题",
    en: "Cool Light Theme",
    zhShort: "冷色浅色",
    enShort: "Cool Light",
  },
];

export const KEYBOARD_SHORTCUTS = [
  { keys: ["Cmd", "R"], zh: "刷新当前视图与连接树", en: "Refresh current view & tree" },
  { keys: ["Cmd", "Y"], zh: "新建 SQL 查询标签页", en: "New SQL query tab" },
  { keys: ["Cmd", "Enter"], zh: "运行当前语句或选区", en: "Run statement or selection" },
  { keys: ["Cmd", "W"], zh: "关闭当前工作区标签页", en: "Close current tab" },
  { keys: ["Cmd", ","], zh: "打开偏好设置", en: "Open Settings" },
  { keys: ["Cmd+K", "Cmd+S"], zh: "打开键位映射编辑器", en: "Open Keymap Editor" },
  { keys: ["Cmd+K", "Cmd+T"], zh: "打开主题选择器", en: "Open Theme Picker" },
  { keys: ["Cmd", "Q"], zh: "退出 Omdb", en: "Quit Omdb" },
];

export const THEME_SWATCHES = [
  { name: "Omdb Light / Dark / Black", colors: ["#f5f5f7", "#17191e", "#0071e3"] },
  { name: "Omdb Glass Light & Dark", colors: ["#e8f0fe", "#121722", "#38bdf8"] },
  { name: "Catppuccin Latte & Mocha", colors: ["#eff1f5", "#181825", "#b4befe"] },
  { name: "Gruvbox Light & Dark", colors: ["#fbf1c7", "#282828", "#83a598"] },
  { name: "GitHub Light & Dark", colors: ["#ffffff", "#0d1117", "#58a6ff"] },
  { name: "Tokyo Night & Dracula", colors: ["#1a1b26", "#282a36", "#7aa2f7"] },
];

export interface FaqItem {
  value: string;
  zhQ: string;
  enQ: string;
  zhA: string;
  enA: string;
}

export const FAQ_ITEMS: FaqItem[] = [
  {
    value: "native",
    zhQ: "为什么选择 Rust + GPUI，而不是 Electron？",
    enQ: "Why Rust + GPUI instead of Electron?",
    zhA: "零 Electron、零 WebView 与 Node.js 运行时。通过定制 gpui-pre 渲染栈直接调用 Metal GPU，大表滚动、海量连接树与系统级毛玻璃窗体都能保持高帧率与极低内存占用。",
    enA: "Zero Electron, WebView, or Node.js runtime. Direct Metal GPU rendering via our custom gpui-pre stack delivers instant startup, smooth big-table scrolling, and native BackdropBlur with minimal memory overhead.",
  },
  {
    value: "designer",
    zhQ: "v0.1.20 新增的表设计器支持哪些操作？",
    enQ: "What does the new Table Designer in v0.1.20 support?",
    zhA: "右键数据库节点可直接选择“新建表”，右键已有表可进入“设计表”。两者都会打开独立的标签页，参考 Navicat 交互方式直观新增/修改字段、类型、主键、空值、默认值与索引，并实时生成 DDL。",
    enA: "Right-click any database to create a table, or right-click an existing table to design it. Both open a dedicated Navicat-style tab for editing columns, types, primary keys, defaults, and indexes with live SQL DDL preview.",
  },
  {
    value: "mcp",
    zhQ: "内置 MCP 服务如何保证 AI 操作数据库的安全？",
    enQ: "How does the built-in MCP server keep AI access safe?",
    zhA: "支持本地 stdio 与带 Bearer Token 的 HTTP 接入，按 数据库 > 连接 > 分组 > 全局 四级权限管控只读与写入；高危或写操作会触发桌面端阻塞审批弹窗，经人工确认后方可执行并完整留存日志。",
    enA: "Supports stdio and Bearer-authenticated HTTP with a 4-tier policy cascade (Database > Connection > Group > Global). Write or high-risk SQL blocks on a human-in-the-loop desktop confirmation modal and writes a full audit log.",
  },
  {
    value: "signing",
    zhQ: "macOS 或 Windows 首次运行出现安全提示怎么办？",
    enQ: "How do I open the app on macOS or Windows for the first time?",
    zhA: "macOS 版本采用本地 Ad-hoc 签名，首次打开请右键 Omdb.app → 打开；Windows 便携版解压后运行 Omdb.exe，若遇到 SmartScreen 提示请点击“更多信息 → 仍要运行”。",
    enA: "macOS builds are Ad-hoc signed: right-click Omdb.app and choose Open on first launch. On Windows, extract the zip and run Omdb.exe (click More info → Run anyway if SmartScreen prompts).",
  },
  {
    value: "themes",
    zhQ: "能否使用我自己的 VS Code 或 Zed 配色主题？",
    enQ: "Can I import my own VS Code or Zed theme?",
    zhA: "可以。Omdb 内置 15 套精选主题（包含真实毛玻璃 Light/Dark），同时也支持在 设置 → 外观 中直接导入本地 VS Code 或 Zed 主题 JSON，并独立调整 UI、数据格与查询编辑器的字体与缩放。",
    enA: "Yes. Besides 15 built-in presets (including true frosted Glass Light & Glass Dark), you can import any local VS Code or Zed theme JSON in Settings → Appearance and customize UI/data/query fonts and zoom independently.",
  },
];

export const COPY = {
  "zh-CN": {
    docTitle: "Omdb · Oh My Database — Rust + GPUI 原生桌面数据库客户端",
    nav: {
      showcase: "界面展示",
      capabilities: "架构与功能",
      sources: "104 数据源",
      shortcuts: "常见问题",
      download: "下载",
      cta: "下载",
    },
    hero: {
      pillPrefix: "Pure Rust + GPUI Metal · Apache-2.0",
      titleLine1: "原生 GPU 渲染的",
      titleLine2: "全能数据库工作台",
      subtitle:
        "告别 Electron 内存膨胀与卡顿。将 104 种数据源、Navicat 风格表设计器、Tree-sitter SQL 编辑器、Redis 空间、ER 关系图、结构与数据同步以及内置 MCP 服务凝聚于单一原生进程。",
      github: "GitHub 源码",
      metric1Label: "纯 Rust + GPUI 原生进程",
      metric2Label: "开箱即用数据源预设",
      metric3Label: "AI 协议与人工审批审计",
      shotNote: "使用本地示例数据库截取 · 数据均为虚构 · 点击查看原图",
    },
    bento: {
      eyebrow: "核心架构",
      title: "为原生速度与 AI 时代安全而重构",
      desc: "点击任意胶囊展开细节，从进程模型到底层 Metal 着色器全面自研。",
      prevLabel: "上一个架构特性",
      nextLabel: "下一个架构特性",
      closeLabel: "收起卡片",
      listLabel: "Omdb 核心架构要点",
      archPillars: [
        {
          value: "metal",
          pillTitle: "Metal GPU 渲染",
          lead: "纯 Rust + GPUI 原生渲染。",
          text: "零 Electron、零 WebView 与 Node.js 运行时，直接调用 Metal 绘制 120Hz 大表滚动与真毛玻璃界面。",
          badge: "apps/desktop-gpui · 120Hz",
          stageTitle: "GPU 渲染管线",
          stageSub: "无 WebView 进程，毫秒级启动与帧对齐渲染",
          rows: [
            { label: "UI 引擎", val: "gpui-pre / gpui-pre-apple", tag: "Metal" },
            { label: "虚拟表格", val: "百万行零卡顿流畅滚动", tag: "120Hz" },
            { label: "内存占用", val: "单一原生进程 · 告别 Chromium", tag: "0 Electron" },
          ],
        },
        {
          value: "core",
          pillTitle: "进程内 omdb-core",
          lead: "自包含数据库内核。",
          text: "crates/omdb-core 静态编译链接进桌面可执行文件，无需启动任何后台守护进程或监听额外端口。",
          badge: "crates/omdb-core · Static Link",
          stageTitle: "进程内执行链路",
          stageSub: "连接池、隧道、内省与同步任务单进程直连",
          rows: [
            { label: "网络传输", val: "原生 TLS / SSL 与 SSH 跳板机隧道", tag: "Encrypted" },
            { label: "SQL 解析", val: "Tree-sitter 语法分析与智能补全", tag: "In-Process" },
            { label: "引擎覆盖", val: "104 种关系型 / OLAP / KV / 向量预设", tag: "Built-in" },
          ],
        },
        {
          value: "mcp",
          pillTitle: "内置 MCP 服务",
          lead: "原生 AI Agent 接入能力。",
          text: "同时提供本地 stdio 与带 Bearer Token 鉴权的 HTTP 接入，直接安全连接 Claude、Cursor 等 AI 客户端。",
          badge: "crates/omdb-mcp · stdio + HTTP",
          stageTitle: "AI 工具协议桥接",
          stageSub: "把工作区元数据与安全查询能力开放给 Agent",
          rows: [
            { label: "传输模式", val: "本地 stdio / Bearer HTTP", tag: "Dual Mode" },
            { label: "上下文感知", val: "精确共享库表结构与受控查询工具", tag: "Schema-Aware" },
            { label: "人工确认", val: "写操作与高危 SQL 阻塞弹窗审批", tag: "Human Gate" },
          ],
        },
        {
          value: "policy",
          pillTitle: "四级策略与审计",
          lead: "企业级生产防线。",
          text: "权限按 数据库 > 连接 > 分组 > 全局 四级精确继承，所有 MCP 调用与审批结果均留存完整审计记录。",
          badge: "4-Tier Policy · Audit Log",
          stageTitle: "权限判定与审计链",
          stageSub: "越靠近具体库表的规则优先级越高，随时可控可追溯",
          rows: [
            { label: "策略层级", val: "Database > Connection > Group > Global", tag: "4-Tier" },
            { label: "生产保护", val: "色彩标识、只读锁定与危险命令拦截", tag: "Guardrails" },
            { label: "操作留痕", val: "完整记录执行 SQL、耗时与审批来源", tag: "Audited" },
          ],
        },
      ],
    },
    workflow: {
      eyebrow: "全流程工作台",
      title: "一个原生工作区，覆盖高频开发与运维场景",
      tabs: [
        { value: "grid", label: "数据与建表" },
        { value: "sql", label: "SQL 与 KV" },
        { value: "sync", label: "建模与同步" },
        { value: "security", label: "导入与安全" },
      ],
      panels: {
        grid: [
          {
            tag: "v0.1.20 全新升级",
            isNew: true,
            title: "Navicat 风格新建表与表设计器标签页",
            desc: "右键数据库一键新建表，右键已有表进入设计表，均以独立工作区标签页打开。支持可视化新增/修改字段、数据类型、主键、空值约束、默认值与索引管理，实时生成可执行 DDL。",
            bullets: ["数据库右键新建表 / 表右键设计表", "字段、索引与约束多子视图切换", "变更对比与实时 DDL 预览"],
          },
          {
            tag: "交互式数据表格",
            isNew: false,
            title: "多标签工作区与批量行管理",
            desc: "支持分离独立窗口的多标签页；带自动补全的 WHERE / ORDER BY 筛选栏、列显隐、内联编辑与侧边行检查器；框选整行可一键复制为 TSV / CSV / JSON / INSERT / UPDATE 或批量导出删除。",
            bullets: ["多标签分离独立窗口", "Cmd+C 多格式语句复制", "内联编辑与侧边行检查器"],
          },
        ],
        sql: [
          {
            tag: "Tree-sitter 引擎",
            isNew: false,
            title: "智能 SQL 编辑器与查询历史",
            desc: "基于 Tree-sitter 实现高速语法高亮，支持关键字、表名、列名智能补全；支持光标所在语句或选区感知执行（Cmd+Enter）、一键 SQL 格式化以及本地历史回溯。",
            bullets: ["Tree-sitter 毫秒级高亮解析", "语句感知执行 Cmd+Enter", "SQL 格式化与查询历史"],
          },
          {
            tag: "Redis / Valkey 空间",
            isNew: false,
            title: "键值浏览器与危险命令防护控制台",
            desc: "侧边栏直接展示 db0..dbN 键数量，支持增量 SCAN、通配符与类型筛选（String/Hash/List/Set/ZSet/Stream/JSON）、TTL 实时编辑，并在控制台内置危险命令人工二次确认。",
            bullets: ["增量 SCAN 与多类型可视化编辑", "实时 TTL 倒计时与修改", "FLUSHALL / DEL 危险命令确认"],
          },
        ],
        sync: [
          {
            tag: "可视化建模",
            isNew: false,
            title: "交互式 ER 关系图",
            desc: "点阵无限画布与正交外键连线，支持物理外键与推断关联、25%–200% 平滑缩放、卡片拖拽 Undo/Redo 以及按库持久化布局，一键导出 SVG 矢量图或 Mermaid 定义。",
            bullets: ["正交路由物理外键与推断关联", "按库自动保存画布坐标布局", "导出清晰 SVG 与 Mermaid 文本"],
          },
          {
            tag: "跨库比对与迁移",
            isNew: false,
            title: "结构同步（Schema）与数据同步（Data）",
            desc: "跨连接比对表、函数、序列、规则与所有者差异，同时预览正向同步与回滚 SQL；数据同步支持行级差异对比与 500–5000 批量可控的追加 / Upsert / 清空重写。",
            bullets: ["正向 Sync SQL 与回滚 SQL 双预览", "行级差异定位与单行/批量同步", "500–5000 可控批次高性能传输"],
          },
        ],
        security: [
          {
            tag: "7 种导出 · 6 种导入",
            isNew: false,
            title: "多格式数据导入与导出向导",
            desc: "表数据与选中行可直接导出 CSV、JSON、Markdown、HTML、SQL INSERT、TXT 与 Excel（XLSX）；导入向导兼容 CSV、TSV、JSON、Excel（.xlsx/.xls/.ods）与 SQL 脚本。",
            bullets: ["原生写入标准 Excel XLSX 工作簿", "导入字段映射与预览校验", "支持仅导出当前选中行子集"],
          },
          {
            tag: "企业级连接治理",
            isNew: false,
            title: "4 标签连接向导、生产保护与五语界面",
            desc: "基础 / TLS SSL / SSH 隧道 / 高级参数四页向导与一键测连；多级分组文件夹、颜色标签与生产库确认保护；支持 15 套内置主题、VS Code/Zed 导入及简中/英/日/俄/韩五语界面。",
            bullets: ["SSH 跳板机与双向 TLS 证书", "生产库防误删颜色徽标与锁护", "75%–175% 独立字体缩放"],
          },
        ],
      },
    },
    sources: {
      eyebrow: "全生态兼容",
      title: "104 种数据源预设，开箱即连",
      desc: "覆盖关系型 SQL、分析型 OLAP、国产分布式企业库、嵌入式、文档/KV/搜索、图与向量 AI、时序库、消息队列及注册配置中心。",
      searchLabel: "搜索数据源",
      searchPlaceholder: "搜索 PostgreSQL / ClickHouse / 达梦 / Milvus...",
      emptySearch: "未找到匹配的数据源预设",
      toastLocated: "已定位数据源",
      expandAll: "展开全部 104 项",
      collapse: "收起部分列表",
      showing: (v: number, f: number, t: number) => `当前显示 ${v} / ${f} 种（共 ${t} 种预设）`,
    },
    shortcuts: {
      keysEyebrow: "键盘优先",
      keysTitle: "默认快捷键与主题工坊",
      keysDesc: "内置 15 套精选主题与 keymap.json 实时编辑器，支持导入 VS Code / Zed 配色方案。",
      importNote: "已配置顺手的编辑器配色？直接在 设置 → 外观 导入本地 VS Code 或 Zed 主题 JSON。",
      faqEyebrow: "常见问题",
      faqTitle: "快速解答与使用提示",
    },
    download: {
      eyebrow: "获取 Omdb",
      title: "下载自包含原生桌面客户端",
      desc: "数据库核心直接静态编译进单一可执行文件，无需 Node.js、Docker 或后台服务，下载即用。",
      recommended: "推荐",
      installer: "安装包",
      archive: "压缩包",
      portable: "便携版",
      changelog: "查看 CHANGELOG.md",
      macNote: "Ad-hoc 签名：首次打开请右键 Omdb.app → 打开。",
      winNote: "解压运行 Omdb.exe；SmartScreen 提示请点 更多信息 → 仍要运行。",
      linuxNote: "tar.gz 解压后运行 ./Omdb；原生支持 X11 / Wayland。",
      buildTitle: "从源码构建（需要 Rust 1.100+，无需 Node.js）",
      buildDesc: "克隆仓库后一条命令编译并启动 Release 桌面客户端：",
      copy: "复制命令",
      copiedToast: "已复制源码构建命令到剪贴板",
      platforms: {
        "macos-arm64": { title: "macOS Apple Silicon", arch: "M1 / M2 / M3 / M4 (arm64)" },
        "macos-x64": { title: "macOS Intel", arch: "x86_64 Intel Mac" },
        "windows-x64": { title: "Windows x64", arch: "Windows 10 / 11 (x86_64)" },
        "linux-x64": { title: "Linux x64", arch: "Ubuntu / Debian / Portable" },
      },
    },
    footer: {
      ackPrefix: "最初衍生自 ",
      ackSuffix: "，感谢原作者及所有开源贡献者。",
    },
  },
  en: {
    docTitle: "Omdb · Oh My Database — Native Desktop Database Client in Rust + GPUI",
    nav: {
      showcase: "Showcase",
      capabilities: "Capabilities",
      sources: "104 Sources",
      shortcuts: "FAQ",
      download: "Download",
      cta: "Download",
    },
    hero: {
      pillPrefix: "Pure Rust + GPUI Metal · Apache-2.0",
      titleLine1: "GPU-Accelerated",
      titleLine2: "Native Database Workbench",
      subtitle:
        "Zero Electron bloat, zero WebView lag. Powered by Rust and custom GPUI Metal shaders—combining 104 data sources, a Navicat-style Table Designer, Tree-sitter SQL editor, Redis browser, ER diagrams, schema/data sync, and a built-in MCP server.",
      github: "GitHub",
      metric1Label: "Pure Rust + GPUI native app",
      metric2Label: "Ready-to-connect presets",
      metric3Label: "Built-in AI protocol & audit",
      shotNote: "Captured on a local sample database · Fictional data · Click for full size",
    },
    bento: {
      eyebrow: "Architecture",
      title: "Re-Engineered for Metal Speed and Safe AI Operations",
      desc: "Select any pill to inspect how Omdb pairs GPU-native responsiveness with controllable AI governance.",
      prevLabel: "Previous architecture pillar",
      nextLabel: "Next architecture pillar",
      closeLabel: "Close card",
      listLabel: "Omdb Core Architecture Pillars",
      archPillars: [
        {
          value: "metal",
          pillTitle: "Metal GPU Rendering",
          lead: "Pure Rust + GPUI Native.",
          text: "Zero Electron, WebView, or Node.js runtime. Direct Metal shaders power smooth 120Hz table scrolling and true frosted surfaces.",
          badge: "apps/desktop-gpui · 120Hz",
          stageTitle: "Native GPU Pipeline",
          stageSub: "Zero Chromium overhead with frame-paced rendering",
          rows: [
            { label: "UI Engine", val: "gpui-pre / gpui-pre-apple", tag: "Metal" },
            { label: "Virtual Grid", val: "Fluid big-table scrolling", tag: "120Hz" },
            { label: "Footprint", val: "Single native binary · instant boot", tag: "0 Electron" },
          ],
        },
        {
          value: "core",
          pillTitle: "In-Process Core",
          lead: "Self-Contained Engine.",
          text: "crates/omdb-core links directly into the app executable—no background daemon or extra local port required.",
          badge: "crates/omdb-core · Static Link",
          stageTitle: "In-Process Execution",
          stageSub: "Pools, tunnels, introspection & sync run directly inside Omdb",
          rows: [
            { label: "Transport", val: "Native TLS / SSL & SSH jump tunnels", tag: "Encrypted" },
            { label: "SQL Engine", val: "Tree-sitter parsing & autocompletion", tag: "In-Process" },
            { label: "Ecosystem", val: "104 SQL / OLAP / KV / Vector presets", tag: "Built-in" },
          ],
        },
        {
          value: "mcp",
          pillTitle: "Built-in MCP Server",
          lead: "Native AI Agent Protocol.",
          text: "Supports both local stdio and Bearer-authenticated HTTP transport for Claude, Cursor, and coding agents.",
          badge: "crates/omdb-mcp · stdio + HTTP",
          stageTitle: "MCP Protocol Bridge",
          stageSub: "Safe workspace metadata and guarded query execution for Agents",
          rows: [
            { label: "Transports", val: "Local stdio & Bearer HTTP", tag: "Dual Mode" },
            { label: "Context", val: "Exact schema discovery & typed tools", tag: "Schema-Aware" },
            { label: "Approval", val: "Blocking modal confirmation on writes", tag: "Human Gate" },
          ],
        },
        {
          value: "policy",
          pillTitle: "4-Tier Policy & Audit",
          lead: "Production Guardrails.",
          text: "Policies resolve cleanly from Database > Connection > Group > Global, keeping full audit logs of every MCP invocation.",
          badge: "4-Tier Policy · Audit Log",
          stageTitle: "Policy Cascade & Audit",
          stageSub: "Finer scopes override broader ones for predictable safety",
          rows: [
            { label: "Hierarchy", val: "Database > Connection > Group > Global", tag: "4-Tier" },
            { label: "Safeguards", val: "Prod tags, read-only locks & SQL checks", tag: "Guardrails" },
            { label: "Traceability", val: "Full log of SQL, timing & approval decision", tag: "Audited" },
          ],
        },
      ],
    },
    workflow: {
      eyebrow: "Complete Workflow",
      title: "One Native Workspace for Querying, Modeling, and Ops",
      tabs: [
        { value: "grid", label: "Grid & Design" },
        { value: "sql", label: "SQL & Redis" },
        { value: "sync", label: "ER & Sync" },
        { value: "security", label: "I/O & Safety" },
      ],
      panels: {
        grid: [
          {
            tag: "New in v0.1.20",
            isNew: true,
            title: "Navicat-Style Create & Design Table Tabs",
            desc: "Right-click a database to create a table, or right-click an existing table to design it—both open dedicated tabs to edit columns, types, primary keys, nullability, defaults, and indexes with live DDL preview.",
            bullets: ["New Table in DB menu · Design Table in Table menu", "Dedicated tab with Columns, Indexes & SQL DDL", "Diff preview before applying ALTER/CREATE"],
          },
          {
            tag: "Interactive Data Grid",
            isNew: false,
            title: "Multi-Tab Workspace & Batch Row Operations",
            desc: "Detach tabs into separate windows; autocomplete WHERE/ORDER BY bar, inline cell editing, and side row inspector; drag-select rows and copy as TSV, CSV, JSON, INSERT, or UPDATE or batch export/delete.",
            bullets: ["Detachable multi-window tabs", "Cmd+C Copy As SQL INSERT/UPDATE", "Inline editing & side row inspector"],
          },
        ],
        sql: [
          {
            tag: "Tree-sitter Powered",
            isNew: false,
            title: "Smart SQL Editor & Query History",
            desc: "Tree-sitter syntax highlighting with keyword, table, and column autocompletion; statement-aware execution (cursor or selection via Cmd+Enter), SQL formatting, and persistent query history.",
            bullets: ["Tree-sitter fast incremental parsing", "Statement-aware Cmd+Enter execution", "SQL formatter & recent/saved history"],
          },
          {
            tag: "Redis & Valkey Workspace",
            isNew: false,
            title: "KV Browser & Destructive-Command Guarded Console",
            desc: "Browse db0..dbN key counts in the sidebar, run incremental SCAN with glob/type filters (String, Hash, List, Set, ZSet, Stream, JSON), edit TTLs, and confirm destructive commands in the console.",
            bullets: ["Incremental SCAN & typed value editors", "Live TTL inspection & editing", "Confirmation guard on FLUSHALL / DEL"],
          },
        ],
        sync: [
          {
            tag: "Visual Modeling",
            isNew: false,
            title: "Interactive ER Relationship Diagram",
            desc: "Dotted infinite canvas with orthogonal FK and inferred relation routing, 25%–200% zoom, card move Undo/Redo, per-database persisted positions, and clean SVG or Mermaid export.",
            bullets: ["Orthogonal FK & inferred relations", "Persisted layout coordinates per DB", "Export to SVG vector or Mermaid"],
          },
          {
            tag: "Cross-DB Diff & Migration",
            isNew: false,
            title: "Schema Sync & Data Sync",
            desc: "Compare tables, functions, sequences, rules, and owners with forward Sync SQL & Rollback SQL previews; run row-level diff sync or 500–5000 batch transfers (Append, Upsert, Overwrite).",
            bullets: ["Forward Sync SQL & Rollback SQL preview", "Row-level diff or full-table batch transfer", "Configurable 500–5000 row batch size"],
          },
        ],
        security: [
          {
            tag: "7 Exports · 6 Imports",
            isNew: false,
            title: "Multi-Format Import & Export Wizard",
            desc: "Export tables or selected rows to CSV, JSON, Markdown, HTML, SQL INSERT, TXT, and Excel (XLSX); import CSV, TSV, JSON, Excel (.xlsx/.xls/.ods), and SQL files with column mapping.",
            bullets: ["Native Excel XLSX workbook export", "Column mapping & preview validation", "Export full table or selected row subset"],
          },
          {
            tag: "Organization & Guardrails",
            isNew: false,
            title: "4-Tab Connection Wizard, Prod Protection & 5 UI Languages",
            desc: "Basic, TLS/SSL, SSH Tunnel, and Advanced tabs with one-click test; nested groups, color tags, production safety checks, 15+ themes with VS Code/Zed import, and 5 UI languages.",
            bullets: ["SSH jump hosts & mutual TLS certs", "Production confirmation safeguards", "75%–175% independent UI/data/SQL zoom"],
          },
        ],
      },
    },
    sources: {
      eyebrow: "Broad Compatibility",
      title: "104 Data Source Presets Out of the Box",
      desc: "Covering relational SQL, analytics/OLAP, distributed enterprise SQL, embedded engines, document/KV/search, graph & vector AI, time-series, queues, and registries.",
      searchLabel: "Search data sources",
      searchPlaceholder: "Search PostgreSQL / ClickHouse / Dameng / Milvus...",
      emptySearch: "No matching data source presets found",
      toastLocated: "Located preset",
      expandAll: "Show All 104 Presets",
      collapse: "Show Fewer",
      showing: (v: number, f: number, t: number) => `Showing ${v} of ${f} (${t} presets total)`,
    },
    shortcuts: {
      keysEyebrow: "Keyboard-First",
      keysTitle: "Default Shortcuts & Theme Studio",
      keysDesc: "15 curated themes plus a live keymap.json editor and VS Code / Zed theme JSON import.",
      importNote: "Already tuned your editor palette? Import any local VS Code or Zed theme JSON in Settings → Appearance.",
      faqEyebrow: "Questions & Answers",
      faqTitle: "Quick Answers & Release Tips",
    },
    download: {
      eyebrow: "Get Omdb",
      title: "Download Self-Contained Desktop Client",
      desc: "The core compiles directly into one native executable—launch immediately with zero Node.js, Docker, or daemon.",
      recommended: "Recommended",
      installer: "Installer",
      archive: "Archive",
      portable: "Portable",
      changelog: "View CHANGELOG.md",
      macNote: "Ad-hoc signed: on first launch, right-click Omdb.app → Open.",
      winNote: "Extract and run Omdb.exe; click More info → Run anyway if SmartScreen prompts.",
      linuxNote: "Extract tar.gz and run ./Omdb; native X11 & Wayland support.",
      buildTitle: "Build from Source (Rust 1.100+, no Node.js required)",
      buildDesc: "Clone the repository and compile/launch the release desktop client in one command:",
      copy: "Copy Command",
      copiedToast: "Build command copied to clipboard",
      platforms: {
        "macos-arm64": { title: "macOS Apple Silicon", arch: "M1 / M2 / M3 / M4 (arm64)" },
        "macos-x64": { title: "macOS Intel", arch: "x86_64 Intel Mac" },
        "windows-x64": { title: "Windows x64", arch: "Windows 10 / 11 (x86_64)" },
        "linux-x64": { title: "Linux x64", arch: "Ubuntu / Debian / Portable" },
      },
    },
    footer: {
      ackPrefix: "Originally derived from ",
      ackSuffix: ". Many thanks to its authors and contributors.",
    },
  },
} as const;
