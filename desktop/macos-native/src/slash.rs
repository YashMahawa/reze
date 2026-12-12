//! GTK's `/` insert menu: typing `/` at the start of a line or after a
//! space offers headings, lists, a task, a quote, a callout, code, maths,
//! a table, a divider and a note link; the choice replaces the `/`, the
//! caret where `‸` is.

use std::cell::RefCell;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSMenu, NSMenuItem, NSTextView, NSView};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRange, NSString};

/// GTK's list (`editing.rs` `SLASH`), without its file picker.
const SLASH: &[(&str, &str)] = &[
    ("Heading 1", "# ‸"),
    ("Heading 2", "## ‸"),
    ("Heading 3", "### ‸"),
    ("Bulleted list", "- ‸"),
    ("Numbered list", "1. ‸"),
    ("Task", "- [ ] ‸"),
    ("Quote", "> ‸"),
    ("Callout", "> [!note] ‸\n> "),
    ("Code block", "```\n‸\n```"),
    ("Maths block", "$$\n‸\n$$"),
    ("Table", "| Column | Column |\n| --- | --- |\n| ‸ | |"),
    ("Divider", "---\n‸"),
    ("Link to note", "[[‸]]"),
];

thread_local! {
    static VIEW: RefCell<Option<Weak<NSTextView>>> = const { RefCell::new(None) };
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(slashChosen:))]
        fn chosen(&self, item: &NSMenuItem) {
            let Some(view) = VIEW.with(|view| view.borrow().as_ref().and_then(Weak::load)) else { return };
            let Some((_, template)) = SLASH.get(item.tag().max(0) as usize) else { return };
            let caret = view.selectedRange().location;
            let string = view.string();
            if caret == 0 || string.substringWithRange(NSRange::new(caret - 1, 1)).to_string() != "/" {
                return;
            }
            let (head, tail) = template.split_once('‸').unwrap_or((template, ""));
            let at = caret - 1 + head.encode_utf16().count();
            crate::pairs::replace(&view, NSRange::new(caret - 1, 1), &format!("{head}{tail}"), NSRange::new(at, 0));
        }
    }
);

/// After `/` was typed at `at` (UTF-16, before the `/`): open the menu once
/// the character is in, when the `/` starts a word.
pub fn typed(view: &NSTextView, at: usize) {
    let string = view.string();
    if at > 0 {
        let before = string.substringWithRange(NSRange::new(at - 1, 1)).to_string();
        if !before.chars().all(char::is_whitespace) {
            return;
        }
    }
    VIEW.with(|slot| *slot.borrow_mut() = Some(Weak::from(view)));
    let open = block2::RcBlock::new(|_: std::ptr::NonNull<objc2_foundation::NSTimer>| {
        if let Some(view) = VIEW.with(|view| view.borrow().as_ref().and_then(Weak::load)) {
            show(&view);
        }
    });
    unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.0, false, &open) };
}

fn show(view: &NSTextView) {
    let mtm = MainThreadMarker::from(view);
    let caret = view.selectedRange().location;
    if caret == 0 || view.string().substringWithRange(NSRange::new(caret - 1, 1)).to_string() != "/" {
        return;
    }
    let target = TARGET.with(|slot| slot.borrow_mut().get_or_insert_with(|| unsafe { msg_send![Target::alloc(mtm), init] }).clone());
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for (index, (title, _)) in SLASH.iter().enumerate() {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(sel!(slashChosen:)), &NSString::from_str(""))
        };
        let object: &AnyObject = &target;
        unsafe { item.setTarget(Some(object)) };
        item.setTag(index as isize);
        menu.addItem(&item);
    }
    // Under the caret (the text view is flipped).
    let Some(layout) = (unsafe { view.layoutManager() }) else { return };
    let Some(container) = (unsafe { view.textContainer() }) else { return };
    let glyphs = unsafe { layout.glyphRangeForCharacterRange_actualCharacterRange(NSRange::new(caret - 1, 1), std::ptr::null_mut()) };
    let mut rect = unsafe { layout.boundingRectForGlyphRange_inTextContainer(glyphs, &container) };
    let origin = view.textContainerOrigin();
    rect.origin.x += origin.x;
    rect.origin.y += origin.y;
    let host: &NSView = view;
    menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(rect.origin.x, rect.origin.y + rect.size.height + 4.0), Some(host));
}
