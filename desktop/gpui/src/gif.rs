//! Animated GIFs in Read, Live and the viewer, as GTK's `animation.rs`: a
//! GIF animates only while it is being drawn. Painting a GIF's still
//! picture (`shown`) marks it drawn; after the page is painted (`pump`) one
//! timer is armed for the next frame that falls due, and when it fires
//! the drawn GIFs advance and the views that drew them paint again. A GIF
//! scrolled out of view, in a hidden tab or in an inactive window is not
//! drawn, so nothing arms the timer again and an idle app has none
//! running. Frames are decoded off the main thread on first sight, freed
//! after `KEEP_OFFSCREEN` off screen and decoded again when the GIF comes
//! back. GIFs whose frames would need more than `MAX_FRAMES_BYTES`, or
//! that have one frame, stay still. With Reduce motion on (Expressive
//! motion off) a GIF stays on the frame it shows.
//!
//! Divergences from GTK: no 400 ms polling while the window is inactive
//! (GPUI redraws a window when it becomes active, which starts the GIF
//! again); a GIF whose frames were freed shows its first frame for the
//! moment it takes to decode them again, then carries on from where it
//! stopped.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use gpui::{App, EntityId, RenderImage, Window};

/// Decoded frames of one GIF (width × height × 4 bytes each) at most.
pub const MAX_FRAMES_BYTES: usize = 128 << 20;
/// How long a GIF may stay off screen before its frames are freed.
const KEEP_OFFSCREEN: Duration = Duration::from_secs(20);

/// Where a GIF's bytes come from when its frames are (re)decoded.
#[derive(Clone)]
enum Source {
    Bytes(Arc<Vec<u8>>),
    File(PathBuf),
}

struct Anim {
    /// The still picture (first frame) the page holds; the entry lives as
    /// long as it does.
    still: Weak<RenderImage>,
    source: Source,
    frames: Option<Arc<RenderImage>>,
    index: usize,
    /// When the next frame is due.
    due: Instant,
    /// Painted since the last frame advanced.
    drawn: bool,
    /// Last painted.
    seen: Instant,
    loading: bool,
    /// One frame, too large or undecodable.
    still_only: bool,
}

#[derive(Default)]
struct State {
    anims: HashMap<usize, Anim>,
    /// Views that drew a GIF since the last frame advanced.
    views: HashSet<EntityId>,
    /// GIFs seen for the first time (or again after a release) this frame.
    loads: Vec<usize>,
    /// The deadline the one running timer waits for.
    armed: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// Whether `bytes` are a GIF of more than one frame within the budget.
pub fn animated(bytes: &[u8]) -> bool {
    reze_portable::gif_frames(bytes)
        .is_some_and(|(w, h, frames)| frames > 1 && usize::from(w) * usize::from(h) * 4 * frames <= MAX_FRAMES_BYTES)
}

/// Remember that `still` (a GIF's first frame) animates from `bytes`.
pub fn register(still: &Arc<RenderImage>, bytes: Arc<Vec<u8>>) {
    if animated(&bytes) {
        insert(still, Source::Bytes(bytes));
    }
}

/// Remember that `still` animates from the GIF file at `path` (read off
/// the main thread when it is first drawn). A still already known keeps
/// its source.
pub fn register_file(still: &Arc<RenderImage>, path: PathBuf) {
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gif")) {
        insert(still, Source::File(path));
    }
}

fn insert(still: &Arc<RenderImage>, source: Source) {
    let key = Arc::as_ptr(still) as usize;
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.prune();
        if state.anims.get(&key).is_some_and(|anim| anim.still.strong_count() > 0) {
            return;
        }
        let now = Instant::now();
        state.anims.insert(key, Anim {
            still: Arc::downgrade(still),
            source,
            frames: None,
            index: 0,
            due: now,
            drawn: false,
            seen: now,
            loading: false,
            still_only: false,
        });
    });
}

/// Whether `still` is the first frame of a GIF that animates.
pub fn known(still: &Arc<RenderImage>) -> bool {
    let key = Arc::as_ptr(still) as usize;
    STATE.with(|state| state.borrow().anims.get(&key).is_some_and(|anim| anim.still.strong_count() > 0))
}

/// The GIF file's own bytes behind `still`, for copying it with its frames.
pub fn source_bytes(still: &Arc<RenderImage>) -> Option<Vec<u8>> {
    let key = Arc::as_ptr(still) as usize;
    let source = STATE.with(|state| state.borrow().anims.get(&key).filter(|anim| anim.still.strong_count() > 0).map(|anim| anim.source.clone()))?;
    match source {
        Source::Bytes(bytes) => Some(bytes.to_vec()),
        Source::File(path) => std::fs::read(path).ok(),
    }
}

/// The picture and frame to paint for `image`: its current frame while it
/// animates, else `image` itself. Painting it keeps the animation running.
pub fn shown(image: &Arc<RenderImage>) -> (Arc<RenderImage>, usize) {
    let key = Arc::as_ptr(image) as usize;
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let state = &mut *state;
        let Some(anim) = state.anims.get_mut(&key) else { return (image.clone(), 0) };
        if anim.still_only || !anim.still.upgrade().is_some_and(|still| Arc::ptr_eq(&still, image)) {
            return (image.clone(), 0);
        }
        // Reduce motion: the GIF stays on the frame it shows.
        if crate::theme::expressive() {
            anim.drawn = true;
            anim.seen = Instant::now();
            if anim.frames.is_none() && !anim.loading {
                anim.loading = true;
                state.loads.push(key);
            }
        }
        match &anim.frames {
            Some(frames) if frames.frame_count() > 0 => (frames.clone(), anim.index % frames.frame_count()),
            _ => (image.clone(), 0),
        }
    })
}

/// After a view painted its pictures: decode the frames of GIFs seen for
/// the first time, and arm the timer for the next frame of those drawn.
pub fn pump(window: &mut Window, cx: &mut App) {
    let (loads, due) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let loads: Vec<(usize, Source)> = std::mem::take(&mut state.loads)
            .into_iter()
            .filter_map(|key| Some((key, state.anims.get(&key)?.source.clone())))
            .collect();
        let drawn = state.anims.values().any(|anim| anim.drawn);
        if !drawn {
            return (loads, None);
        }
        state.views.insert(window.current_view());
        // Held while the window is not active: activation redraws it.
        let due = (window.is_window_active() && crate::theme::expressive()).then(|| state.next_frame()).flatten();
        (loads, due)
    });
    let view = window.current_view();
    for (key, source) in loads {
        cx.spawn(async move |cx| {
            let compare = source.clone();
            let frames = cx.background_executor().spawn(async move { load(&source) }).await;
            cx.update(|cx| {
                let landed = STATE.with(|state| {
                    let mut state = state.borrow_mut();
                    let Some(anim) = state.anims.get_mut(&key) else { return false };
                    if !same_source(&anim.source, &compare) {
                        return false;
                    }
                    anim.loading = false;
                    match frames {
                        Some(frames) => {
                            anim.index %= frames.frame_count();
                            anim.due = Instant::now() + delay(&frames, anim.index);
                            anim.frames = Some(frames);
                            true
                        }
                        None => {
                            anim.still_only = true;
                            false
                        }
                    }
                });
                if landed {
                    cx.notify(view);
                }
            });
        })
        .detach();
    }
    if let Some(due) = due {
        arm(due, cx);
    }
}

fn same_source(a: &Source, b: &Source) -> bool {
    match (a, b) {
        (Source::Bytes(a), Source::Bytes(b)) => Arc::ptr_eq(a, b),
        (Source::File(a), Source::File(b)) => a == b,
        _ => false,
    }
}

/// Run `tick` at `at`, unless a timer for an earlier moment runs already.
fn arm(at: Instant, cx: &mut App) {
    let arm = STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.armed.is_some_and(|armed| armed <= at) {
            return false;
        }
        state.armed = Some(at);
        true
    });
    if !arm {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(at.saturating_duration_since(Instant::now())).await;
        cx.update(|cx| tick(at, cx));
    })
    .detach();
}

fn tick(at: Instant, cx: &mut App) {
    let (views, release) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        // A newer, earlier timer took over from this one.
        if state.armed != Some(at) {
            return (Vec::new(), None);
        }
        state.armed = None;
        state.prune();
        let (advanced, release) = state.step(Instant::now(), crate::theme::expressive());
        let views = if advanced { state.views.drain().collect() } else { Vec::new() };
        (views, release)
    });
    for view in views {
        cx.notify(view);
    }
    if let Some(release) = release {
        arm(release, cx);
    }
}

impl State {
    /// Forget GIFs whose still picture no page holds any more.
    fn prune(&mut self) {
        self.anims.retain(|_, anim| anim.still.strong_count() > 0);
    }

    /// The earliest frame due among the GIFs drawn.
    fn next_frame(&self) -> Option<Instant> {
        self.anims.values().filter(|anim| anim.drawn && anim.frames.is_some()).map(|anim| anim.due).min()
    }

    /// Advance the drawn GIFs whose frame is due; when any did, every GIF
    /// counts as not drawn until its view paints it again. GIFs off screen
    /// for `KEEP_OFFSCREEN` let go of their frames. Returns whether a
    /// frame advanced (the views that drew GIFs must paint again) and when
    /// to look again: the next release, and, when nothing advanced, the
    /// next frame of the GIFs still drawn.
    fn step(&mut self, now: Instant, motion: bool) -> (bool, Option<Instant>) {
        let mut advanced = false;
        let (mut frame_due, mut release) = (None, None);
        for anim in self.anims.values_mut() {
            let Some(frames) = &anim.frames else { continue };
            if !motion {
                // Reduce motion: held where it is, as if off screen.
                anim.drawn = false;
            }
            if anim.drawn && frames.frame_count() > 1 {
                if anim.due <= now {
                    anim.index = (anim.index + 1) % frames.frame_count();
                    anim.due = now + delay(frames, anim.index);
                    advanced = true;
                }
                frame_due = earliest(frame_due, anim.due);
                // Should it not be painted again, it lets go later.
                release = earliest(release, now + KEEP_OFFSCREEN);
            } else if !anim.drawn {
                let free_at = anim.seen + KEEP_OFFSCREEN;
                if free_at <= now {
                    anim.frames = None;
                } else {
                    release = earliest(release, free_at);
                }
            }
        }
        if advanced {
            for anim in self.anims.values_mut() {
                anim.drawn = false;
            }
            // The views paint again and arm the next frame themselves.
            return (true, release);
        }
        let next = match (frame_due, release) {
            (Some(frame), Some(release)) => Some(frame.min(release)),
            (frame, release) => frame.or(release),
        };
        (false, next)
    }
}

fn earliest(current: Option<Instant>, at: Instant) -> Option<Instant> {
    Some(current.map_or(at, |current| current.min(at)))
}

/// How long frame `index` shows. Browsers (and GTK) show very short GIF
/// delays at 100 ms.
fn delay(frames: &RenderImage, index: usize) -> Duration {
    let (numerator, denominator) = frames.delay(index).numer_denom_ms();
    let ms = numerator / denominator.max(1);
    Duration::from_millis(if ms < 20 { 100 } else { u64::from(ms) })
}

fn load(source: &Source) -> Option<Arc<RenderImage>> {
    match source {
        Source::Bytes(bytes) => decode(bytes),
        Source::File(path) => {
            let meta = path.metadata().ok()?;
            if !meta.is_file() || meta.len() > reze_portable::MAX_FILE as u64 {
                return None;
            }
            decode(&std::fs::read(path).ok()?)
        }
    }
}

/// Every frame of an animated GIF in GPUI's BGRA order, `None` for one
/// frame or past the budget.
fn decode(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    use image::AnimationDecoder;
    if !animated(bytes) {
        return None;
    }
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let mut frames: smallvec::SmallVec<[image::Frame; 1]> = smallvec::SmallVec::new();
    let mut total = 0_usize;
    for frame in decoder.into_frames() {
        // A broken tail keeps the frames before it.
        let Ok(frame) = frame else { break };
        let delay = frame.delay();
        let mut buffer = frame.into_buffer();
        total += buffer.as_raw().len();
        if total > MAX_FRAMES_BYTES {
            return None;
        }
        for pixel in buffer.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        frames.push(image::Frame::from_parts(buffer, 0, 0, delay));
    }
    (frames.len() > 1).then(|| Arc::new(RenderImage::new(frames)))
}

/// Forget GIFs no page shows (from the idle sweep).
pub fn prune() {
    STATE.with(|state| state.borrow_mut().prune());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif(frames: &[([u8; 4], u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
            let frames = frames.iter().map(|(colour, ms)| {
                let buffer = image::RgbaImage::from_pixel(4, 3, image::Rgba(*colour));
                image::Frame::from_parts(buffer, 0, 0, image::Delay::from_numer_denom_ms(*ms, 1))
            });
            encoder.encode_frames(frames).unwrap();
        }
        out
    }

    #[test]
    fn decodes_every_frame_in_bgra_with_browser_delays() {
        let bytes = gif(&[([255, 0, 0, 255], 50), ([0, 0, 255, 255], 0)]);
        assert!(animated(&bytes));
        let frames = decode(&bytes).expect("two frames");
        assert_eq!(frames.frame_count(), 2);
        // GIF palettes may round a channel a little.
        let first = frames.as_bytes(0).unwrap();
        assert!(first[2] > 200 && first[0] < 55 && first[3] == 255, "red, as BGRA: {:?}", &first[..4]);
        let second = frames.as_bytes(1).unwrap();
        assert!(second[0] > 200 && second[2] < 55, "blue, as BGRA: {:?}", &second[..4]);
        assert_eq!(delay(&frames, 0), Duration::from_millis(50));
        assert_eq!(delay(&frames, 1), Duration::from_millis(100), "a zero delay shows at 100 ms");
        let still = gif(&[([0, 255, 0, 255], 40)]);
        assert!(!animated(&still));
        assert!(decode(&still).is_none(), "one frame stays still");
        assert!(!animated(b"\x89PNG\r\n"));
    }

    #[test]
    fn only_drawn_gifs_advance_and_off_screen_ones_let_go() {
        let frames = decode(&gif(&[([255, 0, 0, 255], 50), ([0, 0, 255, 255], 50)])).unwrap();
        let still = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(image::RgbaImage::new(4, 3))]));
        let start = Instant::now();
        let mut state = State::default();
        let anim = |drawn| Anim {
            still: Arc::downgrade(&still),
            source: Source::Bytes(Arc::new(Vec::new())),
            frames: Some(frames.clone()),
            index: 0,
            due: start,
            drawn,
            seen: start,
            loading: false,
            still_only: false,
        };
        state.anims.insert(1, anim(true));
        state.anims.insert(2, anim(false));
        assert_eq!(state.next_frame(), Some(start), "only the drawn GIF asks for a frame");
        let (advanced, release) = state.step(start, true);
        assert!(advanced);
        assert_eq!(state.anims[&1].index, 1);
        assert_eq!(state.anims[&2].index, 0, "off screen: paused");
        assert!(!state.anims[&1].drawn, "drawn again only when its view paints it");
        assert_eq!(release, Some(start + KEEP_OFFSCREEN), "the paused GIF lets go later");
        assert_eq!(state.next_frame(), None, "nothing drawn: no timer");
        // Painted again before its next frame: wait for that frame.
        state.anims.get_mut(&1).unwrap().drawn = true;
        let soon = start + Duration::from_millis(10);
        assert_eq!(state.step(soon, true), (false, Some(start + Duration::from_millis(50))));
        // Reduce motion: no frame advances.
        let later = start + Duration::from_secs(1);
        assert!(!state.step(later, false).0);
        assert_eq!(state.anims[&1].index, 1);
        // Long off screen: frames are freed; the one drawn keeps them.
        let away = start + KEEP_OFFSCREEN;
        let first = state.anims.get_mut(&1).unwrap();
        first.drawn = true;
        first.seen = away;
        let (advanced, release) = state.step(away, true);
        assert!(advanced);
        assert!(state.anims[&2].frames.is_none());
        assert!(state.anims[&1].frames.is_some());
        assert_eq!(release, Some(away + KEEP_OFFSCREEN));
        drop(still);
        state.prune();
        assert!(state.anims.is_empty(), "a dropped picture forgets its frames");
    }
}
