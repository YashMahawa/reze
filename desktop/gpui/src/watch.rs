//! Hearing about files changed by others (GTK's `GFileMonitor`) without
//! polling: on Linux one thread sleeps in `read` on an inotify descriptor, so
//! an idle Reze never wakes. Elsewhere there is nothing to subscribe to and
//! callers poll, less often while Reze is not the active app.

use std::path::Path;
use std::time::Duration;

use futures::channel::mpsc::{unbounded, UnboundedReceiver};
use futures::StreamExt;

/// A writer's burst of events is read as one change.
pub const SETTLE: Duration = Duration::from_millis(150);

/// How long to wait before looking again where changes are not announced.
pub fn poll_delay(every: Duration, cx: &gpui::App) -> Duration {
    if cx.active_window().is_some() { every } else { every * 5 }
}

/// Changes to the watched files or folders, until dropped.
pub struct Changes {
    receiver: UnboundedReceiver<()>,
    id: u64,
}

impl Changes {
    /// The next change; false once the watch is gone (its folder was removed).
    pub async fn next(&mut self) -> bool {
        self.receiver.next().await.is_some()
    }

    /// Forget events already queued.
    pub fn drain(&mut self) {
        while self.receiver.try_recv().is_ok() {}
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        inotify::remove(self.id);
        let _ = self.id;
    }
}

/// Watch one file: its folder, for its name, and the same for what a link
/// leads to. None where this platform or filesystem can't say.
pub fn file(path: &Path) -> Option<Changes> {
    let mut wanted = vec![(path.parent()?.to_path_buf(), Some(path.file_name()?.to_owned()))];
    if let Ok(real) = path.canonicalize() {
        if real != path {
            wanted.push((real.parent()?.to_path_buf(), Some(real.file_name()?.to_owned())));
        }
    }
    watch(wanted)
}

/// Watch folders for anything in them appearing, going or changing.
pub fn folders<'a>(folders: impl IntoIterator<Item = &'a Path>) -> Option<Changes> {
    watch(folders.into_iter().map(|folder| (folder.to_path_buf(), None)).collect())
}

type Wanted = Vec<(std::path::PathBuf, Option<std::ffi::OsString>)>;

fn watch(wanted: Wanted) -> Option<Changes> {
    let (sender, receiver) = unbounded();
    #[cfg(target_os = "linux")]
    let id = inotify::add(wanted, sender)?;
    #[cfg(not(target_os = "linux"))]
    let id = {
        let _ = (wanted, sender);
        return None;
    };
    #[allow(unreachable_code)]
    Some(Changes { receiver, id })
}

#[cfg(target_os = "linux")]
mod inotify {
    use super::Wanted;
    use futures::channel::mpsc::UnboundedSender;
    use std::collections::HashMap;
    use std::ffi::{CString, OsStr, OsString};
    use std::io::Read;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    use std::sync::{Arc, Mutex, OnceLock};

    struct Watch {
        wd: i32,
        /// Only this entry of the folder; none means any.
        name: Option<OsString>,
    }

    #[derive(Default)]
    struct State {
        next: u64,
        subscribers: HashMap<u64, (Vec<Watch>, UnboundedSender<()>)>,
    }

    struct Inotify {
        file: std::fs::File,
        state: Mutex<State>,
    }

    static INOTIFY: OnceLock<Option<Arc<Inotify>>> = OnceLock::new();

    const MASK: u32 = libc::IN_MODIFY | libc::IN_CLOSE_WRITE | libc::IN_ATTRIB | libc::IN_CREATE | libc::IN_DELETE
        | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF;

    fn start() -> Option<Arc<Inotify>> {
        // SAFETY: no pointers; the descriptor is owned by the File below.
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        // SAFETY: a fresh descriptor nothing else owns.
        let inotify = Arc::new(Inotify { file: unsafe { std::fs::File::from_raw_fd(fd) }, state: Mutex::default() });
        let reader = inotify.clone();
        std::thread::Builder::new().name("reze-watch".into()).spawn(move || read(&reader)).ok()?;
        Some(inotify)
    }

    fn read(inotify: &Inotify) {
        let mut buffer = [0_u8; 4096];
        loop {
            let length = match (&inotify.file).read(&mut buffer) {
                Ok(length) if length > 0 => length,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                _ => return,
            };
            let mut at = 0;
            // Each event: wd, mask, cookie, name length, then the name.
            while at + 16 <= length {
                let word = |offset: usize| u32::from_ne_bytes(buffer[at + offset..at + offset + 4].try_into().expect("four bytes"));
                let (wd, mask, name_length) = (word(0) as i32, word(4), word(12) as usize);
                let name = buffer.get(at + 16..at + 16 + name_length).unwrap_or_default();
                let name = OsStr::from_bytes(name.split(|byte| *byte == 0).next().unwrap_or_default());
                at += 16 + name_length;
                let mut state = inotify.state.lock().unwrap_or_else(|error| error.into_inner());
                // The folder itself is gone: end the streams, so callers poll.
                if mask & libc::IN_IGNORED != 0 {
                    state.subscribers.retain(|_, (watches, _)| watches.iter().all(|watch| watch.wd != wd));
                    continue;
                }
                let lost = mask & (libc::IN_Q_OVERFLOW | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF) != 0;
                for (watches, sender) in state.subscribers.values() {
                    if mask & libc::IN_Q_OVERFLOW != 0
                        || watches.iter().any(|watch| watch.wd == wd && (lost || watch.name.as_deref().is_none_or(|wanted| wanted == name)))
                    {
                        let _ = sender.unbounded_send(());
                    }
                }
            }
        }
    }

    pub fn add(wanted: Wanted, sender: UnboundedSender<()>) -> Option<u64> {
        let inotify = INOTIFY.get_or_init(start).as_ref()?;
        let mut state = inotify.state.lock().unwrap_or_else(|error| error.into_inner());
        let mut watches = Vec::new();
        for (folder, name) in wanted {
            let folder = CString::new(folder.as_os_str().as_bytes()).ok()?;
            // SAFETY: a live descriptor and a NUL-terminated path.
            let wd = unsafe { libc::inotify_add_watch(inotify.file.as_raw_fd(), folder.as_ptr(), MASK) };
            if wd >= 0 {
                watches.push(Watch { wd, name });
            }
        }
        if watches.is_empty() {
            return None;
        }
        state.next += 1;
        let id = state.next;
        state.subscribers.insert(id, (watches, sender));
        Some(id)
    }

    pub fn remove(id: u64) {
        let Some(Some(inotify)) = INOTIFY.get() else { return };
        let mut state = inotify.state.lock().unwrap_or_else(|error| error.into_inner());
        let Some((watches, _)) = state.subscribers.remove(&id) else { return };
        for watch in watches {
            if state.subscribers.values().all(|(others, _)| others.iter().all(|other| other.wd != watch.wd)) {
                // SAFETY: a live descriptor; removing a gone watch only errs.
                unsafe { libc::inotify_rm_watch(inotify.file.as_raw_fd(), watch.wd) };
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn a_change_to_the_watched_file_is_announced_and_a_neighbour_is_not() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("a.md");
        std::fs::write(&note, "one").unwrap();
        let mut changes = super::file(&note).unwrap();
        std::fs::write(folder.path().join("other.md"), "x").unwrap();
        std::thread::sleep(super::SETTLE);
        assert!(changes.receiver.try_recv().is_err());
        std::fs::write(&note, "two").unwrap();
        assert!(futures::executor::block_on(changes.next()));
    }
}
