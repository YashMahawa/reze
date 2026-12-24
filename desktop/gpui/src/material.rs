//! Reze's palette as a Material 3 theme for `gpui-material-components`
//! (buttons, chips, switches, sliders, menus and their motion): the
//! tonal scheme from the accent's seed, with Reze's own roles laid over it
//! so the controls match the page, Manrope type, and the Expressive or
//! Standard motion scheme as Settings › Appearance chooses.

use gpui::{App, Hsla, Window};
use gpui_material_theme::{Appearance, Argb, ColorRole, Direction, FontFamilies, MaterialTheme, MotionScheme, Typography};

use crate::palette::Palette;

fn argb(color: Hsla) -> Argb {
    let [r, g, b] = Palette::bytes(color);
    Argb::from_rgb(r, g, b)
}

fn direction(rtl: bool) -> Direction {
    if rtl { Direction::Rtl } else { Direction::Ltr }
}

pub fn theme(palette: &Palette) -> MaterialTheme {
    let appearance = if palette.dark { Appearance::Dark } else { Appearance::Light };
    let mut theme = MaterialTheme::from_seed(argb(palette.primary), appearance, 0.0);
    let colors = &mut theme.colors;
    for (role, color) in [
        (ColorRole::Primary, palette.primary),
        (ColorRole::OnPrimary, palette.on_primary),
        (ColorRole::PrimaryContainer, palette.primary_container),
        (ColorRole::OnPrimaryContainer, palette.on_primary_container),
        (ColorRole::SecondaryContainer, palette.secondary_container),
        (ColorRole::OnSecondaryContainer, palette.on_secondary_container),
        (ColorRole::Tertiary, palette.tertiary),
        (ColorRole::Surface, palette.surface),
        (ColorRole::Background, palette.surface),
        (ColorRole::OnSurface, palette.text),
        (ColorRole::OnBackground, palette.text),
        (ColorRole::OnSurfaceVariant, palette.muted),
        (ColorRole::OutlineVariant, palette.outline),
        (ColorRole::SurfaceContainerLow, palette.surface_low),
        (ColorRole::SurfaceContainer, palette.surface_low),
        (ColorRole::SurfaceContainerHigh, palette.surface_high),
        (ColorRole::SurfaceContainerHighest, palette.surface_high),
        (ColorRole::InverseSurface, palette.text),
        (ColorRole::InverseOnSurface, palette.surface_high),
    ] {
        colors.set_color(role, argb(color));
    }
    // Accessibility › Strong focus rings. The controls draw their 3 dp
    // keyboard ring in Secondary (only rings use it in the controls Reze
    // shows); with the switch on it is the opaque accent, GTK's
    // `outline: 3px solid @reze_accent`.
    if crate::theme::strong_focus() {
        colors.set_color(ColorRole::Secondary, argb(palette.primary));
    }
    let reading = crate::fonts::READING;
    let families = || FontFamilies::new(reading, [crate::fonts::SANS, crate::fonts::EMOJI]);
    let mut typography = Typography::default();
    typography.brand = families();
    typography.plain = families();
    // Reze's type scale, grown by Accessibility › Interface text size.
    theme.typography = typography.with_text_scale(crate::theme::text_scale() as f32 * crate::theme::CONTROLS);
    theme.motion = if crate::theme::expressive() { MotionScheme::Expressive } else { MotionScheme::Standard };
    // The controls mirror themselves (sliders, switches, menus) as GTK's
    // widgets do in a right-to-left interface.
    theme.layout.direction = direction(crate::i18n::rtl());
    theme
}

fn tooltips(palette: &Palette, cx: &mut App) {
    cx.set_global(crate::tooltip::Colors { ground: palette.text, ink: palette.surface_high });
}

/// Install Reze's theme before the first window opens.
pub fn init(palette: &Palette, cx: &mut App) {
    tooltips(palette, cx);
    gpui_material_foundation::MaterialRoot::init(theme(palette), cx);
}

/// Give `window`'s controls `palette` (its scheme can differ from another window's).
pub fn apply(palette: &Palette, window: &mut Window, cx: &mut App) {
    #[cfg(windows)]
    crate::glass::follow_scheme(palette.dark, window);
    tooltips(palette, cx);
    gpui_material_foundation::set_window_material_theme(Some(theme(palette)), window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_follow_the_interface_direction() {
        assert_eq!(direction(true), Direction::Rtl);
        assert_eq!(direction(false), Direction::Ltr);
    }
}
