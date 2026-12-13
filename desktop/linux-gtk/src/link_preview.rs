//! Hover previews of links, as Obsidian's page preview but as a plain
//! tooltip: a note link shows the note's name and its opening text (or the
//! linked heading's section, or the `^block` line); a web link shows its
//! address. Excerpts are read off the main thread once and cached.
use crate::{DocumentWindow, Mode};
use gtk::{gio, glib, prelude::*};
use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};

#[derive(Default)]
struct Cache {
    /// href → (title, excerpt); `None` while loading.
    entries: HashMap<String, Option<(String, String)>>,
}

pub(super) fn attach(document: &Rc<DocumentWindow>) {
    let cache = Rc::new(RefCell::new(Cache::default()));
    for view in [&document.preview, &document.editor] {
        view.set_has_tooltip(true);
        let (weak, cache) = (Rc::downgrade(document), cache.clone());
        view.connect_query_tooltip(move |view, x, y, keyboard, tooltip| {
            let Some(document) = weak.upgrade() else { return false };
            if keyboard {
                return false;
            }
            let Some(href) = href_at(&document, view, x, y) else { return false };
            let Some((title, excerpt)) = preview(&document, view, &href, &cache) else { return false };
            let markup = if excerpt.is_empty() {
                format!("<b>{}</b>", glib::markup_escape_text(&title))
            } else {
                format!("<b>{}</b>\n{}", glib::markup_escape_text(&title), glib::markup_escape_text(&excerpt))
            };
            tooltip.set_markup(Some(&markup));
            true
        });
    }
}

fn href_at(document: &DocumentWindow, view: &gtk::TextView, x: i32, y: i32) -> Option<String> {
    let iter = crate::links::iter_at(view, f64::from(x), f64::from(y))?;
    if view == &document.preview {
        return crate::links::href_at(&iter);
    }
    editor_href(document, &iter)
}

/// The link at `iter` in the editor (Live or Source), if any.
pub(super) fn editor_href(document: &DocumentWindow, iter: &gtk::TextIter) -> Option<String> {
    // The editor: Live projects the note; Source shows it as it is. Parse
    // only over a link, as the colouring marks it.
    let offset = match document.mode.get() {
        Mode::Live => {
            let projection = document.projection.get()?;
            if !projection.on_link(iter) {
                return None;
            }
            projection.to_source(iter.offset())
        }
        Mode::Source | Mode::Split if document.live.is_link(iter) => iter.offset(),
        _ => return None,
    };
    // Links sit on one line: parse that line, not the whole note, as the
    // pointer moves.
    let source = &document.source;
    let mut start = source.iter_at_offset(offset);
    start.set_line_offset(0);
    let mut end = start;
    if !end.ends_line() {
        end.forward_to_line_end();
    }
    smd_document::link_at(&source.slice(&start, &end, true), offset - start.offset())
}

fn preview(
    document: &DocumentWindow,
    view: &gtk::TextView,
    href: &str,
    cache: &Rc<RefCell<Cache>>,
) -> Option<(String, String)> {
    use crate::links::Destination;
    match Destination::parse(href)? {
        Destination::External(uri) => Some((uri, String::new())),
        // A heading of this note: its name is enough (and costs no parse).
        Destination::Heading(heading) => Some((format!("# {heading}"), String::new())),
        Destination::Note { relative, heading } => {
            if let Some(entry) = cache.borrow().entries.get(href) {
                return entry.clone();
            }
            let source = document.file.path()?;
            let root = document
                .workspace_location
                .borrow()
                .as_ref()
                .and_then(|location| location.root.path())
                .or_else(|| source.parent().map(PathBuf::from))?;
            cache.borrow_mut().entries.insert(href.to_owned(), None);
            let (href, cache, view) = (href.to_owned(), Rc::downgrade(cache), view.downgrade());
            glib::spawn_future_local(async move {
                let entry = gio::spawn_blocking(move || {
                    let path = crate::links::resolve_link(&source, &root, &relative)?;
                    let bytes = std::fs::read(&path).ok()?;
                    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_owned();
                    let text = smd_portable::Note::searchable_text(bytes, &extension).ok()?;
                    let name = path.file_stem()?.to_string_lossy().into_owned();
                    let title = if heading.is_empty() { name } else { format!("{name} › {heading}") };
                    Some((title, smd_document::editing::link_excerpt(&text, &heading)))
                })
                .await
                .ok()
                .flatten()
                .unwrap_or_else(|| (crate::i18n::tr("Note not created yet · click to create it").to_owned(), String::new()));
                if let Some(cache) = cache.upgrade() {
                    cache.borrow_mut().entries.insert(href, Some(entry));
                }
                if let Some(view) = view.upgrade() {
                    view.trigger_tooltip_query();
                }
            });
            None
        }
    }
}
