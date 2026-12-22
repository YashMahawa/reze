//! The parts of the AppImage self-update shared by the GTK and GPUI apps:
//! which file is running, the signed checksum list, and the atomic swap.
//! Each app brings its own Ed25519 verification (`Verify`).
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// True when `signature` of `message` verifies with the public `key`.
pub(crate) type Verify = fn(key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool;

/// The running AppImage file, when this is one.
pub(crate) fn appimage() -> Option<PathBuf> {
    let image = PathBuf::from(std::env::var_os("APPIMAGE")?);
    let dir = PathBuf::from(std::env::var_os("APPDIR")?);
    let exe = std::env::current_exe().ok()?;
    (exe.starts_with(dir) && image.is_file()).then_some(image)
}

/// A base64 public key, as `packaging/keys/update-signing.pub` holds it.
pub(crate) fn key_bytes(key: &str) -> Result<[u8; 32], String> {
    let damaged = || "The built-in update key is damaged".to_owned();
    let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, key.trim()).map_err(|_| damaged())?;
    bytes.try_into().map_err(|_| damaged())
}

/// The expected SHA-256 of `name`, if `sums` is signed by `key`.
pub(crate) fn signed_digest(key: &str, verify: Verify, sums: &[u8], signature: &[u8], name: &str) -> Result<String, String> {
    let signature: [u8; 64] = signature.try_into().map_err(|_| "The update signature is malformed".to_owned())?;
    if !verify(&key_bytes(key)?, sums, &signature) {
        return Err("The update's signature does not match Reze's release key".to_owned());
    }
    let text = std::str::from_utf8(sums).map_err(|_| "The checksum list is not text".to_owned())?;
    text.lines()
        .filter_map(|line| {
            let (digest, file) = line.split_once(char::is_whitespace)?;
            Some((digest, file.trim().trim_start_matches('*')))
        })
        .find(|(digest, file)| *file == name && digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|(digest, _)| digest.to_ascii_lowercase())
        .ok_or_else(|| format!("{name} is not in the signed checksum list"))
}

pub(crate) fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Check `staged` against its signed digest `expected` and atomically put
/// it in place of `target`, keeping the old one as `target.previous`.
#[cfg(unix)]
pub(crate) fn replace_appimage(staged: &Path, target: &Path, expected: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let actual = sha256_file(staged).map_err(|error| error.to_string())?;
    if actual != expected {
        return Err("The downloaded AppImage does not match its signed checksum".into());
    }
    let mut header = [0u8; 4];
    std::fs::File::open(staged).and_then(|mut file| file.read_exact(&mut header)).map_err(|error| error.to_string())?;
    if &header != b"\x7fELF" {
        return Err("The download is not an AppImage".into());
    }
    std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755)).map_err(|error| error.to_string())?;
    let previous = target.with_extension("AppImage.previous");
    let _ = std::fs::remove_file(&previous);
    std::fs::hard_link(target, &previous).or_else(|_| std::fs::copy(target, &previous).map(|_| ())).ok();
    std::fs::rename(staged, target).map_err(|error| error.to_string())
}
