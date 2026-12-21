//! Super MD's folders become Reze's on the first start, as GTK's
//! `app_dirs::migrate`: each old `…/super-md` under the XDG config, data and
//! cache homes is renamed to `…/reze` and left behind as a link to it, so
//! older tools using the old path reach the same files. When both exist,
//! whatever the new one lacks is moved over and the rest is kept in
//! `reze/super-md-leftovers-…`: nothing is lost.

use std::path::{Path, PathBuf};

const NAME: &str = "reze";
const OLD_NAME: &str = "super-md";

/// Move the old folders, before anything reads the new ones.
pub fn migrate() {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
    for (variable, fallback) in [("XDG_CONFIG_HOME", ".config"), ("XDG_DATA_HOME", ".local/share"), ("XDG_CACHE_HOME", ".cache")] {
        let base = std::env::var_os(variable)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .or_else(|| home.as_ref().map(|home| home.join(fallback)));
        if let Some(base) = base.filter(|base| base.is_dir()) {
            if let Err(error) = migrate_in(&base) {
                eprintln!("reze: could not move {} to {}: {error}", base.join(OLD_NAME).display(), base.join(NAME).display());
            }
        }
    }
}

fn migrate_in(base: &Path) -> std::io::Result<()> {
    let (old, new) = (base.join(OLD_NAME), base.join(NAME));
    let Ok(meta) = std::fs::symlink_metadata(&old) else {
        // A fresh start: create the folder and the old name as a link to it.
        std::fs::create_dir_all(&new)?;
        return link(&old);
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Ok(()); // already migrated, or not ours to touch
    }
    if std::fs::symlink_metadata(&new).is_err() {
        std::fs::rename(&old, &new)?;
    } else {
        for entry in std::fs::read_dir(&old)? {
            let entry = entry?;
            let target = new.join(entry.file_name());
            if std::fs::symlink_metadata(&target).is_err() {
                std::fs::rename(entry.path(), target)?;
            }
        }
        if std::fs::remove_dir(&old).is_err() {
            std::fs::rename(&old, new.join(format!("super-md-leftovers-{}", crate::theme::local_stamp())))?;
        }
    }
    link(&old)
}

fn link(old: &Path) -> std::io::Result<()> {
    match std::os::unix::fs::symlink(NAME, old) {
        Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_folders_move_and_stay_reachable() {
        let base = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(base.path().join("super-md/sub")).unwrap();
        std::fs::write(base.path().join("super-md/sub/native-gtk.ini"), "settings").unwrap();
        migrate_in(base.path()).unwrap();
        assert_eq!(std::fs::read_to_string(base.path().join("reze/sub/native-gtk.ini")).unwrap(), "settings");
        assert_eq!(std::fs::read_link(base.path().join("super-md")).unwrap(), Path::new("reze"));
        migrate_in(base.path()).unwrap(); // idempotent
        assert_eq!(std::fs::read_to_string(base.path().join("super-md/sub/native-gtk.ini")).unwrap(), "settings");
    }

    #[test]
    fn both_folders_merge_without_losing_anything() {
        let base = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(base.path().join("super-md")).unwrap();
        std::fs::create_dir_all(base.path().join("reze")).unwrap();
        std::fs::write(base.path().join("super-md/native-gtk.ini"), "old settings").unwrap();
        std::fs::write(base.path().join("super-md/recent.json"), "old").unwrap();
        std::fs::write(base.path().join("reze/recent.json"), "new").unwrap();
        migrate_in(base.path()).unwrap();
        assert_eq!(std::fs::read_to_string(base.path().join("reze/native-gtk.ini")).unwrap(), "old settings");
        assert_eq!(std::fs::read_to_string(base.path().join("reze/recent.json")).unwrap(), "new");
        let kept = std::fs::read_dir(base.path().join("reze"))
            .unwrap()
            .filter_map(|entry| entry.ok())
            .find(|entry| entry.file_name().to_string_lossy().starts_with("super-md-leftovers-"))
            .unwrap();
        assert_eq!(std::fs::read_to_string(kept.path().join("recent.json")).unwrap(), "old");
    }
}
