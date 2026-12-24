//! `reze agent integrations detect|install|uninstall|sync-skills` and
//! `install-skill` (0.8's `agent_integrations.py` and `install_skill.py`):
//! connect Reze to the AI agents installed for this user. A configuration
//! that does not parse is left alone, a `reze` entry Reze did not write
//! is kept, one it wrote under the old name is renamed, every edited file gets a one-time backup, and each change is
//! recorded so uninstall removes exactly what was added.

use regex::Regex;
use serde_json::{json, Map, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::store::{self, expand};
use super::{Args, Error, Result};
use crate::agent_clients::{self as clients, Client, CLIENTS, OLD_SERVER, SERVER};

const PREFERENCES: &str = "references/local-preferences.md";
const TOML_BEGIN: &str = "# >>> reze (managed by Reze; `reze agent integrations uninstall` removes it)";
const TOML_END: &str = "# <<< reze";

fn failed(message: impl Into<String>) -> Error {
    Error::kind("IntegrationError", message)
}

fn client(key: &str) -> Result<Client> {
    CLIENTS.into_iter().find(|client| client.key() == key).ok_or_else(|| {
        let keys: Vec<&str> = CLIENTS.iter().map(|c| c.key()).collect();
        failed(format!("Unknown agent '{key}'; choose from: {}", keys.join(", ")))
    })
}

fn on_path(command: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) { format!("{command}.exe") } else { command.to_owned() };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(&file))
        .find(|path| path.is_file())
}

fn detected(client: Client) -> bool {
    let config = clients::config_path(client);
    let folder = config.parent().is_some_and(Path::is_dir);
    match client {
        Client::ClaudeCode => clients::client_home(client).is_dir() || config.is_file() || on_path("claude").is_some(),
        Client::ClaudeDesktop => folder,
        Client::Codex => folder || on_path("codex").is_some(),
        Client::Antigravity => folder || on_path("antigravity").is_some(),
        Client::Gemini => config.is_file() || on_path("gemini").is_some(),
        Client::Cursor => folder || on_path("cursor").is_some(),
    }
}

/// Where the client reads skills from; Claude Desktop takes an uploaded zip.
fn skill_dir(client: Client) -> Option<PathBuf> {
    (client != Client::ClaudeDesktop).then(|| clients::skill_folder(&clients::client_home(client).join("skills")))
}

fn launcher_name(path: &Path) -> bool {
    let pattern = Regex::new(r"(?i)^((reze|super-md)(\.exe)?|super-md-cli\.exe|(reze|super-md|supermd)[-_.\w]*\.appimage)$").expect("fixed");
    path.file_name().is_some_and(|name| pattern.is_match(&name.to_string_lossy()))
}

/// A launcher goes into every AI client's settings, which those clients run:
/// accept only a Reze command only its owner (or root) can change.
pub fn validate_launcher(launcher: &str) -> Result<String> {
    let path = Path::new(launcher);
    if !path.is_absolute() {
        return Err(failed("--launcher must be an absolute path"));
    }
    let not_reze = "--launcher must be the reze command (reze or a Reze AppImage)";
    if !launcher_name(path) {
        return Err(failed(not_reze));
    }
    let target = store::canonical(path).map_err(|_| failed("--launcher does not exist"))?;
    let meta = fs::metadata(&target).map_err(|_| failed("--launcher does not exist"))?;
    // A `reze` link is only as good as what it points at.
    if !launcher_name(&target) {
        return Err(failed(not_reze));
    }
    if !meta.is_file() {
        return Err(failed("--launcher must be a file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o111 == 0 {
            return Err(failed("--launcher must be executable"));
        }
        // SAFETY: getuid has no arguments and cannot fail.
        let user = unsafe { libc::getuid() };
        let link = fs::symlink_metadata(path)?;
        let owned = |uid: u32| uid == 0 || uid == user;
        if meta.mode() & 0o022 != 0 || !owned(meta.uid()) || (link.file_type().is_symlink() && !owned(link.uid())) {
            return Err(failed("--launcher must belong to you or the system and not be writable by others"));
        }
    }
    Ok(launcher.to_owned())
}

/// The `reze` on PATH, else this copy.
fn default_launcher() -> Result<String> {
    ["reze", "super-md"].iter()
        .filter_map(|command| on_path(command))
        .chain(crate::agent_clients::launcher_path())
        .find_map(|path| validate_launcher(&path.to_string_lossy()).ok())
        .ok_or_else(|| failed("The reze command is not on PATH; pass --launcher"))
}

fn server_entry(launcher: &str) -> Value {
    let sessions = clients::sessions_dir().display().to_string();
    json!({"command": launcher, "args": ["agent", "mcp", "--live-sessions-dir", sessions]})
}

fn ours(entry: &Value, launcher: Option<&str>) -> bool {
    entry["args"].as_array().is_some_and(|args| clients::our_args(args.iter().filter_map(Value::as_str)))
        && launcher.is_none_or(|launcher| entry["command"] == launcher)
}

/// Write `text` over `path` whole, keeping its permissions; a link is left
/// for the person to edit.
fn write_config(path: &Path, text: &str) -> Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(failed(format!("{} is a link; add or remove Reze by hand", path.display())));
    }
    let parent = path.parent().ok_or_else(|| failed("Invalid settings path"))?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    #[cfg(unix)]
    if let Ok(meta) = fs::metadata(path) {
        file.as_file().set_permissions(meta.permissions())?;
    }
    file.persist(path).map_err(|e| failed(e.error.to_string()))?;
    Ok(())
}

fn read_config(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(failed(format!("{}: {error}", path.display()))),
    }
}

fn read_json(path: &Path, text: &str) -> Result<Value> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(text)
        .map_err(|_| failed(format!("{} is not plain JSON; add Reze by hand", path.display())))?;
    if !value.is_object() {
        return Err(failed(format!("{} does not contain a JSON object", path.display())));
    }
    Ok(value)
}

fn codex_block(entry: &Value) -> String {
    let args: Vec<String> = entry["args"].as_array().into_iter().flatten().map(Value::to_string).collect();
    format!("{TOML_BEGIN}\n[mcp_servers.{SERVER}]\ncommand = {}\nargs = [{}]\n{TOML_END}\n", entry["command"], args.join(", "))
}

/// Add the Reze server to the client's settings: the file and what happened.
fn add_mcp(client: Client, launcher: &str) -> Result<(PathBuf, &'static str)> {
    let path = clients::config_path(client);
    let entry = server_entry(launcher);
    let text = read_config(&path)?;
    if client == Client::Codex {
        let invalid = |_| failed(format!("{} is not valid TOML; add Reze by hand", path.display()));
        text.parse::<toml_edit::DocumentMut>().map_err(invalid)?;
        let managed = clients::managed_blocks();
        let mut unmanaged = managed.replace_all(&text, "").parse::<toml_edit::DocumentMut>().map_err(invalid)?;
        // Entries of ours written by hand or by Add are replaced too.
        let mut stray = clients::drop_our_table(&mut unmanaged, SERVER);
        stray |= clients::drop_our_table(&mut unmanaged, OLD_SERVER);
        if unmanaged.get("mcp_servers").and_then(toml_edit::Item::as_table_like).is_some_and(|s| s.contains_key(SERVER)) {
            return Ok((path, "kept-existing"));
        }
        let block = codex_block(&entry);
        let append = |text: &str| {
            let text = text.trim_end_matches('\n');
            let gap = if text.is_empty() { "" } else { "\n\n" };
            format!("{text}{gap}{block}")
        };
        let updated = if stray {
            append(&unmanaged.to_string())
        } else if managed.is_match(&text) {
            // One block, where the first one was.
            let mut first = true;
            managed.replace_all(&text, |_: &regex::Captures| if std::mem::take(&mut first) { block.clone() } else { String::new() }).into_owned()
        } else {
            append(&text)
        };
        if updated == text {
            return Ok((path, "unchanged"));
        }
        // A server of the same name defined another way (inline or dotted
        // keys) would make the file invalid.
        if updated.parse::<toml_edit::DocumentMut>().is_err() {
            return Ok((path, "kept-existing"));
        }
        clients::backup_once(&path)?;
        write_config(&path, &updated)?;
        return Ok((path, "added"));
    }
    let mut config = read_json(&path, &text)?;
    let servers = config.as_object_mut().expect("checked").entry("mcpServers").or_insert_with(|| json!({}))
        .as_object_mut().ok_or_else(|| failed(format!("{}: mcpServers is not an object", path.display())))?;
    if servers.get(SERVER).is_some_and(|existing| !ours(existing, None)) {
        return Ok((path, "kept-existing"));
    }
    let renamed = servers.get(OLD_SERVER).is_some_and(|existing| ours(existing, None));
    if !renamed && servers.get(SERVER) == Some(&entry) {
        return Ok((path, "unchanged"));
    }
    if renamed {
        servers.shift_remove(OLD_SERVER);
    }
    servers.insert(SERVER.into(), entry);
    clients::backup_once(&path)?;
    write_config(&path, &(serde_json::to_string_pretty(&config)? + "\n"))?;
    Ok((path, "added"))
}

fn remove_mcp(client: Client, launcher: Option<&str>) -> Result<&'static str> {
    let path = clients::config_path(client);
    if !path.exists() {
        return Ok("absent");
    }
    let text = read_config(&path)?;
    if client == Client::Codex {
        let updated = clients::managed_blocks().replace_all(&text, "");
        if updated == text {
            return Ok("absent");
        }
        let squeezed = Regex::new(r"\n{3,}").expect("fixed").replace_all(&updated, "\n\n").into_owned();
        write_config(&path, &squeezed)?;
        return Ok("removed");
    }
    let mut config = read_json(&path, &text)?;
    let Some(servers) = config["mcpServers"].as_object_mut() else { return Ok("absent") };
    let mut removed = false;
    for name in [SERVER, OLD_SERVER] {
        if servers.get(name).is_some_and(|entry| ours(entry, launcher)) {
            servers.shift_remove(name);
            removed = true;
        }
    }
    if !removed {
        return Ok("absent");
    }
    write_config(&path, &(serde_json::to_string_pretty(&config)? + "\n"))?;
    Ok("removed")
}

fn load_record() -> Result<Value> {
    let path = clients::record_path();
    clients::read_record(&path).ok_or_else(|| failed(format!("{} is unreadable or not a Reze integration record", path.display())))
}

fn save_record(record: Value) -> Result<()> {
    Ok(clients::write_record(&clients::record_path(), record)?)
}

fn detect() -> Result<Value> {
    let record = load_record()?;
    Ok(CLIENTS.iter().map(|&client| json!({
        "client": client.key(),
        "name": client.name(),
        "detected": detected(client),
        "installed": record["clients"].get(client.key()).is_some(),
        "skillDir": skill_dir(client).map(|d| d.display().to_string()),
        "configFile": clients::config_path(client).display().to_string(),
    })).collect())
}

fn install(keys: &[String], launcher: &str, skill: bool, mcp: bool) -> Result<Value> {
    let mut record = load_record()?;
    let mut results = Vec::new();
    for key in keys {
        let client = client(key)?;
        let mut entry = record["clients"][key.as_str()].as_object().cloned().unwrap_or_default();
        let mut result = Map::new();
        result.insert("client".into(), key.clone().into());
        result.insert("name".into(), client.name().into());
        let outcome = (|| -> Result<()> {
            if let Some(folder) = skill_dir(client).filter(|_| skill) {
                clients::replace_skill(&folder)?;
                entry.insert("skillHash".into(), clients::skill_hash().into());
                entry.insert("skillDir".into(), folder.display().to_string().into());
                result.insert("skill".into(), folder.display().to_string().into());
            }
            if mcp {
                let (path, outcome) = add_mcp(client, launcher)?;
                result.insert("mcp".into(), outcome.into());
                result.insert("configFile".into(), path.display().to_string().into());
                if outcome != "kept-existing" {
                    entry.insert("configFile".into(), path.display().to_string().into());
                    entry.insert("launcher".into(), launcher.into());
                }
            }
            Ok(())
        })();
        if let Err(error) = outcome {
            result.insert("error".into(), error.message.chars().take(500).collect::<String>().into());
        }
        if !entry.is_empty() {
            record["clients"][key.as_str()] = entry.into();
        }
        results.push(Value::from(result));
    }
    save_record(record)?;
    Ok(results.into())
}

/// The person's local preferences, never through a link (a planted one would
/// copy some other file out of their home).
fn preferences(folder: &Path) -> Option<Vec<u8>> {
    let path = folder.join(PREFERENCES);
    let linked = path.parent().is_some_and(Path::is_symlink) || path.is_symlink();
    if linked || !path.is_file() {
        return None;
    }
    store::read_limited(&path, 1024 * 1024, "Preferences").ok()
}

fn uninstall(keys: Vec<String>) -> Result<Value> {
    let mut record = load_record()?;
    let keys = if keys.is_empty() {
        record["clients"].as_object().into_iter().flatten().map(|(key, _)| key.clone()).collect()
    } else {
        keys
    };
    let mut results = Vec::new();
    for key in keys {
        let Some(entry) = record["clients"].get(&key).cloned() else {
            results.push(json!({"client": key, "skipped": "not installed by Reze"}));
            continue;
        };
        let client = client(&key)?;
        let mut result = json!({"client": key});
        let outcome = (|| -> Result<()> {
            if entry["configFile"].is_string() {
                result["mcp"] = remove_mcp(client, entry["launcher"].as_str())?.into();
            }
            // Only Reze's own folder is ever removed.
            let folder = entry["skillDir"].as_str().map(PathBuf::from)
                .filter(|f| f.is_absolute() && clients::own_skill(f));
            if let Some(folder) = folder.filter(|f| f.is_dir() && !f.is_symlink()) {
                if let Some(kept) = preferences(&folder) {
                    let keep = folder.with_file_name("reze-local-preferences.md");
                    // Renamed into place: a link already there is replaced.
                    let mut file = tempfile::NamedTempFile::new_in(folder.parent().expect("absolute"))?;
                    file.write_all(&kept)?;
                    file.persist(&keep).map_err(|e| failed(e.error.to_string()))?;
                    result["keptPreferences"] = keep.display().to_string().into();
                }
                fs::remove_dir_all(&folder)?;
                result["skill"] = "removed".into();
            }
            Ok(())
        })();
        match outcome {
            Ok(()) => {
                record["clients"].as_object_mut().expect("record").shift_remove(&key);
            }
            Err(error) => result["error"] = error.message.chars().take(500).collect::<String>().into(),
        }
        results.push(result);
    }
    save_record(record)?;
    Ok(results.into())
}

fn sync_skills() -> Result<Value> {
    let path = clients::record_path();
    if !path.exists() {
        return Ok(json!([]));
    }
    let mut record = load_record()?;
    let wanted = clients::skill_hash();
    let mut results = Vec::new();
    let mut changed = false;
    for (key, entry) in record["clients"].as_object_mut().into_iter().flatten() {
        let Some(folder) = entry["skillDir"].as_str().map(PathBuf::from) else { continue };
        if entry["skillHash"] == wanted.as_str() && folder.is_dir() {
            continue;
        }
        let ours = folder.is_absolute() && clients::own_skill(&folder);
        if !ours || !folder.parent().is_some_and(Path::is_dir) {
            results.push(json!({"client": key, "skipped": "agent folder removed"}));
            continue;
        }
        match clients::replace_skill(&folder) {
            Ok(()) => {
                entry["skillHash"] = wanted.clone().into();
                changed = true;
                results.push(json!({"client": key, "updated": folder.display().to_string()}));
            }
            Err(error) => results.push(json!({"client": key, "error": error.to_string()})),
        }
    }
    if changed {
        save_record(record)?;
    }
    Ok(results.into())
}

fn command(words: &[String]) -> Result<Value> {
    let action = words.first().map(String::as_str).unwrap_or("");
    let (values, switches): (&[&str], &[&str]) = match action {
        "install" => (&["--client", "--launcher"], &["--all-detected", "--no-skill", "--no-mcp"]),
        "uninstall" => (&["--client"], &[]),
        "detect" | "sync-skills" => (&[], &[]),
        _ => return Err(Error::usage("reze agent integrations detect|install|uninstall|sync-skills")),
    };
    let args = Args::parse(&words[1..], values, switches)?;
    args.positionals(0, "integrations")?;
    match action {
        "detect" => detect(),
        "install" => {
            let mut keys = args.all("--client");
            if args.has("--all-detected") {
                for client in CLIENTS {
                    if detected(client) && !keys.iter().any(|k| k == client.key()) {
                        keys.push(client.key().to_owned());
                    }
                }
            }
            if keys.is_empty() {
                return Err(failed("Choose --client KEY or --all-detected"));
            }
            let launcher = match args.value("--launcher") {
                Some(launcher) => validate_launcher(launcher)?,
                None => default_launcher()?,
            };
            install(&keys, &launcher, !args.has("--no-skill"), !args.has("--no-mcp"))
        }
        "uninstall" => uninstall(args.all("--client")),
        _ => sync_skills(),
    }
}

pub fn main(words: &[String]) -> i32 {
    match command(words) {
        Ok(result) => {
            let text = serde_json::to_string_pretty(&json!({"ok": true, "result": result})).unwrap_or_default();
            let _ = writeln!(std::io::stdout(), "{text}");
            0
        }
        Err(error) => super::report(Err(error)),
    }
}

/// Install the complete bundled skill, with reversible replacement.
pub fn install_skill(words: &[String]) -> Result<Value> {
    let args = Args::parse(words, &["--agent", "--destination"], &["--replace"])?;
    args.positionals(0, "install-skill")?;
    let (agent, destination) = (args.value("--agent"), args.value("--destination"));
    if agent.is_some() && destination.is_some() {
        return Err(Error::kind("ValueError", "Pass either --agent or --destination, not both"));
    }
    let mut selected = None;
    let destination = match destination {
        Some(folder) => store::absolute(&expand(folder)),
        None => {
            let key = agent.unwrap_or("codex").trim().to_ascii_lowercase();
            let home = store::home().ok_or_else(|| Error::kind("ValueError", "No home folder"))?;
            let base = match key.as_str() {
                "codex" => clients::client_home(Client::Codex),
                "claude" | "claude-code" => clients::client_home(Client::ClaudeCode),
                "cursor" => clients::client_home(Client::Cursor),
                "gemini" => clients::client_home(Client::Gemini),
                "agents" => home.join(".agents"),
                _ => return Err(Error::kind("ValueError", format!("Unsupported --agent target '{key}'; choose one of: agents, claude, claude-code, codex, cursor, gemini"))),
            };
            selected = Some(if key == "claude-code" { "claude".to_owned() } else { key });
            clients::skill_folder(&base.join("skills"))
        }
    };
    if destination.is_symlink() {
        return Err(Error::kind("ValueError", "Choose a real skill directory, not a symlink"));
    }
    let mut backup = None;
    if destination.exists() {
        if !args.has("--replace") {
            return Err(Error::kind("ValueError", "Skill directory exists; use --replace to back it up and update it"));
        }
        // Only an installed skill is moved aside, never an arbitrary folder.
        if !destination.join("SKILL.md").is_file() {
            return Err(Error::kind("ValueError", "--replace updates an installed skill folder (one containing SKILL.md); choose an empty or skill destination"));
        }
        let name = destination.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mark = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let aside = destination.with_file_name(format!("{name}.backup-{:08x}", mark as u32));
        fs::rename(&destination, &aside)?;
        backup = Some(aside);
    }
    let installed = clients::replace_skill(&destination).map_err(Error::from).and_then(|()| {
        if let Some(kept) = backup.as_deref().and_then(preferences) {
            fs::write(destination.join(PREFERENCES), kept)?;
        }
        Ok(())
    });
    if let Err(error) = installed {
        if let Some(backup) = &backup {
            let _ = fs::remove_dir_all(&destination);
            let _ = fs::rename(backup, &destination);
        }
        return Err(error);
    }
    let mut result = json!({"installed": destination.display().to_string(),
        "backup": backup.map(|b| b.display().to_string()), "completePackage": true});
    if let Some(agent) = selected {
        result["agent"] = agent.into();
    }
    Ok(result)
}
