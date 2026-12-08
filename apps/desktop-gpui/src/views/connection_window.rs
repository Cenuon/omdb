//! The new/edit connection form, as its own window.
//!
//! The form state still lives on `Omdb` (the type picker and the form share
//! the same inputs, and saving reloads the main window). This view is a thin
//! host: it observes the main entity, renders the current step, and lets the
//! main window close it when the form is submitted or cancelled.

use crate::*;
use gpui_kit::Subscription;

const WINDOW_HEIGHT: f32 = 660.;
const WINDOW_MIN_WIDTH: f32 = 760.;
const WINDOW_MIN_HEIGHT: f32 = 520.;
const SIDEBAR_WIDTH: f32 = 200.;


pub(crate) struct ConnectionWindow {
    main: Entity<Omdb>,
    window_handle: Option<gpui_kit::AnyWindowHandle>,
    _observed: Subscription,
}

impl ConnectionWindow {
    fn new(main: Entity<Omdb>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observed = cx.observe(&main, |this, main, cx| {
            if main.read(cx).connection_dialog.is_none() {
                if let Some(handle) = this.window_handle {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    });
                }
            } else {
                cx.notify();
            }
        });
        let focus = main.read(cx).connection_dialog.as_ref().map(|dialog| {
            match dialog.step {
                ConnectionDialogStep::Pick => dialog.search.clone(),
                ConnectionDialogStep::Form => dialog.host.clone(),
            }
        });
        if let Some(input) = focus {
            input.update(cx, |state, cx| state.focus(window, cx));
        }
        // The window is only the type picker now. Closing it discards the
        // draft type selection; the form itself always lives in the dialog on
        // the main window, so there is no second unsaved-changes prompt here.
        window.on_window_should_close(cx, move |_, _| true);
        Self {
            main,
            window_handle: None,
            _observed: observed,
        }
    }
}

impl Render for ConnectionWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(crate::fonts::active(cx).secondary_ui_rem()));
        let colors = cx.theme().colors;
        let parts = self
            .main
            .update(cx, |main, cx| main.connection_dialog_parts(window, cx));
        let Some(parts) = parts else {
            return v_flex().size_full().bg(colors.background);
        };

        div()
            .relative()
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .text_sm()
            .child(
                h_flex()
                    .size_full()
                    .child(
                        div()
                            .w(px(SIDEBAR_WIDTH))
                            .flex_none()
                            .h_full()
                            .border_r_1()
                            .border_color(colors.border)
                            .child(parts.sidebar),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                div()
                                    .w_full()
                                    .flex_none()
                                    .child(parts.header),
                            )
                            .child(parts.body)
                            .child(
                                div()
                                    .w_full()
                                    .flex_none()
                                    .p_4()
                                    .border_t_1()
                                    .border_color(colors.border)
                                    .child(parts.footer),
                            ),
                    ),
            )
            .child(
                div()
                    .id("connection-titlebar-drag")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(ui::tokens::TITLEBAR_HEIGHT))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.start_window_move()
                    })
                    .on_click(|event, window, _| {
                        if event.click_count() >= 2 {
                            window.zoom_window();
                        }
                    })

            )

    }
}

impl Omdb {
    pub(crate) fn open_connection_window(
        &mut self,
        main_window: gpui_kit::WindowId,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.connection_window {
            if handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
            {
                return;
            }
        }
        let width = WINDOW_MIN_WIDTH;
        let min_width = WINDOW_MIN_WIDTH;
        let main = cx.entity();
        let main_for_window = main.clone();
        let glass = theme::active().is_glass;
        cx.defer(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(gpui_kit::TitlebarOptions {
                        title: None,
                        appears_transparent: true,
                        traffic_light_position: Some(gpui_kit::point(px(9.), px(13.))),
                    }),
                    app_owns_titlebar_drag: true,
                    focus: true,
                    show: true,
                    window_background: if glass {
                        gpui_kit::WindowBackgroundAppearance::Blurred
                    } else {
                        gpui_kit::WindowBackgroundAppearance::Opaque
                    },
                    window_bounds: Some(gpui_kit::WindowBounds::Windowed(
                        gpui_kit::Bounds::centered(
                            None,
                            gpui_kit::size(px(width), px(WINDOW_HEIGHT)),
                            cx,
                        ),
                    )),
                    window_min_size: Some(gpui_kit::size(
                        px(min_width),
                        px(WINDOW_MIN_HEIGHT),
                    )),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    theme::glass_to_window(&theme::active(), window);
                    let view = cx.new(|cx| ConnectionWindow::new(main_for_window.clone(), window, cx));
                    let handle = window.window_handle();
                    let _ = view.update(cx, |this, _| this.window_handle = Some(handle));
                    main.update(cx, |this, _| this.connection_window = Some(handle));
                    let main_for_close = main.clone();
                    cx.on_window_closed(move |cx, closed| {
                        if closed == handle.window_id() {
                            main_for_close.update(cx, |this, _| {
                                if this.connection_window == Some(handle) {
                                    this.connection_window = None;
                                }
                                // Moving from the picker window to the form dialog closes
                                // the picker while the connection state must survive.
                                if this
                                    .connection_dialog
                                    .as_ref()
                                    .is_some_and(|dialog| dialog.step == ConnectionDialogStep::Pick)
                                {
                                    this.connection_dialog = None;
                                }
                            });
                        } else if closed == main_window {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        }
                    })
                    .detach();
                    view
                },
            )
            .detach_and_log_err(cx);
        });
    }
}
