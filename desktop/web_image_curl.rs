//! System curl on Windows and macOS. Never read user curl options or expand URL globs.
use std::process::{Command, Stdio};

pub fn fetch(url: &str) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/curl");
    #[cfg(not(target_os = "macos"))]
    let mut command = Command::new(crate::system::system_tool("curl.exe")?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .args([
            "--disable",
            "--globoff",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
        ])
        .args([
            "--max-filesize",
            "26214400",
            "--max-time",
            "20",
            "--location",
            "--max-redirs",
            "3",
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}
