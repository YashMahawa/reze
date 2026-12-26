//! Appearance settings, read from and written to the same file and schema as
//! the GTK app (`desktop/linux-gtk/src/appearance.rs`): `native-gtk-theme.json`
//! in Reze's config folder: `~/Library/Application Support/reze` on macOS
//! and `~/.config/reze` on Linux, the folders the AppKit and GTK apps use,
//! so the GPUI app shares their choices.
//!
//! Adapted from `desktop/macos-native/src/theme.rs` (AppKit parts left out). The keys are `scheme` (system,
//! light, dark or black), `accent` (a named accent, a palette, `system` or a
//! `#rrggbb` seed) and `theme` (a custom theme document, which wins).
//!
//! `REZE_CONFIG_DIR` points at another folder, for tests and the probe.

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

use crate::seed::{self, Rgb};

const FILE: &str = "native-gtk-theme.json";
const LIMIT: u64 = 2 * 1024 * 1024 + 256;

/// Theme choices in Settings order, as the GTK app offers them.
pub const SCHEMES: [(&str, &str); 4] =
    [("system", "System"), ("light", "Light"), ("dark", "Dark"), ("black", "Pure black")];

/// Theme colours in Settings order, as the GTK app offers them, ending with a
/// custom seed whose picker opens under the swatches.
pub const ACCENTS: [(&str, &str); 11] = [
    ("system", "System accent"),
    ("red", "Reze red"),
    ("blue", "Blue"),
    ("green", "Green"),
    ("violet", "Violet"),
    ("blueprint", "Blueprint"),
    ("lagoon", "Lagoon"),
    ("fuchsia", "Fuchsia"),
    ("marigold", "Marigold"),
    ("lazy-sunday", "Lazy Sunday"),
    ("custom", "Custom"),
];

/// The named accents as Material seeds (the GTK app's `ACCENT_SEEDS`).
pub const ACCENT_SEEDS: &[(&str, &str)] = &[
    ("red", "#c42424"),
    ("blue", "#386aaf"),
    ("green", "#386a57"),
    ("violet", "#7255a5"),
    ("rose", "#a34569"),
    ("amber", "#996300"),
];

/// Reze red: the accent when nothing else gives one.
pub const DEFAULT_SEED: &str = "#c42424";

/// Every named swatch's colours for light, dark and Pure black, shared with
/// Android: the accents, the multicolour palettes and the one preset theme,
/// Lazy Sunday.
const PALETTE_SOURCES: [(&str, &str); 9] = [
    ("red", include_str!("../../../public/palettes/red.json")),
    ("blue", include_str!("../../../public/palettes/blue.json")),
    ("green", include_str!("../../../public/palettes/green.json")),
    ("violet", include_str!("../../../public/palettes/violet.json")),
    ("blueprint", include_str!("../../../public/palettes/blueprint.json")),
    ("lagoon", include_str!("../../../public/palettes/lagoon.json")),
    ("fuchsia", include_str!("../../../public/palettes/fuchsia.json")),
    ("marigold", include_str!("../../../public/palettes/marigold.json")),
    ("lazy-sunday", include_str!("../../../public/themes/lazy-sunday-cats.reze-theme.json")),
];

/// A palette's document, parsed the first time it is asked for.
pub fn palette(id: &str) -> Option<&'static Value> {
    static DOCS: [OnceLock<Value>; 9] = [const { OnceLock::new() }; 9];
    let index = PALETTE_SOURCES.iter().position(|(name, _)| *name == id)?;
    let doc = DOCS[index].get_or_init(|| serde_json::from_str(PALETTE_SOURCES[index].1).unwrap_or(Value::Null));
    doc.is_object().then_some(doc)
}

/// Pure black for a theme without colours of its own for it: neutral
/// surfaces and ink, bright enough to read but short of white, which glares
/// on black. An accent keeps its hue; an imported theme gets a grey one
/// (docs/THEMING.md).
fn black_role(role: &str, imported: bool) -> Option<&'static str> {
    Some(match role {
        "surface" => "#000000",
        "surface-low" => "#0f0f0f",
        "surface-high" => "#212121",
        "text" => "#d6d6d6",
        "muted" => "#adadad",
        "outline" => "#484848",
        "primary" if imported => "#d4d4d4",
        "on-primary" if imported => "#151515",
        "primary-container" if imported => "#303030",
        "on-primary-container" if imported => "#eeeeee",
        _ => return None,
    })
}

/// The settings folder: `REZE_CONFIG_DIR`, else the platform's.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("REZE_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("Reze"));
    }
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|home| home.join("Library/Application Support/reze"));
    }
    // Linux and the other Unixes: GTK's `~/.config/reze` (XDG_CONFIG_HOME).
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".config")))
        .map(|dir| dir.join("reze"))
}

fn path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(FILE))
}

/// The saved settings: the JSON file, with (on Linux) the GTK app's own
/// file laid over it for the settings that live there.
pub fn load() -> Value {
    let mut value = load_json();
    if !cfg!(target_os = "macos") {
        crate::gtk_ini::overlay(&mut value);
    }
    value
}

/// The saved appearance, or `{}` when there is none (or it is unreadable).
fn load_json() -> Value {
    path()
        .filter(|path| std::fs::metadata(path).is_ok_and(|meta| meta.len() <= LIMIT))
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

thread_local! {
    /// Expressive motion (GTK's `motion`), read once: animations ask every frame.
    static EXPRESSIVE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Whether springs run: Expressive motion is on and the desktop allows
/// animations (GTK's `apply_motion`).
pub fn expressive() -> bool {
    motion_setting() && desktop_animations()
}

/// The saved switch alone, as Settings shows it.
pub fn motion_setting() -> bool {
    EXPRESSIVE.with(|cell| {
        cell.get().unwrap_or_else(|| {
            let on = load()["motion"].as_bool().unwrap_or(true);
            cell.set(Some(on));
            on
        })
    })
}

/// The desktop's own animation preference (GTK's `gtk-enable-animations`),
/// asked once: a change applies at the next start.
pub fn desktop_animations() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| cfg!(test) || !desktop_reduces_motion())
}

#[cfg(target_os = "macos")]
fn desktop_reduces_motion() -> bool {
    #[allow(unused_unsafe)]
    unsafe {
        objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }
}

/// "Show animations in Windows" (`SPI_GETCLIENTAREAANIMATION`).
#[cfg(windows)]
fn desktop_reduces_motion() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, data: *mut std::ffi::c_void, flags: u32) -> i32;
    }
    let mut on: i32 = 1;
    // SAFETY: the action writes one BOOL to the pointer given.
    let ok = unsafe { SystemParametersInfoW(0x1042, 0, (&mut on as *mut i32).cast(), 0) };
    ok != 0 && on == 0
}

/// GNOME keeps the switch in dconf, so ask `gsettings` (once); GTK's and
/// KDE's own files are read too.
#[cfg(not(any(windows, target_os = "macos")))]
fn desktop_reduces_motion() -> bool {
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|dir| !dir.is_empty()).map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    let read = |name: &str| config.as_ref().and_then(|dir| std::fs::read_to_string(dir.join(name)).ok()).unwrap_or_default();
    let gsettings = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .stderr(std::process::Stdio::null())
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    animations_off(&read("gtk-4.0/settings.ini"), &read("kdeglobals"), &gsettings)
}

#[cfg(any(test, not(any(windows, target_os = "macos"))))]
fn animations_off(gtk: &str, kde: &str, gsettings: &str) -> bool {
    crate::gtk_ini::get(gtk, "Settings", "gtk-enable-animations").is_some_and(|value| value == "0" || value.eq_ignore_ascii_case("false"))
        || crate::gtk_ini::get(kde, "KDE", "AnimationDurationFactor").and_then(|value| value.parse::<f64>().ok()) == Some(0.0)
        || gsettings.trim() == "false"
}

#[test]
fn any_desktop_switch_turns_motion_off() {
    assert!(!animations_off("", "", "true\n"));
    assert!(animations_off("[Settings]\ngtk-enable-animations=false\n", "", ""));
    assert!(animations_off("", "[KDE]\nAnimationDurationFactor=0\n", ""));
    assert!(animations_off("", "", "false\n"));
}

/// Accessibility › Interface text size, as GTK's: Default, Large,
/// Larger, Largest.
pub const TEXT_SCALES: [(f64, &str); 4] = [(1.0, "Default"), (1.15, "Large"), (1.3, "Larger"), (1.5, "Largest")];

thread_local! {
    static INTERFACE: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// How much the interface text grows (menus, dialogs, bars, Settings);
/// the note's text follows Reading › Text size instead.
pub fn interface_scale() -> f64 {
    INTERFACE.with(|cell| {
        cell.get().unwrap_or_else(|| {
            let scale = load()["interfaceScale"].as_f64().filter(|scale| TEXT_SCALES.iter().any(|(known, _)| (known - scale).abs() < 0.01)).unwrap_or(1.0);
            cell.set(Some(scale));
            scale
        })
    })
}

// The interface's type scale: Material 3's roles at 8/7 their size, for a
// desktop read further away than a phone and, on a 1080p laptop at 100 %,
// with no enlargement from the desktop. Every text in the interface takes
// one of these through `ui`; the note's own text follows Reading.
/// Counts, line numbers, key chips, paths, and the line under a `LABEL`
/// title. Nothing in the interface is smaller.
pub const CAPTION: f32 = 15.0;
/// Buttons, tabs, bars, lists, fields, tooltips, descriptions and hints
/// (label large, body medium, title small).
pub const LABEL: f32 = 16.0;
/// Menu items, the quick switcher, the find bar and Settings' page names.
pub const MENU: f32 = 17.0;
/// Settings rows and card titles, section names (body large, title medium).
pub const BODY: f32 = 18.0;
/// Titles of panels and dialogs (title large).
pub const TITLE: f32 = 22.0;
/// The export sheet's title (headline small).
pub const HEADLINE: f32 = 24.0;
/// Settings and its pages' titles (headline medium).
pub const DISPLAY: f32 = 28.0;
/// The Material controls' own roles (14 px button labels and supporting
/// text, 16 px row titles), brought to `LABEL` and `BODY`.
pub const CONTROLS: f32 = LABEL / 14.0;

/// A chrome text size grown by the interface text size and the desktop's
/// text scaling (GTK's `scale_css` scales every `font-size` in its
/// stylesheet by both, never below 14 px).
pub fn ui(size: f32) -> gpui::Pixels {
    gpui::px(ui_size(size, text_scale() as f32))
}

fn ui_size(size: f32, scale: f32) -> f32 {
    // GTK also floors a shrunken size at 14 px; here a desktop scale below
    // 1 shrinks chrome text as asked.
    if scale > 1.0 {
        (size * scale).max(14.0)
    } else {
        size * scale
    }
}

thread_local! {
    /// The desktop's text scaling factor (GTK's `gtk-xft-dpi` / 96 dpi).
    static SYSTEM_TEXT: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

/// The desktop's own text scaling (GNOME/KDE "Text scaling factor" through
/// the settings portal on Linux, Settings › Accessibility › Text size on
/// Windows), as GTK's `settings::system_text_scale`. 1 until `read_system_text_scale`.
pub fn system_text_scale() -> f64 {
    SYSTEM_TEXT.with(std::cell::Cell::get)
}

/// Interface text size times the desktop's text scaling: what chrome text
/// and layout breakpoints grow by.
pub fn text_scale() -> f64 {
    interface_scale() * system_text_scale()
}

/// GTK's clamp on the desktop factor (`settings::system_text_scale`).
fn clamp_system_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.75, 3.0)
    } else {
        1.0
    }
}

/// Read the desktop's text scaling factor again; true when it changed.
///
/// Linux: GPUI's settings-portal value (Wayland). Under X11 GPUI keeps it at
/// 1 because the desktop already folds the factor into `Xft.dpi`, which
/// becomes the window's scale factor, so it isn't applied twice.
/// Windows: `HKCU\Software\Microsoft\Accessibility\TextScaleFactor`.
/// macOS has no desktop-wide text scale: 1.
pub fn read_system_text_scale(cx: &gpui::App) -> bool {
    let platform = f64::from(cx.text_scale_factor());
    #[cfg(windows)]
    let platform = platform * windows_text_scale();
    let scale = clamp_system_scale(platform);
    SYSTEM_TEXT.with(|cell| (cell.replace(scale) - scale).abs() > 0.001)
}

#[cfg(windows)]
fn windows_text_scale() -> f64 {
    use std::ffi::c_void;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            key: *mut c_void,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            size: *mut u32,
        ) -> i32;
    }
    // HKEY_CURRENT_USER is `(HKEY)(ULONG_PTR)(LONG)0x80000001`: sign-extended.
    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (sub_key, value) = (wide("Software\\Microsoft\\Accessibility"), wide("TextScaleFactor"));
    let mut percent: u32 = 0;
    let mut size: u32 = 4;
    // SAFETY: both names are NUL-terminated UTF-16, and `percent` holds the
    // 4-byte DWORD that RRF_RT_REG_DWORD restricts the read to.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER as *mut c_void,
            sub_key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut percent as *mut u32).cast::<c_void>(),
            &mut size,
        )
    };
    if status == 0 && (100..=500).contains(&percent) {
        f64::from(percent) / 100.0
    } else {
        1.0
    }
}

#[test]
fn chrome_text_follows_interface_and_desktop_scale_like_gtk() {
    assert_eq!(ui_size(12.0, 1.0), 12.0);
    assert_eq!(ui_size(12.0, 1.15), 14.0, "grown text never below 14 px");
    assert_eq!(ui_size(20.0, 1.5), 30.0);
    assert_eq!(ui_size(20.0, 0.75), 15.0);
    assert_eq!(clamp_system_scale(1.25), 1.25);
    assert_eq!(clamp_system_scale(0.5), 0.75);
    assert_eq!(clamp_system_scale(9.0), 3.0);
    assert_eq!(clamp_system_scale(0.0), 1.0);
    assert_eq!(clamp_system_scale(f64::NAN), 1.0);
}

pub fn set_interface_scale(scale: f64) -> std::io::Result<Value> {
    INTERFACE.with(|cell| cell.set(Some(scale)));
    save("interfaceScale", serde_json::json!(scale))
}

thread_local! {
    /// Strong focus rings (GTK's `strongFocus`), read once.
    static STRONG: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Whether Accessibility › Strong focus rings is on.
pub fn strong_focus() -> bool {
    STRONG.with(|cell| {
        cell.get().unwrap_or_else(|| {
            let on = load()["strongFocus"].as_bool().unwrap_or(false);
            cell.set(Some(on));
            on
        })
    })
}

pub fn set_strong_focus(on: bool) -> std::io::Result<Value> {
    STRONG.with(|cell| cell.set(Some(on)));
    save("strongFocus", Value::Bool(on))
}

/// Save Expressive motion on or off, every switch showing it in step.
pub fn set_expressive(on: bool) -> std::io::Result<Value> {
    EXPRESSIVE.with(|cell| cell.set(Some(on)));
    save("motion", Value::Bool(on))
}

/// Change one key, keeping everything else the GTK app wrote.
pub fn save(key: &str, next: Value) -> std::io::Result<Value> {
    if !cfg!(target_os = "macos") && crate::gtk_ini::mapped(key).is_some() {
        crate::gtk_ini::save(key, &next)?;
        return Ok(load());
    }
    let mut value = load_json();
    value[key] = next;
    let path = path().ok_or_else(|| std::io::Error::other("no settings folder"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, value.to_string())?;
    std::fs::rename(&partial, &path)?;
    Ok(value)
}

pub fn agent_access() -> bool {
    load()["agentAccess"].as_bool().unwrap_or(false)
}

/// The chosen scheme as saved (`system` when unset or unknown).
pub fn chosen_scheme(value: &Value) -> &str {
    match value["scheme"].as_str() {
        Some(name @ ("light" | "dark" | "black" | "system")) => name,
        _ => "system",
    }
}

/// Study mode follows the desktop by default, independently of the
/// workspace. As in GTK, ignore a malformed fullscreen override.
pub fn study_choice(value: &Value) -> &str {
    match value["fullscreen"].as_str() {
        None => "system",
        Some(name @ ("light" | "dark" | "black" | "system")) => name,
        _ => chosen_scheme(value),
    }
}

pub fn scheme(value: &Value, system_dark: bool) -> &'static str {
    window_scheme(value, system_dark, false)
}

pub fn window_scheme(value: &Value, system_dark: bool, study: bool) -> &'static str {
    let chosen = if study { study_choice(value) } else { chosen_scheme(value) };
    match chosen {
        "light" => "light",
        "dark" => "dark",
        "black" => "black",
        _ if system_dark => "dark",
        _ => "light",
    }
}

/// The chosen accent; Reze red on first run and for retired palettes.
pub fn accent(value: &Value) -> &str {
    match value["accent"].as_str() {
        None | Some("copper" | "plum-linen" | "study-desk") => "red",
        Some(accent) => accent,
    }
}

/// A starter theme document, as Windows' and GTK's Export template….
pub const TEMPLATE: &str = r##"{"format":"reze-theme","version":1,"name":"My theme","accent":"violet","variants":{"light":{"colors":{},"background":{"pattern":"dots","color":"#7255a5","opacity":0.05,"spacing":24,"angle":0}},"dark":{"colors":{},"background":{"pattern":"dots","color":"#d4bbfc","opacity":0.04,"spacing":24,"angle":0}}},"metrics":{"controlRadius":22,"contentRadius":16,"paragraphSpacing":1.2,"codePadding":18,"headingWeight":700,"headingTracking":-0.02,"textTracking":0,"tableBorderWidth":1}}"##;
pub const GUIDE: &str = include_str!("../../../docs/THEMING.md");

/// The theme in use when it is a theme document, else the template.
pub fn document(value: &Value) -> Value {
    let current = theme(value);
    if imported(value) {
        current.clone()
    } else if current["variants"].is_object() {
        // A built-in palette, in the form themes are shared in: a base
        // accent, not a seed.
        let mut document = current.clone();
        if let Some(fields) = document.as_object_mut() {
            fields.remove("seed");
            let base = match accent(value) {
                "red" | "fuchsia" => "rose",
                "violet" | "lazy-sunday" => "violet",
                "marigold" => "amber",
                _ => "blue",
            };
            fields.insert("accent".into(), json!(base));
        }
        document
    } else {
        serde_json::from_str(TEMPLATE).unwrap_or_default()
    }
}

/// Whether a theme document is chosen, not one of the built-in colours.
pub fn imported(value: &Value) -> bool {
    value["theme"]["variants"].is_object()
}

/// Whether every colour comes from the built-in palettes, which are chosen
/// for reading as they are.
pub fn designed(value: &Value, scheme: &str) -> bool {
    !imported(value) && (palette(accent(value)).is_some() || accent(value) == "system" && system_role(scheme, "primary").is_none())
}

/// The custom theme when one is chosen, else the chosen palette's.
pub fn theme(value: &Value) -> &Value {
    if imported(value) {
        &value["theme"]
    } else {
        palette(accent(value)).unwrap_or(&value["theme"])
    }
}

pub(crate) fn variant<'a>(value: &'a Value, scheme: &str) -> &'a Value {
    let available = &theme(value)["variants"];
    let desired = &available[scheme];
    if scheme == "black" && desired.is_null() {
        &available["dark"]
    } else {
        desired
    }
}

fn hex(color: &str) -> Option<Rgb> {
    seed::seed_of(color)
}

/// A role's colour for `scheme`: the theme's own Pure black, the neutral one, the
/// theme's own colour, the seed, the named accent, the palette's seed. `None`
/// means "the system's colour": macOS's own for the System accent.
pub fn role(value: &Value, scheme: &str, role: &str) -> Option<Rgb> {
    if scheme == "black" {
        if let Some(color) = theme(value)["variants"]["black"]["colors"][role].as_str().and_then(hex) {
            return Some(color);
        }
        if let Some(color) = black_role(role, imported(value)) {
            return hex(color);
        }
    }
    if let Some(color) = variant(value, scheme)["colors"][role].as_str().and_then(hex) {
        return Some(color);
    }
    let accent = accent(value);
    let dark = scheme != "light";
    let from_seed = |seed: Rgb| seed::role(seed, dark, role).and_then(|color| hex(&color));
    if let Some(color) = seed::seed_of(accent).and_then(from_seed) {
        return Some(color);
    }
    if let Some(color) = ACCENT_SEEDS
        .iter()
        .find(|(name, _)| *name == accent)
        .and_then(|(_, seed)| seed::seed_of(seed))
        .and_then(from_seed)
    {
        return Some(color);
    }
    if let Some(color) = palette(accent).and_then(|doc| doc["seed"].as_str()).and_then(seed::seed_of).and_then(from_seed) {
        return Some(color);
    }
    // The desktop's Material palette (Caelestia's, on Linux), else the
    // caller's own fallback: macOS's colours, or Reze red.
    if accent == "system" {
        return system_role(scheme, role);
    }
    seed::seed_of(DEFAULT_SEED).and_then(from_seed)
}

/// A desktop Material palette (Caelestia's `scheme.json`): its mode and
/// its colours by Material name.
type SystemPalette = (String, Vec<(String, Rgb)>);

/// Where Caelestia keeps its palette: the file named by `REZE_SYSTEM_PALETTE`,
/// else `$XDG_STATE_HOME/caelestia/scheme.json`. Only on Linux.
fn system_palette_path() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    std::env::var_os("REZE_SYSTEM_PALETTE").filter(|path| !path.is_empty()).map(PathBuf::from).or_else(|| {
        std::env::var_os("XDG_STATE_HOME")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
            .map(|state| state.join("caelestia/scheme.json"))
    })
}

fn read_system_palette() -> Option<SystemPalette> {
    let path = system_palette_path()?;
    if std::fs::metadata(&path).ok()?.len() > 100_000 {
        return None;
    }
    parse_system_palette(&std::fs::read(path).ok()?)
}

fn system_palette_cell() -> &'static RwLock<Option<Arc<SystemPalette>>> {
    static PALETTE: OnceLock<RwLock<Option<Arc<SystemPalette>>>> = OnceLock::new();
    PALETTE.get_or_init(|| RwLock::new(read_system_palette().map(Arc::new)))
}

fn system_palette() -> Option<Arc<SystemPalette>> {
    system_palette_cell().read().ok()?.clone()
}

/// Reads the desktop's palette again; true when it changed (a new wallpaper).
/// A file caught half written is left for the next look.
pub fn reload_system_palette() -> bool {
    let Some(read) = read_system_palette() else { return false };
    let Ok(mut held) = system_palette_cell().write() else { return false };
    if held.as_deref() == Some(&read) {
        return false;
    }
    *held = Some(Arc::new(read));
    true
}

fn parse_system_palette(bytes: &[u8]) -> Option<SystemPalette> {
    let data: Value = serde_json::from_slice(bytes).ok()?;
    let mode = data["mode"].as_str()?.to_owned();
    let table = data.get("colours").or_else(|| data.get("colors"))?.as_object()?;
    let colors = table
        .iter()
        .filter_map(|(key, value)| {
            let raw = value.as_str()?.trim_start_matches('#');
            let valid = raw.len() == 6 && raw.chars().all(|c| c.is_ascii_hexdigit());
            valid.then(|| u32::from_str_radix(raw, 16).ok()).flatten().map(|color| (key.clone(), color))
        })
        .collect();
    Some((mode, colors))
}

/// A role from `palette`, when its mode is the scheme painted (GTK: the
/// desktop palette applies only to the matching light or dark scheme). Pure
/// black takes a dark palette's accent, on its own surfaces.
fn palette_role(palette: &SystemPalette, scheme: &str, role: &str) -> Option<Rgb> {
    let name = match role {
        "surface" => "surface",
        "surface-low" => "surfaceContainerLow",
        "surface-high" => "surfaceContainerHigh",
        "outline" => "outlineVariant",
        "text" => "onSurface",
        "muted" => "onSurfaceVariant",
        "primary" => "primary",
        "on-primary" => "onPrimary",
        "primary-container" => "primaryContainer",
        "on-primary-container" => "onPrimaryContainer",
        "secondary-container" => "secondaryContainer",
        "on-secondary-container" => "onSecondaryContainer",
        "tertiary" => "tertiary",
        "on-tertiary" => "onTertiary",
        "tertiary-container" => "tertiaryContainer",
        "on-tertiary-container" => "onTertiaryContainer",
        _ => return None,
    };
    let (mode, colors) = palette;
    let wanted = if scheme == "light" { "light" } else { "dark" };
    if mode != wanted {
        return None;
    }
    colors.iter().find(|(key, _)| key == name).map(|(_, color)| *color)
}

/// `role` in `scheme` from the desktop's palette: its own colour when the
/// modes match, else one made from its accent, so a light Reze on a dark
/// desktop (or the reverse) still follows the wallpaper.
fn follow_role(palette: &SystemPalette, scheme: &str, role: &str) -> Option<Rgb> {
    let (mode, colors) = palette;
    if (mode == "light") == (scheme == "light") {
        return palette_role(palette, scheme, role);
    }
    let seed = colors.iter().find(|(key, _)| key == "primary").map(|(_, color)| *color)?;
    seed::role(seed, scheme != "light", role).and_then(|color| hex(&color))
}

/// The desktop's colour for `role` in `scheme`, when it has one.
pub fn system_role(scheme: &str, role: &str) -> Option<Rgb> {
    let palette = system_palette()?;
    follow_role(&palette, scheme, role)
}

/// Whether Caelestia's palette is dark, when there is one: GTK's
/// `system_dark` asks it before the desktop's colour-scheme preference.
pub fn caelestia_dark() -> Option<bool> {
    system_palette().map(|palette| palette.0 != "light")
}

/// The fill behind code blocks (GTK's `code_background`): light paper uses
/// the raised surface; dark paper is darkened.
pub fn code_background(value: &Value, scheme: &str) -> Option<Rgb> {
    let surface = role(value, scheme, "surface")?;
    if luminance(surface) > 0.5 {
        return role(value, scheme, "surface-high");
    }
    if scheme == "black" {
        // Nothing is darker than the page.
        return role(value, scheme, "surface-low");
    }
    let [r, g, b] = rgb(surface).map(|c| (f64::from(c) * 0.86).round() as u32);
    Some((r << 16) | (g << 8) | b)
}

fn luminance(color: Rgb) -> f64 {
    let [r, g, b] = rgb(color).map(|c| f64::from(c) / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn rgb(color: Rgb) -> [u8; 3] {
    [(color >> 16) as u8, (color >> 8) as u8, color as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn study_uses_its_own_theme_and_restores_workspace_ink() {
        let value = json!({"scheme":"light", "fullscreen":"black"});
        assert_eq!(window_scheme(&value, false, true), "black");
        assert_eq!(window_scheme(&value, false, false), "light");
        assert_eq!(window_scheme(&json!({"scheme":"light"}), true, true), "dark");
        assert_eq!(window_scheme(&json!({"scheme":"dark","fullscreen":"invalid"}), false, true), "dark");
    }

    #[test]
    fn every_palette_parses() {
        for (id, _) in PALETTE_SOURCES {
            assert!(palette(id).is_some(), "{id}");
        }
    }

    #[test]
    fn every_palette_has_each_scheme_and_can_be_shared() {
        for (id, _) in PALETTE_SOURCES {
            let doc = palette(id).unwrap();
            for scheme in ["light", "dark", "black"] {
                for role in ["surface", "surface-low", "surface-high", "text", "muted", "outline", "primary", "on-primary", "heading", "link"] {
                    assert!(doc["variants"][scheme]["colors"][role].as_str().and_then(hex).is_some(), "{id} {scheme} {role}");
                }
            }
            let shared = document(&json!({ "accent": id })).to_string();
            assert!(reze_core::theme::parse(&shared).is_ok(), "{id}: {:?}", reze_core::theme::parse(&shared).err());
        }
    }

    #[test]
    fn first_run_is_reze_red_following_the_system() {
        let value = json!({});
        assert_eq!(scheme(&value, false), "light");
        assert_eq!(scheme(&value, true), "dark");
        let red = role(&value, "light", "primary").unwrap();
        let [r, g, b] = rgb(red);
        assert!(r > g && r > b, "{red:06x}");
    }

    #[test]
    fn palettes_use_their_own_colours() {
        let value = json!({"scheme": "dark", "accent": "fuchsia"});
        assert_eq!(scheme(&value, false), "dark");
        assert_eq!(role(&value, "dark", "surface"), Some(0x191217));
        assert_eq!(role(&value, "light", "surface"), Some(0xfbf5f8));
        let cats = json!({"accent": "lazy-sunday"});
        assert_eq!(role(&cats, "light", "surface"), Some(0xf9f5fa));
    }

    #[test]
    fn black_overrides_and_falls_back_to_dark() {
        let value = json!({"scheme": "black", "accent": "marigold"});
        assert_eq!(role(&value, "black", "surface"), Some(0x000000));
        // A swatch keeps its accent on black; an imported theme without a
        // black variant takes the neutral one.
        assert_eq!(role(&value, "black", "primary"), role(&value, "dark", "primary"));
        let imported = json!({"theme": {"variants": {"dark": {"colors": {"primary": "#ff0000", "surface": "#222222"}}}}});
        assert_eq!(role(&imported, "black", "primary"), Some(0xd4d4d4));
        assert_eq!(role(&imported, "black", "surface"), Some(0x000000));
        let own = json!({"theme": {"variants": {"black": {"colors": {"surface": "#010203"}}}}});
        assert_eq!(role(&own, "black", "surface"), Some(0x010203));
        assert!(role(&value, "black", "on-tertiary").is_some());
    }

    #[test]
    fn system_accent_leaves_colours_to_the_desktop() {
        // macOS's own colours, or (Linux) Caelestia's palette when present.
        let value = json!({"accent": "system"});
        assert_eq!(role(&value, "light", "surface"), system_role("light", "surface"));
        if system_role("light", "surface").is_none() {
            assert_eq!(code_background(&value, "light"), None);
        }
    }

    #[test]
    fn caelestia_palette_applies_only_to_its_own_mode() {
        let bytes = br##"{"mode":"dark","colours":{"primary":"ffb4a9","surfaceContainerLow":"#19120B","onSurface":"f5e2d2","bad":"12345","worse":7}}"##;
        let palette = parse_system_palette(bytes).unwrap();
        assert_eq!(palette.1.len(), 3);
        assert_eq!(palette_role(&palette, "dark", "primary"), Some(0xffb4a9));
        assert_eq!(palette_role(&palette, "dark", "surface-low"), Some(0x19120b));
        assert_eq!(palette_role(&palette, "dark", "text"), Some(0xf5e2d2));
        assert_eq!(palette_role(&palette, "light", "primary"), None);
        assert_eq!(palette_role(&palette, "black", "primary"), Some(0xffb4a9));
        assert_eq!(palette_role(&palette, "dark", "heading"), None);
        assert!(parse_system_palette(br#"{"colours":{}}"#).is_none());
        assert!(parse_system_palette(br#"{"mode":"light","colors":{"primary":"c42424"}}"#).is_some());
    }

    #[test]
    fn the_accent_follows_a_palette_of_the_other_mode() {
        let palette = parse_system_palette(br#"{"mode":"dark","colours":{"primary":"80d5cf"}}"#).unwrap();
        assert_eq!(follow_role(&palette, "dark", "primary"), Some(0x80d5cf));
        let light = follow_role(&palette, "light", "primary").unwrap();
        assert_eq!(Some(light), seed::role(0x80d5cf, false, "primary").and_then(|color| hex(&color)));
        assert_ne!(light, 0x80d5cf);
    }

    #[test]
    fn custom_theme_and_seed_win() {
        let custom = json!({"accent": "fuchsia", "theme": {"variants": {"light": {"colors": {"surface": "#123456"}}}}});
        assert_eq!(role(&custom, "light", "surface"), Some(0x123456));
        let seeded = json!({"accent": "#a34569"});
        assert_eq!(role(&seeded, "light", "primary"), role(&json!({"accent": "rose"}), "light", "primary"));
    }

    #[test]
    fn code_background_is_a_step_from_the_paper() {
        let value = json!({"accent": "fuchsia"});
        assert_eq!(code_background(&value, "light"), role(&value, "light", "surface-high"));
        let [r, g, b] = rgb(code_background(&value, "dark").unwrap());
        assert_eq!([r, g, b], [22, 15, 20]);
        assert_eq!(code_background(&value, "black"), role(&value, "black", "surface-low"));
    }

    #[test]
    fn retired_or_unknown_values_fall_back() {
        assert_eq!(accent(&json!({"accent": "copper"})), "red");
        assert_eq!(chosen_scheme(&json!({"scheme": "sepia"})), "system");
    }
}

#[cfg(test)]
mod chrome_roles {
    #[test]
    fn containers_resolve_for_chrome() {
        for accent in ["red", "fuchsia", "marigold", "lazy-sunday"] {
            for scheme in ["light", "dark"] {
                let value = serde_json::json!({ "accent": accent });
                assert!(super::role(&value, scheme, "secondary-container").is_some(), "{accent} {scheme}");
                assert!(super::role(&value, scheme, "on-secondary-container").is_some(), "{accent} {scheme}");
            }
        }
    }
}

/// Where Reze keeps data it makes (recovered edits): GTK's
/// `~/.local/share/reze` (XDG_DATA_HOME), or Application Support on macOS.
pub fn data_dir() -> Option<PathBuf> {
    if cfg!(any(windows, target_os = "macos")) {
        return config_dir();
    }
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
    std::env::var_os("XDG_DATA_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|home| home.join(".local/share")))
        .map(|dir| dir.join("reze"))
}

/// The local time as GTK names recovered copies: "2026-12-19 08.04.05".
pub fn local_stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H.%M.%S").to_string()
}

#[cfg(target_os = "linux")]
pub fn desktop_dark() -> bool {
    // Compositors without an appearance portal leave GPUI at Light.
    // Read GTK preferences without loading GTK or starting a subprocess.
    if let Ok(theme) = std::env::var("GTK_THEME") {
        if !theme.is_empty() {
            return dark_name(&theme);
        }
    }
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|s| !s.is_empty()).map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    let Some(config) = config else { return false };
    ["gtk-4.0", "gtk-3.0"].iter().find_map(|version| {
        let settings = std::fs::read_to_string(config.join(version).join("settings.ini")).ok()?;
        gtk_dark(&settings)
    }).unwrap_or(false)
}

#[cfg(any(test, target_os = "linux"))]
fn dark_name(name: &str) -> bool {
    name.split(['-', ':', '_']).any(|part| part.trim().eq_ignore_ascii_case("dark"))
}

#[cfg(any(test, target_os = "linux"))]
fn gtk_dark(settings: &str) -> Option<bool> {
    let value = |key| crate::gtk_ini::get(settings, "Settings", key);
    let prefer = value("gtk-application-prefer-dark-theme");
    let theme = value("gtk-theme-name");
    if prefer.is_none() && theme.is_none() { return None; }
    Some(prefer.is_some_and(|s| s == "1" || s.eq_ignore_ascii_case("true")) || theme.is_some_and(|s| dark_name(&s)))
}

#[test]
fn desktop_preference_is_only_a_system_default() {
    assert!(dark_name("adw-gtk3-dark") && dark_name("Adwaita:dark"));
    assert_eq!(gtk_dark("[Settings]\ngtk-application-prefer-dark-theme=1\n"), Some(true));
    assert_eq!(gtk_dark("[Settings]\ngtk-theme-name=Adwaita\n"), Some(false));
    assert_eq!(gtk_dark("[Settings]\n"), None);
    assert_eq!(scheme(&serde_json::json!({"scheme":"light"}), true), "light");
}
