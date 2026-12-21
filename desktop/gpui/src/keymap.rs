//! The editable shortcuts (Settings › Keyboard shortcuts): the shared
//! table's bindings, kept where each desktop keeps them. On Linux that is
//! GTK's `[Shortcuts]` group in `native-gtk.ini`, written as GTK
//! accelerators ("<Control><Shift>t"), so a change in either app shows in
//! the other. On macOS the GPUI app keeps its own `gpuiShortcuts` in the
//! settings file, since the AppKit app binds menu items instead.

use std::sync::Mutex;

use reze_services::shortcuts::{Bindings, Combo, SHORTCUTS};

const GROUP: &str = "Shortcuts";
const JSON_KEY: &str = "gpuiShortcuts";

static CURRENT: Mutex<Option<Bindings>> = Mutex::new(None);

/// The bindings in use (read once, then kept until changed here).
pub fn current() -> Bindings {
    let mut slot = CURRENT.lock().unwrap_or_else(|poison| poison.into_inner());
    slot.get_or_insert_with(load).clone()
}

fn load() -> Bindings {
    let mut lines = String::new();
    if cfg!(target_os = "macos") {
        if let Some(saved) = crate::theme::load().get(JSON_KEY).and_then(serde_json::Value::as_object) {
            for (id, keys) in saved {
                lines.push_str(&format!("{id}={}\n", keys.as_str().unwrap_or("")));
            }
        }
    } else {
        let text = crate::gtk_ini::path().and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
        for shortcut in SHORTCUTS {
            if let Some(accels) = crate::gtk_ini::get(&text, GROUP, shortcut.id) {
                let combos: Vec<String> = accels.split(' ').filter_map(from_accel).map(|combo| combo.label()).collect();
                lines.push_str(&format!("{}={}\n", shortcut.id, combos.join(" ")));
            }
        }
    }
    Bindings::parse(&lines)
}

/// Keep `bindings` and use them from now on.
pub fn store(bindings: Bindings) -> std::io::Result<()> {
    let defaults = Bindings::default();
    if cfg!(target_os = "macos") {
        let mut saved = serde_json::Map::new();
        for shortcut in SHORTCUTS {
            let combos = bindings.combos(shortcut.id);
            if combos != defaults.combos(shortcut.id) {
                let text: Vec<String> = combos.iter().map(Combo::label).collect();
                saved.insert(shortcut.id.to_owned(), serde_json::Value::String(text.join(" ")));
            }
        }
        crate::theme::save(JSON_KEY, serde_json::Value::Object(saved))?;
    } else {
        let path = crate::gtk_ini::path().ok_or_else(|| std::io::Error::other("no settings folder"))?;
        let mut text = std::fs::read_to_string(&path).unwrap_or_default();
        for shortcut in SHORTCUTS {
            let combos = bindings.combos(shortcut.id);
            text = if combos == defaults.combos(shortcut.id) {
                crate::gtk_ini::remove(&text, GROUP, shortcut.id)
            } else {
                let accels: Vec<String> = combos.iter().map(to_accel).collect();
                crate::gtk_ini::set(&text, GROUP, shortcut.id, &accels.join(" "))
            };
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let partial = path.with_extension("ini.partial");
        std::fs::write(&partial, text)?;
        std::fs::rename(&partial, &path)?;
    }
    *CURRENT.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(bindings);
    Ok(())
}

/// GTK's key names for the keys the shared table writes as characters.
const NAMES: &[(&str, &str)] = &[
    (",", "comma"),
    ("=", "equal"),
    ("+", "plus"),
    ("-", "minus"),
    (".", "period"),
    (";", "semicolon"),
    ("'", "apostrophe"),
    ("/", "slash"),
    ("[", "bracketleft"),
    ("]", "bracketright"),
    ("\\", "backslash"),
    ("`", "grave"),
    ("PgUp", "Page_Up"),
    ("PgDown", "Page_Down"),
    ("Esc", "Escape"),
    ("Tab", "Tab"),
];

/// The character a keypad key types, by GTK's or GPUI's name for it.
fn keypad(name: &str) -> Option<&str> {
    let bare = name.strip_prefix("KP_").unwrap_or(name);
    match bare.to_ascii_lowercase().as_str() {
        "add" => Some("+"),
        "subtract" => Some("-"),
        _ if name.starts_with("KP_") && bare.len() == 1 && bare.starts_with(|c: char| c.is_ascii_digit()) => Some(bare),
        _ => None,
    }
}

/// The keypad's twin of a combination on "+" or "-", which GPUI names
/// "add" and "subtract" (GTK binds `KP_Add` and `KP_Subtract` too).
pub fn keypad_twin(combo: &Combo) -> Option<Combo> {
    let key = match combo.key.as_str() {
        "+" => "add",
        "-" => "subtract",
        _ => return None,
    };
    let mut twin = combo.clone();
    twin.key = key.into();
    Some(twin)
}

/// A GTK accelerator ("<Control><Shift>Page_Up") as a combination; None
/// for keys the shared table has no name for (Super, other keypad keys).
pub fn from_accel(accel: &str) -> Option<Combo> {
    let mut rest = accel.trim();
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    while let Some(after) = rest.strip_prefix('<') {
        let (name, tail) = after.split_once('>')?;
        match name.to_ascii_lowercase().as_str() {
            "control" | "ctrl" | "primary" => ctrl = true,
            "alt" | "mod1" => alt = true,
            "shift" => shift = true,
            _ => return None,
        }
        rest = tail;
    }
    let key = keypad(rest).unwrap_or_else(|| NAMES.iter().find(|(_, gtk)| gtk.eq_ignore_ascii_case(rest)).map_or(rest, |(ours, _)| *ours));
    let mut combo = Combo::parse(key)?;
    combo.ctrl = ctrl;
    combo.alt = alt;
    combo.shift = shift;
    Some(combo)
}

/// A combination as a GTK accelerator.
pub fn to_accel(combo: &Combo) -> String {
    let mut text = String::new();
    for (on, name) in [(combo.ctrl, "<Control>"), (combo.alt, "<Alt>"), (combo.shift, "<Shift>")] {
        if on {
            text.push_str(name);
        }
    }
    match NAMES.iter().find(|(ours, _)| *ours == combo.key) {
        Some((_, gtk)) => text.push_str(gtk),
        None if combo.key.len() == 1 => text.push_str(&combo.key.to_ascii_lowercase()),
        None => text.push_str(&combo.key),
    }
    text
}

/// A key press as a combination for the recorder: ⌘ counts as Ctrl on
/// macOS, as the shared table writes it. None for a bare modifier.
pub fn from_keystroke(keystroke: &gpui::Keystroke) -> Option<Combo> {
    let modifiers = &keystroke.modifiers;
    let key = match keystroke.key.as_str() {
        "pageup" => "PgUp",
        "pagedown" => "PgDown",
        "escape" => "Esc",
        "tab" => "Tab",
        "shift" | "control" | "alt" | "platform" | "function" | "cmd" | "ctrl" => return None,
        other => keypad(other).unwrap_or(other),
    };
    let mut combo = Combo::parse(key)?;
    combo.ctrl = if cfg!(target_os = "macos") { modifiers.platform } else { modifiers.control };
    combo.alt = modifiers.alt;
    combo.shift = modifiers.shift;
    Some(combo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtk_accelerators_round_trip() {
        for accel in ["<Control><Shift>Page_Up", "<Control>comma", "F3", "<Shift>F3", "<Alt>w", "<Control><Alt>1", "<Control>Tab"] {
            let combo = from_accel(accel).unwrap_or_else(|| panic!("{accel}"));
            assert_eq!(to_accel(&combo), accel);
        }
        assert_eq!(from_accel("<Control>t").map(|combo| combo.label()).as_deref(), Some("Ctrl+T"));
        assert_eq!(from_accel("<Control>KP_Add"), from_accel("<Control>plus"));
        assert_eq!(from_accel("<Control>KP_0"), from_accel("<Control>0"));
        let minus = from_accel("<Control>minus").unwrap();
        assert_eq!(keypad_twin(&minus).map(|twin| crate::actions::keystroke(&twin)).as_deref(), Some("secondary-subtract"));
    }

    #[test]
    fn gtk_defaults_match_the_shared_table() {
        // The GTK app's own defaults read as the shared table's.
        let gtk = include_str!("../../linux-gtk/src/shortcuts.rs");
        let defaults = Bindings::default();
        for shortcut in SHORTCUTS {
            let marker = format!("entry(\"{}\"", shortcut.id);
            let Some(at) = gtk.find(&marker) else { continue };
            let line = &gtk[at..gtk[at..].find('\n').map_or(gtk.len(), |end| at + end)];
            let accels: Vec<&str> = line.split("&[").nth(1).unwrap_or("").split('"').skip(1).step_by(2).collect();
            let ours: Vec<Combo> = accels.iter().filter_map(|accel| from_accel(accel)).collect();
            assert!(ours.iter().all(|combo| defaults.combos(shortcut.id).contains(combo)), "{}", shortcut.id);
        }
    }
}
