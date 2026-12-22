//! The AppImage's update: the GPUI assets of the latest release, checked
//! against `SHA256SUMS-gpui`, signed with the key GTK's updater trusts.
//! Never the GTK AppImage. Everything here blocks.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ring::signature::{UnparsedPublicKey, ED25519};

use super::{Found, Staged};

#[path = "../../linux-gtk/src/update_core.rs"]
mod update_core;

const PUBLIC_KEY: &str = include_str!("../../../packaging/keys/update-signing.pub");
const SUMS: &str = "SHA256SUMS-gpui";
const SIGNATURE: &str = "SHA256SUMS-gpui.sig";
const LATEST_API: &str = "https://api.github.com/repos/YashMahawa/reze/releases/latest";
/// Staged downloads and partial files beside the AppImage.
const PREFIX: &str = ".reze-update-";

fn asset(version: &str) -> String {
    format!("Reze-GPUI-{version}-x86_64.AppImage")
}

/// Test overrides, compiled out of release builds: `REZE_UPDATE_DIR` is a
/// folder holding `release.json` and the assets, `REZE_UPDATE_KEY` a
/// base64 public key.
fn override_var(name: &str) -> Option<String> {
    if cfg!(any(test, debug_assertions)) {
        std::env::var(name).ok().filter(|value| !value.is_empty())
    } else {
        None
    }
}

fn key() -> String {
    override_var("REZE_UPDATE_KEY").unwrap_or_else(|| PUBLIC_KEY.to_owned())
}

fn verify(key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    UnparsedPublicKey::new(&ED25519, &key[..]).verify(message, signature).is_ok()
}

pub fn target() -> Option<PathBuf> {
    update_core::appimage()
}

fn offline() -> String {
    crate::i18n::tr("Could not reach the update service. Check your connection and try again.").to_owned()
}

fn failed() -> String {
    crate::i18n::tr("The download failed. Check your connection and try again.").to_owned()
}

pub fn check() -> Result<Found, String> {
    let body = match override_var("REZE_UPDATE_DIR") {
        Some(folder) => std::fs::read(Path::new(&folder).join("release.json")).ok(),
        None => crate::http::get(LATEST_API, 1_000_000, 15, "application/vnd.github+json"),
    };
    let release = serde_json::from_slice::<serde_json::Value>(&body.ok_or_else(offline)?)
        .map_err(|_| crate::i18n::tr("The update service sent an unreadable reply.").to_owned())?;
    found(&release, env!("CARGO_PKG_VERSION"))
}

/// Only a newer release carrying this build's three files is an update.
fn found(release: &serde_json::Value, current: &str) -> Result<Found, String> {
    let Some(latest) = crate::app_pages::newer(release, current)? else { return Ok(Found::Current) };
    let has = |wanted: &str| {
        release["assets"].as_array().is_some_and(|assets| assets.iter().any(|a| a["name"].as_str() == Some(wanted)))
    };
    Ok(if has(&asset(&latest)) && has(SUMS) && has(SIGNATURE) { Found::Update(latest) } else { Found::NoBuild(latest) })
}

/// The release asset as a stream, and its size when known.
fn open(version: &str, name: &str) -> Result<(Box<dyn Read>, Option<u64>), String> {
    if let Some(folder) = override_var("REZE_UPDATE_DIR") {
        let file = std::fs::File::open(Path::new(&folder).join(name)).map_err(|_| failed())?;
        let length = file.metadata().ok().map(|meta| meta.len());
        return Ok((Box::new(file), length));
    }
    let url = format!("https://github.com/YashMahawa/reze/releases/download/v{version}/{name}");
    let response = crate::http::open(&url, Duration::from_secs(3600).as_secs(), "application/octet-stream").map_err(|_| failed())?;
    let length = response.content_length();
    Ok((Box::new(response), length))
}

fn small(version: &str, name: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    open(version, name)?.0.take(100_000).read_to_end(&mut bytes).map_err(|_| failed())?;
    Ok(bytes)
}

/// The folder to stage in (the AppImage's own, so the swap is one rename),
/// refused when the AppImage can't be replaced.
fn writable_folder(target: &Path) -> Result<PathBuf, String> {
    let refused = || {
        crate::i18n::trf("Reze cannot replace {path}: it is read-only.", &[("path", &target.display().to_string())])
    };
    let folder = target.parent().ok_or_else(refused)?;
    if std::fs::metadata(target).map_err(|_| refused())?.permissions().readonly() {
        return Err(refused());
    }
    tempfile::Builder::new().prefix(PREFIX).tempfile_in(folder).map_err(|_| refused())?;
    Ok(folder.to_path_buf())
}

/// Drop what an interrupted or superseded update left more than a day ago.
fn sweep(folder: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|time| time.elapsed().is_ok_and(|age| age > Duration::from_secs(24 * 3600)));
        if old && entry.path() != keep && entry.file_name().to_string_lossy().starts_with(PREFIX) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub fn download(version: &str, target: &Path, mut progress: impl FnMut(u8)) -> Result<Staged, String> {
    let folder = writable_folder(target)?;
    let name = asset(version);
    let sums = small(version, SUMS)?;
    let signature = small(version, SIGNATURE)?;
    // Unsigned or wrongly signed releases stop here, before the big file.
    let expected = update_core::signed_digest(&key(), verify, &sums, &signature, &name)?;
    let file = folder.join(format!("{PREFIX}{name}"));
    sweep(&folder, &file);
    let staged = Staged { version: version.to_owned(), file, sums, signature };
    if update_core::sha256_file(&staged.file).is_ok_and(|digest| digest == expected) {
        return Ok(staged);
    }
    let (mut body, length) = open(version, &name)?;
    let mut part = tempfile::Builder::new().prefix(PREFIX).suffix(".part").tempfile_in(&folder).map_err(|error| error.to_string())?;
    let mut buffer = vec![0u8; 1 << 16];
    let (mut done, mut shown) = (0u64, 0u8);
    loop {
        let read = body.read(&mut buffer).map_err(|_| failed())?;
        if read == 0 {
            break;
        }
        done += read as u64;
        if done > 1 << 30 {
            return Err(failed());
        }
        part.as_file_mut().write_all(&buffer[..read]).map_err(|error| error.to_string())?;
        let percent = length.filter(|length| *length > 0).map_or(0, |length| (done * 100 / length).min(100) as u8);
        if percent != shown {
            shown = percent;
            progress(percent);
        }
    }
    if update_core::sha256_file(part.path()).map_err(|error| error.to_string())? != expected {
        return Err("The downloaded AppImage does not match its signed checksum".into());
    }
    part.persist(&staged.file).map_err(|error| error.to_string())?;
    Ok(staged)
}

pub fn install(staged: &Staged, target: &Path) -> Result<(), String> {
    install_with(&key(), staged, target)
}

/// Verified again at the moment of the swap: the file waited on disk.
fn install_with(key: &str, staged: &Staged, target: &Path) -> Result<(), String> {
    writable_folder(target)?;
    let expected = update_core::signed_digest(key, verify, &staged.sums, &staged.signature, &asset(&staged.version))?;
    update_core::replace_appimage(&staged.file, target, &expected)
}

/// The download still matches its signed checksum.
pub fn sound(staged: &Staged) -> bool {
    update_core::signed_digest(&key(), verify, &staged.sums, &staged.signature, &asset(&staged.version))
        .is_ok_and(|expected| update_core::sha256_file(&staged.file).is_ok_and(|digest| digest == expected))
}

/// Delete a download that will not be installed (only ever our own files).
pub fn discard(staged: &Staged) {
    if staged.file.file_name().is_some_and(|name| name.to_string_lossy().starts_with(PREFIX)) {
        let _ = std::fs::remove_file(&staged.file);
    }
}

/// Start the AppImage again once this process has gone.
pub fn relaunch() {
    let Some(target) = target() else { return };
    let child = std::process::Command::new("sh")
        .args(["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec \"$0\""])
        .arg(&target)
        .arg(std::process::id().to_string())
        .stdin(std::process::Stdio::null())
        .spawn();
    if let Err(error) = child {
        log::error!("could not restart Reze: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn throwaway() -> (Ed25519KeyPair, String) {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7u8; 32]).unwrap();
        let public = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, pair.public_key().as_ref());
        (pair, public)
    }

    fn staged(folder: &Path, pair: &Ed25519KeyPair) -> (Staged, PathBuf) {
        let file = folder.join(".reze-update-new");
        std::fs::write(&file, b"\x7fELF new").unwrap();
        let target = folder.join("Reze.AppImage");
        std::fs::write(&target, b"\x7fELF old").unwrap();
        let sums = format!("{}  {}\n", update_core::sha256_file(&file).unwrap(), asset("9.9.9")).into_bytes();
        let signature = pair.sign(&sums).as_ref().to_vec();
        (Staged { version: "9.9.9".into(), file, sums, signature }, target)
    }

    #[test]
    fn a_signed_download_replaces_the_appimage() {
        let folder = tempfile::tempdir().unwrap();
        let (pair, public) = throwaway();
        let (staged, target) = staged(folder.path(), &pair);
        install_with(&public, &staged, &target).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"\x7fELF new");
        assert_eq!(std::fs::read(folder.path().join("Reze.AppImage.previous")).unwrap(), b"\x7fELF old");
    }

    #[test]
    fn unsigned_wrongly_signed_altered_older_and_read_only_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let (pair, public) = throwaway();
        let (good, target) = staged(folder.path(), &pair);
        let unchanged = || assert_eq!(std::fs::read(&target).unwrap(), b"\x7fELF old");
        // Not the release key.
        assert!(install_with(PUBLIC_KEY, &good, &target).is_err());
        let mut unsigned = good.clone();
        unsigned.signature.clear();
        assert!(install_with(&public, &unsigned, &target).is_err());
        // A genuine old list offered as a newer version.
        let mut replayed = good.clone();
        replayed.version = "10.0.0".into();
        assert!(install_with(&public, &replayed, &target).is_err());
        unchanged();
        let mut permissions = std::fs::metadata(&target).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&target, permissions).unwrap();
        assert!(install_with(&public, &good, &target).is_err());
        unchanged();
        std::fs::remove_file(&target).unwrap();
        std::fs::write(&target, b"\x7fELF old").unwrap();
        std::fs::write(&good.file, b"\x7fELF altered").unwrap();
        assert!(install_with(&public, &good, &target).is_err());
        unchanged();
    }

    #[test]
    fn only_a_release_with_this_builds_files_is_an_update() {
        let release = |names: &[&str]| {
            let assets: Vec<_> = names.iter().map(|name| serde_json::json!({ "name": name })).collect();
            serde_json::json!({ "tag_name": "v9.0.0", "assets": assets })
        };
        let name = asset("9.0.0");
        assert_eq!(found(&release(&[name.as_str(), SUMS, SIGNATURE]), "0.8.0"), Ok(Found::Update("9.0.0".into())));
        assert_eq!(found(&release(&["Reze-9.0.0-x86_64.AppImage", "SHA256SUMS-linux"]), "0.8.0"), Ok(Found::NoBuild("9.0.0".into())));
        assert_eq!(found(&release(&[name.as_str(), SUMS, SIGNATURE]), "9.0.0"), Ok(Found::Current));
    }
}
