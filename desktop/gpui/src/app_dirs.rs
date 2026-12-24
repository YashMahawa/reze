//! The folder the live bridge advertises its sessions in once carried the old
//! app name. It moves to Reze's data folder on the first start; nothing else
//! is in it, and a folder already there is left alone.

use std::path::Path;

/// Move the sessions folder, before anything publishes into the new one.
pub fn migrate() {
    let new = crate::agent_clients::sessions_dir();
    // `…/share/reze/agent-sessions` has the old folder under the same `share`.
    let Some(data) = new.parent().and_then(Path::parent) else { return };
    let old = data.join("SuperMD/super-md/qt-studio/agent-sessions");
    if let Err(error) = move_once(&old, &new) {
        eprintln!("reze: could not move {} to {}: {error}", old.display(), new.display());
    }
}

fn move_once(old: &Path, new: &Path) -> std::io::Result<()> {
    if !std::fs::symlink_metadata(old).is_ok_and(|meta| meta.is_dir()) || std::fs::symlink_metadata(new).is_ok() {
        return Ok(());
    }
    if let Some(parent) = new.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(old, new)
}

#[test]
fn the_sessions_folder_moves_once() {
    let base = tempfile::tempdir().unwrap();
    let (old, new) = (base.path().join("old/agent-sessions"), base.path().join("reze/agent-sessions"));
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("a.json"), "one").unwrap();
    move_once(&old, &new).unwrap();
    assert_eq!(std::fs::read_to_string(new.join("a.json")).unwrap(), "one");
    assert!(!old.exists());
    std::fs::create_dir_all(&old).unwrap();
    move_once(&old, &new).unwrap();
    assert!(old.exists(), "a folder already at the new path is left alone");
}
