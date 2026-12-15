//! GTK's modal panel in place of NSAlert: a frosted, rounded (27 pt) card
//! with a 1 px line, Manrope title and body, an optional accessory view and
//! GTK's pill buttons, the first (rightmost) the accent one. It runs modal
//! like NSAlert, so callers stay synchronous.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAutoresizingMaskOptions, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSBackingStoreType, NSButton,
    NSColor, NSFont, NSFontAttributeName, NSPanel, NSTextField, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindowStyleMask,
};
use objc2_app_kit::NSStringDrawing as _;
use objc2_foundation::{ns_string, NSDictionary, NSObject, NSPoint, NSRect, NSSize, NSString};

struct Colors {
    surface: Retained<NSColor>,
    text: Retained<NSColor>,
    muted: Retained<NSColor>,
    line: Retained<NSColor>,
    accent: Retained<NSColor>,
    on_accent: Retained<NSColor>,
    tonal: Retained<NSColor>,
    on_tonal: Retained<NSColor>,
    dark: bool,
}

thread_local! {
    static COLORS: RefCell<Option<Colors>> = const { RefCell::new(None) };
}

/// The app's palette, for the next dialog.
pub fn set_colors(ink: &crate::style::Ink) {
    COLORS.with(|colors| {
        *colors.borrow_mut() = Some(Colors {
            surface: ink.frame.clone(),
            text: ink.text.clone(),
            muted: ink.muted.clone(),
            line: ink.line.clone(),
            accent: ink.accent.clone(),
            on_accent: ink.on_accent.clone(),
            tonal: ink.tonal.clone(),
            on_tonal: ink.on_tonal.clone(),
            dark: ink.dark,
        })
    });
}

fn colors() -> Colors {
    COLORS.with(|colors| {
        colors.borrow().as_ref().map(|c| Colors {
            surface: c.surface.clone(),
            text: c.text.clone(),
            muted: c.muted.clone(),
            line: c.line.clone(),
            accent: c.accent.clone(),
            on_accent: c.on_accent.clone(),
            tonal: c.tonal.clone(),
            on_tonal: c.on_tonal.clone(),
            dark: c.dark,
        })
    })
    .unwrap_or_else(|| Colors {
        surface: NSColor::windowBackgroundColor(),
        text: NSColor::labelColor(),
        muted: NSColor::secondaryLabelColor(),
        line: NSColor::separatorColor(),
        accent: NSColor::controlAccentColor(),
        on_accent: NSColor::whiteColor(),
        tonal: NSColor::quaternaryLabelColor(),
        on_tonal: NSColor::labelColor(),
        dark: false,
    })
}

pub struct PanelIvars {
    cancel: Cell<isize>,
}

define_class!(
    /// A borderless panel that takes the keyboard (AppKit's won't).
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[ivars = PanelIvars]
    struct Panel;

    impl Panel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            NSApplication::sharedApplication(self.mtm()).stopModalWithCode(self.ivars().cancel.get());
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Target;

    impl Target {
        #[unsafe(method(choose:))]
        fn choose(&self, sender: &NSButton) {
            NSApplication::sharedApplication(self.mtm()).stopModalWithCode(sender.tag());
        }
    }
);

const WIDTH: f64 = 440.0;
const PAD: f64 = 24.0;
const BUTTON: f64 = 40.0;
/// Room for the × on each side of the centred title.
const CLOSE: f64 = 36.0;

fn text_height(text: &str, font: &NSFont, width: f64) -> f64 {
    let mtm = MainThreadMarker::new().expect("main thread");
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    field.setFont(Some(font));
    field.setPreferredMaxLayoutWidth(width);
    field.fittingSize().height.ceil() + 2.0
}

fn label(mtm: MainThreadMarker, text: &str, font: &NSFont, color: &NSColor, frame: NSRect) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    field.setFont(Some(font));
    field.setTextColor(Some(color));
    field.setSelectable(false);
    field.setFrame(frame);
    field
}

/// Ask with GTK's dialog; the chosen button's index (0 = the first, the
/// default for Return), or `cancel` for Escape.
pub fn ask(title: &str, body: Option<&str>, accessory: Option<&NSView>, buttons: &[&str], cancel: usize) -> usize {
    ask_noted(title, body, accessory, buttons, cancel, None)
}

/// As `ask`, with GTK's quiet `note` at the left of the button row.
pub fn ask_noted(title: &str, body: Option<&str>, accessory: Option<&NSView>, buttons: &[&str], cancel: usize, note: Option<&str>) -> usize {
    let mtm = MainThreadMarker::new().expect("dialogs run on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    let c = colors();
    let width = accessory.map_or(WIDTH, |view| WIDTH.max(view.frame().size.width + PAD * 2.0));
    let inner = width - PAD * 2.0;
    let title_font = crate::chrome::ui_font(19.0, 650.0);
    let body_font = crate::chrome::ui_font(15.0, 400.0);
    let title_height = text_height(&crate::i18n::tr(title), &title_font, inner - 2.0 * CLOSE);
    let body_height = body.map_or(0.0, |body| text_height(&crate::i18n::tr(body), &body_font, inner));
    let accessory_height = accessory.map_or(0.0, |view| view.frame().size.height);
    let height = PAD
        + title_height
        + if body.is_some() { 8.0 + body_height } else { 0.0 }
        + if accessory.is_some() { 16.0 + accessory_height } else { 0.0 }
        + 24.0
        + BUTTON
        + PAD;

    // Over the window in front, or the screen's middle.
    let parent = app.keyWindow().or_else(|| app.mainWindow());
    let centre = parent.as_ref().map(|window| window.frame()).or_else(|| objc2_app_kit::NSScreen::mainScreen(mtm).map(|s| s.visibleFrame()));
    let origin = centre.map_or(NSPoint::new(200.0, 200.0), |frame| {
        NSPoint::new(frame.origin.x + (frame.size.width - width) / 2.0, frame.origin.y + (frame.size.height - height) / 2.0 + frame.size.height * 0.08)
    });
    let frame = NSRect::new(origin, NSSize::new(width, height));
    let this = Panel::alloc(mtm).set_ivars(PanelIvars { cancel: Cell::new(cancel as isize) });
    let panel: Retained<Panel> = unsafe {
        msg_send![super(this), initWithContentRect: frame, styleMask: NSWindowStyleMask::Borderless, backing: NSBackingStoreType::Buffered, defer: false]
    };
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setLevel(8); // NSModalPanelWindowLevel
    let name = unsafe { if c.dark { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua } };
    panel.setAppearance(NSAppearance::appearanceNamed(name).as_deref());

    let bounds = NSRect::new(NSPoint::new(0.0, 0.0), frame.size);
    // A rounded holder clips the blur and the tint to the card.
    let holder = NSView::initWithFrame(NSView::alloc(mtm), bounds);
    holder.setWantsLayer(true);
    if let Some(layer) = holder.layer() {
        let line: *const std::ffi::c_void = unsafe { msg_send![&*c.line, CGColor] };
        let _: () = unsafe { msg_send![&*layer, setCornerRadius: 27.0_f64] };
        let _: () = unsafe { msg_send![&*layer, setMasksToBounds: true] };
        let _: () = unsafe { msg_send![&*layer, setBorderWidth: 1.0_f64] };
        let _: () = unsafe { msg_send![&*layer, setBorderColor: line] };
    }
    let blur = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), bounds);
    blur.setMaterial(NSVisualEffectMaterial::HUDWindow);
    blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    blur.setState(NSVisualEffectState::Active);
    // The sheet may resize (the Export formats): the card follows it, the
    // title keeps to the top and the accessory takes the change.
    let fill = NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable;
    blur.setAutoresizingMask(fill);
    holder.addSubview(&blur);
    let tint = NSView::initWithFrame(NSView::alloc(mtm), bounds);
    tint.setWantsLayer(true);
    if let Some(layer) = tint.layer() {
        let fill = c.surface.colorWithAlphaComponent(0.95);
        let fill: *const std::ffi::c_void = unsafe { msg_send![&*fill, CGColor] };
        let _: () = unsafe { msg_send![&*layer, setBackgroundColor: fill] };
    }
    tint.setAutoresizingMask(fill);
    holder.addSubview(&tint);

    let mut top = height - PAD;
    top -= title_height;
    // GTK's header: the title centred, a round × at the right.
    let heading = label(mtm, &crate::i18n::tr(title), &title_font, &c.text, NSRect::new(NSPoint::new(PAD + CLOSE, top), NSSize::new(inner - 2.0 * CLOSE, title_height)));
    heading.setAlignment(objc2_app_kit::NSTextAlignment::Center);
    heading.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
    holder.addSubview(&heading);
    let close = unsafe { NSButton::buttonWithTitle_target_action(ns_string!(""), None, None, mtm) };
    close.setBordered(false);
    let scale = parent.as_ref().map_or(2.0, |window| window.backingScaleFactor());
    close.setImage(crate::chrome::icon("X", &c.text, 20.0, scale).as_deref());
    close.setFrame(NSRect::new(NSPoint::new(width - 16.0 - 36.0, top + (title_height - 36.0) / 2.0), NSSize::new(36.0, 36.0)));
    close.setWantsLayer(true);
    if let Some(layer) = close.layer() {
        let fill: *const std::ffi::c_void = unsafe { msg_send![&*c.tonal, CGColor] };
        let _: () = unsafe { msg_send![&*layer, setBackgroundColor: fill] };
        let _: () = unsafe { msg_send![&*layer, setCornerRadius: 18.0_f64] };
    }
    close.setTag(cancel as isize);
    objc2_app_kit::NSAccessibility::setAccessibilityLabel(&*close, Some(&NSString::from_str(&crate::i18n::tr("Close"))));
    close.setRefusesFirstResponder(true);
    close.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin | NSAutoresizingMaskOptions::ViewMinXMargin);
    holder.addSubview(&close);
    if let Some(body) = body {
        top -= 8.0 + body_height;
        let text = label(mtm, &crate::i18n::tr(body), &body_font, &c.muted, NSRect::new(NSPoint::new(PAD, top), NSSize::new(inner, body_height)));
        text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        holder.addSubview(&text);
    }
    if let Some(view) = accessory {
        top -= 16.0 + accessory_height;
        view.setFrameOrigin(NSPoint::new(PAD, top));
        holder.addSubview(view);
    }

    // Buttons from the right: the first is the accent pill.
    let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
    unsafe {
        close.setTarget(Some(&target));
        close.setAction(Some(sel!(choose:)));
    }
    let mut right = width - PAD;
    let attributes: Retained<NSDictionary<NSString, AnyObject>> =
        unsafe { NSDictionary::from_slices(&[NSFontAttributeName], &[&*crate::chrome::ui_font(15.0, 600.0) as &AnyObject]) };
    for (index, title) in buttons.iter().enumerate() {
        let title = crate::i18n::tr(title);
        let text = unsafe { NSString::from_str(&title).sizeWithAttributes(Some(&attributes)) }.width;
        let button_width = (text + 40.0).max(88.0).ceil();
        let button = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(&title), Some(&target), Some(sel!(choose:)), mtm) };
        button.setTag(index as isize);
        button.setFrame(NSRect::new(NSPoint::new(right - button_width, PAD), NSSize::new(button_width, BUTTON)));
        if index == 0 {
            button.setKeyEquivalent(&NSString::from_str("\r"));
            crate::settings_panel::pill(&button, &c.accent, &c.on_accent);
        } else {
            if index == cancel {
                button.setKeyEquivalent(&NSString::from_str("\u{1b}"));
            }
            crate::settings_panel::pill(&button, &c.tonal, &c.on_tonal);
        }
        holder.addSubview(&button);
        right -= button_width + 8.0;
    }
    if let Some(note) = note {
        let text = crate::i18n::tr(note);
        let note_height = text_height(&text, &body_font, right - PAD);
        holder.addSubview(&label(mtm, &text, &body_font, &c.muted, NSRect::new(NSPoint::new(PAD, PAD + (BUTTON - note_height) / 2.0), NSSize::new(right - PAD, note_height))));
    }
    panel.setContentView(Some(&holder));
    // GTK's sheet backdrop, as Settings': the window behind blurred and dimmed.
    let backdrop = parent.as_ref().and_then(|window| window.contentView()).map(|content| {
        let bounds = content.bounds();
        let page = objc2_app_kit::NSImageView::initWithFrame(objc2_app_kit::NSImageView::alloc(mtm), bounds);
        page.setImageScaling(objc2_app_kit::NSImageScaling::ScaleAxesIndependently);
        page.setImage(crate::settings_panel::blurred_snapshot(&content, 24.0).as_deref());
        let dim = NSView::initWithFrame(NSView::alloc(mtm), bounds);
        dim.setWantsLayer(true);
        if let Some(layer) = dim.layer() {
            let shade = NSColor::colorWithSRGBRed_green_blue_alpha(0.03, 0.02, 0.02, if c.dark { 0.5 } else { 0.34 });
            let shade: *const std::ffi::c_void = unsafe { msg_send![&*shade, CGColor] };
            let _: () = unsafe { msg_send![&*layer, setBackgroundColor: shade] };
        }
        content.addSubview(&page);
        content.addSubview(&dim);
        [objc2::rc::Retained::into_super(objc2::rc::Retained::into_super(page)), dim]
    });
    panel.makeKeyAndOrderFront(None);
    // No button starts focused (AppKit's square ring on the second one);
    // Tab still reaches them, Return and Escape still answer.
    panel.makeFirstResponder(None);
    let answer = app.runModalForWindow(&panel);
    panel.orderOut(None);
    for view in backdrop.iter().flatten() {
        view.removeFromSuperview();
    }
    if let Some(view) = accessory {
        view.removeFromSuperview();
    }
    if let Some(parent) = parent {
        parent.makeKeyAndOrderFront(None);
    }
    usize::try_from(answer).ok().filter(|index| *index < buttons.len()).unwrap_or(cancel)
}

/// A message with one OK button.
pub fn tell(title: &str, body: Option<&str>) {
    ask(title, body, None, &["OK"], 0);
}
