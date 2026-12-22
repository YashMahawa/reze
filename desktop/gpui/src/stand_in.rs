//! Pictures decoded only near what is on screen, as GTK keeps its rasters.
//!
//! A page holds a stand-in for each large picture: one see-through grey
//! pixel that knows the picture's size and where its bytes are. Painting it
//! (`shown`) swaps in the decoded picture; one that is not decoded yet, or
//! not at the size now shown, is decoded off the main thread (`pump`), and
//! until it lands a few pixels of it stretch in its place, or the grey does.
//! Pictures within a screen of the view are asked for ahead (`near`), so
//! scrolling meets them ready. Decoded pictures no view paints are let go,
//! the longest unseen first, past a small budget: a page of photographs
//! holds a screen or two of pixels, whatever its length or zoom.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use gpui::{App, EntityId, ImageId, RenderImage, Window};

use crate::media::Look;
use crate::render_cache::{Png, Stamp};

/// Decoded pixels kept off screen while reading, and once idle.
const SPARE_BYTES: usize = 48 << 20;
const IDLE_BYTES: usize = 6 << 20;
/// The width of what is kept of a picture let go.
const THUMB: u32 = 40;
/// Pictures this small (pixels) are decoded at once, as icons are.
pub const SMALL: u64 = 160 * 1024;

/// Where a picture's pixels come from.
#[derive(Clone)]
pub enum Origin {
    /// A file, read again for each decode.
    File(PathBuf, Stamp),
    /// A picture inside a portable note.
    Bytes(Arc<Vec<u8>>),
    /// A drawn figure.
    Drawn(Arc<Png>),
}

impl Origin {
    fn decode(&self, look: Option<&Look>) -> Option<image::RgbaImage> {
        match self {
            Origin::File(path, _) => crate::pictures::rgba(&std::fs::read(path).ok()?, look),
            Origin::Bytes(bytes) => crate::pictures::rgba(bytes, look),
            Origin::Drawn(png) => crate::pictures::rgba(&png.png, look),
        }
    }
}

/// What the page's picture is known by, to give one stand-in for each.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    File(PathBuf, Stamp, Option<Look>),
    Held(usize, Option<Look>),
}

fn key(origin: &Origin, look: Option<Look>) -> Key {
    match origin {
        Origin::File(path, stamp) => Key::File(path.clone(), *stamp, look),
        Origin::Bytes(bytes) => Key::Held(Arc::as_ptr(bytes) as usize, look),
        Origin::Drawn(png) => Key::Held(Arc::as_ptr(png) as usize, look),
    }
}

struct Stand {
    image: Weak<RenderImage>,
    key: Key,
    origin: Origin,
    look: Option<Look>,
    size: (u32, u32),
    /// The width to decode it at.
    need: u32,
    sharp: Option<Arc<RenderImage>>,
    thumb: Option<Arc<RenderImage>>,
    /// The paint that last showed it or came near it, and whose it was.
    paint: u64,
    view: Option<Painter>,
    wanted: Wanted,
}

/// A view, and which of its panes.
type Painter = (EntityId, u8);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Wanted {
    No,
    Near,
    OnScreen,
}

impl Stand {
    fn width(&self) -> Option<u32> {
        self.sharp.as_ref().map(|image| image.size(0).width.0 as u32)
    }

    /// Decoded, and neither softer than it is shown nor (left from a zoom)
    /// much larger.
    fn serves(&self) -> bool {
        self.width().is_some_and(|have| have >= self.need && have <= self.need.saturating_mul(3) / 2)
    }

    fn bytes(&self) -> usize {
        self.sharp.as_ref().map_or(0, |image| {
            let size = image.size(0);
            size.width.0 as usize * size.height.0 as usize * 4
        })
    }
}

#[derive(Default)]
struct State {
    stands: HashMap<ImageId, Stand>,
    by_key: HashMap<Key, Weak<RenderImage>>,
    /// Sources that would not decode: the page shows its fallback.
    /// The source is kept, so that its address stays its own.
    broken: HashMap<Key, Origin>,
    /// Counts paints; each view's last one.
    paint: u64,
    last: HashMap<Painter, u64>,
    loading: bool,
    /// When a picture last came into (or near) the view.
    arrived: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// The stand-in a page already holds for the file at `path`, asked for at
/// `need` of its own width.
pub fn of_file(path: &std::path::Path, stamp: Stamp, look: Option<Look>, need: impl Fn((f32, f32)) -> Option<u32>) -> Option<Arc<RenderImage>> {
    STATE.with(|state| state.borrow_mut().find(&Key::File(path.to_path_buf(), stamp, look), need))
}

/// A stand-in for the picture `size` pixels large at `origin`, decoded at
/// `need` of its width (`None`: whole). `None` when it would not decode.
pub fn stand(origin: Origin, size: (u32, u32), look: Option<Look>, need: impl Fn((f32, f32)) -> Option<u32>) -> Option<Arc<RenderImage>> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let key = key(&origin, look);
        if state.broken.contains_key(&key) {
            return None;
        }
        if let Some(found) = state.find(&key, &need) {
            return Some(found);
        }
        let image = crate::pictures::frame(image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 128, 20])));
        let need = need((size.0 as f32, size.1 as f32)).unwrap_or(size.0).clamp(1, size.0);
        state.by_key.insert(key.clone(), Arc::downgrade(&image));
        state.stands.insert(image.id, Stand {
            image: Arc::downgrade(&image), key, origin, look, size, need,
            sharp: None, thumb: None, paint: 0, view: None, wanted: Wanted::No,
        });
        Some(image)
    })
}

/// The pixel size of the picture `image` stands for.
pub fn size(image: &RenderImage) -> Option<(f32, f32)> {
    STATE.with(|state| state.borrow().stands.get(&image.id).map(|stand| (stand.size.0 as f32, stand.size.1 as f32)))
}

/// Every pixel of the picture `image` stands for, decoded now.
pub fn full(image: &RenderImage) -> Option<Arc<RenderImage>> {
    let (origin, look, whole) = STATE.with(|state| {
        let state = state.borrow();
        let stand = state.stands.get(&image.id)?;
        let whole = stand.sharp.clone().filter(|_| stand.width() == Some(stand.size.0));
        Some((stand.origin.clone(), stand.look, whole))
    })?;
    whole.or_else(|| Some(crate::pictures::frame(origin.decode(look.as_ref())?)))
}

/// What to paint for `image` now.
pub fn shown(image: &Arc<RenderImage>) -> Arc<RenderImage> {
    want(image, Wanted::OnScreen).unwrap_or_else(|| image.clone())
}

/// `image` is about to scroll into view: have it ready.
pub fn near(image: &Arc<RenderImage>) {
    want(image, Wanted::Near);
}

fn want(image: &Arc<RenderImage>, wanted: Wanted) -> Option<Arc<RenderImage>> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let paint = state.paint;
        let state = &mut *state;
        let stand = state.stands.get_mut(&image.id)?;
        // Not in its view's last paint (nor already in this one).
        if stand.paint != paint && stand.view.and_then(|view| state.last.get(&view)) != Some(&stand.paint) {
            state.arrived = Some(Instant::now());
        }
        stand.paint = paint;
        stand.view = None;
        stand.wanted = if stand.serves() { Wanted::No } else { stand.wanted.max(wanted) };
        stand.sharp.clone().or_else(|| stand.thumb.clone())
    })
}

/// After a view's `pane` painted: decode what it lacked.
pub fn pump(pane: u8, window: &mut Window, cx: &mut App) {
    let view = (window.current_view(), pane);
    let start = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.painted(view);
        !state.loading && state.next().is_some() && {
            state.loading = true;
            true
        }
    });
    if !start {
        return;
    }
    // One at a time: a decode takes several times its picture's memory.
    cx.spawn(async move |cx| {
        while let Some((id, origin, look, need)) = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let next = state.next();
            state.loading = next.is_some();
            next
        }) {
            let decoded = cx.background_executor().spawn(async move { decode(&origin, look, need) }).await;
            cx.update(|cx| {
                if let Some(view) = STATE.with(|state| state.borrow_mut().landed(id, decoded)) {
                    cx.notify(view);
                }
            });
        }
        // Once idle, pixels off screen and the heap the decoding used go.
        cx.update(|cx| crate::pictures::schedule_sweep(cx));
    })
    .detach();
}

/// The picture at `need` pixels wide, and a few pixels of it.
fn decode(origin: &Origin, look: Option<Look>, need: u32) -> Option<(Arc<RenderImage>, Arc<RenderImage>)> {
    let mut rgba = origin.decode(look.as_ref())?;
    let scaled = |rgba: &image::RgbaImage, width: u32| {
        let height = (u64::from(rgba.height()) * u64::from(width) / u64::from(rgba.width())).max(1) as u32;
        shrink(rgba, width, height.min(rgba.height()))
    };
    if need < rgba.width() {
        rgba = scaled(&rgba, need);
    }
    let thumb = scaled(&rgba, THUMB.min(rgba.width()));
    Some((crate::pictures::frame(rgba), crate::pictures::frame(thumb)))
}

/// `image::imageops::thumbnail` for a smaller size, pixel for pixel, at a
/// fraction of its time (which was most of what scrolling past photographs
/// cost).
fn shrink(rgba: &image::RgbaImage, width: u32, height: u32) -> image::RgbaImage {
    // The first and past-the-end source pixel of each output one.
    let spans = |from: u32, to: u32| -> Vec<(usize, usize)> {
        let ratio = from as f32 / to as f32;
        (0..to)
            .map(|at| {
                let start = at as f32 * ratio;
                let first = (start.ceil() as u32).min(from - 1);
                (first as usize, ((start + ratio).ceil() as u32).clamp(first + 1, from) as usize)
            })
            .collect()
    };
    let (columns, rows) = (spans(rgba.width(), width), spans(rgba.height(), height));
    let stride = rgba.width() as usize * 4;
    let source = rgba.as_raw();
    let mut out = Vec::with_capacity(columns.len() * rows.len() * 4);
    let mut sums = vec![[0u32; 4]; columns.len()];
    for (top, bottom) in rows {
        sums.fill([0; 4]);
        for row in source[top * stride..bottom * stride].chunks_exact(stride) {
            for (sum, &(left, right)) in sums.iter_mut().zip(&columns) {
                for pixel in row[left * 4..right * 4].chunks_exact(4) {
                    for (sum, &channel) in sum.iter_mut().zip(pixel) {
                        *sum += u32::from(channel);
                    }
                }
            }
        }
        for (sum, &(left, right)) in sums.iter().zip(&columns) {
            let count = ((right - left) * (bottom - top)) as u32;
            out.extend(sum.map(|sum| ((sum + count / 2) / count) as u8));
        }
    }
    image::RgbaImage::from_raw(width, height, out).expect("four bytes a pixel")
}

/// `view` changed what its panes show: the pictures of the one it hid are
/// off screen from now on, not still in its last paint.
pub fn hidden(view: EntityId) {
    STATE.with(|state| state.borrow_mut().last.retain(|(of, _), _| *of != view));
}

/// How long since pictures came into view: while a page scrolls, those just
/// passed are likely to be passed again.
pub fn idle_for() -> Duration {
    STATE.with(|state| state.borrow().arrived.map_or(Duration::MAX, |at| at.elapsed()))
}

/// Idle: forget the stand-ins no page holds, and let go of most pixels
/// that are not on screen. Returns the views to paint once more when any
/// went: their copies on the GPU leave with the next frame.
pub fn sweep() -> Vec<EntityId> {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let state = &mut *state;
        state.stands.retain(|_, stand| stand.image.strong_count() > 0);
        state.by_key.retain(|_, image| image.strong_count() > 0);
        let stands = &state.stands;
        state.last.retain(|painter, _| stands.values().any(|stand| stand.view.as_ref() == Some(painter)));
        if !state.let_go(IDLE_BYTES) {
            return Vec::new();
        }
        state.last.keys().map(|(view, _)| *view).collect::<HashSet<_>>().into_iter().collect()
    })
}

impl State {
    fn find(&mut self, key: &Key, need: impl Fn((f32, f32)) -> Option<u32>) -> Option<Arc<RenderImage>> {
        let image = self.by_key.get(key)?.upgrade()?;
        let stand = self.stands.get_mut(&image.id)?;
        stand.need = need((stand.size.0 as f32, stand.size.1 as f32)).unwrap_or(stand.size.0).clamp(1, stand.size.0);
        Some(image)
    }

    /// What was wanted since the last paint is `view`'s.
    fn painted(&mut self, view: Painter) {
        let paint = self.paint;
        for stand in self.stands.values_mut() {
            if stand.paint == paint && stand.view.is_none() {
                stand.view = Some(view);
            } else if stand.view == Some(view) {
                // Scrolled away before its turn.
                stand.wanted = Wanted::No;
            }
        }
        self.last.insert(view, paint);
        self.paint += 1;
    }

    fn next(&self) -> Option<(ImageId, Origin, Option<Look>, u32)> {
        self.stands.iter()
            .filter(|(_, stand)| stand.wanted != Wanted::No && stand.image.strong_count() > 0)
            .max_by_key(|(_, stand)| (stand.wanted, stand.paint))
            .map(|(id, stand)| (*id, stand.origin.clone(), stand.look, stand.need))
    }

    /// Keep what was decoded; the view to paint again, if it is on screen.
    fn landed(&mut self, id: ImageId, decoded: Option<(Arc<RenderImage>, Arc<RenderImage>)>) -> Option<EntityId> {
        let origin = self.stands.get(&id)?.origin.clone();
        let stand = self.stands.get_mut(&id)?;
        let view = stand.view.map(|(view, _)| view);
        let on_screen = stand.wanted == Wanted::OnScreen;
        stand.wanted = Wanted::No;
        match decoded {
            Some((sharp, thumb)) => {
                stand.sharp = Some(sharp);
                stand.thumb = Some(thumb);
            }
            None => {
                // As when it could not be read: the page builds without it.
                let key = stand.key.clone();
                self.by_key.remove(&key);
                self.broken.insert(key, origin);
                crate::youtube::arrived();
                return view;
            }
        }
        self.let_go(SPARE_BYTES);
        view.filter(|_| on_screen)
    }

    /// Let go of pixels off screen until at most `budget` of them stay.
    /// Whether any went.
    fn let_go(&mut self, budget: usize) -> bool {
        let on_screen = |stand: &Stand| match stand.view {
            Some(view) => self.last.get(&view) == Some(&stand.paint),
            None => stand.paint == self.paint,
        };
        let mut spare: Vec<(u64, ImageId, usize)> = self.stands.iter()
            .filter(|(_, stand)| stand.sharp.is_some() && !on_screen(stand))
            .map(|(id, stand)| (stand.paint, *id, stand.bytes()))
            .collect();
        spare.sort_unstable_by_key(|(paint, ..)| std::cmp::Reverse(*paint));
        let mut kept = 0;
        let mut any = false;
        for (_, id, bytes) in spare {
            kept += bytes;
            if kept > budget {
                if let Some(stand) = self.stands.get_mut(&id) {
                    stand.sharp = None;
                    any = true;
                }
            }
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(width: u32, height: u32) -> Arc<Png> {
        let mut encoded = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(width, height, image::Rgba([200, 40, 40, 255])).write_to(&mut encoded, image::ImageFormat::Png).unwrap();
        Arc::new(Png { png: encoded.into_inner(), width: f64::from(width), height: f64::from(height) })
    }

    fn state<T>(with: impl FnOnce(&mut State) -> T) -> T {
        STATE.with(|state| with(&mut state.borrow_mut()))
    }

    fn load() -> Option<u32> {
        let (id, origin, look, need) = state(|state| state.next())?;
        let decoded = decode(&origin, look, need);
        let width = decoded.as_ref().map(|(sharp, _)| sharp.size(0).width.0 as u32);
        state(|state| state.landed(id, decoded));
        width
    }

    #[test]
    fn a_picture_is_decoded_when_shown_at_the_width_shown_and_let_go_after() {
        let view = (EntityId::from(7u64), 0);
        let source = photo(800, 400);
        let origin = || Origin::Drawn(source.clone());
        let image = stand(origin(), (800, 400), None, |_| Some(256)).unwrap();
        assert_eq!(size(&image), Some((800.0, 400.0)));
        assert_eq!(load(), None, "nothing is decoded until it is near the view");
        // Painted: a stand-in first, then the picture.
        assert!(Arc::ptr_eq(&shown(&image), &image));
        state(|state| state.painted(view));
        assert_eq!(load(), Some(256));
        assert_eq!(shown(&image).size(0).width.0, 256);
        state(|state| state.painted(view));
        // Zoomed in, the same stand-in asks for more, and back again.
        let zoomed = stand(origin(), (800, 400), None, |_| None).unwrap();
        assert!(Arc::ptr_eq(&zoomed, &image));
        assert_eq!(shown(&image).size(0).width.0, 256, "the old pixels until the new ones land");
        assert_eq!(load(), Some(800));
        state(|state| state.painted(view));
        stand(origin(), (800, 400), None, |_| Some(256)).unwrap();
        shown(&image);
        assert_eq!(load(), Some(256), "a zoom's pixels do not stay");
        state(|state| state.painted(view));
        // On screen it stays whatever the budget; in a pane its view hid, or
        // scrolled away, it goes.
        state(|state| state.let_go(0));
        assert_eq!(shown(&image).size(0).width.0, 256);
        state(|state| state.painted(view));
        hidden(view.0);
        assert!(state(|state| state.let_go(0)));
        assert_eq!(shown(&image).size(0).width.0 as u32, THUMB);
        assert_eq!(load(), Some(256));
        state(|state| {
            state.painted(view);
            state.painted(view);
            state.let_go(0);
        });
        assert_eq!(shown(&image).size(0).width.0 as u32, THUMB);
        assert_eq!(full(&image).unwrap().size(0).width.0, 800);
        drop((image, zoomed));
        sweep();
        assert!(state(|state| state.stands.is_empty() && state.by_key.is_empty()));
    }

    #[test]
    fn shrinks_as_the_image_crate_does() {
        let photo = image::RgbaImage::from_fn(613, 407, |x, y| {
            image::Rgba([(x * 7 + y * 3) as u8, (x * y) as u8, (x ^ y) as u8, 255 - (x / 5) as u8])
        });
        for (w, h) in [(612, 406), (400, 265), (256, 169), (40, 26), (1, 1)] {
            assert!(shrink(&photo, w, h) == image::imageops::thumbnail(&photo, w, h), "{w}x{h}");
        }
    }

    #[test]
    fn a_picture_that_does_not_decode_is_not_stood_in_for_again() {
        let broken = Arc::new(Png { png: b"not a picture".to_vec(), width: 900.0, height: 900.0 });
        let image = stand(Origin::Drawn(broken.clone()), (900, 900), None, |_| None).unwrap();
        shown(&image);
        assert_eq!(load(), None);
        assert!(stand(Origin::Drawn(broken), (900, 900), None, |_| None).is_none());
    }
}
