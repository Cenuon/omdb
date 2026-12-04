//! Import a Zed theme.
//!
//! Zed's themes are the closest to this application's own vocabulary of the
//! three importers: they already think in `surface.background`,
//! `element.hover`, `text.muted` and a named syntax map. The mapping is
//! therefore mostly a rename, with Zed's extra planes (`elevated_surface`,
//! `panel`) folded onto the ones this application has.
//!
//! A theme file may hold one theme or a family of them under `themes`; the
//! first is imported, and every variant is offered by [`family`].

use serde_json::Value;

use super::color::{contrast, darken, from_css, legible, mix};
use super::{Appearance, Syntax, Theme};
use gpui_kit::Rgba;

/// Parse one theme file, taking the first theme it holds.
pub(crate) fn parse(text: &str) -> Result<Theme, String> {
    let root: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let first = root
        .get("themes")
        .and_then(|value| value.as_array())
        .and_then(|list| list.first())
        .cloned()
        .unwrap_or(root);
    theme_from_value(&first).ok_or_else(|| "no colours in this theme".to_string())
}

/// Every theme a file holds, so a family can be listed rather than only its
/// first member.
pub(crate) fn family(text: &str) -> Result<Vec<Theme>, String> {
    let root: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let values: Vec<Value> = match root.get("themes").and_then(|value| value.as_array()) {
        Some(list) => list.clone(),
        None => vec![root],
    };
    let themes: Vec<Theme> = values.iter().filter_map(theme_from_value).collect();
    match themes.is_empty() {
        true => Err("no colours in this theme".into()),
        false => Ok(themes),
    }
}

fn theme_from_value(value: &Value) -> Option<Theme> {
    // Both spellings are in the wild: a flat theme, and one wrapped in `style`.
    let style = value.get("style").unwrap_or(value);
    // A file with no colours at all is not a theme: without this, every base
    // default would produce a plausible-looking palette out of nothing.
    let names_a_colour = ["background", "text", "border", "surface.background"]
        .iter()
        .any(|key| style.get(*key).is_some());
    if !names_a_colour {
        return None;
    }
    let pick = |keys: &[&str]| -> Option<Rgba> {
        keys.iter()
            .filter_map(|key| style.get(*key).and_then(|value| value.as_str()))
            .find_map(from_css)
    };

    let dark = match value.get("appearance").and_then(|value| value.as_str()) {
        Some("dark") => true,
        Some("light") => false,
        _ => pick(&["background"])
            .map(|bg| super::color::luminance(bg) < 0.5)
            .unwrap_or(false),
    };
    let mut theme = match dark {
        true => Theme::dark(),
        false => Theme::light(),
    };
    theme.appearance = match dark {
        true => Appearance::Dark,
        false => Appearance::Light,
    };
    theme.name = value
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("Zed theme")
        .to_string();

    // Planes: Zed's `background` is the editor's page here, `surface` is chrome,
    // and `elevated_surface` is the plane that floats.
    if let Some(bg) = pick(&["editor.background", "background"]) {
        theme.bg = bg;
    }
    if let Some(surface) = pick(&[
        "surface.background",
        "title_bar.background",
        "status_bar.background",
        "tab_bar.background",
    ]) {
        theme.surface = surface;
    }
    if let Some(panel) = pick(&["panel.background", "editor.gutter.background", "background"]) {
        theme.panel = panel;
    }
    if let Some(overlay) = pick(&[
        "elevated_surface.background",
        "element.background",
        "surface.background",
    ]) {
        theme.overlay = overlay;
    }

    if let Some(hover) = pick(&["element.hover", "ghost_element.hover"]) {
        theme.element_hover = hover;
    }
    if let Some(active) = pick(&[
        "element.selected",
        "element.active",
        "ghost_element.selected",
    ]) {
        theme.element_active = active;
    }
    if let Some(control) = pick(&["element.background", "button.background"]) {
        theme.control = control;
    }

    if let Some(border) = pick(&["border", "border.variant"]) {
        theme.border = border;
    }
    if let Some(strong) = pick(&["border.focused", "border.selected"]) {
        theme.border_strong = strong;
    }

    if let Some(text) = pick(&["text"]) {
        theme.text = text;
    }
    if let Some(muted) = pick(&["text.muted"]) {
        theme.text_muted = muted;
    }
    if let Some(faint) = pick(&["text.placeholder", "text.disabled"]) {
        theme.text_faint = faint;
    }

    if let Some(accent) = pick(&["text.accent", "border.focused"]) {
        theme.accent = accent;
    }
    theme.on_accent = match contrast(theme.text, theme.accent) >= 3.0 {
        true => theme.text,
        false => legible(theme.text, theme.accent, 4.5),
    };
    if let Some(selection) = pick(&[
        "element.selected",
        "editor.document_highlight.read_background",
    ]) {
        theme.selection = selection;
    }
    if let Some(cursor) = pick(&["editor.document_highlight.write_background"]) {
        theme.cursor = cursor;
    }
    if let Some(edited) = pick(&["version_control.conflict_marker.ours"]) {
        theme.edited = edited;
    } else {
        theme.edited = mix(theme.warning, theme.bg, 0.75);
    }

    if let Some(danger) = pick(&["error", "text.danger"]) {
        theme.danger = danger;
    }
    if let Some(success) = pick(&["success", "text.success"]) {
        theme.success = success;
    }
    if let Some(warning) = pick(&["warning", "text.warning"]) {
        theme.warning = warning;
    }

    if let Some(syntax) = style.get("syntax") {
        let read = |names: &[&str]| -> Option<Rgba> {
            names.iter().find_map(|name| {
                syntax.get(*name).and_then(|entry| match entry {
                    Value::String(text) => from_css(text),
                    Value::Object(map) => map
                        .get("color")
                        .and_then(|value| value.as_str())
                        .and_then(from_css),
                    _ => None,
                })
            })
        };
        let fields: [(&[&str], fn(&mut Syntax) -> &mut Rgba); 8] = [
            (&["comment", "comment.doc"], |s| &mut s.comment),
            (&["keyword"], |s| &mut s.keyword),
            (&["string", "string.escape"], |s| &mut s.string),
            (&["number", "boolean", "constant"], |s| &mut s.number),
            (&["function", "function.method"], |s| &mut s.function),
            (&["type", "constructor"], |s| &mut s.ty),
            (&["variable", "variable.special"], |s| &mut s.variable),
            (&["operator", "punctuation"], |s| &mut s.operator),
        ];
        for (names, slot) in fields {
            if let Some(color) = read(names) {
                *slot(&mut theme.syntax) = color;
            }
        }
    }

    theme.is_glass = false;
    theme.opacity = 1.0;
    Some(theme)
}

/// The three tones Zed's status bar colours carry, kept so an imported theme
/// can tint the same things.
pub(crate) fn selection_tone(color: Rgba) -> Rgba {
    darken(color, 0.04)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::color::hex;

    const FAMILY: &str = r##"{
        "name": "Fixture",
        "themes": [
            {
                "name": "Fixture Dark",
                "appearance": "dark",
                "style": {
                    "background": "#111318",
                    "surface.background": "#0d0f13",
                    "panel.background": "#14171d",
                    "elevated_surface.background": "#1a1d24",
                    "element.hover": "#24272e",
                    "element.selected": "#2c313a",
                    "border": "#2a2d33",
                    "text": "#e2e4e8",
                    "text.muted": "#9a9fa8",
                    "text.accent": "#6f9bff",
                    "syntax": {
                        "comment": { "color": "#6b7280" },
                        "keyword": "#8ab4ff",
                        "string": "#9ece6a"
                    }
                }
            },
            {
                "name": "Fixture Light",
                "appearance": "light",
                "style": { "background": "#ffffff", "text": "#1a1a1a" }
            }
        ]
    }"##;

    #[test]
    fn the_first_theme_of_a_family_is_the_one_imported() {
        let theme = parse(FAMILY).expect("parses");
        assert_eq!(theme.name, "Fixture Dark");
        assert_eq!(theme.appearance, Appearance::Dark);
        assert_eq!(theme.bg, hex(0x111318));
        assert_eq!(theme.surface, hex(0x0D0F13));
        assert_eq!(theme.overlay, hex(0x1A1D24));
        assert_eq!(theme.element_hover, hex(0x24272E));
        assert_eq!(theme.text, hex(0xE2E4E8));
        assert_eq!(theme.accent, hex(0x6F9BFF));
    }

    #[test]
    fn syntax_accepts_both_spellings_of_a_colour() {
        let theme = parse(FAMILY).expect("parses");
        assert_eq!(theme.syntax.comment, hex(0x6B7280));
        assert_eq!(theme.syntax.keyword, hex(0x8AB4FF));
        assert_eq!(theme.syntax.string, hex(0x9ECE6A));
    }

    #[test]
    fn a_family_lists_every_theme_it_holds() {
        let themes = family(FAMILY).expect("parses");
        assert_eq!(themes.len(), 2);
        assert_eq!(themes[1].appearance, Appearance::Light);
    }

    #[test]
    fn a_theme_without_an_appearance_is_read_from_its_background() {
        let text = r##"{ "style": { "background": "#fafafa", "text": "#111111" } }"##;
        assert_eq!(parse(text).expect("parses").appearance, Appearance::Light);
    }

    #[test]
    fn a_file_with_no_colours_is_an_error() {
        assert!(parse(r##"{ "name": "empty" }"##).is_err());
    }
}
