//! The Settings window: the theme (System, Light, Dark, Pure black) and the
//! theme colour (the accents, palettes and Lazy Sunday), as the GTK app's
//! Appearance section offers them, and GTK's Reading choices: the reading
//! font and the reading width. Choices are saved with `crate::theme`.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSAccessibility as _;
use objc2_app_kit::{NSBackingStoreType, NSButton, NSControlStateValueOff, NSControlStateValueOn, NSPopUpButton, NSSlider, NSTextField, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use serde_json::Value;

pub struct Settings {
    pub window: Retained<NSWindow>,
    pub scheme: Retained<NSPopUpButton>,
    /// GTK's Theme pills, choosing through `scheme` (hidden).
    pub segments: Retained<crate::segments::Segments>,
    /// GTK's Fullscreen theme pills, choosing through a hidden popup.
    pub fullscreen_segments: Retained<crate::segments::Segments>,
    fullscreen: Retained<NSPopUpButton>,
    /// The chosen theme colour; hidden, the swatches choose through it.
    pub accent: Retained<NSPopUpButton>,
    pub swatches: Retained<crate::swatches::Swatches>,
    /// Reading: the font, the width and its percentage.
    pub font: Retained<NSPopUpButton>,
    pub width: Retained<NSSlider>,
    pub width_label: Retained<NSTextField>,
    reading: Retained<Reading>,
    /// Reading › Show YouTube thumbnails.
    pub web_previews: Retained<NSButton>,
    pub web_images: Retained<NSButton>,
    /// Appearance › Expressive motion.
    pub motion: Retained<NSButton>,
    /// Appearance › Custom colour: a #RRGGBB seed for the whole palette.
    pub seed: Retained<NSTextField>,
}

pub struct ReadingState {
    changed: Box<dyn Fn()>,
    font: std::cell::OnceCell<Retained<NSPopUpButton>>,
    width: std::cell::OnceCell<Retained<NSSlider>>,
    label: std::cell::OnceCell<Retained<NSTextField>>,
    /// GTK's Text size and Vertical spacing, each a slider and its value.
    text: std::cell::OnceCell<(Retained<NSSlider>, Retained<NSTextField>)>,
    spacing: std::cell::OnceCell<(Retained<NSSlider>, Retained<NSTextField>)>,
}

define_class!(
    /// Saves the Reading choices as they are made.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RezeReadingSettings"]
    #[ivars = ReadingState]
    pub struct Reading;

    unsafe impl NSObjectProtocol for Reading {}

    impl Reading {
        #[unsafe(method(fontChosen:))]
        fn font_chosen(&self, sender: &NSPopUpButton) {
            // The first item is the default (Manrope).
            let name = if sender.indexOfSelectedItem() <= 0 { String::new() } else { sender.titleOfSelectedItem().map(|t| t.to_string()).unwrap_or_default() };
            let _ = crate::theme::save("readingFont", Value::String(name));
            (self.ivars().changed)();
        }

        #[unsafe(method(importFont:))]
        fn import_font(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let panel = objc2_app_kit::NSOpenPanel::openPanel(mtm);
            panel.setTitle(Some(&NSString::from_str(&crate::i18n::tr("Import font…"))));
            panel.setCanChooseDirectories(false);
            if panel.runModal() != objc2_app_kit::NSModalResponseOK {
                return;
            }
            let Some(path) = panel.URL().and_then(|url| url.path()) else { return };
            match crate::fonts::import(std::path::Path::new(&path.to_string())) {
                Ok(family) => {
                    if let Some(font) = self.ivars().font.get() {
                        let title = NSString::from_str(&family);
                        if font.itemWithTitle(&title).is_none() {
                            font.addItemWithTitle(&title);
                        }
                        font.selectItemWithTitle(&title);
                    }
                    crate::settings_panel::refresh_dropdowns();
                    let _ = crate::theme::save("readingFont", Value::String(family));
                    (self.ivars().changed)();
                }
                Err(error) => {
                    crate::dialog::tell("Import font…", Some(&error));
                }
            }
        }

        #[unsafe(method(textSizeChanged:))]
        fn text_size_changed(&self, sender: &NSSlider) {
            let percent = (sender.doubleValue() / 5.0).round() * 5.0;
            if let Some((_, label)) = self.ivars().text.get() {
                label.setStringValue(&NSString::from_str(&format!("{percent:.0}%")));
            }
            sender.setAccessibilityValueDescription(Some(&NSString::from_str(&format!("{percent:.0} percent"))));
            let _ = crate::theme::save("textSize", serde_json::json!(percent));
            (self.ivars().changed)();
        }

        #[unsafe(method(spacingChanged:))]
        fn spacing_changed(&self, sender: &NSSlider) {
            let line = (sender.doubleValue() / 0.05).round() * 0.05;
            if let Some((_, label)) = self.ivars().spacing.get() {
                label.setStringValue(&NSString::from_str(&format!("{line:.2}×")));
            }
            sender.setAccessibilityValueDescription(Some(&NSString::from_str(&format!("{line:.2}"))));
            let _ = crate::theme::save("lineHeight", serde_json::json!((line * 100.0).round() / 100.0));
            (self.ivars().changed)();
        }

        #[unsafe(method(widthChanged:))]
        fn width_changed(&self, sender: &NSSlider) {
            let percent = sender.doubleValue().round();
            if let Some(label) = self.ivars().label.get() {
                label.setStringValue(&NSString::from_str(&format!("{percent:.0}%")));
            }
            sender.setAccessibilityValueDescription(Some(&NSString::from_str(&format!("{percent:.0} percent"))));
            let _ = crate::theme::save("readingWidth", serde_json::json!(percent));
            (self.ivars().changed)();
        }
    }
);

/// The families offered: the default first, then the Mac's own, sorted.
fn families() -> Vec<String> {
    let mtm = MainThreadMarker::new().expect("main thread");
    let mut names: Vec<String> =
        objc2_app_kit::NSFontManager::sharedFontManager(mtm).availableFontFamilies().iter().map(|name| name.to_string()).filter(|name| !name.starts_with('.')).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

fn popup(
    mtm: MainThreadMarker,
    frame: NSRect,
    titles: &[&str],
    target: &AnyObject,
    action: Sel,
) -> Retained<NSPopUpButton> {
    let button = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), frame, false);
    button.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
    for title in titles {
        button.addItemWithTitle(&NSString::from_str(title));
    }
    unsafe {
        button.setTarget(Some(target));
        button.setAction(Some(action));
    }
    button
}

/// A row's label in the left column; a long translation (German's
/// Arbeitsbereich-Design) wraps onto two lines instead of being cut.
fn row_label(mtm: MainThreadMarker, title: &str, y: f64) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(&crate::i18n::tr(title)), mtm);
    label.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
    label.setPreferredMaxLayoutWidth(146.0);
    label.setFrame(NSRect::new(NSPoint::new(24.0, y + 3.0), NSSize::new(146.0, 20.0)));
    if label.fittingSize().height > 24.0 {
        label.setFrame(NSRect::new(NSPoint::new(24.0, y - 6.0), NSSize::new(146.0, 38.0)));
    }
    label
}

/// The General page's height before Writing is added above it, and the
/// top of its Reading part: `crate::settings_panel` splits it there.
pub const GENERAL_HEIGHT: f64 = READING_ROWS + 236.0 + 168.0 + 70.0 + 44.0 + 42.0 + WEB_ROW + BREAK_ROW + THEME_ROW + STACKED + MOTION_ROW;
/// GTK's theme rows put the title above a full-width group: their extra height.
const STACKED: f64 = 60.0;
/// GTK's Custom theme: import, the template and the guide, on two lines.
const THEME_ROW: f64 = 80.0;
/// Space below the thumbnail setting for web images and equations.
const WEB_ROW: f64 = 110.0;
const BREAK_ROW: f64 = 84.0;
/// GTK's Expressive motion row (a switch and its note) above Reading.
const MOTION_ROW: f64 = 70.0;
pub const READING_TOP: f64 = 230.0 + WEB_ROW + BREAK_ROW + READING_ROWS;
/// GTK's Text size and Vertical spacing rows in Reading.
const READING_ROWS: f64 = 80.0;

impl Settings {
    pub fn new(mtm: MainThreadMarker, target: &AnyObject, scheme_action: Sel, accent_action: Sel, reading_changed: impl Fn() + 'static) -> Self {
        let (width, height) = (crate::swatches::Swatches::width() + 48.0, GENERAL_HEIGHT);
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(260.0, 360.0), NSSize::new(width, height)),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(&crate::i18n::tr("Settings")));
        let content = window.contentView().expect("content view");

        let heading = NSTextField::labelWithString(&NSString::from_str(&crate::i18n::tr("Appearance")), mtm);
        heading.setFont(Some(&objc2_app_kit::NSFont::boldSystemFontOfSize(15.0)));
        heading.setFrame(NSRect::new(NSPoint::new(24.0, height - 44.0), NSSize::new(300.0, 22.0)));
        content.addSubview(&heading as &NSView);

        // GTK's rows: each title above its control, the groups full width.
        let rows: [(&str, f64); 3] = [("Workspace theme", height - 78.0), ("Fullscreen theme", height - 150.0), ("Theme colour", height - 222.0)];
        for (title, y) in rows {
            let label = row_label(mtm, title, y);
            label.setPreferredMaxLayoutWidth(width - 48.0);
            label.setFrameSize(NSSize::new(width - 48.0, label.frame().size.height));
            content.addSubview(&label as &NSView);
        }
        let names = |list: &[(&str, &'static str)]| list.iter().map(|(_, name)| *name).collect::<Vec<_>>();
        let scheme = popup(
            mtm,
            NSRect::new(NSPoint::new(176.0, height - 88.0), NSSize::new(240.0, 26.0)),
            &names(&crate::theme::SCHEMES),
            target,
            scheme_action,
        );
        let accent = popup(
            mtm,
            NSRect::new(NSPoint::new(176.0, height - 170.0), NSSize::new(240.0, 26.0)),
            &names(&crate::theme::ACCENTS),
            target,
            accent_action,
        );
        accent.setHidden(true);
        scheme.setHidden(true);
        scheme.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("Theme"))));
        let segments = crate::segments::Segments::new(mtm, NSPoint::new(24.0, height - 116.0), &scheme, target);
        segments.stretch(width - 48.0);
        content.addSubview(&segments as &NSView);
        // GTK's Fullscreen theme: the same pills, used while fullscreen.
        let fullscreen = popup(
            mtm,
            NSRect::new(NSPoint::new(176.0, height - 130.0), NSSize::new(240.0, 26.0)),
            &names(&crate::theme::SCHEMES),
            target,
            sel!(fullscreenChosen:),
        );
        fullscreen.setHidden(true);
        let fullscreen_segments = crate::segments::Segments::new(mtm, NSPoint::new(24.0, height - 188.0), &fullscreen, target);
        fullscreen_segments.stretch(width - 48.0);
        content.addSubview(&fullscreen_segments as &NSView);
        content.addSubview(&fullscreen as &NSView);
        content.addSubview(&scheme as &NSView);
        content.addSubview(&accent as &NSView);
        // GTK's row of swatches, with its caption under it.
        let caption = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        caption.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        caption.setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
        caption.setFrame(NSRect::new(NSPoint::new(24.0, height - 316.0), NSSize::new(width - 48.0, 20.0)));
        let swatches = crate::swatches::Swatches::new(mtm, NSPoint::new(23.0, height - 288.0), &accent, target, &caption);
        content.addSubview(&swatches as &NSView);
        content.addSubview(&caption as &NSView);
        // Windows' and GTK's custom colour: any #RRGGBB builds the palette.
        let custom = NSTextField::labelWithString(&NSString::from_str(&crate::i18n::tr("Custom colour")), mtm);
        custom.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        custom.setFrame(NSRect::new(NSPoint::new(24.0, height - 354.0), NSSize::new(140.0, 20.0)));
        content.addSubview(&custom as &NSView);
        let seed = NSTextField::textFieldWithString(&NSString::from_str(""), mtm);
        seed.setFont(Some(&objc2_app_kit::NSFont::monospacedSystemFontOfSize_weight(15.0, 0.0)));
        seed.setPlaceholderString(Some(&NSString::from_str("#RRGGBB")));
        seed.setFrame(NSRect::new(NSPoint::new(176.0, height - 358.0), NSSize::new(120.0, 26.0)));
        // GTK's Custom theme row: Import theme…, Export template… and the
        // authoring guide, flowing onto a second line as the language needs.
        let custom = NSTextField::labelWithString(&NSString::from_str(&crate::i18n::tr("Custom theme")), mtm);
        custom.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        custom.setFrame(NSRect::new(NSPoint::new(24.0, height - 395.0), NSSize::new(150.0, 20.0)));
        content.addSubview(&custom as &NSView);
        let (mut x, mut y) = (172.0, height - 401.0);
        for (title, action) in [("Import theme…", sel!(importTheme:)), ("Export template…", sel!(exportThemeTemplate:)), ("Authoring guide", sel!(exportThemeGuide:))] {
            let button = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(&crate::i18n::tr(title)), Some(target), Some(action), mtm) };
            button.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
            button.sizeToFit();
            if x > 172.0 && x + button.frame().size.width > width - 16.0 {
                (x, y) = (172.0, y - 34.0);
            }
            button.setFrameOrigin(NSPoint::new(x, y));
            x += button.frame().size.width + 6.0;
            content.addSubview(&button as &NSView);
        }
        seed.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("Custom colour, #RRGGBB"))));
        unsafe {
            seed.setTarget(Some(target));
            seed.setAction(Some(sel!(seedEntered:)));
        }
        content.addSubview(&seed as &NSView);

        // Reading, as GTK's: the font and the width (its note under it).
        let reading: Retained<Reading> = {
            let made = Reading::alloc(mtm).set_ivars(ReadingState {
                changed: Box::new(reading_changed),
                font: Default::default(),
                width: Default::default(),
                label: Default::default(),
                text: Default::default(),
                spacing: Default::default(),
            });
            unsafe { msg_send![super(made), init] }
        };
        let heading = NSTextField::labelWithString(&NSString::from_str(&crate::i18n::tr("Reading")), mtm);
        heading.setFont(Some(&objc2_app_kit::NSFont::boldSystemFontOfSize(15.0)));
        heading.setFrame(NSRect::new(NSPoint::new(24.0, 206.0), NSSize::new(300.0, 22.0)));
        content.addSubview(&heading as &NSView);
        for (title, y) in [("Reading font", 168.0), ("Reading width", 128.0)] {
            let label = row_label(mtm, title, y);
            content.addSubview(&label as &NSView);
        }
        let mut titles = vec!["Manrope (default)".to_owned()];
        titles.extend(families().into_iter().filter(|name| name != "Manrope"));
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        let reading_target: &AnyObject = &reading;
        let font = popup(mtm, NSRect::new(NSPoint::new(176.0, 166.0), NSSize::new(200.0, 26.0)), &titles, reading_target, sel!(fontChosen:));
        font.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("Reading font"))));
        content.addSubview(&font as &NSView);
        // GTK's Import font… beside the family (its default is the first item).
        let import = unsafe {
            NSButton::buttonWithTitle_target_action(&NSString::from_str(&crate::i18n::tr("Import font…")), Some(reading_target), Some(sel!(importFont:)), mtm)
        };
        import.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        import.sizeToFit();
        import.setFrameOrigin(NSPoint::new(384.0, 163.0));
        import.setToolTip(Some(&NSString::from_str(&crate::i18n::tr("TTF and OTF fonts stay private to the app and also appear in PDF export and sharing."))));
        content.addSubview(&import as &NSView);
        let range = crate::reading::WIDTH_RANGE;
        let slider = unsafe { NSSlider::sliderWithValue_minValue_maxValue_target_action(crate::reading::DEFAULT_WIDTH, range.0, range.1, Some(reading_target), Some(sel!(widthChanged:)), mtm) };
        slider.setFrame(NSRect::new(NSPoint::new(176.0, 128.0), NSSize::new(180.0, 24.0)));
        slider.setContinuous(true);
        slider.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr("Reading width"))));
        slider.setAccessibilityHelp(Some(&NSString::from_str(&crate::i18n::tr("The page's share of the window, 50 to 150 percent."))));
        content.addSubview(&slider as &NSView);
        let width_label = NSTextField::labelWithString(&NSString::from_str("90%"), mtm);
        width_label.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        width_label.setFrame(NSRect::new(NSPoint::new(366.0, 131.0), NSSize::new(60.0, 20.0)));
        content.addSubview(&width_label as &NSView);
        let note = NSTextField::labelWithString(&NSString::from_str(&crate::i18n::tr("Adapts to this window and fullscreen, without a fixed pixel limit.")), mtm);
        note.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        note.setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
        note.setFrame(NSRect::new(NSPoint::new(24.0, 94.0), NSSize::new(width - 48.0, 20.0)));
        content.addSubview(&note as &NSView);
        // Web previews.
        let web_previews = unsafe {
            NSButton::checkboxWithTitle_target_action(&NSString::from_str(&crate::i18n::tr("Show YouTube thumbnails")), Some(target), Some(sel!(webPreviewsChosen:)), mtm)
        };
        web_previews.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        web_previews.setFrame(NSRect::new(NSPoint::new(22.0, 56.0), NSSize::new(width - 44.0, 22.0)));
        web_previews.setAccessibilityHelp(Some(&NSString::from_str(&crate::i18n::tr("YouTube cards download their thumbnails from YouTube when shown."))));
        crate::settings_panel::as_switch(&web_previews);
        content.addSubview(&web_previews as &NSView);
        let previews_note = NSTextField::wrappingLabelWithString(
            &NSString::from_str(&crate::i18n::tr("YouTube cards download their thumbnails from YouTube when shown. Off, they show a placeholder and nothing is fetched.")),
            mtm,
        );
        previews_note.setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
        previews_note.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        previews_note.setFrame(NSRect::new(NSPoint::new(24.0, 12.0), NSSize::new(width - 112.0, 40.0)));
        content.addSubview(&previews_note as &NSView);
        // Room for GTK's Text size (under the font) and Vertical spacing
        // (under the width's note): everything above moves up.
        for view in content.subviews().iter() {
            let mut place = view.frame();
            if place.origin.y >= 230.0 {
                // Appearance, placed from the top: already in place.
                continue;
            } else if place.origin.y >= 160.0 {
                place.origin.y += READING_ROWS;
            } else if place.origin.y >= 90.0 {
                place.origin.y += READING_ROWS / 2.0;
            } else {
                continue;
            }
            view.setFrame(place);
        }
        let reading_slider = |title: &str, y: f64, range: (f64, f64), value: f64, action, shown: String, help: &str| {
            let label = row_label(mtm, title, y);
            content.addSubview(&label as &NSView);
            let slider = unsafe { NSSlider::sliderWithValue_minValue_maxValue_target_action(value, range.0, range.1, Some(reading_target), Some(action), mtm) };
            slider.setFrame(NSRect::new(NSPoint::new(176.0, y), NSSize::new(180.0, 24.0)));
            slider.setContinuous(true);
            slider.setAccessibilityLabel(Some(&NSString::from_str(&crate::i18n::tr(title))));
            slider.setAccessibilityHelp(Some(&NSString::from_str(&crate::i18n::tr(help))));
            content.addSubview(&slider as &NSView);
            let value_label = NSTextField::labelWithString(&NSString::from_str(&shown), mtm);
            value_label.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
            value_label.setFrame(NSRect::new(NSPoint::new(366.0, y + 3.0), NSSize::new(60.0, 20.0)));
            content.addSubview(&value_label as &NSView);
            (slider, value_label)
        };
        let text_row = reading_slider("Text size", 208.0, crate::reading::TEXT_RANGE, 100.0, sel!(textSizeChanged:), "100%".into(), "The note's text, 50 to 200 percent.");
        let spacing_row = reading_slider("Vertical spacing", 96.0, crate::reading::LINE_RANGE, crate::reading::DEFAULT_LINE, sel!(spacingChanged:), "1.65×".into(), "Space between lines, 1.15 to 2.2.");
        let _ = reading.ivars().text.set(text_row);
        let _ = reading.ivars().spacing.set(spacing_row);
        // Move the existing Reading rows up together.
        for view in content.subviews().iter() {
            let mut place = view.frame();
            if place.origin.y < 230.0 + READING_ROWS {
                place.origin.y += WEB_ROW + BREAK_ROW;
                view.setFrame(place);
            }
        }
        let web_images = unsafe {
            NSButton::checkboxWithTitle_target_action(&NSString::from_str(&crate::i18n::tr("Show web images")), Some(target), Some(sel!(webImagesChosen:)), mtm)
        };
        let help = NSString::from_str(&crate::i18n::tr("Pictures linked from the web are downloaded when shown and cached on this computer. Off, they show their description and nothing is fetched."));
        web_images.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        web_images.setFrame(NSRect::new(NSPoint::new(22.0, BREAK_ROW + 82.0), NSSize::new(width - 44.0, 22.0)));
        web_images.setAccessibilityHelp(Some(&help));
        crate::settings_panel::as_switch(&web_images);
        content.addSubview(&web_images as &NSView);
        let description = NSTextField::wrappingLabelWithString(&help, mtm);
        description.setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
        description.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        description.setFrame(NSRect::new(NSPoint::new(24.0, BREAK_ROW), NSSize::new(width - 112.0, 78.0)));
        content.addSubview(&description as &NSView);
        let breaks = unsafe {
            NSButton::checkboxWithTitle_target_action(&NSString::from_str(&crate::i18n::tr("Break long equations onto lines")), Some(target), Some(sel!(breakEquationsChosen:)), mtm)
        };
        breaks.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        breaks.setFrame(NSRect::new(NSPoint::new(22.0, 56.0), NSSize::new(width - 44.0, 22.0)));
        breaks.setState(if crate::pictures::breaks_equations() { NSControlStateValueOn } else { NSControlStateValueOff });
        crate::settings_panel::as_switch(&breaks);
        content.addSubview(&breaks as &NSView);
        let breaks_note = NSTextField::wrappingLabelWithString(
            &NSString::from_str(&crate::i18n::tr("Off: an equation wider than the page scrolls sideways. On: it is broken onto lines that fit.")),
            mtm,
        );
        breaks_note.setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
        breaks_note.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        breaks_note.setFrame(NSRect::new(NSPoint::new(24.0, 12.0), NSSize::new(width - 112.0, 40.0)));
        content.addSubview(&breaks_note as &NSView);
        let _ = reading.ivars().font.set(font.clone());
        let _ = reading.ivars().width.set(slider.clone());
        let _ = reading.ivars().label.set(width_label.clone());
        // GTK's Expressive motion, the last Appearance row (above Reading).
        let motion = unsafe {
            NSButton::checkboxWithTitle_target_action(&NSString::from_str(&crate::i18n::tr("Expressive motion")), Some(target), Some(sel!(motionChosen:)), mtm)
        };
        let motion_help = NSString::from_str(&crate::i18n::tr("Springy transitions. Off when the desktop turns animations off."));
        motion.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        motion.setFrame(NSRect::new(NSPoint::new(22.0, READING_TOP + 38.0), NSSize::new(width - 44.0, 22.0)));
        motion.setAccessibilityHelp(Some(&motion_help));
        crate::settings_panel::as_switch(&motion);
        crate::theme::watch_motion(&motion, false);
        content.addSubview(&motion as &NSView);
        let motion_note = NSTextField::wrappingLabelWithString(&motion_help, mtm);
        motion_note.setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
        motion_note.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
        motion_note.setFrame(NSRect::new(NSPoint::new(24.0, READING_TOP + 12.0), NSSize::new(width - 112.0, 22.0)));
        content.addSubview(&motion_note as &NSView);
        // Filed under Appearance whatever its height on the General page.
        motion.setTag(crate::settings_panel::APPEARANCE_TAIL);
        motion_note.setTag(crate::settings_panel::APPEARANCE_TAIL);
        crate::settings_writing::append(&window, mtm, target);
        // Tab and Shift+Tab walk every control, the swatches included.
        window.setAutorecalculatesKeyViewLoop(true);
        Self { window, scheme, segments, fullscreen_segments, fullscreen, accent, swatches, font, width: slider, width_label, reading, web_previews, web_images, motion, seed }
    }

    /// Show the saved choices.
    pub fn show(&self, value: &Value, scheme_shown: &str) {
        let chosen = crate::theme::chosen_scheme(value);
        let scheme = crate::theme::SCHEMES.iter().position(|(id, _)| *id == chosen).unwrap_or(0);
        self.scheme.selectItemAtIndex(scheme as isize);
        self.segments.set_chosen(scheme);
        let shown = value["fullscreen"].as_str().unwrap_or("system");
        let full = crate::theme::SCHEMES.iter().position(|(id, _)| *id == shown).unwrap_or(0);
        self.fullscreen.selectItemAtIndex(full as isize);
        self.fullscreen_segments.set_chosen(full);
        let accent = value.get("accent").and_then(Value::as_str).unwrap_or("");
        self.seed.setStringValue(&NSString::from_str(if accent.starts_with('#') { accent } else { "" }));
        self.refresh(value, scheme_shown);
        let family = crate::reading::family(value);
        let index = family.and_then(|name| self.font.indexOfItemWithTitle(&NSString::from_str(&name)).try_into().ok().filter(|i: &isize| *i > 0)).unwrap_or(0);
        self.font.selectItemAtIndex(index);
        let percent = crate::reading::width(value);
        self.width.setDoubleValue(percent);
        self.width_label.setStringValue(&NSString::from_str(&format!("{percent:.0}%")));
        self.width.setAccessibilityValueDescription(Some(&NSString::from_str(&format!("{percent:.0} percent"))));
        if let Some((slider, label)) = self.reading.ivars().text.get() {
            let percent = crate::reading::text_percent_of(value);
            slider.setDoubleValue(percent);
            label.setStringValue(&NSString::from_str(&format!("{percent:.0}%")));
        }
        if let Some((slider, label)) = self.reading.ivars().spacing.get() {
            let line = crate::reading::line_height_of(value);
            slider.setDoubleValue(line);
            label.setStringValue(&NSString::from_str(&format!("{line:.2}×")));
        }
        let previews = if crate::youtube::web_previews() { NSControlStateValueOn } else { NSControlStateValueOff };
        self.web_previews.setState(previews);
        self.web_images.setState(if crate::web_images::enabled() { NSControlStateValueOn } else { NSControlStateValueOff });
        self.motion.setState(if value["motion"].as_bool().unwrap_or(true) { NSControlStateValueOn } else { NSControlStateValueOff });
        crate::settings_panel::refresh_dropdowns();
    }

    /// Mark the saved theme colour and draw the swatches for `scheme`.
    pub fn refresh(&self, value: &Value, scheme: &str) {
        let accent = crate::theme::accent(value);
        let index = crate::theme::ACCENTS.iter().position(|(id, _)| *id == accent);
        // A custom seed or theme from another Reze: nothing listed is chosen.
        self.accent.selectItemAtIndex(index.map_or(-1, |index| index as isize));
        self.swatches.set_scheme(scheme);
        self.swatches.set_chosen(index);
    }
}
