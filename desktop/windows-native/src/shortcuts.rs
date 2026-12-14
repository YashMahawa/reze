//! Keyboard shortcuts on Windows: the shared list and saved choices
//! (`reze_services::shortcuts`), kept in %LOCALAPPDATA%\Reze\shortcuts.txt,
//! and the virtual keys they are pressed with.
use reze_services::shortcuts::{Bindings, Combo};
use std::sync::Mutex;

/// One copy for every window (each may run on its own thread).
static BINDINGS: Mutex<Option<Bindings>> = Mutex::new(None);

fn path() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Reze")
        .join("shortcuts.txt")
}

/// The current bindings (read from disk once).
pub fn with<T>(f: impl FnOnce(&Bindings) -> T) -> T {
    let mut cell = BINDINGS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let bindings = cell.get_or_insert_with(|| Bindings::parse(&std::fs::read_to_string(path()).unwrap_or_default()));
    f(bindings)
}

/// Change the bindings and save them.
pub fn change<T>(f: impl FnOnce(&mut Bindings) -> T) -> T {
    let mut cell = BINDINGS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let bindings = cell.get_or_insert_with(|| Bindings::parse(&std::fs::read_to_string(path()).unwrap_or_default()));
    let out = f(bindings);
    let file = path();
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(&file, bindings.to_text());
    out
}

/// The key's name in a combination, for a virtual-key code.
pub fn key_name(vk: usize) -> Option<String> {
    Some(match vk {
        0x30..=0x39 | 0x41..=0x5a => char::from(vk as u8).to_string(),
        0x60..=0x69 => char::from(b'0' + (vk - 0x60) as u8).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6f),
        0x09 => "Tab".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDown".into(),
        0x1b => "Esc".into(),
        0xbc => ",".into(),
        0xbb => "=".into(),
        0x6b => "+".into(),
        0xbd | 0x6d => "-".into(),
        0xbe => ".".into(),
        0xba => ";".into(),
        0xbf => "/".into(),
        0xdb => "[".into(),
        0xdd => "]".into(),
        0xde => "'".into(),
        0xc0 => "`".into(),
        0xdc => "\\".into(),
        _ => return None,
    })
}

/// The combination a key press makes. `shift` with "=" also matches the
/// "+" binding (Ctrl+Shift+= is Ctrl++ on most layouts) in `action`.
pub fn pressed(vk: usize, ctrl: bool, alt: bool, shift: bool) -> Option<Combo> {
    Some(Combo { ctrl, alt, shift, key: key_name(vk)? })
}

/// The keys for action `id` as menus show them ("" when disabled): the
/// first combination, as GTK's menus.
pub fn hint(id: &str) -> String {
    with(|bindings| bindings.combos(id).first().map(Combo::label).unwrap_or_default())
}

/// The action bound to a key press, if any.
pub fn action(vk: usize, ctrl: bool, alt: bool, shift: bool) -> Option<&'static str> {
    let combo = pressed(vk, ctrl, alt, shift)?;
    with(|bindings| {
        bindings.action(&combo).or_else(|| {
            // Ctrl++ is typed Ctrl+Shift+= on most layouts.
            (combo.key == "=" && shift)
                .then(|| Combo { shift: false, key: "+".into(), ..combo.clone() })
                .and_then(|plus| bindings.action(&plus))
        })
    })
}
