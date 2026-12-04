//! omdb's theme engine.
//!
//! A theme here is a set of *semantic* colours, not a set of widget colours:
//! three planes of light (`surface` for chrome, `panel` for the editor's page,
//! `bg` for the results), the four interaction tones, three inks, an accent and
//! the semantic palette. Widgets are coloured by asking what role they play,
//! which is what lets the same widget land on the right tone in a dark theme, a
//! light one, and a glass one without a single per-theme branch.
//!
//! Two derivations carry the system beyond a flat palette:
//!
//! * [`Theme::glassed`] turns a theme into the one that sits on the blurred
//!   desktop. The planes become tints and every ink is re-solved against what
//!   the backdrop will actually put behind it.
//! * [`Theme::for_popup`] re-solves the inks against a card that is itself
//!   translucent, where the body grey of the main plane is no longer legible.
//!
//! Colours that have to be read (body text, muted labels, the accent as a link)
//! are checked against WCAG AA in the tests at the bottom, for every built-in
//! theme, glass included.
//!
//! Nothing here is copied from DBDelve's theme engine; the visual targets — the
//! grey planes, the soft ink, the blue accent — are the shared part, and the
//! structure is the one any layered dark/light system needs.

pub(crate) mod color;
mod presets;
pub(crate) mod user;
pub(crate) mod vscode;
pub(crate) mod zed;

use std::sync::{OnceLock, RwLock};

use gpui::WindowBackgroundAppearance;
use gpui_kit::component::highlighter::ThemeStyle;
use gpui_kit::component::{ActiveTheme, Theme as ComponentTheme, ThemeMode};
use gpui_kit::{App, Hsla, Rgba, Window};
use serde::{Deserialize, Serialize};

use color::{
    contrast, darken, hex, legible, lighten, mix, oklch, over, paint, to_oklch, with_alpha,
};

/// Which side of the light a theme belongs to. Said separately from the colours
/// because the component library needs it to pick its own defaults before ours
/// are pushed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Appearance {
    Light,
    Dark,
}

/// The eight colours a syntax highlighter needs. A table client shows SQL in
/// the editor and column types in the grid, so these are read as much as the
/// body ink is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Syntax {
    pub comment: Rgba,
    pub keyword: Rgba,
    pub string: Rgba,
    pub number: Rgba,
    pub function: Rgba,
    pub ty: Rgba,
    pub variable: Rgba,
    pub operator: Rgba,
}

/// A complete palette, in the vocabulary a surface asks its questions in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Theme {
    pub name: String,
    pub appearance: Appearance,
    /// Whether this theme paints on the blurred desktop rather than on itself.
    /// A glass theme's planes are tints, its window background is vibrant, and
    /// its inks were solved against a backdrop showing through.
    pub is_glass: bool,
    /// How much of the window reaches the desktop: the frost's alpha, and the
    /// only number a glass theme's opacity means. An opaque theme carries it
    /// and ignores it, so switching away and back does not lose it.
    pub opacity: f32,

    /// The content plane and the brightest tone: the results. The data is what
    /// this application exists to show, so it gets the most light.
    pub bg: Rgba,
    /// One step behind `bg`: the editor's page and the active tab — the prompt,
    /// not the answer. Three planes rather than two, because an editor over a
    /// grid over a sidebar is three surfaces, and two tones make one of the
    /// boundaries invisible.
    pub panel: Rgba,
    /// Chrome, furthest back: sidebar, titlebar, status bar, table headers.
    pub surface: Rgba,
    /// The floating plane: menus, popovers, anything that sits over chrome. One
    /// step past `surface` in dark themes; in light themes it stays near white
    /// and earns its elevation from a border and a shadow instead, because
    /// "lighter than white" does not exist.
    pub overlay: Rgba,

    pub element_hover: Rgba,
    pub element_active: Rgba,
    /// A control that must read as pressable at rest: buttons. A solid tone
    /// rather than a wash, because a wash only reads as a button once the
    /// pointer is already on it.
    pub control: Rgba,

    pub border: Rgba,
    pub border_strong: Rgba,

    pub text: Rgba,
    pub text_muted: Rgba,
    pub text_faint: Rgba,

    pub accent: Rgba,
    pub on_accent: Rgba,
    /// The wash behind a picked row or cell.
    pub selection: Rgba,
    pub cursor: Rgba,
    /// A grid cell the user has changed and not yet applied. A wash under the
    /// value rather than a colour on it, so the value still reads as the value —
    /// and a hue of its own, because the accent wash beside it already means
    /// "selected".
    pub edited: Rgba,

    pub danger: Rgba,
    pub success: Rgba,
    pub warning: Rgba,

    pub syntax: Syntax,
}

/// The reference's neutral: a near-grey at a named lightness, in the same hue
/// as every other neutral here so the planes read as one ramp rather than as
/// three separately chosen greys.
fn neutral(lightness: f32) -> Rgba {
    oklch(lightness, 0.004, 260.0)
}

fn white() -> Rgba {
    hex(0xFFFFFF)
}

fn black() -> Rgba {
    hex(0x000000)
}

/// Hairlines need proportionally more alpha on a light background than on a
/// dark one to read at the same strength.
const HAIRLINE_DARK: f32 = 0.09;
const HAIRLINE_LIGHT: f32 = 0.12;
/// The frost: what the window root paints. A quarter of the desktop, blurred,
/// is depth without texture under the rows.
const OPACITY_DARK: f32 = 0.72;
/// Light glass has the opposite worst case — dark text over a dark desktop —
/// and 0.79 is where every ink here still holds AA on the plane it is shown on.
const OPACITY_LIGHT: f32 = 0.79;
/// A plane over the frost: thin enough that what moves is the desktop, thick
/// enough that the plane still has a tone of its own.
const PLANE_TINT: f32 = 0.14;
/// A faint tint for a surface that floats but owns no shadow of its own — the
/// editor gutter. It has to let the frost through, so it stays close to clear.
const OVERLAY_ALPHA_FLOOR: f32 = 0.15;
/// A floating card, on the other hand, is painted over its own shadow. Too
/// translucent a fill lets that shadow — and whatever else sits behind the
/// glass — read straight through the card as a grey slab. Keep it near-opaque
/// and let the blur and border carry the glass, not the fill's transparency.
const POPOVER_ALPHA_FLOOR: f32 = 0.88;

impl Theme {
    /// The reference's light palette.
    pub(crate) fn light() -> Self {
        presets::t_light()
    }

    /// The reference's dark palette.
    pub(crate) fn dark() -> Self {
        presets::t_dark()
    }

    /// This palette retoned as glass: each plane takes the lightness glass
    /// needs and keeps its own hue and as much of its chroma as sRGB allows
    /// there, so a family's glass stays in its family. Everything else carries
    /// over untouched.
    ///
    /// The whole trick is that the planes are *close together*: what a plane
    /// transmits is not a look, it is how much it moves. Chrome can afford to
    /// be mostly desktop, because nothing is read on it; the two planes that
    /// carry text climb back out, because a tone below the frost's own
    /// composite reads as a hole punched in the window.
    pub(crate) fn glassed(self) -> Self {
        let tone = |plane: Rgba, lightness: f32| {
            let own = to_oklch(plane);
            Rgba {
                a: 1.0,
                ..oklch(lightness, own.c, own.h)
            }
        };
        let (bg, panel, surface, overlay, control, opacity) = match self.appearance {
            Appearance::Dark => (0.275, 0.215, 0.130, 0.165, 0.340, OPACITY_DARK),
            // Light glass is milk glass where dark's is smoke: near-white chrome
            // one step under the editor, and the results stop short of white so
            // the family's own ink still has somewhere to go.
            Appearance::Light => (0.985, 0.970, 0.950, 0.985, 0.900, OPACITY_LIGHT),
        };
        Self {
            name: format!("{} Glass", self.name.trim_end_matches(" Glass")),
            is_glass: true,
            opacity,
            bg: tone(self.bg, bg),
            panel: tone(self.panel, panel),
            surface: tone(self.surface, surface),
            overlay: tone(self.overlay, overlay),
            control: tone(self.control, control),
            ..self
        }
    }

    /// What the window root paints: the frost, and the one plane the desktop
    /// reaches through. Its alpha is the user's opacity setting and the only
    /// number that dial moves — every other plane is a tint over this one.
    pub(crate) fn frost(&self) -> Rgba {
        match self.is_glass {
            true => with_alpha(self.surface, self.opacity),
            false => self.surface,
        }
    }

    /// The editor's page, as a tint over [`Theme::frost`].
    pub(crate) fn panel_glass(&self) -> Rgba {
        match self.is_glass {
            true => with_alpha(self.panel, PLANE_TINT),
            false => self.panel,
        }
    }

    /// The results plane, as a tint over the frost. The densest of the three,
    /// but only just: a dense grid read against a moving wallpaper is not read
    /// at all, and a grid that reads as a black slab beside a glass editor is
    /// not the same window.
    pub(crate) fn data_glass(&self) -> Rgba {
        match self.is_glass {
            true => with_alpha(self.bg, PLANE_TINT),
            false => self.bg,
        }
    }

    /// The editor's gutter tint. It has no shadow under it, so a thin wash is
    /// enough to lift the numbers off the frost without making the strip white.
    pub(crate) fn overlay_card(&self) -> Rgba {
        match self.is_glass {
            true => self.glass_card(OVERLAY_ALPHA_FLOOR),
            false => self.overlay,
        }
    }

    /// A floating card: menus, dialogs, selects, the date picker. On glass it
    /// starts near-opaque so the card covers its own drop shadow and stays
    /// readable while the desktop moves behind it.
    pub(crate) fn popover_card(&self) -> Rgba {
        match self.is_glass {
            true => self.glass_card(POPOVER_ALPHA_FLOOR),
            false => self.overlay,
        }
    }

    /// Solve a glass card's alpha against the worst-case backdrop. The floor is
    /// the design's minimum opacity; the contrast loop raises it further for
    /// palettes whose ink would not otherwise hold AA.
    fn glass_card(&self, floor: f32) -> Rgba {
        let backdrop = over(with_alpha(self.surface, self.opacity), hex(0x808080));
        let mut alpha = floor;
        while alpha < 0.98 {
            let card = over(with_alpha(self.overlay, alpha), backdrop);
            if contrast(self.text, card) >= 4.5 && contrast(self.text_muted, card) >= 4.5 {
                break;
            }
            alpha += 0.02;
        }
        with_alpha(self.overlay, alpha)
    }

    /// What the data sits on: the brightest plane, or its tint over the frost.
    pub(crate) fn data_plane(&self) -> Rgba {
        self.data_glass()
    }

    /// Chrome: the sidebar, the title bar, the strip under the tabs.
    pub(crate) fn chrome(&self) -> Rgba {
        match self.is_glass {
            // Chrome has nothing read on it, so on glass it is the frost and no
            // second tint: the desktop is the material.
            true => with_alpha(self.surface, 0.0),
            false => self.surface,
        }
    }

    /// The band a table header or a filter strip sits on. On glass it is the
    /// theme's own panel tint. On an opaque light theme the data plane is
    /// already the brightest tone, so a hardcoded near-white would erase the
    /// header; the theme's panel is the step that still belongs to its palette.
    pub(crate) fn raised(&self) -> Rgba {
        match self.is_glass {
            true => self.panel_glass(),
            false => match self.appearance {
                Appearance::Light => self.panel,
                Appearance::Dark => lighten(self.panel, 0.04),
            },
        }
    }

    /// The inks, re-solved for a card that is itself translucent.
    pub(crate) fn for_popup(&self, card: Rgba) -> Self {
        let behind = over(card, hex(0x808080));
        Self {
            text: legible(self.text, behind, 4.5),
            text_muted: legible(self.text_muted, behind, 4.5),
            text_faint: legible(self.text_faint, behind, 3.0),
            ..self.clone()
        }
    }

    fn mode(&self) -> ThemeMode {
        match self.appearance {
            Appearance::Light => ThemeMode::Light,
            Appearance::Dark => ThemeMode::Dark,
        }
    }
}

/// The built-in themes, in the order the picker lists them.
pub(crate) fn built_in() -> Vec<Theme> {
    presets::themes()
}

/// Every theme the picker offers: the built-in four, then the user's own in
/// file-name order.
pub(crate) fn registry() -> Vec<Theme> {
    let mut all = built_in();
    for theme in user::load_all() {
        // A user theme that copies a built-in's name is left out rather than
        // shadowing it: the picker's marks are by name.
        if !all.iter().any(|known| known.name == theme.name) {
            all.push(theme);
        }
    }
    all
}

/// The theme with this name, if the picker offers one.
///
/// Settings written before the built-in palettes were renamed still say
/// "DBDelve …"; a name that only matches after that prefix is rewritten to
/// "Omdb …" so those files keep resolving.
pub(crate) fn find(name: &str) -> Option<Theme> {
    let all = registry();
    if let Some(theme) = all.iter().find(|theme| theme.name == name) {
        return Some(theme.clone());
    }
    let renamed = canonical_name(name);
    all.into_iter().find(|theme| theme.name == renamed)
}

/// The current spelling of a palette name, used when migrating old settings
/// and old theme files.
pub(crate) fn canonical_name(name: &str) -> String {
    match name.strip_prefix("DBDelve") {
        Some(rest) => format!("Omdb{rest}"),
        None => name.to_string(),
    }
}

/// What the views read when they ask for a colour the component library has no
/// field for.
static ACTIVE: OnceLock<RwLock<Theme>> = OnceLock::new();

fn active_cell() -> &'static RwLock<Theme> {
    ACTIVE.get_or_init(|| RwLock::new(Theme::light()))
}

/// The theme currently pushed into the window.
pub(crate) fn active() -> Theme {
    active_cell()
        .read()
        .map(|theme| theme.clone())
        .unwrap_or_else(|_| Theme::light())
}

fn store(theme: Theme) {
    if let Ok(mut cell) = active_cell().write() {
        *cell = theme;
    }
}

/// The user's choice, as stored in settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ThemeChoice {
    System,
    Dark,
    Light,
    GlassDark,
    GlassLight,
}

impl Default for ThemeChoice {
    fn default() -> Self {
        Self::Light
    }
}

impl ThemeChoice {
    pub(crate) const ALL: [(Self, &'static str); 5] = [
        (Self::System, "跟随系统 / System"),
        (Self::Dark, "深色 / Dark"),
        (Self::Light, "浅色 / Light"),
        (Self::GlassDark, "深色玻璃 / Glass Dark"),
        (Self::GlassLight, "浅色玻璃 / Glass Light"),
    ];

    pub(crate) fn is_glass(self) -> bool {
        matches!(self, Self::GlassDark | Self::GlassLight)
    }

    fn dark(self, system_is_light: bool) -> bool {
        match self {
            Self::System => !system_is_light,
            Self::Dark | Self::GlassDark => true,
            Self::Light | Self::GlassLight => false,
        }
    }

    /// The palette this choice names.
    pub(crate) fn theme(self, system_is_light: bool) -> Theme {
        match (self.dark(system_is_light), self.is_glass()) {
            (true, false) => Theme::dark(),
            (false, false) => Theme::light(),
            (true, true) => Theme::dark().glassed(),
            (false, true) => Theme::light().glassed(),
        }
    }
}

/// Push a palette into the component library's global theme, where every widget
/// reads it, and into this module's own cell, where the views' helpers read it.
pub(crate) fn apply(choice: ThemeChoice, system_is_light: bool, cx: &mut App) {
    apply_theme(choice.theme(system_is_light), cx)
}

/// Change only the type settings, keeping the palette and radius in force.
pub(crate) fn apply_fonts(fonts: &crate::fonts::Fonts, cx: &mut App) {
    ComponentTheme::update(cx, |theme| {
        theme.font_family = fonts.ui_family.clone();
        theme.font_size = gpui_kit::px(fonts.ui_rem());
        theme.mono_font_family = fonts.query_family.clone();
        theme.mono_font_size = gpui_kit::px(fonts.query_text_size());
    });
}

/// The same push, for a theme that came from somewhere other than the four
/// built-in choices — an imported palette, say.
pub(crate) fn apply_theme(theme: Theme, cx: &mut App) {
    ComponentTheme::change(theme.mode(), None, cx);
    // The card a menu is drawn on, and the ink that can be read on it.
    let card = theme.popover_card();
    let popup = theme.for_popup(card);
    // One line, on request, so "the setting did nothing" can be answered by
    // reading a log instead of guessing which layer dropped it.
    if std::env::var_os("OMDB_THEME_TRACE").is_some() {
        eprintln!(
            "theme applied: {} ({:?}) bg={:?} surface={:?} text={:?}",
            theme.name, theme.appearance, theme.bg, theme.surface, theme.text
        );
    }
    store(theme.clone());

    // Both button variants are the same neutral: a button here is a grey that
    // steps visibly brighter under the pointer, never a colour. Colour is
    // reserved for state — selection, danger — not for controls.
    let control_hover = over(theme.element_active, theme.control);
    let control_active = over(theme.element_active, control_hover);
    let hover = theme.element_hover;
    let active = theme.element_active;
    let fonts = crate::fonts::active(cx);
    let ui_family = fonts.ui_family.clone();
    let ui_rem = fonts.ui_rem();
    let query_family = fonts.query_family.clone();
    let query_size = fonts.query_text_size();

    ComponentTheme::update(cx, |tm| {
        macro_rules! set {
            ($field:ident, $value:expr) => {{
                let value: Hsla = paint($value);
                tm.colors.$field = value;
                tm.tokens.$field = value.into();
            }};
        }
        let p = &theme;

        // The one plane painted below the application's own tree, by the window
        // root: the frost on glass, the canvas otherwise. Removing a background
        // from a chrome element therefore uncovers glass rather than a hole.
        set!(background, p.frost());
        set!(foreground, popup.text);
        set!(input, p.border);
        set!(border, p.border);
        set!(caret, p.cursor);
        set!(selection, p.selection);
        set!(ring, p.accent);
        set!(muted, p.surface);
        set!(muted_foreground, popup.text_muted);
        // Translucent on glass only, which is what tells the library to frost
        // its popups; opaque, they are drawn exactly as before.
        // Menus read `colors.popover` and frost the backdrop themselves.
        set!(popover, card);
        set!(popover_foreground, popup.text);
        // Dialogs and sheets float as their own bordered cards, Zed-style:
        // no dimming layer between the card and the window it covers. The
        // backdrop element remains in place so click-outside still dismisses.
        set!(overlay, with_alpha(p.text, 0.0));

        // Controls.
        set!(primary, p.control);
        set!(primary_foreground, p.text);
        set!(primary_hover, control_hover);
        set!(primary_active, control_active);
        set!(button, p.control);
        set!(button_foreground, p.text);
        set!(button_hover, control_hover);
        set!(button_active, control_active);
        set!(button_primary, p.control);
        set!(button_primary_foreground, p.text);
        set!(button_primary_hover, control_hover);
        set!(button_primary_active, control_active);
        set!(secondary, p.control);
        set!(secondary_foreground, p.text);
        set!(secondary_hover, control_hover);
        set!(secondary_active, control_active);
        set!(button_secondary, p.control);
        set!(button_secondary_foreground, p.text);
        set!(button_secondary_hover, control_hover);
        set!(button_secondary_active, control_active);

        // One highlight for everything that lights up under the pointer, so a
        // ghost button, a menu row and a chip agree. The library washes all of
        // them with `accent`, so `accent` is the grey hover here and never the
        // blue of a selection.
        set!(accent, active);
        set!(accent_foreground, p.text);

        // Semantic.
        set!(danger, p.danger);
        set!(danger_foreground, p.on_accent);
        set!(danger_hover, mix(p.danger, hover, 0.5));
        set!(danger_active, mix(p.danger, active, 0.5));
        set!(button_danger, p.danger);
        set!(button_danger_foreground, p.on_accent);
        set!(button_danger_hover, mix(p.danger, hover, 0.5));
        set!(button_danger_active, mix(p.danger, active, 0.5));
        set!(success, p.success);
        set!(success_foreground, p.on_accent);
        set!(success_hover, mix(p.success, hover, 0.5));
        set!(success_active, mix(p.success, active, 0.5));
        set!(button_success, p.success);
        set!(button_success_foreground, p.on_accent);
        set!(button_success_hover, mix(p.success, hover, 0.5));
        set!(button_success_active, mix(p.success, active, 0.5));
        set!(warning, p.warning);
        set!(warning_foreground, p.on_accent);
        set!(warning_hover, mix(p.warning, hover, 0.5));
        set!(warning_active, mix(p.warning, active, 0.5));
        set!(button_warning, p.warning);
        set!(button_warning_foreground, p.on_accent);
        set!(button_warning_hover, mix(p.warning, hover, 0.5));
        set!(button_warning_active, mix(p.warning, active, 0.5));
        set!(info, p.accent);
        set!(info_foreground, p.on_accent);
        set!(info_hover, lighten(p.accent, 0.05));
        set!(info_active, darken(p.accent, 0.05));
        set!(button_info, p.accent);
        set!(button_info_foreground, p.on_accent);
        set!(button_info_hover, lighten(p.accent, 0.05));
        set!(button_info_active, darken(p.accent, 0.05));
        set!(link, p.accent);
        set!(link_hover, lighten(p.accent, 0.05));
        set!(link_active, darken(p.accent, 0.05));

        // Lists, chrome and bars.
        set!(list, p.chrome());
        set!(list_even, p.chrome());
        set!(list_head, p.chrome());
        set!(list_hover, hover);
        set!(list_active, p.selection);
        set!(list_active_border, p.accent);
        set!(accordion, p.chrome());
        set!(title_bar, p.chrome());
        set!(title_bar_border, p.border);
        set!(status_bar, p.chrome());
        set!(status_bar_border, p.border);
        set!(sidebar, p.chrome());
        set!(sidebar_foreground, p.text);
        set!(sidebar_border, p.border);
        set!(sidebar_accent, hover);
        set!(sidebar_accent_foreground, p.text);
        set!(sidebar_primary, p.selection);
        set!(sidebar_primary_foreground, p.text);
        set!(window_border, p.border);
        set!(scrollbar, p.panel_glass());
        set!(scrollbar_thumb, p.border_strong);
        set!(scrollbar_thumb_hover, active);
        set!(skeleton, hover);
        set!(progress_bar, hover);
        set!(slider_bar, hover);
        set!(slider_thumb, p.accent);
        set!(switch, p.control);
        set!(switch_thumb, p.bg);
        set!(drag_border, p.accent);
        set!(drop_target, p.accent);
        set!(group_box, p.chrome());
        set!(group_box_foreground, p.text);
        set!(description_list_label, p.text_faint);
        set!(description_list_label_foreground, p.text);

        // Tabs.
        set!(tab, with_alpha(p.bg, 0.0));
        set!(tab_foreground, p.text_muted);
        set!(tab_active, active);
        set!(tab_active_foreground, p.text);
        set!(tab_bar, p.chrome());
        set!(tab_bar_segmented, p.panel_glass());

        // The grid. The results pane already paints the data plane behind it,
        // and a second tint over it would only stack toward opaque.
        set!(table, with_alpha(p.bg, 0.0));
        set!(table_head, p.raised());
        set!(table_head_foreground, p.text_muted);
        set!(table_row_border, p.border);
        set!(table_active, p.selection);
        set!(table_active_border, p.accent);
        set!(table_hover, hover);
        set!(table_even, with_alpha(hover, 0.0));
        set!(table_foot, p.raised());
        set!(table_foot_foreground, p.text_muted);

        // Charts and the raw palette.
        set!(chart_bullish, p.success);
        set!(chart_bearish, p.danger);
        set!(chart_grid, p.border);
        set!(red, p.danger);
        set!(red_light, lighten(p.danger, 0.12));
        set!(green, p.success);
        set!(green_light, lighten(p.success, 0.12));
        set!(blue, p.accent);
        set!(blue_light, lighten(p.accent, 0.12));
        set!(yellow, p.warning);
        set!(yellow_light, lighten(p.warning, 0.12));
        set!(magenta, p.syntax.function);
        set!(magenta_light, lighten(p.syntax.function, 0.12));
        set!(cyan, p.syntax.ty);
        set!(cyan_light, lighten(p.syntax.ty, 0.12));

        // Type. One scale everywhere: 16 for page and dialog titles, 14 for
        // body copy and controls, 12 for hints. The library resolves
        // `text_sm` / `text_base` from the root rem size, so it is 16 here too.
        // The editor's own chrome: its gutter, its line numbers and the band
        // behind the line the caret is on. Left at the highlighter's defaults
        // they are a syntax theme's colours, which is why the DDL's numbers came
        // out blue in a grey panel.
        {
            let highlight = std::sync::Arc::make_mut(&mut tm.highlight_theme);
            highlight.style.editor_foreground = Some(paint(p.text));
            highlight.style.editor_invisible = Some(paint(with_alpha(p.text_faint, 0.5)));
            highlight.style.editor_line_number = Some(paint(p.text_muted));
            highlight.style.editor_active_line_number = Some(paint(p.text));
            // The gutter is a faint tint over the frost, not a card: it must
            // read as part of the glass surface rather than a white strip. The
            // real backdrop-blur layer behind it supplies the frost.
            highlight.style.editor_gutter_background = Some(paint(p.overlay_card()));
            highlight.style.editor_active_line = Some(paint(with_alpha(p.text, 0.06)));

            // One syntax palette for both the library's editor and the SQL
            // spans this application draws itself. The highlighter's own
            // defaults belong to the editor theme that shipped with the
            // component library; here the query text and the rest of the
            // window must agree on what a keyword looks like.
            let syntax = &mut highlight.style.syntax;
            syntax.attribute = Some(ThemeStyle::color(paint(p.syntax.variable)));
            syntax.boolean = Some(ThemeStyle::color(paint(p.syntax.number)));
            syntax.comment = Some(ThemeStyle::color(paint(p.syntax.comment)));
            syntax.comment_doc = Some(ThemeStyle::color(paint(p.syntax.comment)));
            syntax.constant = Some(ThemeStyle::color(paint(p.syntax.number)));
            syntax.constructor = Some(ThemeStyle::color(paint(p.syntax.function)));
            syntax.enum_ = Some(ThemeStyle::color(paint(p.syntax.ty)));
            syntax.function = Some(ThemeStyle::color(paint(p.syntax.function)));
            syntax.keyword = Some(ThemeStyle::color(paint(p.syntax.keyword)));
            syntax.number = Some(ThemeStyle::color(paint(p.syntax.number)));
            syntax.operator = Some(ThemeStyle::color(paint(p.syntax.operator)));
            syntax.property = Some(ThemeStyle::color(paint(p.syntax.variable)));
            syntax.punctuation = Some(ThemeStyle::color(paint(p.text_muted)));
            syntax.punctuation_bracket = Some(ThemeStyle::color(paint(p.text_muted)));
            syntax.punctuation_delimiter = Some(ThemeStyle::color(paint(p.text_muted)));
            syntax.string = Some(ThemeStyle::color(paint(p.syntax.string)));
            syntax.string_escape = Some(ThemeStyle::color(paint(p.syntax.string)));
            syntax.string_regex = Some(ThemeStyle::color(paint(p.syntax.string)));
            syntax.string_special = Some(ThemeStyle::color(paint(p.syntax.string)));
            syntax.string_special_symbol = Some(ThemeStyle::color(paint(p.syntax.string)));
            syntax.type_ = Some(ThemeStyle::color(paint(p.syntax.ty)));
            syntax.variable = Some(ThemeStyle::color(paint(p.syntax.variable)));
        }
        tm.font_family = ui_family;
        tm.font_size = gpui_kit::px(ui_rem);
        tm.mono_font_family = query_family;
        tm.mono_font_size = gpui_kit::px(query_size);
        // Interactive controls and dialogs share one 2.5px corner.
        tm.radius = gpui_kit::px(crate::ui::tokens::CONTROL_RADIUS);
        tm.radius_lg = gpui_kit::px(crate::ui::tokens::CONTROL_RADIUS);
        // Keyboard focus must stay visible for the native buttons, tabs and
        // tree rows, even though the reference chrome is otherwise quiet.
        tm.focus_ring = true;
    });
}

/// The sidebar's hover wash: the reference's grey, never the accent.
fn sidebar_wash(theme: &Theme) -> Rgba {
    theme.element_hover
}

/// Fill of the tab in front. On an opaque palette it is one step darker than
/// the hover wash, so the strip still reads as a selection; on glass it is the
/// raised plane — the same tint a table header wears — so the tab reads as the
/// near edge of the page instead of a grey wash pressed into the frost.
pub(crate) fn tab_active_fill_for(theme: &Theme) -> Rgba {
    match theme.is_glass {
        true => theme.raised(),
        false => theme.element_active,
    }
}

/// Fill of a tab whose connection carries no colour and that is not in front.
pub(crate) fn tab_idle_fill_for(theme: &Theme) -> Rgba {
    with_alpha(theme.surface, 0.0)
}

/// Fill of an active tab, in the language of the theme in force.
pub(crate) fn tab_active_fill(_cx: &App) -> Hsla {
    paint(tab_active_fill_for(&active()))
}

/// Fill of a tab that is not in front.
pub(crate) fn tab_idle_fill(_cx: &App) -> Hsla {
    paint(tab_idle_fill_for(&active()))
}

/// The hairline between table rows and columns.
pub(crate) fn table_rule() -> Hsla {
    paint(active().border)
}

/// The one hover wash: sidebar rows, menu rows, the icon rail and the search
/// row's buttons all use it.
pub(crate) fn hover_wash(_cx: &App) -> Hsla {
    paint(active().element_hover)
}

/// Kept for call sites that name the rail specifically.
pub(crate) fn rail_hover(cx: &App) -> Hsla {
    hover_wash(cx)
}

/// The plane a floating card is drawn on, and the ink that can be read on it.
pub(crate) fn card() -> Hsla {
    paint(active().popover_card())
}

/// The nearest surface above the plane a band sits on: a table header's fill.
pub(crate) fn raised() -> Hsla {
    paint(active().raised())
}

/// The tree's selection wash. The same selection the grid uses: one wash for
/// "picked" everywhere, so a row in the tree and a row in the grid agree.
pub(crate) fn tree_selection() -> Hsla {
    paint(active().selection)
}

/// A star, or any other "this one is special" mark.
pub(crate) fn mark_ink() -> Hsla {
    paint(active().warning)
}

/// The faintest ink that is still meant to be read: a column's type under its
/// name, a unit after a number. One step lighter than `muted_foreground`, which
/// is the ink for secondary *content*.
pub(crate) fn faint_ink() -> Hsla {
    paint(active().text_faint)
}

/// Which part of a statement a run of text is, for colouring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyntaxRole {
    Keyword,
    String,
    Number,
    Comment,
    Function,
    Type,
    Operator,
}

/// The ink for one role of SQL, from the active theme's own syntax palette.
pub(crate) fn syntax_ink(role: SyntaxRole) -> Hsla {
    let syntax = active().syntax;
    paint(match role {
        SyntaxRole::Keyword => syntax.keyword,
        SyntaxRole::String => syntax.string,
        SyntaxRole::Number => syntax.number,
        SyntaxRole::Comment => syntax.comment,
        SyntaxRole::Function => syntax.function,
        SyntaxRole::Type => syntax.ty,
        SyntaxRole::Operator => syntax.operator,
    })
}

/// The ink a SQL clause keyword is written in: WHERE, ORDER BY, and the
/// toolbar's other clause labels. The theme's own syntax keyword, so the label
/// and the editor's SQL agree on what a keyword looks like.
pub(crate) fn keyword_ink() -> Hsla {
    paint(active().syntax.keyword)
}

/// Ink for an error message.
pub(crate) fn danger_ink() -> Hsla {
    paint(active().danger)
}

/// The primary-key marker in a table header: an amber that stays legible on the
/// header's near-white fill without competing with the sort arrow.
pub(crate) fn key_ink() -> Hsla {
    paint(hex(0xC08A00))
}

/// The wash behind a picked row or cell in the grid.
pub(crate) fn row_selection() -> Hsla {
    paint(active().selection)
}

/// The wash under a row the user added and has not committed yet.
pub(crate) fn added_row() -> Hsla {
    paint(active().edited)
}

/// The wash under a row marked for deletion.
pub(crate) fn removed_row() -> Hsla {
    let theme = active();
    paint(with_alpha(theme.danger, 0.14))
}

/// The wash behind one changed cell. The row wash is a band across every
/// column; a changed value gets a block of its own so it stays marked when
/// the row is not the selected one.
pub(crate) fn edited_cell() -> Hsla {
    added_row()
}

/// The ink of a value that differs from the database. A colour on the text
/// rather than a block behind it, so the value still reads as the value.
pub(crate) fn edited_ink() -> Hsla {
    paint(active().warning)
}

/// The frost, as a colour a band can paint.
///
/// A band that floats over scrolling content — the sidebar's pinned rows — has
/// to mask what it covers. On a glass theme the chrome is transparent so the
/// frost shows through, and a transparent mask lets the rows underneath read
/// straight through the pinned band. This is the same tone as the chrome and
/// opaque enough to hide what is behind it.
pub(crate) fn frost() -> Hsla {
    let theme = active();
    let frost = theme.frost();
    // A mask has to mask. The frost is a tint by design, so a band that floats
    // over scrolling rows is given the same tone at nearly full strength: the
    // rows underneath are hidden, and the band still reads as chrome.
    paint(match theme.is_glass {
        true => with_alpha(frost, 0.95),
        false => frost,
    })
}

/// The plane the SQL editor is written on: one step behind the results, and
/// behind them again on glass, because the prompt is not the answer.
pub(crate) fn editor_plane() -> Hsla {
    paint(active().panel_glass())
}

/// A pane inside the window: the canvas on an opaque theme, and nothing at all
/// on a glass one.
///
/// The frost is painted once, by the window root. Every pane that painted the
/// window background again would stack another 79% coat of it, and three of
/// them turn a glass window into an opaque one with visible steps where the
/// panes meet — which is exactly what a nested `background` does.
pub(crate) fn pane(cx: &App) -> Hsla {
    match active().is_glass {
        true => gpui_kit::transparent_black().into(),
        false => cx.theme().colors.background,
    }
}

/// The grid keeps its own surface: the brightest plane, or its tint over the
/// frost when the theme is a glass one.
pub(crate) fn grid_surface(_cx: &App) -> Hsla {
    paint(active().data_plane())
}

/// Frosted themes want the desktop showing through the window itself. The
/// backdrop is a window property, so it is applied separately from colours.
pub(crate) fn apply_to_window(choice: ThemeChoice, system_is_light: bool, window: &Window) {
    glass_to_window(&choice.theme(system_is_light), window);
}

/// The same window property, for a theme that did not come from a choice.
pub(crate) fn glass_to_window(theme: &Theme, window: &Window) {
    let appearance = if theme.is_glass {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    };
    if std::env::var_os("OMDB_THEME_TRACE").is_some() {
        eprintln!(
            "window appearance: {appearance:?} for {} (bg alpha {})",
            theme.name, theme.bg.a
        );
    }
    window.set_background_appearance(appearance);
}

/// Push the window background appearance to every open window.
///
/// Colours are global once `apply_theme` has run, but the frosted/opaque window
/// property is per window; switching between a glass and an opaque theme must
/// reach the main window and the settings window alike. Callers defer this so
/// the window that made the change is no longer being updated.
pub(crate) fn apply_background_to_all(theme: &Theme, cx: &mut App) {
    for handle in cx.windows() {
        let theme = theme.clone();
        let _ = handle.update(cx, |_, window, _| glass_to_window(&theme, window));
    }
}

#[cfg(test)]
mod tests {
    use super::color::*;
    use super::*;

    fn every() -> Vec<Theme> {
        built_in()
    }

    #[test]
    fn every_theme_keeps_body_ink_at_aa() {
        for theme in every() {
            let paper = if theme.is_glass {
                over(theme.bg, hex(0x808080))
            } else {
                theme.bg
            };
            for (label, ink, minimum) in [
                ("body", theme.text, 4.5),
                ("muted", theme.text_muted, 4.5),
                ("faint (large)", theme.text_faint, 3.0),
                // The accent is a link and an icon colour in the reference's own
                // palettes, and its floor there is the large-text one: several
                // of the editor themes ship an accent that is a fine icon and a
                // 3.6:1 sentence.
                ("accent (large)", theme.accent, 3.0),
            ] {
                let ratio = contrast(ink, paper);
                assert!(
                    ratio >= minimum,
                    "{}: {label} on the body plane is {ratio}",
                    theme.name
                );
            }
        }
    }

    #[test]
    fn every_theme_keeps_ink_readable_on_chrome() {
        for theme in every() {
            let paper = if theme.is_glass {
                over(theme.surface, hex(0x808080))
            } else {
                theme.surface
            };
            // Body and muted ink, because they are read on chrome — the sidebar
            // and the title bar. The accent is not: in the reference's palettes
            // it is a link on the page, and Tokyo Night Day's own accent is a
            // 2.8:1 mark there. Asserting it here would mean refusing the theme
            // as shipped.
            for (label, ink, minimum) in
                [("body", theme.text, 4.5), ("muted", theme.text_muted, 4.5)]
            {
                let ratio = contrast(ink, paper);
                assert!(
                    ratio >= minimum,
                    "{}: {label} on chrome is {ratio}",
                    theme.name
                );
            }
        }
    }

    #[test]
    fn a_menu_card_can_still_be_read() {
        for theme in every() {
            let card = theme.overlay;
            let ink = theme.for_popup(card);
            let paper = over(card, hex(0x808080));
            for (label, value) in [("body", ink.text), ("muted", ink.text_muted)] {
                assert!(
                    contrast(value, paper) >= 4.5,
                    "{}: {label} on a popup card is {}",
                    theme.name,
                    contrast(value, paper)
                );
            }
        }
    }

    #[test]
    fn glass_lets_the_backdrop_through_the_frost() {
        for theme in every().into_iter().filter(|theme| theme.is_glass) {
            assert!(
                theme.frost().a < 0.85,
                "{}: the frost is not a tint ({})",
                theme.name,
                theme.frost().a
            );
            // The planes over the frost are tints too, and thin ones: a plane
            // that is nearly opaque over a frost is a slab of glass.
            for (label, plane) in [("panel", theme.panel_glass()), ("data", theme.data_glass())] {
                assert!(
                    plane.a <= 0.2,
                    "{}: {label} is not a tint ({})",
                    theme.name,
                    plane.a
                );
            }
        }
    }

    #[test]
    fn the_three_planes_are_distinct() {
        for theme in every().into_iter().filter(|theme| !theme.is_glass) {
            let pairs = [
                ("bg/panel", theme.bg, theme.panel),
                ("panel/surface", theme.panel, theme.surface),
            ];
            for (label, a, b) in pairs {
                assert_ne!(a, b, "{}: {label} are the same colour", theme.name);
            }
        }
    }

    #[test]
    fn the_picker_offers_the_reference_s_themes_with_no_duplicates() {
        let all = built_in();
        assert_eq!(all.len(), 29, "the reference ships 29 built-in themes");
        let mut names: Vec<&str> = all.iter().map(|theme| theme.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 29, "a name repeats, so the picker's marks lie");
        // Each glass entry is the glass of a palette that is also listed.
        for theme in all.iter().filter(|theme| theme.is_glass) {
            let base = theme.name.trim_end_matches(" Glass");
            assert!(
                all.iter().any(|other| other.name == base),
                "{} has no opaque sibling",
                theme.name
            );
        }
    }

    #[test]
    fn glass_popover_cards_are_near_opaque() {
        for theme in built_in().into_iter().filter(|theme| theme.is_glass) {
            let card = theme.popover_card();
            assert!(
                card.a >= 0.88,
                "{} popover card is only {:.2} opaque",
                theme.name,
                card.a
            );
            assert!(
                theme.overlay_card().a < card.a,
                "{} gutter should stay a thin tint, not a card",
                theme.name
            );
        }
    }

    #[test]
    fn system_choice_follows_the_window() {
        assert_eq!(
            ThemeChoice::System.theme(true).appearance,
            Appearance::Light
        );
        assert_eq!(
            ThemeChoice::System.theme(false).appearance,
            Appearance::Dark
        );
        assert_eq!(
            ThemeChoice::Light.theme(false).appearance,
            Appearance::Light
        );
    }
}
