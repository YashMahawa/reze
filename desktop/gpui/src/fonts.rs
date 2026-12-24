//! The fonts Reze bundles (`reze-core/fonts`), registered with GPUI at
//! start so every platform draws the same Manrope reading text and
//! JetBrains Mono code, as the GTK and AppKit apps do.

use std::borrow::Cow;

pub const READING: &str = "Manrope";
pub const MONO: &str = "JetBrains Mono";
pub const SANS: &str = "Noto Sans";
pub const EMOJI: &str = "Noto Emoji";

/// The interface's face: Manrope, with Noto Sans for the scripts it lacks.
pub fn interface() -> gpui::Font {
    let mut font = gpui::font(READING);
    font.fallbacks = Some(gpui::FontFallbacks::from_fonts(vec![SANS.into(), EMOJI.into()]));
    font
}

pub static FONTS: [&[u8]; 18] = [
    // Static weights of the variable Manrope and JetBrains Mono (see
    // `examples/static_fonts.rs`): GPUI on Linux draws a variable font at its
    // default weight only.
    include_bytes!("../fonts/Manrope-Regular.ttf"),
    include_bytes!("../fonts/Manrope-Medium.ttf"),
    include_bytes!("../fonts/Manrope-SemiBold.ttf"),
    include_bytes!("../fonts/Manrope-Bold.ttf"),
    include_bytes!("../fonts/Manrope-ExtraBold.ttf"),
    // Manrope has no italic: these lean the static weights (see
    // `examples/oblique_fonts.rs`), so emphasis slants on macOS too, where
    // GPUI draws a missing italic upright.
    include_bytes!("../fonts/Manrope-Italic.ttf"),
    include_bytes!("../fonts/Manrope-MediumItalic.ttf"),
    include_bytes!("../fonts/Manrope-SemiBoldItalic.ttf"),
    include_bytes!("../fonts/Manrope-BoldItalic.ttf"),
    include_bytes!("../fonts/Manrope-ExtraBoldItalic.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
    // Code comments are italic, as GTK's; leaned the same way as Manrope.
    include_bytes!("../fonts/JetBrainsMono-Italic.ttf"),
    include_bytes!("../../../reze-core/fonts/NotoSans-Regular.ttf"),
    include_bytes!("../../../reze-core/fonts/NotoSans-Bold.ttf"),
    include_bytes!("../../../reze-core/fonts/NotoSans-Italic.ttf"),
    include_bytes!("../../../reze-core/fonts/NotoSans-BoldItalic.ttf"),
    include_bytes!("../../../reze-core/fonts/NotoEmoji.ttf"),
];

pub fn register(cx: &gpui::App) {
    let mut fonts: Vec<Cow<'static, [u8]>> =
        FONTS.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();
    if let Ok(dir) = library() {
        let mut remaining = LIBRARY_LIMIT;
        for (path, size) in records(&dir).take(COUNT_LIMIT) {
            if size <= remaining {
                if let Ok((_, data)) = read_face(&path) {
                    if data.len() as u64 <= remaining {
                        remaining -= data.len() as u64;
                        fonts.push(Cow::Owned(data));
                    }
                }
            }
        }
    }
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        eprintln!("reze: could not load the bundled fonts: {error:#}");
    }
}

/// The reading family: the one chosen in Settings › Reading, else Manrope.
pub fn reading() -> String {
    crate::reading::chosen_family().unwrap_or_else(|| READING.to_owned())
}

use crate::i18n::tr;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const FILE_LIMIT: u64 = 20_000_000;
const LIBRARY_LIMIT: u64 = 64_000_000;
const COUNT_LIMIT: usize = 32;

fn library() -> Result<PathBuf> {
    Ok(crate::theme::data_dir()
        .context("No application data folder")?
        .join("fonts"))
}

fn records(dir: &Path) -> impl Iterator<Item = (PathBuf, u64)> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let (key, ext) = name.to_str()?.rsplit_once('.')?;
            if !matches!(ext, "ttf" | "otf")
                || key.len() != 64
                || !key.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            let meta = entry.metadata().ok()?;
            meta.is_file().then(|| (entry.path(), meta.len()))
        })
}

fn read_face(path: &Path) -> Result<(String, Vec<u8>)> {
    let mut bytes = Vec::new();
    let file = fs::File::open(path)?;
    let meta = file.metadata()?;
    let invalid = tr("This file could not be read as a font.");
    ensure!(
        meta.is_file() && meta.len() <= FILE_LIMIT,
        "{}",
        tr("Choose a TrueType or OpenType font under 20 MB.")
    );
    file.take(FILE_LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= FILE_LIMIT, "{invalid}");
    let face = ttf_parser::Face::parse(&bytes, 0).ok().context(invalid)?;
    let family = [
        ttf_parser::name_id::TYPOGRAPHIC_FAMILY,
        ttf_parser::name_id::FAMILY,
    ]
    .into_iter()
    .find_map(|id| {
        face.names()
            .into_iter()
            .filter(|name| name.name_id == id)
            .filter_map(|name| name.to_string())
            .find(|name| !name.trim().is_empty())
    })
    .context(invalid)?;
    Ok((family, bytes))
}

pub fn import(path: &Path) -> Result<(String, Vec<u8>)> {
    store(path, &library()?)
}

fn store(path: &Path, dir: &Path) -> Result<(String, Vec<u8>)> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|s| matches!(s.as_str(), "ttf" | "otf"))
        .context(tr("Choose a TrueType or OpenType font under 20 MB."))?;
    let (family, bytes) = read_face(path)?;
    let target = dir.join(format!("{:x}.{ext}", Sha256::digest(&bytes)));
    if !target.exists() {
        fs::create_dir_all(dir)?;
        let mut total = bytes.len() as u64;
        for (index, (_, len)) in records(dir).enumerate() {
            total = total.saturating_add(len);
            ensure!(
                index + 1 < COUNT_LIMIT && total <= LIBRARY_LIMIT,
                "{}",
                tr("The font library limit is 32 files or 64 MB.")
            );
        }
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&bytes)?;
        file.persist_noclobber(target)?;
    }
    Ok((family, bytes))
}

#[test]
fn imports_are_validated_deduplicated_and_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("face.TTF");
    fs::write(&path, b"not a font").unwrap();
    assert!(store(&path, dir.path()).is_err());
    fs::write(&path, FONTS[0]).unwrap();
    for _ in 0..2 {
        assert_eq!(store(&path, dir.path()).unwrap().0, "Manrope");
    }
    assert_eq!(records(dir.path()).count(), 1);
    fs::File::create(&path)
        .unwrap()
        .set_len(FILE_LIMIT + 1)
        .unwrap();
    assert!(store(&path, dir.path()).is_err());
}
