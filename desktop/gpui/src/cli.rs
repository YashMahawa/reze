//! `reze`'s commands, which open no window: the offline engine, and the MCP
//! server AI agents start. The 0.8 packages' commands of the same names (a
//! Python agent and `smd-engine`) are what agent settings, scripts and the
//! website still say.

use std::ffi::OsString;

const USAGE: &str = "Reze

reze [FILE|FOLDER]…            open notes in the app
reze agent mcp                 MCP server (stdio) for the notes open in Reze; `reze mcp` too
reze agent mcp --quick-tunnel  the same through a free Cloudflare quick tunnel
reze agent cloudflared [--install] [--progress]
                               find (or install) cloudflared
reze engine COMMAND            read, inspect, export (PDF), pack, unpack, obsidian…
                               (reze engine help)
reze desktop-integration [--exec CMD] [--if-needed | --remove]
                               the AppImage's menu entry and file type (Linux)
reze --version

Agents reach a note once Live Agent Access is on (Settings › AI agents).";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    /// Not a command: the arguments are notes to open.
    Window,
    Version,
    Help,
    Desktop(Vec<String>),
    Engine(Vec<String>),
    Mcp,
    Tunnel,
    QuickTunnel,
    Cloudflared(Vec<String>),
    Unknown,
}

fn parse(args: &[OsString]) -> Command {
    let words: Vec<String> = args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
    let has = |flag: &str| words.iter().any(|word| word == flag);
    let rest = |from: usize| words[from.min(words.len())..].to_vec();
    let mcp = || {
        if has("--help") || has("-h") {
            Command::Help
        } else if has("--tunnel") {
            // Started by the app's own "Get a link".
            Command::Tunnel
        } else if has("--root") || has("--transport") {
            Command::Unknown
        } else if has("--quick-tunnel") {
            Command::QuickTunnel
        } else {
            Command::Mcp
        }
    };
    match words.first().map(String::as_str) {
        Some("--version" | "-V") => Command::Version,
        Some("--help" | "-h" | "help") => Command::Help,
        Some("desktop-integration") => Command::Desktop(rest(1)),
        Some("engine") => Command::Engine(rest(1)),
        Some("--live-mcp") => Command::Mcp,
        Some("mcp") => mcp(),
        Some("agent") => match words.get(1).map(String::as_str) {
            Some("mcp") => mcp(),
            Some("cloudflared") => Command::Cloudflared(rest(2)),
            Some("--help" | "-h") | None => Command::Help,
            _ => Command::Unknown,
        },
        Some("remove-user-install") => Command::Unknown,
        _ => Command::Window,
    }
}

/// Windowed Windows programs start with no console: take the terminal's, so
/// a command's words show. Pipes (an agent's) are already connected.
#[cfg(windows)]
fn console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(handle: u32) -> isize;
    }
    const STD_OUTPUT: u32 = -11i32 as u32;
    // SAFETY: both take plain integers; -1 names the parent process.
    unsafe {
        if matches!(GetStdHandle(STD_OUTPUT), 0 | -1) {
            AttachConsole(u32::MAX);
        }
    }
}

/// Run the command `reze` was given; `None`: open the app.
pub fn run() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let command = parse(&args);
    if command == Command::Window {
        return None;
    }
    #[cfg(windows)]
    console();
    let failed = |name: &str, result: anyhow::Result<()>| match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{name}: {error:#}");
            1
        }
    };
    Some(match command {
        Command::Window => unreachable!(),
        Command::Version => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            0
        }
        Command::Help => {
            println!("{USAGE}");
            0
        }
        Command::Desktop(args) => crate::launcher::command(&args),
        Command::Engine(args) => failed("reze engine", smd_core::engine_cli::run(args)),
        Command::Mcp => failed("Reze MCP", crate::mcp::run()),
        Command::Tunnel => failed("Reze Cloud MCP", crate::mcp::tunnel()),
        Command::QuickTunnel => failed("Reze Cloud MCP", crate::mcp::quick_tunnel()),
        Command::Cloudflared(args) => crate::cloudflared::main(&args),
        Command::Unknown => {
            eprintln!("This version of Reze does not have that command.\n\n{USAGE}");
            2
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_advertised_and_registered_commands_are_understood() {
        let parse = |line: &str| super::parse(&line.split_whitespace().map(OsString::from).collect::<Vec<_>>());
        // The website's, 0.8's registration, this app's own and the Mac installer's.
        for stdio in ["agent mcp", "agent mcp --live-sessions-dir /a", "--live-mcp", "mcp"] {
            assert_eq!(parse(stdio), Command::Mcp, "{stdio}");
        }
        assert_eq!(parse("agent mcp --quick-tunnel"), Command::QuickTunnel);
        assert_eq!(parse("agent mcp --transport streamable-http --host 127.0.0.1 --tunnel --port 0"), Command::Tunnel);
        assert_eq!(parse("engine export a.md a.pdf"), Command::Engine(vec!["export".into(), "a.md".into(), "a.pdf".into()]));
        assert_eq!(parse("agent --root /n inspect a.md"), Command::Unknown);
        assert_eq!(parse("agent mcp --root /n"), Command::Unknown);
        assert_eq!(parse("notes.md"), Command::Window);
        assert_eq!(parse(""), Command::Window);
    }
}
