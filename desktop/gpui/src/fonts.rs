//! The fonts Reze bundles (`smd-core/fonts`), registered with GPUI at
//! start so every platform draws the same Manrope reading text and
//! JetBrains Mono code, as the GTK and AppKit apps do.

use std::borrow::Cow;

pub const READING: &str = "Manrope";
pub const MONO: &str = "JetBrains Mono";
pub const SANS: &str = "Noto Sans";
pub const EMOJI: &str = "Noto Emoji";

pub static FONTS: [&[u8]; 12] = [
    // Static weights of the variable Manrope and JetBrains Mono (see
    // `examples/static_fonts.rs`): GPUI on Linux draws a variable font at its
    // default weight only.
    include_bytes!("../fonts/Manrope-Regular.ttf"),
    include_bytes!("../fonts/Manrope-Medium.ttf"),
    include_bytes!("../fonts/Manrope-SemiBold.ttf"),
    include_bytes!("../fonts/Manrope-Bold.ttf"),
    include_bytes!("../fonts/Manrope-ExtraBold.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../../../smd-core/fonts/NotoSans-Regular.ttf"),
    include_bytes!("../../../smd-core/fonts/NotoSans-Bold.ttf"),
    include_bytes!("../../../smd-core/fonts/NotoSans-Italic.ttf"),
    include_bytes!("../../../smd-core/fonts/NotoSans-BoldItalic.ttf"),
    include_bytes!("../../../smd-core/fonts/NotoEmoji.ttf"),
];

pub fn register(cx: &gpui::App) {
    let fonts: Vec<Cow<'static, [u8]>> = FONTS.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        eprintln!("reze: could not load the bundled fonts: {error:#}");
    }
}

/// The reading family: the one chosen in Settings › Reading, else Manrope.
pub fn reading() -> String {
    crate::reading::chosen_family().unwrap_or_else(|| READING.to_owned())
}
