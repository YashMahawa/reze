//! `reze` for Windows terminals, installed as `bin\reze.exe`. Reze.exe is a
//! windowed program, which shells neither wait for nor give their console.
//! For a command, this console program runs it with its output piped through,
//! waits, and returns its exit code; a job object ends it (and its tunnel)
//! when this program is stopped. Anything else opens the app and returns.

use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::process::{exit, Command, Stdio};

/// The first words Reze.exe answers without a window (`cli.rs`).
const COMMANDS: &[&str] = &[
    "--version", "-V", "--help", "-h", "help", "desktop-integration",
    "remove-user-install", "engine", "agent", "mcp", "--live-mcp",
];

#[link(name = "kernel32")]
extern "system" {
    fn CreateJobObjectW(attributes: *const u8, name: *const u16) -> isize;
    fn SetInformationJobObject(job: isize, class: i32, info: *const u64, length: u32) -> i32;
    fn AssignProcessToJobObject(job: isize, process: isize) -> i32;
}

/// Put `process` in a job that dies with this program.
fn tie(process: isize) {
    // JOBOBJECT_EXTENDED_LIMIT_INFORMATION (144 bytes), LimitFlags at byte 16:
    // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE. The job handle is never closed, so
    // the system closes it when this program ends.
    let mut limits = [0u64; 18];
    limits[2] = 0x2000;
    // SAFETY: the buffer has the structure's size, and the process handle is
    // the child's, still open.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job != 0 && SetInformationJobObject(job, 9, limits.as_ptr(), 144) != 0 {
            AssignProcessToJobObject(job, process);
        }
    }
}

/// Copy as it arrives: a server's lines must not wait in a buffer.
fn forward(mut from: impl Read, mut to: impl Write) {
    let mut buffer = [0u8; 8192];
    loop {
        match from.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => {
                if to.write_all(&buffer[..read]).and_then(|()| to.flush()).is_err() {
                    return;
                }
            }
        }
    }
}

fn run() -> std::io::Result<i32> {
    let exe = std::env::current_exe()?;
    let app = exe
        .parent()
        .and_then(|bin| bin.parent())
        .ok_or_else(|| std::io::Error::other("Reze.exe was not found"))?
        .join("Reze.exe");
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut command = Command::new(app);
    command.args(&args);
    let first = args.first().and_then(|word| word.to_str()).unwrap_or("");
    if !COMMANDS.contains(&first) {
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        return Ok(0);
    }
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    tie(child.as_raw_handle() as isize);
    let errors = child.stderr.take().map(|from| std::thread::spawn(|| forward(from, std::io::stderr())));
    if let Some(from) = child.stdout.take() {
        forward(from, std::io::stdout());
    }
    let status = child.wait()?;
    if let Some(errors) = errors {
        let _ = errors.join();
    }
    Ok(status.code().unwrap_or(1))
}

fn main() {
    match run() {
        Ok(code) => exit(code),
        Err(error) => {
            eprintln!("reze: {error}");
            exit(1);
        }
    }
}
