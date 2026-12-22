//! Reze.app's update: the release's universal DMG, checked against the
//! signed `SHA256SUMS`, its app copied over the running bundle.
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SUMS: &str = "SHA256SUMS";
pub const SIGNATURE: &str = "SHA256SUMS.sig";

pub fn asset(version: &str) -> String {
    format!("Reze-{version}-macos-universal.dmg")
}

/// The bundle that runs, unless it can't be replaced: a disk image or a
/// translocated (quarantined) copy is read-only.
pub fn target() -> Option<PathBuf> {
    let app = crate::launcher::bundle_of(&std::env::current_exe().ok()?)?;
    let text = app.to_string_lossy();
    let fixed = text.starts_with("/Volumes/") || text.contains("/AppTranslocation/");
    (!fixed && tempfile::tempfile_in(app.parent()?).is_ok()).then_some(app)
}

pub fn staging(_target: &Path) -> Option<PathBuf> {
    crate::theme::config_dir().map(|dir| dir.join("updates"))
}

pub fn install(file: &Path, _expected: &str, target: &Path, _restart: bool) -> Result<(), String> {
    let mount = tempfile::tempdir().map_err(|error| error.to_string())?;
    let attached = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-quiet", "-mountpoint"])
        .arg(mount.path())
        .arg(file)
        .status()
        .map_err(|error| error.to_string())?;
    if !attached.success() {
        return Err("The downloaded disk image could not be opened".into());
    }
    let replaced = crate::launcher::replace_bundle(&mount.path().join("Reze.app"), target);
    let _ = Command::new("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(mount.path()).status();
    if replaced.is_ok() {
        let _ = std::fs::remove_file(file);
    }
    replaced
}

/// Open the bundle again once this process has gone.
pub fn relaunch(target: &Path) {
    let child = Command::new("/bin/sh")
        .args(["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec /usr/bin/open -n \"$0\""])
        .arg(target)
        .arg(std::process::id().to_string())
        .stdin(std::process::Stdio::null())
        .spawn();
    if let Err(error) = child {
        log::error!("could not restart Reze: {error}");
    }
}
