//! The AppImage's update. The assets keep the names the 0.8 (GTK) updater
//! and `install.sh` look for, so 0.8 copies update to this build and this
//! build to the next.
use std::path::{Path, PathBuf};

use super::update_core;

pub const SUMS: &str = "SHA256SUMS-linux";
pub const SIGNATURE: &str = "SHA256SUMS-linux.sig";

pub fn asset(version: &str) -> String {
    format!("Reze-{version}-x86_64.AppImage")
}

pub fn target() -> Option<PathBuf> {
    update_core::appimage()
}

/// Beside the AppImage, so the swap is one rename; `None` when it can't be
/// replaced.
pub fn staging(target: &Path) -> Option<PathBuf> {
    let folder = target.parent()?;
    let writable = !std::fs::metadata(target).ok()?.permissions().readonly()
        && tempfile::Builder::new().prefix(super::PREFIX).tempfile_in(folder).is_ok();
    writable.then(|| folder.to_path_buf())
}

pub fn install(file: &Path, expected: &str, target: &Path, _restart: bool) -> Result<(), String> {
    staging(target).ok_or("The AppImage is read-only")?;
    update_core::replace_appimage(file, target, expected)
}

/// Start the AppImage again once this process has gone.
pub fn relaunch(target: &Path) {
    let child = std::process::Command::new("sh")
        .args(["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec \"$0\""])
        .arg(target)
        .arg(std::process::id().to_string())
        .stdin(std::process::Stdio::null())
        .spawn();
    if let Err(error) = child {
        log::error!("could not restart Reze: {error}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_verified_download_replaces_the_appimage_and_keeps_the_old_one() {
        let folder = tempfile::tempdir().unwrap();
        let (file, target) = (folder.path().join(".reze-update-new"), folder.path().join("Reze.AppImage"));
        std::fs::write(&file, b"\x7fELF new").unwrap();
        std::fs::write(&target, b"\x7fELF old").unwrap();
        let digest = super::update_core::sha256_file(&file).unwrap();
        assert!(super::install(&file, "00", &target, false).is_err());
        super::install(&file, &digest, &target, false).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"\x7fELF new");
        assert_eq!(std::fs::read(folder.path().join("Reze.AppImage.previous")).unwrap(), b"\x7fELF old");
    }
}
