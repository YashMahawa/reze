//! The row of steps behind a step card: every step laid out side by side
//! at the card's width, one shown at a time. The card is as tall as its
//! tallest step (no jump between steps), and the row can stand at any
//! fractional position, so a swipe drags it under the fingers and the
//! neighbouring step peeks in. Previous/Next glide it to the next step.
use gtk::{glib, graphene, gsk, prelude::*, subclass::prelude::*};
use std::cell::{Cell, RefCell};

/// Space between neighbouring steps while they slide.
const GAP: f64 = 48.0;
/// The glide between steps (Previous/Next, dots, a released swipe).
pub(super) const GLIDE_MS: f64 = 280.0;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Track {
        pub(super) pages: RefCell<Vec<gtk::Widget>>,
        pub(super) position: Cell<f64>,
        /// (from, to, start in µs, duration in µs) of the running glide.
        pub(super) glide: Cell<Option<(f64, f64, i64, f64)>>,
        pub(super) tick: RefCell<Option<gtk::TickCallbackId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Track {
        const NAME: &'static str = "RezeStepTrack";
        type Type = super::Track;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Track {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_overflow(gtk::Overflow::Hidden);
        }

        fn dispose(&self) {
            if let Some(tick) = self.tick.take() {
                tick.remove();
            }
            for page in self.pages.take() {
                page.unparent();
            }
        }
    }

    impl WidgetImpl for Track {
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            // Every step counts, shown or not: the card keeps the height
            // (and width) of its largest step.
            let (mut minimum, mut natural) = (0, 0);
            for page in self.pages.borrow().iter().filter(|page| page.is_visible()) {
                let (low, high, _, _) = page.measure(orientation, for_size);
                minimum = minimum.max(low);
                natural = natural.max(high);
            }
            (minimum, natural, -1, -1)
        }

        fn compute_expand(&self, horizontal: &mut bool, vertical: &mut bool) {
            for page in self.pages.borrow().iter() {
                *horizontal |= page.compute_expand(gtk::Orientation::Horizontal);
                *vertical |= page.compute_expand(gtk::Orientation::Vertical);
            }
        }

        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            let position = self.position.get();
            let step = (f64::from(width) + GAP) * if self.obj().direction() == gtk::TextDirection::Rtl { -1.0 } else { 1.0 };
            for (index, page) in self.pages.borrow().iter().enumerate() {
                if !page.is_visible() {
                    continue;
                }
                let x = (index as f64 - position) * step;
                page.allocate(width, height, -1, Some(gsk::Transform::new().translate(&graphene::Point::new(x.round() as f32, 0.0))));
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let position = self.position.get();
            for (index, page) in self.pages.borrow().iter().enumerate() {
                // Only the steps on screen are drawn.
                if (index as f64 - position).abs() < 1.0 {
                    self.obj().snapshot_child(page, snapshot);
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct Track(ObjectSubclass<imp::Track>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Track {
    fn default() -> Self {
        glib::Object::new()
    }
}

/// Ease-out cubic: quick to start, gentle to land.
fn ease(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl Track {
    pub(super) fn append(&self, page: &impl IsA<gtk::Widget>) {
        page.set_parent(self);
        self.imp().pages.borrow_mut().push(page.clone().upcast());
        self.mark_shown();
    }

    pub(super) fn position(&self) -> f64 {
        self.imp().position.get()
    }

    /// Stand at `position` (a step index, fractional mid-swipe) now.
    pub(super) fn set_position(&self, position: f64) {
        self.stop();
        self.place(position);
    }

    fn place(&self, position: f64) {
        if self.imp().position.replace(position) != position {
            self.queue_allocate();
            self.queue_draw();
        }
        self.mark_shown();
    }

    /// The steps off screen take no pointer, focus or screen-reader time.
    fn mark_shown(&self) {
        let position = self.imp().position.get();
        for (index, page) in self.imp().pages.borrow().iter().enumerate() {
            let distance = (index as f64 - position).abs();
            let current = distance < 0.5;
            page.set_can_target(distance < 1.0);
            page.set_can_focus(current);
            page.update_state(&[gtk::accessible::State::Hidden(!current)]);
        }
    }

    /// Glide to `target` from wherever the row stands.
    pub(super) fn glide_to(&self, target: f64) {
        let from = self.position();
        if (from - target).abs() < 1e-3 || !self.is_mapped() || !crate::motion::enabled(self.upcast_ref()) || self.width() <= 0 {
            self.set_position(target);
            return;
        }
        // A short way (a swipe released near its end) takes less time.
        let duration = GLIDE_MS * (target - from).abs().clamp(0.45, 1.0) * 1000.0;
        let start = self.frame_clock().map_or(0, |clock| clock.frame_time());
        self.imp().glide.set(Some((from, target, start, duration)));
        if self.imp().tick.borrow().is_some() {
            return;
        }
        let tick = self.add_tick_callback(|track, clock| {
            let Some((from, to, start, duration)) = track.imp().glide.get() else {
                track.imp().tick.take();
                return glib::ControlFlow::Break;
            };
            let t = (clock.frame_time() - start) as f64 / duration;
            if t >= 1.0 {
                track.imp().glide.set(None);
                track.imp().tick.take();
                track.place(to);
                return glib::ControlFlow::Break;
            }
            track.place(from + (to - from) * ease(t));
            glib::ControlFlow::Continue
        });
        self.imp().tick.replace(Some(tick));
    }

    pub(super) fn is_animating(&self) -> bool {
        self.imp().glide.get().is_some()
    }

    fn stop(&self) {
        self.imp().glide.set(None);
        if let Some(tick) = self.imp().tick.take() {
            tick.remove();
        }
    }
}

/// How far past the first or last step a drag of `over` pixels shows, on a
/// row `width` wide: it gives less the further it goes (a rubber band).
pub(super) fn rubber(over: f64, width: f64) -> f64 {
    let room = (width * 0.28).max(1.0);
    (1.0 - 1.0 / (over.max(0.0) * 0.55 / room + 1.0)) * room
}

/// Where a swipe released at `offset` steps from `current` (signed, toward
/// the next step when positive) and `velocity` steps per second lands: the
/// next or previous step past 30% of the way or at a flick's speed, else
/// back where it started. Never past the ends or more than one step.
pub(super) fn release_target(current: usize, count: usize, offset: f64, velocity: f64) -> usize {
    const DISTANCE: f64 = 0.3;
    const SPEED: f64 = 0.9;
    let direction = if velocity.abs() >= SPEED {
        // A flick back against the drag cancels it.
        if velocity.signum() != offset.signum() && offset.abs() > 1e-6 && offset.abs() < 0.5 {
            0.0
        } else {
            velocity.signum()
        }
    } else if offset.abs() >= DISTANCE {
        offset.signum()
    } else {
        0.0
    };
    let target = current as f64 + direction;
    target.clamp(0.0, count.saturating_sub(1) as f64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swipe_snaps_by_distance_or_speed_and_springs_back_otherwise() {
        assert_eq!(release_target(1, 3, 0.31, 0.0), 2);
        assert_eq!(release_target(1, 3, -0.31, 0.0), 0);
        assert_eq!(release_target(1, 3, 0.2, 0.0), 1);
        assert_eq!(release_target(1, 3, 0.1, 2.0), 2);
        assert_eq!(release_target(1, 3, -0.1, -2.0), 0);
        // A flick back against a short drag cancels it.
        assert_eq!(release_target(1, 3, 0.2, -2.0), 1);
        // Never past the ends.
        assert_eq!(release_target(2, 3, 0.9, 3.0), 2);
        assert_eq!(release_target(0, 3, -0.9, -3.0), 0);
    }

    #[test]
    fn the_rubber_band_gives_less_the_further_it_is_pulled() {
        let width = 1000.0;
        let near = rubber(50.0, width);
        let far = rubber(500.0, width);
        assert!(near > 0.0 && near < 50.0 && far < 280.0 && far > near);
        assert!(rubber(5000.0, width) < 280.0);
    }

    #[gtk::test]
    fn the_track_is_as_tall_as_its_tallest_page() {
        let track = Track::default();
        for height in [40, 300, 120] {
            let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
            page.set_size_request(100, height);
            track.append(&page);
        }
        track.set_position(0.0);
        assert_eq!(track.measure(gtk::Orientation::Vertical, 400).1, 300);
        track.set_position(2.0);
        assert_eq!(track.measure(gtk::Orientation::Vertical, 400).1, 300);
    }
}
