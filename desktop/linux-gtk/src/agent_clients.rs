//! The AI agents Super MD sets up, and what each needs: the `super-md`
//! command to run, the configuration to paste (local stdio or the cloud
//! tunnel's HTTP endpoint), and the portable skill as a .zip.
use gtk::glib;
include!("../../agent_clients_common.rs");

impl Client {
    /// Where the local configuration goes (shown as ~/…). Claude Code's is
    /// a terminal command rather than a file.
    pub(crate) fn config_file(self) -> Option<PathBuf> {
        let home = glib::home_dir();
        match self {
            Client::ClaudeCode => None,
            Client::ClaudeDesktop => Some(glib::user_config_dir().join("Claude/claude_desktop_config.json")),
            Client::Codex => Some(home.join(".codex/config.toml")),
            Client::Antigravity => Some(home.join(".gemini/antigravity/mcp_config.json")),
            Client::Gemini => Some(home.join(".gemini/settings.json")),
            Client::Cursor => Some(home.join(".cursor/mcp.json")),
        }
    }
}

/// The private folder the live bridge advertises its sessions in.
pub(crate) fn sessions_dir() -> PathBuf {
    glib::user_data_dir().join("SuperMD/super-md/qt-studio/agent-sessions")
}

/// The `super-md` command that runs the agent tools for this install: the
/// AppImage itself, the packaged launcher (`/usr/bin/super-md` for system
/// packages), or one on PATH.
pub(crate) fn launcher() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if let (Some(image), Some(dir)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) {
        let image = PathBuf::from(image);
        if exe.starts_with(PathBuf::from(dir)) && image.is_file() {
            return Some(image);
        }
    }
    // The app's own binary is never the launcher: in a preview or development
    // copy it is itself named `reze`, and `reze agent runtime-status` would
    // then start the app, which opened "runtime-status" as a note.
    let own = exe.canonicalize().unwrap_or_else(|_| exe.clone());
    let not_self = |path: &Path| path.canonicalize().map(|path| path != own).unwrap_or(true);
    // `reze`, or `super-md` in a copy from before the rename to Reze.
    for name in ["reze", "super-md"] {
        let Some(beside) = crate::app_dirs::installed(name) else { continue };
        if beside.is_file() && not_self(&beside) {
            let system = Path::new("/usr/bin").join(name);
            if beside.starts_with("/usr/lib") && system.exists() {
                return Some(system);
            }
            return Some(beside);
        }
    }
    // A PATH match goes into every agent's config and is run with the
    // person's rights: held to the checks `agent_integrations.py` applies.
    ["reze", "super-md"]
        .into_iter()
        .filter_map(glib::find_program_in_path)
        .find(|path| not_self(path) && trusted_program(path, launcher_name))
}

/// A launcher for `reze agent …` without the agent and tunnel secrets the
/// app inherited: the tools take their tokens from files, never from us.
pub(crate) fn scrubbed_launcher(flags: gtk::gio::SubprocessFlags) -> gtk::gio::SubprocessLauncher {
    let launcher = gtk::gio::SubprocessLauncher::new(flags);
    for name in crate::python_cell::SECRET_ENV {
        launcher.unsetenv(name);
    }
    launcher
}

/// A Reze command's file name (as `agent_integrations._LAUNCHER_NAME`):
/// `reze`, `super-md` or a Reze AppImage.
pub(crate) fn launcher_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "reze" | "super-md")
        || name.ends_with(".appimage") && ["reze", "super-md", "supermd"].iter().any(|stem| name.starts_with(stem))
}

/// A program Reze may run for the person (the launcher, cloudflared): an
/// absolute path to an executable regular file whose real name passes
/// `named`, that only its owner or root can change, and, when the path is
/// a link, a link of theirs too. A binary planted by another user, a
/// world-writable one or a relative PATH entry is never run.
pub(crate) fn trusted_program(path: &Path, named: impl Fn(&str) -> bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    if !path.is_absolute() {
        return false;
    }
    let Ok(target) = path.canonicalize() else { return false };
    let Ok(info) = std::fs::metadata(&target) else { return false };
    // SAFETY: getuid cannot fail.
    let me = unsafe { libc::getuid() };
    let owned = |uid: u32| uid == 0 || uid == me;
    let mode = info.mode();
    info.is_file()
        && target.file_name().and_then(|name| name.to_str()).is_some_and(named)
        && mode & 0o111 != 0
        && mode & 0o022 == 0
        && owned(info.uid())
        && std::fs::symlink_metadata(path).is_ok_and(|link| !link.file_type().is_symlink() || owned(link.uid()))
}

/// Keep the skill copies Super MD installed into agents (recorded in
/// ~/.config/super-md/agent-integrations.json) in step with this version:
/// runs `super-md agent integrations sync-skills` in the background, which
/// only rewrites copies whose content changed.
pub(crate) fn sync_installed_skills() {
    if !crate::app_dirs::config().join("agent-integrations.json").is_file() {
        return;
    }
    let Some(launcher) = launcher() else { return };
    let spawned = scrubbed_launcher(
        gtk::gio::SubprocessFlags::STDOUT_SILENCE | gtk::gio::SubprocessFlags::STDERR_SILENCE,
    )
    .spawn(&[launcher.as_os_str(), "agent".as_ref(), "integrations".as_ref(), "sync-skills".as_ref()]);
    if let Ok(process) = spawned {
        process.wait_async(gtk::gio::Cancellable::NONE, |_| {});
    }
}

/// What to paste to reach Super MD through the cloud tunnel. `url` is the
/// MCP endpoint (…/mcp) for clients that send the token as a header.
pub(crate) fn remote_config(client: Client, url: &str, token: &str) -> String {
    let bearer = format!("Bearer {token}");
    match client {
        Client::ClaudeCode => format!(
            "claude mcp add --scope user --transport http super-md {} --header {}",
            shell_quote(url),
            shell_quote(&format!("Authorization: {bearer}"))
        ),
        Client::ClaudeDesktop => connector_url(url, token),
        Client::Codex => format!(
            "[mcp_servers.super-md]\nurl = {}\nhttp_headers = {{ Authorization = {} }}\n",
            toml_string(url),
            toml_string(&bearer)
        ),
        Client::Antigravity => pretty(json!({ "mcpServers": { "super-md": {
            "serverUrl": url, "headers": { "Authorization": bearer } } } })),
        Client::Gemini => pretty(json!({ "mcpServers": { "super-md": {
            "httpUrl": url, "headers": { "Authorization": bearer } } } })),
        Client::Cursor => pretty(json!({ "mcpServers": { "super-md": {
            "url": url, "headers": { "Authorization": bearer } } } })),
    }
}

/// The URL-only form for web connectors (Claude, ChatGPT): the token is a
/// secret path segment, so the whole URL is a credential.
pub(crate) fn connector_url(url: &str, token: &str) -> String {
    let base = url.trim_end_matches('/').trim_end_matches("/mcp");
    format!("{base}/s/{token}/mcp")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_trusted_programs_run() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let program = |name: &str, mode: u32| {
            let path = folder.path().join(name);
            std::fs::write(&path, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            path
        };
        let cloudflared = |name: &str| name.starts_with("cloudflared");
        assert!(trusted_program(&program("cloudflared", 0o755), cloudflared));
        assert!(!trusted_program(&program("cloudflared-open", 0o777), cloudflared), "world-writable");
        assert!(!trusted_program(&program("cloudflared-group", 0o775), cloudflared), "group-writable");
        assert!(!trusted_program(&program("cloudflared-plain", 0o644), cloudflared), "not executable");
        assert!(!trusted_program(Path::new("cloudflared"), cloudflared), "relative");
        // A link is judged by what it points at: `cloudflared` -> `evil`.
        let evil = program("evil", 0o755);
        let link = folder.path().join("bin");
        std::fs::create_dir(&link).unwrap();
        std::os::unix::fs::symlink(&evil, link.join("cloudflared")).unwrap();
        assert!(!trusted_program(&link.join("cloudflared"), cloudflared));
        let reze = program("reze", 0o755);
        assert!(trusted_program(&reze, launcher_name));
        assert!(trusted_program(&program("Reze-0.8.0-x86_64.AppImage", 0o755), launcher_name));
        assert!(!trusted_program(&evil, launcher_name));
    }

    #[test]
    fn local_configs_parse_in_each_format() {
        let launcher = Path::new("/home/a b/.local/bin/super-md");
        let sessions = Path::new("/home/a b/.local/share/SuperMD/super-md/qt-studio/agent-sessions");
        for client in CLIENTS {
            let text = local_config(client, launcher, sessions);
            match client {
                Client::ClaudeCode => {
                    assert!(text.starts_with("claude mcp add --scope user super-md -- '/home/a b/.local/bin/super-md' agent mcp"));
                }
                Client::Codex => {
                    assert!(text.contains("[mcp_servers.super-md]"));
                    assert!(text.contains(r#"args = ["agent", "mcp", "--live-sessions-dir", "/home/a b/"#));
                }
                _ => {
                    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
                    assert_eq!(value["mcpServers"]["super-md"]["command"], "/home/a b/.local/bin/super-md");
                    assert_eq!(value["mcpServers"]["super-md"]["args"][3], sessions.display().to_string());
                }
            }
        }
    }

    #[test]
    fn remote_configs_carry_the_token() {
        let url = "https://able-baker.trycloudflare.com/mcp";
        assert_eq!(connector_url(url, "TOK"), "https://able-baker.trycloudflare.com/s/TOK/mcp");
        assert_eq!(remote_config(Client::ClaudeDesktop, url, "TOK"), connector_url(url, "TOK"));
        let cursor: serde_json::Value = serde_json::from_str(&remote_config(Client::Cursor, url, "TOK")).unwrap();
        assert_eq!(cursor["mcpServers"]["super-md"]["headers"]["Authorization"], "Bearer TOK");
        let gemini: serde_json::Value = serde_json::from_str(&remote_config(Client::Gemini, url, "TOK")).unwrap();
        assert_eq!(gemini["mcpServers"]["super-md"]["httpUrl"], url);
        assert!(remote_config(Client::Codex, url, "TOK").contains(r#"http_headers = { Authorization = "Bearer TOK" }"#));
        assert!(remote_config(Client::ClaudeCode, url, "TOK").ends_with("--header 'Authorization: Bearer TOK'"));
    }

    #[test]
    fn skill_zip_has_one_folder_with_the_images() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("super-md-skill.zip");
        write_skill_zip(&path).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let names: Vec<String> = (0..zip.len()).map(|index| zip.by_index(index).unwrap().name().unwrap().to_string()).collect();
        for required in [
            "super-md/SKILL.md",
            "super-md/references/visual-authoring.md",
            "super-md/assets/study-visual-example.png",
            "super-md/assets/study-visual-example.svg",
        ] {
            assert!(names.iter().any(|name| name == required), "{required} missing from {names:?}");
        }
        assert!(names.iter().all(|name| name.starts_with("super-md/") && !name.contains("local-preferences")));
        let mut png = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name("super-md/assets/study-visual-example.png").unwrap(), &mut png).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        // Every bundled example image the skill names is in the package.
        let text: String = skill::SKILL_FILES
            .iter()
            .filter(|(name, _)| name.ends_with(".md"))
            .map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
            .collect();
        for found in regex::Regex::new(r"assets/study-[\w.-]+\.(?:png|svg)").unwrap().find_iter(&text) {
            assert!(names.contains(&format!("super-md/{}", found.as_str())), "{} is referenced but not packaged", found.as_str());
        }
        assert!(!folder.path().join(".super-md-skill.zip.partial").exists());
    }
}
