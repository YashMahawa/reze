//! GTK's image and diagram appearance (Settings › Appearance › Images &
//! diagrams): the pixel pass GTK's `assets::Look::apply` runs on a picture
//! after it is decoded, ported to plain RGBA bytes. SVGs in Auto and
//! Monochrome are recoloured paint by paint before they are rasterised
//! (`visual::themed`), so the pass leaves those alone.

pub use crate::visual::Mode;

/// What the pass needs: the mode, the page and whether the picture is a
/// drawing (SVG), which Auto always adapts.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Look {
    pub mode: Mode,
    pub dark: bool,
    pub vector: bool,
    pub paper: [u8; 3],
    pub ink: [u8; 3],
}

impl Look {
    pub fn new(figure: crate::visual::Look, vector: bool) -> Self {
        Self { mode: figure.mode, dark: figure.dark, vector, paper: figure.paper, ink: figure.ink }
    }

    /// Whether the pass would change anything; vector drawings in Auto and
    /// Monochrome were already themed as SVG.
    pub fn touches(&self) -> bool {
        match self.mode {
            Mode::Original => false,
            Mode::Invert => self.dark,
            Mode::Auto | Mode::Monochrome => !self.vector,
            Mode::Contrast => true,
        }
    }
}

/// The mode Settings keeps for pictures (`images`) or diagrams
/// (`diagrams`), Auto unless chosen, as GTK reads them.
/// Read once, then kept: every picture asks while laying out.
pub fn mode(vector: bool) -> Mode {
    use std::sync::Mutex;
    static MODES: Mutex<Option<[Mode; 2]>> = Mutex::new(None);
    let mut cached = MODES.lock().unwrap_or_else(|poison| poison.into_inner());
    if CHANGED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        *cached = None;
    }
    let modes = cached.get_or_insert_with(|| {
        let value = crate::theme::load();
        let read = |key: &str| Mode::read(value[key].as_str().unwrap_or("auto"));
        [read("images"), read("diagrams")]
    });
    modes[usize::from(vector)]
}

static CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Keep a new choice for pictures (`images`) or diagrams (`diagrams`).
pub fn set_mode(vector: bool, mode: Mode) {
    let _ = crate::theme::save(if vector { "diagrams" } else { "images" }, serde_json::Value::String(mode.id().into()));
    CHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Whether a Python cell's plots take the theme's colours (`plots`), as
/// unless chosen otherwise, or Matplotlib's own.
pub fn plots_themed() -> bool {
    PLOTS.load(std::sync::atomic::Ordering::Relaxed) == 1 || {
        let themed = crate::theme::load()["plots"].as_str() != Some("original");
        PLOTS.store(u8::from(themed), std::sync::atomic::Ordering::Relaxed);
        themed
    }
}

/// 1 when known to be themed.
static PLOTS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_plots(themed: bool) {
    let _ = crate::theme::save("plots", if themed { "theme" } else { "original" }.into());
    PLOTS.store(u8::from(themed), std::sync::atomic::Ordering::Relaxed);
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Bumped by each new choice.
pub fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

fn lum(pixel: &[u8]) -> u32 {
    (u32::from(pixel[0]) * 54 + u32::from(pixel[1]) * 183 + u32::from(pixel[2]) * 19) / 256
}

/// GTK's `Look::apply` on tightly packed RGBA (`width * 4` per row).
pub fn apply(look: &Look, data: &mut [u8], width: usize, height: usize) {
    if !look.touches() {
        return;
    }
    // Auto recolours diagrams only: photos and screenshots keep their
    // own colours (SVGs are drawings, so they always adapt).
    if look.mode == Mode::Auto && !look.vector && !diagram_like(data, width, height, width * 4) {
        return;
    }
    let (mut light, mut dark) = (0_usize, 0_usize);
    for pixel in data.chunks_exact(4).step_by(67).filter(|pixel| pixel[3] > 200) {
        let grayscale = lum(pixel);
        light += usize::from(grayscale > 180);
        dark += usize::from(grayscale < 76);
    }
    let source_is_dark_paper = dark > light * 4 && dark > data.len() / (4 * 67 * 2);
    let light_diagram =
        look.vector && look.dark && look.mode == Mode::Auto && light > dark * 4 && light > data.len() / (4 * 67 * 2);
    let minimum_ink = (lum(&look.paper) + 100).min(180);
    for pixel in data.chunks_exact_mut(4) {
        if look.mode == Mode::Contrast {
            for channel in 0..3 {
                let alpha = u32::from(pixel[3]);
                let backdrop = if look.dark { 235 } else { 246 };
                pixel[channel] = ((u32::from(pixel[channel]) * alpha + backdrop * (255 - alpha)) / 255) as u8;
            }
            pixel[3] = 255;
            continue;
        }
        if pixel[3] == 0 {
            continue;
        }
        if look.mode == Mode::Invert {
            for channel in &mut pixel[..3] {
                *channel = !*channel;
            }
            continue;
        }
        let maximum = *pixel[..3].iter().max().unwrap();
        let range = maximum - pixel[..3].iter().min().unwrap();
        let original_ink = light_diagram && lum(pixel) < 135;
        let blend = if look.mode == Mode::Monochrome || original_ink && maximum < 105 && range <= 42 {
            255
        } else {
            u32::from(34_u8.saturating_sub(range)) * 255 / 34
        };
        if blend != 0 {
            let tone = if source_is_dark_paper { lum(pixel) } else { 255 - lum(pixel) };
            for (channel, value) in pixel[..3].iter_mut().enumerate() {
                let tinted = (u32::from(look.ink[channel]) * tone + u32::from(look.paper[channel]) * (255 - tone)) / 255;
                *value = ((tinted * blend + u32::from(*value) * (255 - blend)) / 255) as u8;
            }
        }
        if original_ink {
            let current = lum(pixel);
            if current < minimum_ink {
                let amount = minimum_ink - current;
                for value in &mut pixel[..3] {
                    let channel = u32::from(*value);
                    *value = (channel + (255 - channel) * amount / (255 - current)) as u8;
                }
            }
        }
    }
}

/// GTK's `diagram_like`: mostly flat paper (light, dark or transparent), a
/// handful of colours, and almost no grey haze at thumbnail size, where a
/// screenshot's small text and a photo's detail turn grey.
fn diagram_like(data: &[u8], width: usize, height: usize, stride: usize) -> bool {
    if width == 0 || height == 0 || data.len() < (height - 1) * stride + width * 4 {
        return false;
    }
    let spread = |p: &[u8]| p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap();
    let (mut samples, mut light, mut dark, mut opaque) = (0_usize, 0_usize, 0_usize, 0_usize);
    let mut bins = vec![0_u32; 4096];
    for y in (0..height).step_by((height / 120).max(1)) {
        for x in (0..width).step_by((width / 120).max(1)) {
            let p = &data[y * stride + x * 4..][..4];
            samples += 1;
            if p[3] < 128 {
                light += 1;
                dark += 1;
                continue;
            }
            opaque += 1;
            if spread(p) <= 24 {
                let tone = lum(p);
                light += usize::from(tone >= 225);
                dark += usize::from(tone < 40);
            }
            bins[usize::from(p[0] >> 4) << 8 | usize::from(p[1] >> 4) << 4 | usize::from(p[2] >> 4)] += 1;
        }
    }
    if (light.max(dark) as f64) < 0.6 * samples as f64 {
        return false;
    }
    bins.sort_unstable_by(|a, b| b.cmp(a));
    if f64::from(bins[..8].iter().sum::<u32>()) < 0.85 * opaque as f64 {
        return false;
    }
    let columns = width.min(160);
    let rows = (height * columns / width).max(1);
    let backdrop = if light >= dark { 255 } else { 0 };
    let mut cells = vec![[0_u32; 4]; columns * rows];
    for y in 0..height {
        let row = y * rows / height * columns;
        for x in 0..width {
            let p = &data[y * stride + x * 4..][..4];
            let cell = &mut cells[row + x * columns / width];
            let alpha = u32::from(p[3]);
            for channel in 0..3 {
                cell[channel] += (u32::from(p[channel]) * alpha + backdrop * (255 - alpha)) / 255;
            }
            cell[3] += 1;
        }
    }
    let grey = cells
        .iter()
        .filter(|cell| cell[3] > 0)
        .map(|cell| [0, 1, 2, 3].map(|i| (cell[i] / cell[3].max(1)).min(255) as u8))
        .filter(|p| (60..=215).contains(&lum(p)) && spread(p) <= 30)
        .count();
    (grey as f64) < 0.066 * (columns * rows) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(mode: Mode, dark: bool, vector: bool) -> Look {
        Look { mode, dark, vector, paper: if dark { [20, 18, 16] } else { [255, 255, 255] }, ink: if dark { [240, 200, 160] } else { [60, 40, 20] } }
    }

    /// A black-on-white line drawing: white paper with a few black strokes.
    fn drawing() -> (Vec<u8>, usize, usize) {
        let (w, h) = (120, 80);
        let mut data = vec![255_u8; w * h * 4];
        for x in 10..110 {
            for y in [20, 40, 60] {
                data[(y * w + x) * 4..][..3].copy_from_slice(&[0, 0, 0]);
            }
        }
        (data, w, h)
    }

    #[test]
    fn original_and_light_invert_leave_pixels() {
        let (data, w, h) = drawing();
        for l in [look(Mode::Original, true, false), look(Mode::Invert, false, false)] {
            let mut copy = data.clone();
            apply(&l, &mut copy, w, h);
            assert_eq!(copy, data);
        }
    }

    #[test]
    fn invert_in_dark_flips() {
        let (mut data, w, h) = drawing();
        apply(&look(Mode::Invert, true, false), &mut data, w, h);
        assert_eq!(&data[..3], &[0, 0, 0]);
    }

    #[test]
    fn auto_puts_a_drawing_on_dark_paper() {
        let (mut data, w, h) = drawing();
        apply(&look(Mode::Auto, true, false), &mut data, w, h);
        // White paper becomes the page's dark paper.
        assert_eq!(&data[..3], &[20, 18, 16]);
    }

    #[test]
    fn contrast_fills_transparency() {
        let mut data = vec![0_u8; 4 * 4 * 4];
        apply(&look(Mode::Contrast, true, false), &mut data, 4, 4);
        assert_eq!(&data[..4], &[235, 235, 235, 255]);
    }
}

#[test]
fn dark_diagram_labels_contrast_with_their_local_nodes() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 80">
        <rect x="5" y="5" width="100" height="60" fill="#f97316"/>
        <rect x="125" y="5" width="100" height="60" fill="#14b8a6"/>
        <text x="55" y="40" fill="#454545" text-anchor="middle">Input</text>
        <text x="175" y="40" fill="#454545" text-anchor="middle">Output</text>
    </svg>"##;
    let (_, report) = crate::svg_theme::adapt_report(svg, [22, 18, 25], [240, 235, 248], false).unwrap();
    let labels: Vec<_> = report.iter().filter(|check| check.what == "text").collect();
    assert_eq!(labels.len(), 2);
    for label in labels {
        assert!(label.contrast >= 4.5, "{label:?}");
    }
}
