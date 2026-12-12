//! Settings › Reading › Import font…, as GTK's: a TrueType or OpenType
//! file is copied into Reze's own library (20 MB a font, 32 files or 64 MB
//! in all) and registered for this app only, at every start.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2_foundation::{NSString, NSURL};

const LIBRARY_FILES: usize = 32;
const LIBRARY_BYTES: u64 = 64_000_000;
const FONT_BYTES: u64 = 20_000_000;

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    /// `scope` 1 is kCTFontManagerScopeProcess.
    fn CTFontManagerRegisterFontsForURL(url: *const NSURL, scope: u32, error: *mut *mut std::ffi::c_void) -> bool;
}

fn library() -> Option<PathBuf> {
    crate::theme::config_dir().map(|dir| dir.join("fonts"))
}

fn library_files() -> Vec<PathBuf> {
    let Some(dir) = library() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "ttf" || ext == "otf"))
        .filter(|path| path.metadata().is_ok_and(|meta| meta.len() > 0 && meta.len() <= FONT_BYTES))
        .collect();
    files.sort();
    files.truncate(LIBRARY_FILES);
    files
}

fn register(path: &Path) -> bool {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    unsafe { CTFontManagerRegisterFontsForURL(&*url, 1, std::ptr::null_mut()) }
}

/// Every imported font, for this run (called once at start).
pub fn register_all() {
    for path in library_files() {
        register(&path);
    }
}

fn families() -> std::collections::BTreeSet<String> {
    let mtm = MainThreadMarker::new().expect("main thread");
    objc2_app_kit::NSFontManager::sharedFontManager(mtm).availableFontFamilies().iter().map(|name| name.to_string()).collect()
}

/// Copy `source` into the library, register it and return its family.
pub fn import(source: &Path) -> Result<String, String> {
    let tr = crate::i18n::tr;
    let suffix = source
        .extension()
        .and_then(|suffix| suffix.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|suffix| suffix == "ttf" || suffix == "otf");
    let size = source.metadata().map(|meta| meta.len()).unwrap_or(0);
    let (Some(suffix), true) = (suffix, size > 0 && size <= FONT_BYTES) else {
        return Err(tr("Choose a TrueType or OpenType font under 20 MB."));
    };
    let data = std::fs::read(source).map_err(|error| error.to_string())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    let dir = library().ok_or_else(|| tr("Fonts are unavailable."))?;
    let target = dir.join(format!("{:016x}-{}.{suffix}", hasher.finish(), data.len()));
    let records = library_files();
    if !records.contains(&target) {
        let total: u64 = records.iter().filter_map(|path| path.metadata().ok()).map(|meta| meta.len()).sum();
        if records.len() >= LIBRARY_FILES || total + data.len() as u64 > LIBRARY_BYTES {
            return Err(tr("The font library limit is 32 files or 64 MB."));
        }
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let partial = dir.join(format!(".{}.part", target.file_name().unwrap_or_default().to_string_lossy()));
        std::fs::write(&partial, &data).and_then(|()| std::fs::rename(&partial, &target)).map_err(|error| error.to_string())?;
    }
    let before = families();
    let registered = register(&target);
    let after = families();
    if let Some(family) = after.difference(&before).next() {
        return Ok(family.clone());
    }
    if !registered && !records.contains(&target) {
        let _ = std::fs::remove_file(&target);
        return Err(tr("This file could not be read as a font."));
    }
    // Imported before (already registered): name it from the file's own name.
    let stem = source.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default();
    let key = stem.split(['-', '_']).next().unwrap_or(&stem).to_lowercase();
    after.into_iter().find(|family| family.replace(' ', "").to_lowercase() == key.replace(' ', "")).ok_or_else(|| tr("This file could not be read as a font."))
}
