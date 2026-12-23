//! Reze puts itself in the system's app launcher, without being asked:
//!
//! * Linux AppImage: a menu entry, icons and the `.reze` file type under
//!   `~/.local/share`, rewritten when the file moves or updates. The same
//!   files, stamp and rules as the 0.8 packages' `reze desktop-integration`,
//!   so there is never a second entry.
//! * macOS: a copy opened from the disk image or Downloads is put in
//!   Applications.
//! * Windows: a copy the setup program didn't install gets a Start menu
//!   shortcut (the setup program makes its own).
//!
//! `SUPERMD_NO_DESKTOP_INTEGRATION` turns all of it off.

/// At startup, off the UI thread.
pub fn integrate() {
    if std::env::var_os("SUPERMD_NO_DESKTOP_INTEGRATION").is_some_and(|value| !value.is_empty()) {
        return;
    }
    let outcome: Result<(), String> = {
        #[cfg(target_os = "linux")]
        {
            linux::run(linux::Mode::IfNeeded, None)
        }
        #[cfg(target_os = "macos")]
        {
            mac::install_in_applications()
        }
        #[cfg(windows)]
        {
            windows::start_menu()
        }
    };
    if let Err(error) = outcome {
        log::warn!("could not add Reze to the app launcher: {error}");
    }
}

/// `reze desktop-integration [--exec CMD] [--if-needed | --remove]`, which
/// the 0.8 updater and `install.sh` run. Returns the exit code.
pub fn command(args: &[String]) -> i32 {
    #[cfg(target_os = "linux")]
    {
        let (mut mode, mut exec) = (linux::Mode::Install, None);
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--if-needed" => mode = linux::Mode::IfNeeded,
                "--remove" => mode = linux::Mode::Remove,
                "--exec" => exec = args.next().cloned(),
                _ => {
                    eprintln!("usage: reze desktop-integration [--exec CMD] [--if-needed | --remove]");
                    return 2;
                }
            }
        }
        if mode == linux::Mode::IfNeeded && std::env::var_os("SUPERMD_NO_DESKTOP_INTEGRATION").is_some_and(|value| !value.is_empty()) {
            return 0;
        }
        if let Err(error) = linux::run(mode, exec) {
            eprintln!("reze: {error}");
            return 1;
        }
    }
    let _ = args;
    0
}

/// `reze remove-user-install`: move a per-user install (AppImage, command,
/// menu entry and icons in `~/.local`) aside, so the system package is the
/// one that runs. Returns the exit code.
pub fn remove_user_install() -> i32 {
    #[cfg(target_os = "linux")]
    {
        match linux::remove_user_install() {
            Ok(Some(backup)) => println!("Moved the user install of Reze to {}.", backup.display()),
            Ok(None) => println!("There is no user install of Reze in ~/.local."),
            Err(error) => {
                eprintln!("reze: {error}");
                return 1;
            }
        }
        0
    }
    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("reze: remove-user-install is for the Linux packages.");
        1
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    const APP_ID: &str = "dev.agichaos.Reze";
    const OLD_APP_ID: &str = "dev.supermd.SuperMD";
    const ENTRY: &str = include_str!("../../../packaging/linux/files/dev.agichaos.Reze.desktop");
    const OLD_ENTRY: &str = include_str!("../../../packaging/linux/files/dev.supermd.SuperMD.desktop");
    const MIME: &str = include_str!("../../../packaging/linux/files/dev.agichaos.Reze.xml");
    const ICON: &[u8] = include_bytes!("../../brand/icon-source.png");
    const TYPES: [&str; 3] = ["application/vnd.reze", "application/vnd.supermd.smd", "application/vnd.supermd.fmd"];

    /// Where the per-user install was moved to, `None` when there is none.
    /// Every file keeps its place under the home folder.
    pub fn remove_user_install() -> std::io::Result<Option<PathBuf>> {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_absolute())
            .ok_or_else(|| std::io::Error::other("no home folder"))?;
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        let mut files: Vec<PathBuf> = [".local/bin/reze", ".local/bin/super-md", ".local/lib/reze/Reze.AppImage",
            ".local/lib/reze/Reze.AppImage.previous", ".local/lib/super-md/Super-MD.AppImage",
            ".local/lib/super-md/Super-MD.AppImage.previous"]
            .iter().map(|path| home.join(path)).collect();
        for id in [APP_ID, OLD_APP_ID] {
            files.push(data.join(format!("applications/{id}.desktop")));
            files.push(data.join(format!("mime/packages/{id}.xml")));
        }
        for size in fs::read_dir(data.join("icons/hicolor")).into_iter().flatten().flatten() {
            for icon in fs::read_dir(size.path().join("apps")).into_iter().flatten().flatten() {
                let name = icon.file_name().to_string_lossy().into_owned();
                let ours = [APP_ID, OLD_APP_ID].iter().any(|id| name.starts_with(&format!("{id}.")))
                    || name == format!("{APP_ID}-symbolic.svg");
                if ours {
                    files.push(icon.path());
                }
            }
        }
        let backup = data.join(format!("reze/old-user-install-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        let mut moved = false;
        for file in files {
            if file.symlink_metadata().is_err() {
                continue;
            }
            let to = backup.join(file.strip_prefix(&home).unwrap_or_else(|_| file.strip_prefix("/").unwrap_or(&file)));
            fs::create_dir_all(to.parent().expect("inside the backup"))?;
            fs::rename(&file, &to)?;
            moved = true;
        }
        let _ = fs::remove_file(data.join("reze/desktop-integration"));
        let _ = fs::remove_dir(home.join(".local/lib/reze"));
        let _ = fs::remove_dir(home.join(".local/lib/super-md"));
        if !moved {
            return Ok(None);
        }
        refresh(&Places { config: data.clone(), data, system: Vec::new(), tools: true });
        Ok(Some(backup))
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Mode {
        Install,
        IfNeeded,
        Remove,
    }

    /// Where things go, so tests use folders of their own.
    pub struct Places {
        pub data: PathBuf,
        pub config: PathBuf,
        /// A package's menu entry here means the package integrates Reze.
        pub system: Vec<PathBuf>,
        /// Ask `xdg-mime` and refresh the desktop's caches.
        pub tools: bool,
    }

    pub fn run(mode: Mode, exec: Option<String>) -> Result<(), String> {
        // Only a running AppImage integrates itself: packages are integrated
        // by their package, and development builds stay out of the menu.
        let Some(image) = crate::app_pages::appimage() else { return Ok(()) };
        let source = image.canonicalize().unwrap_or(image);
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|home| home.is_absolute()).ok_or("no home folder")?;
        let base = |name: &str, fallback: &str| {
            std::env::var_os(name).map(PathBuf::from).filter(|dir| dir.is_absolute()).unwrap_or_else(|| home.join(fallback))
        };
        let places = Places {
            data: base("XDG_DATA_HOME", ".local/share"),
            config: base("XDG_CONFIG_HOME", ".config"),
            system: ["/usr/share/applications", "/usr/local/share/applications"].map(PathBuf::from).to_vec(),
            tools: true,
        };
        integrate(&places, &source, env!("CARGO_PKG_VERSION"), mode, exec).map_err(|error| error.to_string())
    }

    pub fn integrate(places: &Places, source: &Path, version: &str, mode: Mode, exec: Option<String>) -> std::io::Result<()> {
        let data = &places.data;
        let state = data.join("reze");
        let stamp = state.join("desktop-integration");
        let claimed = state.join("desktop-claimed");
        let entry = data.join(format!("applications/{APP_ID}.desktop"));
        let old_entry = data.join(format!("applications/{OLD_APP_ID}.desktop"));
        let mime = data.join(format!("mime/packages/{APP_ID}.xml"));
        let icon = |size: u32| data.join(format!("icons/hicolor/{size}x{size}/apps/{APP_ID}.png"));
        let ours = |path: &Path| fs::read_to_string(path).is_ok_and(|text| text.lines().any(|line| line.starts_with("X-SuperMD-Source=")));

        if mode == Mode::Remove {
            let _ = fs::remove_file(&entry);
            let _ = fs::remove_file(&mime);
            if ours(&old_entry) {
                let _ = fs::remove_file(&old_entry);
            }
            if let Ok(folders) = fs::read_dir(data.join("icons/hicolor")) {
                for folder in folders.flatten() {
                    for name in [format!("{APP_ID}.png"), format!("{APP_ID}.svg"), format!("{APP_ID}-symbolic.svg")] {
                        let _ = fs::remove_file(folder.path().join("apps").join(name));
                    }
                }
            }
            let list = places.config.join("mimeapps.list");
            if let (Ok(types), Ok(text)) = (fs::read_to_string(&claimed), fs::read_to_string(&list)) {
                let lines: Vec<String> = types.lines().flat_map(|kind| [format!("{kind}={APP_ID}.desktop"), format!("{kind}={APP_ID}.desktop;")]).collect();
                let kept: String = text.lines().filter(|line| !lines.iter().any(|claim| claim == line)).map(|line| format!("{line}\n")).collect();
                write(&list, kept.as_bytes())?;
            }
            let _ = fs::remove_file(&stamp);
            let _ = fs::remove_file(&claimed);
            refresh(places);
            return Ok(());
        }

        let source_text = source.display().to_string();
        if source_text.contains(['\n', '\r']) {
            return Ok(());
        }
        let want = format!("{source_text} {version}\n");
        let mut command = exec.unwrap_or_else(|| source_text.clone());
        let marker = format!("X-SuperMD-Source={source_text}");
        if mode == Mode::IfNeeded {
            if places.system.iter().any(|folder| folder.join(format!("{APP_ID}.desktop")).is_file()) {
                return Ok(());
            }
            if entry.is_file() && fs::read_to_string(&stamp).is_ok_and(|have| have == want) {
                return Ok(());
            }
            // Keep the command the installer chose for this same copy (its
            // wrapper in ~/.local/bin starts the AppImage without FUSE too).
            if let Ok(text) = fs::read_to_string(&entry) {
                if text.lines().any(|line| line == marker) {
                    if let Some(kept) = text.lines().find_map(|line| line.strip_prefix("TryExec=")).filter(|kept| !kept.is_empty()) {
                        command = kept.replace("\\\\", "\\");
                    }
                }
            }
        }
        write(&entry, desktop_entry(ENTRY, &command, &source_text).as_bytes())?;
        if ours(&old_entry) {
            write(&old_entry, desktop_entry(OLD_ENTRY, &command, &source_text).as_bytes())?;
        }
        write(&mime, MIME.as_bytes())?;
        let art = image::load_from_memory(ICON).map_err(std::io::Error::other)?;
        for size in [512u32, 256, 128, 64, 48] {
            let mut png = Vec::new();
            art.resize_exact(size, size, image::imageops::FilterType::Lanczos3)
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .map_err(std::io::Error::other)?;
            write(&icon(size), &png)?;
        }
        fs::create_dir_all(&state)?;
        refresh(places);
        // Reze's own types open in Reze unless another app claims them.
        if places.tools {
            for kind in TYPES {
                let current = Command::new("xdg-mime").args(["query", "default", kind]).stderr(Stdio::null()).output();
                let unclaimed = current.is_ok_and(|output| output.stdout.iter().all(u8::is_ascii_whitespace));
                if unclaimed && run_quietly("xdg-mime", &["default", &format!("{APP_ID}.desktop"), kind]) {
                    let mut have = fs::read_to_string(&claimed).unwrap_or_default();
                    if !have.lines().any(|line| line == kind) {
                        have.push_str(&format!("{kind}\n"));
                        write(&claimed, have.as_bytes())?;
                    }
                }
            }
        }
        write(&stamp, want.as_bytes())
    }

    /// An `Exec` argument: plain when safe, else quoted as the desktop entry
    /// specification says (then escaped as any string value).
    fn quote(command: &str) -> String {
        if command.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._/+@=,:-".contains(&byte)) {
            return command.to_owned();
        }
        let mut quoted = String::from("\"");
        for character in command.chars() {
            match character {
                '"' | '`' | '$' => quoted.extend(['\\', '\\', character]),
                '\\' => quoted.push_str("\\\\\\\\"),
                '%' => quoted.push_str("%%"),
                other => quoted.push(other),
            }
        }
        quoted.push('"');
        quoted
    }

    fn desktop_entry(template: &str, command: &str, source: &str) -> String {
        let mut out = String::new();
        for line in template.lines() {
            if line.starts_with("Exec=") {
                out.push_str(&format!("Exec={} %F\n", quote(command)));
            } else if line.starts_with("TryExec=") {
                out.push_str(&format!("TryExec={}\n", command.replace('\\', "\\\\")));
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        out.push_str(&format!("X-SuperMD-Source={source}\n"));
        out
    }

    /// Through a temporary file and a rename: a link at `path` is replaced,
    /// never written through.
    fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let folder = path.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
        fs::create_dir_all(folder)?;
        let mut file = tempfile::Builder::new().prefix(".reze-new-").tempfile_in(folder)?;
        std::io::Write::write_all(&mut file, bytes)?;
        use std::os::unix::fs::PermissionsExt;
        file.as_file().set_permissions(fs::Permissions::from_mode(0o644))?;
        file.persist(path)?;
        Ok(())
    }

    fn run_quietly(program: &str, args: &[&str]) -> bool {
        Command::new(program).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|status| status.success())
    }

    fn refresh(places: &Places) {
        if !places.tools {
            return;
        }
        let path = |name: &str| places.data.join(name).display().to_string();
        run_quietly("update-mime-database", &[&path("mime")]);
        run_quietly("update-desktop-database", &["-q", &path("applications")]);
        if places.data.join("icons/hicolor/index.theme").is_file() {
            run_quietly("gtk-update-icon-cache", &["-q", "-t", &path("icons/hicolor")]);
        }
        // Launchers reread the theme when its folder's time changes.
        if let Ok(folder) = fs::File::open(places.data.join("icons/hicolor")) {
            let _ = folder.set_modified(std::time::SystemTime::now());
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn places(root: &Path) -> Places {
            Places { data: root.join("data"), config: root.join("config"), system: vec![root.join("system")], tools: false }
        }

        #[test]
        fn one_entry_that_follows_the_file_and_the_version() {
            let root = tempfile::tempdir().unwrap();
            let places = places(root.path());
            let entry = places.data.join("applications/dev.agichaos.Reze.desktop");
            let read = || fs::read_to_string(&entry).unwrap();
            let first = root.path().join("Reze 1.AppImage");
            integrate(&places, &first, "0.9.0", Mode::IfNeeded, None).unwrap();
            assert!(read().contains(&format!("Exec=\"{}\" %F\n", first.display())));
            assert!(read().contains(&format!("TryExec={}\n", first.display())));
            assert!(places.data.join("icons/hicolor/512x512/apps/dev.agichaos.Reze.png").is_file());
            // Unchanged: left alone.
            fs::write(&entry, "kept").unwrap();
            integrate(&places, &first, "0.9.0", Mode::IfNeeded, None).unwrap();
            assert_eq!(read(), "kept");
            // Updated, then moved: rewritten in place.
            integrate(&places, &first, "0.9.1", Mode::IfNeeded, None).unwrap();
            assert!(read().contains("StartupWMClass=dev.agichaos.Reze"));
            let moved = root.path().join("apps/Reze.AppImage");
            integrate(&places, &moved, "0.9.1", Mode::IfNeeded, None).unwrap();
            assert!(read().contains(&format!("Exec={} %F\n", moved.display())));
            assert_eq!(fs::read_dir(places.data.join("applications")).unwrap().count(), 1);
            integrate(&places, &moved, "0.9.1", Mode::Remove, None).unwrap();
            assert!(!entry.exists());
        }

        #[test]
        fn takes_over_the_0_8_entry_and_keeps_the_installers_command() {
            let root = tempfile::tempdir().unwrap();
            let places = places(root.path());
            let entry = places.data.join("applications/dev.agichaos.Reze.desktop");
            let image = Path::new("/home/a/.local/lib/reze/Reze.AppImage");
            integrate(&places, image, "0.8.0-beta.3", Mode::Install, Some("/home/a/.local/bin/reze".into())).unwrap();
            integrate(&places, image, "0.9.0-beta.1", Mode::IfNeeded, None).unwrap();
            let text = fs::read_to_string(&entry).unwrap();
            assert!(text.contains("Exec=/home/a/.local/bin/reze %F\n"), "{text}");
            assert_eq!(text.matches("X-SuperMD-Source=").count(), 1);
        }

        #[test]
        fn a_package_keeps_the_menu_to_itself() {
            let root = tempfile::tempdir().unwrap();
            let places = places(root.path());
            fs::create_dir_all(&places.system[0]).unwrap();
            fs::write(places.system[0].join("dev.agichaos.Reze.desktop"), "").unwrap();
            integrate(&places, Path::new("/x/Reze.AppImage"), "0.9.0", Mode::IfNeeded, None).unwrap();
            assert!(!places.data.exists());
        }

        #[test]
        fn odd_names_are_quoted() {
            assert_eq!(quote("/a/b-1.AppImage"), "/a/b-1.AppImage");
            assert_eq!(quote("/a b/$x%.AppImage"), "\"/a b/\\\\$x%%.AppImage\"");
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::{bundle_of, replace_bundle};

#[cfg(target_os = "macos")]
mod mac {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const BUNDLE_ID: &str = "dev.agichaos.reze";

    /// `…/Reze.app` for `…/Reze.app/Contents/MacOS/<binary>`.
    pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
        let macos = exe.parent()?;
        let contents = macos.parent()?;
        let app = contents.parent()?;
        (macos.ends_with("MacOS") && contents.ends_with("Contents") && app.extension().is_some_and(|ext| ext == "app")).then(|| app.to_path_buf())
    }

    fn plist_string(app: &Path, key: &str) -> Option<String> {
        let text = fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
        let after = text.split(&format!("<key>{key}</key>")).nth(1)?;
        Some(after.split("<string>").nth(1)?.split("</string>").next()?.to_owned())
    }

    /// Put the app at `new` where `target` is, keeping the old one beside it
    /// until the next replacement.
    pub fn replace_bundle(new: &Path, target: &Path) -> Result<(), String> {
        if plist_string(new, "CFBundleIdentifier").as_deref() != Some(BUNDLE_ID) {
            return Err("The download is not Reze".into());
        }
        let folder = target.parent().ok_or("No Applications folder")?;
        let name = target.file_name().ok_or("No app name")?.to_string_lossy();
        let (staged, previous) = (folder.join(format!(".{name}.new")), folder.join(format!(".{name}.previous")));
        let _ = fs::remove_dir_all(&staged);
        let copied = Command::new("/usr/bin/ditto").arg("--noqtn").arg(new).arg(&staged).status().map_err(|error| error.to_string())?;
        if !copied.success() {
            let _ = fs::remove_dir_all(&staged);
            return Err("Reze could not be copied into Applications".into());
        }
        let _ = fs::remove_dir_all(&previous);
        let had = target.exists();
        if had {
            fs::rename(target, &previous).map_err(|error| error.to_string())?;
        }
        if let Err(error) = fs::rename(&staged, target) {
            if had {
                let _ = fs::rename(&previous, target);
            }
            return Err(error.to_string());
        }
        Ok(())
    }

    /// Only a copy that would otherwise be lost with its disk image or the
    /// Downloads folder; anything placed elsewhere was put there on purpose.
    fn transient(app: &Path, home: &Path) -> bool {
        let text = app.to_string_lossy();
        text.starts_with("/Volumes/") || text.contains("/AppTranslocation/") || app.starts_with(home.join("Downloads"))
    }

    pub fn install_in_applications() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let Some(app) = bundle_of(&exe) else { return Ok(()) };
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("no home folder")?;
        if !transient(&app, &home) {
            return Ok(());
        }
        let folders = [PathBuf::from("/Applications"), home.join("Applications")];
        // An installed copy is only ever replaced by a newer Reze.
        for folder in &folders {
            let installed = folder.join("Reze.app");
            if !installed.exists() {
                continue;
            }
            let version = plist_string(&installed, "CFBundleVersion").unwrap_or_default();
            let release = serde_json::json!({ "tag_name": format!("v{}", env!("CARGO_PKG_VERSION")) });
            let older = matches!(crate::app_pages::newer(&release, &version), Ok(Some(_)));
            return if older { replace_bundle(&app, &installed) } else { Ok(()) };
        }
        let folder = folders.iter().find(|folder| fs::create_dir_all(folder).is_ok() && tempfile::tempfile_in(folder).is_ok());
        replace_bundle(&app, &folder.ok_or("Applications can't be written")?.join("Reze.app"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn bundle(folder: &Path, body: &str) -> PathBuf {
            let app = folder.join("Reze.app");
            fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            fs::write(app.join("Contents/Info.plist"), "<key>CFBundleIdentifier</key><string>dev.agichaos.reze</string>").unwrap();
            fs::write(app.join("Contents/MacOS/Reze"), body).unwrap();
            app
        }

        #[test]
        fn a_bundle_replaces_the_installed_one() {
            let root = tempfile::tempdir().unwrap();
            let new = bundle(&root.path().join("disk"), "new");
            let old = bundle(&root.path().join("Applications"), "old");
            replace_bundle(&new, &old).unwrap();
            assert_eq!(fs::read_to_string(old.join("Contents/MacOS/Reze")).unwrap(), "new");
            assert!(root.path().join("Applications/.Reze.app.previous").is_dir());
            assert_eq!(bundle_of(&old.join("Contents/MacOS/Reze")), Some(old.clone()));
            assert!(transient(Path::new("/Volumes/Reze 0.9/Reze.app"), root.path()));
            assert!(!transient(&old, root.path()));
            fs::write(new.join("Contents/Info.plist"), "<key>CFBundleIdentifier</key><string>other</string>").unwrap();
            assert!(replace_bundle(&new, &old).is_err());
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::Command;

    /// Paths go in the environment, so no name can be read as script.
    const SCRIPT: &str = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:REZE_LINK); \
        $s.TargetPath=$env:REZE_APP; $s.WorkingDirectory=Split-Path $env:REZE_APP; $s.IconLocation=$env:REZE_APP+',0'; $s.Save()";

    pub fn start_menu() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        // Development builds stay out; the setup program makes its own.
        let released = !cfg!(debug_assertions) && exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Reze.exe"));
        if !released || exe.parent().is_some_and(|folder| folder.join("unins000.exe").is_file()) {
            return Ok(());
        }
        let roaming = std::env::var_os("APPDATA").map(PathBuf::from).ok_or("no APPDATA")?;
        let link = roaming.join(r"Microsoft\Windows\Start Menu\Programs\Reze.lnk");
        let stamp = crate::theme::config_dir().ok_or("no settings folder")?.join("start-menu");
        let want = exe.display().to_string();
        if link.is_file() && std::fs::read_to_string(&stamp).is_ok_and(|have| have == want) {
            return Ok(());
        }
        let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let status = Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .env("REZE_LINK", &link)
            .env("REZE_APP", &exe)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status()
            .map_err(|error| error.to_string())?;
        if !status.success() {
            return Err("the Start menu shortcut could not be made".into());
        }
        if let Some(folder) = stamp.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        std::fs::write(stamp, want).map_err(|error| error.to_string())
    }
}
