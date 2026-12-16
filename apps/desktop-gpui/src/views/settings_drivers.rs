//! Settings → Driver store.
//!
//! Lists the managed Agent drivers published by the update registry, the
//! installed JDBC plugin, and imported JDBC jars. Network and disk work runs
//! on the background executor; the page only renders and applies results.

use gpui_kit::component::{
    label::Label,
    setting::{SettingGroup, SettingItem, SettingPage},
    spinner::Spinner,
    Disableable,
};
use gpui_kit::WeakEntity;

use super::settings::{row, SettingsView, SETTING_CONTROL_SIZE};
use crate::*;

pub(super) struct DriverStoreState {
    pub(super) agents: Vec<omdb_core::agent_manager::AgentDriverInfo>,
    pub(super) jdbc: Vec<omdb_core::jdbc::JdbcDriverInfo>,
    pub(super) plugin: Option<omdb_core::jdbc::JdbcPluginStatus>,
    pub(super) error: Option<String>,
    pub(super) message: Option<String>,
    pub(super) loading: bool,
    pub(super) loaded: bool,
    pub(super) busy: Option<String>,
    pub(super) maven: Entity<InputState>,
}

impl DriverStoreState {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let maven = cx.new(|cx| {
            InputState::new(window, cx).placeholder("org.example:artifact:1.0.0")
        });
        Self {
            agents: Vec::new(),
            jdbc: Vec::new(),
            plugin: None,
            error: None,
            message: None,
            loading: false,
            loaded: false,
            busy: None,
            maven,
        }
    }

    pub(super) fn reload(&mut self, cx: &mut Context<SettingsView>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.error = None;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::driver_store_snapshot() });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |view, cx| {
                view.drivers.loading = false;
                view.drivers.loaded = true;
                match result {
                    Ok(snapshot) => {
                        view.drivers.agents = snapshot.agents;
                        view.drivers.jdbc = snapshot.jdbc;
                        view.drivers.plugin = snapshot.plugin;
                        view.drivers.error = snapshot.error;
                    }
                    Err(error) => view.drivers.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn begin(&mut self, label: String, cx: &mut Context<SettingsView>) -> bool {
        if self.busy.is_some() {
            return false;
        }
        self.busy = Some(label);
        self.error = None;
        self.message = None;
        cx.notify();
        true
    }

    fn finish(
        &mut self,
        result: Result<String, String>,
        cx: &mut Context<SettingsView>,
    ) {
        self.busy = None;
        match result {
            Ok(message) => {
                self.message = Some(message);
                self.loaded = false;
                self.reload(cx);
            }
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn install_agent(
        &mut self,
        key: String,
        label: String,
        cx: &mut Context<SettingsView>,
    ) {
        if !self.begin(trf("正在安装 {}", &[("", label)]), cx) {
            return;
        }
        let task_key = key.clone();
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::install_agent_driver(task_key) });
        cx.spawn(async move |weak, cx| {
            let result = task.await.map(|_| tr("驱动已安装").to_string());
            let _ = weak.update(cx, |view, cx| view.drivers.finish(result, cx));
        })
        .detach();
    }

    pub(super) fn uninstall_agent(
        &mut self,
        key: String,
        label: String,
        cx: &mut Context<SettingsView>,
    ) {
        if !self.begin(trf("正在卸载 {}", &[("", label)]), cx) {
            return;
        }
        let task_key = key.clone();
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::uninstall_agent_driver(task_key) });
        cx.spawn(async move |weak, cx| {
            let result = task.await.map(|_| tr("驱动已卸载").to_string());
            let _ = weak.update(cx, |view, cx| view.drivers.finish(result, cx));
        })
        .detach();
    }

    pub(super) fn install_maven(&mut self, cx: &mut Context<SettingsView>) {
        let coordinate = self.maven.read(cx).value().trim().to_string();
        if coordinate.is_empty() {
            self.error = Some(tr("请输入 Maven 坐标").to_string());
            cx.notify();
            return;
        }
        if !self.begin(
            trf("正在安装 {}", &[("", coordinate.clone())]),
            cx,
        ) {
            return;
        }
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::install_jdbc_maven(coordinate) });
        cx.spawn(async move |weak, cx| {
            let result = task.await.map(|drivers| {
                trf(
                    "已安装 {} 个 Maven JDBC 驱动",
                    &[("", drivers.len().to_string())],
                )
            });
            let _ = weak.update(cx, |view, cx| view.drivers.finish(result, cx));
        })
        .detach();
    }

    pub(super) fn install_jdbc_plugin(&mut self, cx: &mut Context<SettingsView>) {
        if !self.begin(tr("正在安装 JDBC 插件…").to_string(), cx) {
            return;
        }
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::install_jdbc_plugin() });
        cx.spawn(async move |weak, cx| {
            let result = task.await.map(|_| tr("JDBC 插件已安装").to_string());
            let _ = weak.update(cx, |view, cx| view.drivers.finish(result, cx));
        })
        .detach();
    }

    pub(super) fn import_jdbc(
        &mut self,
        paths: Vec<String>,
        cx: &mut Context<SettingsView>,
    ) {
        if paths.is_empty() {
            return;
        }
        if !self.begin(tr("正在导入 JDBC 驱动…").to_string(), cx) {
            return;
        }
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::import_jdbc_drivers(paths) });
        cx.spawn(async move |weak, cx| {
            let result = task.await.map(|drivers| {
                trf(
                    "已导入 {} 个 JDBC 驱动",
                    &[("", drivers.len().to_string())],
                )
            });
            let _ = weak.update(cx, |view, cx| view.drivers.finish(result, cx));
        })
        .detach();
    }

    pub(super) fn delete_jdbc(
        &mut self,
        path: String,
        bundle_id: Option<String>,
        cx: &mut Context<SettingsView>,
    ) {
        if !self.begin(tr("正在删除 JDBC 驱动…").to_string(), cx) {
            return;
        }
        let task = cx
            .background_executor()
            .spawn(async move { crate::backend::delete_jdbc_driver(path, bundle_id) });
        cx.spawn(async move |weak, cx| {
            let result = task.await.map(|_| tr("JDBC 驱动已删除").to_string());
            let _ = weak.update(cx, |view, cx| view.drivers.finish(result, cx));
        })
        .detach();
    }
}

impl SettingsView {
    pub(super) fn pick_jdbc_drivers(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drivers.busy.is_some() {
            return;
        }
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr("选择 JDBC 驱动 JAR").into()),
        });
        cx.spawn_in(window, async move |weak, cx| {
            let paths = match receiver.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(_) | Err(_) => return,
            };
            let paths: Vec<String> = paths
                .into_iter()
                .map(|path| path.to_string_lossy().to_string())
                .collect();
            let _ = weak.update(cx, |view, cx| {
                view.drivers.import_jdbc(paths, cx);
            });
        })
        .detach();
    }

    pub(super) fn driver_store_page(
        &self,
        view: WeakEntity<SettingsView>,
    ) -> SettingPage {
        let mut agent_group = SettingGroup::new().title(tr("Agent 驱动"));
        if self.drivers.agents.is_empty() {
            let loading = self.drivers.loading;
            agent_group = agent_group.item(SettingItem::render(move |_options, _window, cx| {
                let colors = cx.theme().colors;
                row(
                    tr("Agent 驱动"),
                    if loading {
                        tr("正在读取驱动列表…")
                    } else {
                        tr("尚未读取到可用驱动，点击“刷新”重试。")
                    },
                    Label::new("")
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .into_any_element(),
                    cx,
                )
            }));
        }
        for agent in &self.drivers.agents {
            let weak = view.clone();
            let key = agent.db_type.clone();
            let label = agent.label.clone();
            let installed = agent.installed;
            let update = agent.update_available;
            let installed_version = agent.installed_version.clone();
            let version = agent.version.clone();
            let size = agent.size;
            let requires_java = agent.requires_java_runtime;
            let jre_installed = agent.jre_installed;
            let id = format!("driver-agent-{}", agent.db_type);
            let keyword_key = key.clone();
            let keyword_label = label.clone();
            agent_group = agent_group.item(
                SettingItem::render(move |_options, _window, cx| {
                    let colors = cx.theme().colors;
                    let busy = weak
                        .upgrade()
                        .is_some_and(|view| view.read(cx).drivers.busy.is_some());
                    let description = if installed {
                        let current = installed_version.clone().unwrap_or_default();
                        if update {
                            trf(
                                "已安装 {}，可更新到 {}",
                                &[("", current), ("", version.clone())],
                            )
                        } else {
                            trf("已安装 {}", &[("", current)])
                        }
                    } else if version.is_empty() {
                        tr("未安装").to_string()
                    } else {
                        trf("可安装 {}", &[("", version.clone())])
                    };
                    let mut actions = h_flex().gap_2().items_center();
                    if busy {
                        actions = actions.child(
                            Spinner::new()
                                .with_size(gpui_kit::component::Size::Small)
                                .color(colors.muted_foreground),
                        );
                    }
                    let install_weak = weak.clone();
                    let install_key = key.clone();
                    let install_label = label.clone();
                    actions = actions.child(
                        Button::new(format!("{}-install", id))
                            .with_size(gpui_kit::component::Size::Small)
                            .primary()
                            .label(if installed {
                                if update {
                                    tr("更新")
                                } else {
                                    tr("重新安装")
                                }
                            } else {
                                tr("安装")
                            })
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                let _ = install_weak.update(cx, |view, cx| {
                                    view.drivers.install_agent(
                                        install_key.clone(),
                                        install_label.clone(),
                                        cx,
                                    );
                                });
                            }),
                    );
                    if installed {
                        let remove_weak = weak.clone();
                        let remove_key = key.clone();
                        let remove_label = label.clone();
                        actions = actions.child(
                            Button::new(format!("{}-remove", id))
                                .with_size(gpui_kit::component::Size::Small)
                                .secondary()
                                .label(tr("卸载"))
                                .disabled(busy)
                                .on_click(move |_, _, cx| {
                                    let _ = remove_weak.update(cx, |view, cx| {
                                        view.drivers.uninstall_agent(
                                            remove_key.clone(),
                                            remove_label.clone(),
                                            cx,
                                        );
                                    });
                                }),
                        );
                    }
                    let size_text = if size > 0 {
                        format!(" · {}", human_size(size))
                    } else {
                        String::new()
                    };
                    let runtime = if requires_java {
                        if jre_installed {
                            tr(" · Java 运行时已安装").to_string()
                        } else {
                            tr(" · 需要 Java 运行时").to_string()
                        }
                    } else {
                        String::new()
                    };
                    row(
                        label.clone(),
                        format!("{description}{size_text}{runtime}"),
                        actions.into_any_element(),
                        cx,
                    )
                })
                .keywords([keyword_key, keyword_label, "driver".to_string()]),
            );
        }

        let mut jdbc_group = SettingGroup::new().title(tr("JDBC 驱动"));
        let plugin = self.drivers.plugin.clone();
        let plugin_weak = view.clone();
        jdbc_group = jdbc_group.item(
            SettingItem::render(move |_options, _window, cx| {
                let busy = plugin_weak
                    .upgrade()
                    .is_some_and(|view| view.read(cx).drivers.busy.is_some());
                let (status, action) = match plugin.as_ref() {
                    Some(status) if status.installed => (
                        match (status.version.as_deref(), status.latest_version.as_deref()) {
                            (Some(version), Some(latest)) if status.update_available => trf(
                                "JDBC 插件 {}，可更新到 {}",
                                &[("", version.to_string()), ("", latest.to_string())],
                            ),
                            (Some(version), _) => trf("JDBC 插件 {}", &[("", version.to_string())]),
                            _ => tr("JDBC 插件已安装").to_string(),
                        },
                        tr("更新"),
                    ),
                    _ => (tr("JDBC 插件未安装").to_string(), tr("安装")),
                };
                let weak = plugin_weak.clone();
                row(
                    tr("JDBC 插件"),
                    format!("{} · {}", status, plugin.as_ref().map(|plugin| plugin.path.clone()).unwrap_or_default()),
                    Button::new("driver-jdbc-plugin")
                        .with_size(gpui_kit::component::Size::Small)
                        .primary()
                        .label(action)
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                view.drivers.install_jdbc_plugin(cx)
                            });
                        })
                        .into_any_element(),
                    cx,
                )
                .when(busy, |this| this)
                .into_any_element()
            })
            .keywords(["jdbc", "plugin", "驱动", "插件"]),
        );
        let maven_weak = view.clone();
        jdbc_group = jdbc_group.item(
            SettingItem::render(move |_options, _window, cx| {
                let Some(view) = maven_weak.upgrade() else {
                    return div().into_any_element();
                };
                let view = view.read(cx);
                let busy = view.drivers.busy.is_some();
                let input = Input::new(&view.drivers.maven)
                    .with_size(SETTING_CONTROL_SIZE)
                    .w_full();
                let weak = maven_weak.clone();
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(Label::new(tr("从 Maven 安装")).text_sm())
                    .child(
                        Label::new(tr("输入 group:artifact:version，例如 com.mysql:mysql-connector-j:8.4.0。"))
                            .text_xs()
                            .text_color(cx.theme().colors.muted_foreground),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(div().flex_1().min_w_0().child(input))
                            .child(
                                Button::new("driver-jdbc-maven-install")
                                    .with_size(gpui_kit::component::Size::Small)
                                    .primary()
                                    .label(tr("安装"))
                                    .disabled(busy)
                                    .on_click(move |_, _, cx| {
                                        let _ = weak.update(cx, |view, cx| {
                                            view.drivers.install_maven(cx)
                                        });
                                    }),
                            ),
                    )
                    .into_any_element()
            })
            .keywords(["maven", "jdbc", "驱动", "安装"]),
        );
        let import_weak = view.clone();
        jdbc_group = jdbc_group.item(
            SettingItem::render(move |_options, _window, cx| {
                let busy = import_weak
                    .upgrade()
                    .is_some_and(|view| view.read(cx).drivers.busy.is_some());
                let weak = import_weak.clone();
                row(
                    tr("导入 JDBC 驱动"),
                    tr("选择一个或多个 JAR；多个 JAR 会作为一个本地驱动包安装。"),
                    Button::new("driver-jdbc-import")
                        .with_size(gpui_kit::component::Size::Small)
                        .secondary()
                        .label(tr("选择 JAR…"))
                        .disabled(busy)
                        .on_click(move |_, window, cx| {
                            let _ = weak.update(cx, |view, cx| {
                                view.pick_jdbc_drivers(window, cx)
                            });
                        })
                        .into_any_element(),
                    cx,
                )
                .into_any_element()
            })
            .keywords(["jdbc", "import", "jar", "驱动", "导入"]),
        );
        if self.drivers.jdbc.is_empty() {
            jdbc_group = jdbc_group.item(SettingItem::render(|_options, _window, cx| {
                let colors = cx.theme().colors;
                row(
                    tr("JDBC 驱动"),
                    tr("尚未导入 JDBC 驱动。"),
                    Label::new("")
                        .text_sm()
                        .text_color(colors.muted_foreground)
                        .into_any_element(),
                    cx,
                )
            }));
        }
        for driver in &self.drivers.jdbc {
            let weak = view.clone();
            let name = driver.name.clone();
            let path = driver.path.clone();
            let bundle_id = driver.bundle_id.clone();
            let size = driver.size;
            let id = format!("driver-jdbc-{}", name);
            let keyword_name = name.clone();
            let keyword_path = path.clone();
            jdbc_group = jdbc_group.item(
                SettingItem::render(move |_options, _window, cx| {
                    let busy = weak
                        .upgrade()
                        .is_some_and(|view| view.read(cx).drivers.busy.is_some());
                    let weak = weak.clone();
                    let path = path.clone();
                    let bundle_id = bundle_id.clone();
                    row(
                        name.clone(),
                        format!("{} · {}", path, human_size(size)),
                        Button::new(format!("{}-delete", id))
                            .with_size(gpui_kit::component::Size::Small)
                            .secondary()
                            .label(tr("删除"))
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                let bundle_id = bundle_id.clone();
                                let _ = weak.update(cx, |view, cx| {
                                    view.drivers.delete_jdbc(
                                        path.clone(),
                                        bundle_id.clone(),
                                        cx,
                                    )
                                });
                            })
                            .into_any_element(),
                        cx,
                    )
                    .into_any_element()
                })
                .keywords([keyword_name, keyword_path, "jdbc".to_string()]),
            );
        }

        let mut actions = SettingGroup::new().title(tr("操作"));
        let refresh_weak = view.clone();
        actions = actions.item(SettingItem::render(move |_options, _window, cx| {
            let busy = refresh_weak
                .upgrade()
                .is_some_and(|view| view.read(cx).drivers.loading || view.read(cx).drivers.busy.is_some());
            let weak = refresh_weak.clone();
            row(
                tr("刷新驱动列表"),
                tr("重新读取 Agent 驱动、JDBC 插件和已导入的 JAR。"),
                Button::new("driver-refresh")
                    .with_size(gpui_kit::component::Size::Small)
                    .secondary()
                    .label(tr("刷新"))
                    .disabled(busy)
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.drivers.loaded = false;
                            view.drivers.reload(cx)
                        });
                    })
                    .into_any_element(),
                cx,
            )
            .into_any_element()
        }));

        let mut page = SettingPage::new(tr("驱动商店"))
            .description(tr("安装 Agent 驱动、JDBC 插件和本地 JDBC JAR。"))
            .group(agent_group)
            .group(jdbc_group)
            .group(actions);
        if let Some(error) = self.drivers.error.as_ref() {
            page = page.group(
                SettingGroup::new().title(tr("错误")).item(SettingItem::render({
                    let error = error.clone();
                    move |_options, _window, cx| {
                        let colors = cx.theme().colors;
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(colors.danger)
                            .child(error.clone())
                            .into_any_element()
                    }
                })),
            );
        }
        if let Some(message) = self.drivers.message.as_ref() {
            page = page.group(
                SettingGroup::new().title(tr("状态")).item(SettingItem::render({
                    let message = message.clone();
                    move |_options, _window, cx| {
                        let colors = cx.theme().colors;
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(colors.success)
                            .child(message.clone())
                            .into_any_element()
                    }
                })),
            );
        }
        page
    }
}

fn human_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let bytes = bytes as f64;
    if bytes >= GIB {
        format!("{:.1} GiB", bytes / GIB)
    } else if bytes >= MIB {
        format!("{:.1} MiB", bytes / MIB)
    } else if bytes >= KIB {
        format!("{:.1} KiB", bytes / KIB)
    } else {
        format!("{} B", bytes as u64)
    }
}
