use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, Size, ThemeColor};
use gpui_kit::prelude::*;
use gpui_kit::{px, App, ClickEvent, Window};

use super::tokens::{ICON_BUTTON, ICON_BUTTON_RADIUS};

/// Give a native `Button` the same 22px icon-only surface as [`icon_button`].
///
/// A menu trigger cannot be a plain div, so it keeps the native Button's popup
/// plumbing and takes only its geometry and hover wash from this module.
pub fn icon_button_control(button: Button, cx: &App, colors: ThemeColor) -> Button {
    let variant = ButtonCustomVariant::new(cx)
        .color(gpui_kit::transparent_black())
        .foreground(colors.muted_foreground)
        .hover(colors.sidebar_accent)
        .active(colors.sidebar_accent)
        .shadow(false);
    button
        .custom(variant)
        .with_size(Size::Size(px(ICON_BUTTON)))
        .w(gpui_kit::rems(ICON_BUTTON / 16.))
        .h(gpui_kit::rems(ICON_BUTTON / 16.))
}

/// One square icon button: titlebar and toolbar buttons share this so their
/// hit area, radius and hover fill cannot drift apart.
pub fn action_button(
    id: &'static str,
    child: gpui_kit::AnyElement,
    enabled: bool,
    colors: ThemeColor,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let variant = ButtonCustomVariant::from_colors(
        gpui_kit::transparent_black(),
        colors.foreground,
        colors.sidebar_accent,
        colors.sidebar_accent,
    );
    let button = Button::new(id)
        .custom(variant)
        .with_size(Size::Size(px(ICON_BUTTON)))
        .w(gpui_kit::rems(ICON_BUTTON / 16.))
        .h(gpui_kit::rems(ICON_BUTTON / 16.))
        .p_0()
        .justify_center()
        .rounded(px(ICON_BUTTON_RADIUS))
        .text_color(colors.foreground)
        .child(child);
    if enabled {
        button.on_click(on_click)
    } else {
        button.disabled(true).opacity(0.35)
    }
}

pub fn icon_button(
    id: &'static str,
    child: gpui_kit::AnyElement,
    colors: ThemeColor,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let variant = ButtonCustomVariant::from_colors(
        gpui_kit::transparent_black(),
        colors.foreground,
        colors.sidebar_accent,
        colors.sidebar_accent,
    );
    Button::new(id)
        .custom(variant)
        .with_size(Size::Size(px(ICON_BUTTON)))
        .w(gpui_kit::rems(ICON_BUTTON / 16.))
        .h(gpui_kit::rems(ICON_BUTTON / 16.))
        .p_0()
        .justify_center()
        .rounded(px(ICON_BUTTON_RADIUS))
        .text_color(colors.foreground)
        .child(child)
        .on_click(on_click)
}
