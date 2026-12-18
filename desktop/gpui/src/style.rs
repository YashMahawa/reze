//! The reading size, shared by Read, the editor and figures.

/// The reading text's size in pixels before zoom: GTK's 18 pt reading
/// size, by Settings › Reading › Text size.
pub fn body_size() -> f32 {
    19.0 * crate::reading::text_percent() as f32 / 100.0
}

/// The same size in points, as the AppKit app's `style::body` (used by
/// the figure sizing shared with it).
#[allow(dead_code)]
pub fn body() -> f64 {
    f64::from(body_size())
}
