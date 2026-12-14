//! Settings › About › Check for updates: the shared check (reze-services)
//! with Windows' own curl.exe.

pub use reze_services::update::{newer, RELEASES_API};

/// Ask GitHub, with Windows' own curl.exe (Windows 10 1803 and later).
#[cfg(windows)]
pub fn fetch() -> Result<serde_json::Value, String> {
    use std::os::windows::process::CommandExt;
    // System32's curl by full path: a bare name could run a planted copy.
    let curl = crate::system::system_tool("curl.exe")
        .ok_or_else(|| "Could not check: curl.exe is missing. Open the release page instead.".to_owned())?;
    let output = std::process::Command::new(curl)
        .args([
            "--silent", "--show-error", "--fail", "--location", "--proto", "=https", "--max-time", "30",
            "--max-filesize", "4000000", "--header", "Accept: application/vnd.github+json", "--user-agent",
            "Reze-updater", RELEASES_API,
        ])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|_| "Could not check: curl.exe is missing. Open the release page instead.".to_owned())?;
    if !output.status.success() {
        return Err("Could not reach the update service. Check your connection and try again.".into());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| "The update service sent an unreadable reply.".into())
}

