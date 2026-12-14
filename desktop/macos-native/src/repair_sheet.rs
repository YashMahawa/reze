//! GTK's Review LaTeX repairs sheet: each validated change with its line,
//! the corrected source and the original on request, chosen one by one;
//! nothing changes until Apply. The repairs are the shared
//! `smd_document::repair` ones, so every desktop offers the same fixes.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{NSAccessibility, NSButton, NSColor, NSFont, NSScrollView, NSTextField, NSView};
use objc2_foundation::{NSMutableAttributedString, NSObject, NSPoint, NSRange, NSRect, NSSize, NSString};
use smd_document::repair::Repair;

use crate::i18n::tr;

const WIDTH: f64 = 600.0;
/// The list scrolls past this height.
const LIST_MAX: f64 = 380.0;
const CODE_LIMIT: usize = 400;

pub struct State {
    switches: RefCell<Vec<Retained<NSButton>>>,
    count: RefCell<Option<Retained<NSTextField>>>,
    originals: RefCell<Vec<(Retained<NSTextField>, String, String)>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Target;

    impl Target {
        #[unsafe(method(toggled:))]
        fn toggled(&self, _sender: &NSButton) {
            self.refresh();
        }

        /// Select all (tag 1) or Select none (tag 0).
        #[unsafe(method(selectEvery:))]
        fn select_every(&self, sender: &NSButton) {
            let on = sender.tag() == 1;
            for switch in self.ivars().switches.borrow().iter() {
                switch.setState(isize::from(on));
                if let Some(parent) = unsafe { switch.superview() } {
                    for view in parent.subviews().iter() {
                        view.setNeedsDisplay(true);
                    }
                }
            }
            self.refresh();
        }

        /// Original source (shows the text before the repair) and back.
        #[unsafe(method(original:))]
        fn original(&self, sender: &NSButton) {
            let index = sender.tag() as usize;
            let originals = self.ivars().originals.borrow();
            let Some((code, after, before)) = originals.get(index) else { return };
            let showing = sender.state() == 1;
            let next = if showing { 0 } else { 1 };
            sender.setState(next);
            code.setStringValue(&NSString::from_str(if next == 1 { before } else { after }));
            retitle(sender, &tr(if next == 1 { "Hide original" } else { "Original source" }));
        }
    }
);

impl Target {
    fn refresh(&self) {
        let switches = self.ivars().switches.borrow();
        let selected = switches.iter().filter(|switch| switch.state() == 1).count();
        if let Some(count) = self.ivars().count.borrow().as_ref() {
            count.setStringValue(&NSString::from_str(
                &tr("{selected} of {total} selected").replace("{selected}", &selected.to_string()).replace("{total}", &switches.len().to_string()),
            ));
            // The dialog's Apply pill: its count, faded with none chosen.
            if let Some(apply) = count.window().and_then(|window| window.contentView()).and_then(|view| primary(&view)) {
                let title = if selected == 1 { tr("Apply 1 repair") } else { tr("Apply {count} repairs").replace("{count}", &selected.to_string()) };
                retitle(&apply, &title);
                apply.setEnabled(selected > 0);
                apply.setAlphaValue(if selected > 0 { 1.0 } else { 0.5 });
            }
        }
    }
}

/// A button's title, keeping its drawn font and colour.
pub(crate) fn retitle(button: &NSButton, title: &str) {
    let current = button.attributedTitle();
    let next = NSMutableAttributedString::from_attributed_nsstring(&current);
    let length = current.length();
    next.replaceCharactersInRange_withString(NSRange::new(0, length), &NSString::from_str(title));
    if length == 0 {
        button.setTitle(&NSString::from_str(title));
    } else {
        button.setAttributedTitle(&next);
    }
}

/// The dialog's default (Return) button.
pub(crate) fn primary(view: &NSView) -> Option<Retained<NSButton>> {
    for child in view.subviews().iter() {
        if let Some(button) = child.downcast_ref::<NSButton>() {
            if button.keyEquivalent().to_string() == "\r" {
                return Some(button.retain());
            }
        }
        if let Some(found) = primary(&child) {
            return Some(found);
        }
    }
    None
}

fn label(mtm: MainThreadMarker, text: &str, font: &NSFont, color: &NSColor, width: f64) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    field.setFont(Some(font));
    field.setTextColor(Some(color));
    field.setPreferredMaxLayoutWidth(width);
    let height = field.fittingSize().height.ceil();
    field.setFrameSize(NSSize::new(width, height));
    field
}

fn clip(text: &str) -> String {
    match text.char_indices().nth(CODE_LIMIT) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// Ask which repairs to apply: the chosen ones, or `None` when cancelled.
pub fn choose(source: &str, repairs: &[Repair], ink: &crate::style::Ink) -> Option<Vec<Repair>> {
    let mtm = MainThreadMarker::new()?;
    let target = Target::alloc(mtm).set_ivars(State { switches: RefCell::new(Vec::new()), count: RefCell::new(None), originals: RefCell::new(Vec::new()) });
    let target: Retained<Target> = unsafe { msg_send![super(target), init] };
    let anyone: &AnyObject = &target;
    let body = crate::chrome::ui_font(15.0, 500.0);
    let strong = crate::chrome::ui_font(15.0, 700.0);
    let code_font = NSFont::monospacedSystemFontOfSize_weight(15.0, 0.0);
    let inner = WIDTH - 40.0;

    // The list, built bottom-up into a document view.
    struct Row {
        views: Vec<(Retained<NSView>, f64, f64)>,
        height: f64,
    }
    let mut rows = Vec::new();
    for (index, repair) in repairs.iter().enumerate() {
        let line = source[..repair.from.min(source.len())].matches('\n').count() + 1;
        let mut views = Vec::new();
        let toggle = unsafe {
            NSButton::checkboxWithTitle_target_action(&NSString::from_str(&tr(repair.reason)), Some(anyone), Some(sel!(toggled:)), mtm)
        };
        toggle.setFont(Some(&strong));
        toggle.setState(1);
        toggle.setFrameSize(NSSize::new(inner, 30.0));
        toggle.setAccessibilityLabel(Some(&NSString::from_str(&tr("Apply repair {number}").replace("{number}", &(index + 1).to_string()))));
        crate::settings_panel::as_switch(&toggle);
        target.ivars().switches.borrow_mut().push(toggle.clone());
        let where_ = label(mtm, &tr("Line {line}").replace("{line}", &line.to_string()), &body, &ink.muted, inner);
        let after = clip(&repair.after);
        let code = label(mtm, &after, &code_font, &ink.text, inner - 24.0);
        code.setSelectable(true);
        // The code sits in GTK's tinted well.
        let well = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(inner, code.frame().size.height + 20.0)));
        well.setWantsLayer(true);
        if let Some(layer) = well.layer() {
            let fill = ink.text.colorWithAlphaComponent(0.06);
            let colour: *const std::ffi::c_void = unsafe { msg_send![&*fill, CGColor] };
            let _: () = unsafe { msg_send![&*layer, setBackgroundColor: colour] };
            let _: () = unsafe { msg_send![&*layer, setCornerRadius: 12.0_f64] };
        }
        // Room for the original, which may be longer than the repair.
        let before = clip(&repair.before);
        let tall = label(mtm, &before, &code_font, &ink.text, inner - 24.0).frame().size.height.max(code.frame().size.height);
        well.setFrameSize(NSSize::new(inner, tall + 20.0));
        code.setFrameSize(NSSize::new(inner - 24.0, tall));
        code.setFrameOrigin(NSPoint::new(12.0, 10.0));
        well.addSubview(&code);
        let original = unsafe {
            NSButton::buttonWithTitle_target_action(&NSString::from_str(&tr("Original source")), Some(anyone), Some(sel!(original:)), mtm)
        };
        original.setFont(Some(&body));
        original.sizeToFit();
        original.setTag(index as isize);
        original.setState(0);
        target.ivars().originals.borrow_mut().push((code.clone(), after, before));
        // Top to bottom: switch row, line, code, original toggle.
        let parts: [(Retained<NSView>, f64); 4] = [
            (Retained::into_super(Retained::into_super(toggle)), 0.0),
            (Retained::into_super(Retained::into_super(where_)), 2.0),
            (well, 8.0),
            (Retained::into_super(Retained::into_super(original)), 8.0),
        ];
        let mut height = 0.0;
        for (view, gap) in parts {
            height += gap;
            let h = view.frame().size.height.max(28.0);
            views.push((view, height, h));
            height += h;
        }
        rows.push(Row { views, height });
    }
    let gap = 22.0;
    let total: f64 = rows.iter().map(|row| row.height).sum::<f64>() + gap * rows.len().saturating_sub(1) as f64;
    let document = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(inner, total)));
    let mut top = total;
    for row in &rows {
        for (view, offset, height) in &row.views {
            let mut frame = view.frame();
            frame.origin = NSPoint::new(0.0, top - offset - height + (height - frame.size.height) / 2.0);
            view.setFrame(frame);
            document.addSubview(view);
        }
        top -= row.height + gap;
    }

    // The sheet: count, intro, list, then Select all and Select none.
    let count = label(mtm, "", &strong, &ink.text, WIDTH);
    count.setFrameSize(NSSize::new(WIDTH, 22.0));
    *target.ivars().count.borrow_mut() = Some(count.clone());
    let intro = label(
        mtm,
        &tr("Review validated formula, delimiter and Markdown changes before applying. Code, links and currency are protected."),
        &body,
        &ink.muted,
        WIDTH,
    );
    let list_height = total.min(LIST_MAX);
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, list_height)));
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(total > LIST_MAX);
    scroll.setDocumentView(Some(&document));
    document.setFrameOrigin(NSPoint::new(20.0, 0.0));
    // Start at the first repair (AppKit's documents grow upward).
    document.scrollPoint(NSPoint::new(0.0, total));
    let picks = 44.0;
    let height = 22.0 + 10.0 + intro.frame().size.height + 16.0 + list_height + 12.0 + picks;
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height)));
    count.setFrameOrigin(NSPoint::new(0.0, height - 22.0));
    intro.setFrameOrigin(NSPoint::new(0.0, height - 32.0 - intro.frame().size.height));
    scroll.setFrameOrigin(NSPoint::new(0.0, picks + 12.0));
    view.addSubview(&count);
    view.addSubview(&intro);
    view.addSubview(&scroll);
    let mut x = 0.0;
    for (title, tag) in [("Select all", 1), ("Select none", 0)] {
        let button = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(&tr(title)), Some(anyone), Some(sel!(selectEvery:)), mtm) };
        button.setFont(Some(&body));
        button.sizeToFit();
        button.setTag(tag);
        button.setFrame(NSRect::new(NSPoint::new(x, 4.0), NSSize::new(button.frame().size.width + 24.0, 36.0)));
        x += button.frame().size.width + 8.0;
        view.addSubview(&button);
    }
    crate::settings_panel::theme(&view, ink);
    crate::scroller::adopt(&scroll);
    target.refresh();

    let total_label = if repairs.len() == 1 { tr("Apply 1 repair") } else { tr("Apply {count} repairs").replace("{count}", &repairs.len().to_string()) };
    let cancel = tr("Cancel");
    let answer = crate::dialog::ask(&tr("Review LaTeX repairs"), None, Some(&view), &[&total_label, &cancel], 1);
    if answer != 0 {
        return None;
    }
    let switches = target.ivars().switches.borrow();
    let chosen: Vec<Repair> = repairs.iter().zip(switches.iter()).filter(|(_, switch)| switch.state() == 1).map(|(repair, _)| repair.clone()).collect();
    (!chosen.is_empty()).then_some(chosen)
}
