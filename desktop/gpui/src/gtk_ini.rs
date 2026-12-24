//! The GTK build's own settings file (`native-gtk.ini`, a GLib key file)
//! for Reading, Writing, Source and Session settings, so the GPUI app on
//! Linux shares them with the GTK app: change the text size in one and the
//! other has it. On macOS the AppKit app keeps these in the JSON file, so
//! there this table isn't used.
//!
//! Only `[Group]` and `Key=value` lines are understood; everything else
//! (comments, other groups, keys this app doesn't know) is kept as written.

use serde_json::Value;
use std::path::{Path, PathBuf};

/// JSON key (the AppKit app's) → GTK group and key, and the value's kind.
pub const KEYS: &[(&str, &str, &str, Kind)] = &[
    ("textSize", "Reading", "TextPercent", Kind::Number),
    ("agentAccess", "Agent", "LiveAccess", Kind::Bool),
    ("cloudMode", "Agent", "CloudMode", Kind::Text),
    ("cloudHostname", "Agent", "CloudHostname", Kind::Text),
    ("cloudTokenInLink", "Agent", "CloudTokenInLink", Kind::Bool),
    ("cloudQuickUrl", "Agent", "CloudLastQuickUrl", Kind::Text),
    ("language", "Interface", "Language", Kind::Text),
    ("spellLanguages", "Writing", "SpellLanguages", Kind::Text),
    ("pythonInterpreter", "Python", "Interpreter", Kind::Text),
    ("interfaceScale", "Accessibility", "TextScale", Kind::Number),
    ("strongFocus", "Accessibility", "StrongFocus", Kind::Bool),
    ("touchpadScrollSpeed", "Reading", "TouchpadScrollSpeed", Kind::Number),
    ("readingWidth", "Reading", "WidthPercent", Kind::Number),
    ("lineHeight", "Reading", "LineHeight", Kind::Number),
    ("readingFont", "Reading", "FontFamily", Kind::Text),
    ("centerLock", "Reading", "CenterLock", Kind::Bool),
    ("latexAutofix", "Reading", "LatexAutofix", Kind::Bool),
    ("break_equations", "Reading", "BreakEquations", Kind::Bool),
    ("zoomOutReflow", "Reading", "ZoomOutReflow", Kind::Bool),
    ("zoom", "Reading", "Zoom", Kind::Number),
    ("autosave", "Writing", "Autosave", Kind::Bool),
    ("spellCheck", "Writing", "SpellCheck", Kind::Bool),
    ("grammarCheck", "Writing", "GrammarCheck", Kind::Bool),
    ("autoPair", "Writing", "AutoPair", Kind::Bool),
    ("formatButtons", "Writing", "FormatButtons", Kind::Bool),
    ("youtubeCards", "Writing", "YouTubeCards", Kind::Bool),
    ("splitScrollSync", "Writing", "SplitScrollSync", Kind::Bool),
    ("webPreviews", "Writing", "LoadWebPreviews", Kind::Bool),
    ("webImages", "Writing", "LoadWebImages", Kind::Bool),
    ("typewriter", "Source", "Typewriter", Kind::Bool),
    ("lineNumbers", "Source", "LineNumbers", Kind::Bool),
    ("sourceWrap", "Source", "Wrap", Kind::Bool),
    ("gpuiMode", "Session", "Mode", Kind::Text),
    ("splitRatio", "Session", "SplitRatio", Kind::Number),
    ("startup", "Session", "Startup", Kind::Text),
    ("restore_position", "Session", "RestorePosition", Kind::Bool),
    ("newNoteLocation", "Session", "NewNoteLocation", Kind::Text),
    ("language", "Interface", "Language", Kind::Text),
    ("sidebarWidth", "Window", "SidebarWidth", Kind::Number),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Number,
    Text,
}

pub fn path() -> Option<PathBuf> {
    crate::theme::config_dir().map(|dir| dir.join("native-gtk.ini"))
}

pub fn mapped(key: &str) -> Option<(&'static str, &'static str, Kind)> {
    KEYS.iter().find(|(json, ..)| *json == key).map(|(_, group, name, kind)| (*group, *name, *kind))
}

/// The value of `[group] key` in `text`, unescaped.
pub fn get<'a>(text: &'a str, group: &str, key: &str) -> Option<String> {
    let mut current = "";
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            current = name;
        } else if current == group {
            if let Some((name, value)) = line.split_once('=') {
                if name.trim() == key {
                    return Some(unescape(value.trim_start()));
                }
            }
        }
    }
    None
}

/// `text` with `[group] key` set to `value`, adding the group or key
/// where missing and keeping every other line.
pub fn set(text: &str, group: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut current = String::new();
    let mut group_end = None;
    for (index, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            current = name.to_owned();
            continue;
        }
        if current == group {
            group_end = Some(index + 1);
            if let Some((name, _)) = trimmed.split_once('=') {
                if name.trim() == key {
                    *line = format!("{key}={}", escape(value));
                    return lines.join("\n") + "\n";
                }
            }
        }
    }
    let entry = format!("{key}={}", escape(value));
    match group_end.or_else(|| lines.iter().position(|line| line.trim() == format!("[{group}]")).map(|at| at + 1)) {
        Some(at) => lines.insert(at, entry),
        None => {
            if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(format!("[{group}]"));
            lines.push(entry);
        }
    }
    lines.join("\n") + "\n"
}

/// `text` without `[group] key`, every other line kept.
pub fn remove(text: &str, group: &str, key: &str) -> String {
    let mut current = String::new();
    let mut kept = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            current = name.to_owned();
        } else if current == group && trimmed.split_once('=').is_some_and(|(name, _)| name.trim() == key) {
            continue;
        }
        kept.push(line);
    }
    if kept.is_empty() {
        String::new()
    } else {
        kept.join("\n") + "\n"
    }
}

fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn escape(value: &str) -> String {
    let mut out = String::new();
    for (index, c) in value.chars().enumerate() {
        match c {
            ' ' if index == 0 => out.push_str("\\s"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The GTK file's values under their JSON keys, to lay over the JSON.
pub fn overlay(value: &mut Value) {
    let Some(path) = path() else { return };
    let text = read(&path);
    if text.is_empty() {
        return;
    }
    for (json, group, key, kind) in KEYS {
        let Some(raw) = get(&text, group, key) else { continue };
        let parsed = match kind {
            Kind::Bool => match raw.trim() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => continue,
            },
            Kind::Number => match raw.trim().parse::<f64>() {
                Ok(number) if number.is_finite() => serde_json::json!(number),
                _ => continue,
            },
            Kind::Text => Value::String(raw),
        };
        value[*json] = parsed;
    }
}

/// Write one mapped key to the GTK file.
pub fn save(json_key: &str, next: &Value) -> std::io::Result<()> {
    let Some((group, key, kind)) = mapped(json_key) else { return Ok(()) };
    let path = path().ok_or_else(|| std::io::Error::other("no settings folder"))?;
    let text = match (kind, next) {
        (Kind::Bool, Value::Bool(on)) => on.to_string(),
        (Kind::Number, Value::Number(number)) => number.as_f64().map(|n| n.to_string()).unwrap_or_default(),
        (Kind::Text, Value::String(text)) => text.clone(),
        (_, Value::Null) => String::new(),
        _ => return Err(std::io::Error::other("unexpected value")),
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let updated = set(&read(&path), group, key, &text);
    let partial = path.with_extension("ini.partial");
    std::fs::write(&partial, updated)?;
    std::fs::rename(&partial, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_other_lines_and_adds_missing_keys() {
        let text = "# kept\n[Reading]\nTextPercent=110\nFontFamily=\\sInter\n\n[Window]\nSidebarWidth=300\n";
        assert_eq!(get(text, "Reading", "TextPercent").as_deref(), Some("110"));
        assert_eq!(get(text, "Reading", "FontFamily").as_deref(), Some(" Inter"));
        let changed = set(text, "Reading", "TextPercent", "125");
        assert!(changed.contains("TextPercent=125") && changed.contains("# kept") && changed.contains("SidebarWidth=300"));
        let added = set(&changed, "Reading", "LineHeight", "1.7");
        assert_eq!(get(&added, "Reading", "LineHeight").as_deref(), Some("1.7"));
        assert!(added.find("LineHeight").unwrap() < added.find("[Window]").unwrap());
        let grouped = set(&added, "Source", "Typewriter", "true");
        assert_eq!(get(&grouped, "Source", "Typewriter").as_deref(), Some("true"));
    }
}
