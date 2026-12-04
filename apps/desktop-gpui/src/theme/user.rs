//! The user's own themes.
//!
//! Two ways in. A palette written in this application's own vocabulary —
//! `background`, `surface`, `accent`, and so on — which needs no mapping at all;
//! and a theme file picked up from elsewhere, which is handed to the importer
//! whose shape it matches. Both end up in the same directory, so a palette
//! copied in by hand and one imported through the menu sit side by side.
//!
//! A theme without a `parent` starts from the built-in theme of its appearance
//! and overrides only what it names, which is what makes a four-line palette a
//! complete theme rather than a broken one.

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::Value;

use super::color::from_css;
use super::{Appearance, Syntax, Theme};
use gpui_kit::Rgba;

/// Where user themes are read from: beside `settings.json`, so a backup of the
/// application's settings directory is a backup of its themes too.
pub(crate) fn themes_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/Omdb/themes"))
}

/// The palette file's own shape: every field optional, so a theme can name three
/// colours and inherit the rest.
#[derive(Debug, Default, Deserialize)]
struct OwnTheme {
    name: Option<String>,
    #[serde(default)]
    appearance: Option<String>,
    #[serde(default)]
    glass: Option<bool>,
    #[serde(default)]
    opacity: Option<f32>,
    #[serde(default)]
    bg: Option<String>,
    #[serde(default)]
    panel: Option<String>,
    #[serde(default)]
    surface: Option<String>,
    #[serde(default)]
    overlay: Option<String>,
    #[serde(default)]
    element_hover: Option<String>,
    #[serde(default)]
    element_active: Option<String>,
    #[serde(default)]
    control: Option<String>,
    #[serde(default)]
    border: Option<String>,
    #[serde(default)]
    border_strong: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    text_muted: Option<String>,
    #[serde(default)]
    text_faint: Option<String>,
    #[serde(default)]
    accent: Option<String>,
    #[serde(default)]
    on_accent: Option<String>,
    #[serde(default)]
    selection: Option<String>,
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default)]
    edited: Option<String>,
    #[serde(default)]
    danger: Option<String>,
    #[serde(default)]
    success: Option<String>,
    #[serde(default)]
    warning: Option<String>,
    #[serde(default)]
    syntax: Option<OwnSyntax>,
}

#[derive(Debug, Default, Deserialize)]
struct OwnSyntax {
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    keyword: Option<String>,
    #[serde(default)]
    string: Option<String>,
    #[serde(default)]
    number: Option<String>,
    #[serde(default)]
    function: Option<String>,
    #[serde(default)]
    #[serde(rename = "type")]
    ty: Option<String>,
    #[serde(default)]
    variable: Option<String>,
    #[serde(default)]
    operator: Option<String>,
}

/// Parse a palette written in this application's vocabulary.
pub(crate) fn parse(text: &str) -> Result<Theme, String> {
    let own: OwnTheme = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let dark = match own.appearance.as_deref() {
        Some("dark") => true,
        Some("light") => false,
        // Infer from whichever plane was named; a palette that names none is a
        // light one, which is this application's default.
        _ => own
            .bg
            .as_deref()
            .or(own.surface.as_deref())
            .or(own.text.as_deref())
            .and_then(from_css)
            .map(|color| super::color::luminance(color) < 0.5)
            .unwrap_or(false),
    };
    let base = match dark {
        true => Theme::dark(),
        false => Theme::light(),
    };
    let mut theme = base.clone();
    theme.appearance = match dark {
        true => Appearance::Dark,
        false => Appearance::Light,
    };
    theme.is_glass = own.glass.unwrap_or(false);
    theme.opacity = own
        .opacity
        .unwrap_or(if theme.is_glass { 0.86 } else { 1.0 });
    theme.name = own.name.clone().unwrap_or_else(|| "My theme".to_string());
    let set = |slot: &mut Rgba, value: &Option<String>| {
        if let Some(color) = value.as_deref().and_then(from_css) {
            *slot = color;
        }
    };
    set(&mut theme.bg, &own.bg);
    set(&mut theme.panel, &own.panel);
    set(&mut theme.surface, &own.surface);
    set(&mut theme.overlay, &own.overlay);
    set(&mut theme.element_hover, &own.element_hover);
    set(&mut theme.element_active, &own.element_active);
    set(&mut theme.control, &own.control);
    set(&mut theme.border, &own.border);
    set(&mut theme.border_strong, &own.border_strong);
    set(&mut theme.text, &own.text);
    set(&mut theme.text_muted, &own.text_muted);
    set(&mut theme.text_faint, &own.text_faint);
    set(&mut theme.accent, &own.accent);
    set(&mut theme.on_accent, &own.on_accent);
    set(&mut theme.selection, &own.selection);
    set(&mut theme.cursor, &own.cursor);
    set(&mut theme.edited, &own.edited);
    set(&mut theme.danger, &own.danger);
    set(&mut theme.success, &own.success);
    set(&mut theme.warning, &own.warning);
    if let Some(syntax) = own.syntax {
        let fields: [(&Option<String>, fn(&mut Syntax) -> &mut Rgba); 8] = [
            (&syntax.comment, |s| &mut s.comment),
            (&syntax.keyword, |s| &mut s.keyword),
            (&syntax.string, |s| &mut s.string),
            (&syntax.number, |s| &mut s.number),
            (&syntax.function, |s| &mut s.function),
            (&syntax.ty, |s| &mut s.ty),
            (&syntax.variable, |s| &mut s.variable),
            (&syntax.operator, |s| &mut s.operator),
        ];
        for (value, slot) in fields {
            set(slot(&mut theme.syntax), value);
        }
    }
    // Glass is a derivation in this engine, not a flag on a flat palette: a
    // palette that says it is a glass one is run through the same derivation
    // the built-ins use, so its inks are solved for the frost too. Last, so the
    // planes it named are the ones that get tinted.
    if own.glass.unwrap_or(false) {
        let name = theme.name.clone();
        theme = theme.glassed();
        theme.name = name;
    }
    Ok(theme)
}

/// Work out which importer a file belongs to, and import it.
///
/// The shapes are distinguishable by their top-level keys: Zed nests a `style`,
/// VS Code has a `colors` map (or a `tokenColors` list), and this application's
/// own palettes name planes at the root.
pub(crate) fn import(text: &str) -> Result<Vec<Theme>, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if value.get("themes").is_some() || value.get("style").is_some() {
        return super::zed::family(text);
    }
    if value.get("colors").is_some() || value.get("tokenColors").is_some() {
        return super::vscode::parse(text).map(|theme| vec![theme]);
    }
    parse(text).map(|theme| vec![theme])
}

/// Every theme file in the user's directory, in file-name order so the picker is
/// stable between launches.
pub(crate) fn load_all() -> Vec<Theme> {
    let Some(directory) = themes_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("json"))
                .unwrap_or(false)
        })
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .filter_map(|text| import(&text).ok())
        .flatten()
        .collect()
}

/// Write a theme file into the user's directory under a name that will not
/// collide, and return the path it was written to.
pub(crate) fn install(text: &str, theme: &Theme) -> Result<PathBuf, String> {
    let directory = themes_dir().ok_or("no home directory")?;
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let slug: String = theme
        .name
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_lowercase(),
            false => '-',
        })
        .collect();
    let mut path = directory.join(format!("{slug}.json"));
    let mut count = 2;
    while path.exists() {
        path = directory.join(format!("{slug}-{count}.json"));
        count += 1;
    }
    std::fs::write(&path, text).map_err(|error| error.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::color::hex;

    #[test]
    fn a_short_palette_inherits_the_rest() {
        let text = r##"{
            "name": "Mine",
            "appearance": "dark",
            "bg": "#15171c",
            "text": "#e8eaee",
            "accent": "#ff9d5c"
        }"##;
        let theme = parse(text).expect("parses");
        assert_eq!(theme.name, "Mine");
        assert_eq!(theme.bg, hex(0x15171C));
        assert_eq!(theme.accent, hex(0xFF9D5C));
        // Not named, so the dark base answers.
        assert_eq!(theme.border, Theme::dark().border);
    }

    #[test]
    fn a_palette_with_no_appearance_is_read_from_its_plane() {
        let text = r##"{ "bg": "#f7f7f8", "text": "#111111" }"##;
        assert_eq!(parse(text).expect("parses").appearance, Appearance::Light);
    }

    #[test]
    fn a_glass_palette_goes_through_the_same_derivation_as_the_built_ins() {
        let text = r##"{ "name": "Frost", "appearance": "dark", "glass": true, "bg": "#1c1f24" }"##;
        let theme = parse(text).expect("parses");
        assert!(theme.is_glass);
        assert!(theme.frost().a < 0.95);
    }

    #[test]
    fn the_importer_picks_the_right_shape() {
        let zed = r##"{ "name": "Z", "style": { "background": "#101010", "text": "#eeeeee" } }"##;
        assert_eq!(import(zed).expect("imports")[0].name, "Z");

        let vscode = r##"{ "name": "V", "colors": { "editor.background": "#101010" } }"##;
        assert_eq!(import(vscode).expect("imports")[0].name, "V");

        let own = r##"{ "name": "O", "bg": "#101010" }"##;
        assert_eq!(import(own).expect("imports")[0].name, "O");
    }
}
