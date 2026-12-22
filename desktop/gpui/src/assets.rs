//! The app's bundled assets for GPUI: the shared icon set.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS.iter().find(|(name, _)| *name == path).map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(ICONS.iter().filter(|(name, _)| name.starts_with(path)).map(|(name, _)| SharedString::from(*name)).collect())
    }
}

#[test]
fn bundled_icons_paint_at_multiple_pixel_densities() {
    for required in ["Minus", "Plus", "Export", "SidebarClosed", "GearSix", "X", "File", "MagnifyingGlass", "More", "ArrowBack", "ArrowForward", "CaretDown", "ContentCopy"] {
        assert!(Assets.load(&format!("icons/{required}.svg")).unwrap().is_some(), "{required}");
    }
    for &(name, bytes) in ICONS {
        let tree = resvg::usvg::Tree::from_data(bytes, &Default::default()).unwrap_or_else(|_| panic!("{name}"));
        for side in [22, 33, 44, 66] {
            let mut raster = resvg::tiny_skia::Pixmap::new(side, side).unwrap();
            let factor = side as f32 / tree.size().width().max(tree.size().height());
            let transform = resvg::tiny_skia::Transform::from_scale(factor, factor);
            resvg::render(&tree, transform, &mut raster.as_mut());
            assert!(raster.pixels().iter().any(|pixel| pixel.alpha() > 64), "{name} at {side}px");
        }
    }
}
