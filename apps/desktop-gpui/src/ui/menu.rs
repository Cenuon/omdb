use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::ActiveTheme;
use gpui_kit::{px, Context};

/// The single source of truth for every popup menu: same font, same size as
/// the tab context menu.
pub fn app_menu(menu: PopupMenu, cx: &mut Context<PopupMenu>) -> PopupMenu {
    // Width follows the labels, like the reference: call sites that pass their
    // own `min_w` still win, but the default reserves nothing extra.
    menu.font_family(cx.theme().font_family.clone())
        .text_size(px(cx.theme().font_size.as_f32() * 0.875))
        // The reference menu is 174px wide; keep the floor just above the
        // longest Chinese label and a submenu arrow, and cap a long label
        // before it stretches the card across the window.
        .min_w(px(190.))
        .max_w(px(330.))
        // Lists longer than the window (the theme picker, big object menus)
        // scroll inside a bounded menu instead of running off the screen.
        .scrollable(true)
}

/// Compact single-selection menu matching native Settings select popups:
/// rows stay tight around labels, and the active option renders a trailing
/// checkmark on the right instead of reserving an empty left icon gutter.
pub fn compact_select_menu(menu: PopupMenu, cx: &mut Context<PopupMenu>) -> PopupMenu {
    menu.font_family(cx.theme().font_family.clone())
        .text_size(px(cx.theme().font_size.as_f32() * 0.875))
        .check_side(gpui_kit::component::Side::Right)
        .min_w(px(136.))
        .max_w(px(260.))
        .scrollable(true)
}
