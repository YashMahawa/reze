//! `reze`'s commands, which open no window: the offline engine, and the agent
//! tools and MCP server AI agents start. The 0.8 packages' commands of the same names (a
//! Python agent and `reze-engine`) are what agent settings, scripts and the
//! website still say.

use std::ffi::OsString;

const USAGE: &str = "Reze

reze [FILE|FOLDER]…            open notes in the app
reze agent mcp                 MCP server (stdio) for the notes open in Reze; `reze mcp` too
reze agent mcp --root DIR      the same, serving a folder's notes on disk
reze agent mcp --quick-tunnel  through a free Cloudflare quick tunnel
reze agent --root DIR COMMAND  inspect, read, search, create, patch, export…
reze agent live|integrations|install-skill|cloudflared|runtime-status
                               (reze agent help)
reze engine COMMAND            read, inspect, export (PDF), pack, unpack, obsidian…
                               (reze engine help)
reze desktop-integration [--exec CMD] [--if-needed | --remove]
                               the AppImage's menu entry and file type (Linux)
reze remove-user-install       move a per-user install in ~/.local aside (Linux)
reze --version

Agents reach open notes once Live Agent Access is on (Settings › AI agents).";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    /// Not a command: the arguments are notes to open.
    Window,
    Version,
    Help,
    Desktop(Vec<String>),
    RemoveUserInstall,
    Engine(Vec<String>),
    Agent(Vec<String>),
    Mcp(Vec<String>),
}

fn parse(args: &[OsString]) -> Command {
    let words: Vec<String> = args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
    let rest = |from: usize| words[from.min(words.len())..].to_vec();
    match words.first().map(String::as_str) {
        Some("--version" | "-V") => Command::Version,
        Some("--help" | "-h" | "help") => Command::Help,
        Some("desktop-integration") => Command::Desktop(rest(1)),
        Some("remove-user-install") => Command::RemoveUserInstall,
        Some("engine") => Command::Engine(rest(1)),
        Some("agent") => Command::Agent(rest(1)),
        Some("mcp" | "--live-mcp") if words.iter().any(|w| w == "--help" || w == "-h") => Command::Help,
        Some("mcp" | "--live-mcp") => Command::Mcp(rest(1)),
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
        Command::Engine(args) => failed("reze engine", reze_core::engine_cli::run(args)),
        Command::RemoveUserInstall => crate::launcher::remove_user_install(),
        Command::Agent(args) => crate::agent_cli::run(&args),
        Command::Mcp(args) => crate::agent_cli::mcp(&args),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_advertised_and_registered_commands_are_understood() {
        let parse = |line: &str| super::parse(&line.split_whitespace().map(OsString::from).collect::<Vec<_>>());
        // The website's, 0.8's registration, this app's own and the Mac installer's.
        for stdio in ["agent mcp", "agent mcp --live-sessions-dir /a", "agent --root /n inspect a.md"] {
            assert!(matches!(parse(stdio), Command::Agent(_)), "{stdio}");
        }
        for stdio in ["--live-mcp", "mcp", "mcp --root /n"] {
            assert!(matches!(parse(stdio), Command::Mcp(_)), "{stdio}");
        }
        assert_eq!(parse("remove-user-install"), Command::RemoveUserInstall);
        assert_eq!(parse("engine export a.md a.pdf"), Command::Engine(vec!["export".into(), "a.md".into(), "a.pdf".into()]));
        assert_eq!(parse("notes.md"), Command::Window);
        assert_eq!(parse(""), Command::Window);
    }
}
