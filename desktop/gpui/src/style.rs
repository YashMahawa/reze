//! Monitor-relative type, using the same logical pixels as GTK.
/// Reading › Text size of the screen base, grown by the desktop's text
/// scaling as GTK's `ReadingFont::size` (not by Interface text size).
pub fn body_size(logical_height: f32) -> f32 {
    screen_base(logical_height) * crate::reading::text_percent() as f32 / 100.0 * crate::theme::system_text_scale() as f32
}

fn screen_base(height: f32) -> f32 {
    (80.0 / 3.0) * (height / 900.0).clamp(0.85, 2.0)
}

/// The logical height of the screen last drawn on, for callers without a
/// window (GTK's `screen_base`).
static SCREEN_HEIGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(900);

pub fn screen_height() -> f32 {
    SCREEN_HEIGHT.load(std::sync::atomic::Ordering::Relaxed) as f32
}

pub fn set_screen_height(height: f32) {
    SCREEN_HEIGHT.store(height.round() as u32, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(target_os = "macos")]
pub fn body() -> f64 {
    f64::from(body_size(SCREEN_HEIGHT.load(std::sync::atomic::Ordering::Relaxed) as f32))
}

#[test]
fn reading_size_tracks_logical_display_height_with_gtk_limits() {
    assert_eq!(screen_base(1080.0), 32.0);
    assert_eq!(screen_base(2160.0), screen_base(1800.0));
    assert_eq!(screen_base(600.0), screen_base(765.0));
}
