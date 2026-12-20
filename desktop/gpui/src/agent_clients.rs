//! The AI agents Reze sets up, as GTK's and AppKit's `agent_clients.rs`:
//! the `reze` command agents run, the configuration to paste (local stdio
//! or the cloud tunnel's endpoint), one-click native Add, and
//! the portable skill as a .zip. Blocking calls run off the UI thread.
#![allow(dead_code)]

use std::fs;

include!("../../agent_clients_common.rs");

fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn env_path(key: &str, fallback: PathBuf) -> PathBuf {
    let Some(value) = std::env::var_os(key).filter(|v| !v.is_empty()) else {
        return fallback;
    };
    let path = PathBuf::from(value);
    path.strip_prefix("~")
        .map(|rest| home().join(rest))
        .unwrap_or(path)
}

/// The private folder the live bridge advertises its sessions in (the same
/// on every platform, as `agent_integrations.py`).
pub fn sessions_dir() -> PathBuf {
    #[cfg(windows)]
    if std::env::var_os("XDG_DATA_HOME").is_none() {
        let local = env_path("LOCALAPPDATA", home().join("AppData/Local"));
        return local.join("Reze/agent-sessions");
    }
    env_path("XDG_DATA_HOME", home().join(".local/share"))
        .join("SuperMD/super-md/qt-studio/agent-sessions")
}

/// AppImage mounts disappear on exit. Store the persistent executable path.
pub fn launcher_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if let (Some(image), Some(dir)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) {
        let image = PathBuf::from(image);
        let dir = PathBuf::from(dir);
        if dir.is_absolute() && exe.starts_with(dir) && image.is_absolute() && image.is_file() {
            return Some(image);
        }
    }
    Some(exe)
}

pub fn launcher_found() -> Option<String> {
    launcher_path().map(|exe| exe.display().to_string())
}

pub fn config_text(client: Client) -> Option<String> {
    let exe = launcher_path()?;
    let path = exe.to_str()?;
    Some(match client {
        Client::ClaudeCode => format!(
            "claude mcp add --scope user super-md -- {} --live-mcp",
            shell_quote(path)
        ),
        Client::Codex => format!(
            "[mcp_servers.super-md]\ncommand = {}\nargs = [\"--live-mcp\"]\n",
            toml_string(path)
        ),
        _ => pretty(json!({"mcpServers":{"super-md":{"command":path,"args":["--live-mcp"]}}})),
    })
}

fn config_path(client: Client) -> PathBuf {
    let home = home();
    let gemini = env_path("GEMINI_CLI_HOME", home.clone()).join(".gemini");
    let claude = if cfg!(windows) {
        env_path("APPDATA", home.join("AppData/Roaming")).join("Claude/claude_desktop_config.json")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Claude/claude_desktop_config.json")
    } else {
        env_path("XDG_CONFIG_HOME", home.join(".config")).join("Claude/claude_desktop_config.json")
    };
    match client {
        Client::ClaudeCode => env_path("CLAUDE_CONFIG_DIR", home.clone()).join(".claude.json"),
        Client::ClaudeDesktop => claude,
        Client::Codex => env_path("CODEX_HOME", home.join(".codex")).join("config.toml"),
        Client::Antigravity => gemini.join("antigravity/mcp_config.json"),
        Client::Gemini => gemini.join("settings.json"),
        Client::Cursor => env_path("CURSOR_HOME", home.join(".cursor")).join("mcp.json"),
    }
}

pub fn config_path_hint(client: Client) -> String {
    let path = config_path(client);
    path.strip_prefix(home())
        .map(|rest| Path::new("~").join(rest))
        .unwrap_or(path)
        .display()
        .to_string()
}

pub fn export_skill(to: &Path) -> Result<(), String> {
    write_skill_zip(to).map_err(|error| {
        crate::i18n::trf(
            "Could not export the skill: {error}",
            &[("error", &error.to_string())],
        )
    })
}

/// Parse before writing. Never replace an existing integration, including
/// one installed by another edition of Reze.
fn insert_server(client: Client, old: &str, exe: &str) -> Result<Option<String>, &'static str> {
    if client == Client::Codex {
        let mut doc = old
            .parse::<toml_edit::DocumentMut>()
            .map_err(|_| "Invalid TOML")?;
        if !doc.contains_key("mcp_servers") {
            doc["mcp_servers"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let servers = doc["mcp_servers"]
            .as_table_like_mut()
            .ok_or("Invalid mcp_servers table")?;
        if servers.contains_key("super-md") {
            return Ok(None);
        }
        let mut table = toml_edit::Table::new();
        table["command"] = toml_edit::value(exe);
        let mut args = toml_edit::Array::new();
        args.push("--live-mcp");
        table["args"] = toml_edit::value(args);
        servers.insert("super-md", toml_edit::Item::Table(table));
        return Ok(Some(doc.to_string()));
    }
    let mut doc: serde_json::Value = if old.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(old).map_err(|_| "Invalid JSON")?
    };
    let servers = doc
        .as_object_mut()
        .ok_or("Expected a JSON object")?
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("Invalid mcpServers")?;
    if servers.contains_key("super-md") {
        return Ok(None);
    }
    servers.insert(
        "super-md".into(),
        json!({"command":exe,"args":["--live-mcp"]}),
    );
    Ok(Some(pretty(doc) + "\n"))
}

pub fn installed(client: Client) -> bool {
    fs::read_to_string(config_path(client))
        .is_ok_and(|text| matches!(insert_server(client, &text, ""), Ok(None)))
}

fn install_config(path: &Path, client: Client, exe: &str) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Invalid settings path"))?;
    anyhow::ensure!(
        path.is_absolute() && !path.is_symlink(),
        "Choose Copy for a linked or relative configuration"
    );
    fs::create_dir_all(parent)?;
    let old = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let Some(next) =
        insert_server(client, old.as_deref().unwrap_or(""), exe).map_err(anyhow::Error::msg)?
    else {
        anyhow::bail!("An entry for super-md already exists. It was left unchanged.");
    };
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(next.as_bytes())?;
    file.as_file().sync_all()?;
    if let Some(old) = old {
        anyhow::ensure!(
            fs::read_to_string(path)? == old,
            "Configuration changed. Please try again."
        );
        file.persist(path)?;
    } else {
        file.persist_noclobber(path)?;
    }
    Ok(())
}

fn install_skill(client: Client, parent: &Path) -> anyhow::Result<()> {
    if client == Client::ClaudeDesktop {
        return Ok(());
    }
    let root = if client == Client::ClaudeCode {
        env_path("CLAUDE_CONFIG_DIR", home().join(".claude"))
    } else {
        parent.to_owned()
    };
    let folder = root.join("skills");
    let destination = folder.join("super-md");
    if destination.try_exists()? {
        return Ok(());
    }
    fs::create_dir_all(&folder)?;
    let temp = tempfile::tempdir_in(&folder)?;
    for &(name, bytes) in skill::SKILL_FILES {
        let to = temp.path().join(name);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(to, bytes)?;
    }
    fs::rename(temp.path(), destination)?;
    Ok(())
}

pub fn add(client: Client) -> Result<String, String> {
    let exe = launcher_path().ok_or("Reze executable unavailable")?;
    let path = config_path(client);
    install_config(
        &path,
        client,
        exe.to_str().ok_or("Invalid executable path")?,
    )
    .map_err(|err| err.to_string())?;
    if let Some(parent) = path.parent() {
        if let Err(err) = install_skill(client, parent) {
            return Ok(format!(
                "Connected {}. The skill could not be installed: {err}",
                client.name()
            ));
        }
    }
    Ok(format!(
        "Connected {}. Restart the client to load Reze.",
        client.name()
    ))
}

#[test]
fn installing_local_mcp_preserves_other_entries_and_refuses_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    for (client, name, original) in [
        (
            Client::Codex,
            "config.toml",
            "# keep\n[mcp_servers.other]\ncommand = 'other'\n",
        ),
        (
            Client::Cursor,
            "mcp.json",
            r#"{"mcpServers":{"other":{"command":"other"}}}"#,
        ),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, original).unwrap();
        install_config(&path, client, "/Reze Test/Reze").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("other") && text.contains("--live-mcp"));
        assert!(install_config(&path, client, "replacement").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        fs::write(&path, "[").unwrap();
        assert!(install_config(&path, client, "new").is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "[");
    }
}
