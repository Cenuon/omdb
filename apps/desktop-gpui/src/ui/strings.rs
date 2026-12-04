//! The app's own strings.
//!
//! gpui-component localises its widgets; everything this application writes
//! goes through `tr`/`trf` so the language picked in Settings reaches every
//! view. The Chinese source string is the key: the catalogue in
//! `locales.json` holds the English, Japanese, Korean and Russian text for it.
//! A missing translation falls back to English, then to the Chinese source.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Deserialize)]
struct RawEntry {
    #[serde(default)]
    en: Option<String>,
    #[serde(default)]
    ja: Option<String>,
    #[serde(default)]
    ko: Option<String>,
    #[serde(default)]
    ru: Option<String>,
}

struct Entry {
    en: &'static str,
    ja: &'static str,
    ko: &'static str,
    ru: &'static str,
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

static CATALOG: LazyLock<HashMap<String, Entry>> = LazyLock::new(|| {
    let raw: HashMap<String, RawEntry> = serde_json::from_str(include_str!("locales.json"))
        .expect("ui/locales.json must be valid");
    raw.into_iter()
        .map(|(source, entry)| {
            // Every language falls back through English to the Chinese key, so
            // an incomplete entry can never produce an empty label.
            let source: &'static str = leak(source.clone());
            let en = entry.en.map(leak).unwrap_or(source);
            (
                source.to_string(),
                Entry {
                    en,
                    ja: entry.ja.map(leak).unwrap_or(en),
                    ko: entry.ko.map(leak).unwrap_or(en),
                    ru: entry.ru.map(leak).unwrap_or(en),
                },
            )
        })
        .collect()
});

fn locale() -> String {
    gpui_kit::component::locale().to_string()
}

/// The text for `source` in the active locale.
pub(crate) fn tr(source: &'static str) -> &'static str {
    let locale = locale();
    if locale.to_lowercase().starts_with("zh") {
        return source;
    }
    let Some(entry) = CATALOG.get(source) else {
        return source;
    };
    if locale.to_lowercase().starts_with("ja") {
        entry.ja
    } else if locale.to_lowercase().starts_with("ko") {
        entry.ko
    } else if locale.to_lowercase().starts_with("ru") {
        entry.ru
    } else {
        entry.en
    }
}

/// `tr(source)` with `{name}` and `{}` placeholders replaced.
pub(crate) fn trf(source: &'static str, pairs: &[(&str, String)]) -> String {
    let mut text = tr(source).to_string();
    for (name, value) in pairs.iter().filter(|(name, _)| !name.is_empty()) {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    for (_, value) in pairs.iter().filter(|(name, _)| name.is_empty()) {
        if let Some(index) = text.find("{}") {
            text.replace_range(index..index + 2, value);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_has_entries_and_a_fallback() {
        assert!(CATALOG.len() > 100, "the catalogue is suspiciously small");
        for (source, entry) in CATALOG.iter() {
            assert!(!entry.en.is_empty(), "{source:?} has no English text");
            assert!(!entry.ja.is_empty(), "{source:?} has no Japanese fallback");
            assert!(!entry.ko.is_empty(), "{source:?} has no Korean fallback");
            assert!(!entry.ru.is_empty(), "{source:?} has no Russian fallback");
        }
    }

    #[test]
    fn every_call_site_is_in_the_catalogue() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("read src") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|ext| ext == "rs")
                    && !path.ends_with("ui/strings.rs")
                {
                    out.push(path);
                }
            }
        }

        let mut files = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut checked = 0;
        for file in files {
            let text = std::fs::read_to_string(&file).expect("read source");
            for needle in ["tr(\"", "trf(\""] {
                let mut from = 0;
                while let Some(offset) = text[from..].find(needle) {
                    let start = from + offset;
                    let before = text[..start].chars().next_back();
                    if before.is_some_and(|ch| ch.is_alphanumeric() || ch == '_') {
                        from = start + needle.len();
                        continue;
                    }
                    let rest = &text[start + needle.len()..];
                    let Some(end) = rest.find('"') else { break };
                    let key = &rest[..end];
                    assert!(
                        CATALOG.contains_key(key),
                        "{}: no catalogue entry for {:?}",
                        file.display(),
                        key
                    );
                    checked += 1;
                    from = start + needle.len() + end + 1;
                }
            }
        }
        assert!(checked > 300, "only {checked} call sites checked");
    }

    #[test]
    fn major_locales_are_translated() {
        let settings = CATALOG.get("设置").expect("settings entry");
        assert_eq!(settings.en, "Settings");
        assert_eq!(settings.ja, "設定");
        assert_eq!(settings.ko, "설정");
        assert_eq!(settings.ru, "Настройки");
    }

    #[test]
    fn placeholders_survive_translation() {
        for (source, entry) in CATALOG.iter() {
            let braces = |text: &str| text.matches('{').count();
            if braces(source) > 0 {
                assert_eq!(
                    braces(source),
                    braces(entry.en),
                    "{source:?} loses a placeholder in English"
                );
            }
        }
    }
}
