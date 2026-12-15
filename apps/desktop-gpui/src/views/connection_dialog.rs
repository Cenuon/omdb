use super::common::*;
use crate::*;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::form::Field;
use gpui_kit::component::label::Label;
use gpui_kit::component::sidebar::{SidebarItem as _, SidebarMenu, SidebarMenuItem};
use gpui_kit::component::tab::{Tab as FormTab, TabBar};
use gpui_kit::component::Disableable;

pub(crate) struct ConnectionWindowParts {
    pub sidebar: gpui_kit::AnyElement,
    pub header: gpui_kit::AnyElement,
    pub body: gpui_kit::AnyElement,
    pub footer: gpui_kit::AnyElement,
}

pub(crate) struct ConnectionFormDialogView {
    main: Entity<Omdb>,
    _observed: gpui_kit::Subscription,
}

impl ConnectionFormDialogView {
    fn new(main: Entity<Omdb>, cx: &mut Context<Self>) -> Self {
        let _observed = cx.observe(&main, |_, _, cx| cx.notify());
        Self { main, _observed }
    }
}

impl Render for ConnectionFormDialogView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let parts = self
            .main
            .update(cx, |main, cx| main.connection_form_dialog_parts(cx));
        let Some((body, footer)) = parts else {
            return v_flex().size_full().into_any_element();
        };
        let title = if self
            .main
            .read(cx)
            .connection_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.editing_config.is_some())
        {
            tr("编辑连接")
        } else {
            tr("新建连接")
        };
        v_flex()
            .w_full()
            .h(px(600.))
            .child(
                h_flex()
                    .w_full()
                    .flex_none()
                    .items_center()
                    .px_4()
                    .pb_2()
                    .child(
                        Label::new(title)
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(body)
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .px_2()
                    .py_2()
                    .border_t_1()
                    .border_color(colors.border)
                    .child(footer),
            )
            .into_any_element()
    }
}

pub(crate) struct ProductionDatabasePickerView {
    main: Entity<Omdb>,
    _observed: gpui_kit::Subscription,
}

impl ProductionDatabasePickerView {
    pub(crate) fn new(main: Entity<Omdb>, cx: &mut Context<Self>) -> Self {
        let _observed = cx.observe(&main, |_, _, cx| cx.notify());
        Self { main, _observed }
    }
}

impl Render for ProductionDatabasePickerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parts = self
            .main
            .update(cx, |main, cx| main.production_database_picker_parts(cx));
        let Some((body, footer)) = parts else {
            return v_flex().size_full().into_any_element();
        };
        v_flex()
            .w_full()
            .h(px(440.))
            .child(
                h_flex()
                    .w_full()
                    .flex_none()
                    .px_4()
                    .pb_2()
                    .child(
                        Label::new(tr("选择生产数据库"))
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(body)
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .px_2()
                    .py_2()
                    .border_t_1()
                    .border_color(cx.theme().colors.border)
                    .child(footer),
            )
            .into_any_element()
    }
}

impl Omdb {
    fn production_database_picker_parts(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<(gpui_kit::AnyElement, gpui_kit::AnyElement)> {
        let picker = self.production_database_picker.as_ref()?;
        let colors = cx.theme().colors;
        let muted = colors.muted_foreground;
        let keyword = picker.search.read(cx).value().trim().to_lowercase();
        let names: Vec<&String> = picker
            .databases
            .iter()
            .filter(|name| keyword.is_empty() || name.to_lowercase().contains(&keyword))
            .collect();
        let mut list = v_flex().w_full().gap_1();
        if picker.loading {
            list = list.child(
                Label::new(tr("正在读取数据库列表…"))
                    .text_sm()
                    .text_color(muted),
            );
        } else if let Some(error) = picker.error.as_ref() {
            list = list.child(Alert::error("production-databases-error", error.clone()));
        } else if names.is_empty() {
            list = list.child(
                Label::new(tr("没有匹配的数据库"))
                    .text_sm()
                    .text_color(muted),
            );
        } else {
            for (index, name) in names.iter().enumerate() {
                let selected = picker.selected.contains(*name);
                let weak = cx.entity().downgrade();
                let name = (*name).clone();
                let toggle_name = name.clone();
                list = list.child(
                    Checkbox::new(format!("production-database-{index}"))
                        .with_size(gpui_kit::component::Size::Small)
                        .checked(selected)
                        .label(name)
                        .on_click(move |checked, _, cx| {
                            let checked = *checked;
                            let _ = weak.update(cx, |this, cx| {
                                this.toggle_production_database(&toggle_name, checked, cx)
                            });
                        }),
                );
            }
        }
        let body = v_flex()
            .w_full()
            .h_full()
            .gap_2()
            .px_4()
            .py_3()
            .child(
                Input::new(&picker.search)
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .w_full(),
            )
            .child(
                div()
                    .id("production-databases-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(list),
            )
            .into_any_element();
        let all = cx.entity().downgrade();
        let none = cx.entity().downgrade();
        let cancel = cx.entity().downgrade();
        let confirm = cx.entity().downgrade();
        let footer = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("production-databases-all")
                            .ghost()
                            .with_size(gpui_kit::component::Size::Small)
                            .label(tr("全选"))
                            .on_click(move |_, _, cx| {
                                let _ = all.update(cx, |this, cx| {
                                    this.set_all_production_databases(true, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new("production-databases-none")
                            .ghost()
                            .with_size(gpui_kit::component::Size::Small)
                            .label(tr("清空"))
                            .on_click(move |_, _, cx| {
                                let _ = none.update(cx, |this, cx| {
                                    this.set_all_production_databases(false, cx)
                                });
                            }),
                    ),
            )
            .child(
                DialogFooter::new()
                    .child(
                        Button::new("production-databases-cancel")
                            .ghost()
                            .small()
                            .label(tr("取消"))
                            .on_click(move |_, window, cx| {
                                let _ = cancel.update(cx, |this, cx| {
                                    this.cancel_production_database_picker(window, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new("production-databases-confirm")
                            .primary()
                            .borderless()
                            .small()
                            .label(tr("确定"))
                            .on_click(move |_, window, cx| {
                                let _ = confirm.update(cx, |this, cx| {
                                    this.confirm_production_database_picker(window, cx)
                                });
                            }),
                    ),
            )
            .into_any_element();
        Some((body, footer))
    }

    fn connection_form_dialog_parts(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<(gpui_kit::AnyElement, gpui_kit::AnyElement)> {
        let dialog = self.connection_dialog.as_ref()?;
        let colors = cx.theme().colors;
        let (_, body, footer) = self.connection_form(dialog, colors, cx);
        Some((body, footer))
    }

    pub(crate) fn open_connection_form_dialog(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let main = cx.entity();
        // The dialog builder runs again whenever the dialog layer is rebuilt.
        // The view entity must be created once here, or every rebuild replaces
        // it and press/release land on different elements, which swallows
        // clicks on the tabs and footer buttons.
        let view = cx.new(|cx| ConnectionFormDialogView::new(main, cx));
        let main_window = self.main_window;
        let picker = self.connection_window.take();
        cx.defer(move |cx| {
            if let Some(picker) = picker {
                let _ = picker.update(cx, |_, window, _| window.remove_window());
            }
            if let Some(main_window) = main_window {
                let view = view.clone();
                let _ = main_window.update(cx, |_, window, cx| {
                    window.activate_window();
                    window.open_dialog(cx, move |dialog, _window, _cx| {
                        dialog
                            .w(px(560.))
                            .pl(px(0.))
                            .pr(px(0.))
                            .pb(px(0.))
                            .overlay_closable(false)
                            .close_button(false)
                            .child(view.clone())
                    });
                });
            }
        });
    }

    /// The connection window is only the database-type picker. The form is
    /// always hosted by the dialog on the main window, so the window never
    /// renders a second copy of it.
    pub(crate) fn connection_dialog_parts(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<ConnectionWindowParts> {
        let dialog = self.connection_dialog.as_ref()?;
        let colors = cx.theme().colors;
        let sidebar = self.connection_sidebar(dialog, colors, window, cx);
        let (header, body, footer) = self.connection_type_picker(dialog, colors, cx);
        Some(ConnectionWindowParts {
            sidebar,
            header,
            body,
            footer,
        })
    }

    fn connection_sidebar(
        &self,
        dialog: &NewConnectionDialog,
        colors: gpui_kit::component::ThemeColor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let keyword = dialog.search.read(cx).value().trim().to_lowercase();
        let menu = SidebarMenu::new().children(DATABASE_CATEGORIES.iter().map(|&category| {
            let active = keyword.is_empty() && dialog.category == category;
            SidebarMenuItem::new(category.label())
                .active(active)
                .accessibility_label(category.label())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_connection_category(category, window, cx)
                }))
        }));

        let search_header = h_flex()
            .w_full()
            .h_9()
            .flex_none()
            .items_center()
            .gap_2()
            .px_3()
            .border_b_1()
            .border_color(colors.border)
            .child(
                Icon::new(AssetIcon::Search)
                    .with_size(px(16.))
                    .text_color(colors.muted_foreground),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&dialog.search)
                        .appearance(false)
                        .bordered(false)
                        .text_sm()
                        .cleanable(false),
                ),
            )
            .child(Self::search_action(
                cx,
                "connection-search-clear",
                tr("清除筛选"),
                Icon::new(AssetIcon::X).text_color(colors.muted_foreground),
                cx.listener(move |this, _, window, cx| {
                    if let Some(dialog) = this.connection_dialog.as_mut() {
                        dialog
                            .search
                            .update(cx, |state, cx| state.set_value("", window, cx));
                    }
                    cx.notify();
                }),
            ));
        let sidebar_header = v_flex()
            .w_full()
            .child(
                div()
                    .w_full()
                    .h(px(ui::tokens::TITLEBAR_HEIGHT))
                    .flex_none()
                    .border_b_1()
                    .border_color(colors.border),
            )
            .child(search_header);
        v_flex()
            .w_full()
            .h_full()
            .bg(colors.sidebar)
            .child(sidebar_header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px_2()
                    .pt_2()
                    .child(menu.render("connection-menu", window, cx)),
            )
            .into_any_element()
    }

    fn connection_type_picker(
        &self,
        dialog: &NewConnectionDialog,
        colors: gpui_kit::component::ThemeColor,
        cx: &mut Context<Self>,
    ) -> (
        gpui_kit::AnyElement,
        gpui_kit::AnyElement,
        gpui_kit::AnyElement,
    ) {
        let muted = colors.muted_foreground;
        let keyword = dialog.search.read(cx).value().trim().to_lowercase();
        let visible: Vec<DatabaseTypeSpec> = DATABASE_TYPES
            .iter()
            .copied()
            .filter(|spec| {
                if keyword.is_empty() {
                    spec.category == dialog.category
                } else {
                    spec.label.to_lowercase().contains(&keyword)
                        || spec.key.to_lowercase().contains(&keyword)
                }
            })
            .collect();

        let mut grid = v_flex()
            .w_full()
            .gap_3()
            .grid()
            .grid_cols(4);
        if visible.is_empty() {
            grid = grid.child(
                div()
                    .py_6()
                    .w_full()
                    .text_center()
                    .text_sm()
                    .text_color(muted)
                    .child(tr("没有匹配的数据库类型")),
            );
        }
        for spec in visible {
            let selected = dialog.selected.key == spec.key;
            grid = grid.child(
                Button::new(format!("connection-type-{}", spec.key))
                    .outline()
                    .with_size(gpui_kit::component::Size::Small)
                    .selected(selected)
                    .w_full()
                    .h(gpui_kit::rems(4.25))
                    .rounded(cx.theme().radius)
                    .border_color(if selected {
                        colors.accent
                    } else {
                        colors.border
                    })
                    .bg(if selected {
                        colors.secondary
                    } else {
                        colors.background
                    })
                    .accessibility_label(spec.label)
                    .child(
                        v_flex()
                            .w_full()
                            .items_center()
                            .justify_center()
                            .gap_1()
                            .child(connection_icon(spec.icon, true, colors.muted_foreground).with_size(px(20.)))
                            .child(
                                Label::new(spec.label)
                                    .text_sm()
                                    .text_center()
                                    .whitespace_normal(),
                            ),
                    )
                    .on_click(cx.listener(
                        move |this, event: &gpui_kit::ClickEvent, window, cx| {
                            this.select_connection_type(spec.key, window, cx);
                            if event.click_count() >= 2 {
                                this.show_connection_form(window, cx);
                            }
                        },
                    )),
            );
        }

        let driver_app = cx.entity().downgrade();
        let settings_window = self.settings_window;
        let picker_actions = h_flex()
            .w_full()
            .h(px(ui::tokens::TITLEBAR_HEIGHT))
            .flex_none()
            .justify_end()
            .items_center()
            .px_3()
            .border_b_1()
            .border_color(colors.border)
            .child(
                Button::new("connection-picker-driver-store")
                    .ghost()
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .label(tr("驱动商店"))
                    .on_click(move |_, window, cx| {
                        crate::views::settings::open_settings(
                            cx,
                            driver_app.clone(),
                            window.window_handle().window_id(),
                            settings_window,
                            crate::views::settings::PAGE_DRIVERS,
                        );
                    }),
            );
        let header = v_flex()
            .w_full()
            .child(picker_actions)
            .child(content_header(
                tr("选择数据库类型"),
                Label::new(if dialog.editing_config.is_some() {
                    tr("可以保留当前类型，也可以更换数据库类型。")
                } else {
                    tr("双击数据库类型或点击「下一步」继续。")
                })
                .text_xs()
                .text_color(muted)
                .into_any_element(),
                colors,
            ))
            .into_any_element();
        let body = div()
            .id("connection-type-grid")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .child(div().px_4().py_3().child(grid))
            .into_any_element();

        let selected_label = dialog.selected.label;
        let cancel = cx.entity().downgrade();
        let next = cx.entity().downgrade();
        let footer = h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .child(
                Label::new(trf("已选择：{}", &[("", selected_label.to_string())]))
                    .text_sm()
                    .text_color(muted),
            )
            .child(
                DialogFooter::new()
                    .child(
                        Button::new("connection-picker-cancel")
                            .ghost()
                            .small()
                            .label(tr("取消"))
                            .on_click(move |_, window, cx| {
                                let _ = cancel.update(cx, |this, cx| {
                                    this.request_close_connection_dialog(window, cx);
                                });
                            }),
                    )
                    .child(
                        Button::new("connection-picker-next")
                            .primary()
                            .borderless()
                            .small()
                            .label(tr("下一步"))
                            .on_click(move |_, window, cx| {
                                let _ = next
                                    .update(cx, |this, cx| this.show_connection_form(window, cx));
                            }),
                    ),
            )
            .into_any_element();
        (header, body, footer)
    }

    fn connection_form(
        &self,
        dialog: &NewConnectionDialog,
        colors: gpui_kit::component::ThemeColor,
        cx: &mut Context<Self>,
    ) -> (
        gpui_kit::AnyElement,
        gpui_kit::AnyElement,
        gpui_kit::AnyElement,
    ) {
        let muted = colors.muted_foreground;
        let selected = dialog.selected;
        let schema = connection_form::schema_for(selected);
        let weak = cx.entity().downgrade();
        let input = |state: &Entity<InputState>| {
            Input::new(state)
                .with_size(ui::tokens::CONTROL_SIZE)
                .w_full()
        };
        let password_input = input(&dialog.password).mask_toggle();
        let field =
            |label: &'static str, hint: Option<&'static str>, control: gpui_kit::AnyElement| {
                Field::new()
                    .label(label)
                    .when_some(hint, |this, hint| this.description(hint))
                    .child(control)
                    .into_any_element()
            };

        let show_host = connection_form::is_visible(schema.host, dialog, cx);
        let show_port = connection_form::is_visible(schema.port, dialog, cx);
        let show_username = connection_form::is_visible(schema.username, dialog, cx);
        let show_password = connection_form::is_visible(schema.password, dialog, cx);
        let show_database = connection_form::is_visible(schema.database, dialog, cx);
        let show_ssl = connection_form::is_visible(schema.ssl, dialog, cx);
        let show_save_password = connection_form::is_visible(schema.save_password, dialog, cx);
        let host_row: Option<gpui_kit::AnyElement> = show_host.then(|| {
            if show_port {
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(field(
                        schema.host_label,
                        None,
                        input(&dialog.host).into_any_element(),
                    )))
                    .child(div().w(gpui_kit::rems(7.)).flex_none().child(field(
                        schema.port_label,
                        None,
                        input(&dialog.port).into_any_element(),
                    )))
                    .into_any_element()
            } else {
                field(
                    schema.host_label,
                    None,
                    input(&dialog.host).into_any_element(),
                )
                .into_any_element()
            }
        });

        let save_password = {
            let weak = weak.clone();
            Checkbox::new("connection-save-password")
                .with_size(gpui_kit::component::Size::Small)
                .checked(dialog.save_password)
                .label(tr("保存密码"))
                .on_click(move |checked, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if let Some(dialog) = this.connection_dialog.as_mut() {
                            dialog.save_password = *checked;
                        }
                        cx.notify();
                    });
                })
        };

        let auth_row: Option<gpui_kit::AnyElement> = if show_username && show_password {
            Some(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(field(
                        schema.username_label,
                        None,
                        input(&dialog.username).into_any_element(),
                    )))
                    .child(div().flex_1().min_w_0().child(field(
                        schema.password_label,
                        None,
                        password_input.into_any_element(),
                    )))
                    .into_any_element(),
            )
        } else if show_username {
            Some(field(
                schema.username_label,
                None,
                input(&dialog.username).into_any_element(),
            ))
        } else if show_password {
            Some(field(
                schema.password_label,
                None,
                password_input.into_any_element(),
            ))
        } else {
            None
        };
        let database_row: Option<gpui_kit::AnyElement> = show_database.then(|| {
            field(
                schema.database_label,
                None,
                input(&dialog.database).into_any_element(),
            )
        });
        let mut groups: Vec<Vec<&connection_form::FormFieldState>> =
            (0..4).map(|_| Vec::new()).collect();
        for field_state in &dialog.fields {
            if !connection_form::field_is_visible(field_state, dialog, cx) {
                continue;
            }
            let index = match connection_extra_tab(field_state) {
                ConnectionExtraTab::Basic => 0,
                ConnectionExtraTab::Tls => 1,
                ConnectionExtraTab::Transport => 2,
                ConnectionExtraTab::Advanced => 3,
            };
            groups[index].push(field_state);
        }
        let render_group = |fields: &[&connection_form::FormFieldState]| {
            let mut elements = Vec::new();
            let mut last_section: Option<&'static str> = None;
            for field_state in fields {
                if let Some(section) = field_state.spec.section {
                    if last_section != Some(section) {
                        elements.push(connection_section_heading(section, colors));
                        last_section = Some(section);
                    }
                }
                elements.push(connection_extra_element(
                    field_state,
                    dialog,
                    weak.clone(),
                    colors,
                    cx,
                ));
            }
            elements
        };
        let leading_extras: Vec<&connection_form::FormFieldState> = groups[0]
            .iter()
            .copied()
            .filter(|field| field.spec.leading)
            .collect();
        let basic_extras: Vec<&connection_form::FormFieldState> = groups[0]
            .iter()
            .copied()
            .filter(|field| !field.spec.leading)
            .collect();
        let leading_elements = render_group(&leading_extras);
        let basic_elements = render_group(&basic_extras);
        let tls_extras = &groups[1];
        let transport_extras = &groups[2];

        let mut form = v_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .child(field(
                tr("连接名称"),
                None,
                input(&dialog.name).into_any_element(),
            ));
        if selected.db_type == "nacos" {
            let section = |title: &'static str, description: Option<&'static str>, content: gpui_kit::AnyElement| {
                v_flex()
                    .w_full()
                    .gap_2()
                    .p_3()
                    .rounded(px(ui::tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(colors.border)
                    .child(Label::new(title).text_base())
                    .when_some(description, |this, description| {
                        this.child(
                            Label::new(description)
                                .text_xs()
                                .text_color(muted),
                        )
                    })
                    .child(content)
                    .into_any_element()
            };
            let choice = |id: &'static str,
                          label: &'static str,
                          selected: bool,
                          weak: gpui_kit::WeakEntity<Omdb>,
                          action: std::rc::Rc<dyn Fn(&mut NewConnectionDialog)>| {
                Button::new(id)
                    .outline()
                    .with_size(gpui_kit::component::Size::Small)
                    .label(label)
                    .selected(selected)
                    .border_color(if selected { colors.accent } else { colors.border })
                    .bg(if selected { colors.secondary } else { colors.background })
                    .on_click(move |_, _, cx| {
                        let action = action.clone();
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(dialog) = this.connection_dialog.as_mut() {
                                action(dialog);
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element()
            };
            let scheme = h_flex()
                .gap_2()
                .child(choice(
                    "nacos-scheme-v2",
                    "Nacos 2.x",
                    dialog.nacos_implementation == "nacos" && dialog.nacos_version == "v2",
                    weak.clone(),
                    std::rc::Rc::new(|dialog: &mut NewConnectionDialog| {
                        dialog.nacos_implementation = "nacos".to_string();
                        dialog.nacos_version = "v2".to_string();
                    }),
                ))
                .child(choice(
                    "nacos-scheme-v3",
                    "Nacos 3.x",
                    dialog.nacos_implementation == "nacos" && dialog.nacos_version == "v3",
                    weak.clone(),
                    std::rc::Rc::new(|dialog: &mut NewConnectionDialog| {
                        dialog.nacos_implementation = "nacos".to_string();
                        dialog.nacos_version = "v3".to_string();
                    }),
                ))
                .child(choice(
                    "nacos-scheme-rnacos",
                    "r-nacos",
                    dialog.nacos_implementation == "rnacos",
                    weak.clone(),
                    std::rc::Rc::new(|dialog: &mut NewConnectionDialog| {
                        dialog.nacos_implementation = "rnacos".to_string();
                        dialog.nacos_version = "v2".to_string();
                    }),
                ))
                .into_any_element();
            let mut scheme_body = v_flex().gap_2().child(scheme);
            if dialog.nacos_implementation == "nacos" && dialog.nacos_version == "v3" {
                let plane = h_flex()
                    .gap_2()
                    .child(choice(
                        "nacos-plane-admin",
                        tr("管理 API"),
                        dialog.nacos_api_plane == "admin",
                        weak.clone(),
                        std::rc::Rc::new(|dialog: &mut NewConnectionDialog| {
                            dialog.nacos_api_plane = "admin".to_string();
                        }),
                    ))
                    .child(choice(
                        "nacos-plane-console",
                        tr("控制台 API"),
                        dialog.nacos_api_plane == "console",
                        weak.clone(),
                        std::rc::Rc::new(|dialog: &mut NewConnectionDialog| {
                            dialog.nacos_api_plane = "console".to_string();
                        }),
                    ))
                    .into_any_element();
                scheme_body = scheme_body.child(field(tr("API 平面"), None, plane));
            }
            let auth_choices = h_flex()
                .gap_2()
                .child(choice(
                    "nacos-auth-none",
                    tr("无"),
                    dialog.nacos_auth == "none",
                    weak.clone(),
                    std::rc::Rc::new(|dialog: &mut NewConnectionDialog| {
                        dialog.nacos_auth = "none".to_string();
                    }),
                ))
                .child(choice(
                    "nacos-auth-password",
                    tr("账号密码"),
                    dialog.nacos_auth == "password",
                    weak.clone(),
                    std::rc::Rc::new(|dialog: &mut NewConnectionDialog| {
                        dialog.nacos_auth = "password".to_string();
                    }),
                ))
                .into_any_element();
            let mut auth_body = v_flex().gap_2().child(auth_choices);
            if dialog.nacos_auth == "password" {
                auth_body = auth_body.child(field(
                    tr("用户名"),
                    None,
                    input(&dialog.nacos_username).into_any_element(),
                ))
                .child(field(
                    tr("密码"),
                    None,
                    input(&dialog.nacos_password).into_any_element(),
                ));
            }
            form = form
                .child(section(
                    tr("连接方案"),
                    Some(tr("选择服务实现和 API 版本。")),
                    scheme_body.into_any_element(),
                ))
                .child(section(
                    tr("服务地址"),
                    None,
                    field(
                        tr("服务地址"),
                        None,
                        input(&dialog.nacos_server).into_any_element(),
                    )
                    .into_any_element(),
                ))
                .child(section(
                    tr("认证"),
                    Some(tr("认证信息同时用于连接测试和日常管理。")),
                    auth_body.into_any_element(),
                ))
                .child(
                    v_flex()
                        .gap_1()
                        .p_3()
                        .rounded(px(ui::tokens::CONTROL_RADIUS))
                        .border_1()
                        .border_color(colors.border.opacity(0.6))
                        .child(
                            Label::new(tr("更多连接选项位于“高级”页"))
                                .text_sm()
                                .text_color(muted),
                        )
                        .child(
                            Label::new(tr(
                                "可在高级页配置 Prometheus 指标、分页大小、TLS 证书校验和 r-nacos 扩展。",
                            ))
                            .text_xs()
                            .text_color(muted),
                        ),
                )
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .text_sm()
                        .child(Label::new(tr("数据库信息")).text_sm())
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .p_2()
                                .rounded(px(ui::tokens::CONTROL_RADIUS))
                                .border_1()
                                .border_color(colors.border)
                                .child(
                                    Icon::new(AssetIcon::Database)
                                        .with_size(px(16.))
                                        .text_color(muted),
                                )
                                .child(tr("当前配置 Nacos")),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap_4()
                        .items_center()
                        .child(save_password),
                );
        } else {
            for extra in leading_elements {
                form = form.child(extra);
            }
            if let Some(host_row) = host_row {
                form = form.child(host_row);
            }
            if let Some(auth_row) = auth_row {
                form = form.child(auth_row);
            }
            if let Some(database_row) = database_row {
                form = form.child(database_row);
            }
            for extra in basic_elements {
                form = form.child(extra);
            }
            if show_save_password {
                form = form.child(
                    h_flex()
                        .w_full()
                        .gap_4()
                        .items_center()
                        .child(save_password),
                );
            }
            if selected.db_type == "salesforce" {
                form = form.child(salesforce_auth_controls(
                    dialog,
                    weak.clone(),
                    colors,
                    cx,
                ));
            }
        }

        let cancel = cx.entity().downgrade();
        let test = cx.entity().downgrade();
        let save = cx.entity().downgrade();
        let busy = dialog.busy;
        let footer = h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Icon::new(AssetIcon::Info)
                            .with_size(px(16.))
                            .text_color(muted),
                    )
                    .child(
                        Label::new(tr("保存前建议先测试连接"))
                            .text_xs()
                            .text_color(muted),
                    ),
            )
            .child(
                DialogFooter::new()
                    .child(
                        Button::new("connection-form-cancel")
                            .ghost()
                            .small()
                            .label(tr("取消"))
                            .disabled(busy.is_some())
                            .on_click(move |_, window, cx| {
                                let _ = cancel.update(cx, |this, cx| {
                                    this.request_cancel_connection_form(window, cx);
                                });
                            }),
                    )
                    .child(
                        Button::new("connection-form-test")
                            .secondary()
                            .borderless()
                            .small()
                            .icon(Icon::new(AssetIcon::Play))
                            .label(tr("测试连接"))
                            .loading(busy == Some(ConnectionDialogBusy::Test))
                            .disabled(busy.is_some())
                            .on_click(move |_, _, cx| {
                                let _ = test.update(cx, |this, cx| this.test_connection_dialog(cx));
                            }),
                    )
                    .child(
                        Button::new("connection-form-save")
                            .primary()
                            .borderless()
                            .small()
                            .label(if dialog.editing_config.is_some() {
                                tr("保存修改")
                            } else {
                                tr("保存连接")
                            })
                            .loading(busy == Some(ConnectionDialogBusy::Save))
                            .disabled(busy.is_some())
                            .on_click(move |_, _, cx| {
                                let _ = save.update(cx, |this, cx| this.save_connection_dialog(cx));
                            }),
                    ),
            )
            .into_any_element();

        let subtitle = h_flex()
            .gap_1()
            .items_center()
            .child(connection_icon(selected.icon, true, colors.muted_foreground).with_size(px(16.)))
            .child(
                Label::new(format!(
                    "{} · {}",
                    selected.label,
                    selected.category.label()
                ))
                .text_xs()
                .text_color(muted),
            );
        let change_app = cx.entity().downgrade();
        let driver_app = cx.entity().downgrade();
        let settings_window = self.settings_window;
        let actions = h_flex()
            .w_full()
            .h(px(ui::tokens::TITLEBAR_HEIGHT))
            .flex_none()
            .justify_end()
            .items_center()
            .gap_2()
            .px_3()
            .border_b_1()
            .border_color(colors.border)
            .child(
                Button::new("connection-driver-store")
                    .ghost()
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .label(tr("驱动商店"))
                    .on_click(move |_, window, cx| {
                        let main = driver_app.clone();
                        crate::views::settings::open_settings(
                            cx,
                            main,
                            window.window_handle().window_id(),
                            settings_window,
                            crate::views::settings::PAGE_DRIVERS,
                        );
                    }),
            )
            .child(
                Button::new("connection-change-type")
                    .ghost()
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .label(tr("更换类型"))
                    .on_click(move |_, window, cx| {
                        let _ = change_app.update(cx, |this, cx| {
                            this.show_connection_types(window, cx)
                        });
                    }),
            );
        let title = h_flex()
            .w_full()
            .h_9()
            .flex_none()
            .items_center()
            .gap_2()
            .px_3()
            .border_b_1()
            .border_color(colors.border)
            .child(Label::new(tr("连接配置")).text_sm())
            .child(subtitle);
        let header = v_flex()
            .w_full()
            .child(actions)
            .child(title)
            .into_any_element();
        let basic_tab = v_flex().w_full().gap_2().child(form);
        let advanced_tab = {
            let mut panel = v_flex().w_full().gap_3();
            if selected.db_type == "nacos" {
                panel = panel.child(nacos_advanced_panel(dialog, weak.clone(), colors, cx));
            }
            panel
                .child(connection_advanced_panel(
                    &groups[3],
                    dialog,
                    weak.clone(),
                    colors,
                    cx,
                ))
                .into_any_element()
        };
        let tls_tab = connection_tls_panel(
            tls_extras,
            dialog,
            weak.clone(),
            colors,
            show_ssl,
            cx,
        );
        let transport_tab = {
            let mut tab = v_flex().w_full().gap_0();
            if transport_extras.is_empty() {
                tab = tab.child(
                    Label::new(tr("此连接类型不需要隧道或代理。"))
                        .text_sm()
                        .text_color(muted),
                );
            } else {
                let mut last_section: Option<&'static str> = None;
                for field_state in transport_extras {
                    if let Some(section) = field_state.spec.section {
                        if last_section != Some(section) {
                            tab = tab.child(connection_section_heading(section, colors));
                            last_section = Some(section);
                        }
                    }
                    tab = tab.child(connection_advanced_row(
                        field_state,
                        dialog,
                        weak.clone(),
                        colors,
                        cx,
                    ));
                }
            }
            tab
        };
        // The tab strip follows the type's schema: a type with no TLS options
        // (Oracle, Nacos, …) grows no TLS/SSL tab, and any other tab with
        // nothing to show is dropped the same way. 连接信息 is always first.
        let mut visible_tabs: Vec<(ConnectionFormTab, &'static str)> =
            vec![(ConnectionFormTab::Basic, tr("连接信息"))];
        if show_ssl || !tls_extras.is_empty() {
            visible_tabs.push((ConnectionFormTab::Tls, tr("TLS/SSL")));
        }
        if !transport_extras.is_empty() {
            visible_tabs.push((ConnectionFormTab::Transport, tr("隧道/代理")));
        }
        if !groups[3].is_empty() {
            visible_tabs.push((ConnectionFormTab::Advanced, tr("高级")));
        }
        let tab_selected = visible_tabs
            .iter()
            .position(|(tab, _)| *tab == dialog.form_tab)
            .unwrap_or(0);
        let tab_content = match visible_tabs[tab_selected].0 {
            ConnectionFormTab::Basic => basic_tab.into_any_element(),
            ConnectionFormTab::Tls => tls_tab,
            ConnectionFormTab::Transport => transport_tab.into_any_element(),
            ConnectionFormTab::Advanced => advanced_tab,
        };
        let tabs_app = weak.clone();
        let tabs_for_click = visible_tabs.clone();
        let mut tab_bar = TabBar::new("connection-form-tabs")
            .segmented()
            .with_size(gpui_kit::component::Size::Medium)
            .selected_index(tab_selected)
            .on_click(move |index, _, cx| {
                let Some((tab, _)) = tabs_for_click.get(*index).copied() else {
                    return;
                };
                let _ = tabs_app.update(cx, |this, cx| {
                    if let Some(dialog) = this.connection_dialog.as_mut() {
                        dialog.form_tab = tab;
                    }
                    cx.notify();
                });
            });
        for (_, label) in &visible_tabs {
            tab_bar = tab_bar.child(FormTab::new().label(*label));
        }
        let tab_bar = h_flex()
            .w_full()
            .h_9()
            .flex_none()
            .items_center()
            .px_4()
            .border_b_1()
            .border_color(colors.border)
            .child(tab_bar)
            .into_any_element();
        let mut body = v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(tab_bar)
            .child(
                div()
                    .id("connection-form-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(div().px_4().py_3().child(tab_content)),
            );
        if let Some((ok, message)) = dialog.result.clone() {
            body = body.child(
                div().px_4().pb_3().child(if ok {
                    Alert::success("connection-result", message)
                        .with_size(gpui_kit::component::Size::Small)
                        .into_any_element()
                } else {
                    connection_result_error(message, dialog, weak.clone(), colors)
                }),
            );
        }
        let body = body.into_any_element();
        (header, body, footer)
    }
}

/// A failed connection test stays actionable: when the error names a managed
/// driver, the red card offers to install it in place.
fn connection_result_error(
    message: String,
    dialog: &NewConnectionDialog,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
) -> gpui_kit::AnyElement {
    let installing = dialog.busy == Some(ConnectionDialogBusy::InstallDriver);
    let missing_driver = connection_form::missing_driver_key(&message);
    let mut card = v_flex()
        .w_full()
        .gap_2()
        .p_3()
        .rounded(px(ui::tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(colors.danger.opacity(0.35))
        .bg(colors.danger.opacity(0.06))
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap_2()
                .child(
                    Icon::new(IconName::CircleX)
                        .with_size(px(16.))
                        .flex_none()
                        .text_color(colors.danger),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Label::new(message.clone()).w_full().text_sm().text_color(colors.danger)),
                ),
        );
    if missing_driver.is_some() {
        if let Some(error) = dialog.driver_install_error.clone() {
            card = card.child(
                Label::new(trf("安装驱动失败：{error}", &[("error", error)]))
                    .w_full()
                    .text_xs()
                    .text_color(colors.danger),
            );
        }
        card = card.child(
            h_flex().w_full().justify_end().child(
                Button::new("connection-install-driver")
                    .with_size(gpui_kit::component::Size::Small)
                    .primary()
                    .label(if installing {
                        tr("正在安装驱动…")
                    } else {
                        tr("安装驱动")
                    })
                    .loading(installing)
                    .disabled(dialog.busy.is_some())
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| this.install_missing_driver(cx));
                    }),
            ),
        );
    }
    card.into_any_element()
}

fn salesforce_auth_controls(
    dialog: &NewConnectionDialog,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::AnyElement {
    let mode = connection_form::field_value(dialog, "salesforce.auth", cx)
        .unwrap_or_else(|| "token".to_string());
    let busy = dialog.salesforce_busy;
    let muted = colors.muted_foreground;
    let mut section = v_flex()
        .w_full()
        .gap_2()
        .p_3()
        .rounded(px(ui::tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(colors.border)
        .child(Label::new(tr("Salesforce 授权")).text_sm());
    if let Some(status) = dialog.salesforce_status.as_ref() {
        section = section.child(
            Label::new(status.clone())
                .text_xs()
                .text_color(muted),
        );
    }
    match mode.as_str() {
        "oauth" => {
            let weak = weak.clone();
            section = section
                .child(
                    Label::new(tr("使用浏览器完成 OAuth 授权，回调地址由 Connected App 配置。"))
                        .text_xs()
                        .text_color(muted),
                )
                .child(
                    Button::new("salesforce-oauth")
                        .primary()
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .label(tr("在浏览器中授权"))
                        .loading(busy)
                        .disabled(busy)
                        .on_click(move |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.salesforce_authorize_browser(window, cx)
                            });
                        }),
                );
        }
        "device" => {
            if let (Some(uri), Some(code)) = (
                dialog.salesforce_verification_uri.as_ref(),
                dialog.salesforce_user_code.as_ref(),
            ) {
                section = section.child(
                    Label::new(format!("{}：{}", uri, code))
                        .text_xs()
                        .text_color(muted),
                );
            }
            let weak = weak.clone();
            section = section.child(
                Button::new("salesforce-device")
                    .secondary()
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .label(if dialog.salesforce_user_code.is_some() {
                        tr("重新获取设备码")
                    } else {
                        tr("获取设备码")
                    })
                    .loading(busy)
                    .disabled(busy)
                    .on_click(move |_, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.salesforce_start_device(window, cx)
                        });
                    }),
            );
        }
        "password" => {
            let weak = weak.clone();
            section = section.child(
                Button::new("salesforce-password")
                    .primary()
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .label(tr("登录并获取令牌"))
                    .loading(busy)
                    .disabled(busy)
                    .on_click(move |_, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.salesforce_password_login(window, cx)
                        });
                    }),
            );
        }
        _ => {
            section = section.child(
                Label::new(tr("直接粘贴访问令牌，或选择 OAuth / 设备码 / 账号密码。"))
                    .text_xs()
                    .text_color(muted),
            );
        }
    }
    section.into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnectionExtraTab {
    Basic,
    Advanced,
    Tls,
    Transport,
}

fn connection_extra_tab(field: &connection_form::FormFieldState) -> ConnectionExtraTab {
    let key = field.spec.key;
    let advanced_extra = matches!(
        key,
        "es.connectivityCheckDisabled"
            | "oracle.sysdba"
            | "oracle.showDatabaseLinks"
            | "gaussdb.mode"
            | "gaussdb.jdbcDriverPaths"
            | "gaussdb.targetServerType"
            | "redis.scanPageSize"
    );
    if (key.starts_with("advanced.") && key != "advanced.defaultSchema") || advanced_extra {
        ConnectionExtraTab::Advanced
    } else if key.starts_with("tunnel.") {
        ConnectionExtraTab::Transport
    } else if key.starts_with("tls.")
        || matches!(
            key,
            "mongo.caCert"
                | "mongo.tlsAllowInvalid"
                | "consul.caCert"
                | "consul.clientCert"
                | "consul.clientKey"
                | "consul.tlsSkipVerify"
                | "mqtt.tls"
                | "mqtt.tlsSkipVerify"
                | "mqtt.caCert"
                | "mqtt.clientCert"
                | "mqtt.clientKey"
        )
    {
        ConnectionExtraTab::Tls
    } else {
        ConnectionExtraTab::Basic
    }
}

fn connection_choice_control(
    field: &connection_form::FormFieldState,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::AnyElement {
    let selected = field.current_value(cx);
    let mut row = h_flex().gap_2().items_center();
    for (value, option_label) in &field.spec.options {
        let active = selected == *value;
        let weak = weak.clone();
        let key = field.spec.key;
        let option = value.to_string();
        row = row.child(
            Button::new(format!("connection-advanced-{}-{}", field.spec.key, value))
                .outline()
                .with_size(gpui_kit::component::Size::Small)
                .label(*option_label)
                .selected(active)
                .border_color(if active {
                    colors.accent
                } else {
                    colors.border
                })
                .bg(if active {
                    colors.secondary
                } else {
                    colors.background
                })
                .on_click(move |_, _, cx| {
                    let option = option.clone();
                    let _ = weak.update(cx, |this, cx| {
                        if let Some(dialog) = this.connection_dialog.as_mut() {
                            if let Some(field) = dialog
                                .fields
                                .iter_mut()
                                .find(|field| field.spec.key == key)
                            {
                                field.value = option;
                            }
                        }
                        cx.notify();
                    });
                }),
        );
    }
    row.into_any_element()
}

fn connection_production_card(
    production: &connection_form::FormFieldState,
    fields: &[&connection_form::FormFieldState],
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::AnyElement {
    let muted = colors.muted_foreground;
    let enabled = production.current_value(cx) == "true";
    let scope = fields
        .iter()
        .find(|field| field.spec.key == "advanced.productionScope")
        .copied();
    let databases = fields
        .iter()
        .find(|field| field.spec.key == "advanced.productionDatabases")
        .copied();
    let badge = fields
        .iter()
        .find(|field| field.spec.key == "advanced.productionBadgeScope")
        .copied();
    let scope_value = scope
        .map(|field| field.current_value(cx))
        .unwrap_or_else(|| "all".to_string());

    let switch = {
        let weak = weak.clone();
        let key = production.spec.key;
        let checked = enabled;
        crate::ui::controls::accent_switch(
            format!("connection-advanced-{}-switch", production.spec.key),
            production.spec.label,
            checked,
        )
            .on_click(move |checked, _, cx| {
                let checked = *checked;
                let _ = weak.update(cx, |this, cx| {
                    if let Some(dialog) = this.connection_dialog.as_mut() {
                        if let Some(field) = dialog
                            .fields
                            .iter_mut()
                            .find(|field| field.spec.key == key)
                        {
                            field.value = checked.to_string();
                        }
                    }
                    cx.notify();
                });
            })
    };

    let mut card = v_flex()
        .w_full()
        .gap_2()
        .p_3()
        .rounded(px(ui::tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(colors.danger.opacity(0.35))
        .bg(colors.danger.opacity(0.05))
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap_4()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(Label::new(production.spec.label).text_sm())
                        .when_some(production.spec.hint, |this, hint| {
                            this.child(
                                Label::new(hint)
                                    .text_xs()
                                    .text_color(muted),
                            )
                        }),
                )
                .child(switch),
        );
    if enabled {
        if let Some(scope) = scope {
            card = card
                .child(Label::new(tr("保护范围")).text_sm())
                .child(connection_choice_control(scope, weak.clone(), colors, cx))
                .child(
                    Label::new(if scope_value == "all" {
                        tr("此连接上的所有数据库都会启用生产保护。")
                    } else {
                        tr("从连接中选择需要生产保护的数据库。首次打开默认全选。")
                    })
                    .text_xs()
                    .text_color(muted),
                );
        }
        if scope_value == "selected" {
            if let Some(databases) = databases {
                let current = databases.current_value(cx);
                let names: Vec<&str> = current
                    .split(',')
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .collect();
                let summary = if names.is_empty() {
                    tr("未选择（留空表示全部）").to_string()
                } else if names.len() > 3 {
                    format!("{} 个：{}…", names.len(), names[..3].join("、"))
                } else {
                    names.join("、")
                };
                let picker = weak.clone();
                card = card
                    .child(Label::new(tr("生产数据库")).text_sm())
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("connection-production-databases")
                                    .outline()
                                    .with_size(gpui_kit::component::Size::Small)
                                    .icon(Icon::new(AssetIcon::ListFilter))
                                    .label(tr("选择数据库"))
                                    .on_click(move |_, window, cx| {
                                        let _ = picker.update(cx, |this, cx| {
                                            this.open_production_database_picker(window, cx)
                                        });
                                    }),
                            )
                            .child(
                                div().min_w_0().truncate().child(
                                    Label::new(summary)
                                        .text_xs()
                                        .text_color(muted),
                                ),
                            ),
                    )
                    .child(
                        Label::new(tr("从连接中选择需要生产保护的数据库。首次打开默认全选。"))
                            .text_xs()
                            .text_color(muted),
                    );
            }
        }
        if let Some(badge) = badge {
            card = card
                .child(Label::new(tr("PROD 标记显示范围")).text_sm())
                .child(connection_choice_control(badge, weak.clone(), colors, cx))
                .child(
                    Label::new(tr("在连接、库和模式行显示 PROD，固定到顶部时也保留标记。"))
                        .text_xs()
                        .text_color(muted),
                )
                .child(
                    Label::new(tr("仅影响侧栏标记显示，不改变生产环境保护规则。"))
                        .text_xs()
                        .text_color(muted),
                );
        }
    }
    card.into_any_element()
}

fn nacos_advanced_panel(
    dialog: &NewConnectionDialog,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::AnyElement {
    let muted = colors.muted_foreground;
    let hint = |text: &'static str| Label::new(text).text_xs().text_color(muted);
    let input = |state: &Entity<InputState>| {
        Input::new(state)
            .with_size(ui::tokens::CONTROL_SIZE)
            .w_full()
    };

    let current_mode = dialog.nacos_metrics_mode.clone();
    let metrics_label = match current_mode.as_str() {
        "disabled" => tr("禁用"),
        "custom" => tr("自定义地址"),
        _ => tr("自动探测"),
    };
    let metrics_weak = weak.clone();
    let metrics = Button::new("nacos-metrics-mode")
        .outline()
        .with_size(ui::tokens::CONTROL_SIZE)
        .label(metrics_label)
        .icon(
            Icon::new(IconName::ChevronDown)
                .with_size(px(16.))
                .text_color(muted),
        )
        .dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, cx| {
            let mut menu = app_menu(menu, cx);
            for (value, label) in [
                ("auto", tr("自动探测")),
                ("disabled", tr("禁用")),
                ("custom", tr("自定义地址")),
            ] {
                let weak = metrics_weak.clone();
                let selected = current_mode == value;
                menu = menu.item(
                    PopupMenuItem::new(label)
                        .checked(selected)
                        .on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if let Some(dialog) = this.connection_dialog.as_mut() {
                                    dialog.nacos_metrics_mode = value.to_string();
                                }
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        });

    let tls_weak = weak.clone();
    let tls_skip = crate::ui::controls::accent_switch(
        "nacos-tls-skip-verify",
        tr("跳过证书校验"),
        dialog.nacos_tls_skip_verify,
    )
        .on_click(move |checked, _, cx| {
            let checked = *checked;
            let _ = tls_weak.update(cx, |this, cx| {
                if let Some(dialog) = this.connection_dialog.as_mut() {
                    dialog.nacos_tls_skip_verify = checked;
                }
                cx.notify();
            });
        });

    let mut card = v_flex()
        .w_full()
        .gap_3()
        .p_3()
        .rounded(px(ui::tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(colors.border)
        .child(
            v_flex()
                .gap_1()
                .child(Label::new(tr("Nacos 高级连接选项")).text_base())
                .child(hint(tr(
                    "这些参数均有安全默认值，通常只有自定义部署、指标采集或 r-nacos 扩展能力需要调整。",
                ))),
        )
        .child(
            Field::new()
                .label(tr("上下文路径"))
                .description(tr(
                    "留空时使用当前连接模式的默认值；明确使用服务根路径请填写 /，反向代理场景可填写 /nacos 等前缀。",
                ))
                .child(input(&dialog.nacos_context_path)),
        )
        .child(
            Field::new()
                .label(tr("分页大小"))
                .description(tr("用于配置和服务列表，每页 1–500 条。"))
                .child(input(&dialog.nacos_page_size)),
        )
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_4()
                .child(
                    v_flex()
                        .gap_1()
                        .child(Label::new(tr("Prometheus 指标")).text_sm())
                        .child(hint(tr(
                            "自动使用服务地址查询指标；若指标端点不同，请选择“自定义地址”。",
                        ))),
                )
                .child(div().w(px(180.)).flex_none().child(metrics)),
        );
    if dialog.nacos_metrics_mode == "custom" {
        card = card.child(
            Field::new()
                .label(tr("指标地址"))
                .child(input(&dialog.nacos_metrics_url)),
        );
    }
    if dialog.nacos_implementation == "rnacos" {
        let history_weak = weak.clone();
        let history = crate::ui::controls::accent_switch(
            "nacos-history-enabled",
            tr("保留配置历史"),
            dialog.nacos_history_enabled,
        )
            .on_click(move |checked, _, cx| {
                let checked = *checked;
                let _ = history_weak.update(cx, |this, cx| {
                    if let Some(dialog) = this.connection_dialog.as_mut() {
                        dialog.nacos_history_enabled = checked;
                    }
                    cx.notify();
                });
            });
        let auth_weak = weak.clone();
        let mut auth_row = h_flex().gap_1().items_center();
        for (value, label) in [
            ("inherit", tr("使用主连接凭据")),
            ("usernamePassword", tr("单独设置凭据")),
        ] {
            let weak = auth_weak.clone();
            let active = dialog.nacos_console_auth == value;
            auth_row = auth_row.child(
                Button::new(format!("nacos-console-auth-{value}"))
                    .outline()
                    .with_size(gpui_kit::component::Size::Small)
                    .label(label)
                    .selected(active)
                    .border_color(if active { colors.accent } else { colors.border })
                    .bg(if active {
                        colors.secondary
                    } else {
                        colors.background
                    })
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(dialog) = this.connection_dialog.as_mut() {
                                dialog.nacos_console_auth = value.to_string();
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        let has_console = !dialog.nacos_console_addr.read(cx).value().trim().is_empty();
        card = card.child(
            v_flex()
                .w_full()
                .gap_3()
                .border_t_1()
                .border_color(colors.border)
                .pt_3()
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .gap_4()
                        .child(
                            v_flex().gap_1().child(
                                Label::new(tr("r-nacos 控制台功能")).text_sm(),
                            ).child(hint(tr(
                                "控制台地址和凭据用于用户管理、配置详情和禁用实例管理；配置历史由下方开关单独控制。",
                            ))),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(Label::new(tr("配置历史")).text_sm())
                                .child(history),
                        ),
                )
                .child(
                    Field::new()
                        .label(tr("r-nacos 控制台 URL"))
                        .description(tr(
                            "通常为 http://主机:10848。r-nacos 用户管理及其他控制台功能需要此地址。",
                        ))
                        .child(input(&dialog.nacos_console_addr)),
                ),
        );
        if has_console {
            card = card.child(Field::new().label(tr("控制台认证")).child(auth_row));
            if dialog.nacos_console_auth == "inherit" && dialog.nacos_auth == "none" {
                card = card.child(
                    Label::new(tr("主连接未启用认证；请单独设置控制台凭据。"))
                        .text_xs()
                        .text_color(colors.danger),
                );
            }
            if dialog.nacos_console_auth == "usernamePassword" {
                card = card.child(
                    h_flex()
                        .w_full()
                        .items_start()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(
                            Field::new()
                                .label(tr("控制台用户名"))
                                .child(input(&dialog.nacos_console_username)),
                        ))
                        .child(div().flex_1().min_w_0().child(
                            Field::new()
                                .label(tr("控制台密码"))
                                .child(input(&dialog.nacos_console_password)),
                        )),
                );
            }
        }
    }
    card = card.child(
        h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .gap_4()
            .child(
                v_flex()
                    .gap_1()
                    .child(Label::new("TLS").text_sm())
                    .child(hint(tr(
                        "仅在使用自签名 HTTPS 证书且确认目标可信时开启。",
                    ))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Label::new(tr("跳过证书验证")).text_sm())
                    .child(tls_skip),
            ),
    );
    card.into_any_element()
}

fn connection_advanced_panel(
    fields: &[&connection_form::FormFieldState],
    dialog: &NewConnectionDialog,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::AnyElement {
    let muted = colors.muted_foreground;
    let mut panel = v_flex().w_full().gap_0();
    if fields.is_empty() {
        return v_flex()
            .w_full()
            .gap_2()
            .child(
                Label::new(tr("此连接类型没有额外的高级选项。"))
                    .text_sm()
                    .text_color(muted),
            )
            .into_any_element();
    }
    // Upstream orders the advanced page the same way for every type:
    // type-specific rows first (no section), then 连接行为, 权限与保护 and
    // 对象浏览; anything else keeps its first-seen order after those.
    let section_rank = |section: Option<&'static str>| match section {
        None => 0,
        Some(text) if text == tr("连接行为") => 1,
        Some(text) if text == tr("权限与保护") => 2,
        Some(text) if text == tr("对象浏览") => 3,
        Some(_) => 4,
    };
    let mut sections: Vec<Option<&'static str>> = Vec::new();
    for field in fields {
        if !sections.contains(&field.spec.section) {
            sections.push(field.spec.section);
        }
    }
    sections.sort_by_key(|section| section_rank(*section));
    let mut first_section = true;
    for section in sections {
        if let Some(title) = section {
            panel = panel.child(
                div()
                    .w_full()
                    .pt(if first_section { px(0.) } else { px(12.) })
                    .pb_1()
                    .child(Label::new(title).text_xs().text_color(muted)),
            );
            first_section = false;
        }
        for field in fields.iter().filter(|field| field.spec.section == section) {
            if field.spec.key == "advanced.production" {
                panel = panel.child(connection_production_card(
                    field,
                    fields,
                    weak.clone(),
                    colors,
                    cx,
                ));
                continue;
            }
            if field.spec.key.starts_with("advanced.production") {
                continue;
            }
            panel = panel.child(connection_advanced_row(
                field,
                dialog,
                weak.clone(),
                colors,
                cx,
            ));
        }
    }
    panel.into_any_element()
}

fn connection_tls_panel(
    fields: &[&connection_form::FormFieldState],
    dialog: &NewConnectionDialog,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    show_ssl: bool,
    cx: &App,
) -> gpui_kit::AnyElement {
    let muted = colors.muted_foreground;
    let mysql = connection_form::uses_mysql_tls_options(dialog.selected);
    let postgres = connection_form::uses_postgres_tls_options(dialog.selected);
    if !show_ssl && fields.is_empty() {
        return Label::new(tr("此连接类型不使用 TLS/SSL。"))
            .text_sm()
            .text_color(muted)
            .into_any_element();
    }
    let mut panel = v_flex().w_full().gap_0();
    if !mysql && !postgres {
        panel = panel.child(connection_tls_switch_row(
            tr("启用 TLS/SSL"),
            tr("为这个连接启用加密传输。"),
            dialog.ssl,
            weak.clone(),
            colors,
            cx,
        ));
    }
    let mut last_section: Option<&'static str> = None;
    for field_state in fields {
        if let Some(section) = field_state.spec.section {
            if last_section != Some(section) {
                panel = panel.child(connection_section_heading(section, colors));
                last_section = Some(section);
            }
        }
        panel = panel.child(connection_tls_row(
            field_state,
            dialog,
            weak.clone(),
            colors,
            cx,
        ));
    }
    panel.into_any_element()
}

fn connection_tls_switch_row(
    label: &'static str,
    hint: &'static str,
    checked: bool,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    _cx: &App,
) -> gpui_kit::AnyElement {
    let switch = crate::ui::controls::accent_switch("connection-tls-enabled", label, checked)
        .on_click(move |checked, _, cx| {
            let checked = *checked;
            let _ = weak.update(cx, |this, cx| {
                if let Some(dialog) = this.connection_dialog.as_mut() {
                    dialog.ssl = checked;
                }
                cx.notify();
            });
        });
    h_flex()
        .w_full()
        .items_center()
        .gap_4()
        .py_3()
        .border_b_1()
        .border_color(colors.border.opacity(0.55))
        .child(div().w(gpui_kit::rems(9.5)).flex_none().child(Label::new(label).text_sm()))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    Label::new(hint)
                        .text_xs()
                        .text_color(colors.muted_foreground),
                )
                .child(switch),
        )
        .into_any_element()
}

fn connection_tls_row(
    field: &connection_form::FormFieldState,
    dialog: &NewConnectionDialog,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::AnyElement {
    let spec = &field.spec;
    let muted = colors.muted_foreground;
    let key = spec.key;
    let hint = spec.hint;
    let mut right = v_flex().flex_1().min_w_0().gap_1();
    match spec.kind {
        connection_form::ExtraKind::Checkbox => {
            let checked = connection_form::field_value(dialog, key, cx).as_deref() == Some("true");
            let weak = weak.clone();
            let switch = crate::ui::controls::accent_switch(
                format!("connection-tls-{key}-switch"),
                spec.label,
                checked,
            )
                .on_click(move |checked, window, cx| {
                    let checked = *checked;
                    let _ = weak.update(cx, |this, cx| {
                        this.set_connection_tls_option(key, checked, window, cx);
                    });
                });
            right = right.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        Label::new(hint.unwrap_or(""))
                            .text_xs()
                            .text_color(muted),
                    )
                    .child(switch),
            );
        }
        connection_form::ExtraKind::Choice => {
            let selected = connection_form::field_value(dialog, key, cx).unwrap_or_default();
            let mut row = h_flex().w_full().flex_wrap().gap_2();
            for (value, option_label) in &spec.options {
                let active = selected == *value;
                let weak = weak.clone();
                let option = value.to_string();
                row = row.child(
                    Button::new(format!("connection-tls-{key}-{value}"))
                        .outline()
                        .with_size(gpui_kit::component::Size::Small)
                        .label(*option_label)
                        .selected(active)
                        .border_color(if active { colors.accent } else { colors.border })
                        .bg(if active { colors.secondary } else { colors.background })
                        .on_click(move |_, window, cx| {
                            let option = option.clone();
                            let _ = weak.update(cx, |this, cx| {
                                this.set_connection_tls_mode(key, &option, window, cx);
                            });
                        }),
                );
            }
            right = right.child(row);
            if let Some(hint) = hint {
                right = right.child(Label::new(hint).text_xs().text_color(muted));
            }
        }
        connection_form::ExtraKind::Text
        | connection_form::ExtraKind::Number
        | connection_form::ExtraKind::Password => {
            let input = field
                .input
                .as_ref()
                .map(|state| {
                    let input = Input::new(state)
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .w_full();
                    if spec.kind == connection_form::ExtraKind::Password {
                        input.mask_toggle().into_any_element()
                    } else {
                        input.into_any_element()
                    }
                })
                .expect("TLS text field owns an input");
            if spec.browse {
                let weak = weak.clone();
                right = right.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_1()
                        .child(div().flex_1().min_w_0().child(input))
                        .child(
                            Button::new(format!("connection-tls-{key}-browse"))
                                .outline()
                                .with_size(gpui_kit::component::Size::Small)
                                .icon(Icon::new(AssetIcon::FolderOpen))
                                .on_click(move |_, window, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.browse_connection_field(key, window, cx);
                                    });
                                }),
                        ),
                );
            } else {
                right = right.child(input);
            }
            if let Some(hint) = hint {
                right = right.child(Label::new(hint).text_xs().text_color(muted));
            }
        }
        connection_form::ExtraKind::Info => {
            if let Some(hint) = hint {
                right = right.child(Label::new(hint).text_xs().text_color(muted));
            }
        }
    }
    h_flex()
        .w_full()
        .items_start()
        .gap_4()
        .py_3()
        .border_b_1()
        .border_color(colors.border.opacity(0.55))
        .child(div().w(gpui_kit::rems(9.5)).flex_none().child(Label::new(spec.label).text_sm()))
        .child(right)
        .into_any_element()
}

fn connection_advanced_row(
    field: &connection_form::FormFieldState,
    dialog: &NewConnectionDialog,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::AnyElement {
    let spec = &field.spec;
    let muted = colors.muted_foreground;
    let label = Label::new(spec.label).text_sm();
    let hint = spec.hint;
    if spec.kind == connection_form::ExtraKind::Info {
        return h_flex()
            .w_full()
            .items_start()
            .gap_4()
            .py_3()
            .border_b_1()
            .border_color(colors.border.opacity(0.55))
            .child(div().w(gpui_kit::rems(9.5)).flex_none().child(label))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        Label::new(spec.hint.unwrap_or(""))
                            .text_xs()
                            .text_color(muted),
                    ),
            )
            .into_any_element();
    }
    let mut left = v_flex().flex_1().min_w_0().gap_1().child(label);
    if let Some(hint) = hint {
        left = left.child(Label::new(hint).text_xs().text_color(muted));
    }
    let control = match spec.kind {
        connection_form::ExtraKind::Text | connection_form::ExtraKind::Number => {
            let input = field
                .input
                .as_ref()
                .map(|state| {
                    let width = if spec.key.starts_with("tunnel.") {
                        gpui_kit::rems(14.)
                    } else {
                        gpui_kit::rems(9.)
                    };
                    Input::new(state)
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .w(width)
                })
                .expect("advanced text field owns an input");
            if spec.browse {
                let weak = weak.clone();
                let key = spec.key;
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(input)
                    .child(
                        Button::new(format!("connection-browse-{key}"))
                            .outline()
                            .with_size(gpui_kit::component::Size::Small)
                            .icon(Icon::new(AssetIcon::FolderOpen))
                            .on_click(move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.browse_connection_field(key, window, cx);
                                });
                            }),
                    )
                    .into_any_element()
            } else {
                input.into_any_element()
            }
        }
        connection_form::ExtraKind::Password => field
            .input
            .as_ref()
            .map(|state| {
                Input::new(state)
                    .with_size(ui::tokens::CONTROL_SIZE)
                    .w(gpui_kit::rems(9.))
                    .mask_toggle()
            })
            .expect("advanced password field owns an input")
            .into_any_element(),
        connection_form::ExtraKind::Choice => {
            connection_choice_control(field, weak, colors, cx)
        }
        connection_form::ExtraKind::Checkbox => {
            let checked = field.current_value(cx) == "true";
            let weak = weak.clone();
            let key = spec.key;
            if key == "advanced.readOnly" {
                Checkbox::new(format!("connection-advanced-{}-checkbox", spec.key))
                    .with_size(gpui_kit::component::Size::Small)
                    .checked(checked)
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(dialog) = this.connection_dialog.as_mut() {
                                if let Some(field) = dialog
                                    .fields
                                    .iter_mut()
                                    .find(|field| field.spec.key == key)
                                {
                                    field.value = checked.to_string();
                                }
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element()
            } else {
                crate::ui::controls::accent_switch(
                    format!("connection-advanced-{}-switch", spec.key),
                    spec.label,
                    checked,
                )
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(dialog) = this.connection_dialog.as_mut() {
                                if let Some(field) = dialog
                                    .fields
                                    .iter_mut()
                                    .find(|field| field.spec.key == key)
                                {
                                    field.value = checked.to_string();
                                }
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element()
            }
        }
        connection_form::ExtraKind::Info => div().into_any_element(),
    };
    let production = spec.key == "advanced.production";
    let mut row = h_flex().w_full().items_start().gap_4().py_3();
    if production {
        row = row
            .px_3()
            .rounded(px(ui::tokens::CONTROL_RADIUS))
            .border_1()
            .border_color(colors.danger.opacity(0.35))
            .bg(colors.danger.opacity(0.05));
    } else {
        row = row
            .border_b_1()
            .border_color(colors.border.opacity(0.55));
    }
    row.child(left).child(control).into_any_element()
}

fn connection_section_heading(
    title: &'static str,
    colors: gpui_kit::component::ThemeColor,
) -> gpui_kit::AnyElement {
    v_flex()
        .w_full()
        .pt_2()
        .gap_1()
        .child(
            Label::new(title)
                .text_sm()
                .text_color(colors.muted_foreground),
        )
        .into_any_element()
}

fn connection_extra_element(
    field_state: &connection_form::FormFieldState,
    _dialog: &NewConnectionDialog,
    weak: gpui_kit::WeakEntity<Omdb>,
    colors: gpui_kit::component::ThemeColor,
    cx: &App,
) -> gpui_kit::AnyElement {
    let spec = &field_state.spec;
    match spec.kind {
        connection_form::ExtraKind::Text | connection_form::ExtraKind::Number => {
            let input = field_state
                .input
                .as_ref()
                .map(|state| Input::new(state).with_size(ui::tokens::CONTROL_SIZE).w_full())
                .expect("text fields always own an input state")
                .into_any_element();
            let hint = if spec.key.starts_with("advanced.") {
                spec.hint
            } else {
                None
            };
            Field::new()
                .label(spec.label)
                .when_some(hint, |this, hint| this.description(hint))
                .child(input)
                .into_any_element()
        }
        connection_form::ExtraKind::Password => {
            let input = field_state
                .input
                .as_ref()
                .map(|state| {
                    Input::new(state)
                        .with_size(ui::tokens::CONTROL_SIZE)
                        .w_full()
                        .mask_toggle()
                })
                .expect("password fields always own an input state")
                .into_any_element();
            let hint = if spec.key.starts_with("advanced.") {
                spec.hint
            } else {
                None
            };
            Field::new()
                .label(spec.label)
                .when_some(hint, |this, hint| this.description(hint))
                .child(input)
                .into_any_element()
        }
        connection_form::ExtraKind::Info => v_flex()
            .w_full()
            .gap_1()
            .child(Label::new(spec.label).text_sm())
            .when_some(spec.hint, |this, hint| {
                this.child(
                    Label::new(hint)
                        .text_xs()
                        .text_color(colors.muted_foreground),
                )
            })
            .into_any_element(),
        connection_form::ExtraKind::Choice => {
            let selected = field_state.current_value(cx);
            let mut row = h_flex().w_full().flex_wrap().gap_2();
            for (value, label) in &spec.options {
                let active = selected == *value;
                let weak = weak.clone();
                let key = spec.key;
                let option = value.to_string();
                row = row.child(
                    Button::new(format!("connection-{}-{}", spec.key, value))
                        .outline()
                        .with_size(gpui_kit::component::Size::Small)
                        .label(*label)
                        .selected(active)
                        .border_color(if active {
                            colors.accent
                        } else {
                            colors.border
                        })
                        .bg(if active {
                            colors.secondary
                        } else {
                            colors.background
                        })
                        .on_click(move |_, window, cx| {
                            let option = option.clone();
                            let _ = weak.update(cx, |this, cx| {
                                if let Some(dialog) = this.connection_dialog.as_mut() {
                                    let next_port = match (key, option.as_str()) {
                                        ("gbase.version", "gbase8a") => Some(5258),
                                        ("gbase.version", "gbase8s") => Some(9088),
                                        ("gbase.version", "gbase8c") => Some(5432),
                                        _ => None,
                                    };
                                    if let Some(next_port) = next_port {
                                        let current = dialog
                                            .port
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .parse::<u16>()
                                            .unwrap_or(0);
                                        if matches!(current, 0 | 5258 | 9088 | 5432) {
                                            dialog.port.update(cx, |state, cx| {
                                                state.set_value(next_port.to_string(), window, cx)
                                            });
                                        }
                                    }
                                    if let Some(field) = dialog
                                        .fields
                                        .iter_mut()
                                        .find(|field| field.spec.key == key)
                                    {
                                        field.value = option;
                                    }
                                }
                                cx.notify();
                            });
                        }),
                );
            }
            let hint = if spec.key.starts_with("advanced.") {
                spec.hint
            } else {
                None
            };
            Field::new()
                .label(spec.label)
                .when_some(hint, |this, hint| this.description(hint))
                .child(row)
                .into_any_element()
        }
        connection_form::ExtraKind::Checkbox => {
            let checked = field_state.current_value(cx) == "true";
            let weak = weak.clone();
            let key = spec.key;
            let checkbox = Checkbox::new(format!("connection-{}-checkbox", spec.key))
                .with_size(gpui_kit::component::Size::Small)
                .checked(checked)
                .label(spec.label)
                .on_click(move |checked, _, cx| {
                    let checked = *checked;
                    let _ = weak.update(cx, |this, cx| {
                        if let Some(dialog) = this.connection_dialog.as_mut() {
                            if let Some(field) = dialog
                                .fields
                                .iter_mut()
                                .find(|field| field.spec.key == key)
                            {
                                field.value = checked.to_string();
                            }
                        }
                        cx.notify();
                    });
                });
            let hint = if spec.key.starts_with("advanced.") {
                spec.hint
            } else {
                None
            };
            v_flex()
                .w_full()
                .gap_1()
                .child(checkbox)
                .when_some(hint, |this, hint| {
                    this.child(
                        Label::new(hint)
                            .text_xs()
                            .text_color(colors.muted_foreground),
                    )
                })
                .into_any_element()
        }
    }
}

fn content_header(
    title: &'static str,
    description: gpui_kit::AnyElement,
    colors: gpui_kit::component::ThemeColor,
) -> gpui_kit::AnyElement {
    h_flex()
        .w_full()
        .h_9()
        .flex_none()
        .items_center()
        .gap_2()
        .px_3()
        .border_b_1()
        .border_color(colors.border)
        .child(Label::new(title).text_sm())
        .child(div().min_w_0().truncate().child(description))
        .into_any_element()
}
