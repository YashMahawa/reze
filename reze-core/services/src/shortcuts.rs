//! The editable keyboard shortcuts every desktop offers (Settings →
//! Keyboard shortcuts): GTK's actions, labels, order and defaults
//! (`linux-gtk/src/shortcuts.rs`), in a toolkit-neutral form a platform maps
//! its own key events onto. A combination is written as it reads
//! ("Ctrl+Shift+T", "F3", "Ctrl+PgUp"); a saved choice replaces an action's
//! defaults, and an empty one disables it.
use std::collections::BTreeMap;

pub struct Shortcut {
    pub id: &'static str,
    pub label: &'static str,
    pub defaults: &'static [&'static str],
}

const fn entry(id: &'static str, label: &'static str, defaults: &'static [&'static str]) -> Shortcut {
    Shortcut { id, label, defaults }
}

pub const SHORTCUTS: &[Shortcut] = &[
    entry("new_window", "New window", &["Ctrl+N", "Ctrl+Shift+N"]),
    entry("new_note", "New note", &["Ctrl+T"]),
    entry("open", "Open note", &["Ctrl+O"]),
    entry("save", "Save note", &["Ctrl+S"]),
    entry("save_as", "Save as", &["Ctrl+Shift+S"]),
    entry("undo", "Undo", &["Ctrl+Z"]),
    entry("redo", "Redo", &["Ctrl+Y"]),
    entry("find", "Find in note", &["Ctrl+F"]),
    entry("replace", "Find and replace", &["Ctrl+H"]),
    entry("find-word", "Match whole word", &["Alt+W"]),
    entry("find-regex", "Regular expression", &["Alt+R"]),
    entry("find_next", "Find next match", &["F3"]),
    entry("find_previous", "Find previous match", &["Shift+F3"]),
    entry("quick_switcher", "Quick switcher", &["Ctrl+P"]),
    entry("search_folder", "Search across notes", &["Ctrl+Shift+F"]),
    entry("close_tab", "Close note tab", &["Ctrl+W"]),
    entry("next_tab", "Next tab", &["Ctrl+Tab", "Ctrl+PgDown"]),
    entry("previous_tab", "Previous tab", &["Ctrl+Shift+Tab", "Ctrl+PgUp"]),
    entry("move_tab_left", "Move tab left", &["Ctrl+Shift+PgUp"]),
    entry("move_tab_right", "Move tab right", &["Ctrl+Shift+PgDown"]),
    entry("reopen_tab", "Reopen closed tab", &["Ctrl+Shift+T"]),
    entry("tab_1", "Switch to tab 1", &["Ctrl+1"]),
    entry("tab_2", "Switch to tab 2", &["Ctrl+2"]),
    entry("tab_3", "Switch to tab 3", &["Ctrl+3"]),
    entry("tab_4", "Switch to tab 4", &["Ctrl+4"]),
    entry("tab_5", "Switch to tab 5", &["Ctrl+5"]),
    entry("tab_6", "Switch to tab 6", &["Ctrl+6"]),
    entry("tab_7", "Switch to tab 7", &["Ctrl+7"]),
    entry("tab_8", "Switch to tab 8", &["Ctrl+8"]),
    entry("tab_9", "Switch to tab 9", &["Ctrl+9"]),
    entry("close_window", "Close window", &["Ctrl+Shift+W"]),
    entry("settings", "Settings", &["Ctrl+,"]),
    entry("fullscreen", "Toggle fullscreen", &["F11"]),
    entry("zoom_in", "Zoom in", &["Ctrl++", "Ctrl+="]),
    entry("zoom_out", "Zoom out", &["Ctrl+-"]),
    entry("zoom_reset", "Reset zoom", &["Ctrl+0"]),
    entry("typewriter_scroll", "Toggle typewriter scrolling", &["Ctrl+Alt+T"]),
    entry("mode_live", "Live mode", &["Ctrl+Alt+1"]),
    entry("mode_editor", "Source mode", &["Ctrl+Alt+2"]),
    entry("mode_reader", "Read mode", &["Ctrl+Alt+3"]),
    entry("mode_split", "Split mode", &["Ctrl+Alt+4"]),
];

/// A key with its modifiers. `key` is the key's name as a combination shows
/// it: an upper-case letter, a digit, "F1"–"F24", "Tab", "PgUp", "PgDown",
/// "Esc", or a punctuation character ("," "=" "+" "-").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

impl Combo {
    /// "Ctrl+Shift+T" → the combination; None for an unknown form.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        // The key is last; "+" itself may be the key ("Ctrl++").
        let (mods, key) = match text.strip_suffix("++") {
            Some(rest) => (format!("{rest}+"), "+".to_owned()),
            None => match text.rsplit_once('+') {
                Some((mods, key)) => (format!("{mods}+"), key.to_owned()),
                None => (String::new(), text.to_owned()),
            },
        };
        let mut combo = Combo { ctrl: false, alt: false, shift: false, key: normal_key(&key)? };
        for part in mods.split('+').filter(|part| !part.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => combo.ctrl = true,
                "alt" => combo.alt = true,
                "shift" => combo.shift = true,
                _ => return None,
            }
        }
        Some(combo)
    }

    /// Whether it may be a shortcut: a key with Ctrl or Alt, a function key
    /// or Esc (GTK's rule).
    pub fn usable(&self) -> bool {
        self.ctrl || self.alt || self.key.starts_with('F') && self.key.len() > 1 || self.key == "Esc"
    }

    /// The combination as Settings shows it, in GTK's order.
    pub fn label(&self) -> String {
        let mut text = String::new();
        for (on, name) in [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                text.push_str(name);
            }
        }
        text.push_str(&self.key);
        text
    }
}

fn normal_key(key: &str) -> Option<String> {
    let key = key.trim();
    let upper = key.to_ascii_uppercase();
    let named = match upper.as_str() {
        "TAB" => "Tab",
        "PGUP" | "PAGEUP" | "PAGE_UP" => "PgUp",
        "PGDOWN" | "PAGEDOWN" | "PAGE_DOWN" => "PgDown",
        "ESC" | "ESCAPE" => "Esc",
        "COMMA" => ",",
        "EQUAL" => "=",
        "PLUS" => "+",
        "MINUS" => "-",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_owned());
    }
    let mut chars = upper.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() || ",=+-.;'/[]\\`".contains(c) => Some(c.to_string()),
        (Some('F'), Some(_)) if upper[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => Some(upper),
        _ => None,
    }
}

/// The saved choices: an action's combinations, replacing its defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bindings {
    chosen: BTreeMap<String, Vec<Combo>>,
}

impl Bindings {
    /// From the saved text: one `id=Ctrl+T Ctrl+Shift+N` line per changed
    /// action (nothing after `=` disables it).
    pub fn parse(text: &str) -> Self {
        let mut chosen = BTreeMap::new();
        for line in text.lines() {
            let Some((id, keys)) = line.split_once('=') else { continue };
            let id = id.trim();
            if SHORTCUTS.iter().any(|shortcut| shortcut.id == id) {
                chosen.insert(id.to_owned(), keys.split_whitespace().filter_map(Combo::parse).collect());
            }
        }
        Self { chosen }
    }

    pub fn to_text(&self) -> String {
        self.chosen
            .iter()
            .map(|(id, combos)| format!("{id}={}\n", combos.iter().map(Combo::label).collect::<Vec<_>>().join(" ")))
            .collect()
    }

    /// The combinations bound to `id`: the saved choice, else the defaults.
    pub fn combos(&self, id: &str) -> Vec<Combo> {
        match self.chosen.get(id) {
            Some(combos) => combos.clone(),
            None => SHORTCUTS
                .iter()
                .find(|shortcut| shortcut.id == id)
                .map(|shortcut| shortcut.defaults.iter().filter_map(|text| Combo::parse(text)).collect())
                .unwrap_or_default(),
        }
    }

    /// Settings' row text: every combination, or "Disabled".
    pub fn label(&self, id: &str) -> String {
        let combos = self.combos(id);
        if combos.is_empty() {
            "Disabled".to_owned()
        } else {
            combos.iter().map(Combo::label).collect::<Vec<_>>().join("  /  ")
        }
    }

    /// The action a key press runs, if any.
    pub fn action(&self, pressed: &Combo) -> Option<&'static str> {
        SHORTCUTS.iter().map(|shortcut| shortcut.id).find(|id| self.combos(id).contains(pressed))
    }

    /// Bind `combo` alone to `id` (None disables it). Another action using
    /// the same combination gives it up. Returns that action, if any.
    pub fn set(&mut self, id: &str, combo: Option<Combo>) -> Option<&'static str> {
        let mut taken = None;
        if let Some(combo) = &combo {
            for other in SHORTCUTS.iter().map(|shortcut| shortcut.id).filter(|other| *other != id) {
                let mut combos = self.combos(other);
                if combos.contains(combo) {
                    combos.retain(|kept| kept != combo);
                    self.chosen.insert(other.to_owned(), combos);
                    taken = Some(other);
                }
            }
        }
        self.chosen.insert(id.to_owned(), combo.into_iter().collect());
        self.tidy();
        taken
    }

    /// Every action back to its defaults.
    pub fn reset(&mut self) {
        self.chosen.clear();
    }

    /// Choices equal to the defaults are not kept.
    fn tidy(&mut self) {
        let defaults = Bindings::default();
        self.chosen.retain(|id, combos| *combos != defaults.combos(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_labels() {
        for text in ["Ctrl+Shift+T", "F3", "Shift+F3", "Ctrl++", "Ctrl+,", "Ctrl+PgUp", "Ctrl+Alt+1", "Alt+W", "Ctrl+-"] {
            assert_eq!(Combo::parse(text).unwrap().label(), text);
        }
        assert!(Combo::parse("Ctrl+Hyper+T").is_none());
        assert!(!Combo::parse("T").unwrap().usable());
        assert!(Combo::parse("F11").unwrap().usable());
        for shortcut in SHORTCUTS {
            for text in shortcut.defaults {
                assert!(Combo::parse(text).is_some_and(|combo| combo.usable()), "{text}");
            }
        }
    }

    #[test]
    fn gtk_defaults_new_tab_and_window() {
        let bindings = Bindings::default();
        assert_eq!(bindings.action(&Combo::parse("Ctrl+T").unwrap()), Some("new_note"));
        assert_eq!(bindings.action(&Combo::parse("Ctrl+N").unwrap()), Some("new_window"));
        assert_eq!(SHORTCUTS.len(), 41);
    }

    #[test]
    fn rebinding_takes_the_combo_and_round_trips() {
        let mut bindings = Bindings::default();
        let taken = bindings.set("open", Combo::parse("Ctrl+T"));
        assert_eq!(taken, Some("new_note"));
        assert_eq!(bindings.label("new_note"), "Disabled");
        assert_eq!(bindings.action(&Combo::parse("Ctrl+T").unwrap()), Some("open"));
        let again = Bindings::parse(&bindings.to_text());
        assert_eq!(again, bindings);
        bindings.set("find", None);
        assert!(bindings.combos("find").is_empty());
        bindings.reset();
        assert_eq!(bindings, Bindings::default());
    }
}
