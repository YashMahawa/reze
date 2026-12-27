//! The AI agents Reze sets up, as GTK's and AppKit's `agent_clients.rs`:
//! the `reze` command agents run, the configuration to paste (local stdio
//! or the cloud tunnel's endpoint), one-click native Add, and
//! the portable skill as a .zip. Blocking calls run off the UI thread.
#![allow(dead_code)]

use sha2::{Digest, Sha256};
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
        .join("reze/agent-sessions")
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
            "claude mcp add --scope user reze -- {} --live-mcp",
            shell_quote(path)
        ),
        Client::Codex => format!(
            "[mcp_servers.reze]\ncommand = {}\nargs = [\"--live-mcp\"]\n",
            toml_string(path)
        ),
        _ => pretty(json!({"mcpServers":{"reze":{"command":path,"args":["--live-mcp"]}}})),
    })
}

pub(crate) fn config_path(client: Client) -> PathBuf {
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

/// The client's own settings folder, where its skills folder lives.
pub(crate) fn client_home(client: Client) -> PathBuf {
    match client {
        Client::ClaudeCode => env_path("CLAUDE_CONFIG_DIR", home().join(".claude")),
        _ => config_path(client).parent().map(Path::to_path_buf).unwrap_or_default(),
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

/// The server's name in an agent's settings, and the one before the rename.
pub(crate) const SERVER: &str = "reze";
pub(crate) const OLD_SERVER: &str = "super-md";

/// Whether these are arguments Reze writes, so the entry is its own.
pub(crate) fn our_args<'a>(args: impl IntoIterator<Item = &'a str>) -> bool {
    let args: Vec<&str> = args.into_iter().collect();
    args == ["--live-mcp"] || args.starts_with(&["agent", "mcp"])
}

/// The blocks `reze agent integrations` marks as its own in Codex's
/// settings, under either name.
pub(crate) fn managed_blocks() -> regex::Regex {
    regex::Regex::new(r"(?s)# >>> (?:reze|super-md) \(managed by .*?# <<< (?:reze|super-md)\n?").expect("fixed")
}

/// Remove `name` from a TOML server table if Reze wrote it.
pub(crate) fn drop_our_table(doc: &mut toml_edit::DocumentMut, name: &str) -> bool {
    let Some(servers) = doc.get_mut("mcp_servers").and_then(toml_edit::Item::as_table_like_mut) else { return false };
    let ours = servers.get(name)
        .and_then(|server| server.as_table_like()?.get("args")?.as_array())
        .is_some_and(|args| our_args(args.iter().filter_map(toml_edit::Value::as_str)));
    ours && servers.remove(name).is_some()
}

/// Parse before writing. Never replace an existing integration, including
/// one installed by another edition of Reze; one under the old name that
/// Reze wrote is renamed.
fn insert_server(client: Client, old: &str, exe: &str) -> Result<Option<String>, &'static str> {
    if client == Client::Codex {
        let parse = |text: &str| text.parse::<toml_edit::DocumentMut>().map_err(|_| "Invalid TOML");
        let present = parse(old)?.get("mcp_servers").and_then(toml_edit::Item::as_table_like)
            .is_some_and(|servers| servers.contains_key(SERVER));
        if present {
            return Ok(None);
        }
        let mut doc = parse(&managed_blocks().replace_all(old, ""))?;
        drop_our_table(&mut doc, OLD_SERVER);
        if !doc.contains_key("mcp_servers") {
            doc["mcp_servers"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let servers = doc["mcp_servers"]
            .as_table_like_mut()
            .ok_or("Invalid mcp_servers table")?;
        let mut table = toml_edit::Table::new();
        table["command"] = toml_edit::value(exe);
        let mut args = toml_edit::Array::new();
        args.push("--live-mcp");
        table["args"] = toml_edit::value(args);
        servers.insert(SERVER, toml_edit::Item::Table(table));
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
    if servers.contains_key(SERVER) {
        return Ok(None);
    }
    let renamed = servers.get(OLD_SERVER).and_then(|server| server["args"].as_array())
        .is_some_and(|args| our_args(args.iter().filter_map(serde_json::Value::as_str)));
    if renamed {
        servers.shift_remove(OLD_SERVER);
    }
    servers.insert(
        SERVER.into(),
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
        anyhow::bail!("An entry for reze already exists. It was left unchanged.");
    };
    if old.is_some() {
        backup_once(path)?;
    }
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

/// Keep the file as it was before Reze's first edit, under the name
/// `agent_integrations.py` uses.
pub(crate) fn backup_once(path: &Path) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".before-reze");
    let backup = path.with_file_name(name);
    if path.is_file() && !backup.exists() {
        fs::copy(path, backup)?;
    }
    Ok(())
}

/// The skill's folder among an agent's `skills`: `reze`, or the
/// `super-md` one an older Reze installed, updated where it is so that the
/// agent never sees the skill twice.
pub(crate) fn skill_folder(skills: &Path) -> PathBuf {
    let (new, old) = (skills.join("reze"), skills.join("super-md"));
    if !new.exists() && old.join("SKILL.md").is_file() { old } else { new }
}

/// Whether a recorded folder is one Reze names itself.
pub(crate) fn own_skill(folder: &Path) -> bool {
    folder.file_name().is_some_and(|name| name == "reze" || name == "super-md")
}

#[test]
fn an_older_skill_folder_is_updated_in_place() {
    let skills = tempfile::tempdir().unwrap();
    assert_eq!(skill_folder(skills.path()), skills.path().join("reze"));
    fs::create_dir(skills.path().join("super-md")).unwrap();
    fs::write(skills.path().join("super-md/SKILL.md"), "old").unwrap();
    assert_eq!(skill_folder(skills.path()), skills.path().join("super-md"));
    fs::create_dir(skills.path().join("reze")).unwrap();
    assert_eq!(skill_folder(skills.path()), skills.path().join("reze"));
    assert!(own_skill(Path::new("/x/skills/super-md")) && !own_skill(Path::new("/x/skills")));
}

/// Install the skill for `client`; the folder when one was made. A folder
/// already there is left alone.
fn install_skill(client: Client, parent: &Path) -> anyhow::Result<Option<PathBuf>> {
    if client == Client::ClaudeDesktop {
        return Ok(None);
    }
    let root = if client == Client::ClaudeCode {
        env_path("CLAUDE_CONFIG_DIR", home().join(".claude"))
    } else {
        parent.to_owned()
    };
    let destination = skill_folder(&root.join("skills"));
    if destination.try_exists()? {
        return Ok(None);
    }
    replace_skill(&destination)?;
    Ok(Some(destination))
}

/// Whether `client` has the skill; Claude Desktop takes none from a folder.
pub fn skill_added(client: Client) -> bool {
    client == Client::ClaudeDesktop || skill_folder(&client_home(client).join("skills")).join("SKILL.md").is_file()
}

/// Add only the skill, for an app already connected.
pub fn add_skill(client: Client) -> Result<(), String> {
    let parent = config_path(client).parent().map(Path::to_path_buf).unwrap_or_default();
    install_skill(client, &parent).map(drop).map_err(|error| error.to_string())
}

const PREFERENCES: &str = "references/local-preferences.md";

/// Put the bundled skill at `destination`, whole or not at all, keeping the
/// person's local preferences. Links are never followed.
pub(crate) fn replace_skill(destination: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(!destination.is_symlink(), "The skill folder is a link; left alone");
    let folder = destination
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Invalid skill folder"))?;
    fs::create_dir_all(folder)?;
    let stage = tempfile::tempdir_in(folder)?;
    for &(name, bytes) in skill::SKILL_FILES {
        let to = stage.path().join(name);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(to, bytes)?;
    }
    let preferences = destination.join(PREFERENCES);
    let linked = preferences.parent().is_some_and(Path::is_symlink) || preferences.is_symlink();
    if !linked && preferences.is_file() {
        let to = stage.path().join(PREFERENCES);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&preferences, to)?;
    }
    if destination.exists() {
        // The old copy moves aside inside a folder removed on drop.
        let aside = tempfile::tempdir_in(folder)?;
        let old = aside.path().join("old");
        fs::rename(destination, &old)?;
        if let Err(error) = fs::rename(stage.path(), destination) {
            fs::rename(&old, destination)?;
            return Err(error.into());
        }
    } else {
        fs::rename(stage.path(), destination)?;
    }
    Ok(())
}

/// The bundled skill's hash, as `agent_integrations.py`'s `skill_hash`.
pub(crate) fn skill_hash() -> String {
    let mut digest = Sha256::new();
    for &(name, bytes) in skill::SKILL_FILES {
        digest.update(name.as_bytes());
        digest.update([0u8]);
        digest.update(bytes);
        digest.update([0u8]);
    }
    format!("{:x}", digest.finalize())
}

/// Where installed skills are noted (shared with GTK and the `reze agent
/// integrations` commands).
pub(crate) fn record_path() -> PathBuf {
    env_path("XDG_CONFIG_HOME", home().join(".config")).join("reze/agent-integrations.json")
}

/// The record, an empty one when there is none, `None` when it can't be
/// read (and so must not be written over).
pub(crate) fn read_record(path: &Path) -> Option<serde_json::Value> {
    let record = match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<serde_json::Value>(&text).ok()?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            json!({"version": 1, "clients": {}})
        }
        Err(_) => return None,
    };
    record["clients"].is_object().then_some(record)
}

pub(crate) fn write_record(path: &Path, record: serde_json::Value) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Invalid record path"))?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all((pretty(record) + "\n").as_bytes())?;
    file.persist(path)?;
    Ok(())
}

fn record_skill(path: &Path, client: Client, folder: &Path) -> anyhow::Result<()> {
    let Some(mut record) = read_record(path) else {
        return Ok(());
    };
    let entry = &mut record["clients"][client.key()];
    if !entry.is_object() {
        *entry = json!({});
    }
    entry["skillDir"] = json!(folder.display().to_string());
    entry["skillHash"] = json!(skill_hash());
    write_record(path, record)
}

/// On the first run, give the skill to the agents already set up on this
/// computer (their settings folder exists). Once only, so a removed copy stays
/// removed; a skill already there is never touched, and no settings are.
pub fn install_skills_once() {
    // A separate settings folder is a test or a probe: keep out of real homes.
    if std::env::var_os("REZE_CONFIG_DIR").is_some_and(|dir| !dir.is_empty()) {
        return;
    }
    let agents: Vec<_> = CLIENTS.into_iter().filter(|&client| client != Client::ClaudeDesktop)
        .map(|client| (client, client_home(client))).collect();
    install_first_run(&record_path(), &agents);
}

fn install_first_run(path: &Path, agents: &[(Client, PathBuf)]) {
    let Some(mut record) = read_record(path) else {
        return;
    };
    if record["firstRunSkills"] == true {
        return;
    }
    for (client, home) in agents {
        let folder = skill_folder(&home.join("skills"));
        if !home.is_dir() || folder.exists() || folder.is_symlink() {
            continue;
        }
        match replace_skill(&folder) {
            Ok(()) => {
                let entry = &mut record["clients"][client.key()];
                if !entry.is_object() {
                    *entry = json!({});
                }
                entry["skillDir"] = json!(folder.display().to_string());
                entry["skillHash"] = json!(skill_hash());
            }
            Err(error) => log::warn!("could not add the skill for {}: {error:#}", client.name()),
        }
    }
    record["firstRunSkills"] = json!(true);
    if let Err(error) = write_record(path, record) {
        log::warn!("could not note the added skills: {error}");
    }
}

#[test]
fn the_skill_is_added_once_to_the_agents_present() {
    let dir = tempfile::tempdir().unwrap();
    let home = |name: &str| dir.path().join(name);
    for name in [".claude", ".cursor/skills/reze"] {
        fs::create_dir_all(home(name)).unwrap();
    }
    fs::write(home(".cursor/skills/reze/SKILL.md"), "someone else's").unwrap();
    let agents = [(Client::ClaudeCode, home(".claude")), (Client::Codex, home(".codex")), (Client::Cursor, home(".cursor"))];
    let record = home("record.json");
    install_first_run(&record, &agents);
    assert!(home(".claude/skills/reze/SKILL.md").is_file());
    assert!(!home(".codex").exists(), "an agent that is not there gets nothing");
    assert_eq!(fs::read_to_string(home(".cursor/skills/reze/SKILL.md")).unwrap(), "someone else's");
    // Removed by hand: neither the next start nor the refresh brings it back.
    fs::remove_dir_all(home(".claude/skills/reze")).unwrap();
    install_first_run(&record, &agents);
    let mut noted = read_record(&record).unwrap();
    noted["clients"]["claude-code"]["skillHash"] = json!("old");
    write_record(&record, noted).unwrap();
    sync_skills(&record);
    assert!(!home(".claude/skills/reze").exists());
}

/// Refresh the recorded skill copies that this version's skill differs
/// from (GTK's `sync_installed_skills`, at startup, off the UI thread).
pub fn sync_installed_skills() {
    sync_skills(&record_path());
}

fn sync_skills(path: &Path) {
    let Some(mut record) = read_record(path) else {
        return;
    };
    let wanted = skill_hash();
    let mut changed = false;
    let Some(clients) = record["clients"].as_object_mut() else {
        return;
    };
    for entry in clients.values_mut() {
        let Some(folder) = entry["skillDir"].as_str().map(PathBuf::from) else {
            continue;
        };
        // Only Reze's own folder is ever replaced.
        let ours = folder.is_absolute() && own_skill(&folder);
        let current = entry["skillHash"].as_str() == Some(wanted.as_str());
        // A removed copy stays removed.
        if !ours || current || !folder.is_dir() {
            continue;
        }
        match replace_skill(&folder) {
            Ok(()) => {
                entry["skillHash"] = json!(wanted);
                changed = true;
            }
            Err(error) => log::warn!("could not refresh {}: {error}", folder.display()),
        }
    }
    if changed {
        if let Err(error) = write_record(path, record) {
            log::warn!("could not note the refreshed skills: {error}");
        }
    }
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
        let installed = install_skill(client, parent).and_then(|folder| match folder {
            Some(folder) => record_skill(&record_path(), client, &folder),
            None => Ok(()),
        });
        if let Err(err) = installed {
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
        let backup = dir.path().join(format!("{name}.before-reze"));
        assert_eq!(fs::read_to_string(backup).unwrap(), original, "the file as it was");
        assert!(install_config(&path, client, "replacement").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        fs::write(&path, "[").unwrap();
        assert!(install_config(&path, client, "new").is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "[");
    }
}

#[test]
fn a_recorded_skill_copy_is_refreshed_and_keeps_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("skills/super-md");
    fs::create_dir_all(folder.join("references")).unwrap();
    fs::write(folder.join("SKILL.md"), "old").unwrap();
    fs::write(folder.join(PREFERENCES), "mine").unwrap();
    let record = dir.path().join("agent-integrations.json");
    fs::write(&record, json!({"version":1,"clients":{"codex":{"skillDir":folder,"skillHash":"old","launcher":"/r"}}}).to_string()).unwrap();
    sync_skills(&record);
    assert_ne!(fs::read_to_string(folder.join("SKILL.md")).unwrap(), "old");
    assert_eq!(fs::read_to_string(folder.join(PREFERENCES)).unwrap(), "mine");
    let noted = read_record(&record).unwrap();
    assert_eq!(noted["clients"]["codex"]["skillHash"], skill_hash());
    assert_eq!(noted["clients"]["codex"]["launcher"], "/r");
    assert_eq!(fs::read_dir(dir.path().join("skills")).unwrap().count(), 1, "nothing left beside it");
}

#[test]
fn add_renames_the_old_entry_and_leaves_other_peoples() {
    let json = r#"{"mcpServers":{"super-md":{"command":"/old","args":["agent","mcp"]},"other":{"command":"o"}}}"#;
    let next = insert_server(Client::Cursor, json, "/new/reze").unwrap().unwrap();
    assert!(next.contains("\"reze\"") && !next.contains("super-md") && next.contains("\"other\""), "{next}");
    let theirs = r#"{"mcpServers":{"super-md":{"command":"mine","args":["serve"]}}}"#;
    let next = insert_server(Client::Cursor, theirs, "/new/reze").unwrap().unwrap();
    assert!(next.contains("\"super-md\"") && next.contains("\"reze\""), "{next}");
    for toml in [
        "# keep\nmodel = 'x'\n\n# >>> super-md (managed by Super MD)\n[mcp_servers.super-md]\ncommand = 'a'\nargs = ['agent', 'mcp']\n# <<< super-md\n",
        "model = 'x'\n\n[mcp_servers.super-md]\ncommand = 'a'\nargs = ['--live-mcp']\n",
    ] {
        let next = insert_server(Client::Codex, toml, "/new/reze").unwrap().unwrap();
        assert!(next.contains("[mcp_servers.reze]") && next.contains("model"), "{next}");
        assert!(!next.contains("super-md"), "{next}");
        assert_eq!(insert_server(Client::Codex, &next, "/new/reze").unwrap(), None);
    }
}
