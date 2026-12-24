//! Every picture a note shows, found where its target is written, so packers
//! and exports carry exactly the pictures the reader draws.
//!
//! The reader shows pictures from Markdown images (inline and reference),
//! Obsidian `![[embeds]]`, HTML `<img src>` tags, and step decks
//! (`reze-steps`/`reze-step-grid` and their `reze-` names, Markdown or the
//! earlier JSON form, nested, inside quotes and lists). `note_images` lists
//! them; `rewrite_images` points each at a new target (an embedded asset
//! name, say) and leaves the rest of the note byte for byte as written.
use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, LinkType, Tag, TagEnd};

/// How a picture is written in the note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageForm {
    /// `![alt](target "title")` or a reference image.
    Markdown,
    /// `![[target|size]]`.
    Wikilink,
    /// `<img src="target">`.
    Html,
    /// A JSON step deck's `"image": "target"`.
    StepJson,
}

/// One picture the note shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteImage {
    /// The target as the reader resolves it (decoded, not yet trimmed of
    /// `?query` or `#fragment`).
    pub target: String,
    pub form: ImageForm,
    /// Plain alt text and title (Markdown images; empty otherwise).
    pub alt: String,
    pub title: String,
}

/// A picture and the source span its new target replaces.
struct Found {
    range: Range<usize>,
    image: NoteImage,
}

/// What a note holds: pictures written directly, and JSON strings (a step's
/// `markdown` or `description`) whose own Markdown holds pictures.
enum Item {
    Image(Found),
    JsonText { range: Range<usize>, text: String, inner: Vec<Item> },
}

/// Every picture `markdown` shows, in source order, repeats included.
pub fn note_images(markdown: &str) -> Vec<NoteImage> {
    fn flatten(items: Vec<Item>, out: &mut Vec<NoteImage>) {
        for item in items {
            match item {
                Item::Image(found) => out.push(found.image),
                Item::JsonText { inner, .. } => flatten(inner, out),
            }
        }
    }
    let mut out = Vec::new();
    flatten(collect(markdown, 0), &mut out);
    out
}

/// `markdown` with each picture `map` returns a new target for pointing at
/// it; a picture `map` returns `None` for is left as written. The new target
/// should be a plain relative path (an `assets/…` name): it is written as is
/// into Markdown, wikilinks, HTML attributes and JSON strings.
pub fn rewrite_images<E>(
    markdown: &str,
    mut map: impl FnMut(&NoteImage) -> Result<Option<String>, E>,
) -> Result<String, E> {
    rewrite_items(markdown, collect(markdown, 0), &mut map)
}

fn rewrite_items<E>(
    text: &str,
    items: Vec<Item>,
    map: &mut dyn FnMut(&NoteImage) -> Result<Option<String>, E>,
) -> Result<String, E> {
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for item in items {
        match item {
            Item::Image(found) => {
                let Some(name) = map(&found.image)? else { continue };
                if name == found.image.target {
                    continue;
                }
                edits.push((found.range, replacement(&found.image, &name)));
            }
            Item::JsonText { range, text: inner_text, inner } => {
                let rewritten = rewrite_items(&inner_text, inner, map)?;
                if rewritten != inner_text {
                    let encoded = serde_json::to_string(&rewritten).unwrap_or_default();
                    edits.push((range, encoded));
                }
            }
        }
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (range, replacement) in edits {
        // Overlapping spans cannot happen for well-formed input; keep the
        // first edit if they ever do.
        if range.start < at {
            continue;
        }
        out.push_str(&text[at..range.start]);
        out.push_str(&replacement);
        at = range.end;
    }
    out.push_str(&text[at..]);
    Ok(out)
}

fn replacement(image: &NoteImage, name: &str) -> String {
    match image.form {
        ImageForm::Markdown => {
            let alt = image.alt.replace('\\', "\\\\").replace('[', "\\[").replace(']', "\\]").replace(['\r', '\n'], " ");
            let title = if image.title.is_empty() {
                String::new()
            } else {
                format!(" \"{}\"", image.title.replace('\\', "\\\\").replace('"', "\\\"").replace(['\r', '\n'], " "))
            };
            // Angle brackets only when the target needs them.
            let target = if name.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>')) {
                format!("<{}>", name.replace('>', "%3E"))
            } else {
                name.to_owned()
            };
            format!("![{alt}]({target}{title})")
        }
        ImageForm::Wikilink | ImageForm::Html | ImageForm::StepJson => name.to_owned(),
    }
}

fn collect(markdown: &str, depth: usize) -> Vec<Item> {
    let mut items = Vec::new();
    let prepared = crate::Prepared::new(markdown);
    let mut events = prepared.events();
    while let Some((event, range)) = events.next() {
        match event {
            Event::Start(Tag::Image { link_type, dest_url, title, .. }) => {
                let target = dest_url.to_string();
                let mut alt = String::new();
                for (event, _) in events.by_ref() {
                    match event {
                        Event::End(TagEnd::Image) => break,
                        Event::Text(text) | Event::Code(text) => alt.push_str(&text),
                        Event::SoftBreak | Event::HardBreak => alt.push(' '),
                        _ => {}
                    }
                }
                if target.is_empty() {
                    continue;
                }
                if matches!(link_type, LinkType::WikiLink { .. }) {
                    if let Some(span) = wikilink_target(markdown, &range, &target) {
                        let image = NoteImage { target, form: ImageForm::Wikilink, alt: String::new(), title: String::new() };
                        items.push(Item::Image(Found { range: span, image }));
                        continue;
                    }
                }
                let image = NoteImage { target, form: ImageForm::Markdown, alt, title: title.to_string() };
                items.push(Item::Image(Found { range, image }));
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                if markdown.get(range.clone()) == Some(&*html) {
                    for (span, target) in html_sources(&html) {
                        let image = NoteImage { target, form: ImageForm::Html, alt: String::new(), title: String::new() };
                        let span = (span.start + range.start)..(span.end + range.start);
                        items.push(Item::Image(Found { range: span, image }));
                    }
                }
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                let language = crate::fence_language(info.split_whitespace().next().unwrap_or_default()).to_ascii_lowercase();
                if language != "reze-steps" && language != "reze-step-grid" {
                    continue;
                }
                // The deck's text, line by line, with where each piece sits
                // in the note (a quoted or listed deck's lines carry prefixes).
                let mut body = String::new();
                let mut pieces: Vec<(usize, Range<usize>)> = Vec::new();
                for (event, range) in events.by_ref() {
                    match event {
                        Event::End(TagEnd::CodeBlock) => break,
                        Event::Text(text) => {
                            if markdown.get(range.clone()) == Some(&*text) {
                                pieces.push((body.len(), range));
                            }
                            body.push_str(&text);
                        }
                        _ => {}
                    }
                }
                if depth >= crate::MAX_STEP_NESTING_DEPTH {
                    continue;
                }
                let inner = if body.trim_start().starts_with('{') { json_deck(&body, depth + 1) } else { collect(&body, depth + 1) };
                for item in inner {
                    if let Some(item) = relocate(item, &pieces) {
                        items.push(item);
                    }
                }
            }
            _ => {}
        }
    }
    items
}

/// Move an item found in a deck's text to where it sits in the note; `None`
/// when its span crosses a line prefix (it cannot be replaced in place).
fn relocate(item: Item, pieces: &[(usize, Range<usize>)]) -> Option<Item> {
    let map = |range: &Range<usize>| -> Option<Range<usize>> {
        let index = pieces.partition_point(|(start, _)| *start <= range.start).checked_sub(1)?;
        let (start, source) = &pieces[index];
        let offset = range.start - start;
        let end = offset + (range.end - range.start);
        (end <= source.end - source.start).then(|| (source.start + offset)..(source.start + end))
    };
    Some(match item {
        Item::Image(found) => Item::Image(Found { range: map(&found.range)?, image: found.image }),
        Item::JsonText { range, text, inner } => Item::JsonText { range: map(&range)?, text, inner },
    })
}

/// The span of a wikilink embed's target (`![[target|size]]`), when it is
/// written plainly there.
fn wikilink_target(markdown: &str, range: &Range<usize>, target: &str) -> Option<Range<usize>> {
    let raw = markdown.get(range.clone())?;
    let inner = raw.strip_prefix("![[")?.strip_suffix("]]")?;
    let path = inner.split('|').next()?;
    let lead = path.len() - path.trim_start().len();
    let trimmed = path.trim();
    (trimmed == target).then(|| {
        let start = range.start + 3 + lead;
        start..start + trimmed.len()
    })
}

/// `src` values of the `<img>` tags in `html`: (span of the raw value, the
/// value with entities decoded).
fn html_sources(html: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    for (range, token) in crate::html::tokens(html) {
        let crate::html::Token::Tag(raw) = token else { continue };
        let Some(tag) = crate::html::HtmlTag::parse(raw) else { continue };
        if tag.closing || tag.name != "img" {
            continue;
        }
        let Some(value) = attribute_span(raw, "src") else { continue };
        let target = crate::html::decode_entities(&raw[value.clone()]).trim().to_owned();
        if target.is_empty() {
            continue;
        }
        out.push(((value.start + range.start)..(value.end + range.start), target));
    }
    out
}

/// The span of attribute `name`'s value inside one tag (`<…>` included),
/// read as `HtmlTag::parse` reads it.
fn attribute_span(raw: &str, name: &str) -> Option<Range<usize>> {
    let bytes = raw.as_bytes();
    let end = raw.len().checked_sub(1)?;
    let mut at = 1 + bytes[1..].iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'-').count();
    loop {
        while at < end && (bytes[at].is_ascii_whitespace() || bytes[at] == b'/') {
            at += 1;
        }
        if at >= end {
            return None;
        }
        let key_start = at;
        while at < end && !(bytes[at].is_ascii_whitespace() || matches!(bytes[at], b'=' | b'/' | b'>')) {
            at += 1;
        }
        let key = &raw[key_start..at];
        while at < end && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        if at < end && bytes[at] == b'=' {
            at += 1;
            while at < end && bytes[at].is_ascii_whitespace() {
                at += 1;
            }
            let value = if at < end && matches!(bytes[at], b'"' | b'\'') {
                let quote = bytes[at];
                let start = at + 1;
                let close = start + raw[start..end].bytes().position(|b| b == quote)?;
                at = close + 1;
                start..close
            } else {
                let start = at;
                while at < end && !bytes[at].is_ascii_whitespace() {
                    at += 1;
                }
                start..at
            };
            if key.eq_ignore_ascii_case(name) {
                return Some(value);
            }
        } else if key.is_empty() {
            return None;
        }
    }
}

/// Pictures of a JSON step deck: each step's `image`, and the pictures in
/// its `markdown` and `description`.
fn json_deck(body: &str, depth: usize) -> Vec<Item> {
    let mut items = Vec::new();
    if serde_json::from_str::<serde_json::Value>(body).is_err() {
        return items;
    }
    let bytes = body.as_bytes();
    let mut key: Option<String> = None;
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'"' {
            at += 1;
            continue;
        }
        // One string literal, escapes included.
        let start = at;
        at += 1;
        while at < bytes.len() && bytes[at] != b'"' {
            at += if bytes[at] == b'\\' { 2 } else { 1 };
        }
        let end = (at + 1).min(bytes.len());
        at = end;
        let Ok(value) = serde_json::from_str::<String>(&body[start..end]) else { continue };
        let next = body[end..].trim_start().as_bytes().first().copied();
        if next == Some(b':') {
            key = Some(value);
            continue;
        }
        match key.take().as_deref() {
            Some("image") => {
                let target = value.trim();
                if target.is_empty() {
                    continue;
                }
                // Replace the whole literal's content (escapes and spaces too).
                let image = NoteImage { target: target.to_owned(), form: ImageForm::StepJson, alt: String::new(), title: String::new() };
                items.push(Item::Image(Found { range: (start + 1)..(end - 1), image }));
            }
            Some("markdown" | "description") => {
                let inner = collect(&value, depth);
                if !inner.is_empty() {
                    items.push(Item::JsonText { range: start..end, text: value, inner });
                }
            }
            _ => {}
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(markdown: &str) -> Vec<(String, ImageForm)> {
        note_images(markdown).into_iter().map(|image| (image.target, image.form)).collect()
    }

    fn rename(markdown: &str) -> String {
        let mut names = Vec::<String>::new();
        rewrite_images(markdown, |image| -> Result<_, ()> {
            let index = names.iter().position(|known| *known == image.target).unwrap_or_else(|| {
                names.push(image.target.clone());
                names.len() - 1
            });
            Ok(Some(format!("assets/image-{}.png", index + 1)))
        })
        .unwrap()
    }

    #[test]
    fn finds_every_picture_the_reader_shows() {
        let note = "---\ntitle: x\n---\n# T\n\n![a](a.png \"t\") ![[b c.png|300]]\n\n<img src=\"c.png\" width=\"40\">\n\nText <img alt=x src='d.png'> more.\n\n```text\n![no](code.png)\n```\n\n![r][ref]\n\n[ref]: e.png\n";
        use ImageForm::*;
        assert_eq!(
            targets(note),
            [("a.png".into(), Markdown), ("b c.png".into(), Wikilink), ("c.png".into(), Html), ("d.png".into(), Html), ("e.png".into(), Markdown)]
        );
    }

    #[test]
    fn finds_pictures_in_every_kind_of_step_deck() {
        let note = concat!(
            "````reze-steps\n## One\n![m](m.png)\n\n```reze-steps\n## Inner\n![[n.png]]\n```\n````\n\n",
            "```reze-step-grid\n## A\n<img src=\"g.png\">\n```\n\n",
            "```reze-steps\n{\"title\":\"J\",\"steps\":[{\"label\":\"A\",\"image\":\"j.png\"},{\"label\":\"B\",\"markdown\":\"![k](k.png)\"}]}\n```\n\n",
            "> ```reze-steps\n> ## Q\n> ![q](q.png)\n> ```\n\n",
            "- item\n\n  ```reze-steps\n  ## L\n  ![l](l.png)\n  ```\n",
        );
        let found: Vec<_> = targets(note).into_iter().map(|(target, _)| target).collect();
        assert_eq!(found, ["m.png", "n.png", "g.png", "j.png", "k.png", "q.png", "l.png"]);
    }

    #[test]
    fn rewrites_targets_in_place_and_keeps_everything_else() {
        let note = concat!(
            "# T\n\n![a [x]](a.png \"t\"){width=50%} and ![[b.png|300]] <img src=\"c.png\" width=\"40\">\n\n",
            "> ```reze-steps\n> ## Q\n> ![q](q.png)\n> ```\n\n",
            "```reze-steps\n{\"title\": \"J\", \"steps\": [{\"label\": \"A\", \"image\": \"j.png\"}, {\"label\": \"B\", \"markdown\": \"See ![k](a.png)\\nnext\"}]}\n```\n\n",
            "`![code](a.png)`\n",
        );
        let out = rename(note);
        assert_eq!(
            out,
            concat!(
                "# T\n\n![a \\[x\\]](assets/image-1.png \"t\"){width=50%} and ![[assets/image-2.png|300]] <img src=\"assets/image-3.png\" width=\"40\">\n\n",
                "> ```reze-steps\n> ## Q\n> ![q](assets/image-4.png)\n> ```\n\n",
                "```reze-steps\n{\"title\": \"J\", \"steps\": [{\"label\": \"A\", \"image\": \"assets/image-5.png\"}, {\"label\": \"B\", \"markdown\": \"See ![k](assets/image-1.png)\\nnext\"}]}\n```\n\n",
                "`![code](a.png)`\n",
            )
        );
        // The rewritten note shows the same number of pictures, now named.
        assert!(note_images(&out).iter().all(|image| image.target.starts_with("assets/image-")));
        assert_eq!(note_images(&out).len(), note_images(note).len());
    }

    #[test]
    fn a_picture_map_skips_is_left_as_written() {
        let note = "![a](https://x.test/a.png) <img src=\"//cdn.test/b.png\">";
        assert_eq!(rewrite_images(note, |_| -> Result<_, ()> { Ok(None) }).unwrap(), note);
        let error = rewrite_images(note, |image| if image.form == ImageForm::Html { Err("no") } else { Ok(None) });
        assert_eq!(error, Err("no"));
    }

    #[test]
    fn deep_and_broken_decks_do_not_run_away() {
        let mut deep = "![leaf](leaf.png)\n".to_owned();
        for level in 0..12 {
            let fence = "`".repeat(3 + level);
            deep = format!("{fence}reze-steps\n## S\n{deep}{fence}\n");
        }
        assert!(note_images(&deep).is_empty());
        assert!(note_images("```reze-steps\n{\"title\": \"broken\", \"steps\": [\n```\n").is_empty());
    }
}
