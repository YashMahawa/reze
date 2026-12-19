//! The AI agents Reze sets up, as GTK's and AppKit's `agent_clients.rs`:
//! the `reze` command agents run, the configuration to paste (local stdio
//! or the cloud tunnel's endpoint), one-click Add through `reze agent`, and
//! the portable skill as a .zip. Blocking calls run off the UI thread.
#![allow(dead_code)]

use std::process::Command;

include!("../../agent_clients_common.rs");
use reze_services::agent_setup::{add_args, read_add_reply};
#[cfg(unix)]
use reze_services::cloud_mcp::trusted_program;

/// The agent and tunnel secrets the app may have inherited: `reze agent`
/// takes its tokens from files, never from us.
const SECRET_ENV: [&str; 3] = ["SUPERMD_MCP_TOKEN", "REZE_MCP_TOKEN", "TUNNEL_TOKEN"];

fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn env_path(key: &str, fallback: PathBuf) -> PathBuf {
    let Some(value) = std::env::var_os(key).filter(|v| !v.is_empty()) else { return fallback };
    let path = PathBuf::from(value);
    path.strip_prefix("~").map(|rest| home().join(rest)).unwrap_or(path)
}

/// The private folder the live bridge advertises its sessions in (the same
/// on every platform, as `agent_integrations.py`).
pub fn sessions_dir() -> PathBuf {
    #[cfg(windows)]
    if std::env::var_os("XDG_DATA_HOME").is_none() {
        let local = env_path("LOCALAPPDATA", home().join("AppData/Local"));
        return local.join("Reze/agent-sessions");
    }
    env_path("XDG_DATA_HOME", home().join(".local/share")).join("SuperMD/super-md/qt-studio/agent-sessions")
}

/// A Reze command's file name: `reze`, `super-md` or a Reze AppImage.
fn launcher_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "reze" | "super-md") || name.ends_with(".appimage") && ["reze", "super-md", "supermd"].iter().any(|stem| name.starts_with(stem))
}

/// The `reze` command for this install: the bundled launcher on macOS; on
/// Linux the AppImage, the packaged launcher or a trusted one on PATH.
/// Never this app's own binary (a development copy is itself `reze`).
#[cfg(unix)]
pub fn launcher_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if cfg!(target_os = "macos") {
        let bundled = exe.parent()?.parent()?.join("Resources/bin/reze");
        if bundled.is_file() {
            return Some(bundled);
        }
    }
    if let (Some(image), Some(dir)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) {
        let image = PathBuf::from(image);
        if exe.starts_with(PathBuf::from(dir)) && image.is_file() {
            return Some(image);
        }
    }
    let own = exe.canonicalize().unwrap_or_else(|_| exe.clone());
    let not_self = |path: &Path| path.canonicalize().map(|path| path != own).unwrap_or(true);
    let folder = exe.parent()?;
    let install = match folder.parent() {
        Some(parent) if folder.file_name().is_some_and(|name| name == "bin") && parent.join("VERSION").is_file() => parent.to_path_buf(),
        _ => folder.to_path_buf(),
    };
    for name in ["reze", "super-md"] {
        let beside = install.join(name);
        if beside.is_file() && not_self(&beside) {
            let system = Path::new("/usr/bin").join(name);
            if beside.starts_with("/usr/lib") && system.exists() {
                return Some(system);
            }
            return Some(beside);
        }
    }
    // A PATH match goes into every agent's config and runs with the
    // person's rights: held to the checks the other apps apply.
    let paths = std::env::var_os("PATH")?;
    ["reze", "super-md"]
        .into_iter()
        .flat_map(|name| std::env::split_paths(&paths).map(move |dir| dir.join(name)))
        .find(|path| path.is_file() && not_self(path) && trusted_program(path, launcher_name))
}

#[cfg(windows)]
pub fn launcher_path() -> Option<PathBuf> {
    let bundled = std::env::current_exe().ok()?.with_file_name("super-md-cli.exe");
    bundled.is_file().then_some(bundled)
}

/// The launcher as shown (with ~), if there is one.
pub fn launcher_found() -> Option<String> {
    let found = launcher_path()?;
    let home = home();
    Some(found.strip_prefix(&home).map(|rest| Path::new("~").join(rest)).unwrap_or(found).display().to_string())
}

fn command(launcher: &Path) -> Command {
    let mut command = Command::new(launcher);
    for name in SECRET_ENV {
        command.env_remove(name);
    }
    command
}

pub fn config_text(client: Client) -> Option<String> {
    Some(local_config(client, &launcher_path()?, &sessions_dir()))
}

/// Where the local configuration goes, shown with ~.
pub fn config_path_hint(client: Client) -> String {
    let home = home();
    let gemini = env_path("GEMINI_CLI_HOME", home.clone()).join(".gemini");
    let claude = if cfg!(windows) {
        env_path("APPDATA", home.join("AppData/Roaming")).join("Claude/claude_desktop_config.json")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Claude/claude_desktop_config.json")
    } else {
        env_path("XDG_CONFIG_HOME", home.join(".config")).join("Claude/claude_desktop_config.json")
    };
    let path = match client {
        Client::ClaudeCode => return crate::i18n::tr("Run the copied command in a terminal").to_owned(),
        Client::ClaudeDesktop => claude,
        Client::Codex => env_path("CODEX_HOME", home.join(".codex")).join("config.toml"),
        Client::Antigravity => gemini.join("antigravity/mcp_config.json"),
        Client::Gemini => gemini.join("settings.json"),
        Client::Cursor => env_path("CURSOR_HOME", home.join(".cursor")).join("mcp.json"),
    };
    path.strip_prefix(&home).map(|rest| Path::new("~").join(rest)).unwrap_or(path).display().to_string()
}

/// Add Reze to `client`'s configuration (and its skill) through `reze
/// agent`; Ok carries the message to show. Run off the main thread.
pub fn add(client: Client) -> Result<String, String> {
    let Some(launcher) = launcher_path() else {
        return Err(crate::i18n::tr("Not found. Install Reze with the one-line installer or a package to get the reze command.").to_owned());
    };
    let output = command(&launcher).arg("agent").args(add_args(client.key())).arg("--launcher").arg(&launcher).output().ok();
    read_add_reply(output.as_ref().map(|out| out.stdout.as_slice())).message(client.name(), &|text| crate::i18n::tr_dynamic(text))
}

/// Whether the MCP runtime is installed: ready, missing or no-python.
pub fn runtime_status() -> &'static str {
    let Some(launcher) = launcher_path() else { return "missing" };
    let output = command(&launcher).args(["agent", "runtime-status"]).output();
    match output.as_ref().ok().and_then(|out| std::str::from_utf8(&out.stdout).ok()).map(str::trim) {
        Some("ready") => "ready",
        Some("no-python") => "no-python",
        _ => "missing",
    }
}

pub fn export_skill(to: &Path) -> Result<(), String> {
    write_skill_zip(to).map_err(|error| crate::i18n::trf("Could not export the skill: {error}", &[("error", &error.to_string())]))
}
