//! The keymap editor's model.
//!
//! Every bindable action is listed in [`BINDINGS`] with the shortcut it ships
//! with. The user's changes live in `keymap.json` next to `settings.json`, as
//! a list of the rows that differ from their defaults, so the file stays small
//! and a default that changes in a later build is still picked up.
//!
//! Applying a keymap rebuilds GPUI's binding list: the library's own bindings
//! (inputs, menus, completion) are kept, ours are dropped and re-added from
//! the current rows. That is what lets an edit take effect without a restart
//! and lets a rebound action stop answering to its old key.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{App, KeyBinding, KeyBindingContextPredicate, Keystroke, OperatingSystem};
use serde::{Deserialize, Serialize};

use crate::tr;

/// One row of the keymap: an action, the shortcut it is registered with, and
/// the context predicate that must match for it to fire.
#[derive(Clone, Copy)]
pub(crate) struct BindingSpec {
    /// The stable name the editor shows and `keymap.json` stores.
    pub id: &'static str,
    /// A short name for people, shown beside the action id.
    pub name: &'static str,
    /// One line explaining what the action does, shown in the edit dialog.
    pub description: &'static str,
    pub default_keys: &'static str,
    /// `None` binds globally; `Some("Input")` binds inside the editor context.
    pub default_context: Option<&'static str>,
    pub action: fn() -> Box<dyn gpui_kit::Action>,
}

fn refresh_connections() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::RefreshConnections)
}

fn close_tab() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::CloseTab)
}

fn quit() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::Quit)
}

fn stop_query() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::StopQuery)
}

fn next_tab() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::NextTab)
}

fn prev_tab() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::PrevTab)
}

fn focus_sidebar_search() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::FocusSidebarSearch)
}

fn open_quick_palette() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::OpenQuickPalette)
}

fn new_query() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::NewQuery)
}

fn run_query() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::RunQuery)
}

fn open_settings() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::OpenSettings)
}

fn open_keymap() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::OpenKeymap)
}

fn open_theme() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::OpenThemeSettings)
}

fn confirm_tab() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::ConfirmTab)
}

fn confirm_enter() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::ConfirmEnter)
}

fn suggest_up() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::SuggestUp)
}

fn suggest_down() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::SuggestDown)
}

fn user_admin_edit() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::UserAdminEdit)
}

fn user_admin_create() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::UserAdminCreate)
}

fn user_admin_duplicate() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::UserAdminDuplicate)
}

fn toggle_sidebar() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::ToggleSidebar)
}

fn new_connection() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::NewConnection)
}

fn toggle_props_panel() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::TogglePropsPanel)
}

fn save() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::Save)
}

fn save_sql_file_as() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::SaveSqlFileAs)
}

fn format_sql() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::FormatSql)
}

fn zoom_in() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::ZoomIn)
}

fn zoom_out() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::ZoomOut)
}

fn zoom_reset() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::ZoomReset)
}

fn hide_app() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::HideApp)
}

fn hide_other_apps() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::HideOtherApps)
}

fn minimize_window() -> Box<dyn gpui_kit::Action> {
    Box::new(crate::MinimizeWindow)
}

/// Every binding the editor offers, in the order the window registers them.
pub(crate) const BINDINGS: &[BindingSpec] = &[
    BindingSpec {
        id: "omdb: refresh_connections",
        name: "刷新当前视图",
        description: "刷新当前数据表、表列表与连接树。",
        default_keys: "cmd-r",
        default_context: None,
        action: refresh_connections,
    },
    BindingSpec {
        id: "omdb: close_tab",
        name: "关闭标签页",
        description: "关闭当前标签页。",
        default_keys: "cmd-w",
        default_context: Some("Workspace"),
        action: close_tab,
    },
    BindingSpec {
        id: "omdb: quit",
        name: "退出",
        description: "退出 Omdb。",
        default_keys: "cmd-q",
        default_context: None,
        action: quit,
    },
    BindingSpec {
        id: "omdb: new_query",
        name: "新建查询",
        description: "新建一个查询标签页。",
        default_keys: "cmd-y",
        default_context: None,
        action: new_query,
    },
    BindingSpec {
        id: "omdb: run_query",
        name: "运行查询",
        description: "运行当前查询。",
        default_keys: "cmd-enter",
        default_context: Some("Input"),
        action: run_query,
    },
    BindingSpec {
        id: "omdb: stop_query",
        name: "停止查询",
        description: "停止正在运行的查询。",
        default_keys: "cmd-.",
        default_context: None,
        action: stop_query,
    },
    BindingSpec {
        id: "omdb: next_tab",
        name: "下一个标签页",
        description: "切换到下一个标签页（循环）。",
        default_keys: "ctrl-tab",
        default_context: None,
        action: next_tab,
    },
    BindingSpec {
        id: "omdb: prev_tab",
        name: "上一个标签页",
        description: "切换到上一个标签页（循环）。",
        default_keys: "ctrl-shift-tab",
        default_context: None,
        action: prev_tab,
    },
    BindingSpec {
        id: "omdb: focus_sidebar_search",
        name: "聚焦侧栏搜索",
        description: "展开侧栏并将焦点移到搜索框。",
        default_keys: "alt-cmd-f",
        default_context: None,
        action: focus_sidebar_search,
    },
    BindingSpec {
        id: "omdb: open_quick_palette",
        name: "快速打开",
        description: "跨连接搜索并打开表、数据库、连接或工作区操作。",
        default_keys: "cmd-p",
        default_context: None,
        action: open_quick_palette,
    },
    BindingSpec {
        id: "omdb: open_settings",
        name: "打开设置",
        description: "打开设置窗口。",
        default_keys: "cmd-,",
        default_context: None,
        action: open_settings,
    },
    BindingSpec {
        id: "omdb: open_keymap",
        name: "键位映射",
        description: "打开键位映射标签页。",
        default_keys: "cmd-k cmd-s",
        default_context: None,
        action: open_keymap,
    },
    BindingSpec {
        id: "omdb: open_theme",
        name: "主题选择器",
        description: "打开主题选择器。",
        default_keys: "cmd-k cmd-t",
        default_context: None,
        action: open_theme,
    },
    BindingSpec {
        id: "omdb: accept_completion",
        name: "接受补全",
        description: "接受编辑器中的补全。",
        default_keys: "tab",
        default_context: Some("Input"),
        action: confirm_tab,
    },
    BindingSpec {
        id: "omdb: confirm",
        name: "确认输入",
        description: "确认编辑器中的输入。",
        default_keys: "enter",
        default_context: Some("Input"),
        action: confirm_enter,
    },
    BindingSpec {
        id: "omdb: confirm_secondary",
        name: "确认输入（换行）",
        description: "确认编辑器中的输入（换行键的第二个绑定）。",
        default_keys: "shift-enter",
        default_context: Some("Input"),
        action: confirm_enter,
    },
    BindingSpec {
        id: "omdb: suggest_up",
        name: "上一个补全",
        description: "在补全列表中上移。",
        default_keys: "up",
        default_context: Some("Input"),
        action: suggest_up,
    },
    BindingSpec {
        id: "omdb: suggest_down",
        name: "下一个补全",
        description: "在补全列表中下移。",
        default_keys: "down",
        default_context: Some("Input"),
        action: suggest_down,
    },
    BindingSpec {
        id: "omdb: user_admin_edit",
        name: "编辑用户",
        description: "编辑选中的用户。",
        default_keys: "cmd-d",
        default_context: None,
        action: user_admin_edit,
    },
    BindingSpec {
        id: "omdb: user_admin_create",
        name: "新建用户",
        description: "新建用户。",
        default_keys: "cmd-n",
        default_context: None,
        action: user_admin_create,
    },
    BindingSpec {
        id: "omdb: user_admin_duplicate",
        name: "复制用户",
        description: "复制选中的用户。",
        default_keys: "shift-cmd-d",
        default_context: None,
        action: user_admin_duplicate,
    },
    BindingSpec {
        id: "omdb: toggle_sidebar",
        name: "切换侧栏",
        description: "展开或折叠左侧栏。",
        default_keys: "cmd-b",
        default_context: None,
        action: toggle_sidebar,
    },
    BindingSpec {
        id: "omdb: new_connection",
        name: "新建连接",
        description: "打开新建连接窗口。",
        default_keys: "shift-cmd-n",
        default_context: None,
        action: new_connection,
    },
    BindingSpec {
        id: "omdb: toggle_props_panel",
        name: "切换属性面板",
        description: "展开或折叠右侧属性检查器。",
        default_keys: "alt-cmd-i",
        default_context: None,
        action: toggle_props_panel,
    },
    BindingSpec {
        id: "omdb: save",
        name: "保存",
        description: "保存当前查询 SQL 文件，或提交当前标签页的修改。",
        default_keys: "cmd-s",
        default_context: None,
        action: save,
    },
    BindingSpec {
        id: "omdb: save_sql_file_as",
        name: "另存为 SQL 文件",
        description: "将当前查询另存为新的 SQL 文件。",
        default_keys: "shift-cmd-s",
        default_context: None,
        action: save_sql_file_as,
    },
    BindingSpec {
        id: "omdb: format_sql",
        name: "格式化 SQL",
        description: "格式化当前查询编辑器中的 SQL。",
        default_keys: "shift-cmd-f",
        default_context: None,
        action: format_sql,
    },
    BindingSpec {
        id: "omdb: zoom_in",
        name: "放大界面",
        description: "放大应用界面缩放比例。",
        default_keys: "cmd-=",
        default_context: None,
        action: zoom_in,
    },
    BindingSpec {
        id: "omdb: zoom_out",
        name: "缩小界面",
        description: "缩小应用界面缩放比例。",
        default_keys: "cmd--",
        default_context: None,
        action: zoom_out,
    },
    BindingSpec {
        id: "omdb: zoom_reset",
        name: "重置缩放",
        description: "将界面缩放恢复到 100%。",
        default_keys: "cmd-0",
        default_context: None,
        action: zoom_reset,
    },
    BindingSpec {
        id: "omdb: hide_app",
        name: "隐藏 Omdb",
        description: "隐藏主应用窗口。",
        default_keys: "cmd-h",
        default_context: None,
        action: hide_app,
    },
    BindingSpec {
        id: "omdb: hide_other_apps",
        name: "隐藏其他",
        description: "隐藏除 Omdb 以外的其他应用。",
        default_keys: "alt-cmd-h",
        default_context: None,
        action: hide_other_apps,
    },
    BindingSpec {
        id: "omdb: minimize_window",
        name: "最小化窗口",
        description: "最小化当前窗口。",
        default_keys: "cmd-m",
        default_context: None,
        action: minimize_window,
    },
];

/// One binding as it is now in force: the spec plus the values the editor and
/// the keymap both read.
#[derive(Clone)]
pub(crate) struct Row {
    pub spec: BindingSpec,
    pub keys: String,
    pub context: String,
    pub user: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct SavedBinding {
    id: String,
    keys: String,
    #[serde(default)]
    context: String,
}

#[derive(Default, Serialize, Deserialize)]
struct KeymapFile {
    #[serde(default)]
    bindings: Vec<SavedBinding>,
}

fn path() -> Option<PathBuf> {
    crate::paths::keymap_file()
}

/// The path the editor's "edit as JSON" action opens. Also the file to edit by
/// hand when a key cannot be captured here.
pub(crate) fn file_path() -> Option<PathBuf> {
    path()
}

fn load_file() -> KeymapFile {
    let Some(text) = path().and_then(|path| std::fs::read_to_string(path).ok()) else {
        return KeymapFile::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn write_file(file: &KeymapFile) {
    let Some(path) = path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(file) {
        let _ = std::fs::write(path, text);
    }
}

/// The bindings currently in force, one row per action.
pub(crate) fn rows() -> Vec<Row> {
    let file = load_file();
    BINDINGS
        .iter()
        .map(|spec| {
            let saved = file.bindings.iter().find(|saved| saved.id == spec.id);
            Row {
                spec: *spec,
                keys: saved
                    .map(|saved| saved.keys.clone())
                    .unwrap_or_else(|| spec.default_keys.to_string()),
                context: saved
                    .map(|saved| saved.context.clone())
                    .unwrap_or_else(|| spec.default_context.unwrap_or("").to_string()),
                user: saved.is_some(),
            }
        })
        .collect()
}

/// Record a row's new shortcut and context. Writing the default back removes
/// the override instead of pinning it, so a later build can still change the
/// default for anyone who never touched that row.
pub(crate) fn set_override(id: &str, keys: &str, context: &str) {
    let mut file = load_file();
    file.bindings.retain(|saved| saved.id != id);
    if let Some(spec) = BINDINGS.iter().find(|spec| spec.id == id) {
        let same_keys = keys == spec.default_keys;
        let same_context = context == spec.default_context.unwrap_or("");
        if !(same_keys && same_context) {
            file.bindings.push(SavedBinding {
                id: id.to_string(),
                keys: keys.to_string(),
                context: context.to_string(),
            });
        }
    }
    write_file(&file);
}

/// Drop a row's override, returning it to the shortcut this build ships with.
pub(crate) fn clear_override(id: &str) {
    let mut file = load_file();
    file.bindings.retain(|saved| saved.id != id);
    write_file(&file);
}

/// Check a shortcut the editor is about to save. `Err` carries the message the
/// dialog shows; nothing is written until it passes.
pub(crate) fn validate(
    keys: &str,
    context: &str,
    os: OperatingSystem,
) -> Result<(), String> {
    if keys.trim().is_empty() {
        return Err(tr("至少需要一个按键。").to_string());
    }
    for part in keys.split_whitespace() {
        if Keystroke::parse_with_os(part, os).is_err() {
            return Err(crate::trf("无法识别按键「{key}」。", &[("key", part.to_string())]));
        }
    }
    if !context.trim().is_empty() && KeyBindingContextPredicate::parse(context.trim()).is_err() {
        return Err(tr("上下文写法无法识别。例如 Input 或 Input && mode == full。").to_string());
    }
    Ok(())
}

/// Push the current rows into GPUI's keymap, keeping every binding the
/// component library registered for itself.
pub(crate) fn install(cx: &mut App) {
    let ours: HashSet<&'static str> = BINDINGS
        .iter()
        .map(|spec| (spec.action)().name())
        .collect();
    let existing: Vec<KeyBinding> = cx
        .key_bindings()
        .borrow()
        .bindings()
        .cloned()
        .collect();
    cx.clear_key_bindings();
    cx.bind_keys(
        existing
            .into_iter()
            .filter(|binding| !ours.contains(binding.action().name())),
    );

    let mut effective = Vec::new();
    for row in rows() {
        let keys = row.keys.trim();
        if keys.is_empty() {
            continue;
        }
        let context = row.context.trim();
        let predicate = if context.is_empty() {
            None
        } else {
            match KeyBindingContextPredicate::parse(context) {
                Ok(predicate) => Some(Rc::new(predicate)),
                // A context saved by hand that no longer parses leaves this one
                // action unbound rather than guessing at what was meant.
                Err(_) => continue,
            }
        };
        match KeyBinding::load(keys, (row.spec.action)(), predicate, false, None, cx) {
            Ok(binding) => effective.push(binding),
            Err(error) => {
                if std::env::var_os("OMDB_KEYMAP_TRACE").is_some() {
                    eprintln!("keymap: cannot bind {} = {keys}: {error}", row.spec.id);
                }
            }
        }
    }
    let rebound = effective.len();
    cx.bind_keys(effective);
    if std::env::var_os("OMDB_KEYMAP_TRACE").is_some() {
        // One line, on request, so a binding that "did nothing" can be
        // answered by reading a log instead of guessing which layer dropped it.
        eprintln!("keymap: rebound {rebound} app bindings");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_has_a_unique_id_and_parses() {
        let mut ids = HashSet::new();
        for spec in BINDINGS {
            assert!(ids.insert(spec.id), "duplicate id {}", spec.id);
            assert!(
                validate(spec.default_keys, spec.default_context.unwrap_or(""), OperatingSystem::Mac)
                    .is_ok(),
                "{} has an invalid default",
                spec.id
            );
        }
    }

    #[test]
    fn a_chord_is_validated_keystroke_by_keystroke() {
        assert!(validate("cmd-k cmd-s", "", OperatingSystem::Mac).is_ok());
        assert!(validate("cmd-k", "", OperatingSystem::Mac).is_ok());
        assert!(validate("", "", OperatingSystem::Mac).is_err());
    }

    #[test]
    fn default_bindings_are_unique_within_each_context() {
        let mut seen = HashSet::new();
        for spec in BINDINGS {
            let context = spec.default_context.unwrap_or("");
            let keys = spec
                .default_keys
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert!(
                seen.insert((context.to_string(), keys.clone())),
                "duplicate default binding {keys:?} in context {context:?} ({})",
                spec.id
            );
        }
    }

    #[test]
    fn cmd_p_quick_open_binding_is_unique() {
        let matches: Vec<&BindingSpec> = BINDINGS
            .iter()
            .filter(|spec| spec.default_keys.split_whitespace().next() == Some("cmd-p"))
            .collect();
        assert_eq!(matches.len(), 1, "cmd-p must bind exactly one action");
        let spec = matches[0];
        assert_eq!(spec.id, "omdb: open_quick_palette");
        assert_eq!(spec.default_keys, "cmd-p");
        assert!(
            spec.default_context.is_none(),
            "the palette shortcut must work from the whole workspace"
        );
        // No other default shortcut shares the cmd-p chord.
        for other in BINDINGS {
            if other.id == spec.id {
                continue;
            }
            assert_ne!(
                other.default_keys.split_whitespace().next(),
                Some("cmd-p"),
                "{} collides with cmd-p",
                other.id
            );
        }
    }

    #[test]
    fn an_unknown_context_is_rejected() {
        assert!(validate("cmd-k", "Input", OperatingSystem::Mac).is_ok());
        assert!(validate("cmd-k", "Input && mode == full", OperatingSystem::Mac).is_ok());
        assert!(validate("cmd-k", "Input &&", OperatingSystem::Mac).is_err());
    }
}
