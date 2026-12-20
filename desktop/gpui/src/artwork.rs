//! Embedded theme artwork. Share decoded pixels between areas and tabs,
//! keeping no disk copies or references after the palette is released.
use base64::Engine;
use gpui::{
    canvas, point, prelude::*, px, size, Bounds, ContentMask, Hsla, Pixels, RenderImage, Window,
};
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Artwork {
    pub reader: Option<Layer>,
    pub sidebar: Option<Layer>,
    pub toolbar: Option<Layer>,
}

#[derive(Clone)]
pub struct Layer {
    image: Arc<Picture>,
    contain: bool,
    opacity: f32,
    anchor: (f32, f32),
}

struct Picture {
    frame: Arc<RenderImage>,
    width: f32,
    height: f32,
}

impl std::fmt::Debug for Layer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Artwork")
            .field(&self.anchor)
            .field(&self.opacity)
            .finish()
    }
}

impl PartialEq for Layer {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.image, &other.image)
            && self.anchor == other.anchor
            && self.opacity == other.opacity
            && self.contain == other.contain
    }
}

fn decode(data: &str) -> Option<Picture> {
    if data.len() > 700_000 {
        return None;
    }
    let (header, bytes) = data.split_once(',')?;
    if !header.starts_with("data:image/") || !header.ends_with(";base64") {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(bytes)
        .ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let image = if image.width() > 1440 || image.height() > 960 {
        image.thumbnail(1440, 960)
    } else {
        image
    };
    Some(Picture {
        width: image.width() as f32,
        height: image.height() as f32,
        frame: crate::pictures::frame(image.into_rgba8()),
    })
}

impl Artwork {
    pub fn resolve(value: &Value, scheme: &str) -> Self {
        let theme = crate::theme::theme(value);
        let areas = &crate::theme::variant(value, scheme)["artwork"];
        let mut cache = std::collections::HashMap::new();
        let mut layer = |area: &str| {
            let art = &areas[area];
            let opacity = art["opacity"].as_f64().unwrap_or(0.06).clamp(0.0, 0.25) as f32;
            if opacity == 0.0 {
                return None;
            }
            let id = art["image"].as_str()?;
            let data = match id.strip_prefix("asset:") {
                Some(key) => theme["assets"][key].as_str()?,
                None => id,
            };
            let image = cache
                .entry(data)
                .or_insert_with(|| decode(data).map(Arc::new))
                .clone()?;
            let pos = art["position"].as_str().unwrap_or("center");
            let anchor = (
                if pos.ends_with("left") {
                    0.0
                } else if pos.ends_with("right") {
                    1.0
                } else {
                    0.5
                },
                if pos.starts_with("top") {
                    0.0
                } else if pos.starts_with("bottom") {
                    1.0
                } else {
                    0.5
                },
            );
            Some(Layer {
                image,
                anchor,
                opacity,
                contain: art["fit"] == "contain",
            })
        };
        Self {
            reader: layer("reader"),
            sidebar: layer("sidebar"),
            toolbar: layer("toolbar"),
        }
    }
}

impl Layer {
    fn placement(&self, area: Bounds<Pixels>) -> Bounds<Pixels> {
        let (width, height) = (f32::from(area.size.width), f32::from(area.size.height));
        let (x, y) = (width / self.image.width, height / self.image.height);
        let scale = if self.contain { x.min(y) } else { x.max(y) };
        let (w, h) = (self.image.width * scale, self.image.height * scale);
        Bounds::new(
            point(
                area.left() + px((width - w) * self.anchor.0),
                area.top() + px((height - h) * self.anchor.1),
            ),
            size(px(w), px(h)),
        )
    }

    pub fn paint(&self, area: Bounds<Pixels>, surface: Hsla, window: &mut Window) {
        let placed = self.placement(area);
        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            let _ = window.paint_image(
                placed,
                placed,
                Default::default(),
                self.image.frame.clone(),
                0,
                false,
            );
            window.paint_quad(gpui::fill(
                area,
                crate::palette::Palette::alpha(surface, 1.0 - self.opacity),
            ));
        });
    }

    pub fn backdrop(&self, surface: Hsla) -> impl IntoElement + use<> {
        let layer = self.clone();
        canvas(
            |_, _, _| (),
            move |area, _, window, _| layer.paint(area, surface, window),
        )
        .absolute()
        .inset_0()
    }
}

#[test]
fn cats_share_one_bitmap_and_stay_in_bounds() {
    let theme: Value = serde_json::from_str(include_str!(
        "../../../public/themes/lazy-sunday-cats.supermd-theme.json"
    ))
    .unwrap();
    let value = serde_json::json!({"theme":theme});
    let art = Artwork::resolve(&value, "dark");
    let mut layer = art.reader.unwrap();
    assert!(Arc::ptr_eq(&layer.image, &art.sidebar.unwrap().image));
    assert!(Arc::ptr_eq(&layer.image, &art.toolbar.unwrap().image));
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(634.), px(74.)));
    assert!(layer.placement(bounds).size.height >= bounds.size.height);
    layer.contain = true;
    assert!(layer.placement(bounds).size.width <= bounds.size.width);
    assert!(decode("https://example.invalid/picture").is_none());
}
