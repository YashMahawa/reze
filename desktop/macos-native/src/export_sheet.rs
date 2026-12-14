//! GTK's Export sheet: PDF, Portable, Markdown and ZIP as one segmented
//! group, a line on what each makes, and under PDF its page, text and
//! extras options. The sheet grows and shrinks with the chosen format.

use std::cell::{Cell, OnceCell};

use objc2::rc::{Retained, Weak};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSButton, NSColor, NSPopUpButton, NSTextField, NSView};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};

use crate::i18n::tr;
use crate::pdf_sheet::{Kind, Sliders};

const ROW: f64 = 44.0;

/// The sheet's width and its label column, wider with Interface text size.
fn width() -> f64 {
    440.0 + (crate::theme::interface_scale() - 1.0) * 320.0
}

fn label_width() -> f64 {
    (150.0 * crate::theme::interface_scale()).round()
}

/// Each format: its pill, what it makes, and the sheet's button.
pub const TABS: [(&str, &str, &str); 4] = [
    ("PDF", "A print-ready PDF with vector maths and diagrams.", "Export PDF…"),
    ("Portable", "Editable Markdown and its images in one .reze file.", "Export Reze…"),
    ("Markdown", "Editable Markdown with an accompanying assets folder.", "Export Markdown…"),
    ("ZIP", "Markdown, images and SVG diagrams in one archive.", "Export ZIP…"),
];

/// Document fonts the PDF engine finds on every Mac, Manrope first.
const FONTS: [&str; 10] = [
    "Manrope",
    "Libertinus Serif",
    "New Computer Modern",
    "Charter",
    "Georgia",
    "Palatino",
    "Avenir Next",
    "Helvetica Neue",
    "Iowan Old Style",
    "Menlo",
];

pub struct SheetIvars {
    chosen: Cell<usize>,
    root: OnceCell<Retained<NSView>>,
    detail: OnceCell<Retained<NSTextField>>,
    pdf: OnceCell<Retained<NSView>>,
    pdf_height: Cell<f64>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = SheetIvars]
    struct Sheet;

    impl Sheet {
        #[unsafe(method(formatChosen:))]
        fn format_chosen(&self, sender: &NSPopUpButton) {
            self.show(sender.indexOfSelectedItem().clamp(0, 3) as usize);
        }
    }
);

pub struct RootIvars {
    sheet: Weak<Sheet>,
}

define_class!(
    /// The sheet's top-down holder; once in the dialog it titles the button.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RootIvars]
    struct Root;

    impl Root {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn moved_to_window(&self) {
            if let Some(sheet) = self.ivars().sheet.load() {
                if self.window().is_some() {
                    sheet.retitle();
                }
            }
        }
    }
);

impl Sheet {
    fn height(&self, index: usize) -> f64 {
        let detail = self.ivars().detail.get().map_or(44.0, |detail| detail.frame().size.height);
        let top = crate::segments::Segments::HEIGHT + 14.0 + detail;
        if index == 0 {
            top + 16.0 + self.ivars().pdf_height.get()
        } else {
            top
        }
    }

    fn retitle(&self) {
        let Some(root) = self.ivars().root.get() else { return };
        let Some(content) = root.window().and_then(|window| window.contentView()) else { return };
        if let Some(button) = crate::repair_sheet::primary(&content) {
            crate::repair_sheet::retitle(&button, &tr(TABS[self.ivars().chosen.get()].2));
        }
    }

    fn show(&self, index: usize) {
        let ivars = self.ivars();
        ivars.chosen.set(index);
        if let Some(detail) = ivars.detail.get() {
            detail.setStringValue(&NSString::from_str(&tr(TABS[index].1)));
        }
        if let Some(pdf) = ivars.pdf.get() {
            pdf.setHidden(index != 0);
        }
        let Some(root) = ivars.root.get() else { return };
        let height = self.height(index);
        let delta = height - root.frame().size.height;
        match root.window() {
            // The dialog grows about its middle; the holder follows it.
            Some(window) if delta.abs() > 0.5 => {
                let mut frame = window.frame();
                frame.size.height += delta;
                frame.origin.y -= delta / 2.0;
                window.setFrame_display_animate(frame, true, crate::theme::expressive());
            }
            Some(_) => {}
            None => root.setFrameSize(NSSize::new(width(), height)),
        }
        self.retitle();
    }
}

fn label(mtm: MainThreadMarker, parent: &NSView, text: &str, y: f64, color: &NSColor) {
    let field = NSTextField::labelWithString(&NSString::from_str(&tr(text)), mtm);
    field.setFont(Some(&crate::chrome::ui_font(15.0, 500.0)));
    field.setTextColor(Some(color));
    let height = field.fittingSize().height.ceil();
    field.setFrame(NSRect::new(NSPoint::new(0.0, y + (ROW - height) / 2.0), NSSize::new(label_width() - 8.0, height)));
    parent.addSubview(&field);
}

fn control(y: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(label_width(), y + (ROW - height) / 2.0), NSSize::new(width() - label_width(), height))
}

fn switch(mtm: MainThreadMarker, parent: &NSView, title: &str, on: bool, y: f64) -> Retained<NSButton> {
    let button = unsafe { NSButton::checkboxWithTitle_target_action(&NSString::from_str(&tr(title)), None, None, mtm) };
    // as_switch grows its title with Interface text size.
    button.setFont(Some(&crate::chrome::manrope(15.0, 500.0)));
    button.setFrame(NSRect::new(NSPoint::new(0.0, y + 6.0), NSSize::new(width(), 32.0)));
    button.setState(if on { 1 } else { 0 });
    parent.addSubview(&button);
    crate::settings_panel::as_switch(&button);
    button
}

/// The app's accent for the light Material PDF theme, as GTK's: a pale
/// (dark theme) accent is deepened so the paper stays a light page.
fn pdf_accent(color: &NSColor) -> String {
    let srgb = objc2_app_kit::NSColorSpace::sRGBColorSpace();
    let color = color.colorUsingColorSpace(&srgb).unwrap_or_else(|| objc2::Message::retain(color));
    let (r, g, b) = (color.redComponent(), color.greenComponent(), color.blueComponent());
    let lightness = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let scale = if lightness > 0.45 { 0.45 / lightness } else { 1.0 };
    let byte = |value: f64| ((value * scale).clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

/// Ask for a format, starting on `start`: the chosen tab, and the PDF
/// options when it is PDF. None when cancelled.
pub fn choose(saved: &serde_json::Value, ink: &crate::style::Ink, start: usize) -> Option<(usize, Option<serde_json::Value>)> {
    let mtm = MainThreadMarker::new().expect("the export sheet runs on the main thread");
    let number = |key: &str, default: f64| saved[key].as_f64().unwrap_or(default);
    let sheet: Retained<Sheet> = {
        let this = Sheet::alloc(mtm).set_ivars(SheetIvars {
            chosen: Cell::new(start.min(3)),
            root: OnceCell::new(),
            detail: OnceCell::new(),
            pdf: OnceCell::new(),
            pdf_height: Cell::new(0.0),
        });
        unsafe { msg_send![super(this), init] }
    };
    let root: Retained<Root> = {
        let this = Root::alloc(mtm).set_ivars(RootIvars { sheet: Weak::from_retained(&sheet) });
        unsafe { msg_send![super(this), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width(), 100.0))] }
    };
    let root: Retained<NSView> = Retained::into_super(root);
    // Grow with the dialog: its top follows the title, its bottom the buttons.
    root.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);

    // The format group, as GTK's connected buttons.
    let popup = NSPopUpButton::new(mtm);
    for (name, _, _) in TABS {
        popup.addItemWithTitle(&NSString::from_str(&tr(name)));
    }
    unsafe {
        popup.setTarget(Some(&sheet));
        popup.setAction(Some(sel!(formatChosen:)));
    }
    popup.selectItemAtIndex(start.min(3) as isize);
    let formats = crate::segments::Segments::with_labels(mtm, NSPoint::new(0.0, 0.0), &popup, &sheet, TABS.iter().map(|tab| tab.0).collect(), "Format");
    formats.stretch(width());
    formats.set_chosen(start.min(3));
    formats.set_colors(&ink.accent, &ink.on_accent, &ink.tonal, &ink.on_tonal);
    root.addSubview(&formats);

    let longest = TABS.iter().map(|tab| tr(tab.1)).max_by_key(|text| text.len()).unwrap_or_default();
    let detail = NSTextField::wrappingLabelWithString(&NSString::from_str(&longest), mtm);
    detail.setFont(Some(&crate::chrome::ui_font(15.0, 400.0)));
    detail.setTextColor(Some(&ink.muted));
    detail.setPreferredMaxLayoutWidth(width());
    let detail_height = detail.fittingSize().height.ceil();
    let top = crate::segments::Segments::HEIGHT + 14.0;
    detail.setFrame(NSRect::new(NSPoint::new(0.0, top), NSSize::new(width(), detail_height)));
    root.addSubview(&detail);

    // PDF: page size, font, the sliders, page numbers and the Material page.
    let pdf = crate::settings_panel::flipped_page(mtm, ROW * 8.0);
    pdf.setFrame(NSRect::new(NSPoint::new(0.0, top + detail_height + 16.0), NSSize::new(width(), ROW * 8.0)));
    root.addSubview(&pdf);
    let paper = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), control(0.0, 32.0), false);
    paper.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
    let current = saved["pageSize"].as_str().unwrap_or("a4");
    for (index, (code, name)) in crate::export::SIZES.iter().enumerate() {
        paper.addItemWithTitle(&NSString::from_str(name));
        if *code == current {
            paper.selectItemAtIndex(index as isize);
        }
    }
    label(mtm, &pdf, "Page size", 0.0, &ink.text);
    pdf.addSubview(&paper);
    let font = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), control(ROW, 32.0), false);
    font.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(15.0)));
    let family = saved["fontFamily"].as_str().unwrap_or("Manrope").to_owned();
    let mut fonts: Vec<String> = FONTS.iter().map(|name| (*name).to_owned()).collect();
    if !fonts.contains(&family) {
        fonts.push(family.clone());
    }
    for (index, name) in fonts.iter().enumerate() {
        font.addItemWithTitle(&NSString::from_str(name));
        if *name == family {
            font.selectItemAtIndex(index as isize);
        }
    }
    label(mtm, &pdf, "Document font", ROW, &ink.text);
    pdf.addSubview(&font);
    let sliders = Sliders::new(mtm);
    for (row, (title, kind, value)) in [
        ("Margins", Kind::Margin, number("margin", 14.0)),
        ("Text size", Kind::Size, number("fontSize", 10.5)),
        ("Line spacing", Kind::Spacing, number("lineHeight", 1.5)),
        ("Paragraph spacing", Kind::Paragraph, number("paragraphSpacing", 0.65)),
    ]
    .into_iter()
    .enumerate()
    {
        let y = ROW * (row as f64 + 2.0);
        label(mtm, &pdf, title, y, &ink.text);
        sliders.add(&pdf, control(y, 30.0), kind, value, ink, title);
    }
    let numbers = switch(mtm, &pdf, "Page numbers", saved["pageNumbers"].as_bool().unwrap_or(true), ROW * 6.0);
    let themed = switch(mtm, &pdf, "Light Material theme", saved["themed"].as_bool().unwrap_or(false), ROW * 7.0);
    crate::settings_panel::theme(&root, ink);

    let _ = sheet.ivars().root.set(root.clone());
    let _ = sheet.ivars().detail.set(detail);
    let _ = sheet.ivars().pdf.set(pdf);
    sheet.ivars().pdf_height.set(ROW * 8.0);
    sheet.show(start.min(3));

    // The longest button title sizes the pill; the chosen one replaces it.
    let longest_button = TABS.iter().map(|tab| tab.2).max_by_key(|title| tr(title).len()).unwrap_or("Export");
    let answer = crate::dialog::ask("Export note", None, Some(&root), &[longest_button, "Cancel"], 1);
    drop(formats);
    if answer != 0 {
        return None;
    }
    let chosen = sheet.ivars().chosen.get();
    if chosen != 0 {
        return Some((chosen, None));
    }
    let index = paper.indexOfSelectedItem().clamp(0, crate::export::SIZES.len() as isize - 1) as usize;
    let family = fonts.get(font.indexOfSelectedItem().max(0) as usize).cloned().unwrap_or_else(|| "Manrope".into());
    Some((
        0,
        Some(serde_json::json!({
            "pageSize": crate::export::SIZES[index].0,
            "fontFamily": family,
            "margin": sliders.value(0).unwrap_or(14.0),
            "fontSize": sliders.value(1).unwrap_or(10.5),
            "lineHeight": sliders.value(2).unwrap_or(1.5),
            "paragraphSpacing": sliders.value(3).unwrap_or(0.65),
            "pageNumbers": numbers.state() == 1,
            "themed": themed.state() == 1,
            "themeAccent": pdf_accent(&ink.accent),
        })),
    ))
}
