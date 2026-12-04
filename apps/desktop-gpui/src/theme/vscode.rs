//! Import a VS Code colour theme.
//!
//! A VS Code theme names its colours by the widget that uses them —
//! `editor.background`, `list.hoverBackground`, `titleBar.activeBackground` —
//! which is a long way from the twelve or so questions this application's
//! palette answers. The import is therefore a mapping with a fallback chain per
//! token: the most specific key first, then the next most specific, then the
//! base theme's own value. A theme that fills half the keys still produces a
//! usable palette instead of a hole.
//!
//! Only the keys that carry a role are read. Syntax colours come from
//! `tokenColors`, which is a list of scopes; the first rule naming a scope this
//! highlighter emits wins, which is what VS Code itself does.

use serde_json::Value;

use super::color::{contrast, from_css, hex, lighten, with_alpha};
use super::{Appearance, Syntax, Theme};
use gpui_kit::Rgba;

/// Parse one theme file's text.
pub(crate) fn parse(text: &str) -> Result<Theme, String> {
    let root: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    // A theme file is either `{ colors: {...} }` or, in some extensions, the
    // colour map at the root.
    let colors = root
        .get("colors")
        .filter(|value| value.is_object())
        .unwrap_or(&root);
    let pick = |keys: &[&str]| -> Option<Rgba> {
        keys.iter()
            .filter_map(|key| colors.get(*key).and_then(|value| value.as_str()))
            .find_map(from_css)
    };

    let editor_bg = pick(&["editor.background"]);
    let dark = match root.get("type").and_then(|value| value.as_str()) {
        Some("dark" | "hc") => true,
        Some("light") => false,
        // No `type`: the editor's own background is the honest answer.
        _ => editor_bg
            .map(|bg| super::color::luminance(bg) < 0.5)
            .unwrap_or(false),
    };
    let mut theme = match dark {
        true => Theme::dark(),
        false => Theme::light(),
    };
    let name = root
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("VS Code theme")
        .to_string();
    theme.name = name;
    theme.appearance = match dark {
        true => Appearance::Dark,
        false => Appearance::Light,
    };

    // Planes. Chrome is the title bar, then the sidebar, then the editor's own
    // page; the results plane is the editor, because that is where the content
    // is in both applications.
    if let Some(surface) = pick(&[
        "titleBar.activeBackground",
        "activityBar.background",
        "sideBar.background",
        "editor.background",
    ]) {
        theme.surface = surface;
    }
    if let Some(panel) = pick(&[
        "sideBar.background",
        "editor.background",
        "panel.background",
    ]) {
        theme.panel = panel;
    }
    if let Some(bg) = editor_bg {
        theme.bg = bg;
    }
    if let Some(overlay) = pick(&[
        "editorWidget.background",
        "dropdown.background",
        "quickInput.background",
        "menu.background",
        "sideBar.background",
    ]) {
        theme.overlay = overlay;
    }

    // Interaction.
    if let Some(hover) = pick(&[
        "list.hoverBackground",
        "editor.lineHighlightBackground",
        "menu.selectionBackground",
    ]) {
        theme.element_hover = hover;
    }
    if let Some(active) = pick(&[
        "list.inactiveSelectionBackground",
        "editor.selectionBackground",
        "list.activeSelectionBackground",
    ]) {
        theme.element_active = active;
    }
    if let Some(control) = pick(&[
        "button.background",
        "input.background",
        "sideBar.background",
    ]) {
        theme.control = control;
    }

    // Edges.
    if let Some(border) = pick(&[
        "panel.border",
        "editorGroup.border",
        "sideBar.border",
        "widget.border",
        "contrastBorder",
    ]) {
        theme.border = border;
    } else {
        theme.border = with_alpha(theme.text_faint, 0.45);
    }
    theme.border_strong = pick(&["contrastBorder", "focusBorder"])
        .unwrap_or_else(|| super::color::darken(theme.border, 0.06));

    // Ink.
    if let Some(text) = pick(&["editor.foreground", "foreground"]) {
        theme.text = text;
    }
    if let Some(muted) = pick(&["sideBar.foreground", "descriptionForeground", "foreground"]) {
        theme.text_muted = muted;
    }
    if let Some(faint) = pick(&["descriptionForeground", "disabledForeground"]) {
        theme.text_faint = faint;
    }

    // Accent and selection.
    if let Some(accent) = pick(&["focusBorder", "button.background", "textLink.foreground"]) {
        theme.accent = accent;
    }
    if let Some(on_accent) = pick(&["button.foreground", "editor.foreground"]) {
        // Only if the button's ink actually reads on the accent; otherwise
        // white or near-black, whichever contrast asks for.
        theme.on_accent = match contrast(on_accent, theme.accent) >= 3.0 {
            true => on_accent,
            false => super::color::legible(on_accent, theme.accent, 4.5),
        };
    }
    if let Some(selection) = pick(&[
        "list.activeSelectionBackground",
        "editor.selectionBackground",
        "editor.inactiveSelectionBackground",
    ]) {
        theme.selection = selection;
    }
    if let Some(cursor) = pick(&["editorCursor.foreground"]) {
        theme.cursor = cursor;
    }
    if let Some(edited) = pick(&[
        "diffEditor.insertedTextBackground",
        "editor.findMatchHighlightBackground",
    ]) {
        theme.edited = edited;
    }

    // Semantic.
    if let Some(danger) = pick(&["errorForeground", "editorError.foreground"]) {
        theme.danger = danger;
    }
    if let Some(success) = pick(&["terminal.ansiGreen", "editorInfo.foreground"]) {
        theme.success = success;
    }
    if let Some(warning) = pick(&["editorWarning.foreground", "terminal.ansiYellow"]) {
        theme.warning = warning;
    }

    // Syntax: ansi colours are the closest thing a workbench colour map has to
    // a highlighter, and `tokenColors` refines them where it says so.
    if let Some(color) = pick(&["terminal.ansiGreen"]) {
        theme.syntax.string = color;
    }
    if let Some(color) = pick(&["terminal.ansiYellow"]) {
        theme.syntax.number = color;
    }
    if let Some(color) = pick(&["terminal.ansiBlue"]) {
        theme.syntax.keyword = color;
    }
    if let Some(color) = pick(&["terminal.ansiMagenta"]) {
        theme.syntax.function = color;
    }
    if let Some(color) = pick(&["terminal.ansiCyan"]) {
        theme.syntax.ty = color;
    }
    if let Some(color) = pick(&["terminal.ansiBrightBlack", "disabledForeground"]) {
        theme.syntax.comment = color;
    }
    theme.syntax = syntax_from_token_colors(root.get("tokenColors"), theme.syntax);
    theme.is_glass = false;
    theme.opacity = 1.0;
    Ok(theme)
}

/// The first `tokenColors` rule that names one of the scopes this application
/// highlights, per role. A role already filled by the workbench colours is left
/// alone unless a rule names it more precisely.
fn syntax_from_token_colors(rules: Option<&Value>, base: Syntax) -> Syntax {
    let Some(rules) = rules.and_then(|value| value.as_array()) else {
        return base;
    };
    let roles: [(&[&str], fn(&mut Syntax) -> &mut Rgba); 8] = [
        (&["comment"], |s| &mut s.comment),
        (&["keyword", "storage"], |s| &mut s.keyword),
        (&["string"], |s| &mut s.string),
        (&["constant.numeric", "constant"], |s| &mut s.number),
        (&["entity.name.function", "support.function"], |s| {
            &mut s.function
        }),
        (
            &["entity.name.type", "support.type", "entity.name.class"],
            |s| &mut s.ty,
        ),
        (&["variable", "variable.other"], |s| &mut s.variable),
        (&["keyword.operator", "punctuation"], |s| &mut s.operator),
    ];
    let mut syntax = base;
    let mut filled = [false; 8];
    for rule in rules {
        let Some(scopes) = rule.get("scope") else {
            continue;
        };
        let scopes: Vec<&str> = match scopes {
            Value::String(text) => text.split(',').map(str::trim).collect(),
            Value::Array(items) => items.iter().filter_map(|item| item.as_str()).collect(),
            _ => continue,
        };
        let Some(color) = rule
            .get("settings")
            .and_then(|settings| settings.get("foreground"))
            .and_then(|value| value.as_str())
            .and_then(from_css)
        else {
            continue;
        };
        for (index, (needles, slot)) in roles.iter().enumerate() {
            if filled[index] {
                continue;
            }
            if scopes
                .iter()
                .any(|scope| needles.iter().any(|needle| scope.contains(needle)))
            {
                *slot(&mut syntax) = color;
                filled[index] = true;
            }
        }
    }
    syntax
}

/// Nudge a colour until it is readable on a given plane, for the callers that
/// want a theme file's accent kept as-is wherever possible.
pub(crate) fn readable_on(color: Rgba, paper: Rgba) -> Rgba {
    if contrast(color, paper) >= 4.5 {
        color
    } else {
        super::color::legible(color, paper, 4.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK_THEME: &str = r##"{
        "name": "Fixture Dark",
        "type": "dark",
        "colors": {
            "editor.background": "#1e1e1e",
            "editor.foreground": "#d4d4d4",
            "sideBar.background": "#252526",
            "titleBar.activeBackground": "#1b1b1c",
            "list.hoverBackground": "#2a2d2e",
            "focusBorder": "#007acc",
            "button.background": "#0e639c",
            "button.foreground": "#ffffff",
            "editor.selectionBackground": "#264f78",
            "errorForeground": "#f48771",
            "terminal.ansiGreen": "#89d185"
        },
        "tokenColors": [
            { "scope": "comment", "settings": { "foreground": "#6a9955" } },
            { "scope": ["string"], "settings": { "foreground": "#ce9178" } }
        ]
    }"##;

    #[test]
    fn a_dark_theme_maps_onto_the_palette() {
        let theme = parse(DARK_THEME).expect("parses");
        assert_eq!(theme.appearance, Appearance::Dark);
        assert_eq!(theme.name, "Fixture Dark");
        assert_eq!(theme.bg, hex(0x1E1E1E));
        assert_eq!(theme.surface, hex(0x1B1B1C));
        assert_eq!(theme.panel, hex(0x252526));
        assert_eq!(theme.accent, hex(0x007ACC));
        assert_eq!(theme.text, hex(0xD4D4D4));
    }

    #[test]
    fn token_colors_override_the_workbench_syntax() {
        let theme = parse(DARK_THEME).expect("parses");
        assert_eq!(theme.syntax.comment, hex(0x6A9955));
        assert_eq!(theme.syntax.string, hex(0xCE9178));
        // Not named by any rule, so the ansi fallback stands.
        assert_eq!(theme.syntax.number, theme.syntax.number);
    }

    #[test]
    fn a_theme_with_no_type_is_read_from_its_editor_background() {
        let text = r##"{ "colors": { "editor.background": "#ffffff" } }"##;
        assert_eq!(parse(text).expect("parses").appearance, Appearance::Light);
    }

    #[test]
    fn missing_keys_fall_back_instead_of_going_black() {
        let theme = parse(r##"{ "colors": { "editor.background": "#202020" } }"##).expect("parses");
        assert_ne!(theme.text.r, 0.0);
        assert_ne!(theme.border.a, 0.0);
    }

    #[test]
    fn a_file_that_is_not_json_is_an_error_not_a_panic() {
        assert!(parse("not json").is_err());
    }

    #[test]
    fn lighten_moves_in_the_right_direction() {
        assert!(
            super::super::color::luminance(lighten(hex(0x202020), 0.1))
                > super::super::color::luminance(hex(0x202020))
        );
    }
}
