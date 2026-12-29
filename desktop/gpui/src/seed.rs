//! From the 0.8 GTK app's `seed.rs`, so a seed accent
//! gives the same Material colours on macOS. Keep the two in step.
#![allow(dead_code)]

//! Custom theme colour: HCT (CAM16 hue and chroma, L* tone) and the scheme a
//! seed gives, ported from the Android build's `SeedColor.kt` and
//! `StudyPalette.kt` (themselves ports of Google's Material Color Utilities
//! Cam16 and HctSolver), so a seed looks the same on every platform.

use reze_document::seed_color::roles;
pub(super) use reze_document::seed_color::{primary_tone, solve, Hct, Rgb};
#[cfg(test)]
use reze_document::seed_color::tone_contrast;

/// "#rrggbb" seed accent, or `None` for the named accents.
pub(super) fn seed_of(accent: &str) -> Option<Rgb> {
    let hex = accent.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

pub(super) fn hex(rgb: Rgb) -> String {
    format!("#{:06x}", rgb & 0xff_ffff)
}

/// The Material roles the app paints with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Scheme {
    pub(super) primary: Rgb,
    pub(super) on_primary: Rgb,
    pub(super) primary_container: Rgb,
    pub(super) on_primary_container: Rgb,
    pub(super) secondary_container: Rgb,
    pub(super) on_secondary_container: Rgb,
    pub(super) tertiary: Rgb,
    pub(super) on_tertiary: Rgb,
    pub(super) tertiary_container: Rgb,
    pub(super) on_tertiary_container: Rgb,
    pub(super) surface: Rgb,
    pub(super) on_surface: Rgb,
    pub(super) on_surface_variant: Rgb,
    pub(super) outline: Rgb,
    pub(super) outline_variant: Rgb,
    pub(super) surface_low: Rgb,
    pub(super) surface_high: Rgb,
}

/// The roles of a seed's scheme (the shared `seed_color::roles`) the app uses.
pub(super) fn tonal_spot(seed: Hct, dark: bool) -> Scheme {
    let roles = roles(seed, dark);
    let role = |index: usize| roles[index];
    Scheme {
        primary: role(0),
        on_primary: role(1),
        primary_container: role(2),
        on_primary_container: role(3),
        secondary_container: role(7),
        on_secondary_container: role(8),
        tertiary: role(9),
        on_tertiary: role(10),
        tertiary_container: role(11),
        on_tertiary_container: role(12),
        surface: role(15),
        on_surface: role(16),
        on_surface_variant: role(18),
        outline: role(26),
        outline_variant: role(27),
        surface_low: role(34),
        surface_high: role(32),
    }
}

// ── Compose colour helpers: Oklab lerp and WCAG luminance ──────────────────

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn unit(rgb: Rgb) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from((rgb >> shift) & 255) / 255.0)
}

fn pack(c: [f64; 3]) -> Rgb {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (byte(c[0]) << 16) | (byte(c[1]) << 8) | byte(c[2])
}

fn oklab(rgb: Rgb) -> [f64; 3] {
    let [r, g, b] = unit(rgb).map(srgb_to_linear);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

fn from_oklab([l, a, b]: [f64; 3]) -> Rgb {
    let l_ = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m_ = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s_ = (l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    pack([
        4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
        -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
        -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_,
    ]
    .map(linear_to_srgb))
}

/// Compose's `lerp(Color, Color, t)`, which mixes in Oklab.
pub(super) fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let (x, y) = (oklab(a), oklab(b));
    from_oklab([0, 1, 2].map(|i| x[i] + (y[i] - x[i]) * t))
}

pub(super) fn luminance(rgb: Rgb) -> f64 {
    let [r, g, b] = unit(rgb).map(srgb_to_linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub(super) fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

const WHITE: Rgb = 0xffffff;
const BLACK: Rgb = 0x000000;

/// Android's `keepSeedReadable`: primary and on-primary at 4.5:1 after the
/// paper tint.
fn keep_readable(scheme: Scheme, dark: bool) -> Scheme {
    let surfaces = [scheme.surface, scheme.surface_low, scheme.surface_high];
    let mut primary = scheme.primary;
    let hct = Hct::of(primary);
    let mut tone = hct.tone;
    while surfaces.iter().any(|&s| contrast(primary, s) < 4.5) && (1.0..=99.0).contains(&tone) {
        tone += if dark { 1.0 } else { -1.0 };
        primary = solve(hct.hue, hct.chroma, tone);
    }
    let on_primary = if contrast(scheme.on_primary, primary) >= 4.5 {
        scheme.on_primary
    } else if contrast(WHITE, primary) >= contrast(0x111111, primary) {
        WHITE
    } else {
        0x111111
    };
    Scheme { primary, on_primary, ..scheme }
}

/// The colours a seed gives on screen.
pub(super) fn colors(seed: Rgb, dark: bool) -> Scheme {
    // Material 3 TonalSpot as specified: near-neutral surfaces (chroma 6 at
    // tones 98/96/92 in light, 6/10/17 in dark) and the colour in the
    // primary roles, so pages stay calm and the accent carries the hue.
    keep_readable(tonal_spot(Hct::of(seed), dark), dark)
}

/// A palette role (the names `appearance.rs` uses) as "#rrggbb".
pub(super) fn role(seed: Rgb, dark: bool, role: &str) -> Option<String> {
    thread_local! {
        static LAST: std::cell::Cell<Option<(Rgb, bool, Scheme)>> = const { std::cell::Cell::new(None) };
    }
    let s = LAST.with(|last| match last.get() {
        Some((known, mode, scheme)) if known == seed && mode == dark => scheme,
        _ => {
            let scheme = colors(seed, dark);
            last.set(Some((seed, dark, scheme)));
            scheme
        }
    });
    Some(hex(match role {
        "surface" => s.surface,
        "surface-low" => s.surface_low,
        "surface-high" => s.surface_high,
        "outline" => s.outline_variant,
        "text" => s.on_surface,
        "muted" => s.on_surface_variant,
        "primary" => s.primary,
        "on-primary" => s.on_primary,
        "primary-container" => s.primary_container,
        "on-primary-container" => s.on_primary_container,
        "secondary-container" => s.secondary_container,
        "on-secondary-container" => s.on_secondary_container,
        "tertiary" => s.tertiary,
        "on-tertiary" => s.on_tertiary,
        "tertiary-container" => s.tertiary_container,
        "on-tertiary-container" => s.on_tertiary_container,
        _ => return None,
    }))
}

/// Seeds offered as one-tap starting points, as Android: the built-in
/// accents, then a few more hues.
pub(super) const SUGGESTED: [&str; 9] =
    ["#386aaf", "#7255a5", "#a34569", "#996300", "#386a57", "#00696e", "#b3261e", "#6750a4", "#5b6300"];

/// A seed near a colour, at the tone Material uses for light primaries.
pub(super) fn near(rgb: Rgb) -> Rgb {
    let hct = Hct::of(rgb);
    solve(hct.hue, hct.chroma.max(16.0), 40.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance
    }

    #[test]
    fn hct_round_trips_srgb() {
        for rgb in [0x6750a4, 0x386aaf, 0xb3261e, 0x00696e, 0xffffff, 0x000000, 0x808080, 0xff0000, 0x00ff00, 0x0000ff] {
            let hct = Hct::of(rgb);
            let back = solve(hct.hue, hct.chroma, hct.tone);
            let diff = [16, 8, 0].map(|s| ((rgb >> s) & 255) as i32 - ((back >> s) & 255) as i32);
            assert!(diff.iter().all(|d| d.abs() <= 1), "{rgb:06x} -> {back:06x} ({hct:?})");
        }
    }

    #[test]
    fn hct_matches_material_reference_values() {
        // Values from Material Color Utilities (materialyoucolor).
        let hct = Hct::of(0x6750a4);
        assert!(close(hct.hue, 298.981, 0.01) && close(hct.chroma, 47.857, 0.01) && close(hct.tone, 40.083, 0.01), "{hct:?}");
        let red = Hct::of(0xff0000);
        assert!(close(red.hue, 27.408, 0.01) && close(red.chroma, 113.358, 0.01) && close(red.tone, 53.233, 0.01), "{red:?}");
        for (hue, chroma, tone, expected) in [
            (282.8, 200.0, 50.0, 0x5a64ff),
            (30.0, 100.0, 90.0, 0xffdad3),
            (250.0, 36.0, 40.0, 0x31628d),
            (120.0, 3.0, 98.0, 0xfcf9f3),
            (90.0, 40.0, 40.0, 0x755b00),
            (200.0, 120.0, 70.0, 0x00bec3),
        ] {
            assert_eq!(solve(hue, chroma, tone), expected, "{hue} {chroma} {tone}");
        }
    }

    #[test]
    fn tonal_spot_palettes_follow_android_rules() {
        // A seed with chroma 36: TonalSpot surfaces, a Vibrant-turned secondary (20 at +18°) and tertiary 28 at +60°.
        let seed = Hct { hue: 250.0, chroma: 36.0, tone: 40.0 };
        let light = tonal_spot(seed, false);
        assert_eq!(light.surface, solve(250.0, 6.0, 98.0));
        assert_eq!(light.surface_low, solve(250.0, 7.5, 96.0));
        assert_eq!(light.surface_high, solve(250.0, 9.0, 92.0));
        assert_eq!(light.primary_container, solve(250.0, 36.0, 90.0));
        assert_eq!(light.secondary_container, solve(268.0, 20.0, 90.0));
        assert_eq!(light.tertiary, solve(310.0, 28.0, 40.0));
        assert_eq!(light.outline_variant, solve(250.0, 8.0, 80.0));
        let dark = tonal_spot(seed, true);
        assert_eq!(dark.surface, solve(250.0, 6.0, 6.0));
        assert_eq!(dark.surface_high, solve(250.0, 9.0, 17.0));
        assert_eq!(dark.on_surface_variant, solve(250.0, 8.0, 80.0));
        // High chroma: secondary at most 32, tertiary 40, neutral 6, variant 8, light containers 36.
        let vivid = tonal_spot(Hct { hue: 30.0, chroma: 100.0, tone: 50.0 }, false);
        assert_eq!(vivid.secondary_container, solve(48.0, 32.0, 90.0));
        assert_eq!(vivid.tertiary, solve(90.0, 40.0, 40.0));
        assert_eq!(vivid.surface, solve(30.0, 6.0, 98.0));
        assert_eq!(vivid.outline_variant, solve(30.0, 8.0, 80.0));
        assert_eq!(vivid.primary_container, solve(30.0, 36.0, 90.0));
        // Low chroma scales: C/6 neutral, 2C/9 neutral variant, 20C/36 secondary.
        let soft = tonal_spot(Hct { hue: 120.0, chroma: 18.0, tone: 40.0 }, false);
        assert_eq!(soft.surface, solve(120.0, 3.0, 98.0));
        assert_eq!(soft.outline_variant, solve(120.0, 4.0, 80.0));
        assert_eq!(soft.secondary_container, solve(132.0, 10.0, 90.0));
        assert_eq!(soft.tertiary, solve(180.0, 14.0, 40.0));
    }

    #[test]
    fn primary_tone_reaches_four_point_five_to_one() {
        for tone in [0.0, 10.0, 25.0, 40.0, 50.0, 60.0, 75.0, 90.0, 100.0] {
            let light = primary_tone(tone, false);
            assert!(tone_contrast(light, 90.0) >= 4.5, "light {tone} -> {light}");
            assert!(light <= 60.0 && light <= tone.max(10.0));
            let dark = primary_tone(tone, true);
            assert!(tone_contrast(dark, 22.0) >= 4.5 && tone_contrast(dark, 20.0) >= 4.5, "dark {tone} -> {dark}");
            assert!(dark >= 60.0);
        }
        // A seed that is already legible keeps its tone.
        assert_eq!(primary_tone(40.0, false), 40.0);
        assert_eq!(primary_tone(75.0, true), 75.0);
        // One that isn't moves no further than it must: an orange stays
        // orange on a dark page, not a pale cream.
        assert!((60.0..66.0).contains(&primary_tone(40.0, true)));
    }

    #[test]
    fn the_applied_primary_is_recognisably_the_chosen_colour() {
        for chosen in [0xff5722, 0xffc107, 0xe91e63, 0x2196f3, 0x4caf50, 0x9c27b0, 0x00bcd4, 0xc42424, 0x386aaf] {
            let seed = Hct::of(chosen);
            for dark in [false, true] {
                let applied = Hct::of(colors(chosen, dark).primary);
                let turn = (applied.hue - seed.hue).abs();
                assert!(turn.min(360.0 - turn) < 4.0, "{chosen:06x} dark={dark}: hue {} -> {}", seed.hue, applied.hue);
                assert!((applied.tone - seed.tone).abs() < 1.5 || (applied.tone < 66.0 && dark) || (applied.tone > 40.0 && !dark), "{chosen:06x} dark={dark}: tone {} -> {}", seed.tone, applied.tone);
            }
        }
    }

    #[test]
    fn every_suggested_seed_is_readable_in_both_themes() {
        for seed in SUGGESTED.iter().map(|hex| seed_of(hex).unwrap()).chain([0xffff00, 0x00ffff, 0xffffff, 0x101010, 0x7fff00]) {
            for dark in [false, true] {
                let s = colors(seed, dark);
                for surface in [s.surface, s.surface_low, s.surface_high] {
                    assert!(contrast(s.primary, surface) >= 4.5, "{seed:06x} dark={dark} primary");
                    assert!(contrast(s.on_surface, surface) >= 4.5, "{seed:06x} dark={dark} text");
                    assert!(contrast(s.on_surface_variant, surface) >= 4.5, "{seed:06x} dark={dark} muted");
                }
                assert!(contrast(s.on_primary, s.primary) >= 4.5, "{seed:06x} dark={dark} on-primary");
                assert!(contrast(s.on_primary_container, s.primary_container) >= 4.5, "{seed:06x} dark={dark} container");
            }
        }
    }

    #[test]
    fn oklab_mix_matches_compose() {
        assert_eq!(mix(0xff0000, 0x0000ff, 0.0), 0xff0000);
        assert_eq!(mix(0xff0000, 0x0000ff, 1.0), 0x0000ff);
        // Oklab mid-grey of black and white is lighter than the sRGB midpoint.
        let grey = mix(0x000000, 0xffffff, 0.5);
        assert!((grey >> 16) & 255 > 0x60 && (grey >> 16) & 255 < 0x66, "{grey:06x}");
    }

    #[test]
    fn hex_parsing() {
        assert_eq!(seed_of("#386aaf"), Some(0x386aaf));
        assert_eq!(seed_of("#38AAFF"), Some(0x38aaff));
        assert_eq!(seed_of("blue"), None);
        assert_eq!(seed_of("#12345"), None);
        assert_eq!(seed_of("#12345g"), None);
        assert_eq!(hex(0x0a0b0c), "#0a0b0c");
    }
}
