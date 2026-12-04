//! Design tokens shared by every screen.
//!
//! Ordinary type, spacing and control geometry now use GPUI's rem scale so the
//! interface follows the main-window font size. Only window chrome and the
//! icon-button hit target are named here; 1px hairlines and radii remain
//! physical pixels.

use gpui_kit::component::Size;

/// The one size every standard control (button, input, checkbox, select,
/// date/time field) uses.
pub const CONTROL_SIZE: Size = Size::Medium;

/// The one corner radius for interactive controls: tooltips, menus, inputs,
/// buttons, switches, selects and tags all use this exact value.
pub const CONTROL_RADIUS: f32 = 2.5;

/// The corner the OS draws on the window frame itself (~13pt on the macOS
/// window this app ships against). A floating surface that reads as part of
/// the window rather than a card on it — the theme picker — follows the same
/// curve, so its corner and the window's are one silhouette.
pub const WINDOW_RADIUS: f32 = 13.;

/// The hover box behind an icon-only button. Its width is rem-based at the
/// call site; this is the base value used to derive it.
pub const ICON_BUTTON: f32 = 22.;
/// Corner of that square.
pub const ICON_BUTTON_RADIUS: f32 = CONTROL_RADIUS;

/// The top window strip. It is taller than a tab row so the native traffic
/// lights have equal space above and below and the rail icons centre on them.
pub const TITLEBAR_HEIGHT: f32 = 44.;
/// Traffic lights sit inside this leading inset instead of over the toggle.
pub const TITLEBAR_LEADING_INSET: f32 = 78.;
/// The right-hand rail holding the settings and new-query glyphs. Both are
/// centred in a column this wide, so they share one vertical axis.
pub const RAIL_WIDTH: f32 = 40.;

pub const SIDEBAR_DEFAULT_WIDTH: f32 = 280.;
pub const SIDEBAR_MIN_WIDTH: f32 = 180.;
pub const SIDEBAR_MAX_WIDTH: f32 = 480.;
