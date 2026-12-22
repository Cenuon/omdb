//! Native application menu bar (macOS top menu bar & desktop menu bar).

use crate::*;
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{Menu, MenuItem};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MenuState {
    pub grid_show_types: bool,
    pub show_comments: bool,
    pub show_empty_databases: bool,
}

impl MenuState {
    pub(crate) fn from_settings(settings: &AppSettings) -> Self {
        Self {
            grid_show_types: settings.grid_show_types,
            show_comments: settings.show_comments,
            show_empty_databases: settings.show_empty_databases_default,
        }
    }
}

pub(crate) fn install(cx: &mut App, state: MenuState) {
    cx.set_menus([
        Menu::new("Omdb").items([
            MenuItem::action(tr("关于 Omdb"), OpenAbout),
            MenuItem::action(tr("检查更新…"), CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action(tr("设置…"), OpenSettings),
            MenuItem::action(tr("键位映射…"), OpenKeymap),
            MenuItem::action(tr("外观与主题…"), OpenThemeSettings),
            MenuItem::separator(),
            MenuItem::os_submenu(tr("服务"), gpui::SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(tr("隐藏 Omdb"), HideApp),
            MenuItem::action(tr("隐藏其他"), HideOtherApps),
            MenuItem::action(tr("全部显示"), ShowAllApps),
            MenuItem::separator(),
            MenuItem::action(tr("退出 Omdb"), Quit),
        ]),
        Menu::new(tr("文件")).items([
            MenuItem::action(tr("新建连接…"), NewConnection),
            MenuItem::action(tr("新建查询"), NewQuery),
            MenuItem::action(tr("快速打开…"), OpenQuickPalette),
            MenuItem::action(tr("打开 SQL 文件…"), OpenSqlFile),
            MenuItem::action(tr("保存"), Save),
            MenuItem::action(tr("另存为 SQL 文件…"), SaveSqlFileAs),
            MenuItem::separator(),
            MenuItem::action(tr("导入向导…"), OpenImportWizard),
            MenuItem::submenu(Menu::new(tr("导出结果")).items([
                MenuItem::action(tr("导出为 CSV"), ExportCsvAction),
                MenuItem::action(tr("导出为 JSON"), ExportJsonAction),
                MenuItem::action(tr("导出为 Excel (.xlsx)"), ExportXlsxAction),
                MenuItem::action(tr("导出为 SQL Insert"), ExportSqlAction),
                MenuItem::action(tr("导出为 Markdown"), ExportMarkdownAction),
            ])),
            MenuItem::separator(),
            MenuItem::action(tr("关闭标签页"), CloseTab),
        ]),
        Menu::new(tr("编辑")).items([
            MenuItem::os_action(tr("撤销"), Undo, gpui::OsAction::Undo),
            MenuItem::os_action(tr("重做"), Redo, gpui::OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(tr("剪切"), Cut, gpui::OsAction::Cut),
            MenuItem::os_action(tr("复制"), Copy, gpui::OsAction::Copy),
            MenuItem::os_action(tr("粘贴"), Paste, gpui::OsAction::Paste),
            MenuItem::os_action(tr("全选"), SelectAll, gpui::OsAction::SelectAll),
        ]),
        Menu::new(tr("查询")).items([
            MenuItem::action(tr("运行查询"), RunQuery),
            MenuItem::action(tr("停止查询"), StopQuery),
            MenuItem::separator(),
            MenuItem::action(tr("格式化 SQL"), FormatSql),
            MenuItem::action(tr("查看执行计划"), ExplainQuery),
            MenuItem::separator(),
            MenuItem::action(tr("查询历史"), OpenQueryHistory),
        ]),
        Menu::new(tr("工具")).items([
            MenuItem::action(tr("结构同步"), OpenSchemaSync),
            MenuItem::action(tr("数据同步"), OpenDataSync),
            MenuItem::action(tr("关系图 (ER)"), OpenErDiagram),
            MenuItem::separator(),
            MenuItem::action(tr("驱动商店"), OpenDriversSettings),
            MenuItem::action(tr("MCP 设置"), OpenMcpSettings),
            MenuItem::action(tr("MCP 调用历史"), OpenMcpHistory),
        ]),
        Menu::new(tr("视图")).items([
            MenuItem::action(tr("切换侧栏"), ToggleSidebar),
            MenuItem::action(tr("切换属性面板"), TogglePropsPanel),
            MenuItem::action(tr("聚焦侧栏搜索"), FocusSidebarSearch),
            MenuItem::separator(),
            MenuItem::action(tr("显示字段类型"), ToggleGridTypes).checked(state.grid_show_types),
            MenuItem::action(tr("显示字段注释"), ToggleGridComments).checked(state.show_comments),
            MenuItem::action(tr("显示空数据库"), ToggleEmptyDatabases)
                .checked(state.show_empty_databases),
            MenuItem::separator(),
            MenuItem::action(tr("放大界面"), ZoomIn),
            MenuItem::action(tr("缩小界面"), ZoomOut),
            MenuItem::action(tr("重置缩放"), ZoomReset),
            MenuItem::separator(),
            MenuItem::action(tr("刷新连接"), RefreshConnections),
        ]),
        Menu::new(tr("窗口")).items([
            MenuItem::action(tr("最小化"), MinimizeWindow),
            MenuItem::action(tr("缩放"), ZoomWindow),
            MenuItem::action(tr("切换全屏"), ToggleFullscreen),
            MenuItem::separator(),
            MenuItem::action(tr("下一个标签页"), NextTab),
            MenuItem::action(tr("上一个标签页"), PrevTab),
            MenuItem::separator(),
            MenuItem::action(tr("前置全部窗口"), BringAllToFront),
        ]),
        Menu::new(tr("帮助")).items([
            MenuItem::action(tr("更新日志…"), OpenChangelog),
            MenuItem::separator(),
            MenuItem::action(tr("打开数据目录"), OpenDataFolder),
            MenuItem::action(tr("打开主题文件夹"), OpenThemesFolder),
            MenuItem::separator(),
            MenuItem::action(tr("GitHub 仓库"), OpenGitHubRepo),
            MenuItem::action(tr("反馈问题"), OpenGitHubIssues),
        ]),
    ]);
}
