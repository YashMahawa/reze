//! Settings › Storage and Settings › Updates, as GTK's `app_pages.rs`:
//! what the picture caches take with Clear cache and a bounded, read-only
//! breakdown of the folders Reze keeps (only regenerable caches can be
//! cleared), and a check of the latest published release that opens its
//! page; nothing is downloaded or installed. Everything here blocks;
//! callers run it off the main thread.

use std::path::PathBuf;

pub const RELEASES: &str = "https://github.com/YashMahawa/reze/releases/latest";
const LATEST_API: &str = "https://api.github.com/repos/YashMahawa/reze/releases/latest";
const MAX_ENTRIES: usize = 20_000;
const MAX_DEPTH: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Protected,
    Clearable,
}

pub struct Category {
    pub label: &'static str,
    pub class: Class,
    paths: Vec<PathBuf>,
}

/// The picture caches, as GTK's `preview_caches`: web pictures and
/// YouTube thumbnails.
fn caches() -> Vec<PathBuf> {
    smd_portable::web_image_dir().into_iter().chain(crate::youtube::cache_folder()).collect()
}

/// GTK's background artwork cache, in the cache folder Reze shares with it.
fn artwork_cache() -> Vec<PathBuf> {
    crate::youtube::cache_root().map(|root| root.join("reze/native-gtk-artwork")).into_iter().collect()
}

fn categories() -> Vec<Category> {
    let config = crate::theme::config_dir().unwrap_or_default();
    let settings = ["native-gtk.ini", "native-gtk-theme.json", "native-gtk-pdf.json", "native-gtk-recent.json", "native-gtk-positions.json", "session.json"];
    let mut kept = vec![Category {
        label: crate::i18n::tr("Settings and session"),
        class: Class::Protected,
        paths: settings.iter().map(|name| config.join(name)).collect(),
    }];
    let mut drafts = vec![config.join("drafts.json")];
    if let Some(data) = crate::theme::data_dir() {
        drafts.push(data.join("recovered"));
    }
    kept.push(Category { label: crate::i18n::tr("Drafts and recovered copies"), class: Class::Protected, paths: drafts });
    let fonts = crate::theme::data_dir().map(|data| data.join("fonts")).into_iter().collect();
    kept.push(Category { label: crate::i18n::tr("Fonts"), class: Class::Protected, paths: fonts });
    kept.push(Category { label: crate::i18n::tr("AI agent sessions"), class: Class::Protected, paths: vec![crate::agent_clients::sessions_dir()] });
    kept.push(Category { label: crate::i18n::tr("Cached previews and thumbnails"), class: Class::Clearable, paths: caches() });
    kept.push(Category { label: crate::i18n::tr("Background artwork cache"), class: Class::Clearable, paths: artwork_cache() });
    kept
}

/// Bytes and regular files under `paths`, never following links; `false`
/// when the scan was bounded or something could not be read.
fn measure(paths: &[PathBuf], budget: &mut usize) -> (u64, u64, bool) {
    let (mut bytes, mut files, mut complete) = (0u64, 0u64, true);
    let mut stack: Vec<(PathBuf, usize)> = paths.iter().map(|path| (path.clone(), 0)).collect();
    while let Some((path, depth)) = stack.pop() {
        if *budget == 0 {
            return (bytes, files, false);
        }
        *budget -= 1;
        let Ok(info) = std::fs::symlink_metadata(&path) else { continue };
        if info.is_file() {
            bytes += info.len();
            files += 1;
        } else if info.is_dir() {
            if depth >= MAX_DEPTH {
                complete = false;
                continue;
            }
            match std::fs::read_dir(&path) {
                Ok(entries) => stack.extend(entries.flatten().map(|entry| (entry.path(), depth + 1))),
                Err(_) => complete = false,
            }
        }
    }
    (bytes, files, complete)
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{bytes} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

/// The size line: what the caches take.
pub fn cache_bytes() -> u64 {
    let mut budget = MAX_ENTRIES;
    measure(&caches(), &mut budget).0
}

/// Clear cache is offered only for a measured, non-empty cache.
pub fn can_clear(bytes: Option<u64>) -> bool {
    bytes.is_some_and(|bytes| bytes > 0)
}

/// Every folder Reze keeps: label, class, bytes and files; and whether
/// the whole scan finished.
pub fn breakdown() -> (Vec<(&'static str, Class, u64, u64)>, bool) {
    let mut budget = MAX_ENTRIES;
    let mut complete = true;
    let rows = categories()
        .into_iter()
        .map(|category| {
            let (bytes, files, whole) = measure(&category.paths, &mut budget);
            complete &= whole;
            (category.label, category.class, bytes, files)
        })
        .collect();
    (rows, complete)
}

/// Empty the caches, refusing anything that is not a real directory
/// inside the user's cache folder.
pub fn clear_caches() -> std::io::Result<()> {
    let Some(root) = crate::youtube::cache_root() else { return Ok(()) };
    for path in caches().into_iter().chain(artwork_cache()) {
        let Ok(info) = std::fs::symlink_metadata(&path) else { continue };
        if !info.is_dir() || !path.starts_with(&root) {
            continue;
        }
        std::fs::remove_dir_all(&path)?;
    }
    Ok(())
}

/// A pre-release identifier ("beta", "1"); numbers sort before words (SemVer).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Pre {
    Number(u64),
    Word(String),
}

/// "v0.6.35", "0.6.35" or "0.7.0-beta.1", ordered by SemVer precedence.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    numbers: (u32, u32, u32),
    /// True for a release: it sorts after every pre-release of the same numbers.
    release: bool,
    pre: Vec<Pre>,
}

fn version(text: &str) -> Option<Version> {
    let text = text.trim().trim_start_matches('v');
    let (core, pre) = match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    };
    let mut parts = core.split('.').map(|part| part.parse::<u32>().ok());
    let numbers = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() {
        return None;
    }
    let pre = match pre {
        None => Vec::new(),
        Some(pre) => pre
            .split('.')
            .map(|part| {
                if part.is_empty() || !part.chars().all(|c| c.is_ascii_alphanumeric()) {
                    None
                } else if part.chars().all(|c| c.is_ascii_digit()) {
                    part.parse().ok().map(Pre::Number)
                } else {
                    Some(Pre::Word(part.to_owned()))
                }
            })
            .collect::<Option<Vec<_>>>()?,
    };
    Some(Version { numbers, release: pre.is_empty(), pre })
}

/// The newest stable release's version when it is newer than this build
/// (GTK's rule: pre-releases and drafts are never offered).
pub(crate) fn newer(release: &serde_json::Value, current: &str) -> Result<Option<String>, String> {
    if release.get("draft").and_then(|v| v.as_bool()) == Some(true) || release.get("prerelease").and_then(|v| v.as_bool()) == Some(true) {
        return Ok(None);
    }
    let tag = release.get("tag_name").and_then(|tag| tag.as_str()).ok_or(crate::i18n::tr("The release has no version."))?;
    let (latest, here) = (
        version(tag).ok_or(crate::i18n::tr("The release version is not valid."))?,
        version(current).ok_or(crate::i18n::tr("This build's version is not valid."))?,
    );
    Ok((latest > here).then(|| tag.trim_start_matches('v').to_owned()))
}

/// Ask GitHub for the latest release: the message Settings shows.
pub fn check() -> String {
    let reply = crate::http::get(LATEST_API, 1_000_000, 15, "application/vnd.github+json");
    let current = env!("CARGO_PKG_VERSION");
    match reply {
        None => crate::i18n::tr("Could not reach the update service. Check your connection and try again.").to_owned(),
        Some(body) => match serde_json::from_slice::<serde_json::Value>(&body)
            .map_err(|_| crate::i18n::tr("The update service sent an unreadable reply.").to_owned())
            .and_then(|release| newer(&release, current))
        {
            Ok(Some(latest)) => crate::i18n::trf("Reze {latest} is available. Open the release page to download it.", &[("latest", &latest.to_string())]),
            Ok(None) => crate::i18n::trf("You have the latest version ({version}).", &[("version", &current.to_string())]),
            Err(reason) => reason,
        },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn clearing_waits_for_something_to_clear() {
        assert!(!super::can_clear(None));
        assert!(!super::can_clear(Some(0)));
        assert!(super::can_clear(Some(1)));
    }

    use super::*;

    #[test]
    fn compares_release_versions() {
        assert_eq!(version("v1.2.3").map(|v| v.numbers), Some((1, 2, 3)));
        assert_eq!(version("1.2"), None);
        assert_eq!(version("1.2.3-beta..1"), None);
        let order = ["0.6.34", "0.7.0-alpha", "0.7.0-beta.1", "0.7.0-beta.2", "0.7.0-beta.10", "0.7.0-rc.1", "0.7.0", "0.7.1"];
        for pair in order.windows(2) {
            assert!(version(pair[0]).unwrap() < version(pair[1]).unwrap(), "{} < {}", pair[0], pair[1]);
        }
        let stable = serde_json::json!({ "tag_name": "v0.7.0", "draft": false, "prerelease": false });
        assert_eq!(newer(&stable, "0.7.0-beta.1"), Ok(Some("0.7.0".to_owned())));
        let beta = serde_json::json!({ "tag_name": "v0.7.0-beta.2", "prerelease": true });
        assert_eq!(newer(&beta, "0.6.34"), Ok(None));
        assert_eq!(newer(&serde_json::json!({ "tag_name": "v9.0.0", "draft": true }), "0.6.34"), Ok(None));
    }

    #[test]
    fn measures_without_following_links() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("a"), b"12345").unwrap();
        std::fs::create_dir(folder.path().join("sub")).unwrap();
        std::fs::write(folder.path().join("sub/b"), b"123").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/usr", folder.path().join("link")).unwrap();
        let mut budget = 100;
        assert_eq!(measure(&[folder.path().to_path_buf()], &mut budget), (8, 2, true));
        assert_eq!(format_bytes(8), "8 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
    }
}

#[derive(Default)]
pub struct Installation {
    pub command: Option<&'static str>,
    pub duplicate: bool,
}

#[cfg(any(target_os = "linux", test))]
fn package_command(kind: &str) -> Option<&'static str> {
    match kind.trim() {
        "deb" => Some("sudo apt update && sudo apt install reze"),
        "rpm" => Some("sudo dnf upgrade --refresh reze"),
        "pacman" => Some("sudo pacman -Syu"),
        "arch" => Some("yay -Syu reze-bin"),
        "flatpak" => Some("flatpak update dev.agichaos.Reze"),
        _ => None,
    }
}

/// The `install-kind` file packaged installs carry beside the app.
fn install_marker(exe: &std::path::Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let root = dir.parent().filter(|root| dir.ends_with("bin") && root.join("VERSION").is_file()).unwrap_or(dir);
    Some(root.join("install-kind"))
}

/// The desktop application id, as GTK's `application_id`: packaged installs
/// use the one their desktop entry names; development and preview builds
/// keep their own, so both can run side by side.
pub fn application_id() -> &'static str {
    let exe = std::env::current_exe().unwrap_or_default();
    id_for(install_marker(&exe).is_some_and(|marker| marker.is_file()))
}

fn id_for(packaged: bool) -> &'static str {
    if packaged {
        "dev.agichaos.Reze"
    } else {
        "dev.agichaos.RezePreview"
    }
}

#[test]
fn packaged_copies_take_the_desktop_entry_id() {
    assert_eq!(id_for(true), "dev.agichaos.Reze");
    assert_eq!(id_for(false), "dev.agichaos.RezePreview");
}

/// The AppImage this process runs from, when it is one.
#[cfg(target_os = "linux")]
pub fn appimage() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let image = PathBuf::from(std::env::var_os("APPIMAGE")?);
    let dir = std::env::var_os("APPDIR").filter(|dir| !dir.is_empty())?;
    (exe.starts_with(PathBuf::from(dir)) && image.is_file()).then_some(image)
}

#[cfg(not(target_os = "linux"))]
pub fn installation() -> Installation {
    Installation::default()
}

#[cfg(target_os = "linux")]
pub fn installation() -> Installation {
    let exe = std::env::current_exe().unwrap_or_default();
    let image = appimage().is_some();
    let marker = install_marker(&exe).and_then(|marker| std::fs::read_to_string(marker).ok());
    let command = if image {
        None
    } else if std::env::var_os("FLATPAK_ID").is_some() {
        package_command("flatpak")
    } else {
        marker.as_deref().and_then(package_command)
    };
    let system = ["/usr/lib/reze/install-kind", "/usr/lib/super-md/install-kind",
        "/usr/share/applications/dev.agichaos.Reze.desktop", "/usr/share/applications/dev.supermd.SuperMD.desktop"]
        .iter().any(|path| std::path::Path::new(path).is_file());
    let duplicate = system && std::env::var_os("HOME").map(PathBuf::from).is_some_and(|home| {
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
            .filter(|path| path.is_absolute()).unwrap_or_else(|| home.join(".local/share"));
        home.join(".local/lib/reze/Reze.AppImage").is_file()
            || home.join(".local/lib/super-md/Super-MD.AppImage").is_file()
            || data.join("applications/dev.agichaos.Reze.desktop").is_file()
            || data.join("applications/dev.supermd.SuperMD.desktop").is_file()
    });
    Installation { command, duplicate }
}

#[test]
fn update_commands_only_for_package_managed_copies() {
    assert_eq!(package_command("deb\n"), Some("sudo apt update && sudo apt install reze"));
    assert_eq!(package_command("flatpak"), Some("flatpak update dev.agichaos.Reze"));
    assert_eq!(package_command("AppImage"), None);
    assert_eq!(package_command("unknown"), None);
}
