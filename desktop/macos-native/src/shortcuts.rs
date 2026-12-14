//! Editable keyboard shortcuts, as GTK's Settings › Keyboard shortcuts:
//! one recorded combination per action, Backspace to turn it off, a taken
//! combination moved to the new action, and Reset to defaults. On the Mac
//! a shortcut is its menu item's key equivalent, so recording one rebinds
//! the menu; overrides are saved as `macShortcuts` beside GTK's settings.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSButton, NSEvent, NSEventMask, NSEventModifierFlags, NSMenu, NSMenuItem, NSUserInterfaceItemIdentification};
use objc2_foundation::NSString;
use serde_json::{json, Value};

/// The menu items (their English titles, the items' identifiers) a person
/// can rebind, with GTK's names for them, in GTK's order.
pub const ACTIONS: &[(&str, &str)] = &[
    ("New Window", "New window"),
    ("New Tab", "New note"),
    ("Open…", "Open note"),
    ("Open Folder…", "Open folder"),
    ("Save", "Save note"),
    ("Save As…", "Save as"),
    ("Find…", "Find in note"),
    ("Find and Replace…", "Find and replace"),
    ("Match Whole Word", "Match whole word"),
    ("Regular Expression", "Regular expression"),
    ("Find Next", "Find next match"),
    ("Find Previous", "Find previous match"),
    ("Quick Switcher", "Quick switcher"),
    ("Search Across Notes…", "Search across notes"),
    ("Close Tab", "Close note tab"),
    ("Show Next Tab", "Next tab"),
    ("Show Previous Tab", "Previous tab"),
    ("Move Tab Left", "Move tab left"),
    ("Move Tab Right", "Move tab right"),
    ("Reopen Closed Tab", "Reopen closed tab"),
    ("Close Window", "Close window"),
    ("Settings…", "Settings"),
    ("Export PDF…", "Export PDF"),
    ("Typewriter Scrolling", "Toggle typewriter scrolling"),
    ("Live", "Live mode"),
    ("Source", "Source mode"),
    ("Read", "Read mode"),
    ("Hide Sidebar", "Hide sidebar"),
];

const KEY: &str = "macShortcuts";
/// The modifiers a shortcut keeps.
const MODIFIERS: [NSEventModifierFlags; 4] =
    [NSEventModifierFlags::Control, NSEventModifierFlags::Option, NSEventModifierFlags::Shift, NSEventModifierFlags::Command];

#[derive(Clone, Copy, PartialEq, Eq)]
struct Combo {
    key: char,
    mask: usize,
}

thread_local! {
    /// Each action's combination as the menu was built (none: unbound).
    static DEFAULTS: RefCell<HashMap<String, Option<Combo>>> = RefCell::new(HashMap::new());
    /// The key monitor while a chip is recording.
    static MONITOR: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    /// The chips on the Settings page, in `ACTIONS` order.
    static CHIPS: RefCell<Vec<objc2::rc::Weak<NSButton>>> = const { RefCell::new(Vec::new()) };
}

fn items(menu: &NSMenu, out: &mut Vec<Retained<NSMenuItem>>) {
    for item in menu.itemArray().iter() {
        if let Some(sub) = item.submenu() {
            items(&sub, out);
        }
        out.push(item);
    }
}

fn find(id: &str) -> Option<Retained<NSMenuItem>> {
    let mtm = MainThreadMarker::new()?;
    let bar = NSApplication::sharedApplication(mtm).mainMenu()?;
    let mut all = Vec::new();
    items(&bar, &mut all);
    all.into_iter().find(|item| item.identifier().is_some_and(|name| name.to_string() == id))
}

/// A menu item's combination: an uppercase key equivalent means Shift.
fn combo_of(item: &NSMenuItem) -> Option<Combo> {
    let key = item.keyEquivalent().to_string();
    let mut chars = key.chars();
    let first = chars.next()?;
    let mut mask = item.keyEquivalentModifierMask().0;
    if first.is_uppercase() {
        mask |= NSEventModifierFlags::Shift.0;
    }
    Some(Combo { key: first.to_lowercase().next().unwrap_or(first), mask })
}

fn bind(item: &NSMenuItem, combo: Option<Combo>) {
    match combo {
        Some(combo) => {
            item.setKeyEquivalent(&NSString::from_str(&combo.key.to_string()));
            item.setKeyEquivalentModifierMask(NSEventModifierFlags(combo.mask));
        }
        None => item.setKeyEquivalent(&NSString::from_str("")),
    }
}

fn saved() -> serde_json::Map<String, Value> {
    crate::theme::load().get(KEY).and_then(Value::as_object).cloned().unwrap_or_default()
}

fn decode(value: &Value) -> Option<Combo> {
    let key = value.get("key")?.as_str()?.chars().next()?;
    let mask = value.get("mask")?.as_u64()? as usize;
    Some(Combo { key, mask })
}

/// The combination `id` has now: saved, else its default.
fn current(id: &str) -> Option<Combo> {
    match saved().get(id) {
        Some(value) => decode(value),
        None => DEFAULTS.with(|all| all.borrow().get(id).copied().flatten()),
    }
}

/// After the menu is built: remember the defaults, then apply the saved
/// overrides.
pub fn apply(bar: &NSMenu) {
    let mut all = Vec::new();
    items(bar, &mut all);
    let overrides = saved();
    for item in all {
        let Some(id) = item.identifier().map(|name| name.to_string()) else { continue };
        if !ACTIONS.iter().any(|(action, _)| *action == id) {
            continue;
        }
        DEFAULTS.with(|defaults| {
            defaults.borrow_mut().entry(id.clone()).or_insert_with(|| combo_of(&item));
        });
        if let Some(value) = overrides.get(&id) {
            bind(&item, decode(value));
        }
    }
}

/// How a combination reads on the Mac (⌥⌘F), or GTK's word for none.
fn label(combo: Option<Combo>) -> String {
    let Some(combo) = combo else { return crate::i18n::tr("Disabled") };
    let mut text = String::new();
    for (flag, sign) in MODIFIERS.iter().zip(["⌃", "⌥", "⇧", "⌘"]) {
        if combo.mask & flag.0 != 0 {
            text.push_str(sign);
        }
    }
    let key = match combo.key {
        '\u{8}' | '\u{7f}' => "⌫".to_owned(),
        '\t' => "⇥".to_owned(),
        '\r' => "↩".to_owned(),
        ' ' => crate::i18n::tr("Space"),
        c if ('\u{f704}'..='\u{f70f}').contains(&c) => format!("F{}", c as u32 - 0xf704 + 1),
        c => c.to_uppercase().collect(),
    };
    text.push_str(&key);
    text
}

/// The chip's title for action `index`.
pub fn chip_title(index: usize) -> String {
    ACTIONS.get(index).map(|(id, _)| label(current(id))).unwrap_or_default()
}

/// A chip on the Settings page shows action `index`.
pub fn watch_chip(chip: &NSButton) {
    CHIPS.with(|chips| chips.borrow_mut().push(objc2::rc::Weak::from(chip)));
}

fn refresh_chips() {
    CHIPS.with(|chips| {
        chips.borrow_mut().retain(|weak| {
            let Some(chip) = weak.load() else { return false };
            crate::repair_sheet::retitle(&chip, &chip_title(chip.tag() as usize));
            true
        })
    });
}

fn save(id: &str, combo: Option<Combo>) {
    let mut all = saved();
    let value = combo.map_or_else(|| json!({}), |combo| json!({ "key": combo.key.to_string(), "mask": combo.mask }));
    all.insert(id.to_owned(), value);
    let _ = crate::theme::save(KEY, Value::Object(all));
}

fn stop() {
    MONITOR.with(|slot| {
        if let Some(monitor) = slot.borrow_mut().take() {
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
    });
}

/// Whether a chip is waiting for keys (Esc then cancels it, not Settings).
pub fn recording() -> bool {
    MONITOR.with(|slot| slot.borrow().is_some())
}

/// Record the next combination for the chip's action: Esc cancels,
/// Backspace turns the shortcut off, a combination another action has
/// moves here.
pub fn record(chip: &NSButton) {
    stop();
    refresh_chips();
    let index = chip.tag() as usize;
    let Some(&(id, _)) = ACTIONS.get(index) else { return };
    crate::repair_sheet::retitle(chip, &crate::i18n::tr("Press a shortcut · Esc to cancel"));
    let block = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        let event = unsafe { event.as_ref() };
        let code = event.keyCode();
        let flags = event.modifierFlags().0;
        let mask = MODIFIERS.iter().fold(0, |mask, flag| mask | (flags & flag.0));
        let typed = event.charactersIgnoringModifiers().map(|text| text.to_string()).unwrap_or_default();
        match code {
            // Esc: keep what it was.
            53 => {}
            // Backspace or Delete: turn it off.
            51 | 117 => {
                save(id, None);
                if let Some(item) = find(id) {
                    bind(&item, None);
                }
            }
            _ => {
                let Some(key) = typed.chars().next().map(|c| c.to_lowercase().next().unwrap_or(c)) else { return std::ptr::null_mut() };
                let function = ('\u{f704}'..='\u{f70f}').contains(&key);
                // A shortcut needs ⌘, ⌃ or ⌥, or a function key: plain
                // letters are typing.
                let held = mask & (NSEventModifierFlags::Command.0 | NSEventModifierFlags::Control.0 | NSEventModifierFlags::Option.0) != 0;
                if !held && !function {
                    return std::ptr::null_mut();
                }
                let combo = Combo { key, mask };
                // Taken: the other action gives it up, as GTK's.
                for (other, _) in ACTIONS.iter().filter(|(other, _)| *other != id) {
                    if current(other) == Some(combo) {
                        save(other, None);
                        if let Some(item) = find(other) {
                            bind(&item, None);
                        }
                    }
                }
                save(id, Some(combo));
                if let Some(item) = find(id) {
                    bind(&item, Some(combo));
                }
            }
        }
        // Stop after this event's handler returns.
        let block = block2::RcBlock::new(|| {
            stop();
            refresh_chips();
        });
        unsafe { objc2_foundation::NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
        std::ptr::null_mut()
    });
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block) };
    MONITOR.with(|slot| *slot.borrow_mut() = monitor);
}

/// Reset to defaults: every action back to the key it shipped with.
pub fn reset() {
    stop();
    let _ = crate::theme::save(KEY, json!({}));
    for (id, _) in ACTIONS {
        if let Some(item) = find(id) {
            bind(&item, DEFAULTS.with(|all| all.borrow().get(*id).copied().flatten()));
        }
    }
    refresh_chips();
}
