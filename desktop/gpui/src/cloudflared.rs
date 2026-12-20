//! `reze agent cloudflared [--install] [--progress]`: find cloudflared, or
//! download Cloudflare's official build into Reze's data folder, for Cloud
//! MCP (`reze_services::cloud_mcp::start` runs this command when it finds
//! no cloudflared). A port of desktop/cloudflared_setup.py, which the
//! bundled Python CLI of the GTK, AppKit and Windows apps runs for the same
//! command. GPUI ships no Python, so its own binary answers, with the same
//! protocol: `progress DONE TOTAL` lines on stderr and one JSON line on
//! stdout. The release's SHA-256 must match the digest GitHub reports (and
//! the checksum in the release notes, when listed) and the binary must run
//! `--version` before it replaces anything. Nothing is installed system-wide.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const RELEASE_API: &str = "https://api.github.com/repos/cloudflare/cloudflared/releases/latest";
const MAX_BINARY: u64 = 200 * 1024 * 1024;
const USAGE: &str = concat!(
    "usage: reze agent cloudflared [--install] [--progress]\n\n",
    "Find cloudflared, or install it into Reze's data folder\n\n",
    "  --install   Download it from Cloudflare's GitHub releases if missing\n",
    "  --progress  Write 'progress DONE TOTAL' lines to stderr",
);

/// A readable reason the install failed; `kind` is offline, verify or other.
#[derive(Debug, PartialEq)]
struct SetupError {
    kind: &'static str,
    message: String,
}

impl SetupError {
    fn other(message: impl Into<String>) -> Self {
        Self { kind: "other", message: message.into() }
    }

    fn offline(message: impl Into<String>) -> Self {
        Self { kind: "offline", message: message.into() }
    }

    fn verify(message: impl Into<String>) -> Self {
        Self { kind: "verify", message: message.into() }
    }

    fn io(error: std::io::Error) -> Self {
        Self::other(format!("Could not install cloudflared: {error}"))
    }
}

fn binary_name() -> &'static str {
    if cfg!(windows) {
        "cloudflared.exe"
    } else {
        "cloudflared"
    }
}

/// The data folder the app gives the services (`agents::install`), whose
/// `bin` is the last place `cloud_mcp::cloudflared` looks.
fn data_dir() -> PathBuf {
    crate::theme::data_dir().unwrap_or_else(|| std::env::temp_dir().join("reze"))
}

/// Cloudflare's release asset for this system (`std::env::consts` names).
fn asset_name(os: &str, machine: &str) -> Result<String, SetupError> {
    let unsupported =
        || SetupError::other(format!("Cloudflare does not publish cloudflared for this processor ({machine})."));
    let arch = match machine.to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" => "amd64",
        "aarch64" | "arm64" => "arm64",
        "arm" | "armv7l" | "armv6l" => "arm",
        "x86" | "i686" | "i386" => "386",
        _ => return Err(unsupported()),
    };
    match os {
        // Windows on Arm runs the x64 build.
        "windows" => match arch {
            "amd64" | "arm64" => Ok("cloudflared-windows-amd64.exe".to_owned()),
            "386" => Ok("cloudflared-windows-386.exe".to_owned()),
            _ => Err(unsupported()),
        },
        "macos" => match arch {
            "amd64" | "arm64" => Ok(format!("cloudflared-darwin-{arch}.tgz")),
            _ => Err(unsupported()),
        },
        _ => Ok(format!("cloudflared-linux-{arch}")),
    }
}

fn valid_tag(tag: &str) -> bool {
    (1..=40).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

fn sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The latest release's tag and the asset's expected SHA-256 (lower hex),
/// from GitHub's release JSON.
fn release_info(asset: &str, data: &Value) -> Result<(String, String), SetupError> {
    let tag = data["tag_name"]
        .as_str()
        .filter(|tag| valid_tag(tag))
        .ok_or_else(|| SetupError::other("GitHub returned an unreadable release list."))?;
    let mut digest = None;
    for item in data["assets"].as_array().into_iter().flatten() {
        if item["name"].as_str() == Some(asset) {
            if let Some(hex) = item["digest"].as_str().and_then(|value| value.strip_prefix("sha256:")) {
                digest = Some(hex.to_ascii_lowercase());
            }
        }
    }
    let body = data["body"].as_str().unwrap_or_default();
    let pattern = format!(r"(?m)^\s*{}:\s*([0-9a-fA-F]{{64}})\s*$", regex::escape(asset));
    let noted = regex::Regex::new(&pattern)
        .ok()
        .and_then(|re| re.captures(body).map(|found| found[1].to_ascii_lowercase()));
    if let (Some(digest), Some(noted)) = (&digest, &noted) {
        if digest != noted {
            return Err(SetupError::verify("The release's published checksums disagree; not installing."));
        }
    }
    let expected = digest.or(noted).filter(|hex| sha256_hex(hex)).ok_or_else(|| {
        SetupError::verify(format!("Cloudflare's release {tag} lists no checksum for {asset}; not installing."))
    })?;
    Ok((tag.to_owned(), expected))
}

fn get(url: &str, seconds: u64, accept: &str) -> Result<reqwest::blocking::Response, SetupError> {
    crate::http::open(url, seconds, accept).map_err(|failure| match failure {
        crate::http::Failure::Status(403 | 429) => SetupError::other(
            "GitHub is limiting downloads from this network right now. Try again in a few minutes.",
        ),
        crate::http::Failure::Status(code) => SetupError::other(format!("GitHub answered HTTP {code} for {url}.")),
        crate::http::Failure::Offline(reason) => SetupError::offline(format!(
            "Could not reach GitHub to download cloudflared. Check your internet connection. ({reason})"
        )),
    })
}

fn stopped(error: std::io::Error) -> SetupError {
    SetupError::offline(format!("The download stopped: {error}. Check your connection and try again."))
}

fn latest_release() -> Result<Value, SetupError> {
    let response = get(RELEASE_API, 20, "application/vnd.github+json")?;
    let mut text = Vec::new();
    Read::take(response, 2_000_000).read_to_end(&mut text).map_err(stopped)?;
    serde_json::from_slice(&text).map_err(|_| SetupError::other("GitHub returned an unreadable release list."))
}

/// Copy `body` to `out`, hashing and reporting it, refusing more than
/// `MAX_BINARY` bytes or fewer than the announced `total`. The SHA-256 hex.
fn copy_hashed<R: Read, W: Write>(
    body: &mut R,
    out: &mut W,
    total: u64,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<String, SetupError> {
    let mut digest = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    progress(0, total);
    loop {
        let read = match body.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(stopped(error)),
        };
        done += read as u64;
        if done > MAX_BINARY {
            return Err(SetupError::verify("The download is far larger than cloudflared should be; stopped."));
        }
        digest.update(&buffer[..read]);
        out.write_all(&buffer[..read]).map_err(SetupError::io)?;
        progress(done, total);
    }
    if total != 0 && done != total {
        return Err(SetupError::offline("The download was cut short. Check your connection and try again."));
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn does_not_run() -> SetupError {
    SetupError::verify("The downloaded cloudflared does not run on this computer.")
}

/// A tar header field: the bytes before the first NUL.
fn tar_text(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

/// A tar header's octal number (sizes past 8 GB use base-256: refused).
fn tar_octal(field: &[u8]) -> Option<u64> {
    if field.first().is_some_and(|&b| b & 0x80 != 0) {
        return None;
    }
    let text = tar_text(field);
    let text = text.trim_matches(|c: char| c == ' ' || c == '\0');
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

/// Copy only the `cloudflared` executable out of the verified macOS archive
/// (an uncompressed tar stream here). Archive paths, links, modes and owners
/// are never applied, as `_unpack_mac` in cloudflared_setup.py.
fn unpack_tar<R: Read, W: Write>(tar: &mut R, out: &mut W) -> Result<(), SetupError> {
    let mut header = [0u8; 512];
    loop {
        if tar.read_exact(&mut header).is_err() || header.iter().all(|&b| b == 0) {
            return Err(does_not_run());
        }
        let name = tar_text(&header[0..100]);
        let size = tar_octal(&header[124..136]).ok_or_else(does_not_run)?;
        let regular = matches!(header[156], b'0' | 0);
        if name == "cloudflared" || name == "./cloudflared" {
            if !regular || size == 0 || size > MAX_BINARY {
                return Err(does_not_run());
            }
            let copied = std::io::copy(&mut Read::take(&mut *tar, size), &mut *out).map_err(|_| does_not_run())?;
            return if copied == size { Ok(()) } else { Err(does_not_run()) };
        }
        // Skip this member's data, padded to whole 512-byte blocks.
        let padded = size.div_ceil(512) * 512;
        let skipped =
            std::io::copy(&mut Read::take(&mut *tar, padded), &mut std::io::sink()).map_err(|_| does_not_run())?;
        if skipped != padded {
            return Err(does_not_run());
        }
    }
}

/// `cloudflared --version`'s first line, or why the binary is unusable.
fn version(path: &Path) -> Result<String, SetupError> {
    let mut command = Command::new(path);
    command.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up from the windowless app.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|error| SetupError::verify(format!("The downloaded cloudflared does not run: {error}")))?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(does_not_run());
            }
        }
    };
    let mut text = String::new();
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_string(&mut text);
    }
    if text.trim().is_empty() {
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut text);
        }
    }
    let first = text.trim().lines().next().unwrap_or_default().to_owned();
    if status.success() && first.starts_with("cloudflared version") {
        Ok(first)
    } else {
        Err(does_not_run())
    }
}

fn create_new(path: &Path) -> Result<fs::File, SetupError> {
    fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(SetupError::io)
}

/// Download `asset` into `download`, check its digest, and leave the
/// executable at `partial` (unpacked from the archive on macOS).
fn fetch_into(
    tag: &str,
    asset: &str,
    expected: &str,
    download: &Path,
    partial: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), SetupError> {
    let url = format!("https://github.com/cloudflare/cloudflared/releases/download/{tag}/{asset}");
    let mut response = get(&url, 600, "*/*")?;
    let total = response.content_length().unwrap_or(0);
    if total > MAX_BINARY {
        return Err(SetupError::verify("The download is far larger than cloudflared should be; stopped."));
    }
    let mut file = create_new(download)?;
    let digest = copy_hashed(&mut response, &mut file, total, progress)?;
    file.sync_all().map_err(SetupError::io)?;
    drop(file);
    if digest != expected {
        return Err(SetupError::verify("The downloaded cloudflared does not match Cloudflare's checksum; deleted it."));
    }
    if download != partial {
        let archive = fs::File::open(download).map_err(SetupError::io)?;
        let mut out = create_new(partial)?;
        unpack_tar(&mut flate2::read::GzDecoder::new(archive), &mut out)?;
        out.sync_all().map_err(SetupError::io)?;
    }
    Ok(())
}

/// Download, verify and install cloudflared into the data folder's `bin`.
fn install(progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf, SetupError> {
    let asset = asset_name(std::env::consts::OS, std::env::consts::ARCH)?;
    let (tag, expected) = release_info(&asset, &latest_release()?)?;
    let dir = data_dir().join("bin");
    fs::create_dir_all(&dir).map_err(SetupError::io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Only this user may replace the binary the tunnel runs.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(SetupError::io)?;
    }
    let target = dir.join(binary_name());
    let id = std::process::id();
    let partial = dir.join(format!(".cloudflared.{id}.partial{}", if cfg!(windows) { ".exe" } else { "" }));
    let download = if asset.ends_with(".tgz") {
        dir.join(format!(".cloudflared.{id}.partial.tgz"))
    } else {
        partial.clone()
    };
    let result = fetch_into(&tag, &asset, &expected, &download, &partial, progress).and_then(|()| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&partial, fs::Permissions::from_mode(0o755)).map_err(SetupError::io)?;
        }
        version(&partial)?;
        fs::rename(&partial, &target).map_err(SetupError::io)
    });
    let _ = fs::remove_file(&partial);
    if download != partial {
        let _ = fs::remove_file(&download);
    }
    result.map(|()| target)
}

fn failure(error: &SetupError) -> Value {
    json!({"ok": false, "error": {"kind": error.kind, "message": error.message}})
}

/// Run the subcommand with the arguments after `agent cloudflared`; the
/// process exit code.
pub fn main(args: &[String]) -> i32 {
    let (mut wants_install, mut show_progress) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--install" => wants_install = true,
            "--progress" => show_progress = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return 0;
            }
            other => {
                eprintln!("{USAGE}\nreze agent cloudflared: unrecognized argument: {other}");
                return 2;
            }
        }
    }
    let mut last = None;
    let mut report = |done: u64, total: u64| {
        if !show_progress {
            return;
        }
        // One line per percent (or per MB when the size is unknown).
        let step = if total > 0 { done * 100 / total } else { done / (1024 * 1024) };
        if last != Some(step) {
            last = Some(step);
            eprintln!("progress {done} {total}");
        }
    };
    let found = match reze_services::cloud_mcp::cloudflared_in(&data_dir()) {
        Some(path) => Ok((path, false)),
        None if wants_install => install(&mut report).map(|path| (path, true)),
        None => Err(SetupError { kind: "missing", message: "cloudflared is not installed".to_owned() }),
    };
    let reply = found.and_then(|(path, installed)| {
        let version = version(&path)?;
        Ok(json!({"ok": true, "path": path.display().to_string(), "installed": installed, "version": version}))
    });
    match reply {
        Ok(reply) => {
            println!("{reply}");
            0
        }
        Err(error) => {
            println!("{}", failure(&error));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_match_cloudflares_names() {
        assert_eq!(asset_name("linux", "x86_64").unwrap(), "cloudflared-linux-amd64");
        assert_eq!(asset_name("linux", "aarch64").unwrap(), "cloudflared-linux-arm64");
        assert_eq!(asset_name("linux", "arm").unwrap(), "cloudflared-linux-arm");
        assert_eq!(asset_name("linux", "x86").unwrap(), "cloudflared-linux-386");
        assert_eq!(asset_name("macos", "aarch64").unwrap(), "cloudflared-darwin-arm64.tgz");
        assert_eq!(asset_name("macos", "x86_64").unwrap(), "cloudflared-darwin-amd64.tgz");
        assert_eq!(asset_name("windows", "aarch64").unwrap(), "cloudflared-windows-amd64.exe");
        assert_eq!(asset_name("windows", "x86").unwrap(), "cloudflared-windows-386.exe");
        assert!(asset_name("macos", "arm").is_err());
        assert!(asset_name("windows", "arm").is_err());
        assert!(asset_name("linux", "riscv64").is_err());
    }

    const SUM: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn release_checksum_comes_from_github_or_the_notes() {
        let asset = "cloudflared-linux-amd64";
        let digest = json!({"tag_name": "2026.12.0", "assets": [
            {"name": "other", "digest": "sha256:ffff"},
            {"name": asset, "digest": format!("sha256:{}", SUM.to_uppercase())},
        ]});
        assert_eq!(release_info(asset, &digest).unwrap(), ("2026.12.0".to_owned(), SUM.to_owned()));
        let noted = json!({"tag_name": "2026.12.0", "body": format!("SHA256 Checksums:\r\n{asset}: {SUM}\r\n")});
        assert_eq!(release_info(asset, &noted).unwrap().1, SUM);
        // A longer asset name with the same prefix is not this one.
        let longer = json!({"tag_name": "1", "body": format!("{asset}.deb: {SUM}\n")});
        assert_eq!(release_info(asset, &longer).unwrap_err().kind, "verify");
    }

    #[test]
    fn release_without_agreeing_checksum_is_refused() {
        let asset = "cloudflared-linux-amd64";
        let other = "f".repeat(64);
        let disagree = json!({"tag_name": "1", "assets": [{"name": asset, "digest": format!("sha256:{SUM}")}],
            "body": format!("{asset}: {other}")});
        assert_eq!(release_info(asset, &disagree).unwrap_err().kind, "verify");
        let short = json!({"tag_name": "1", "assets": [{"name": asset, "digest": "sha256:abc"}]});
        assert_eq!(release_info(asset, &short).unwrap_err().kind, "verify");
        let bad_tag = json!({"tag_name": "../x", "assets": [{"name": asset, "digest": format!("sha256:{SUM}")}]});
        assert_eq!(release_info(asset, &bad_tag).unwrap_err().kind, "other");
        assert_eq!(release_info(asset, &json!([])).unwrap_err().kind, "other");
    }

    #[test]
    fn copy_hashes_reports_and_checks_length() {
        let mut seen = Vec::new();
        let mut out = Vec::new();
        let hex = copy_hashed(&mut &b"abc"[..], &mut out, 3, &mut |done, total| seen.push((done, total))).unwrap();
        assert_eq!(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(out, b"abc");
        assert_eq!(seen, [(0, 3), (3, 3)]);
        let short = copy_hashed(&mut &b"ab"[..], &mut Vec::new(), 3, &mut |_, _| {});
        assert_eq!(short.unwrap_err().kind, "offline");
        assert!(copy_hashed(&mut &b"ab"[..], &mut Vec::new(), 0, &mut |_, _| {}).is_ok());
    }

    fn member(name: &str, kind: u8, data: &[u8]) -> Vec<u8> {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        let size = format!("{:011o}\0", data.len());
        header[124..136].copy_from_slice(size.as_bytes());
        header[156] = kind;
        let mut bytes = header.to_vec();
        bytes.extend_from_slice(data);
        bytes.resize(bytes.len().div_ceil(512) * 512, 0);
        bytes
    }

    fn archive(members: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes: Vec<u8> = members.concat();
        bytes.extend_from_slice(&[0u8; 1024]);
        bytes
    }

    #[test]
    fn tar_yields_only_the_regular_cloudflared() {
        let tar = archive(&[member("LICENSE", b'0', &[b'x'; 700]), member("./cloudflared", b'0', b"binary")]);
        let mut out = Vec::new();
        unpack_tar(&mut &tar[..], &mut out).unwrap();
        assert_eq!(out, b"binary");
        // Through gzip, as the macOS download arrives.
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&tar).unwrap();
        let gz = gz.finish().unwrap();
        let mut out = Vec::new();
        unpack_tar(&mut flate2::read::GzDecoder::new(&gz[..]), &mut out).unwrap();
        assert_eq!(out, b"binary");
    }

    #[test]
    fn tar_refuses_links_missing_and_truncated_members() {
        let link = archive(&[member("cloudflared", b'2', b"")]);
        assert!(unpack_tar(&mut &link[..], &mut Vec::new()).is_err());
        let missing = archive(&[member("README", b'0', b"hi")]);
        assert!(unpack_tar(&mut &missing[..], &mut Vec::new()).is_err());
        let mut cut = member("cloudflared", b'0', &[1u8; 600]);
        cut.truncate(700);
        assert!(unpack_tar(&mut &cut[..], &mut Vec::new()).is_err());
        assert_eq!(tar_octal(b"00000000012\0"), Some(10));
        assert_eq!(tar_octal(&[0x80, 0, 0, 1]), None);
    }
}
