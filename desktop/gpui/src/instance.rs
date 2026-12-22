//! One running Reze per settings folder on Windows and Linux (the Mac's
//! desktop does this itself). The first copy listens on a named pipe or a
//! Unix socket; a later one (a note double-clicked, the launcher again) hands
//! over what it was asked to open and quits, so two copies never write
//! `session.json` over each other, and a second window costs a window, not a
//! second app (GTK's `GApplication`).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::channel::mpsc::{self, UnboundedReceiver};
use futures::StreamExt;
use gpui::App;
use sha2::{Digest, Sha256};

const LIMIT: u64 = 1 << 20;

/// What a later launch asked for.
#[derive(Debug, Default, PartialEq)]
pub struct Launch {
    notes: Vec<PathBuf>,
    folder: Option<PathBuf>,
}

/// Tells copies with other settings folders apart (tests, the probe).
fn key() -> String {
    let settings = crate::theme::config_dir().unwrap_or_default();
    let digest = Sha256::digest(settings.as_os_str().as_encoded_bytes());
    digest[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn encode(notes: &[PathBuf], folder: Option<&Path>) -> String {
    serde_json::json!({ "notes": notes, "folder": folder }).to_string()
}

fn decode(bytes: &[u8]) -> Option<Launch> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let path = |value: &serde_json::Value| value.as_str().map(PathBuf::from).filter(|path| path.is_absolute());
    Some(Launch {
        notes: value["notes"].as_array()?.iter().filter_map(path).collect(),
        folder: path(&value["folder"]),
    })
}

#[cfg(windows)]
use pipe::{accept, hand_over, listen, name};
#[cfg(unix)]
use socket::{accept, hand_over, listen, name};

/// None: a running copy took these, so quit. Otherwise this is the first copy,
/// and what later ones send arrives on the receiver.
pub fn claim(notes: &[PathBuf], folder: Option<&Path>) -> Option<UnboundedReceiver<Launch>> {
    let (sender, receiver) = mpsc::unbounded();
    let (name, message) = (name(), encode(notes, folder));
    // The running copy takes one caller at a time: try for a moment.
    for _ in 0..40 {
        if let Some(listener) = listen(&name) {
            std::thread::spawn(move || accept(listener, sender));
            return Some(receiver);
        }
        if hand_over(&name, &message) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Stuck or gone wrong: opening a second copy beats opening nothing.
    Some(receiver)
}

#[cfg(windows)]
mod pipe {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{FromRawHandle, IntoRawHandle, RawHandle};

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, instances: u32, out: u32, input: u32, timeout: u32, security: *const c_void) -> RawHandle;
        fn ConnectNamedPipe(pipe: RawHandle, overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(pipe: RawHandle) -> i32;
        fn GetLastError() -> u32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(process: u32) -> i32;
    }

    const INBOUND: u32 = 0x0000_0001;
    const FIRST_INSTANCE: u32 = 0x0008_0000;
    const REJECT_REMOTE: u32 = 0x0000_0008;
    const PIPE_CONNECTED: u32 = 535;
    const NO_DATA: u32 = 232;

    pub fn name() -> String {
        format!(r"\\.\pipe\dev.agichaos.Reze-{}", key())
    }

    pub fn listen(name: &str) -> Option<std::fs::File> {
        let wide: Vec<u16> = std::ffi::OsStr::new(name).encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated name and no security descriptor (the default
        // lets only this user write).
        let pipe = unsafe { CreateNamedPipeW(wide.as_ptr(), INBOUND | FIRST_INSTANCE, REJECT_REMOTE, 1, 0, 1 << 16, 0, std::ptr::null()) };
        // SAFETY: a valid handle that nothing else owns.
        (pipe as isize != -1).then(|| unsafe { std::fs::File::from_raw_handle(pipe) })
    }

    pub fn hand_over(name: &str, message: &str) -> bool {
        let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).open(name) else { return false };
        // This process has the foreground; let the running copy take it.
        // SAFETY: no pointers; -1 is ASFW_ANY.
        unsafe { AllowSetForegroundWindow(u32::MAX) };
        pipe.write_all(message.as_bytes()).is_ok()
    }

    pub fn accept(pipe: std::fs::File, sender: mpsc::UnboundedSender<Launch>) {
        let handle = pipe.into_raw_handle();
        loop {
            // SAFETY: the pipe handle stays open for the whole loop.
            // NO_DATA is a caller that wrote and left before we got here: its
            // message is still in the pipe, so read it like any other.
            if unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) == 0 && !matches!(GetLastError(), PIPE_CONNECTED | NO_DATA) } {
                unsafe { DisconnectNamedPipe(handle) };
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            let mut bytes = Vec::new();
            // SAFETY: borrowed for this read only; `ManuallyDrop` keeps it open.
            let file = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_handle(handle) });
            let _ = (&*file).take(LIMIT).read_to_end(&mut bytes);
            // SAFETY: as above.
            unsafe { DisconnectNamedPipe(handle) };
            if let Some(launch) = decode(&bytes) {
                if sender.unbounded_send(launch).is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(unix)]
mod socket {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};

    /// In the session's runtime folder, else in the settings folder, both
    /// private to this user.
    pub fn name() -> PathBuf {
        let folder = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|folder| !folder.is_empty())
            .map(PathBuf::from)
            .or_else(crate::theme::config_dir)
            .unwrap_or_default();
        folder.join(format!("reze-{}.sock", key()))
    }

    pub fn listen(name: &Path) -> Option<UnixListener> {
        match UnixListener::bind(name) {
            Ok(listener) => Some(listener),
            // Left by a copy that is gone: nothing answers, so take its place.
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                if UnixStream::connect(name).is_err_and(|error| error.kind() == std::io::ErrorKind::ConnectionRefused) {
                    let _ = std::fs::remove_file(name);
                    UnixListener::bind(name).ok()
                } else {
                    None
                }
            }
            Err(error) => {
                log::warn!("cannot listen for other launches: {error}");
                None
            }
        }
    }

    pub fn hand_over(name: &Path, message: &str) -> bool {
        let Ok(mut stream) = UnixStream::connect(name) else { return false };
        stream.write_all(message.as_bytes()).is_ok()
    }

    pub fn accept(listener: UnixListener, sender: mpsc::UnboundedSender<Launch>) {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut bytes = Vec::new();
            let _ = stream.take(LIMIT).read_to_end(&mut bytes);
            // A probe of whether we are alive sends nothing.
            if let Some(launch) = decode(&bytes) {
                if sender.unbounded_send(launch).is_err() {
                    return;
                }
            }
        }
    }
}

/// Open what later launches send, in the front window.
pub fn serve(mut launches: UnboundedReceiver<Launch>, cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Some(launch) = launches.next().await {
            cx.update(|cx| open(launch, cx));
        }
    })
    .detach();
}

fn open(launch: Launch, cx: &mut App) {
    let windows = crate::agents::workspaces();
    let front = cx.active_window();
    let target = windows
        .iter()
        .find(|(_, handle)| Some(*handle) == front)
        .or_else(|| windows.last())
        .and_then(|(workspace, handle)| Some((workspace.upgrade()?, *handle)));
    match target {
        Some((workspace, handle)) if launch.folder.is_none() => {
            let _ = handle.update(cx, |_, window, cx| {
                workspace.update(cx, |this, cx| {
                    for note in &launch.notes {
                        this.open_path(note, window, cx);
                    }
                });
                window.activate_window();
            });
        }
        // A folder gets a window of its own, as does a launch with no window up.
        _ => crate::open_window(launch.notes, launch.folder, Default::default(), cx),
    }
    cx.activate(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_launch_reaches_the_first() {
        #[cfg(windows)]
        let name = format!(r"\\.\pipe\reze-test-{}", std::process::id());
        #[cfg(unix)]
        let folder = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let name = folder.path().join("reze-test.sock");
        let pipe = listen(&name).unwrap();
        assert!(listen(&name).is_none(), "only one can listen");
        let (sender, mut receiver) = mpsc::unbounded();
        std::thread::spawn(move || accept(pipe, sender));
        for note in if cfg!(windows) { [r"C:\n\a note.md", r"C:\n\b.md"] } else { ["/n/a note.md", "/n/b.md"] } {
            let message = encode(&[note.into()], None);
            // Between two callers the pipe is briefly busy.
            assert!((0..100).any(|_| hand_over(&name, &message) || { std::thread::sleep(Duration::from_millis(20)); false }));
            let launch = futures::executor::block_on(receiver.next()).unwrap();
            assert_eq!(launch, Launch { notes: vec![note.into()], folder: None });
        }
    }
}
