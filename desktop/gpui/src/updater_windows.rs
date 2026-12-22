//! The installed copy's update: the release's own setup program, checked
//! against the signed `SHA256SUMS`, run silently once Reze has quit. It
//! replaces the files and keeps the Start menu entry.
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SUMS: &str = "SHA256SUMS";
pub const SIGNATURE: &str = "SHA256SUMS.sig";
const NO_WINDOW: u32 = 0x0800_0000;

pub fn asset(version: &str) -> String {
    format!("Reze-{version}-windows-x64-setup.exe")
}

/// Only what the setup program installed (its uninstaller is beside it); a
/// copy unpacked from the ZIP is updated by hand.
pub fn target() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.parent()?.join("unins000.exe").is_file().then_some(exe)
}

pub fn staging(_target: &Path) -> Option<PathBuf> {
    crate::theme::config_dir().map(|dir| dir.join("updates"))
}

/// Paths go in the environment, so no name can be read as script.
const SCRIPT: &str = "$ErrorActionPreference='Stop'; \
    Wait-Process -Id $env:REZE_PID -ErrorAction SilentlyContinue; \
    $a = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART',$env:REZE_SCOPE); \
    Start-Process -FilePath $env:REZE_SETUP -ArgumentList $a -Wait; \
    Remove-Item -LiteralPath $env:REZE_SETUP -ErrorAction SilentlyContinue";

fn powershell(script: &str) -> Command {
    let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut command = Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    command
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(NO_WINDOW);
    command
}

pub fn install(file: &Path, _expected: &str, target: &Path, restart: bool) -> Result<(), String> {
    // An install for everyone stays one (Windows asks for permission).
    let everyone = std::env::var_os("ProgramFiles").is_some_and(|root| target.starts_with(root));
    let mut script = SCRIPT.to_owned();
    if restart {
        script.push_str("; Start-Process -FilePath $env:REZE_APP");
    }
    powershell(&script)
        .env("REZE_PID", std::process::id().to_string())
        .env("REZE_SCOPE", if everyone { "/ALLUSERS" } else { "/CURRENTUSER" })
        .env("REZE_SETUP", file)
        .env("REZE_APP", target)
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

pub fn relaunch(target: &Path) {
    let child = powershell("Wait-Process -Id $env:REZE_PID -ErrorAction SilentlyContinue; Start-Process -FilePath $env:REZE_APP")
        .env("REZE_PID", std::process::id().to_string())
        .env("REZE_APP", target)
        .spawn();
    if let Err(error) = child {
        log::error!("could not restart Reze: {error}");
    }
}
