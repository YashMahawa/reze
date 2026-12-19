//! Reading choices, as GTK's Settings › Reading: the reading font (Manrope
//! unless another family is chosen), the reading width (the page's share
//! of the pane, 50–150 %) and the centre lock. Saved with the appearance
//! (`readingFont`, `readingWidth`, `centerLock`).

use serde_json::Value;

pub const DEFAULT_WIDTH: f64 = 90.0;
pub const WIDTH_RANGE: (f64, f64) = (50.0, 150.0);

/// The chosen reading family; `None` is Manrope.
pub fn family(value: &Value) -> Option<String> {
    value["readingFont"].as_str().map(str::trim).filter(|name| !name.is_empty() && name.len() <= 200).map(str::to_owned)
}

/// The reading width in percent of the pane.
pub fn width(value: &Value) -> f64 {
    value["readingWidth"].as_f64().filter(|w| (WIDTH_RANGE.0..=WIDTH_RANGE.1).contains(w)).unwrap_or(DEFAULT_WIDTH)
}

/// Whether the zoomed page stays centred (on unless turned off).
pub fn center_lock(value: &Value) -> bool {
    value["centerLock"].as_bool().unwrap_or(true)
}

thread_local! {
    static CENTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static SPEED: std::cell::Cell<f32> = const { std::cell::Cell::new(1.25) };
    static WIDTH: std::cell::Cell<f64> = const { std::cell::Cell::new(DEFAULT_WIDTH) };
    static FAMILY: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static TEXT: std::cell::Cell<f64> = const { std::cell::Cell::new(100.0) };
    static LINE: std::cell::Cell<f64> = const { std::cell::Cell::new(DEFAULT_LINE) };
}

/// GTK's Reading › Text size: 50–200% of the size fitted to the screen.
pub const TEXT_RANGE: (f64, f64) = (50.0, 200.0);
/// GTK's Reading › Vertical spacing: the running text's leading, in ems.
pub const LINE_RANGE: (f64, f64) = (1.15, 2.2);
pub const DEFAULT_LINE: f64 = 1.65;

pub fn text_percent_of(value: &Value) -> f64 {
    value["textSize"].as_f64().filter(|p| (TEXT_RANGE.0..=TEXT_RANGE.1).contains(p)).unwrap_or(100.0)
}

pub fn line_height_of(value: &Value) -> f64 {
    value["lineHeight"].as_f64().filter(|l| (LINE_RANGE.0..=LINE_RANGE.1).contains(l)).unwrap_or(DEFAULT_LINE)
}

/// The chosen text size, in percent.
pub fn text_percent() -> f64 {
    TEXT.with(std::cell::Cell::get)
}

/// The chosen leading for running text.
pub fn line_height() -> f64 {
    LINE.with(std::cell::Cell::get)
}

/// Take the saved choices for the reading text drawn from now on.
pub fn apply(value: &Value) {
    CENTERED.with(|slot| slot.set(center_lock(value)));
    SPEED.with(|slot| slot.set(speed_percent(value) as f32 / 100.0));
    WIDTH.with(|slot| slot.set(width(value)));
    FAMILY.with(|slot| *slot.borrow_mut() = family(value));
    TEXT.with(|text| text.set(text_percent_of(value)));
    LINE.with(|line| line.set(line_height_of(value)));
}

/// The chosen reading family, when it is not Manrope.
pub fn chosen_family() -> Option<String> {
    FAMILY.with(|slot| slot.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn choices_fall_back_to_gtk_defaults() {
        assert_eq!(family(&json!({})), None);
        assert_eq!(family(&json!({"readingFont": "  Georgia "})), Some("Georgia".into()));
        assert_eq!(family(&json!({"readingFont": ""})), None);
        assert_eq!(width(&json!({})), 90.0);
        assert_eq!(width(&json!({"readingWidth": 120})), 120.0);
        assert_eq!(width(&json!({"readingWidth": 400})), 90.0);
        assert!(center_lock(&json!({})));
        assert!(!center_lock(&json!({"centerLock": false})));
    }
}


pub fn column_share() -> f32 {
    WIDTH.with(std::cell::Cell::get) as f32 / 100.0
}

pub fn speed_percent(value: &Value) -> f64 {
    let value = value["touchpadScrollSpeed"].as_f64().unwrap_or(125.0).clamp(50.0, 500.0);
    let step = if value <= 150.0 { 5.0 } else { 25.0 };
    (value / step).round() * step
}

pub fn touchpad_speed() -> f32 {
    SPEED.with(std::cell::Cell::get)
}

#[test]
fn touchpad_speed_matches_gtk_steps() {
    for (input, expected) in [(5,50), (122,120), (163,175), (222,225), (600,500)] {
        assert_eq!(speed_percent(&serde_json::json!({"touchpadScrollSpeed":input})), expected as f64);
    }
}

pub fn centered() -> bool {
    CENTERED.with(std::cell::Cell::get)
}
