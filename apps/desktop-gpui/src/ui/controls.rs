//! Shared desktop control primitives reused across tabs, dialogs and settings.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{FocusableExt as _, ThemeColor};

use crate::*;

/// Accent-tinted small switch matching dialog & settings active colors.
pub(crate) fn accent_switch(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    checked: bool,
) -> Switch {
    Switch::new(id.into())
        .accessibility_label(label.into())
        .checked(checked)
        .with_size(gpui_kit::component::Size::Small)
        .color(gpui_kit::Hsla::from(crate::theme::active().accent))
        .focus_ring(false)
}

/// Compact dropdown trigger with trailing chevron, paired with [`crate::ui::menu::compact_select_menu`].
pub(crate) fn compact_select(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    ghost: bool,
    min_width: Option<gpui_kit::Rems>,
    cx: &App,
) -> Button {
    let label: SharedString = label.into();
    let colors = cx.theme().colors;
    let mut btn = Button::new(id.into()).accessibility_label(label.clone()).px_2();
    btn = if ghost {
        btn.ghost().xsmall()
    } else {
        btn.outline().small()
    };
    if let Some(width) = min_width {
        btn = btn.min_w(width);
    }
    btn.child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .child(div().min_w_0().truncate().child(label))
            .child(
                div().flex_none().flex().items_center().child(
                    Icon::new(AssetIcon::ChevronsUpDown)
                        .with_size(px(12.))
                        .text_color(colors.muted_foreground),
                ),
            ),
    )
}

/// Borderless search header fused directly into the top of bordered list cards.
pub(crate) fn integrated_search_header(
    clear_id: &'static str,
    input: &Entity<InputState>,
    trailing: Option<gpui_kit::AnyElement>,
    on_clear: impl Fn(&mut Window, &mut App) + 'static,
    colors: ThemeColor,
    cx: &App,
) -> gpui_kit::Div {
    let has_text = !input.read(cx).value().is_empty();
    let clear_input = input.clone();
    h_flex()
        .w_full()
        .h_8()
        .items_center()
        .gap_2()
        .px_2p5()
        .border_b_1()
        .border_color(colors.border)
        .child(
            div().flex_none().flex().items_center().child(
                Icon::new(AssetIcon::Search)
                    .with_size(px(13.))
                    .text_color(colors.muted_foreground),
            ),
        )
        .child(
            div().flex_1().min_w_0().child(
                Input::new(input)
                    .appearance(false)
                    .bordered(false)
                    .small()
                    .text_xs()
                    .cleanable(false),
            ),
        )
        .when(has_text, |this| {
            this.child(
                Button::new(clear_id)
                    .ghost()
                    .xsmall()
                    .icon(
                        Icon::new(AssetIcon::X)
                            .with_size(px(12.))
                            .text_color(colors.muted_foreground),
                    )
                    .on_click(move |_, window, cx| {
                        clear_input.update(cx, |state, cx| {
                            state.set_value("", window, cx);
                        });
                        on_clear(window, cx);
                    }),
            )
        })
        .when_some(trailing, |this, trailing| {
            this.child(
                div()
                    .flex_none()
                    .pl_2()
                    .border_l_1()
                    .border_color(colors.border.opacity(0.6))
                    .child(trailing),
            )
        })
}

/// Unified semantic status badge backed by `gpui_kit::component::tag::Tag`.
pub(crate) fn status_tag(
    text: impl Into<SharedString>,
    color: Hsla,
    colors: ThemeColor,
) -> gpui_kit::AnyElement {
    Tag::custom(color.opacity(0.16), colors.foreground, color.opacity(0.42))
        .with_size(gpui_kit::component::Size::XSmall)
        .rounded(px(ui::tokens::CONTROL_RADIUS))
        .child(div().text_xs().whitespace_nowrap().child(text.into()))
        .into_any_element()
}
