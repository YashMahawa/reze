//! A note's front matter as the properties card shows it: title and
//! subtitle, then author, date, description, tags and aliases as GTK's, then
//! every other property in the order written, as Obsidian's.

use reze_core::frontmatter::{parse_frontmatter, YamlValue};

#[derive(Debug, Default, PartialEq)]
pub struct Properties {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub authors: Vec<String>,
    pub date: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    /// Every property not shown above, by its key as written.
    pub others: Vec<(String, Value)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Bool(bool),
    List(Vec<String>),
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    for quote in ['"', '\''] {
        if value.len() >= 2 && value.starts_with(quote) && value.ends_with(quote) {
            return value[1..value.len() - 1].to_owned();
        }
    }
    value.to_owned()
}

/// The YAML between the delimiters, and where the note's body starts.
fn block(markdown: &str) -> Option<(&str, usize)> {
    let body = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let rest = body.strip_prefix("---\n").or_else(|| body.strip_prefix("---\r\n"))?;
    let end = rest
        .match_indices('\n')
        .map(|(at, _)| at + 1)
        .chain(std::iter::once(0))
        .find(|&at| matches!(rest[at..].lines().next().unwrap_or("").trim_end(), "---" | "..."))?;
    let after = rest[end..].find('\n').map_or(rest.len(), |at| end + at + 1);
    Some((&rest[..end], markdown.len() - rest.len() + after))
}

/// Where the note's text starts, past any front matter.
pub fn body_start(markdown: &str) -> usize {
    block(markdown).map_or(0, |(_, end)| end)
}

/// A value as one line of text; a list inside a list is an unquoted
/// `[[wikilink]]`.
fn line(value: &YamlValue) -> String {
    match value {
        YamlValue::Null => String::new(),
        YamlValue::Bool(value) => value.to_string(),
        YamlValue::String(text) => text.trim().to_owned(),
        YamlValue::Seq(items) => match items.as_slice() {
            [YamlValue::Seq(inner)] => format!("[[{}]]", inner.iter().map(line).collect::<Vec<_>>().join(", ")),
            _ => items.iter().map(line).collect::<Vec<_>>().join(", "),
        },
        YamlValue::Map(map) => map.iter().map(|(key, value)| format!("{key}: {}", line(value))).collect::<Vec<_>>().join(", "),
    }
}

fn value(value: &YamlValue) -> Value {
    match value {
        YamlValue::Bool(value) => Value::Bool(*value),
        YamlValue::Seq(items) if !matches!(items.as_slice(), [YamlValue::Seq(_)]) => {
            Value::List(items.iter().map(line).filter(|item| !item.is_empty()).collect())
        }
        other => Value::Text(line(other)),
    }
}

/// The top-level keys in the order written, each with its value. YAML the
/// parser refuses is still read line by line.
fn entries(markdown: &str, yaml: &str) -> Vec<(String, Value)> {
    let parsed = parse_frontmatter(markdown).map(|found| found.entries);
    let mut entries: Vec<(String, Value)> = Vec::new();
    for text in yaml.lines() {
        if text.trim().is_empty() || text.trim_start().starts_with('#') {
            continue;
        }
        if text.starts_with([' ', '\t', '-']) {
            // An item of the list above, when the parser gave nothing.
            if parsed.is_none() {
                if let (Some(item), Some((_, last))) = (text.trim_start().strip_prefix("- "), entries.last_mut()) {
                    match last {
                        Value::List(items) => items.push(unquote(item)),
                        Value::Text(text) if text.is_empty() => *last = Value::List(vec![unquote(item)]),
                        _ => {}
                    }
                }
            }
            continue;
        }
        let Some((key, rest)) = text.split_once(':') else { continue };
        let key = unquote(key);
        if entries.iter().any(|(seen, _)| *seen == key) {
            continue;
        }
        let found = match &parsed {
            Some(map) => match map.get(&key) {
                Some(found) => value(found),
                None => continue,
            },
            None => {
                let rest = rest.trim();
                match rest.strip_prefix('[').filter(|_| !rest.starts_with("[[")).and_then(|rest| rest.strip_suffix(']')) {
                    Some(inner) => Value::List(inner.split(',').map(unquote).filter(|item| !item.is_empty()).collect()),
                    None => Value::Text(unquote(rest)),
                }
            }
        };
        entries.push((key, found));
    }
    entries
}

/// Take the first of `keys` the note has and `wanted` accepts.
fn take<T>(entries: &mut Vec<(String, Value)>, keys: &[&str], wanted: impl Fn(&Value) -> Option<T>) -> Option<T> {
    for key in keys {
        let Some(index) = entries.iter().position(|(name, _)| name.eq_ignore_ascii_case(key)) else { continue };
        if let Some(found) = wanted(&entries[index].1) {
            entries.remove(index);
            return Some(found);
        }
    }
    None
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn list(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::List(items) if !items.is_empty() => Some(items.clone()),
        Value::Text(text) if !text.is_empty() => Some(text.split(',').map(|item| item.trim().to_owned()).filter(|item| !item.is_empty()).collect()),
        _ => None,
    }
}

/// Parse the leading `---` block of a note, if it shows any properties.
pub fn parse(markdown: &str) -> Option<Properties> {
    let (yaml, _) = block(markdown)?;
    let mut entries = entries(markdown, yaml);
    let e = &mut entries;
    let author_name = |value: String| value.split('<').next().unwrap_or("").trim().to_owned();
    let mut properties = Properties {
        title: take(e, &["title"], scalar),
        subtitle: take(e, &["subtitle"], scalar),
        authors: take(e, &["author", "authors", "creator"], list).unwrap_or_default().into_iter().map(author_name).filter(|name| !name.is_empty()).collect(),
        date: take(e, &["date"], scalar),
        description: take(e, &["description", "subject", "abstract"], scalar),
        tags: take(e, &["tags", "tag", "keywords"], list).unwrap_or_default().into_iter().map(|tag| tag.trim_start_matches('#').to_owned()).filter(|tag| !tag.is_empty()).collect(),
        aliases: take(e, &["aliases", "alias"], list).unwrap_or_default(),
        others: Vec::new(),
    };
    properties.others = entries;
    (properties != Properties::default()).then_some(properties)
}

/// A value's text cut into plain words and links: `[[note|name]]`,
/// `[name](address)` and bare web or mail addresses.
pub fn links(text: &str) -> Vec<(String, Option<String>)> {
    static LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\[\[([^\[\]|]+)(?:\|([^\[\]]*))?\]\]|\[([^\[\]]+)\]\(<?([^()<>]+)>?\)|<?((?:https?://|mailto:)[^\s<>]*[^\s<>.,;:!?)\]])>?").unwrap()
    });
    let mut out = Vec::new();
    let mut at = 0;
    for found in LINK.captures_iter(text) {
        let whole = found.get(0).unwrap();
        if whole.start() > at {
            out.push((text[at..whole.start()].to_owned(), None));
        }
        let group = |index: usize| found.get(index).map(|group| group.as_str().trim().to_owned()).filter(|group| !group.is_empty());
        out.push(match (group(1), group(3), group(5)) {
            (Some(target), ..) => (group(2).unwrap_or_else(|| target.clone()), Some(target)),
            (_, Some(label), _) => (label, group(4)),
            (.., Some(address)) => (address.clone(), Some(address)),
            _ => (whole.as_str().to_owned(), None),
        });
        at = whole.end();
    }
    if at < text.len() {
        out.push((text[at..].to_owned(), None));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_common_frontmatter() {
        let note = "---\ntitle: \"dsa quiz 3 notes\"\ncourse: CSL2020\ndate: 2026-11-02\ntags: [DSA, heaps, '#graphs']\naliases:\n  - Quiz 3\n  - DSA\nauthor: Ada <ada@example.com>\n---\n\n# Body";
        let properties = parse(note).unwrap();
        assert_eq!(properties.title.as_deref(), Some("dsa quiz 3 notes"));
        assert_eq!(properties.date.as_deref(), Some("2026-11-02"));
        assert_eq!(properties.tags, ["DSA", "heaps", "graphs"]);
        assert_eq!(properties.aliases, ["Quiz 3", "DSA"]);
        assert_eq!(properties.authors, ["Ada"]);
        assert_eq!(properties.others, [("course".to_owned(), Value::Text("CSL2020".into()))]);
    }

    #[test]
    fn every_property_shows_in_the_order_written() {
        let note = "---\nzeta: 3.5\ndone: true\nrelated:\n  - \"[[Other]]\"\n  - two\nup: [[Index]]\nsite: https://x.org/a\nempty:\nsummary: |\n  one\n  two\nsubject: s\ndescription: d\n---\n";
        let properties = parse(note).unwrap();
        let text = |value: &str| Value::Text(value.into());
        assert_eq!(properties.description.as_deref(), Some("d"));
        assert_eq!(properties.others, [
            ("zeta".to_owned(), text("3.5")),
            ("done".to_owned(), Value::Bool(true)),
            ("related".to_owned(), Value::List(vec!["[[Other]]".into(), "two".into()])),
            ("up".to_owned(), text("[[Index]]")),
            ("site".to_owned(), text("https://x.org/a")),
            ("empty".to_owned(), text("")),
            ("summary".to_owned(), text("one\ntwo")),
            ("subject".to_owned(), text("s")),
        ]);
    }

    #[test]
    fn values_link_out() {
        assert_eq!(links("see [[A#B|there]], https://x.org/a."), [
            ("see ".to_owned(), None),
            ("there".to_owned(), Some("A#B".to_owned())),
            (", ".to_owned(), None),
            ("https://x.org/a".to_owned(), Some("https://x.org/a".to_owned())),
            (".".to_owned(), None),
        ]);
        assert_eq!(links("[site](https://x.org)"), [("site".to_owned(), Some("https://x.org".to_owned()))]);
    }

    #[test]
    fn notes_without_properties_show_no_card() {
        assert!(parse("# Title\n\n---\n").is_none());
        assert!(parse("---\n---\n\n# T\n").is_none());
        assert_eq!(body_start("---\na: b\n---\nbody"), "---\na: b\n---\n".len());
        assert_eq!(body_start("body"), 0);
    }
}
