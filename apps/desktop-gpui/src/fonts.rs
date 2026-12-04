//! The three independent type settings: interface, data table and query editor.
//!
//! GPUI resolves `text_sm` / `text_xs` / `text_base` against the root rem size,
//! so the interface size is stored as the body size and converted to the rem
//! that produces it. The table and editor draw their own text, so their sizes
//! are stored in pixels and read directly where those surfaces are laid out.

use gpui::{App, Global, SharedString};

pub(crate) const DEFAULT_UI_FAMILY: &str = "IBM Plex Sans";
pub(crate) const DEFAULT_DATA_FAMILY: &str = "Lilex";
pub(crate) const DEFAULT_QUERY_FAMILY: &str = "Lilex";
pub(crate) const DEFAULT_UI_SIZE: f32 = 14.;
pub(crate) const DEFAULT_DATA_SIZE: f32 = 14.;
pub(crate) const DEFAULT_QUERY_SIZE: f32 = 14.;
pub(crate) const MIN_SIZE: f32 = 9.;
/// The interface has fixed titlebars and toolbars; past this it stops fitting.
pub(crate) const UI_MAX_SIZE: f32 = 16.;
pub(crate) const MAX_SIZE: f32 = 32.;
pub(crate) const MIN_UI_ZOOM: f32 = 0.5;
pub(crate) const MAX_UI_ZOOM: f32 = 2.;

#[derive(Clone, Debug)]
pub(crate) struct Fonts {
    pub ui_family: SharedString,
    pub ui_size: f32,
    pub data_family: SharedString,
    pub data_size: f32,
    pub query_family: SharedString,
    pub query_size: f32,
    /// Interface zoom, 1.0 = 100%. It scales the whole interface, the data
    /// grid and the query editor together; the three base font sizes stay as
    /// the user typed them.
    pub ui_zoom: f32,
}

impl Default for Fonts {
    fn default() -> Self {
        Self {
            ui_family: DEFAULT_UI_FAMILY.into(),
            ui_size: DEFAULT_UI_SIZE,
            data_family: DEFAULT_DATA_FAMILY.into(),
            data_size: DEFAULT_DATA_SIZE,
            query_family: DEFAULT_QUERY_FAMILY.into(),
            query_size: DEFAULT_QUERY_SIZE,
            ui_zoom: 1.,
        }
    }
}

impl Global for Fonts {}

impl Fonts {
    pub(crate) fn sanitized(mut self) -> Self {
        if self.ui_family.trim().is_empty() {
            self.ui_family = DEFAULT_UI_FAMILY.into();
        }
        if self.data_family.trim().is_empty() {
            self.data_family = DEFAULT_DATA_FAMILY.into();
        }
        if self.query_family.trim().is_empty() {
            self.query_family = DEFAULT_QUERY_FAMILY.into();
        }
        self.ui_family = self.ui_family.trim().to_string().into();
        self.data_family = self.data_family.trim().to_string().into();
        self.query_family = self.query_family.trim().to_string().into();
        self.ui_size = self.ui_size.clamp(MIN_SIZE, UI_MAX_SIZE);
        self.data_size = self.data_size.clamp(MIN_SIZE, MAX_SIZE);
        self.query_size = self.query_size.clamp(MIN_SIZE, MAX_SIZE);
        if !self.ui_zoom.is_finite() {
            self.ui_zoom = 1.;
        }
        self.ui_zoom = self.ui_zoom.clamp(MIN_UI_ZOOM, MAX_UI_ZOOM);
        self
    }

    /// The root rem that makes `text_sm` exactly `ui_size` tall at the
    /// current interface zoom.
    pub(crate) fn ui_rem(&self) -> f32 {
        (self.ui_size * self.ui_zoom / 0.875).max(1.)
    }

    /// Secondary windows (Settings, New Connection) use exactly the same
    /// interface size as the main workspace.
    pub(crate) fn secondary_ui_size(&self) -> f32 {
        self.ui_size * self.ui_zoom
    }

    pub(crate) fn secondary_ui_rem(&self) -> f32 {
        self.ui_rem()
    }

    /// The data table's text size after the interface zoom.
    pub(crate) fn data_text_size(&self) -> f32 {
        self.data_size * self.ui_zoom
    }

    /// The query editor's text size after the interface zoom.
    pub(crate) fn query_text_size(&self) -> f32 {
        self.query_size * self.ui_zoom
    }

    pub(crate) fn data_meta_size(&self) -> f32 {
        (self.data_text_size() - 2.).max(8.)
    }

    pub(crate) fn data_row_height(&self) -> f32 {
        (self.data_text_size() * 1.5 + 10.).ceil().max(32.)
    }

    pub(crate) fn query_line_height(&self) -> f32 {
        let size = self.query_text_size();
        (size * 1.5).ceil().max(size + 4.)
    }
}

pub(crate) fn active(cx: &App) -> Fonts {
    cx.try_global::<Fonts>()
        .cloned()
        .unwrap_or_default()
        .sanitized()
}

pub(crate) fn set(cx: &mut App, fonts: Fonts) {
    cx.set_global(fonts.sanitized());
}
