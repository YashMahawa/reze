//! Quick switcher (Ctrl+P): jump to any note by name, as the Qt edition's.
//! Candidates are the open tabs, recent notes and every note under the
//! workspace folder; ranking follows Qt's `rank_quick_switcher_items`
//! (exact name, prefix, word start, substring, folder, then fuzzy letters).

use crate::chrome;
use crate::i18n::tr;
use gtk::prelude::*;
use gtk::{gio, glib, pango};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

// The ranking and the folder walk are shared with the other desktops.
pub(super) use smd_document::switcher::{match_name, rank, Candidate, MAX_RESULTS};

/// Every note under `root`, skipping hidden and build folders.
pub(super) fn walk(root: &Path) -> Vec<PathBuf> {
    walk_with(root, |_| {})
}

pub(super) fn walk_with(root: &Path, visit: impl FnMut(&Path)) -> Vec<PathBuf> {
    smd_document::switcher::walk_with(root, crate::workspace::is_note_path, visit)
}

/// `name` as Pango markup with `letters` bold and underlined.
pub(super) fn marked(name: &str, letters: &[usize]) -> String {
    let mut out = String::new();
    for (index, letter) in name.chars().enumerate() {
        let escaped = glib::markup_escape_text(&letter.to_string());
        if letters.contains(&index) {
            out.push_str(&format!("<b><span underline=\"single\">{escaped}</span></b>"));
        } else {
            out.push_str(&escaped);
        }
    }
    out
}

fn row_markup(item: &Candidate, letters: &[usize]) -> String {
    let mut name = String::new();
    for (index, letter) in item.name.chars().enumerate() {
        let escaped = glib::markup_escape_text(&letter.to_string());
        if letters.contains(&index) {
            name.push_str(&format!("<b><span underline=\"single\">{escaped}</span></b>"));
        } else {
            name.push_str(&escaped);
        }
    }
    name
}

pub(super) fn present(
    root: &gtk::Overlay,
    workspace: Option<PathBuf>,
    mut known: Vec<Candidate>,
    commands: Vec<Candidate>,
    open: impl Fn(gio::File) + 'static,
) {
    if chrome::modal_open(root) {
        return;
    }
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 10);
    panel.add_css_class("workspace-search");
    panel.add_css_class("quick-switcher");
    let entry = gtk::SearchEntry::builder()
        .placeholder_text(tr("Go to note… (> for commands)"))
        .hexpand(true)
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(tr("Note name"))]);
    panel.append(&entry);
    let status = gtk::Label::builder().xalign(0.0).wrap(true).build();
    status.add_css_class("workspace-search-status");
    panel.append(&status);

    let list = gtk::StringList::new(&[]);
    let selection = gtk::SingleSelection::new(Some(list.clone()));
    let items = Rc::new(RefCell::new(Vec::<Candidate>::new()));
    let shown = Rc::new(RefCell::new(Vec::<usize>::new()));
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.add_css_class("switcher-row");
        let icon = gtk::Image::from_icon_name("smd-file-symbolic");
        let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
        text.set_hexpand(true);
        let name = gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
        name.add_css_class("switcher-name");
        let folder = gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::Start).build();
        folder.add_css_class("switcher-folder");
        text.append(&name);
        text.append(&folder);
        let badge = gtk::Label::new(None);
        badge.add_css_class("switcher-badge");
        row.append(&icon);
        row.append(&text);
        row.append(&badge);
        item.set_child(Some(&row));
    });
    let source = items.clone();
    factory.connect_bind(move |_, object| {
        let item = object.downcast_ref::<gtk::ListItem>().unwrap();
        let (Some(row), Some(data)) = (item.child(), item.item().and_downcast::<gtk::StringObject>()) else { return };
        // Each row's string is "index letters…".
        let text = data.string();
        let mut parts = text.split(' ');
        let Some(candidate) = parts.next().and_then(|i| i.parse::<usize>().ok()).and_then(|i| source.borrow().get(i).cloned())
        else {
            return;
        };
        let letters: Vec<usize> = parts.filter_map(|p| p.parse().ok()).collect();
        let icon = row.first_child().and_downcast::<gtk::Image>().unwrap();
        let column = icon.next_sibling().unwrap();
        let name = column.first_child().and_downcast::<gtk::Label>().unwrap();
        let folder = name.next_sibling().and_downcast::<gtk::Label>().unwrap();
        let badge = row.last_child().and_downcast::<gtk::Label>().unwrap();
        name.set_markup(&row_markup(&candidate, &letters));
        icon.set_icon_name(Some(if candidate.action.is_some() { "smd-keyboard-symbolic" } else { "smd-file-symbolic" }));
        if candidate.action.is_some() {
            folder.set_text(&candidate.hint);
            folder.set_visible(!candidate.hint.is_empty());
            badge.set_visible(false);
            crate::glass::tip(&row, &candidate.name);
            return;
        }
        folder.set_visible(true);
        folder.set_text(if candidate.parent.is_empty() { tr("Workspace folder") } else { &candidate.parent });
        badge.set_text(if candidate.active {
            tr("Current")
        } else if candidate.open {
            tr("Open")
        } else if candidate.recent.is_some() {
            tr("Recent")
        } else {
            ""
        });
        badge.set_visible(!badge.text().is_empty());
        crate::glass::tip(&row, &candidate.path.display().to_string());
    });
    let view = gtk::ListView::new(Some(selection.clone()), Some(factory));
    view.set_single_click_activate(true);
    view.add_css_class("workspace-search-results");
    panel.append(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(380.min((root.height() / 2).max(160)))
            .child(&view)
            .build(),
    );
    let hint = gtk::Label::builder()
        .label(tr("↑↓ choose · Enter opens · Ctrl+Shift+F searches inside notes"))
        .xalign(0.0)
        .build();
    hint.add_css_class("switcher-hint");
    panel.append(&hint);

    let close = chrome::dialog(root, tr("Quick switcher"), &panel, chrome::DialogSize::Centered(640), || {});
    let refresh = {
        let (items, shown, list, status, selection) = (items.clone(), shown.clone(), list.clone(), status.clone(), selection.clone());
        Rc::new(move |query: &str| {
            let ranked = rank(&items.borrow(), query);
            shown.replace(ranked.iter().map(|(index, _)| *index).collect());
            let rows: Vec<String> = ranked
                .iter()
                .map(|(index, letters)| {
                    std::iter::once(index.to_string()).chain(letters.iter().map(usize::to_string)).collect::<Vec<_>>().join(" ")
                })
                .collect();
            let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
            list.splice(0, list.n_items(), &rows);
            if !rows.is_empty() {
                selection.set_selected(0);
            }
            let total = items.borrow().iter().filter(|item| item.action.is_none()).count();
            if query.trim_start().starts_with('>') {
                status.set_text(&match rows.len() {
                    0 => tr("No command matches.").to_owned(),
                    count => trf!("{count} commands", count = count),
                });
                return;
            }
            status.set_text(&match (query.trim().is_empty(), rows.len()) {
                (true, _) if total == 1 => tr("1 note · open and recent first").to_owned(),
                (true, _) => trf!("{total} notes · open and recent first", total = total),
                (false, 0) => tr("No note name matches. Ctrl+Shift+F searches inside notes.").to_owned(),
                (false, 1) => tr("1 note").to_owned(),
                (false, count) if count >= MAX_RESULTS => trf!("Best {count} of many", count = MAX_RESULTS),
                (false, count) => trf!("{count} notes", count = count),
            });
        })
    };
    // Open tabs and recent notes show at once; the folder walk joins them.
    known.sort_by_key(|item| !item.open);
    let mut unique: Vec<Candidate> = Vec::new();
    for item in known {
        match unique.iter_mut().find(|other| other.path == item.path) {
            Some(other) => {
                other.open |= item.open;
                other.active |= item.active;
                other.recent = other.recent.or(item.recent);
            }
            None => unique.push(item),
        }
    }
    unique.extend(commands);
    items.replace(unique);
    refresh("");
    if let Some(folder) = workspace {
        let (items, refresh, field) = (items.clone(), refresh.clone(), entry.downgrade());
        glib::spawn_future_local(async move {
            let walked = gio::spawn_blocking({
                let folder = folder.clone();
                move || walk(&folder)
            })
            .await
            .unwrap_or_default();
            {
                let mut items = items.borrow_mut();
                for path in walked {
                    if !items.iter().any(|item| item.action.is_none() && item.path == path) {
                        items.push(Candidate::new(path, Some(&folder)));
                    }
                }
            }
            if let Some(field) = field.upgrade() {
                refresh(field.text().as_str());
            }
        });
    }
    let activate = {
        let (items, shown, close) = (items.clone(), shown.clone(), close.clone());
        let open = Rc::new(open);
        let anchor = root.downgrade();
        move |position: u32| {
            let Some(item) = shown.borrow().get(position as usize).and_then(|&index| items.borrow().get(index).cloned()) else {
                return;
            };
            close();
            if let Some(action) = item.action {
                // After the switcher has closed, so the action sees no modal.
                let anchor = anchor.clone();
                glib::idle_add_local_once(move || {
                    let Some(root) = anchor.upgrade() else { return };
                    if let Ok((name, target)) = gio::Action::parse_detailed_name(&action) {
                        let _ = root.activate_action(&name, target.as_ref());
                    }
                });
                return;
            }
            open(gio::File::for_path(item.path));
        }
    };
    let chosen = activate.clone();
    view.connect_activate(move |_, position| chosen(position));
    let picked = selection.clone();
    entry.connect_activate(move |_| {
        if picked.selected() != gtk::INVALID_LIST_POSITION {
            activate(picked.selected());
        }
    });
    entry.connect_search_changed(move |field| refresh(field.text().as_str()));
    // Arrow keys move through results while typing.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (moving, list_view) = (selection.clone(), view.downgrade());
    keys.connect_key_pressed(move |_, key, _, _| {
        let count = moving.n_items();
        if count == 0 {
            return glib::Propagation::Proceed;
        }
        let current = moving.selected().min(count - 1);
        let next = match key {
            gtk::gdk::Key::Down => (current + 1).min(count - 1),
            gtk::gdk::Key::Up => current.saturating_sub(1),
            gtk::gdk::Key::Page_Down => (current + 8).min(count - 1),
            gtk::gdk::Key::Page_Up => current.saturating_sub(8),
            _ => return glib::Propagation::Proceed,
        };
        moving.set_selected(next);
        if let Some(view) = list_view.upgrade() {
            view.scroll_to(next, gtk::ListScrollFlags::NONE, None);
        }
        glib::Propagation::Stop
    });
    entry.add_controller(keys);
    entry.grab_focus();
}
