// Local MCP configuration and portable skill shared by GTK and AppKit.
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};

mod skill {
    include!(concat!(env!("OUT_DIR"), "/skill_files.rs"));
}

/// One supported client.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Client {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
    Antigravity,
    Gemini,
    Cursor,
}

pub(crate) const CLIENTS: [Client; 6] =
    [Client::ClaudeCode, Client::ClaudeDesktop, Client::Codex, Client::Antigravity, Client::Gemini, Client::Cursor];

impl Client {
    /// The key `super-md agent integrations` uses.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Client::ClaudeCode => "claude-code",
            Client::ClaudeDesktop => "claude-desktop",
            Client::Codex => "codex",
            Client::Antigravity => "antigravity",
            Client::Gemini => "gemini",
            Client::Cursor => "cursor",
        }
    }

    /// Product names stay untranslated.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Client::ClaudeCode => "Claude Code",
            Client::ClaudeDesktop => "Claude Desktop",
            Client::Codex => "Codex",
            Client::Antigravity => "Antigravity",
            Client::Gemini => "Gemini CLI",
            Client::Cursor => "Cursor",
        }
    }
}

fn shell_quote(text: &str) -> String {
    if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+=:@,".contains(c)) {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

fn toml_string(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

fn pretty(value: serde_json::Value) -> String {
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

/// What to paste to run Super MD's MCP server locally (stdio).
pub(crate) fn local_config(client: Client, launcher: &Path, sessions: &Path) -> String {
    let command = launcher.display().to_string();
    let sessions = sessions.display().to_string();
    let args = ["agent", "mcp", "--live-sessions-dir", sessions.as_str()];
    match client {
        Client::ClaudeCode => format!(
            "claude mcp add --scope user super-md -- {} agent mcp --live-sessions-dir {}",
            shell_quote(&command),
            shell_quote(&sessions)
        ),
        Client::Codex => format!(
            "[mcp_servers.super-md]\ncommand = {}\nargs = [{}]\n",
            toml_string(&command),
            args.iter().map(|arg| toml_string(arg)).collect::<Vec<_>>().join(", ")
        ),
        _ => pretty(json!({ "mcpServers": { "super-md": { "command": command, "args": args } } })),
    }
}

/// Write the portable skill (SKILL.md, references and image assets) as
/// a zip whose single top folder is `super-md/`, the layout Claude's skill
/// upload and Codex's `~/.codex/skills` both expect.
pub(crate) fn write_skill_zip(path: &Path) -> std::io::Result<()> {
    let temp = path.with_file_name(format!(
        ".{}.partial",
        path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default()
    ));
    let result = (|| {
        let file = std::fs::File::create(&temp)?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default())
            .unix_permissions(0o644);
        for (name, bytes) in skill::SKILL_FILES {
            zip.start_file(format!("super-md/{name}"), options).map_err(std::io::Error::other)?;
            zip.write_all(bytes)?;
        }
        zip.finish().map_err(std::io::Error::other)?.sync_all()
    })();
    match result {
        Ok(()) => std::fs::rename(&temp, path),
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            Err(error)
        }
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
