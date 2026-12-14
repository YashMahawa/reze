use gtk::{glib, prelude::*};
use std::{cell::Cell, time::Duration};

pub(super) fn spring(
    widget: &impl IsA<gtk::Widget>,
    from: f64,
    to: f64,
    update: impl Fn(f64) + 'static,
    done: impl FnOnce() + 'static,
) -> Option<gtk::TickCallbackId> {
    let enabled = gtk::Settings::default()
        .is_some_and(|settings| settings.property::<bool>("gtk-enable-animations"));
    if !enabled || (from - to).abs() < 0.001 {
        update(to);
        done();
        return None;
    }
    let start = Cell::new(None::<i64>);
    let finish = Cell::new(Some(done));
    Some(widget.add_tick_callback(move |_, clock| {
        let now = clock.frame_time();
        let began = start.get().unwrap_or_else(|| {
            start.set(Some(now));
            now
        });
        let elapsed = Duration::from_micros((now - began).max(0) as u64).as_secs_f64();
        if elapsed >= smd_document::motion::SPRING_SECONDS {
            update(to);
            if let Some(done) = finish.take() {
                done();
            }
            return glib::ControlFlow::Break;
        }
        // The shared spring every desktop moves with.
        let remaining = 1.0 - smd_document::motion::spring(elapsed);
        update(to + (from - to) * remaining);
        glib::ControlFlow::Continue
    }))
}

pub(super) fn enabled(_widget: &gtk::Widget) -> bool {
    gtk::Settings::default()
        .is_some_and(|settings| settings.property::<bool>("gtk-enable-animations"))
}
