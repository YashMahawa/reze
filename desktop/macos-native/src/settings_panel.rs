//! Settings as the GTK app shows them: a panel inside the note window,
//! over the page blurred and dimmed, with the sections listed on the left
//! (Appearance, Reading, Writing, Python) and the chosen one's controls in
//! a card on the right, all in the palette's colours. A click on the dimmed
//! page, the close button or Escape closes it.
//!
//! The controls are the ones `crate::settings`, `crate::settings_writing`
//! and `crate::python_settings` build; this module only hosts them.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::NSAccessibility as _;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBezierPath, NSButton, NSColor, NSEvent, NSFont, NSImage, NSImageResizingMode, NSScrollView, NSTabView, NSTextField,
    NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow,
};
use objc2_foundation::{NSEdgeInsets, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

const RADIUS: f64 = 28.0;
/// The section list's width and row height, grown with Accessibility ›
/// Interface text size as GTK's.
fn nav() -> f64 {
    (232.0 * crate::theme::interface_scale()).round()
}

fn row_height() -> f64 {
    (40.0 * crate::theme::interface_scale()).round()
}

pub struct CardIvars {
    color: RefCell<Retained<NSColor>>,
    radius: Cell<f64>,
    /// The dimmed page: a click on it closes Settings.
    closes: Cell<bool>,
}

define_class!(
    /// A rounded fill: the panel's tint, a section's card, or the scrim.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = CardIvars]
    struct Card;

    impl Card {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let radius = self.ivars().radius.get();
            self.ivars().color.borrow().setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), radius, radius).fill();
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            if self.ivars().closes.get() {
                close();
            }
        }
    }
);

impl Card {
    fn new(mtm: MainThreadMarker, color: &NSColor, radius: f64, closes: bool) -> Retained<Self> {
        let made = Self::alloc(mtm).set_ivars(CardIvars { color: RefCell::new(color.retain()), radius: Cell::new(radius), closes: Cell::new(closes) });
        unsafe { msg_send![super(made), initWithFrame: NSRect::ZERO] }
    }

    fn set_color(&self, color: &NSColor) {
        *self.ivars().color.borrow_mut() = color.retain();
        self.setNeedsDisplay(true);
    }
}

define_class!(
    /// The overlay: Escape (cancelOperation:) closes it from any control.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct Root;

    impl Root {
        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            close();
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }
    }
);

define_class!(
    /// A view whose subviews lay out from the top, for the scrolled page.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct Flipped;

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

pub struct NavIvars {
    titles: Vec<&'static str>,
    selected: Cell<usize>,
    text: RefCell<Retained<NSColor>>,
    tonal: RefCell<Retained<NSColor>>,
    on_tonal: RefCell<Retained<NSColor>>,
}

define_class!(
    /// "Settings" and the list of sections, the chosen one in a tonal pill.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NavIvars]
    struct Nav;

    impl Nav {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let ivars = self.ivars();
            let grow = crate::theme::interface_scale();
            let title = NSFont::boldSystemFontOfSize((26.0 * grow).round());
            crate::chrome::draw_text(&crate::i18n::tr("Settings"), &title, &ivars.text.borrow(), 20.0, 42.0, nav() - 40.0);
            let font = NSFont::systemFontOfSize((15.0 * grow).round());
            let glyph = (20.0 * grow).round();
            for (index, name) in ivars.titles.iter().enumerate() {
                let r = Self::row(index);
                let chosen = index == ivars.selected.get();
                if chosen {
                    ivars.tonal.borrow().setFill();
                    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, row_height() / 2.0, row_height() / 2.0).fill();
                }
                let color = if chosen { ivars.on_tonal.borrow().clone() } else { ivars.text.borrow().clone() };
                // The section's icon, as GTK's and Windows' lists.
                let scale = self.window().map_or(2.0, |window| window.backingScaleFactor());
                if let Some(icon) = ICONS.get(index).and_then(|name| crate::chrome::icon(name, &color, glyph, scale)) {
                    icon.drawInRect(NSRect::new(NSPoint::new(r.origin.x + 14.0, r.origin.y + (row_height() - glyph) / 2.0), NSSize::new(glyph, glyph)));
                }
                crate::chrome::draw_text(&crate::i18n::tr(name), &font, &color, r.origin.x + 26.0 + glyph, r.origin.y + row_height() / 2.0, r.size.width - 38.0 - glyph);
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            if let Some(index) = (0..self.ivars().titles.len()).find(|index| {
                let r = Self::row(*index);
                at.y >= r.origin.y && at.y < r.origin.y + row_height() && at.x >= r.origin.x && at.x <= r.origin.x + r.size.width
            }) {
                select(index);
            }
        }
    }
);

impl Nav {
    fn row(index: usize) -> NSRect {
        NSRect::new(NSPoint::new(12.0, (80.0 * crate::theme::interface_scale()).round() + index as f64 * (row_height() + 4.0)), NSSize::new(nav() - 24.0, row_height()))
    }
}

define_class!(
    /// The close button's target.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Closer;

    unsafe impl NSObjectProtocol for Closer {}

    impl Closer {
        #[unsafe(method(close:))]
        fn close_clicked(&self, _sender: Option<&AnyObject>) {
            close();
        }

        /// Accessibility › Open System Settings.
        #[unsafe(method(languageChosen:))]
        fn language_chosen(&self, sender: &objc2_app_kit::NSPopUpButton) {
            let index = sender.indexOfSelectedItem();
            let code = usize::try_from(index - 1).ok().and_then(|index| crate::i18n::LANGUAGES.get(index)).map_or("system", |(code, _, _)| *code);
            let _ = crate::theme::save("language", serde_json::json!(code));
        }

        /// Accessibility › Strong focus rings.
        #[unsafe(method(strongFocus:))]
        fn strong_focus(&self, sender: &NSButton) {
            if let Err(error) = crate::theme::set_strong_focus(sender.state() == 1) {
                eprintln!("Could not save focus rings: {error}");
            }
            if let Some(window) = sender.window() {
                if let Some(view) = window.contentView() {
                    redraw_all(&view);
                }
            }
        }

        /// Accessibility › Reduce motion (Expressive motion off).
        #[unsafe(method(reduceMotion:))]
        fn reduce_motion(&self, sender: &NSButton) {
            if let Err(error) = crate::theme::set_expressive(sender.state() != 1) {
                eprintln!("Could not save motion: {error}");
            }
        }

        /// Accessibility › Interface text size: menus, dialogs and bars
        /// redraw at once; open Settings pages take it when reopened.
        #[unsafe(method(interfaceSize:))]
        fn interface_size(&self, sender: &objc2_app_kit::NSPopUpButton) {
            let index = sender.indexOfSelectedItem().clamp(0, 3) as usize;
            if let Err(error) = crate::theme::set_interface_scale(crate::theme::TEXT_SCALES[index].0) {
                eprintln!("Could not save the interface text size: {error}");
            }
            let app = objc2_app_kit::NSApplication::sharedApplication(self.mtm());
            for window in app.windows().iter() {
                if let Some(content) = window.contentView() {
                    redraw_all(&content);
                }
            }
        }

        /// Keyboard shortcuts: record the chip's action.
        #[unsafe(method(recordShortcut:))]
        fn record_shortcut(&self, sender: &NSButton) {
            crate::shortcuts::record(sender);
        }

        #[unsafe(method(resetShortcuts:))]
        fn reset_shortcuts(&self, _sender: Option<&AnyObject>) {
            crate::shortcuts::reset();
        }

        #[unsafe(method(openAccessibility:))]
        fn open_accessibility(&self, _sender: Option<&AnyObject>) {
            let link = NSString::from_str("x-apple.systempreferences:com.apple.preference.universalaccess");
            if let Some(url) = objc2_foundation::NSURL::URLWithString(&link) {
                objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        /// Storage › Clear cache.
        #[unsafe(method(clearCache:))]
        fn clear_cache(&self, _sender: Option<&AnyObject>) {
            if let Some(dir) = cache_dir() {
                let _ = std::fs::remove_dir_all(dir);
            }
            let bytes = cache_bytes();
            STORAGE_LABEL.with(|label| {
                if let Some(label) = label.borrow().as_ref() {
                    label.setStringValue(&NSString::from_str(&cache_line(bytes)));
                }
            });
            if let Some(button) = _sender.and_then(|sender| sender.downcast_ref::<NSButton>()) {
                set_clearable(button, bytes);
            }
        }

        /// About › Report a bug: GitHub's new-issue page.
        #[unsafe(method(reportBug:))]
        fn report_bug(&self, _sender: Option<&AnyObject>) {
            if let Some(url) = objc2_foundation::NSURL::URLWithString(&NSString::from_str(reze_services::REPORT_BUG_URL)) {
                objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        /// Updates › Check for updates: ask GitHub (with macOS's curl) for
        /// a newer Mac release; nothing is downloaded.
        #[unsafe(method(checkUpdates:))]
        fn check_updates(&self, _sender: Option<&AnyObject>) {
            let say = |text: &str| UPDATE.with(|slot| {
                if let Some((_, status)) = slot.borrow().as_ref() {
                    status.setStringValue(&NSString::from_str(&crate::i18n::tr(text)));
                }
            });
            UPDATE.with(|slot| {
                if let Some((button, _)) = slot.borrow().as_ref() {
                    button.setEnabled(false);
                    crate::repair_sheet::retitle(button, &crate::i18n::tr("Checking…"));
                }
            });
            say("Asking GitHub for the latest release…");
            let answer = std::sync::Arc::new(std::sync::Mutex::new(None::<Result<Option<(String, String)>, String>>));
            let slot = answer.clone();
            std::thread::spawn(move || {
                let reply = std::process::Command::new("/usr/bin/curl")
                    .args(["--silent", "--fail", "--location", "--proto", "=https", "--max-time", "30", "--max-filesize", "4000000"])
                    .args(["--header", "Accept: application/vnd.github+json", "--user-agent", "Reze-updater", "--", reze_services::update::RELEASES_API])
                    .stdin(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .output();
                let result = match reply {
                    Ok(output) if output.status.success() => serde_json::from_slice::<serde_json::Value>(&output.stdout)
                        .map_err(|_| "The update service sent an unreadable reply.".to_owned())
                        .and_then(|list| reze_services::update::newer(&list, env!("CARGO_PKG_VERSION"), "-macos")),
                    _ => Err("Could not reach the update service. Check your connection and try again.".to_owned()),
                };
                *slot.lock().unwrap() = Some(result);
            });
            let block = block2::RcBlock::new(move |timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                let Some(result) = answer.lock().unwrap().take() else { return };
                unsafe { timer.as_ref().invalidate() };
                let message = match result {
                    Ok(Some((latest, page))) => {
                        RELEASE_PAGE.with(|slot| *slot.borrow_mut() = Some(page));
                        crate::i18n::tr("Reze {latest} is available.").replace("{latest}", &latest)
                    }
                    Ok(None) => crate::i18n::tr("You have the latest version ({version}).").replace("{version}", env!("CARGO_PKG_VERSION")),
                    Err(reason) => crate::i18n::tr(&reason),
                };
                UPDATE.with(|slot| {
                    if let Some((button, status)) = slot.borrow().as_ref() {
                        button.setEnabled(true);
                        crate::repair_sheet::retitle(button, &crate::i18n::tr("Check for updates"));
                        status.setStringValue(&NSString::from_str(&message));
                    }
                });
            });
            unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.2, true, &block) };
        }

        /// Updates › Open latest release on GitHub (the newer one, once found).
        #[unsafe(method(openReleases:))]
        fn open_releases(&self, _sender: Option<&AnyObject>) {
            let found = RELEASE_PAGE.with(|slot| slot.borrow().clone()).filter(|page| page.starts_with("https://github.com/"));
            let link = NSString::from_str(found.as_deref().unwrap_or(reze_services::update::RELEASES_PAGE));
            if let Some(url) = objc2_foundation::NSURL::URLWithString(&link) {
                objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }
    }
);

struct Panel {
    root: Retained<Root>,
    page: Retained<objc2_app_kit::NSImageView>,
    scrim_tint: Retained<Card>,
    panel: Retained<NSVisualEffectView>,
    tint: Retained<Card>,
    nav: Retained<Nav>,
    card: Retained<Card>,
    scroll: Retained<NSScrollView>,
    close: Retained<NSButton>,
    _closer: Retained<Closer>,
    pages: Vec<Retained<NSView>>,
    /// Python's page scrolls itself: it fills the card.
    python: Retained<NSView>,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    /// Storage's size line, refreshed after Clear cache.
    static STORAGE_LABEL: RefCell<Option<Retained<NSTextField>>> = const { RefCell::new(None) };
    /// Updates › Check for updates and its status line.
    static UPDATE: RefCell<Option<(Retained<NSButton>, Retained<NSTextField>)>> = const { RefCell::new(None) };
    /// The newer release's page, once a check found one.
    static RELEASE_PAGE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The palette's switches over the stock ones.
    static TOGGLES: RefCell<Vec<Retained<crate::segments::Toggle>>> = const { RefCell::new(Vec::new()) };
    /// The drawn sliders over the stock ones.
    static SLIDERS: RefCell<Vec<Retained<crate::segments::Slider>>> = const { RefCell::new(Vec::new()) };
    static DROPDOWNS: RefCell<Vec<Retained<crate::segments::Dropdown>>> = const { RefCell::new(Vec::new()) };
    /// A section card's fill, from the open palette.
    static SECTION_FILL: RefCell<Retained<NSColor>> = RefCell::new(NSColor::controlBackgroundColor());
    /// A section heading's colour: the open palette's accent.
    static SECTION_TITLE: RefCell<Retained<NSColor>> = RefCell::new(NSColor::controlAccentColor());
}

/// The panel's rounded shape, for the blur under it.
pub(crate) fn mask(radius: f64) -> Retained<NSImage> {
    let side = radius * 2.0 + 1.0;
    let draw = block2::RcBlock::new(move |rect: NSRect| -> Bool {
        NSColor::blackColor().setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        Bool::YES
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), false, &draw);
    image.setCapInsets(NSEdgeInsets { top: radius, left: radius, bottom: radius, right: radius });
    image.setResizingMode(NSImageResizingMode::Stretch);
    image
}

/// `view` as it is drawn now, Gaussian-blurred (Core Image), the size of
/// its bounds: the page under the scrim, as the GTK app blurs it.
pub(crate) fn blurred_snapshot(view: &NSView, radius: f64) -> Option<Retained<NSImage>> {
    use objc2::runtime::AnyClass;
    let bounds = view.bounds();
    if bounds.size.width < 1.0 || bounds.size.height < 1.0 {
        return None;
    }
    let rep = view.bitmapImageRepForCachingDisplayInRect(bounds)?;
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    unsafe {
        let ci_class = AnyClass::get(c"CIImage")?;
        let filter_class = AnyClass::get(c"CIFilter")?;
        let allocated: objc2::rc::Allocated<AnyObject> = msg_send![ci_class, alloc];
        let source: Option<Retained<AnyObject>> = msg_send![allocated, initWithBitmapImageRep: &*rep];
        let source = source?;
        let extent: NSRect = msg_send![&*source, extent];
        let clamped: Retained<AnyObject> = msg_send![&*source, imageByClampingToExtent];
        let name = NSString::from_str("CIGaussianBlur");
        let filter: Option<Retained<AnyObject>> = msg_send![filter_class, filterWithName: &*name];
        let filter = filter?;
        let _: () = msg_send![&*filter, setValue: &*clamped, forKey: &*NSString::from_str("inputImage")];
        let amount = objc2_foundation::NSNumber::new_f64(radius);
        let _: () = msg_send![&*filter, setValue: &*amount, forKey: &*NSString::from_str("inputRadius")];
        let output: Option<Retained<AnyObject>> = msg_send![&*filter, outputImage];
        let cropped: Retained<AnyObject> = msg_send![&*output?, imageByCroppingToRect: extent];
        let rep_class = AnyClass::get(c"NSCIImageRep")?;
        let ci_rep: Option<Retained<objc2_app_kit::NSImageRep>> = msg_send![rep_class, imageRepWithCIImage: &*cropped];
        let image = NSImage::initWithSize(<NSImage as objc2::AnyThread>::alloc(), bounds.size);
        let ci_rep = ci_rep?;
        image.addRepresentation(&ci_rep);
        Some(image)
    }
}

fn blur(mtm: MainThreadMarker, material: NSVisualEffectMaterial) -> Retained<NSVisualEffectView> {
    let view = NSVisualEffectView::new(mtm);
    view.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
    view.setMaterial(material);
    view.setState(NSVisualEffectState::Active);
    view
}

/// The tag of the General page's controls that end the Appearance page.
pub(crate) const APPEARANCE_TAIL: isize = 7301;

/// Split the General tab's controls into Appearance, Reading and Writing
/// pages by where `crate::settings` and `crate::settings_writing` put them.
fn general_pages(mtm: MainThreadMarker, holder: &NSView) -> Vec<Retained<NSView>> {
    let lift = holder.frame().size.height - crate::settings::GENERAL_HEIGHT - crate::settings_writing::HEIGHT;
    // `settings_writing` grows the window downward: Writing fills the
    // bottom, the General page sits above it (Reading, then Appearance).
    let writing_top = crate::settings_writing::HEIGHT + lift;
    let reading_top = writing_top + crate::settings::READING_TOP;
    let mut groups: [Vec<Retained<NSView>>; 3] = Default::default();
    let mut tail = Vec::new();
    for view in holder.subviews().iter() {
        if view.downcast_ref::<objc2_app_kit::NSControl>().is_some_and(|control| control.tag() == APPEARANCE_TAIL) {
            tail.push(view.clone());
            continue;
        }
        let y = view.frame().origin.y;
        let group = if y >= reading_top { 0 } else if y >= writing_top { 1 } else { 2 };
        groups[group].push(view.clone());
    }
    // Appearance's last rows go under its lowest control, in their order.
    if let Some(low) = groups[0].iter().map(|view| view.frame().origin.y).reduce(f64::min) {
        let top = tail.iter().map(|view| view.frame().origin.y + view.frame().size.height).fold(f64::MIN, f64::max);
        for view in tail {
            let mut frame = view.frame();
            frame.origin.y = low - 12.0 - (top - frame.origin.y);
            view.setFrame(frame);
            groups[0].push(view);
        }
    }
    groups
        .into_iter()
        .map(|views| {
            let low = views.iter().map(|view| view.frame().origin.y).fold(f64::MAX, f64::min).min(f64::MAX);
            let high = views.iter().map(|view| view.frame().origin.y + view.frame().size.height).fold(0.0, f64::max);
            let width = holder.frame().size.width;
            let height = (high - low).max(0.0) + 24.0;
            let page = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)));
            for view in views {
                view.removeFromSuperview();
                let mut frame = view.frame();
                frame.origin.y = frame.origin.y - low + 12.0;
                view.setFrame(frame);
                page.addSubview(&view);
            }
            page
        })
        .collect()
}

fn build(mtm: MainThreadMarker, settings: &NSWindow) -> Option<Panel> {
    let content = settings.contentView()?;
    let tabs = content.subviews().iter().find_map(|view| view.downcast::<NSTabView>().ok())?;
    let general = tabs.tabViewItemAtIndex(0).view(mtm)?;
    let python = tabs.tabViewItemAtIndex(1).view(mtm)?;
    // The tab view stays in the hidden Settings window, never shown; its
    // pages move into the panel (setting a tab's view to nil raises).
    tabs.removeFromSuperview();
    python.removeFromSuperview();
    let mut pages = general_pages(mtm, &general);

    let root: Retained<Root> = unsafe { msg_send![Root::alloc(mtm), initWithFrame: NSRect::ZERO] };
    root.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    let scrim = objc2_app_kit::NSImageView::new(mtm);
    scrim.setImageScaling(objc2_app_kit::NSImageScaling::ScaleAxesIndependently);
    scrim.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    root.addSubview(&scrim);
    let scrim_tint = Card::new(mtm, &NSColor::clearColor(), 0.0, true);
    scrim_tint.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    root.addSubview(&scrim_tint);

    let panel = blur(mtm, NSVisualEffectMaterial::Popover);
    panel.setMaskImage(Some(&mask(RADIUS)));
    panel.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewMinXMargin
            | NSAutoresizingMaskOptions::ViewMaxXMargin
            | NSAutoresizingMaskOptions::ViewMinYMargin
            | NSAutoresizingMaskOptions::ViewMaxYMargin,
    );
    root.addSubview(&panel);
    let tint = Card::new(mtm, &NSColor::clearColor(), RADIUS, false);
    tint.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    panel.addSubview(&tint);

    let nav = {
        let made = Nav::alloc(mtm).set_ivars(NavIvars {
            titles: vec!["Appearance", "Reading", "Writing", "Language", "Accessibility", "Python", "Updates", "Storage", "AI agents", "Keyboard shortcuts", "About"],
            selected: Cell::new(0),
            text: RefCell::new(NSColor::textColor()),
            tonal: RefCell::new(NSColor::controlAccentColor()),
            on_tonal: RefCell::new(NSColor::textColor()),
        });
        let nav: Retained<Nav> = unsafe { msg_send![super(made), initWithFrame: NSRect::ZERO] };
        nav
    };
    nav.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
    panel.addSubview(&nav);

    let card = Card::new(mtm, &NSColor::clearColor(), 20.0, false);
    card.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    panel.addSubview(&card);
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
    scroll.setHasVerticalScroller(true);
    crate::scroller::adopt(&scroll);
    scroll.setDrawsBackground(false);
    scroll.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    card.addSubview(&scroll);
    python.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    python.setHidden(true);
    card.addSubview(&python);

    let closer: Retained<Closer> = unsafe { msg_send![Closer::alloc(mtm), init] };
    pages.insert(3, language_page(mtm, &closer));
    pages.insert(4, accessibility_page(mtm, &closer));
    pages.push(updates_page(mtm, &closer));
    pages.push(storage_page(mtm, &closer));
    pages.push({
        let page = flipped_page(mtm, 100.0);
        crate::agents_page::build(mtm, &page);
        page
    });
    pages.push(shortcuts_page(mtm, &closer));
    pages.push(about_page(mtm, &closer));
    let close = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str("✕"), Some(&closer), Some(sel!(close:)), mtm) };
    close.setBordered(false);
    close.setFont(Some(&NSFont::systemFontOfSize(17.0)));
    close.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("Close Settings"))));
    close.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMinYMargin);
    panel.addSubview(&close);

    Some(Panel { root, page: scrim, scrim_tint, panel, tint, nav, card, scroll, close, _closer: closer, pages, python })
}

fn layout(state: &Panel, bounds: NSSize) {
    state.root.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), bounds));
    for view in state.root.subviews().iter().take(2) {
        view.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), bounds));
    }
    // GTK's panel: as tall as its section list, not the window; a longer
    // page scrolls in its card (audit C3).
    let fit = (80.0 * crate::theme::interface_scale()).round() + ICONS.len() as f64 * (row_height() + 4.0) + 16.0;
    let size = NSSize::new((bounds.width - 64.0).clamp(560.0, 1040.0).min(bounds.width), (bounds.height - 64.0).clamp(420.0, fit).min(bounds.height));
    state.panel.setFrame(NSRect::new(NSPoint::new(((bounds.width - size.width) / 2.0).round(), ((bounds.height - size.height) / 2.0).round()), size));
    state.tint.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
    state.nav.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(nav(), size.height)));
    let card = NSRect::new(NSPoint::new(nav() + 4.0, 20.0), NSSize::new(size.width - nav() - 24.0, size.height - 76.0));
    state.card.setFrame(card);
    let inner = NSRect::new(NSPoint::new(8.0, 8.0), NSSize::new(card.size.width - 16.0, card.size.height - 16.0));
    state.scroll.setFrame(inner);
    state.python.setFrame(inner);
    state.close.setFrame(NSRect::new(NSPoint::new(size.width - 56.0, size.height - 54.0), NSSize::new(36.0, 36.0)));
}

/// The nav rows' icons, in `titles`' order.
const ICONS: [&str; 11] = ["Palette", "MenuBook", "EditNote", "Translate", "Accessibility", "Code", "DownloadSimple", "HardDrive", "SmartToy", "Keyboard", "Info"];

/// Each section's line under its title, as Windows' and GTK's.
const ABOUT: [&str; 11] = [
    "System follows your desktop colors. Fullscreen can have a different theme.",
    "How notes look in Read and Live: the font and the width of the page.",
    "Spelling, grammar and the dictionary the editor checks against.",
    "The language of Reze's menus and settings.",
    "Reze follows macOS's accessibility settings.",
    "",
    "New versions of Reze are published on GitHub.",
    "What Reze keeps on this Mac besides your notes.",
    "",
    "The keys the app answers, as its menus show them.",
    "",
];

/// The nav row that shows Python's own scrolling page; rows after it map
/// one back into `pages`.
pub const PYTHON: usize = 5;

fn show_page(state: &Panel, index: usize) {
    let python = index == PYTHON;
    state.python.setHidden(!python);
    state.scroll.setHidden(python);
    let page = if python { None } else { state.pages.get(if index > PYTHON { index - 1 } else { index }) };
    if let Some(page) = page {
        let mtm = MainThreadMarker::from(&*state.root);
        let width = state.scroll.contentSize().width;
        let frame = page.frame();
        let title = state.nav.ivars().titles.get(index).copied().unwrap_or("");
        // The page's own heading repeats the section's title: the header
        // above the card says it.
        for view in page.subviews().iter() {
            if let Some(label) = view.downcast_ref::<NSTextField>() {
                if label.stringValue().to_string() == crate::i18n::tr(title) {
                    label.setHidden(true);
                }
            }
        }
        let header = flipped_page(mtm, 10.0);
        let mut top = 4.0;
        // GTK's section heading: small, semibold, in the accent.
        top += text(mtm, &header, title, 8.0, top, width - 16.0, 15.0, true, false) + 6.0;
        if let Some(label) = header.subviews().lastObject().and_then(|view| view.downcast::<NSTextField>().ok()) {
            label.setTextColor(Some(&SECTION_TITLE.with(|ink| ink.borrow().clone())));
        }
        let about = ABOUT.get(index).copied().unwrap_or("");
        if !about.is_empty() {
            top += text(mtm, &header, about, 8.0, top, width - 16.0, 15.0, false, true);
        }
        top += 14.0;
        // GTK's full-width controls: the page grows to the card, its
        // segmented groups and sliders stretch, switches keep to the end.
        let card_width = width - 18.0;
        if card_width - frame.size.width > 1.0 {
            widen(page, card_width - frame.size.width);
        }
        let frame = page.frame();
        // The page's controls only: what the hidden heading left empty at
        // the top is cut (pages from the old window are not flipped).
        let flipped = page.isFlipped();
        let mut extent = (f64::MAX, 0.0f64);
        for view in page.subviews().iter().filter(|view| !view.isHidden()) {
            let r = view.frame();
            let (low, high) = if flipped { (r.origin.y, r.origin.y + r.size.height) } else { (frame.size.height - r.origin.y - r.size.height, frame.size.height - r.origin.y) };
            extent = (extent.0.min(low), extent.1.max(high));
        }
        let (skip, used) = if extent.0 <= extent.1 { (extent.0.max(0.0), (extent.1 - extent.0.max(0.0)).max(20.0)) } else { (0.0, frame.size.height) };
        let width = width - 10.0;
        let section = Card::new(mtm, &SECTION_FILL.with(|fill| fill.borrow().clone()), 20.0, false);
        section.setFrame(NSRect::new(NSPoint::new(0.0, top), NSSize::new(width, used + 40.0)));
        let document: Retained<Flipped> = unsafe {
            msg_send![Flipped::alloc(mtm), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, top + used + 60.0))]
        };
        header.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, top)));
        document.addSubview(&header);
        document.addSubview(&section);
        page.removeFromSuperview();
        // Card is not flipped: the page's used band starts 20 pt from its top
        // (`skip` is measured from the page's top either way).
        let y = used + 40.0 - 20.0 + skip - frame.size.height;
        page.setFrame(NSRect::new(NSPoint::new(4.0, y), frame.size));
        section.addSubview(page);
        state.scroll.setDocumentView(Some(&document));
    }
}

/// Widen `page` by `delta`: segmented groups and sliders stretch, what sits
/// right of a slider on its row moves with its end, and switch rows keep
/// their switch at the row's end.
fn widen(page: &NSView, delta: f64) {
    let size = page.frame().size;
    page.setFrameSize(NSSize::new(size.width + delta, size.height));
    let views: Vec<Retained<NSView>> = page.subviews().iter().collect();
    let mut rows = Vec::new();
    for view in &views {
        let r = view.frame();
        let grow = |by: f64| view.setFrameSize(NSSize::new(r.size.width + by, r.size.height));
        if let Some(segments) = view.downcast_ref::<crate::segments::Segments>() {
            segments.stretch(r.size.width + delta);
        } else if view.downcast_ref::<crate::segments::Slider>().is_some() || view.downcast_ref::<objc2_app_kit::NSSlider>().is_some() {
            grow(delta);
            rows.push((r.origin.y, r.origin.y + r.size.height, r.origin.x + r.size.width));
        } else if view.downcast_ref::<crate::segments::Toggle>().is_some() {
            view.setFrameOrigin(NSPoint::new(r.origin.x + delta, r.origin.y));
        } else if view.downcast_ref::<NSButton>().is_some_and(is_switch) {
            grow(delta);
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.dedup_by(|a, b| (a.0 - b.0).abs() < 8.0);
    for view in &views {
        let r = view.frame();
        let middle = r.origin.y + r.size.height / 2.0;
        let slider_like = view.downcast_ref::<crate::segments::Slider>().is_some() || view.downcast_ref::<objc2_app_kit::NSSlider>().is_some();
        if !slider_like && rows.iter().any(|(low, high, end)| middle > *low - 4.0 && middle < *high + 4.0 && r.origin.x >= *end - 2.0) {
            view.setFrameOrigin(NSPoint::new(r.origin.x + delta, r.origin.y));
        }
    }
}

/// Choose a section: 0 Appearance, 1 Reading, 2 Writing, 3 Python.
pub fn select(index: usize) {
    PANEL.with(|slot| {
        if let Some(state) = slot.borrow().as_ref() {
            state.nav.ivars().selected.set(index);
            state.nav.setNeedsDisplay(true);
            show_page(state, index);
        }
    });
}

/// Open Settings over `window`'s page, built from the controls in
/// `settings` the first time, in the palette's colours.
pub fn open(window: &NSWindow, settings: &NSWindow, ink: &crate::style::Ink) {
    let mtm = MainThreadMarker::from(window);
    let Some(content) = window.contentView() else { return };
    PANEL.with(|slot| {
        if slot.borrow().is_none() {
            *slot.borrow_mut() = build(mtm, settings);
        }
        let slot = slot.borrow();
        let Some(state) = slot.as_ref() else {
            eprintln!("settings panel: could not host the Settings controls");
            return;
        };
        let dim = if ink.dark { 0.5 } else { 0.34 };
        state.scrim_tint.set_color(&NSColor::colorWithSRGBRed_green_blue_alpha(0.03, 0.02, 0.02, dim));
        state.tint.set_color(&ink.frame.colorWithAlphaComponent(0.88));
        // The sections sit in their own rounded cards on the panel.
        state.card.set_color(&NSColor::clearColor());
        SECTION_FILL.with(|fill| *fill.borrow_mut() = ink.paper.colorWithAlphaComponent(0.92));
        SECTION_TITLE.with(|title| *title.borrow_mut() = ink.accent.clone());
        for page in &state.pages {
            theme_controls(page, ink);
        }
        theme_controls(&state.python, ink);
        crate::segments::set_radio_colors(&ink.accent, &ink.on_accent, &ink.muted);
        crate::segments::color_adopted(&ink.accent, &ink.on_accent, &ink.tonal, &ink.text);
        redraw_radios(&state.python);
        TOGGLES.with(|toggles| {
            for toggle in toggles.borrow().iter() {
                toggle.set_colors(&ink.accent, &ink.on_accent, &ink.muted);
            }
        });
        *state.nav.ivars().text.borrow_mut() = ink.text.clone();
        *state.nav.ivars().tonal.borrow_mut() = ink.tonal.clone();
        *state.nav.ivars().on_tonal.borrow_mut() = ink.on_tonal.clone();
        state.nav.setNeedsDisplay(true);
        state.close.setContentTintColor(Some(&ink.text));
        state.root.removeFromSuperview();
        state.page.setImage(blurred_snapshot(&content, 24.0).as_deref());
        layout(state, content.bounds().size);
        content.addSubview(&state.root);
        // For the probe: Settings opens on the section named (by its start).
        if let Some(page) = std::env::var("REZE_PROBE_SETTINGS").ok().map(|page| page.to_lowercase()) {
            if let Some(index) = state.nav.ivars().titles.iter().position(|title| title.to_lowercase().starts_with(&page)) {
                state.nav.ivars().selected.set(index);
            }
        }
        show_page(state, state.nav.ivars().selected.get());
        window.makeFirstResponder(Some(&state.root));
        eprintln!("settings panel: open over {:?}", content.bounds().size);
    });
    // At launch the window still adds its views after this: stay on top.
    let root = PANEL.with(|slot| slot.borrow().as_ref().map(|state| state.root.clone()));
    if let Some(root) = root {
        let raise = block2::RcBlock::new(move |_timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            if let Some(parent) = unsafe { root.superview() } {
                root.setFrame(parent.bounds());
                root.removeFromSuperview();
                parent.addSubview(&root);
            }
        });
        unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.4, false, &raise) };
    }
}

pub fn is_open() -> bool {
    PANEL.with(|slot| slot.borrow().as_ref().is_some_and(|state| unsafe { state.root.superview() }.is_some()))
}

pub fn close() {
    PANEL.with(|slot| {
        if let Some(state) = slot.borrow().as_ref() {
            state.root.removeFromSuperview();
        }
    });
}

/// A label for the built-in pages, `size` pt, at (`x`, `y`) in a flipped view.
fn text(mtm: MainThreadMarker, view: &NSView, value: &str, x: f64, y: f64, width: f64, size: f64, bold: bool, muted: bool) -> f64 {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(&crate::i18n::tr(value)), mtm);
    let size = (size * crate::theme::interface_scale()).round();
    let font = if bold { NSFont::boldSystemFontOfSize(size) } else { NSFont::systemFontOfSize(size) };
    label.setFont(Some(&font));
    if muted {
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    label.setPreferredMaxLayoutWidth(width);
    let height = label.fittingSize().height.max(size + 4.0);
    label.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
    view.addSubview(&label);
    height
}

pub(crate) fn flipped_page(mtm: MainThreadMarker, height: f64) -> Retained<NSView> {
    let page: Retained<Flipped> = unsafe { msg_send![Flipped::alloc(mtm), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(640.0, height))] };
    Retained::into_super(page)
}

/// GTK's Keyboard shortcuts: each action with a key chip that records a
/// new combination, and Reset shortcuts to defaults.
fn shortcuts_page(mtm: MainThreadMarker, target: &Closer) -> Retained<NSView> {
    let actions = crate::shortcuts::ACTIONS;
    let page = flipped_page(mtm, 112.0 + actions.len() as f64 * 40.0);
    text(mtm, &page, "Keyboard shortcuts", 24.0, 16.0, 400.0, 15.0, true, false);
    text(mtm, &page, "Click a shortcut, then press the new keys. Backspace turns it off.", 24.0, 42.0, 560.0, 15.0, false, true);
    for (row, (_, title)) in actions.iter().enumerate() {
        let y = 78.0 + row as f64 * 40.0;
        text(mtm, &page, title, 24.0, y + 6.0, 330.0, 15.0, false, false);
        let chip = unsafe {
            NSButton::buttonWithTitle_target_action(&NSString::from_str(&crate::shortcuts::chip_title(row)), Some(target), Some(objc2::sel!(recordShortcut:)), mtm)
        };
        chip.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(15.0, 0.0)));
        chip.setTag(row as isize);
        chip.setFrame(NSRect::new(NSPoint::new(360.0, y), NSSize::new(250.0, 32.0)));
        chip.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr(title))));
        page.addSubview(&chip);
        crate::shortcuts::watch_chip(&chip);
    }
    button(mtm, &page, "Reset shortcuts to defaults", target, objc2::sel!(resetShortcuts:), 86.0 + actions.len() as f64 * 40.0);
    page
}

fn about_page(mtm: MainThreadMarker, target: &Closer) -> Retained<NSView> {
    let page = flipped_page(mtm, 290.0);
    let mut y = 16.0;
    // GTK's card: the version line, the licence and how Reze is made, its
    // own words with the Mac's toolkit and folder put in.
    let version = crate::i18n::tr("Reze {version} (native GTK)").replace("{version}", env!("CARGO_PKG_VERSION")).replace("GTK", "macOS");
    y += text(mtm, &page, &version, 24.0, y, 520.0, 15.0, true, false) + 4.0;
    y += text(mtm, &page, "© Yash Mahawar · MIT License", 24.0, y, 520.0, 15.0, false, true) + 4.0;
    let made = crate::i18n::tr("Rendered natively with GTK 4 and the Reze Typst engine: no web view. Preferences are kept in ~/.config/reze.")
        .replace("GTK 4", "AppKit")
        .replace("~/.config/reze", "~/Library/Application Support/reze");
    y += text(mtm, &page, &made, 24.0, y, 520.0, 15.0, false, true) + 18.0;
    button(mtm, &page, "Report a bug", target, objc2::sel!(reportBug:), y);
    page
}

/// GTK's Updates: the version and what a check does, Check for updates
/// (asks GitHub, downloads nothing) and Open latest release on GitHub.
fn updates_page(mtm: MainThreadMarker, target: &Closer) -> Retained<NSView> {
    let page = flipped_page(mtm, 190.0);
    let mut y = 16.0;
    let about = crate::i18n::tr("Reze {version} (native macOS). Checking asks GitHub for the latest published release; nothing is downloaded or installed.")
        .replace("{version}", env!("CARGO_PKG_VERSION"));
    y += text(mtm, &page, &about, 24.0, y, 540.0, 15.0, false, false) + 6.0;
    y += text(mtm, &page, "This copy is not managed by a package manager. Download new versions from the release page.", 24.0, y, 540.0, 15.0, false, true) + 14.0;
    let check = button(mtm, &page, "Check for updates", target, objc2::sel!(checkUpdates:), y);
    let x = 20.0 + check.frame().size.width + 8.0;
    button_at(mtm, &page, "Open latest release on GitHub", target, objc2::sel!(openReleases:), x, y);
    y += 32.0 + 12.0;
    let status = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
    status.setFont(Some(&NSFont::systemFontOfSize((15.0 * crate::theme::interface_scale()).round())));
    status.setFrame(NSRect::new(NSPoint::new(24.0, y), NSSize::new(540.0, 44.0)));
    page.addSubview(&status);
    UPDATE.with(|slot| *slot.borrow_mut() = Some((check, status)));
    page
}

fn button(mtm: MainThreadMarker, page: &NSView, title: &str, target: &Closer, action: objc2::runtime::Sel, y: f64) -> Retained<NSButton> {
    button_at(mtm, page, title, target, action, 20.0, y)
}

/// A pill button at (`x`, `y`) in a flipped page.
fn button_at(mtm: MainThreadMarker, page: &NSView, title: &str, target: &Closer, action: objc2::runtime::Sel, x: f64, y: f64) -> Retained<NSButton> {
    let button = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(&crate::i18n::tr(title)), Some(target), Some(action), mtm) };
    button.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    let width = button.fittingSize().width + 24.0;
    button.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, 32.0)));
    page.addSubview(&button);
    button
}

/// GTK's and Windows' Language: the system's, or one of the catalogs.
fn language_page(mtm: MainThreadMarker, target: &Closer) -> Retained<NSView> {
    let page = flipped_page(mtm, 130.0);
    let mut y = 16.0;
    let popup = objc2_app_kit::NSPopUpButton::initWithFrame_pullsDown(
        objc2_app_kit::NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(20.0, y), NSSize::new(280.0, 28.0)),
        false,
    );
    let chosen = crate::i18n::chosen();
    let system = crate::i18n::LANGUAGES.iter().find(|(code, _, _)| *code == crate::i18n::system_language()).map_or("English", |(_, name, _)| *name);
    popup.addItemWithTitle(&NSString::from_str(&crate::i18n::tr("System ({language})").replace("{language}", system)));
    for (index, (code, name, _)) in crate::i18n::LANGUAGES.iter().enumerate() {
        popup.addItemWithTitle(&NSString::from_str(name));
        if *code == chosen {
            popup.selectItemAtIndex(index as isize + 1);
        }
    }
    popup.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    popup.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("Interface language"))));
    unsafe {
        popup.setTarget(Some(target));
        popup.setAction(Some(objc2::sel!(languageChosen:)));
    }
    page.addSubview(&popup);
    y += 44.0;
    y += text(mtm, &page, "Restart Reze to apply.", 24.0, y, 540.0, 15.0, false, true) + 14.0;
    // GTK's note on scripts; the spelling is macOS's own dictionaries.
    let rtl = "Notes can be written in any language and script. Right-to-left paragraphs (Arabic, Hebrew, Urdu) align on their own.";
    y += text(mtm, &page, rtl, 24.0, y, 540.0, 15.0, false, true);
    page.setFrameSize(NSSize::new(page.frame().size.width, y + 16.0));
    page
}

fn accessibility_page(mtm: MainThreadMarker, target: &Closer) -> Retained<NSView> {
    let page = flipped_page(mtm, 500.0);
    let mut y = 16.0;
    // GTK's Interface text size: a full-width segmented group.
    y += text(mtm, &page, "Interface text size", 24.0, y, 540.0, 15.0, false, false) + 10.0;
    let popup = objc2_app_kit::NSPopUpButton::new(mtm);
    for (_, name) in crate::theme::TEXT_SCALES {
        popup.addItemWithTitle(&NSString::from_str(&crate::i18n::tr(name)));
    }
    unsafe {
        popup.setTarget(Some(target));
        popup.setAction(Some(objc2::sel!(interfaceSize:)));
    }
    let current = crate::theme::interface_scale();
    let chosen = crate::theme::TEXT_SCALES.iter().position(|(scale, _)| (scale - current).abs() < 0.01).unwrap_or(0);
    popup.selectItemAtIndex(chosen as isize);
    let sizes = crate::segments::Segments::with_labels(mtm, NSPoint::new(24.0, y), &popup, target, crate::theme::TEXT_SCALES.iter().map(|(_, name)| *name).collect(), "Interface text size");
    sizes.stretch(540.0);
    sizes.set_chosen(chosen);
    crate::segments::adopt(&sizes);
    page.addSubview(&sizes);
    y += crate::segments::Segments::HEIGHT + 10.0;
    y += text(mtm, &page, "Menus, buttons and settings grow with this. Note text follows Reading › Text size.", 24.0, y, 540.0, 15.0, false, true) + 22.0;
    // GTK's Strong focus rings: a thicker, fully opaque outline.
    let strong = unsafe {
        NSButton::checkboxWithTitle_target_action(&NSString::from_str(&crate::i18n::tr("Strong focus rings")), Some(target), Some(objc2::sel!(strongFocus:)), mtm)
    };
    strong.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    strong.setFrame(NSRect::new(NSPoint::new(22.0, y), NSSize::new(540.0, 30.0)));
    strong.setState(isize::from(crate::theme::strong_focus()));
    as_switch(&strong);
    page.addSubview(&strong);
    y += 34.0;
    y += text(mtm, &page, "A thicker, fully opaque outline around whatever the keyboard focus is on.", 24.0, y, 480.0, 15.0, false, true) + 22.0;
    // GTK's Reduce motion: Expressive motion's other side, in step with it.
    let reduce = unsafe {
        NSButton::checkboxWithTitle_target_action(&NSString::from_str(&crate::i18n::tr("Reduce motion")), Some(target), Some(objc2::sel!(reduceMotion:)), mtm)
    };
    reduce.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    reduce.setFrame(NSRect::new(NSPoint::new(22.0, y), NSSize::new(540.0, 30.0)));
    reduce.setState(isize::from(!crate::theme::expressive()));
    as_switch(&reduce);
    crate::theme::watch_motion(&reduce, true);
    page.addSubview(&reduce);
    y += 34.0;
    y += text(mtm, &page, "Turns off springs, slides and fades. Also follows your desktop’s animation setting.", 24.0, y, 480.0, 15.0, false, true) + 22.0;
    y += text(mtm, &page, "Every control is reachable with the keyboard, and VoiceOver reads the page, its cells and figures. With Reduce motion on, Reze's animations change at once.", 24.0, y, 540.0, 15.0, false, false) + 14.0;
    button(mtm, &page, "Open Accessibility settings", target, objc2::sel!(openAccessibility:), y);
    page
}

fn cache_dir() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join("Library/Caches/Reze"))
}

fn size_of(path: &std::path::Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::read_dir(path).map_or(0, |entries| entries.flatten().map(|entry| size_of(&entry.path())).sum()),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    }
}

fn cache_bytes() -> u64 {
    cache_dir().map_or(0, |dir| size_of(&dir))
}

/// GTK's size: bytes as "0 B", larger in KB, MB or GB with one decimal.
fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let (mut value, mut unit) = (bytes as f64, 0);
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    let name = crate::i18n::tr(UNITS[unit]);
    if unit == 0 { format!("{bytes} {name}") } else { format!("{value:.1} {name}") }
}

fn cache_line(bytes: u64) -> String {
    crate::i18n::tr("Cached previews and thumbnails: {size}").replace("{size}", &format_bytes(bytes))
}

/// Clear cache is greyed with nothing to clear, as GTK's.
fn set_clearable(button: &NSButton, bytes: u64) {
    button.setEnabled(bytes > 0);
    button.setAlphaValue(if bytes > 0 { 1.0 } else { 0.45 });
}

fn storage_page(mtm: MainThreadMarker, target: &Closer) -> Retained<NSView> {
    let page = flipped_page(mtm, 170.0);
    let mut y = 16.0;
    let bytes = cache_bytes();
    let label = NSTextField::labelWithString(&NSString::from_str(&cache_line(bytes)), mtm);
    label.setFont(Some(&NSFont::boldSystemFontOfSize(15.0)));
    label.setFrame(NSRect::new(NSPoint::new(24.0, y), NSSize::new(520.0, 22.0)));
    page.addSubview(&label);
    STORAGE_LABEL.with(|slot| *slot.borrow_mut() = Some(label));
    y += 28.0;
    y += text(mtm, &page, "YouTube thumbnails and rendered pictures are kept to open notes faster. Clearing them is safe: they come back when needed.", 24.0, y, 540.0, 15.0, false, true) + 14.0;
    let clear = button(mtm, &page, "Clear cache", target, objc2::sel!(clearCache:), y);
    set_clearable(&clear, bytes);
    page
}

/// The stock controls in `view` in the palette: switches drawn as GTK's,
/// buttons and sliders tinted with the accent.
/// Radios read the palette as they draw.
fn redraw_radios(view: &NSView) {
    for child in view.subviews().iter() {
        if child.downcast_ref::<crate::segments::Radio>().is_some() {
            child.setNeedsDisplay(true);
        }
        redraw_radios(&child);
    }
}

/// Marks a push button as its page's main action, filled with the accent
/// (GTK's suggested-action) rather than tonal; `false` turns it back.
pub(crate) fn set_primary(button: &NSButton, primary: bool) {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    let id = if primary { PRIMARY } else { "" };
    button.setIdentifier(Some(&objc2_foundation::NSString::from_str(id)));
    if let Some(ink) = INK.with(|ink| ink.borrow().clone()) {
        if primary {
            pill(button, &ink.0, &ink.1);
        } else {
            pill(button, &ink.2, &ink.0);
        }
    }
}

/// Paint `button` again after its title or enabled state changed.
pub(crate) fn restyle(button: &NSButton) {
    set_primary(button, is_primary(button));
}

/// GTK's pill button on a native NSButton (it keeps its behaviour and
/// accessibility): borderless, a fully rounded fill and a 15 px semibold
/// title in `ink`. Our bezel tint is ignored by AppKit outside key windows,
/// so the fill is the button's own layer. A disabled pill fades.
pub(crate) fn pill(button: &NSButton, fill: &NSColor, ink: &NSColor) {
    use objc2_app_kit::{NSFontAttributeName, NSForegroundColorAttributeName};
    button.setBordered(false);
    button.setWantsLayer(true);
    let height = button.frame().size.height.max(28.0);
    if let Some(layer) = button.layer() {
        let colour: *const std::ffi::c_void = unsafe { msg_send![fill, CGColor] };
        let _: () = unsafe { msg_send![&*layer, setBackgroundColor: colour] };
        let _: () = unsafe { msg_send![&*layer, setCornerRadius: height / 2.0] };
    }
    let font = crate::chrome::ui_font(15.0, 600.0);
    let attributes: Retained<objc2_foundation::NSDictionary<NSString, objc2::runtime::AnyObject>> = unsafe {
        objc2_foundation::NSDictionary::from_slices(
            &[NSFontAttributeName, NSForegroundColorAttributeName],
            &[&*font as &objc2::runtime::AnyObject, ink as &objc2::runtime::AnyObject],
        )
    };
    let title = unsafe { objc2_foundation::NSAttributedString::new_with_attributes(&button.title(), &attributes) };
    button.setAttributedTitle(&title);
    // The pill's title is heavier and grows with Interface text size: the
    // button grows with it rather than cutting the words off.
    let wanted = objc2_app_kit::NSAttributedStringNSStringDrawing::size(&*title);
    let mut frame = button.frame();
    let (width, tall) = ((wanted.width + 28.0).ceil(), (wanted.height + 10.0).ceil());
    if frame.size.width < width || frame.size.height < tall {
        frame.size.width = frame.size.width.max(width);
        frame.size.height = frame.size.height.max(tall);
        button.setFrame(frame);
        if let Some(layer) = button.layer() {
            let _: () = unsafe { msg_send![&*layer, setCornerRadius: frame.size.height / 2.0] };
        }
    }
    // Faded when it can't act: disabled, or marked unavailable to VoiceOver
    // (a pill kept enabled so its title stays legible).
    let usable = button.isEnabled() && objc2_app_kit::NSAccessibility::isAccessibilityEnabled(button);
    button.setAlphaValue(if usable { 1.0 } else { 0.5 });
}

const PRIMARY: &str = "reze.primary";

/// A push button (or one already made a pill), not a checkbox or radio:
/// recent macOS gives new buttons the Automatic bezel rather than Push.
fn is_push(button: &NSButton) -> bool {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    if button.downcast_ref::<objc2_app_kit::NSPopUpButton>().is_some() {
        return false;
    }
    // Checkboxes and radios show their state; push buttons don't.
    if let Some(cell) = button.cell() {
        let shows: usize = unsafe { msg_send![&*cell, showsStateBy] };
        if shows != 0 {
            return false;
        }
    }
    let style = button.bezelStyle().0;
    style == 0 || style == objc2_app_kit::NSBezelStyle::Push.0 || (!button.isBordered() && button.identifier().is_some())
}

const SWITCH: &str = "reze.switch";
const WELL: &str = "reze.well";

/// Marks a checkbox to be drawn as GTK's switch row.
pub(crate) fn as_switch(button: &NSButton) {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    button.setIdentifier(Some(&objc2_foundation::NSString::from_str(SWITCH)));
}

fn is_switch(button: &NSButton) -> bool {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    button.identifier().is_some_and(|id| id.to_string() == SWITCH)
}

fn is_well(view: &NSView) -> bool {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    view.identifier().is_some_and(|id| id.to_string() == WELL)
}

/// The checkbox's title as a label, and GTK's switch at the row's end.
fn switch_row(button: &NSButton) {
    let mtm = MainThreadMarker::from(button);
    let Some(parent) = (unsafe { button.superview() }) else { return };
    let frame = button.frame();
    let title = NSTextField::labelWithString(&button.title(), mtm);
    // Grown by Interface text size, as the rest of the interface.
    let scale = crate::theme::interface_scale();
    title.setFont(button.font().map(|font| NSFont::fontWithDescriptor_size(&font.fontDescriptor(), (font.pointSize() * scale).round()).unwrap_or(font)).as_deref());
    // Centred on the switch, whatever the row's height.
    let height = title.fittingSize().height.ceil();
    let y = frame.origin.y + ((frame.size.height - height) / 2.0).max(0.0);
    title.setFrame(NSRect::new(NSPoint::new(frame.origin.x, y), NSSize::new((frame.size.width - 64.0).max(40.0), height)));
    title.setAccessibilityElement(false);
    parent.addSubview(&title);
    if let Some(toggle) = crate::segments::Toggle::over(button) {
        TOGGLES.with(|toggles| toggles.borrow_mut().push(toggle));
    }
}

/// GTK's entry: a borderless field in a rounded, lightly filled well
/// with room around the text.
fn color_well(well: &NSView, ink: &crate::style::Ink) {
    if let Some(layer) = well.layer() {
        let fill = ink.text.colorWithAlphaComponent(0.07);
        let colour: *const std::ffi::c_void = unsafe { msg_send![&*fill, CGColor] };
        let _: () = unsafe { msg_send![&*layer, setBackgroundColor: colour] };
    }
}

fn well(field: &NSTextField) -> Option<Retained<NSView>> {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    let mtm = MainThreadMarker::from(field);
    let parent = unsafe { field.superview() }?;
    let frame = field.frame();
    field.setBezeled(false);
    field.setBordered(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(objc2_app_kit::NSFocusRingType::None);
    if field.font().is_none_or(|font| font.pointSize() < 15.0) {
        field.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    }
    let line = 20.0;
    field.setFrame(NSRect::new(NSPoint::new(frame.origin.x + 12.0, frame.origin.y + (frame.size.height - line) / 2.0), NSSize::new((frame.size.width - 24.0).max(40.0), line)));
    let well = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(frame.origin.x, frame.origin.y + (frame.size.height - 36.0) / 2.0), NSSize::new(frame.size.width, 36.0)));
    well.setWantsLayer(true);
    well.setIdentifier(Some(&objc2_foundation::NSString::from_str(WELL)));
    if let Some(layer) = well.layer() {
        let _: () = unsafe { msg_send![&*layer, setCornerRadius: 12.0_f64] };
    }
    parent.addSubview_positioned_relativeTo(&well, objc2_app_kit::NSWindowOrderingMode::Below, Some(field));
    Some(well)
}

fn is_primary(button: &NSButton) -> bool {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    button.identifier().is_some_and(|id| id.to_string() == PRIMARY)
}

thread_local! {
    /// The panel's accent, on-accent and tonal colours, for set_primary.
    static INK: RefCell<Option<(Retained<NSColor>, Retained<NSColor>, Retained<NSColor>)>> = const { RefCell::new(None) };
}

/// The panel's accent and on-accent colours, once Settings has been themed
/// (the AI agents guide's step numbers).
pub(crate) fn accent_pair() -> Option<(Retained<NSColor>, Retained<NSColor>)> {
    INK.with(|slot| slot.borrow().as_ref().map(|(accent, on_accent, _)| (accent.clone(), on_accent.clone())))
}

/// Redraw the drawn dropdowns: a pop-up chosen from code (Settings showing
/// the saved choices) does not tell the dropdown over it.
pub(crate) fn refresh_dropdowns() {
    DROPDOWNS.with(|dropdowns| {
        dropdowns.borrow_mut().retain(|drawn| drawn.window().is_some());
        for drawn in dropdowns.borrow().iter() {
            drawn.setNeedsDisplay(true);
        }
    });
}

/// GTK's controls in place of AppKit's in any view (a dialog's accessory).
pub(crate) fn theme(view: &NSView, ink: &crate::style::Ink) {
    theme_controls(view, ink);
}

fn theme_controls(view: &NSView, ink: &crate::style::Ink) {
    INK.with(|slot| *slot.borrow_mut() = Some((ink.accent.clone(), ink.on_accent.clone(), ink.tonal.clone())));
    for child in view.subviews().iter() {
        if let Some(switch) = child.downcast_ref::<objc2_app_kit::NSSwitch>() {
            if !switch.isHidden() {
                if let Some(toggle) = crate::segments::Toggle::over(switch) {
                    TOGGLES.with(|toggles| toggles.borrow_mut().push(toggle));
                }
            }
        } else if let Some(slider) = child.downcast_ref::<objc2_app_kit::NSSlider>() {
            if !slider.isHidden() {
                if let Some(drawn) = crate::segments::Slider::over(slider) {
                    // Made during this pass, so it isn't visited: colour it now.
                    drawn.set_color(&ink.accent);
                    SLIDERS.with(|sliders| sliders.borrow_mut().push(drawn));
                }
            }
        } else if let Some(drawn) = child.downcast_ref::<crate::segments::Slider>() {
            drawn.set_color(&ink.accent);
        } else if let Some(button) = child.downcast_ref::<NSButton>().filter(|button| is_switch(button) && !button.isHidden()) {
            // A Settings checkbox becomes GTK's row: title left, switch right.
            switch_row(button);
            TOGGLES.with(|toggles| {
                if let Some(toggle) = toggles.borrow().last() {
                    toggle.set_colors(&ink.accent, &ink.on_accent, &ink.muted);
                }
            });
        } else if let Some(drawn) = child.downcast_ref::<crate::segments::Dropdown>() {
            drawn.set_colors(&ink.tonal, &ink.text);
        } else if let Some(popup) = child.downcast_ref::<objc2_app_kit::NSPopUpButton>().filter(|popup| !popup.isHidden() && !popup.pullsDown()) {
            // GTK's dropdown, drawn, opening Reze's popover menu.
            if let Some(drawn) = crate::segments::Dropdown::over(popup) {
                // Made during this pass, so it isn't visited: colour it now.
                drawn.set_colors(&ink.tonal, &ink.text);
                DROPDOWNS.with(|dropdowns| dropdowns.borrow_mut().push(drawn));
            }
        } else if let Some(popup) = child.downcast_ref::<objc2_app_kit::NSPopUpButton>().filter(|popup| !popup.isHidden()) {
            // A pull-down keeps AppKit's control, as a borderless tonal pill, 15 pt.
            if popup.font().is_some_and(|font| font.pointSize() < 15.0) {
                popup.setFont(Some(&NSFont::systemFontOfSize(15.0)));
            }
            let mut frame = popup.frame();
            if frame.size.height < 32.0 {
                frame.origin.y -= (32.0 - frame.size.height) / 2.0;
                frame.size.height = 32.0;
                popup.setFrame(frame);
            }
            popup.setBordered(false);
            popup.setWantsLayer(true);
            if let Some(layer) = popup.layer() {
                let colour: *const std::ffi::c_void = unsafe { msg_send![&*ink.tonal, CGColor] };
                let _: () = unsafe { msg_send![&*layer, setBackgroundColor: colour] };
                let _: () = unsafe { msg_send![&*layer, setCornerRadius: 12.0_f64] };
            }
        } else if let Some(field) = child.downcast_ref::<NSTextField>().filter(|field| field.isEditable() && field.isBezeled()) {
            if let Some(made) = well(field) {
                color_well(&made, ink);
            }
        } else if is_well(&child) {
            color_well(&child, ink);
        } else if let Some(button) = child.downcast_ref::<NSButton>().filter(|button| is_push(button)) {
            // Push buttons only: a checkbox or radio keeps its own look.
            // A page's main action (GTK's suggested-action) is filled.
            if is_primary(button) {
                pill(button, &ink.accent, &ink.on_accent);
            } else {
                pill(button, &ink.tonal, &ink.accent);
            }
        }
        theme_controls(&child, ink);
    }
}

/// Every view under `view` redraws (a setting every control draws).
fn redraw_all(view: &NSView) {
    view.setNeedsDisplay(true);
    for child in view.subviews().iter() {
        redraw_all(&child);
    }
}
