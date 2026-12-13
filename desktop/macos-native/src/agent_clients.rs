//! Local agent setup. Run the blocking CLI and ZIP operations off the UI thread.
use crate::i18n::tr;
use std::process::Command;

include!("../../agent_clients_common.rs");

fn home() -> PathBuf {
    std::env::home_dir().expect("macOS user home")
}

fn env_path(key: &str, fallback: PathBuf) -> PathBuf {
    let Some(value) = std::env::var_os(key).filter(|v| !v.is_empty()) else { return fallback };
    let path = PathBuf::from(value);
    path.strip_prefix("~").map(|rest| home().join(rest)).unwrap_or(path)
}

/// Keep in step with desktop/agent_integrations.py, including XDG overrides.
pub(crate) fn sessions_dir() -> PathBuf {
    env_path("XDG_DATA_HOME", home().join(".local/share")).join("SuperMD/super-md/qt-studio/agent-sessions")
}

fn launcher() -> PathBuf {
    std::env::current_exe().ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("Resources/bin/reze")))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("reze"))
}

/// The reze command agents will start, if there is one: the bundled
/// launcher, else `reze` on PATH (shortened with ~).
pub fn launcher_found() -> Option<String> {
    let found = launcher_path()?;
    let home = home();
    Some(found.strip_prefix(&home).map(|rest| Path::new("~").join(rest)).unwrap_or(found).display().to_string())
}

pub(crate) fn launcher_path() -> Option<PathBuf> {
    let launcher = launcher();
    if launcher.is_absolute() {
        Some(launcher)
    } else {
        std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|dir| dir.join("reze")).find(|path| path.is_file()))
    }
}

pub fn config_text(client: Client) -> String {
    local_config(client, &launcher(), &sessions_dir())
}

pub fn config_path_hint(client: Client) -> String {
    let home = home();
    let gemini = env_path("GEMINI_CLI_HOME", home.clone()).join(".gemini");
    let path = match client {
        Client::ClaudeCode => return tr("Run the copied command in a terminal"),
        Client::ClaudeDesktop => home.join("Library/Application Support/Claude/claude_desktop_config.json"),
        Client::Codex => env_path("CODEX_HOME", home.join(".codex")).join("config.toml"),
        Client::Antigravity => gemini.join("antigravity/mcp_config.json"),
        Client::Gemini => gemini.join("settings.json"),
        Client::Cursor => env_path("CURSOR_HOME", home.join(".cursor")).join("mcp.json"),
    };
    path.strip_prefix(home).map(|rest| Path::new("~").join(rest)).unwrap_or(path).display().to_string()
}

pub fn add(client: Client) -> Result<(), String> {
    let launcher = launcher();
    let mut command = Command::new(&launcher);
    command.args(["agent", "integrations", "install", "--client", client.key()]);
    if launcher.is_absolute() {
        command.arg("--launcher").arg(&launcher);
    }
    let reply: serde_json::Value = command.output().ok()
        .and_then(|out| serde_json::from_slice(&out.stdout).ok()).unwrap_or_default();
    let result = &reply["result"][0];
    if let Some(error) = result["error"].as_str().or_else(|| reply["error"]["message"].as_str()) {
        return Err(tr("Could not add Reze to {agent}: {error}").replace("{agent}", client.name()).replace("{error}", error));
    }
    if reply["ok"] != true || !result.is_object() {
        return Err(tr("The agent tools did not answer."));
    }
    if result["mcp"] == "kept-existing" {
        return Err(tr("{agent} already has a different super-md server; it was left as it is.").replace("{agent}", client.name()));
    }
    Ok(())
}

pub fn runtime_status() -> &'static str {
    let output = Command::new(launcher()).args(["agent", "runtime-status"]).output();
    match output.as_ref().ok().and_then(|out| std::str::from_utf8(&out.stdout).ok()).map(str::trim) {
        Some("ready") => "ready",
        Some("no-python") => "no-python",
        _ => "missing",
    }
}

pub fn export_skill(to: &Path) -> Result<(), String> {
    write_skill_zip(to).map_err(|error| tr("Could not export the skill: {error}").replace("{error}", &error.to_string()))
}
