//! Interface language: Settings › Language, with GTK's catalogs (English
//! source text to translation), as Windows uses them. Applies on restart.
//! Mac's own wording ("Hide Sidebar", "colour") finds GTK's entry ("Hide
//! sidebar", "color") too.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Code, native name and catalog, in GTK's order; English is the source.
pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("en", "English", "{}"),
    ("ar", "العربية", include_str!("../../linux-gtk/src/i18n/ar.json")),
    ("bn", "বাংলা", include_str!("../../linux-gtk/src/i18n/bn.json")),
    ("de", "Deutsch", include_str!("../../linux-gtk/src/i18n/de.json")),
    ("es", "Español", include_str!("../../linux-gtk/src/i18n/es.json")),
    ("fr", "Français", include_str!("../../linux-gtk/src/i18n/fr.json")),
    ("hi", "हिन्दी", include_str!("../../linux-gtk/src/i18n/hi.json")),
    ("id", "Bahasa Indonesia", include_str!("../../linux-gtk/src/i18n/id.json")),
    ("it", "Italiano", include_str!("../../linux-gtk/src/i18n/it.json")),
    ("ja", "日本語", include_str!("../../linux-gtk/src/i18n/ja.json")),
    ("ko", "한국어", include_str!("../../linux-gtk/src/i18n/ko.json")),
    ("nl", "Nederlands", include_str!("../../linux-gtk/src/i18n/nl.json")),
    ("pl", "Polski", include_str!("../../linux-gtk/src/i18n/pl.json")),
    ("pt-BR", "Português (Brasil)", include_str!("../../linux-gtk/src/i18n/pt-BR.json")),
    ("ru", "Русский", include_str!("../../linux-gtk/src/i18n/ru.json")),
    ("tr", "Türkçe", include_str!("../../linux-gtk/src/i18n/tr.json")),
    ("uk", "Українська", include_str!("../../linux-gtk/src/i18n/uk.json")),
    ("vi", "Tiếng Việt", include_str!("../../linux-gtk/src/i18n/vi.json")),
    ("zh-CN", "简体中文", include_str!("../../linux-gtk/src/i18n/zh-CN.json")),
    ("zh-TW", "繁體中文", include_str!("../../linux-gtk/src/i18n/zh-TW.json")),
];

struct Catalog {
    exact: HashMap<String, String>,
    /// By `loose` key, for Mac's capitals and spelling.
    loose: HashMap<String, String>,
}

static ACTIVE: OnceLock<Catalog> = OnceLock::new();

fn loose(text: &str) -> String {
    text.to_lowercase().replace("colour", "color").replace('…', "...").replace('’', "'")
}

/// The saved choice: a code from `LANGUAGES`, or "system".
pub fn chosen() -> String {
    crate::theme::load()["language"].as_str().unwrap_or("system").to_owned()
}

#[cfg(target_os = "macos")]
/// Load the chosen language's catalog (once, at launch).
pub fn init() {
    let choice = chosen();
    let code = if choice == "system" { system_language() } else { choice };
    let catalog = LANGUAGES
        .iter()
        .find(|(known, _, _)| *known == code)
        .or_else(|| {
            let base = code.split('-').next().unwrap_or("");
            LANGUAGES.iter().find(|(known, _, _)| known.split('-').next() == Some(base))
        })
        .map_or("{}", |(_, _, catalog)| *catalog);
    let exact: HashMap<String, String> = serde_json::from_str(catalog).unwrap_or_default();
    let loose = exact.iter().filter(|(_, value)| !value.is_empty()).map(|(key, value)| (self::loose(key), value.clone())).collect();
    let _ = ACTIVE.set(Catalog { exact, loose });
}

#[cfg(target_os = "macos")]
/// macOS's first preferred language, as a catalog code.
pub fn system_language() -> String {
    let first = objc2_foundation::NSLocale::preferredLanguages().firstObject().map(|tag| tag.to_string()).unwrap_or_default();
    match first.as_str() {
        tag if tag.starts_with("zh-Hant") || tag.starts_with("zh-TW") || tag.starts_with("zh-HK") => "zh-TW".into(),
        tag if tag.starts_with("zh") => "zh-CN".into(),
        tag if tag.starts_with("pt") => "pt-BR".into(),
        tag => tag.split('-').next().unwrap_or("en").to_owned(),
    }
}

/// The translation of `source`, or `source` itself.
pub fn tr(source: &str) -> String {
    let Some(catalog) = ACTIVE.get() else { return source.to_owned() };
    catalog
        .exact
        .get(source)
        .filter(|text| !text.is_empty())
        .or_else(|| catalog.loose.get(&loose(source)))
        .cloned()
        .unwrap_or_else(|| source.to_owned())
}
