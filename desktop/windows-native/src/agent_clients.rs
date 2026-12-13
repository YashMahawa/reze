//! Local agent setup, as GTK's and the Mac's: the configurations to paste,
//! Add (through the agent tools' `integrations install`) and the skill .zip.
//! The blocking CLI and ZIP work runs off the window thread.
use crate::i18n::tr;
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

include!("../../agent_clients_common.rs");

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default()
}

fn env_path(key: &str, fallback: PathBuf) -> PathBuf {
    std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or(fallback)
}

/// The command agents start: super-md-cli.exe beside the app.
pub(crate) fn launcher_path() -> Option<PathBuf> {
    crate::platform::services::runtime()
}

/// Shown under the agent's name: the file its configuration goes into, with
/// the home folder shortened to ~ (as GTK and the Mac show it).
pub(crate) fn config_path_hint(client: Client) -> String {
    let home = home();
    let gemini = env_path("GEMINI_CLI_HOME", home.clone()).join(".gemini");
    let path = match client {
        Client::ClaudeCode => return tr("Run the copied command in a terminal").to_owned(),
        Client::ClaudeDesktop => env_path("APPDATA", home.join("AppData").join("Roaming"))
            .join("Claude")
            .join("claude_desktop_config.json"),
        Client::Codex => env_path("CODEX_HOME", home.join(".codex")).join("config.toml"),
        Client::Antigravity => gemini.join("antigravity").join("mcp_config.json"),
        Client::Gemini => gemini.join("settings.json"),
        Client::Cursor => env_path("CURSOR_HOME", home.join(".cursor")).join("mcp.json"),
    };
    match path.strip_prefix(&home) {
        Ok(rest) if !home.as_os_str().is_empty() => format!("~\\{}", rest.display()),
        _ => path.display().to_string(),
    }
}

/// What to paste to run the MCP server locally; None without the agent tools.
pub(crate) fn config_text(client: Client) -> Option<String> {
    Some(local_config(client, &launcher_path()?, &crate::platform::services::sessions_dir()))
}

/// Add Reze to `client`'s configuration (and its skill), as GTK's Add.
pub(crate) fn add(client: Client) -> Result<(), String> {
    let launcher = launcher_path().ok_or_else(|| tr("The shared Reze agent CLI is missing beside this app.").to_owned())?;
    let output = Command::new(&launcher)
        .args(["agent", "integrations", "install", "--client", client.key(), "--launcher"])
        .arg(&launcher)
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let reply: serde_json::Value =
        output.ok().and_then(|out| serde_json::from_slice(&out.stdout).ok()).unwrap_or_default();
    let result = &reply["result"][0];
    if let Some(error) = result["error"].as_str().or_else(|| reply["error"]["message"].as_str()) {
        return Err(tr("Could not add Reze to {agent}: {error}").replace("{agent}", client.name()).replace("{error}", error));
    }
    if reply["ok"] != true || !result.is_object() {
        return Err(tr("The agent tools did not answer.").to_owned());
    }
    if result["mcp"] == "kept-existing" {
        return Err(tr("{agent} already has a different super-md server; it was left as it is.").replace("{agent}", client.name()));
    }
    Ok(())
}

pub(crate) fn export_skill(to: &Path) -> Result<(), String> {
    write_skill_zip(to).map_err(|error| tr("Could not export the skill: {error}").replace("{error}", &error.to_string()))
}
