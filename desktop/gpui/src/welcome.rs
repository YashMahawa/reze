//! The note a first start opens: `public/welcome`, the same one Android
//! ships. It is an ordinary Untitled note holding its pictures itself; it is
//! only ever added as a tab, and only when Reze has never been used here.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

use crate::note::Container;

pub const TEXT: &str = include_str!("../../../public/welcome/Welcome.md");

macro_rules! assets {
    ($($name:literal),* $(,)?) => {
        const ASSETS: &[(&str, &[u8])] = &[$((concat!("assets/", $name), include_bytes!(concat!("../../../public/welcome/assets/", $name)))),*];
    };
}
assets![
    "welcome-boat-anatomy.svg",
    "welcome-fold-1.svg",
    "welcome-fold-2.svg",
    "welcome-fold-3.svg",
    "welcome-fold-4.svg",
    "welcome-fold-5.svg",
    "welcome-paper-boat.png",
    "welcome-sailing.gif",
];

/// Written once the note has been shown.
const MARKER: &str = "welcomed";

static WAITING: AtomicBool = AtomicBool::new(false);

/// Look, before anything writes there, whether Reze has been used here: the
/// first window then opens the note. Notes opened from outside go first, and
/// the note waits for the next start.
pub fn prepare(opening_notes: bool) {
    if let Some(config) = crate::theme::config_dir() {
        WAITING.store(!opening_notes && first_use(&config), Ordering::Relaxed);
    }
}

/// Whether this window should open the note (true once).
pub fn take() -> bool {
    let show = WAITING.swap(false, Ordering::Relaxed);
    if show {
        if let Some(config) = crate::theme::config_dir() {
            if let Err(error) = std::fs::create_dir_all(&config).and_then(|()| std::fs::write(config.join(MARKER), "")) {
                eprintln!("reze: could not remember the welcome note was shown: {error}");
            }
        }
    }
    show
}

/// No settings, session or list of any earlier version. (On Windows the
/// folder can hold the app itself, so only such files count.)
fn first_use(config: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(config) else { return !config.exists() };
    !entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        name == MARKER || name == "imported-0.8" || [".json", ".ini", ".toml", ".xml", ".txt"].iter().any(|end| name.ends_with(end))
    })
}

/// The pictures `text` shows from the note, for a copy of it brought back
/// from the session (which keeps words only). `None` when it shows none.
pub fn container(text: &str) -> Option<Container> {
    static DATA: LazyLock<Vec<(&str, String)>> =
        LazyLock::new(|| ASSETS.iter().filter_map(|(name, bytes)| Some((*name, reze_portable::asset_data(name, bytes).ok()?))).collect());
    if !text.contains("assets/welcome-") {
        return None;
    }
    let shown: std::collections::BTreeMap<_, _> = DATA.iter().filter(|(name, _)| text.contains(name)).map(|(name, data)| (name.to_string(), data.clone())).collect();
    (!shown.is_empty()).then(|| Container::Portable {
        note: reze_portable::Note::Portable { document: reze_portable::PortableDocument::new(String::new(), shown), compressed: true },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_in_the_note_is_bundled_and_used() {
        let Some(Container::Portable { note: reze_portable::Note::Portable { document, .. } }) = container(TEXT) else { panic!("no pictures") };
        assert_eq!(document.assets.len(), ASSETS.len(), "a bundled picture the note does not show");
        for link in TEXT.split("](").skip(1).filter_map(|rest| rest.split(')').next()).filter(|link| link.starts_with("assets/")) {
            assert!(document.assets.contains_key(link), "{link} is not bundled");
        }
        document.validate().unwrap();
        // Small enough to cost a start nothing.
        assert!(ASSETS.iter().map(|(_, bytes)| bytes.len()).sum::<usize>() < 400_000);
        assert!(container("# Mine").is_none());
    }

    #[test]
    fn only_an_unused_reze_is_welcomed() {
        let dir = std::env::temp_dir().join(format!("reze-welcome-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(first_use(&dir));
        std::fs::create_dir_all(dir.join("cache")).unwrap();
        assert!(first_use(&dir));
        for used in ["settings.json", "session.json", "native-gtk-session.json", MARKER] {
            std::fs::write(dir.join(used), "").unwrap();
            assert!(!first_use(&dir), "{used}");
            std::fs::remove_file(dir.join(used)).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
