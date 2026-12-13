//! Settings › Writing: GTK's editing switches, the startup choice, and
//! Writing assistance: spell check, grammar check and the
//! spelling dictionary, as GTK's Writing page and Language page offer them.
//! Added under whatever the Settings window already shows.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSAccessibility as _;
use objc2_app_kit::{NSColor, NSFont, NSPopUpButton, NSSwitch, NSTextField, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

/// The section's height.
pub const HEIGHT: f64 = 504.0 + TOP;
/// GTK's editing switches and startup choice, above Writing assistance.
const TOP: f64 = 256.0;

/// Grow `window` at the bottom and lay the section there; `target`
/// answers `spellToggled:`, `grammarToggled:` and `spellLanguageChosen:`.
pub fn append(window: &NSWindow, mtm: MainThreadMarker, target: &AnyObject) {
    let Some(content) = window.contentView() else { return };
    let mut frame = window.frame();
    frame.size.height += HEIGHT;
    frame.origin.y -= HEIGHT;
    // What is there keeps its place from the top.
    for view in content.subviews().iter() {
        let mut place = view.frame();
        place.origin.y += HEIGHT;
        view.setFrame(place);
    }
    window.setFrame_display(frame, false);
    let width = content.bounds().size.width;
    let label = |text: &str, x: f64, y: f64, w: f64, font: Retained<NSFont>, secondary: bool| {
        let field = NSTextField::wrappingLabelWithString(&NSString::from_str(&crate::i18n::tr(text)), mtm);
        field.setFont(Some(&font));
        if secondary {
            field.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
        field.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(w, if secondary { 60.0 } else { 20.0 })));
        content.addSubview(&field as &NSView);
    };
    // GTK's editing switches and what a launch opens.
    label("Editing", 24.0, HEIGHT - 44.0, 300.0, NSFont::boldSystemFontOfSize(15.0), false);
    let theme = crate::theme::load();
    let editing = [
        ("Autosave existing notes", theme["autosave"].as_bool().unwrap_or(true), sel!(autosaveToggled:), HEIGHT - 88.0),
        ("Continue from the last reading position", crate::positions::on(), sel!(positionToggled:), HEIGHT - 130.0),
        ("Typewriter scrolling", theme["typewriter"].as_bool().unwrap_or(false), sel!(typewriterSwitched:), HEIGHT - 172.0),
    ];
    for (title, on, action, y) in editing {
        label(title, 24.0, y + 3.0, width - 120.0, NSFont::systemFontOfSize(15.0), false);
        let switch = NSSwitch::initWithFrame(NSSwitch::alloc(mtm), NSRect::new(NSPoint::new(width - 70.0, y), NSSize::new(42.0, 24.0)));
        switch.setState(if on { 1 } else { 0 });
        switch.setAccessibilityLabel(Some(&NSString::from_str(title)));
        unsafe {
            switch.setTarget(Some(target));
            switch.setAction(Some(action));
        }
        content.addSubview(&switch as &NSView);
    }
    label("On startup", 24.0, HEIGHT - 211.0, 170.0, NSFont::systemFontOfSize(15.0), false);
    let startup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::new(NSPoint::new(196.0, HEIGHT - 215.0), NSSize::new(width - 220.0, 26.0)), false);
    startup.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("On startup"))));
    startup.addItemWithTitle(&NSString::from_str(&crate::i18n::tr("Restore previous tabs")));
    startup.addItemWithTitle(&NSString::from_str(&crate::i18n::tr("Open a new blank note")));
    if theme["startup"].as_str() == Some("new") {
        startup.selectItemAtIndex(1);
    }
    unsafe {
        startup.setTarget(Some(target));
        startup.setAction(Some(sel!(startupChosen:)));
    }
    content.addSubview(&startup as &NSView);
    let note = NSTextField::wrappingLabelWithString(&NSString::from_str(&crate::i18n::tr("Unsaved drafts are recovered in either mode. Welcome is shown only on first use.")), mtm);
    note.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    note.setTextColor(Some(&NSColor::secondaryLabelColor()));
    note.setFrame(NSRect::new(NSPoint::new(24.0, HEIGHT - 262.0), NSSize::new(width - 48.0, 40.0)));
    content.addSubview(&note as &NSView);
    label("Writing assistance", 24.0, HEIGHT - TOP - 44.0, 300.0, NSFont::boldSystemFontOfSize(15.0), false);
    let (spell, grammar) = crate::spell::settings();
    let rows = [
        ("Spell check", "Offline spelling with macOS’s dictionaries. A note’s lang property (for example lang: de) overrides the dictionary below.", spell, sel!(spellToggled:), HEIGHT - TOP - 92.0),
        ("Grammar check", "Repeated words and a/an checks in English.", grammar, sel!(grammarToggled:), HEIGHT - TOP - 186.0),
        (
            "Auto-pair brackets and quotes",
            "Typing an opening bracket, quote, backtick or $ adds its partner; typing it over a selection wraps the selection.",
            crate::pairs::on(),
            sel!(autoPairToggled:),
            HEIGHT - TOP - 280.0,
        ),
        (
            "Line numbers in Source",
            "Number every line in Source and Split. The fold arrows for headings and fenced blocks stay either way.",
            crate::gutter::on(),
            sel!(lineNumbersSwitched:),
            HEIGHT - TOP - 374.0,
        ),
    ];
    for (title, detail, on, action, y) in rows {
        label(title, 24.0, y + 18.0, width - 120.0, NSFont::systemFontOfSize(15.0), false);
        label(detail, 24.0, y - 44.0, width - 120.0, NSFont::systemFontOfSize(15.0), true);
        let switch = NSSwitch::initWithFrame(NSSwitch::alloc(mtm), NSRect::new(NSPoint::new(width - 70.0, y + 12.0), NSSize::new(42.0, 24.0)));
        switch.setState(if on { 1 } else { 0 });
        // VoiceOver names the switch by its row, with the detail as help.
        switch.setAccessibilityLabel(Some(&NSString::from_str(title)));
        switch.setAccessibilityHelp(Some(&NSString::from_str(detail)));
        unsafe {
            switch.setTarget(Some(target));
            switch.setAction(Some(action));
        }
        content.addSubview(&switch as &NSView);
    }
    label("Spell-check dictionary", 24.0, HEIGHT - TOP - 459.0, 170.0, NSFont::systemFontOfSize(15.0), false);
    let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::new(NSPoint::new(196.0, HEIGHT - TOP - 463.0), NSSize::new(width - 220.0, 26.0)), false);
    popup.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("Spell-check dictionary"))));
    popup.addItemWithTitle(&NSString::from_str(&crate::i18n::tr("Automatic (by language)")));
    let chosen = crate::spell::chosen_language();
    for (index, (code, name)) in crate::spell::languages().into_iter().enumerate() {
        popup.addItemWithTitle(&NSString::from_str(&name));
        if let Some(item) = popup.itemAtIndex(index as isize + 1) {
            unsafe { item.setRepresentedObject(Some(&NSString::from_str(&code))) };
        }
        if chosen.as_deref() == Some(code.as_str()) {
            popup.selectItemAtIndex(index as isize + 1);
        }
    }
    unsafe {
        popup.setTarget(Some(target));
        popup.setAction(Some(sel!(spellLanguageChosen:)));
    }
    content.addSubview(&popup as &NSView);
}
