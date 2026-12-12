//! Split view: the reader follows the source as it scrolls, and the source
//! follows the reader while the pointer is over it. Positions map through
//! the rendered blocks' anchors (reader offset, source offset), linear
//! between the two blocks around the top of the leading pane, so a tall
//! picture or formula on one side never drags the other out of step. On by
//! default; Settings › Writing turns it off.
use crate::{DocumentWindow, Mode};
use gtk::{glib, prelude::*};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct State {
    /// Set while this module moves a pane, so that move is not echoed back.
    busy: Cell<bool>,
    /// The reader leads (the pointer is over it), else the source.
    reader_leads: Cell<bool>,
}

// Like the last reading mode, the most recently chosen split is shared
// by new tabs. Keep drag notifications in memory until the session closes.
thread_local! {
    static DIVIDER: Cell<Option<f64>> = const { Cell::new(None) };
}

fn position(width: i32, ratio: Option<f64>) -> i32 {
    let ratio = ratio.filter(|r| r.is_finite() && *r > 0.0 && *r < 1.0).unwrap_or(0.5);
    (f64::from(width) * ratio).round() as i32
}

pub(super) fn restore(body: &gtk::Paned, preview: &gtk::TextView) {
    let ratio = DIVIDER.with(Cell::get).or_else(|| crate::fonts::settings().double("Session", "SplitRatio").ok());
    let preview = preview.downgrade();
    body.add_tick_callback(move |body, _| {
        if body.start_child().is_none() || body.end_child().is_none() {
            return glib::ControlFlow::Break;
        }
        if body.width() <= 0 {
            return glib::ControlFlow::Continue;
        }
        let divider = position(body.width(), ratio);
        if let Some(preview) = preview.upgrade() {
            let percent = crate::fonts::ReadingFont::get().map_or(90.0, |font| font.width());
            crate::chrome::set_reading_margins(&preview, (body.width() - divider - 8).max(1), percent);
        }
        body.set_position(divider);
        glib::ControlFlow::Break
    });
}

pub(super) fn save_divider() {
    if let Some(ratio) = DIVIDER.with(Cell::get) {
        crate::fonts::update_settings(|file| file.set_double("Session", "SplitRatio", ratio));
    }
}

#[test]
fn divider_scales_and_invalid_preferences_fall_back_to_half() {
    assert_eq!(position(1200, Some(0.625)), 750);
    assert_eq!(position(1600, Some(0.625)), 1000);
    for ratio in [None, Some(0.0), Some(1.0), Some(f64::NAN)] {
        assert_eq!(position(1200, ratio), 600);
    }
}

pub(super) fn attach(document: &Rc<DocumentWindow>) {
    document.body.connect_position_notify(|body| {
        if body.is_mapped() && body.start_child().is_some() && body.end_child().is_some()
            && body.position() > 0 && body.position() < body.width() {
            DIVIDER.with(|value| value.set(Some(f64::from(body.position()) / f64::from(body.width()))));
        }
    });
    if let Some(adjustment) = document.editor.vadjustment() {
        let weak = Rc::downgrade(document);
        adjustment.connect_value_changed(move |_| {
            if let Some(document) = weak.upgrade().filter(|document| !document.split_scroll.reader_leads.get()) {
                follow(&document, false);
            }
        });
    }
    let weak = Rc::downgrade(document);
    document.read_pane.vadjustment().connect_value_changed(move |_| {
        if let Some(document) = weak.upgrade().filter(|document| document.split_scroll.reader_leads.get()) {
            follow(&document, true);
        }
    });
    // Whichever side the pointer (or typing) is in leads.
    for (widget, reader) in [
        (document.source_column.clone().upcast::<gtk::Widget>(), false),
        (document.read_viewport.clone().upcast::<gtk::Widget>(), true),
    ] {
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(document);
        motion.connect_enter(move |_, _, _| {
            if let Some(document) = weak.upgrade() {
                document.split_scroll.reader_leads.set(reader);
            }
        });
        widget.add_controller(motion);
    }
    let keys = gtk::EventControllerKey::new();
    let weak = Rc::downgrade(document);
    keys.connect_key_pressed(move |_, _, _, _| {
        if let Some(document) = weak.upgrade() {
            document.split_scroll.reader_leads.set(false);
        }
        glib::Propagation::Proceed
    });
    document.editor.add_controller(keys);
}

/// Line the reader up with the source (after a render, which rebuilds it).
pub(super) fn align(document: &DocumentWindow) {
    if !document.split_scroll.reader_leads.get() {
        follow(document, false);
    }
}

fn follow(document: &DocumentWindow, from_reader: bool) {
    if document.mode.get() != Mode::Split || document.split_scroll.busy.get() || !crate::editing::split_scroll_sync() {
        return;
    }
    let anchors = document.anchors();
    if anchors.is_empty() {
        return;
    }
    let (lead, other) = if from_reader {
        (&document.preview, &document.editor)
    } else {
        (&document.editor, &document.preview)
    };
    let (Some(from), Some(to)) = (lead.vadjustment(), other.vadjustment()) else { return };
    let bottom = |adjustment: &gtk::Adjustment| (adjustment.upper() - adjustment.page_size()).max(0.0);
    let target = if from.value() <= 0.5 {
        0.0
    } else if from.value() >= bottom(&from) - 0.5 {
        bottom(&to)
    } else {
        let top = from.value();
        let (line, _) = lead.line_at_y(top as i32);
        let offset = line.offset();
        // Anchor positions as (reader offset, source offset).
        let key = |anchor: &(i32, i32)| if from_reader { anchor.0 } else { anchor.1 };
        let after = anchors.partition_point(|anchor| key(anchor) <= offset);
        let y = |view: &gtk::TextView, at: i32| f64::from(view.iter_location(&view.buffer().iter_at_offset(at)).y());
        let point = |anchor: &(i32, i32)| {
            let (lead_at, other_at) = if from_reader { (anchor.0, anchor.1) } else { (anchor.1, anchor.0) };
            (y(lead, lead_at), y(other, other_at))
        };
        let mut points = Vec::with_capacity(2);
        if after > 0 {
            points.push(point(&anchors[after - 1]));
        }
        if let Some(next) = anchors.get(after) {
            points.push(point(next));
        }
        smd_document::editing::interpolate(&points, top)
    };
    document.split_scroll.busy.set(true);
    to.set_value(target.clamp(0.0, bottom(&to)));
    document.split_scroll.busy.set(false);
}
