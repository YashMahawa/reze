//! Interface language, as GTK's and the AppKit app's: Settings › Language
//! (else the system's language) picks one of GTK's catalogs, English source
//! text to translation, loaded once at launch; a missing entry shows
//! English. The choice is GTK's `[Interface] Language` on Linux and the
//! AppKit app's `language` on macOS. Applies after a restart.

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

/// The settings key (GTK's ini on Linux through the JSON-to-ini table).
pub const KEY: &str = "language";

struct Catalog {
    code: &'static str,
    exact: HashMap<String, String>,
    /// By `loose` key, for small differences in capitals and spelling.
    loose: HashMap<String, String>,
}

static ACTIVE: OnceLock<Catalog> = OnceLock::new();

fn loose(text: &str) -> String {
    text.to_lowercase().replace("colour", "color").replace('…', "...").replace('’', "'")
}

/// The saved choice: a code from `LANGUAGES`, or "system".
pub fn chosen() -> String {
    crate::theme::load()[KEY]
        .as_str()
        .filter(|code| *code == "system" || find(code).is_some())
        .unwrap_or("system")
        .to_owned()
}

pub fn choose(code: &str) {
    let _ = crate::theme::save(KEY, serde_json::Value::String(code.to_owned()));
}

fn find(code: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    LANGUAGES.iter().find(|(known, _, _)| known.eq_ignore_ascii_case(code))
}

/// GTK's match of locale names (`pt_BR.UTF-8`, `zh_TW`, `de`) to a catalog.
fn match_locales(names: &[String]) -> &'static str {
    for name in names {
        let base = name.split(['.', '@']).next().unwrap_or("").replace('_', "-");
        if base.is_empty() || base == "C" || base == "POSIX" {
            continue;
        }
        let lower = base.to_ascii_lowercase();
        let primary = lower.split('-').next().unwrap_or("");
        let code = match primary {
            "zh" if ["zh-tw", "zh-hk", "zh-mo", "zh-hant"].iter().any(|tag| lower.starts_with(tag)) => "zh-TW",
            "zh" => "zh-CN",
            "pt" => "pt-BR",
            other => other,
        };
        if let Some((code, _, _)) = find(code) {
            return code;
        }
    }
    "en"
}

/// The system's language as a catalog code: macOS's first preferred
/// language, else the locale environment (`LANGUAGE`, `LC_ALL`,
/// `LC_MESSAGES`, `LANG`, as glib reads them).
pub fn system_language() -> &'static str {
    let mut names = Vec::new();
    #[cfg(target_os = "macos")]
    names.extend(objc2_foundation::NSLocale::preferredLanguages().iter().map(|tag| tag.to_string()));
    if let Ok(list) = std::env::var("LANGUAGE") {
        names.extend(list.split(':').map(str::to_owned));
    }
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(key) {
            names.push(value);
        }
    }
    match_locales(&names)
}

/// The language a choice resolves to now.
pub fn resolve(choice: &str) -> &'static str {
    find(choice).map_or_else(system_language, |(code, _, _)| code)
}

/// The language in use (English before `init`).
pub fn current() -> &'static str {
    ACTIVE.get().map_or("en", |catalog| catalog.code)
}

/// A language's own name.
pub fn native(code: &str) -> &'static str {
    find(code).map_or("English", |(_, name, _)| name)
}

/// Load the chosen language's catalog, once, before the first window.
/// `REZE_UI_LANGUAGE` overrides it (screenshots and tests).
pub fn init() {
    let choice = std::env::var("REZE_UI_LANGUAGE").ok().filter(|code| find(code).is_some()).unwrap_or_else(chosen);
    let code = resolve(&choice);
    let catalog = find(code).map_or("{}", |(_, _, catalog)| *catalog);
    let exact: HashMap<String, String> = serde_json::from_str(catalog).unwrap_or_default();
    let loose = exact.iter().filter(|(_, value)| !value.is_empty()).map(|(key, value)| (self::loose(key), value.clone())).collect();
    let _ = ACTIVE.set(Catalog { code, exact, loose });
}

/// The translation of `source`, or `source` itself.
pub fn tr(source: &'static str) -> &'static str {
    let Some(catalog) = ACTIVE.get() else { return source };
    catalog
        .exact
        .get(source)
        .filter(|text| !text.is_empty())
        .or_else(|| catalog.loose.get(&loose(source)))
        .map(String::as_str)
        .unwrap_or(source)
}

/// `tr` for text known only at run time (shared services' messages).
pub fn tr_dynamic(source: &str) -> String {
    let Some(catalog) = ACTIVE.get() else { return source.to_owned() };
    catalog
        .exact
        .get(source)
        .filter(|text| !text.is_empty())
        .or_else(|| catalog.loose.get(&loose(source)))
        .cloned()
        .unwrap_or_else(|| source.to_owned())
}

/// `tr` for text with `{name}` placeholders, filled in after translating.
pub fn trf(source: &'static str, values: &[(&str, &str)]) -> String {
    let mut text = tr(source).to_owned();
    for (name, value) in values {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GPUI's own wording that GTK's catalogs don't carry: shown in English
    /// until GTK gains the string (its catalogs may hold GTK's sources only).
    const UNTRANSLATED: &[&str] = &[
        "Battery",
        "Frame rate while saving power",
        "Applies when the system's power saver is on. A screen that cannot run a choice uses the nearest rate below it.",
        "How Reze behaves while the system saves power.",
        "{step} of {count}",
        "The note changed; read it again and retry.",
        "Use a hostname like notes.example.com.",
        "Not found.",
        "Drafts and recovered copies",
        "Searches every note in the workspace folder and the open tabs.",
        "Searches the open notes. Open a folder to search it too.",
        "Services",
        "Quit Reze",
        "New Tab",
        "Open Folder…",
        "Save As…",
        "Toggle Sidebar",
        "No results",
        "Copied the picture.",
        "Could not copy the picture.",
        "Copied the SVG.",
        "Copied the table as Markdown.",
        "Copied the code.",
        "Copied the LaTeX.",
        "It is not a self-contained SVG image.",
        "This kind of image can't be read.",
        "That doesn't look like a package name.",
        "Install python3 with your package manager, then come back here.",
        "Use the default Python",
        "Installed in {python}",
        "Listing packages…",
        "Working…",
        "Running…",
        "This page is being rebuilt for the GPUI app. Its choices are kept in the shared settings file, so the GTK app's values still apply.",
        "This is an experimental GPUI build from the GPUI-experimental branch. Release builds come from the release page.",
        "Reze {version} (GPUI). Checking asks GitHub for the latest published release; nothing is downloaded or installed.",
        "Version {version}",
        "What Reze keeps on this computer.",
        "Automatic",
        "Menus, buttons and settings grow with this. Note text follows Reading › Text size.",
        "Turns off springs, slides and fades.",
        "Larger interface text, clearer focus and calmer motion.",
        "{shortcut} opens Settings. Screen readers announce buttons, switches and messages where the platform lets GPUI apps take part.",
        "Review LaTeX repairs (the wrench button in the toolbar) lists every suggested fix in the open note before anything changes.",
        "How notes read in every mode.",
        "Select a shortcut, then press the combination you want. ⌘, ⌥ and function keys are supported. Delete disables a shortcut.",
        "Drawn with GPUI on the GPU, on the same Rust document engine as Reze for Linux, Windows, macOS and Android.",
        "One app, every desktop",
        "Open folder…",
        "Show or hide the sidebar",
        "1 command",
        "Could not save the picture.",
        "Insert",
        "No folder",
        "Could not save shortcuts. {error}",
        "Could not save the setting. {error}",
        "Close the notes in this folder before renaming it.",
        "Download update",
        "Install and restart",
        "Download and install updates automatically",
        "A downloaded version is installed when you close Reze.",
        "Reze {latest} is downloaded. Restart to install it.",
        "Reze {latest} has no update for this build yet.",
        "Reze cannot replace {path}: it is read-only.",
    ];

    /// The literal text of every `tr("…")` and `trf("…", …)` in a source.
    fn marked(source: &str) -> Vec<String> {
        let code = source.split("#[cfg(test)]").next().unwrap_or_default();
        let mut found = Vec::new();
        for name in ["tr(", "trf("] {
            for (at, _) in code.match_indices(name) {
                if code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let Some(rest) = code[at + name.len()..].trim_start().strip_prefix('"') else { continue };
                let mut text = String::new();
                let mut chars = rest.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => text.push('\n'),
                            Some(other) => text.push(other),
                            None => {}
                        },
                        other => text.push(other),
                    }
                }
                found.push(text);
            }
        }
        found
    }

    fn sources(folder: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") && path.file_name().is_some_and(|n| n != "i18n.rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn marked_strings_are_found() {
        let source = r#"tr("One \"two\""); crate::i18n::trf(
            "{count} notes", &[]); str("no"); tr(label);"#;
        assert_eq!(marked(source), ["One \"two\"", "{count} notes"]);
    }

    /// A marked string is in GTK's catalogs, or listed above as GPUI's own:
    /// a typo in a key would otherwise silently stay English.
    #[test]
    fn marked_strings_are_in_the_catalogs() {
        let mut files = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut missing = Vec::new();
        for (code, _, catalog) in LANGUAGES.iter().skip(1) {
            let catalog: HashMap<String, String> = serde_json::from_str(catalog).unwrap();
            let keys: std::collections::HashSet<String> = catalog.keys().map(|key| loose(key)).collect();
            for file in &files {
                for text in marked(&std::fs::read_to_string(file).unwrap()) {
                    if !keys.contains(&loose(&text)) && !UNTRANSLATED.contains(&text.as_str()) {
                        missing.push(format!("{code}: {}: {text:?}", file.display()));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "not in the catalogs:\n{}", missing.join("\n"));
    }

    #[test]
    fn locales_match_gtk() {
        assert_eq!(match_locales(&["pt_BR.UTF-8".into()]), "pt-BR");
        assert_eq!(match_locales(&["zh_TW".into()]), "zh-TW");
        assert_eq!(match_locales(&["C".into(), "de_DE.UTF-8".into()]), "de");
        assert_eq!(match_locales(&["xx".into()]), "en");
        for (_, _, catalog) in LANGUAGES {
            assert!(serde_json::from_str::<HashMap<String, String>>(catalog).is_ok());
        }
    }
}

/// Interface direction is separate from the first strong character in a
/// paragraph. It must never reorder source bytes, charts or math.
pub fn rtl() -> bool {
    current() == "ar"
}

pub trait UiLayout: gpui::Styled + Sized {
    fn ui_row(self) -> Self {
        if rtl() { self.flex().flex_row_reverse() } else { self.flex().flex_row() }
    }

    fn ui_padding(self, start: gpui::Pixels, end: gpui::Pixels) -> Self {
        if rtl() { self.pr(start).pl(end) } else { self.pl(start).pr(end) }
    }

    fn ui_end(self, distance: gpui::Pixels) -> Self {
        if rtl() { self.left(distance) } else { self.right(distance) }
    }

    fn ui_divider(self) -> Self {
        if rtl() { self.border_l_1() } else { self.border_r_1() }
    }
}
impl<T: gpui::Styled> UiLayout for T {}
