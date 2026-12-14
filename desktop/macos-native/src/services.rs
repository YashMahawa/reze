//! AppKit hooks for desktop services. Native tab handles stay on the main queue.
use super::{windows, Delegate, Mode};
use crate::{agent_clients, i18n::tr, theme};
use objc2::{rc::Retained, AnyThread, DefinedClass};
use reze_services::{
    agent_bridge::{self, revision, Capture, Note, Selection, OFF_SCREEN},
    cloud_mcp, platform,
};
use serde_json::{json, Value};
use std::{cell::Cell, sync::atomic::Ordering};

pub(super) fn install() {
    platform::install(platform::Platform {
        schedule: |delay, task| {
            let queue = dispatch2::DispatchQueue::main();
            if delay.is_zero() {
                queue.exec_async(task);
            } else {
                queue
                    .after(delay.try_into().expect("service delay"), task)
                    .expect("main queue");
            }
        },
        data_dir: std::env::home_dir()
            .expect("macOS user home")
            .join("Library/Application Support/dev.agichaos.reze"),
        config_dir: theme::config_dir(),
        sessions_dir: agent_clients::sessions_dir(),
        launcher: agent_clients::launcher_path,
        mcp_port: || None,
        translate: tr,
        load: theme::load,
        save: |key, value| theme::save(key, value).map(drop),
        request: |payload| agent_bridge::dispatch(payload, tabs()),
    });
}

pub(super) fn restore() {
    if theme::agent_access() {
        if let Err(error) = agent_bridge::set_enabled(true) {
            eprintln!(
                "{}",
                tr("Live Agent Access could not start: {error}").replace("{error}", &error)
            );
        }
    }
}

pub(crate) fn access_switched(on: bool) -> Result<(), String> {
    if !on && cloud_mcp::status() != cloud_mcp::Status::Off {
        cloud_mcp::stop_by_user();
    }
    agent_bridge::set_enabled(on).map_err(|error| {
        tr("Live Agent Access could not start: {error}").replace("{error}", &error)
    })?;
    if let Err(error) = theme::save("agentAccess", json!(on)) {
        agent_bridge::stop();
        return Err(error.to_string());
    }
    Ok(())
}

// Allocate identities lazily, independently of file paths and tab positions.
fn identity(cell: &Cell<u64>) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    if cell.get() == 0 {
        cell.set(NEXT.fetch_add(1, Ordering::Relaxed));
    }
    cell.get()
}

struct Tab {
    owner: Retained<Delegate>,
    index: usize,
    id: String,
    window: String,
}

/// Ticks or unticks the task item whose line holds source byte `at` in
/// `owner`'s open note (a click on Read's box), as one undoable edit. Only a
/// `[ ]`/`[x]` swap: any other line is left alone.
pub(crate) fn tick_task(owner: &Delegate, at: usize) {
    let current = owner.ivars().tabs.borrow().current;
    let Some(tab) = tabs().into_iter().find(|tab| std::ptr::eq(&*tab.owner, owner) && tab.index == current) else { return };
    let source = tab.note().source;
    let mut at = at.min(source.len());
    while !source.is_char_boundary(at) {
        at -= 1;
    }
    let start = source[..at].rfind('\n').map_or(0, |newline| newline + 1);
    let end = source[at..].find('\n').map_or(source.len(), |newline| at + newline);
    let line = &source[start..end];
    let toggled = smd_document::editing::toggle_task(line);
    if toggled == line || toggled.len() != line.len() {
        return;
    }
    let next = format!("{}{}{}", &source[..start], toggled, &source[end..]);
    let _ = tab.replace_source(&source, &next);
}

/// GTK's Fix LaTeX: the shared repairs for the current note, reviewed in
/// the sheet; the chosen ones land as one undoable edit.
pub(crate) fn repair_latex(owner: &Delegate) {
    let current = owner.ivars().tabs.borrow().current;
    let Some(tab) = tabs().into_iter().find(|tab| std::ptr::eq(&*tab.owner, owner) && tab.index == current) else { return };
    let source = tab.note().source;
    let repairs = smd_document::repair::suggest_repairs(&source);
    if repairs.is_empty() {
        crate::dialog::tell("Nothing to fix: the formulas and Markdown in this note look fine.", None);
        return;
    }
    let Some(chosen) = crate::repair_sheet::choose(&source, &repairs, &owner.ink().1) else { return };
    // The note may have changed behind the sheet (an agent, a reload).
    if tab.note().source != source {
        crate::dialog::tell("The note changed. Open the review again to see current repairs.", None);
        return;
    }
    let next = smd_document::repair::apply_repairs(&source, &chosen);
    let _ = tab.replace_source(&source, &next);
}

fn tabs() -> Vec<Tab> {
    let mut result = Vec::new();
    for owner in windows::all() {
        let state = owner.ivars();
        let window = format!("w{}", identity(&state.agent_window));
        let tabs = state.tabs.borrow();
        for (index, parked) in tabs.slots.iter().enumerate() {
            let key = if index == tabs.current {
                &state.agent_tab
            } else {
                &parked.agent_tab
            };
            result.push(Tab {
                owner: owner.clone(),
                index,
                id: format!("t{}", identity(key)),
                window: window.clone(),
            });
        }
    }
    result
}

impl agent_bridge::Tab for Tab {
    fn id(&self) -> &str {
        &self.id
    }
    fn window(&self) -> &str {
        &self.window
    }
    fn note(&self) -> Note {
        let state = self.owner.ivars();
        let tabs = state.tabs.borrow();
        let current = self.index == tabs.current;
        let portable = |container: &Option<crate::note::Container>| {
            matches!(container, Some(crate::note::Container::Portable { .. }))
        };
        let (path, source, portable, dirty, mode) = if current {
            (
                state.path.borrow().clone(),
                state.source.borrow().clone(),
                portable(&state.container.borrow()),
                state.dirty.get(),
                state.mode.get(),
            )
        } else {
            let slot = &tabs.slots[self.index];
            (
                slot.path.clone(),
                slot.source.clone(),
                portable(&slot.container),
                slot.dirty,
                slot.mode,
            )
        };
        let mode = match mode {
            0 => "live",
            1 => "source",
            3 => "split",
            _ => "read",
        };
        let active = current
            && state
                .window
                .get()
                .is_some_and(|window| window.isVisible() && !window.isMiniaturized());

        let title = path
            .as_ref()
            .and_then(|path| path.file_stem())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("Untitled"));
        Note {
            title,
            path,
            source,
            format: if portable { "reze" } else { "markdown" },
            dirty,
            mode,
            active,
        }
    }

    fn replace(&self, source: &str, next: &str) -> Result<bool, String> {
        self.replace_source(source, next)?;
        Ok(self.note().dirty)
    }
    fn context(&self, note: &Note, limit: usize) -> Value {
        reading_context(self, note, limit)
    }
    fn capture(&self, width: u32, jpeg: bool) -> Result<Capture, String> {
        let (data, width, height) = capture(&self.owner, width, jpeg)
            .ok_or("The window cannot render a picture right now")?;
        Ok(Capture {
            data,
            width: width as u32,
            height: height as u32,
            mime_type: if jpeg { "image/jpeg" } else { "image/png" },
        })
    }
    fn activate(&self) {
        self.owner.switch_to(self.index);
        if let Some(window) = self.owner.ivars().window.get() {
            if window.isMiniaturized() {
                window.deminiaturize(None);
            }
            window.makeKeyAndOrderFront(None);
        }
    }
    fn save(&self) -> bool {
        self.owner.switch_to(self.index);
        self.owner.save()
    }
}

use agent_bridge::Tab as _;
impl Tab {
    // The same NSTextView serves all tabs and Read contains rendered text.
    // Register a source-level inverse keyed to the note, never a range that
    // AppKit could replay in a different tab. Undo registers redo in turn.
    fn replace_source(&self, source: &str, next: &str) -> Result<(), String> {
        if source == next {
            return Ok(());
        }
        let state = self.owner.ivars();
        let text = state.text.get().ok_or(OFF_SCREEN)?;
        let undo = text.undoManager().ok_or(OFF_SCREEN)?;
        text.breakUndoCoalescing();
        let id = self.id.clone();
        let previous = source.to_owned();
        let expected = revision(next);
        let inverse =
            block2::RcBlock::new(move |_: std::ptr::NonNull<objc2::runtime::AnyObject>| {
                if let Some(tab) = tabs().into_iter().find(|tab| tab.id == id) {
                    let note = tab.note();
                    if revision(&note.source) == expected {
                        let _ = tab.replace_source(&note.source, &previous);
                    }
                }
            });
        unsafe { undo.registerUndoWithTarget_handler(&self.owner, &inverse) };
        if state.tabs.borrow().current == self.index {
            *state.source.borrow_mut() = next.to_owned();
            state.dirty.set(true);
            if let Some(gutter) = state.gutter.get() {
                gutter.edited(next);
            }
            if let Some(spell) = state.spell.get() {
                spell.edited(source, next);
            }
            self.owner.update_title();
            self.owner.render(true);
            self.owner.autosave_later();
        } else {
            {
                let mut tabs = state.tabs.borrow_mut();
                let slot = &mut tabs.slots[self.index];
                slot.source = next.to_owned();
                slot.dirty = true;
            }
            self.owner.refresh_tabs();
        }
        self.owner.schedule_drafts();
        Ok(())
    }
}

/// TextKit and the reader's block anchors count UTF-16, the CLI counts code points.
fn reading_context(tab: &Tab, note: &Note, limit: usize) -> Value {
    let state = tab.owner.ivars();
    let text = &note.source;
    let direct = !matches!(tab.owner.mode(), Mode::Read | Mode::Split);
    let view = match tab.owner.mode() {
        Mode::Split => state.split.get().map(|pane| &pane.text),
        _ => state.text.get(),
    }
    .filter(|_| note.active);
    let anchors = view
        .filter(|_| !direct)
        .map(|view| crate::split::anchors(view))
        .unwrap_or_default();
    let length = text.chars().count();
    let point = |offset: usize, end: bool| -> usize {
        let units = if direct {
            offset
        } else {
            let after = anchors.partition_point(|&(at, _)| at <= offset);
            if end {
                let Some(&(_, units)) = anchors.get(after) else {
                    return length;
                };
                units
            } else {
                after.checked_sub(1).map_or(0, |i| anchors[i].1)
            }
        };
        let mut left = units;
        text.chars()
            .take_while(|c| {
                let Some(rest) = left.checked_sub(c.len_utf16()) else {
                    return false;
                };
                left = rest;
                true
            })
            .count()
    };
    let (mut start, mut end) = (0, length);
    if let Some(view) = view {
        if let (Some(layout), Some(container)) =
            unsafe { (view.layoutManager(), view.textContainer()) }
        {
            let mut rect = view.visibleRect();
            let origin = view.textContainerOrigin();
            rect.origin.x -= origin.x;
            rect.origin.y -= origin.y;
            let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(rect, &container);
            let range = unsafe {
                layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut())
            };
            start = point(range.location, false);
            end = point(range.location.saturating_add(range.length), true).max(start);
        }
    }

    let selection = view.and_then(|view| {
        let range = view.selectedRange();
        let shown = view.string();
        (range.length > 0 && range.location.saturating_add(range.length) <= shown.length()).then(
            || Selection {
                text: shown.substringWithRange(range).to_string(),
                start: point(range.location, false),
                end: point(range.location + range.length, true),
                exact: direct,
            },
        )
    });
    agent_bridge::reading_context(text, start, end, limit, selection)
}

/// Cache just the note area (both panes in Split), excluding sidebar and chrome.
fn capture(owner: &Delegate, width: u32, jpeg: bool) -> Option<(Vec<u8>, isize, isize)> {
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext,
    };
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize};
    let state = owner.ivars();
    let scroll = state.scroll.get()?;
    let content = unsafe { scroll.superview() }?;
    let mut rect = scroll.frame();
    if owner.mode() == Mode::Split {
        let right = state.split.get()?.scroll.frame();
        rect.size.width = right.origin.x + right.size.width - rect.origin.x;
    }
    if rect.size.width < 1.0 || rect.size.height < 1.0 {
        return None;
    }
    let rep = content.bitmapImageRepForCachingDisplayInRect(rect)?;
    content.cacheDisplayInRect_toBitmapImageRep(rect, &rep);
    let kind = if jpeg {
        NSBitmapImageFileType::JPEG
    } else {
        NSBitmapImageFileType::PNG
    };
    let mut w = (width.min(1280) as isize).min(rep.pixelsWide());
    if rep.pixelsHigh() > 8192 {
        w = w.min(8192 * rep.pixelsWide() / rep.pixelsHigh());
    }
    while w > 0 {
        let h = (rep.pixelsHigh() * w / rep.pixelsWide()).max(1);
        let bitmap = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), std::ptr::null_mut(), w, h, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
            )?
        };
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        let drawn = rep.drawInRect(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(w as f64, h as f64),
        ));
        NSGraphicsContext::restoreGraphicsState_class();
        if !drawn {
            return None;
        }
        let bytes =
            unsafe { bitmap.representationUsingType_properties(kind, &NSDictionary::new()) }?;
        if bytes.length() <= 1024 * 1024 || w <= 480 {
            return Some((bytes.to_vec(), w, h));
        }
        w = w * 3 / 4;
    }
    None
}
