//! Settings › AI agents, as GTK's Local MCP page: Live Agent Access, the
//! MCP command's state, Add and Copy for each agent on this Mac, the Reze
//! skill export and the step-by-step guide. The CLI calls run off the main
//! thread; their answers come back on it.

use std::cell::RefCell;
use std::sync::mpsc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAccessibility as _, NSButton, NSColor, NSFont, NSPasteboard, NSPasteboardTypeString, NSSwitch, NSTextField, NSView};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSTimer};

use crate::agent_clients::CLIENTS;
use reze_services::agent_setup::{Guide, CLOUD_GUIDE, GUIDE_BUTTON, LOCAL_GUIDE};
use crate::i18n::tr;

const X: f64 = 24.0;

pub struct Ivars {
    status: RefCell<Option<Retained<NSTextField>>>,
    message: RefCell<Option<Retained<NSTextField>>>,
    /// The page, its Local and Cloud halves, and the Cloud page's controller.
    halves: RefCell<Option<(Retained<NSView>, Retained<NSView>, Retained<NSView>)>>,
    cloud: RefCell<Option<Retained<crate::agents_cloud::Cloud>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(accessSwitched:))]
        fn access_switched(&self, sender: &NSSwitch) {
            let on = sender.state() == 1;
            match crate::app::services::access_switched(on) {
                Ok(()) => self.say(""),
                Err(error) => {
                    sender.setState(if crate::agent_bridge::is_running() { 1 } else { 0 });
                    self.say(&error);
                }
            }
        }

        #[unsafe(method(copyConfig:))]
        fn copy_config(&self, sender: &NSButton) {
            let Some(client) = CLIENTS.get(sender.tag() as usize).copied() else { return };
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            board.setString_forType(&NSString::from_str(&crate::agent_clients::config_text(client)), unsafe { NSPasteboardTypeString });
            flash(sender, "Copied", "Copy");
        }

        #[unsafe(method(addClient:))]
        fn add_client(&self, sender: &NSButton) {
            let Some(client) = CLIENTS.get(sender.tag() as usize).copied() else { return };
            sender.setEnabled(false);
            let button = sender.retain();
            let this = self.retain();
            later(move || crate::agent_clients::add(client), move |result| {
                button.setEnabled(true);
                match result {
                    Ok(message) => {
                        button.setTitle(&NSString::from_str(&tr("Added")));
                        crate::settings_panel::restyle(&button);
                        this.say(&message);
                    }
                    Err(error) => this.say(&error),
                }
            });
        }

        /// Local MCP or Cloud MCP, as GTK's tabs.
        #[unsafe(method(halfChosen:))]
        fn half_chosen(&self, sender: &objc2_app_kit::NSPopUpButton) {
            let cloud = sender.indexOfSelectedItem() == 1;
            if let Some((page, local, remote)) = self.ivars().halves.borrow().as_ref() {
                local.setHidden(cloud);
                remote.setHidden(!cloud);
                let shown = if cloud { remote } else { local };
                page.setFrameSize(NSSize::new(page.frame().size.width, TOP + shown.frame().size.height));
            }
            if cloud {
                if let Some(page) = self.ivars().cloud.borrow().as_ref() {
                    page.refresh();
                }
            }
        }

        /// Step-by-step guide: Local MCP's (tag 0) or Cloud MCP's (tag 1).
        #[unsafe(method(openGuide:))]
        fn open_guide(&self, sender: &NSButton) {
            show_guide(if sender.tag() == 1 { &CLOUD_GUIDE } else { &LOCAL_GUIDE });
        }

        #[unsafe(method(exportSkill:))]
        fn export_skill(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let panel = objc2_app_kit::NSSavePanel::savePanel(mtm);
            panel.setNameFieldStringValue(&NSString::from_str("super-md-skill.zip"));
            if panel.runModal() != objc2_app_kit::NSModalResponseOK {
                return;
            }
            let Some(path) = panel.URL().and_then(|url| url.path()) else { return };
            let path = std::path::PathBuf::from(path.to_string());
            let this = self.retain();
            later(move || crate::agent_clients::export_skill(&path), move |result| {
                this.say(&result.err().unwrap_or_default());
            });
        }
    }
);

use objc2::Message as _;

impl Target {
    /// Show `text` under Connect an agent (empty clears it).
    fn say(&self, text: &str) {
        if let Some(label) = self.ivars().message.borrow().as_ref() {
            label.setStringValue(&NSString::from_str(text));
            label.setHidden(text.is_empty());
        }
    }
}

thread_local! {
    /// The page's buttons answer this; it lives as long as the app.
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
}

/// Run `work` on a thread and `done` with its answer on the main thread.
fn later<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
    let (send, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(work());
    });
    let done = RefCell::new(Some(done));
    let block = block2::RcBlock::new(move |timer: std::ptr::NonNull<NSTimer>| {
        if let Ok(value) = answer.try_recv() {
            unsafe { timer.as_ref() }.invalidate();
            if let Some(done) = done.borrow_mut().take() {
                done(value);
            }
        }
    });
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(0.1, true, &block);
        objc2_foundation::NSRunLoop::mainRunLoop().addTimer_forMode(&timer, objc2_foundation::NSDefaultRunLoopMode);
    }
}

/// Show `title` on `button` for a moment, then `back`.
pub(crate) fn flash(button: &NSButton, title: &str, back: &'static str) {
    button.setTitle(&NSString::from_str(&tr(title)));
    crate::settings_panel::restyle(button);
    let button = button.retain();
    let block = block2::RcBlock::new(move |_: std::ptr::NonNull<NSTimer>| {
        button.setTitle(&NSString::from_str(&tr(back)));
        crate::settings_panel::restyle(&button);
    });
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(1.5, false, &block);
        objc2_foundation::NSRunLoop::mainRunLoop().addTimer_forMode(&timer, objc2_foundation::NSDefaultRunLoopMode);
    }
}

pub(crate) fn label(mtm: MainThreadMarker, page: &NSView, value: &str, x: f64, y: f64, width: f64, bold: bool, muted: bool) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(value), mtm);
    let font = if bold { NSFont::boldSystemFontOfSize(15.0) } else { NSFont::systemFontOfSize(15.0) };
    field.setFont(Some(&font));
    if muted {
        field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    field.setPreferredMaxLayoutWidth(width);
    let height = field.fittingSize().height.max(19.0);
    field.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
    page.addSubview(&field);
    field
}

fn push(mtm: MainThreadMarker, page: &NSView, title: &str, target: &Target, action: objc2::runtime::Sel, right: f64, y: f64, tag: isize) -> f64 {
    let button = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(&tr(title)), Some(target), Some(action), mtm) };
    button.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    button.setTag(tag);
    let width = button.fittingSize().width.max(72.0) + 8.0;
    button.setFrame(NSRect::new(NSPoint::new(right - width, y), NSSize::new(width, 32.0)));
    page.addSubview(&button);
    right - width - 8.0
}

/// Where the Local and Cloud halves start, under their switch.
const TOP: f64 = 66.0;

/// The page, in a flipped view `page` (its height is set to fit): GTK's
/// Local MCP / Cloud MCP switch over the two halves.
pub fn build(mtm: MainThreadMarker, page: &NSView) {
    let target = TARGET.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| {
                let made = Target::alloc(mtm).set_ivars(Ivars {
                    status: RefCell::new(None),
                    message: RefCell::new(None),
                    halves: RefCell::new(None),
                    cloud: RefCell::new(None),
                });
                unsafe { msg_send![super(made), init] }
            })
            .clone()
    });
    let popup = objc2_app_kit::NSPopUpButton::new(mtm);
    for name in ["Local MCP", "Cloud MCP"] {
        popup.addItemWithTitle(&NSString::from_str(&tr(name)));
    }
    unsafe {
        popup.setTarget(Some(&target));
        popup.setAction(Some(sel!(halfChosen:)));
    }
    let switch = crate::segments::Segments::with_labels(mtm, NSPoint::new(X, 16.0), &popup, &target, vec!["Local MCP", "Cloud MCP"], "Connection");
    page.addSubview(&switch);
    crate::segments::adopt(&switch);
    let width = page.frame().size.width;
    // GTK's full-width segmented group, not two small pills (audit B6).
    switch.stretch(width - 2.0 * X);
    let local = crate::settings_panel::flipped_page(mtm, 100.0);
    local.setFrame(NSRect::new(NSPoint::new(0.0, TOP), NSSize::new(width, 100.0)));
    page.addSubview(&local);
    build_local(mtm, &local);
    let remote = crate::settings_panel::flipped_page(mtm, 100.0);
    remote.setFrame(NSRect::new(NSPoint::new(0.0, TOP), NSSize::new(width, 100.0)));
    remote.setHidden(true);
    page.addSubview(&remote);
    let outer = page.retain();
    let (shown_local, shown_remote) = (local.clone(), remote.clone());
    let cloud = crate::agents_cloud::build(mtm, &remote, move |height| {
        // The page follows the Cloud half's height while it is shown.
        if !shown_remote.isHidden() {
            outer.setFrameSize(NSSize::new(outer.frame().size.width, TOP + height));
        }
    });
    page.setFrameSize(NSSize::new(width, TOP + shown_local.frame().size.height));
    *target.ivars().halves.borrow_mut() = Some((page.retain(), local, remote));
    *target.ivars().cloud.borrow_mut() = Some(cloud);
    // The real-machine probe photographs the Cloud half.
    if std::env::var_os("REZE_PROBE_CLOUD").is_some() {
        popup.selectItemAtIndex(1);
        switch.set_chosen(1);
        let _: () = unsafe { msg_send![&*target, halfChosen: &*popup] };
    }
}

/// GTK's Local MCP half, as wide as its page.
fn build_local(mtm: MainThreadMarker, page: &NSView) {
    #[allow(non_snake_case)]
    let WIDTH = (page.frame().size.width - 2.0 * X).max(480.0);
    let target = TARGET.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| {
                let made = Target::alloc(mtm).set_ivars(Ivars {
                    status: RefCell::new(None),
                    message: RefCell::new(None),
                    halves: RefCell::new(None),
                    cloud: RefCell::new(None),
                });
                unsafe { msg_send![super(made), init] }
            })
            .clone()
    });
    let right = X + WIDTH;
    let mut y = 16.0;

    // Live Agent Access.
    label(mtm, page, &tr("Live Agent Access"), X, y, WIDTH - 80.0, true, false);
    let switch = NSSwitch::initWithFrame(NSSwitch::alloc(mtm), NSRect::new(NSPoint::new(right - 46.0, y), NSSize::new(42.0, 24.0)));
    switch.setState(if crate::agent_bridge::is_running() { 1 } else { 0 });
    switch.setAccessibilityLabel(Some(&NSString::from_str(&tr("Live Agent Access"))));
    unsafe {
        switch.setTarget(Some(&target));
        switch.setAction(Some(sel!(accessSwitched:)));
    }
    page.addSubview(&switch);
    y += 24.0;
    y += label(mtm, page, &tr("Share open tabs with MCP clients configured for Reze"), X, y, WIDTH - 80.0, false, true).frame().size.height + 24.0;

    // The MCP command.
    label(mtm, page, &tr("MCP command"), X, y, WIDTH, true, false);
    y += 24.0;
    let found = crate::agent_clients::launcher_found();
    let launcher = found.is_some();
    let status = label(
        mtm,
        page,
        &found.clone().unwrap_or_else(|| tr("Not found. Install Reze with the one-line installer or a package to get the reze command.")),
        X,
        y,
        WIDTH,
        false,
        true,
    );
    status.setFrameSize(NSSize::new(WIDTH, 40.0));
    *target.ivars().status.borrow_mut() = Some(status.clone());
    if let Some(path) = found {
        later(crate::agent_clients::runtime_status, move |state| {
            let extra = match state {
                "ready" => tr("MCP runtime ready."),
                "no-python" => tr("Python 3.10 or newer is needed for the MCP server."),
                _ => tr("The MCP runtime installs itself on first use (about 30 MB)."),
            };
            status.setStringValue(&NSString::from_str(&format!("{path}\n{extra}")));
        });
    }
    y += 40.0 + 28.0;

    // Connect an agent, with GTK's Step-by-step guide beside the heading.
    let left = push(mtm, page, GUIDE_BUTTON, &target, sel!(openGuide:), right, y - 4.0, 0);
    label(mtm, page, &tr("Connect an agent"), X, y, left - X, true, false);
    y += 36.0;
    for (index, client) in CLIENTS.iter().enumerate() {
        // GTK's order: Add, then Copy at the right edge.
        let left = push(mtm, page, "Copy", &target, sel!(copyConfig:), right, y + 2.0, index as isize);
        let left = push(mtm, page, "Add", &target, sel!(addClient:), left, y + 2.0, index as isize);
        // GTK greys Add and Copy while the MCP command is missing.
        if !launcher {
            for view in page.subviews().to_vec().into_iter().rev().take(2) {
                if let Some(button) = view.downcast_ref::<NSButton>() {
                    button.setEnabled(false);
                    button.setAlphaValue(0.45);
                }
            }
        }
        let name = label(mtm, page, client.name(), X, y, left - X - 8.0, false, false).frame().size.height;
        // A long path wraps; the next row starts below it.
        let hint = label(mtm, page, &crate::agent_clients::config_path_hint(*client), X, y + name + 2.0, left - X - 8.0, false, true).frame().size.height;
        y += (name + 2.0 + hint).max(36.0) + 16.0;
    }
    let message = label(mtm, page, " ", X, y, WIDTH, false, true);
    message.setFrameSize(NSSize::new(WIDTH, 40.0));
    message.setHidden(true);
    *target.ivars().message.borrow_mut() = Some(message);
    y += 44.0;

    // The skill.
    label(mtm, page, &tr("Reze skill"), X, y, WIDTH, true, false);
    y += 24.0;
    y += label(
        mtm,
        page,
        &tr("Teaches agents to write Reze notes, diagrams and slides, with its example images. Upload the .zip in Claude (Settings › Capabilities › Skills) or unzip it into ~/.codex/skills."),
        X,
        y,
        WIDTH,
        false,
        true,
    )
    .frame()
    .size
    .height
        + 10.0;
    let export = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(&tr("Export skill .zip…")), Some(&target), Some(sel!(exportSkill:)), mtm) };
    export.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    export.setFrame(NSRect::new(NSPoint::new(X - 4.0, y), NSSize::new(export.fittingSize().width + 24.0, 32.0)));
    page.addSubview(&export);
    y += 56.0;

    y += 8.0;
    page.setFrameSize(NSSize::new(page.frame().size.width, y));
}

/// The guide's width, and the height past which its steps scroll.
const GUIDE_WIDTH: f64 = 520.0;
const GUIDE_MAX: f64 = 460.0;

/// GTK's step-by-step guide as Reze's drawn dialog: numbered accent
/// circles, each step's text and its commands in a tinted mono well.
pub(crate) fn show_guide(guide: &Guide) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let (title, steps) = guide.localized(&|text| tr(text));
    let body = crate::chrome::ui_font(15.0, 400.0);
    let strong = crate::chrome::ui_font(15.0, 700.0);
    let mono = NSFont::monospacedSystemFontOfSize_weight(15.0, 0.0);
    let (accent, on_accent) = crate::settings_panel::accent_pair().unwrap_or_else(|| (NSColor::controlAccentColor(), NSColor::whiteColor()));
    // The dialog sets its own light or dark appearance; these follow it.
    let text = NSColor::labelColor();
    let layer_colour = |view: &NSView, fill: &NSColor, radius: f64| {
        view.setWantsLayer(true);
        if let Some(layer) = view.layer() {
            let colour: *const std::ffi::c_void = unsafe { msg_send![fill, CGColor] };
            let _: () = unsafe { msg_send![&*layer, setBackgroundColor: colour] };
            let _: () = unsafe { msg_send![&*layer, setCornerRadius: radius] };
        }
    };
    let wrapped = |value: &str, font: &NSFont, width: f64| {
        let field = NSTextField::wrappingLabelWithString(&NSString::from_str(value), mtm);
        field.setFont(Some(font));
        field.setTextColor(Some(&text));
        field.setPreferredMaxLayoutWidth(width);
        let height = field.fittingSize().height.ceil().max(19.0);
        field.setFrameSize(NSSize::new(width, height));
        field
    };
    let document = crate::settings_panel::flipped_page(mtm, 100.0);
    let indent = 38.0;
    let inner = GUIDE_WIDTH - indent;
    let mut y = 0.0;
    for (index, (step, commands)) in steps.iter().enumerate() {
        let circle = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, y), NSSize::new(26.0, 26.0)));
        layer_colour(&circle, &accent, 13.0);
        let number = NSTextField::labelWithString(&NSString::from_str(&(index + 1).to_string()), mtm);
        number.setFont(Some(&strong));
        number.setTextColor(Some(&on_accent));
        number.setAlignment(objc2_app_kit::NSTextAlignment::Center);
        let tall = number.fittingSize().height;
        number.setFrame(NSRect::new(NSPoint::new(0.0, (26.0 - tall) / 2.0), NSSize::new(26.0, tall)));
        circle.addSubview(&number);
        document.addSubview(&circle);
        let field = wrapped(step, &body, inner);
        field.setFrameOrigin(NSPoint::new(indent, y + 3.0));
        document.addSubview(&field);
        let mut bottom = y + 3.0 + field.frame().size.height;
        for command in commands {
            let code = wrapped(command, &mono, inner - 20.0);
            code.setSelectable(true);
            let well = NSView::initWithFrame(
                NSView::alloc(mtm),
                NSRect::new(NSPoint::new(indent, bottom + 6.0), NSSize::new(inner, code.frame().size.height + 12.0)),
            );
            layer_colour(&well, &text.colorWithAlphaComponent(0.07), 9.0);
            // The well's own coordinates are not flipped: one line, centred.
            code.setFrameOrigin(NSPoint::new(10.0, 6.0));
            well.addSubview(&code);
            document.addSubview(&well);
            bottom += 6.0 + well.frame().size.height;
        }
        y = bottom.max(y + 26.0) + 14.0;
    }
    let total = (y - 14.0).max(26.0);
    document.setFrameSize(NSSize::new(GUIDE_WIDTH, total));
    let shown = total.min(GUIDE_MAX);
    let scroll = objc2_app_kit::NSScrollView::initWithFrame(
        objc2_app_kit::NSScrollView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(GUIDE_WIDTH, shown)),
    );
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(total > GUIDE_MAX);
    scroll.setDocumentView(Some(&document));
    crate::scroller::adopt(&scroll);
    scroll.setAccessibilityLabel(Some(&NSString::from_str(&title)));
    let close = tr("Close");
    crate::dialog::ask(&title, None, Some(&scroll), &[&close], 0);
}
