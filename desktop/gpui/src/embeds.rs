//! Note embeds, as Obsidian's: `![[Note]]`, `![[Note#Heading]]`,
//! `![[Note#A#B]]`, `![[Note#^block]]` and `![](note.md)` show the note (or
//! that part of it) in place. This is the finding and cutting; `read.rs`
//! draws it.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use reze_document::BlockKind;

use crate::links::Destination;

/// An embed inside an embed inside … stops here.
pub const MAX_DEPTH: usize = 4;
/// Embeds one top-level embed may pull in, itself included.
pub const MAX_NESTED: usize = 40;
/// A longer note is linked, not shown.
const MAX_BYTES: u64 = 2_000_000;

/// Whether an image target could name a note rather than a picture.
pub fn is_candidate(target: &str) -> bool {
    let target = target.trim();
    if target.is_empty() || target.contains("://") || target.starts_with("data:") || target.starts_with("mailto:") {
        return false;
    }
    let path = target.split('#').next().unwrap_or("");
    if path.is_empty() {
        return target.len() > 1;
    }
    let path = Path::new(path);
    crate::links::is_note_path(path) || !crate::links::names_other_file(&crate::layout::percent_decode(&path.to_string_lossy()))
}

/// The folder notes are looked for in: the workspace when it holds `note`,
/// else the note's own.
pub fn root_for(note: &Path, workspace: Option<&Path>) -> Option<PathBuf> {
    workspace
        .filter(|folder| note.canonicalize().ok().zip(folder.canonicalize().ok()).is_some_and(|(note, folder)| note.starts_with(folder)))
        .or_else(|| note.parent())
        .map(Path::to_path_buf)
}

pub struct Target {
    pub path: PathBuf,
    pub fragment: String,
    /// What heads the embed: the note's name and the part asked for.
    pub title: String,
}

/// The note (and part) `target`, embedded in `note`, names.
pub fn find(note: &Path, workspace: Option<&Path>, target: &str) -> Option<Target> {
    if !is_candidate(target) {
        return None;
    }
    let (path, fragment) = match Destination::parse(target.trim())? {
        Destination::Heading(fragment) => (note.to_path_buf(), fragment),
        Destination::Note { relative, heading } => {
            let root = root_for(note, workspace)?;
            (crate::links::resolve_link(note, &root, &relative)?, heading)
        }
        Destination::External(_) => return None,
    };
    let name = path.file_stem()?.to_string_lossy().into_owned();
    // A block's id names no part a reader knows.
    let parts: Vec<&str> = fragment.split('#').map(str::trim).filter(|part| !part.is_empty() && !part.starts_with('^')).collect();
    let title = std::iter::once(name.as_str()).chain(parts).collect::<Vec<_>>().join(" › ");
    Some(Target { path, fragment, title })
}

/// A note's text and, for a portable note, the pictures it holds.
pub fn load(path: &Path) -> Option<(String, Option<Arc<BTreeMap<String, String>>>)> {
    if std::fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("md").to_ascii_lowercase();
    Some(match reze_portable::Note::decode(std::fs::read(path).ok()?, &extension).ok()? {
        reze_portable::Note::Markdown { text, .. } => (text, None),
        reze_portable::Note::Portable { document, .. } => (document.markdown, Some(Arc::new(document.assets))),
    })
}

/// Changes when any of `files` does.
pub fn stamp<'a>(files: impl Iterator<Item = &'a PathBuf>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for path in files {
        path.hash(&mut hasher);
        let meta = std::fs::metadata(path).ok();
        meta.as_ref().map(|meta| meta.len()).hash(&mut hasher);
        meta.and_then(|meta| meta.modified().ok()).hash(&mut hasher);
    }
    hasher.finish()
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at.min(text.len())].rfind('\n').map_or(0, |found| found + 1)
}

struct Heading {
    start: usize,
    level: u8,
    title: String,
}

fn headings(text: &str) -> Vec<Heading> {
    reze_document::rich_presentation_html(text)
        .into_iter()
        .filter(|block| block.kind == BlockKind::Heading)
        .filter_map(|block| {
            let start = line_start(text, block.source_start.or(block.heading_source)?);
            Some(Heading { start, level: block.level, title: block.runs.iter().map(|run| run.text.as_str()).collect() })
        })
        .collect()
}

/// The section a `#A#B#…` path names: each heading looked for inside the
/// section of the one before. From its heading line to the next heading of
/// the same or a higher level.
pub fn heading_range(text: &str, fragment: &str) -> Option<Range<usize>> {
    let all = headings(text);
    let same = |title: &str, wanted: &str| {
        title.trim().eq_ignore_ascii_case(wanted) || reze_document::anchors::fragment_slug(wanted).is_some_and(|slug| reze_document::anchors::heading_slug(title) == slug)
    };
    let section_end = |index: usize| all[index + 1..].iter().find(|next| next.level <= all[index].level).map_or(text.len(), |next| next.start);
    let walk = |parts: &[&str]| {
        let mut within = 0..text.len();
        let mut from = 0;
        for part in parts {
            let index = (from..all.len()).find(|&index| within.contains(&all[index].start) && same(&all[index].title, part))?;
            within = all[index].start..section_end(index);
            from = index + 1;
        }
        Some(within)
    };
    // A heading may hold a `#` of its own ("C# notes"): the whole first.
    if let Some(index) = all.iter().position(|heading| heading.title.trim().eq_ignore_ascii_case(fragment.trim())) {
        return Some(all[index].start..section_end(index));
    }
    let parts: Vec<&str> = fragment.split('#').map(str::trim).filter(|part| !part.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    walk(&parts)
}

fn is_list_item(line: &str) -> bool {
    let line = line.trim_start_matches([' ', '\t', '>']);
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    matches!(line.as_bytes().get(digits..digits + 2), Some([b'-' | b'*' | b'+', b' ']) if digits == 0)
        || (digits > 0 && matches!(line.as_bytes().get(digits..digits + 2), Some([b'.' | b')', b' '])))
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// The block `^id` marks: the list item (with what is nested in it) or the
/// paragraph it ends, or, on a line of its own, the block before it.
pub fn block_range(text: &str, id: &str) -> Option<Range<usize>> {
    let id = id.trim_start_matches('^');
    let offset = reze_document::editing::block_offset(text, id)?;
    let at = text.char_indices().nth(offset).map_or(text.len(), |(byte, _)| byte);
    let lines: Vec<(usize, &str)> = text.split_inclusive('\n').scan(0, |from, line| {
        let start = *from;
        *from += line.len();
        Some((start, line.trim_end_matches(['\n', '\r'])))
    }).collect();
    let mut last = lines.iter().position(|(start, _)| *start == at)?;
    let own_line = lines[last].1.trim().strip_prefix('^') == Some(id);
    if own_line {
        last = (0..last).rev().find(|&i| !lines[i].1.trim().is_empty())?;
    }
    let fence = |line: &str| {
        let line = line.trim_start_matches([' ', '\t', '>']);
        ["```", "~~~", "$$"].into_iter().find(|mark| line.starts_with(mark))
    };
    let mut first = last;
    if let Some(mark) = own_line.then(|| fence(lines[last].1)).flatten() {
        first = (0..last).rev().find(|&i| fence(lines[i].1) == Some(mark)).unwrap_or(last);
    } else if !is_list_item(lines[last].1) && !lines[last].1.starts_with('#') {
        // Up to the block's first line: a blank line, a heading or the list
        // item whose continuation this is.
        while first > 0 {
            let above = lines[first - 1].1;
            if above.trim().is_empty() || above.starts_with('#') || (first - 1 == 0 && above == "---") {
                break;
            }
            first -= 1;
            if !own_line && is_list_item(above) && indent(lines[last].1) > indent(above) {
                break;
            }
        }
    }
    let mut end = last;
    if !own_line && is_list_item(lines[last].1) {
        let base = indent(lines[last].1);
        end = (last + 1..lines.len()).take_while(|&i| !lines[i].1.trim().is_empty() && indent(lines[i].1) > base).last().unwrap_or(last);
    }
    let stop = lines.get(end + 1).map_or(text.len(), |(start, _)| *start);
    Some(lines[first].0..stop)
}

/// The Markdown an embed of `fragment` shows: the whole note without its
/// properties, a section or a block, with the note's link and footnote
/// definitions so references still resolve. `None`: no such part.
pub fn excerpt(text: &str, fragment: &str) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let fragment = fragment.trim();
    let range = if fragment.is_empty() {
        return Some(text[crate::properties::body_start(text)..].to_owned());
    } else if fragment.starts_with('^') {
        block_range(text, fragment)?
    } else {
        heading_range(text, fragment)?
    };
    let mut out = text[range.clone()].to_owned();
    if out.contains('[') && text.contains("]:") {
        for (start, line) in text.split_inclusive('\n').scan(0, |from, line| {
            let start = *from;
            *from += line.len();
            Some((start, line))
        }) {
            if !range.contains(&start) && line.starts_with('[') && line.contains("]:") {
                if !out.ends_with("\n\n") {
                    out.push('\n');
                }
                out.push_str(line);
            }
        }
    }
    Some(out)
}

/// A link written in the note at `from`, so it still leads there from the
/// note at `host` that shows it.
pub fn rebase_link(link: &str, host: &Path, from: &Path, workspace: Option<&Path>) -> Option<String> {
    if from == host {
        return None;
    }
    let (relative, fragment) = match Destination::parse(link)? {
        Destination::Heading(fragment) => (None, fragment),
        Destination::Note { relative, heading } => (Some(relative), heading),
        Destination::External(_) => return None,
    };
    let target = match &relative {
        None => from.to_path_buf(),
        // Only paths from the embedded note's folder need rewriting; names
        // are found from anywhere in the workspace.
        Some(relative) => {
            let found = from.parent()?.join(relative).canonicalize().ok()?;
            let root = root_for(from, workspace)?.canonicalize().ok()?;
            found.starts_with(root).then_some(found)?
        }
    };
    let target = target.canonicalize().ok()?;
    let folder = host.parent()?.canonicalize().ok()?;
    let shared = folder.components().zip(target.components()).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = folder.components().skip(shared).map(|_| "..".to_owned()).collect();
    parts.extend(target.components().skip(shared).map(|part| part.as_os_str().to_string_lossy().replace('%', "%25").replace('#', "%23").replace('?', "%3F")));
    let mut out = parts.join("/");
    if !fragment.is_empty() {
        out.push('#');
        out.push_str(&fragment);
    }
    Some(out)
}

/// `text` (the note at `note`) with every embed on a line of its own replaced
/// by what it shows, quoted under the note's name: what a PDF holds. Embeds
/// inside a sentence or a fence stay as written.
pub fn expand(text: &str, note: &Path, workspace: Option<&Path>) -> String {
    let mut count = 0;
    expand_in(text, note, workspace, &mut Vec::new(), &mut count)
}

fn expand_in(text: &str, note: &Path, workspace: Option<&Path>, seen: &mut Vec<(PathBuf, String)>, count: &mut usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fence: Option<&str> = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if let Some(mark) = ["```", "~~~"].into_iter().find(|mark| trimmed.starts_with(mark)) {
            match fence {
                None => fence = Some(mark),
                Some(open) if open == mark => fence = None,
                Some(_) => {}
            }
        }
        let found = trimmed
            .strip_prefix("![[")
            .and_then(|rest| rest.strip_suffix("]]"))
            .filter(|inner| fence.is_none() && !inner.contains("]]") && !line.starts_with("    "))
            .and_then(|inner| find(note, workspace, inner.split('|').next().unwrap_or(inner)));
        let Some(found) = found else {
            out.push_str(line);
            continue;
        };
        out.push_str(&format!("\n> **{}**\n", found.title));
        let path = found.path.canonicalize().unwrap_or_else(|_| found.path.clone());
        let key = (path.clone(), found.fragment.clone());
        let itself = found.fragment.is_empty() && note.canonicalize().ok().as_deref() == Some(path.as_path());
        if !itself && !seen.contains(&key) && seen.len() < MAX_DEPTH && *count < MAX_NESTED {
            if let Some((body, assets)) = load(&found.path) {
                if let Some(part) = excerpt(&body, &found.fragment) {
                    *count += 1;
                    seen.push(key);
                    let part = expand_in(&part, &found.path, workspace, seen, count);
                    seen.pop();
                    let part = rebase_targets(&part, note, &found.path, workspace, assets.as_deref());
                    out.push_str(">\n");
                    for line in part.trim_end().lines() {
                        out.push_str("> ");
                        out.push_str(line);
                        out.push('\n');
                    }
                }
            }
        }
        out.push('\n');
    }
    out
}

/// `](target)` destinations written for the note at `from`, pointed where
/// they lead from `host`; a portable note's pictures travel as data.
fn rebase_targets(text: &str, host: &Path, from: &Path, workspace: Option<&Path>, assets: Option<&BTreeMap<String, String>>) -> String {
    let mut pieces = text.split("](");
    let mut out = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        out.push_str("](");
        let Some((target, rest)) = piece.split_once(')') else {
            out.push_str(piece);
            continue;
        };
        match assets.and_then(|assets| assets.get(target)) {
            Some(data) => out.push_str(data),
            None => match rebase_link(target, host, from, workspace) {
                Some(moved) if moved.contains(' ') => out.push_str(&format!("<{moved}>")),
                Some(moved) => out.push_str(&moved),
                None => out.push_str(target),
            },
        }
        out.push(')');
        out.push_str(rest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "---\ntags: [a]\n---\n# Top\n\n## One\n\n### Sub\n\nin one\n\n## Two\n\n### Sub\n\nin two ^two\n\n- first\n- second ^li\n    - nested\n- third\n\n| a |\n|---|\n| 1 |\n\n^table\n\n## C# notes\n\nsharp\n";

    #[test]
    fn nested_headings_find_their_own_section() {
        let one = &NOTE[heading_range(NOTE, "One#Sub").unwrap()];
        assert!(one.contains("in one") && !one.contains("in two"), "{one}");
        let two = &NOTE[heading_range(NOTE, "two#sub").unwrap()];
        assert!(two.contains("in two") && !two.contains("sharp"), "{two}");
        assert!(NOTE[heading_range(NOTE, "C# notes").unwrap()].contains("sharp"));
        assert!(heading_range(NOTE, "Two#One").is_none());
    }

    #[test]
    fn blocks_are_cut_whole() {
        assert_eq!(&NOTE[block_range(NOTE, "^two").unwrap()], "in two ^two\n");
        assert_eq!(&NOTE[block_range(NOTE, "^li").unwrap()], "- second ^li\n    - nested\n");
        assert_eq!(&NOTE[block_range(NOTE, "^table").unwrap()], "| a |\n|---|\n| 1 |\n");
        let code = "x\n\n```\na\n\nb\n```\n^c\n";
        assert_eq!(&code[block_range(code, "c").unwrap()], "```\na\n\nb\n```\n");
        assert_eq!(excerpt(NOTE, "").unwrap().lines().next(), Some("# Top"));
        assert!(excerpt(NOTE, "^none").is_none());
    }

    #[test]
    fn a_pdf_holds_what_an_embed_shows() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/inner.md"), "# Inner\n\n![dot](dot.svg)\n\n![[host]]\n").unwrap();
        std::fs::write(root.join("sub/dot.svg"), "<svg/>").unwrap();
        let host = "a\n\n![[inner]]\n\n```\n![[inner]]\n```\n";
        std::fs::write(root.join("host.md"), host).unwrap();
        let out = expand(host, &root.join("host.md"), Some(&root));
        assert!(out.contains("> **inner**") && out.contains("> # Inner") && out.contains("](sub/dot.svg)"), "{out}");
        assert!(out.contains("> > **host**") && out.ends_with("```\n![[inner]]\n```\n"), "{out}");
    }

    #[test]
    fn only_notes_are_embedded() {
        for yes in ["Note", "Note#Heading", "#Here", "a/b.md", "Version 1.2 notes"] {
            assert!(is_candidate(yes), "{yes}");
        }
        for no in ["a.png", "b.SVG", "doc.pdf", "https://x.org/a", "data:image/png;base64,AA", ""] {
            assert!(!is_candidate(no), "{no}");
        }
    }

    #[test]
    fn links_in_an_embed_lead_from_where_they_were_written() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        for name in ["host.md", "sub/inner.md", "sub/other one.md"] {
            std::fs::write(root.join(name), "x").unwrap();
        }
        let (host, from) = (root.join("host.md"), root.join("sub/inner.md"));
        assert_eq!(rebase_link("other%20one.md#A", &host, &from, Some(&root)).as_deref(), Some("sub/other one.md#A"));
        assert_eq!(rebase_link("#A", &host, &from, Some(&root)).as_deref(), Some("sub/inner.md#A"));
        assert_eq!(rebase_link("https://x.org", &host, &from, Some(&root)), None);
        assert_eq!(rebase_link("#A", &host, &host, Some(&root)), None);
    }
}
