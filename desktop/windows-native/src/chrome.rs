use resvg::tiny_skia::{self, Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
use std::cell::{Cell, RefCell};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{StretchDIBits, BITMAPINFO, BI_RGB, DIB_RGB_COLORS, HDC, SRCCOPY},
};

#[derive(Default)]
pub struct Canvas {
    image: RefCell<Option<Pixmap>>,
    /// GTK's frost: what lies under the window, blurred, with the
    /// background over it at this opacity (0–255).
    backdrop: RefCell<Option<(Pixmap, u8)>>,
    transfer: RefCell<Vec<u8>>,
    origin: Cell<(i32, i32)>,
}

impl Canvas {
    pub fn new() -> windows::core::Result<Self> {
        Ok(Self::default())
    }

    /// Paint over `under` (see `frosted`) from now on, the background at
    /// `veil` opacity over it.
    pub fn set_backdrop(&self, under: Option<Pixmap>, veil: u8) {
        *self.backdrop.borrow_mut() = under.map(|under| (under, veil));
    }

    pub unsafe fn paint(
        &self,
        hdc: HDC,
        rect: RECT,
        background: u32,
        draw: impl FnOnce(&Self),
    ) -> windows::core::Result<()> {
        let width = (rect.right - rect.left).max(0) as u32;
        let height = (rect.bottom - rect.top).max(0) as u32;
        {
            let mut image = self.image.borrow_mut();
            if image
                .as_ref()
                .is_none_or(|image| image.width() != width || image.height() != height)
            {
                *image = Pixmap::new(width, height);
            }
            let image = image
                .as_mut()
                .ok_or_else(windows::core::Error::from_thread)?;
            match self.backdrop.borrow().as_ref().filter(|(under, _)| under.width() == width && under.height() == height) {
                Some((under, veil)) => {
                    image.data_mut().copy_from_slice(under.data());
                    let mut paint = Paint::default();
                    let tint = color(background);
                    paint.set_color(Color::from_rgba(tint.red(), tint.green(), tint.blue(), f32::from(*veil) / 255.0).unwrap_or(tint));
                    if let Some(all) = tiny_skia::Rect::from_xywh(0.0, 0.0, width as f32, height as f32) {
                        image.fill_rect(all, &paint, Transform::identity(), None);
                    }
                }
                None => image.fill(color(background)),
            }
        }
        self.origin.set((rect.left, rect.top));
        draw(self);
        let image = self.image.borrow();
        let pixels = image.as_ref().unwrap().pixels();
        let mut transfer = self.transfer.borrow_mut();
        transfer.clear();
        transfer.reserve(pixels.len() * 4);
        for pixel in pixels {
            transfer.extend_from_slice(&[pixel.blue(), pixel.green(), pixel.red(), 255]);
        }

        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of_val(&info.bmiHeader) as u32;
        info.bmiHeader.biWidth = width as i32;
        info.bmiHeader.biHeight = -(height as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let rows = StretchDIBits(
            hdc,
            rect.left,
            rect.top,
            width as i32,
            height as i32,
            0,
            0,
            width as i32,
            height as i32,
            transfer.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        if rows == 0 || rows == -1 {
            return Err(windows::core::Error::from_thread());
        }
        Ok(())
    }

    /// Draws an SVG document scaled to fill `rect`.
    pub unsafe fn svg(&self, rect: RECT, svg: &str) {
        let Ok(tree) = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()) else {
            return;
        };
        let mut storage = self.image.borrow_mut();
        let Some(image) = storage.as_mut() else {
            return;
        };
        let (x, y) = self.origin.get();
        let size = tree.size();
        let transform = Transform::from_translate((rect.left - x) as f32, (rect.top - y) as f32)
            .pre_scale(
                (rect.right - rect.left) as f32 / size.width(),
                (rect.bottom - rect.top) as f32 / size.height(),
            );
        resvg::render(&tree, transform, &mut image.as_mut());
    }

    pub fn chevron(&self, cx: f32, cy: f32, scale: f32, folded: bool, ink: u32) {
        let mut storage = self.image.borrow_mut();
        let Some(image) = storage.as_mut() else { return };
        let (x, y) = self.origin.get();
        let mut path = PathBuilder::new();
        if folded {
            path.move_to(-2.5, -5.0);
            path.line_to(2.5, 0.0);
            path.line_to(-2.5, 5.0);
        } else {
            path.move_to(-5.0, -2.5);
            path.line_to(0.0, 2.5);
            path.line_to(5.0, -2.5);
        }
        let Some(path) = path.finish() else { return };
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.set_color(color(ink));
        let stroke = Stroke {
            width: 1.8,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        let transform = Transform::from_translate(cx - x as f32, cy - y as f32).pre_scale(scale, scale);
        image.stroke_path(&path, &paint, &stroke, transform, None);
    }

    pub unsafe fn pill(&self, rect: RECT, fill: u32, outline: Option<u32>) {
        let radius = (rect.bottom - rect.top).min(rect.right - rect.left).max(0) as f32 * 0.5;
        self.rounded(rect, radius, fill, outline);
    }

    /// Fill a shape with per-corner radii (top left, top right, bottom
    /// right, bottom left), as GTK's grouped rows and segments.
    pub unsafe fn corners(&self, rect: RECT, radii: [f32; 4], fill: u32) {
        let mut storage = self.image.borrow_mut();
        let Some(image) = storage.as_mut() else {
            return;
        };
        let (x, y) = self.origin.get();
        let Some(path) = corner_path(
            (rect.left - x) as f32,
            (rect.top - y) as f32,
            (rect.right - x) as f32,
            (rect.bottom - y) as f32,
            radii,
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color(fill));
        image.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub unsafe fn rounded(&self, rect: RECT, radius: f32, fill: u32, outline: Option<u32>) {
        let mut storage = self.image.borrow_mut();
        let Some(image) = storage.as_mut() else {
            return;
        };
        let (x, y) = self.origin.get();
        let strong = STRONG_FOCUS.load(std::sync::atomic::Ordering::Relaxed);
        let width = if strong { 3.0 } else { 1.0 };
        let inset = if outline.is_some() { width * 0.5 } else { 0.0 };
        let left = (rect.left - x) as f32 + inset;
        let top = (rect.top - y) as f32 + inset;
        let right = (rect.right - x) as f32 - inset;
        let bottom = (rect.bottom - y) as f32 - inset;
        let max_radius = (right - left).min(bottom - top) * 0.5;
        if max_radius <= 0.0 {
            return;
        }
        let radius = radius.min(max_radius);
        let Some(path) = rounded_path(left, top, right, bottom, radius) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color(fill));
        image.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if let Some(ink) = outline {
            paint.set_color(color(ink));
            image.stroke_path(
                &path,
                &paint,
                &Stroke { width, ..Stroke::default() },
                Transform::identity(),
                None,
            );
        }
    }
}

/// Settings › Accessibility › Strong focus rings: 3 px outlines, as GTK.
pub static STRONG_FOCUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn rounded_path(left: f32, top: f32, right: f32, bottom: f32, radius: f32) -> Option<tiny_skia::Path> {
    corner_path(left, top, right, bottom, [radius; 4])
}

/// A rectangle with its own radius at each corner: top left, top right,
/// bottom right, bottom left.
fn corner_path(left: f32, top: f32, right: f32, bottom: f32, radii: [f32; 4]) -> Option<tiny_skia::Path> {
    const K: f32 = 0.552_284_8;
    let most = (right - left).min(bottom - top) * 0.5;
    let [a, b, c, d] = radii.map(|r| r.clamp(0.0, most.max(0.0)));
    let mut path = PathBuilder::new();
    path.move_to(left + a, top);
    path.line_to(right - b, top);
    path.cubic_to(right - b + b * K, top, right, top + b - b * K, right, top + b);
    path.line_to(right, bottom - c);
    path.cubic_to(right, bottom - c + c * K, right - c + c * K, bottom, right - c, bottom);
    path.line_to(left + d, bottom);
    path.cubic_to(left + d - d * K, bottom, left, bottom - d + d * K, left, bottom - d);
    path.line_to(left, top + a);
    path.cubic_to(left, top + a - a * K, left + a - a * K, top, left + a, top);
    path.close();
    path.finish()
}

fn color(rgb: u32) -> Color {
    Color::from_rgba8(rgb as u8, (rgb >> 8) as u8, (rgb >> 16) as u8, 255)
}


/// The screen at (`x`, `y`, `width`, `height`), blurred as GTK's, as a
/// pixmap for
/// `Canvas::set_backdrop`. Taken before the window covering it shows.
pub unsafe fn frosted(x: i32, y: i32, width: i32, height: i32) -> Option<Pixmap> {
    frosted_from(None, x, y, width, height)
}

/// `window` alone, blurred: a sheet opened as another closes must not
/// carry the closing one's fading frame, as a copy of the screen would.
pub unsafe fn frosted_window(window: windows_sys::Win32::Foundation::HWND) -> Option<Pixmap> {
    let mut frame = RECT::default();
    windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(window, &mut frame);
    frosted_from(Some(window), frame.left, frame.top, frame.right - frame.left, frame.bottom - frame.top)
}

unsafe fn frosted_from(window: Option<windows_sys::Win32::Foundation::HWND>, x: i32, y: i32, width: i32, height: i32) -> Option<Pixmap> {
    use windows_sys::Win32::Graphics::Gdi::*;
    if width < 4 || height < 4 {
        return None;
    }
    let screen = GetDC(std::ptr::null_mut());
    let full = CreateCompatibleBitmap(screen, width, height);
    let canvas = CreateCompatibleDC(screen);
    let old = SelectObject(canvas, full as HGDIOBJ);
    // PW_RENDERFULLCONTENT: the window as drawn, nothing over it.
    let printed = window.is_some_and(|window| windows_sys::Win32::Storage::Xps::PrintWindow(window, canvas, 2) != 0);
    if !printed {
        BitBlt(canvas, 0, 0, width, height, screen, x, y, SRCCOPY);
    }
    SelectObject(canvas, old);
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of_val(&info.bmiHeader) as u32;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    let rows = GetDIBits(canvas, full, 0, height as u32, bgra.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
    DeleteObject(full as HGDIOBJ);
    DeleteDC(canvas);
    ReleaseDC(std::ptr::null_mut(), screen);
    if rows == 0 {
        return None;
    }
    // A smooth blur, as GTK's: three box passes each way (about a
    // Gaussian), on the small area a menu covers.
    box_blur(&mut bgra, width as usize, height as usize, 10);
    let mut pixmap = Pixmap::new(width as u32, height as u32)?;
    for (out, bgra) in pixmap.data_mut().chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
        out.copy_from_slice(&[bgra[2], bgra[1], bgra[0], 255]);
    }
    Some(pixmap)
}

/// Three box blurs of `radius` across and down 32-bit pixels.
fn box_blur(pixels: &mut [u8], width: usize, height: usize, radius: usize) {
    if width == 0 || height == 0 {
        return;
    }
    let mut line = Vec::new();
    for _ in 0..3 {
        for y in 0..height {
            blur_line(pixels, y * width * 4, 4, width, radius, &mut line);
        }
        for x in 0..width {
            blur_line(pixels, x * 4, width * 4, height, radius, &mut line);
        }
    }
}

/// One running-sum box blur along `count` pixels from `start`, `step`
/// bytes apart (edges clamp).
fn blur_line(pixels: &mut [u8], start: usize, step: usize, count: usize, radius: usize, line: &mut Vec<[u8; 3]>) {
    line.clear();
    line.extend((0..count).map(|i| {
        let at = start + i * step;
        [pixels[at], pixels[at + 1], pixels[at + 2]]
    }));
    let span = (2 * radius + 1) as u32;
    let get = |i: isize| line[i.clamp(0, count as isize - 1) as usize];
    let mut sum = [0u32; 3];
    for i in -(radius as isize)..=radius as isize {
        let p = get(i);
        for c in 0..3 {
            sum[c] += u32::from(p[c]);
        }
    }
    for i in 0..count {
        let at = start + i * step;
        for c in 0..3 {
            pixels[at + c] = (sum[c] / span) as u8;
        }
        let (add, drop) = (get(i as isize + radius as isize + 1), get(i as isize - radius as isize));
        for c in 0..3 {
            sum[c] = sum[c] + u32::from(add[c]) - u32::from(drop[c]);
        }
    }
}
