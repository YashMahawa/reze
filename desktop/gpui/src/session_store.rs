//! Keeping every window's tabs in `session.json`, as the GTK app's
//! `session.rs` does: each window hands its tabs over after a change
//! ([`Slot::publish`], cheap, on the UI thread) and one background writer
//! puts all windows' tabs in the file 800 ms after the changes stop (at
//! most a few seconds into a long burst of typing), in order, through an
//! atomic, fsynced replace. [`flush`] writes now and waits, for closing a
//! window and quitting.
//!
//! A window that closes leaves the session, unless it was the last one:
//! its tabs stay for the next start (GTK's `flush(last_window)`). After
//! [`quit`] nothing changes the file, so windows torn down while the app
//! exits cannot take their tabs out of it (GTK's `FROZEN`); a window opened
//! after that starts the session again (GTK's `thaw`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::session::Window;

/// Quiet time before a write (GTK's 800 ms recovery timer).
const DELAY: Duration = Duration::from_millis(800);
/// A write is never put off longer than this many `DELAY`s, so a long
/// burst of typing is still kept every few seconds.
const LONGEST: u32 = 6;
/// How long `flush` waits for the disk before giving up.
const FLUSH_WAIT: Duration = Duration::from_secs(10);

type Target = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;

static WRITER: LazyLock<Writer> = LazyLock::new(|| {
    let target: Target = Arc::new(crate::session::file);
    Writer::spawn(target, DELAY)
});

/// One window's place in the session, from its opening to its closing
/// (dropping the slot takes the window out).
pub struct Slot(u64);

impl Slot {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// This window's tabs as they are now; written with every other
    /// window's a moment later.
    pub fn publish(&self, window: Window) {
        let key = self.0;
        WRITER.change(|store| store.publish(key, window));
    }
}

impl Default for Slot {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let key = self.0;
        WRITER.change(|store| store.forget(key));
    }
}

/// Write every window's tabs now and wait until they are on disk: call
/// when a window closes and when the app quits.
pub fn flush() {
    WRITER.flush();
}

/// Write the session for the last time: later changes (windows closing as
/// the app exits) leave the file alone.
pub fn quit() {
    WRITER.change(|store| {
        store.frozen = true;
        false
    });
    flush();
}

/// Every window's tabs, in the order the windows opened.
#[derive(Default)]
struct Store {
    /// Each window's tabs, and whether the window is still open.
    slots: BTreeMap<u64, (Window, bool)>,
    frozen: bool,
}

impl Store {
    /// A window's tabs changed; true when the file should be written.
    fn publish(&mut self, key: u64, window: Window) -> bool {
        let known = self.slots.contains_key(&key);
        if self.frozen && known {
            return false;
        }
        if !known {
            // A new window: closed windows kept for the next start give
            // way to the windows open now.
            self.frozen = false;
            self.slots.retain(|_, (_, open)| *open);
        }
        self.slots.insert(key, (window, true));
        true
    }

    /// A window closed; true when the file should be written.
    fn forget(&mut self, key: u64) -> bool {
        let others_open = self.slots.iter().any(|(other, (_, open))| *other != key && *open);
        if self.frozen || !others_open {
            // The last window (or quitting): its tabs stay for next time.
            if let Some((_, open)) = self.slots.get_mut(&key) {
                *open = false;
            }
            return false;
        }
        self.slots.remove(&key).is_some()
    }

    fn windows(&self) -> Vec<Window> {
        self.slots.values().map(|(window, _)| window.clone()).collect()
    }
}

enum Message {
    Changed,
    Flush(Sender<()>),
}

/// The store and the thread that writes it.
struct Writer {
    store: Arc<Mutex<Store>>,
    messages: Sender<Message>,
    target: Target,
}

impl Writer {
    fn spawn(target: Target, delay: Duration) -> Self {
        let store = Arc::new(Mutex::new(Store::default()));
        let (messages, inbox) = mpsc::channel();
        let (shared, path) = (store.clone(), target.clone());
        // Should the thread not start, sends fail and writes happen in place.
        let _ = std::thread::Builder::new().name("reze-session".into()).spawn(move || run(inbox, shared, path, delay));
        Self { store, messages, target }
    }

    fn change(&self, change: impl FnOnce(&mut Store) -> bool) {
        let write = change(&mut self.store.lock().unwrap_or_else(|error| error.into_inner()));
        if write && self.messages.send(Message::Changed).is_err() {
            write_snapshot(&self.store, (*self.target)());
        }
    }

    fn flush(&self) {
        let (done, wait) = mpsc::channel();
        if self.messages.send(Message::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(FLUSH_WAIT);
        } else {
            write_snapshot(&self.store, (*self.target)());
        }
    }
}

/// The writer thread: one write per quiet moment, flushes at once, all in
/// the order they were asked for (so an older snapshot never lands last).
fn run(inbox: Receiver<Message>, store: Arc<Mutex<Store>>, target: Target, delay: Duration) {
    let write = || write_snapshot(&store, (*target)());
    // When the oldest change not yet written came.
    let mut pending: Option<Instant> = None;
    loop {
        let message = match pending {
            None => match inbox.recv() {
                Ok(message) => message,
                Err(_) => return,
            },
            Some(since) => {
                let wait = delay.min((since + delay * LONGEST).saturating_duration_since(Instant::now()));
                match inbox.recv_timeout(wait) {
                    Ok(message) => message,
                    Err(RecvTimeoutError::Timeout) => {
                        write();
                        pending = None;
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        write();
                        return;
                    }
                }
            }
        };
        match message {
            Message::Changed => {
                if pending.is_none() {
                    pending = Some(Instant::now());
                }
            }
            Message::Flush(done) => {
                write();
                pending = None;
                let _ = done.send(());
            }
        }
    }
}

fn write_snapshot(store: &Mutex<Store>, target: Option<PathBuf>) {
    let Some(path) = target else { return };
    let windows = store.lock().unwrap_or_else(|error| error.into_inner()).windows();
    if let Err(error) = write_session(&path, &windows) {
        eprintln!("Could not keep the open tabs: {error}");
    }
}

/// `windows` into the session file, replaced atomically (no backup, as
/// GTK's session file); no file when no tab is worth keeping.
fn write_session(path: &Path, windows: &[Window]) -> std::io::Result<()> {
    match crate::session::encode(windows) {
        Some(json) => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            crate::note::write_atomic(path, json.as_bytes(), false)
        }
        None => match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Tab;

    fn window(paths: &[&str]) -> Window {
        Window { tabs: paths.iter().map(|path| Tab { path: Some(PathBuf::from(path)), draft: None }).collect(), active: 0 }
    }

    fn paths(windows: &[Window]) -> Vec<Vec<String>> {
        windows.iter().map(|window| window.tabs.iter().map(|tab| tab.path.as_ref().unwrap().to_string_lossy().into_owned()).collect()).collect()
    }

    /// The tab paths of each window in a written session file.
    fn on_disk(path: &Path) -> Vec<Vec<String>> {
        let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        value["windows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|window| window["tabs"].as_array().unwrap().iter().map(|tab| tab["path"].as_str().unwrap().to_owned()).collect())
            .collect()
    }

    #[test]
    fn every_open_window_is_kept_and_one_window_never_overwrites_another() {
        let mut store = Store::default();
        assert!(store.publish(0, window(&["/a.md"])));
        assert!(store.publish(1, window(&["/b.md", "/c.md"])));
        assert!(store.publish(0, window(&["/a.md", "/d.md"])));
        assert_eq!(paths(&store.windows()), [vec!["/a.md", "/d.md"], vec!["/b.md", "/c.md"]]);
    }

    #[test]
    fn a_closed_window_leaves_but_the_last_one_stays_for_next_time() {
        let mut store = Store::default();
        store.publish(0, window(&["/a.md"]));
        store.publish(1, window(&["/b.md"]));
        assert!(store.forget(0), "another window is open: write without it");
        assert_eq!(paths(&store.windows()), [vec!["/b.md"]]);
        assert!(!store.forget(1), "the last window: nothing to write");
        assert_eq!(paths(&store.windows()), [vec!["/b.md"]]);
        // A window opened later starts the session again.
        assert!(store.publish(2, window(&["/c.md"])));
        assert_eq!(paths(&store.windows()), [vec!["/c.md"]]);
    }

    #[test]
    fn quitting_keeps_every_window_however_they_close() {
        let mut store = Store::default();
        store.publish(0, window(&["/a.md"]));
        store.publish(1, window(&["/b.md"]));
        store.frozen = true;
        assert!(!store.forget(0));
        assert!(!store.publish(1, window(&[])), "a change while quitting is not kept");
        assert!(!store.forget(1));
        assert_eq!(paths(&store.windows()), [vec!["/a.md"], vec!["/b.md"]]);
        // A new window after that (the app kept running) thaws it.
        assert!(store.publish(5, window(&["/n.md"])));
        assert!(!store.frozen);
        assert_eq!(paths(&store.windows()), [vec!["/n.md"]]);
    }

    fn scratch() -> (tempfile::TempDir, PathBuf, Target) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/session.json");
        let shared = path.clone();
        let target: Target = Arc::new(move || Some(shared.clone()));
        (dir, path, target)
    }

    #[test]
    fn writes_wait_for_a_quiet_moment_and_flush_writes_at_once() {
        let (_dir, path, target) = scratch();
        let writer = Writer::spawn(target, Duration::from_secs(30));
        writer.change(|store| store.publish(0, window(&["/a.md"])));
        writer.change(|store| store.publish(1, window(&["/b.md"])));
        std::thread::sleep(Duration::from_millis(50));
        assert!(!path.exists(), "nothing is written on the keystroke");
        writer.flush();
        assert_eq!(on_disk(&path), [vec!["/a.md"], vec!["/b.md"]]);
        let folder = path.parent().unwrap();
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 1, "no temp file and no backup beside the session");
    }

    #[test]
    fn a_quiet_moment_writes_the_latest_tabs() {
        let (_dir, path, target) = scratch();
        let writer = Writer::spawn(target, Duration::from_millis(20));
        writer.change(|store| store.publish(0, window(&["/a.md"])));
        writer.change(|store| store.publish(0, window(&["/a.md", "/b.md"])));
        let start = Instant::now();
        while on_disk(&path) != [vec!["/a.md", "/b.md"]] && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(on_disk(&path), [vec!["/a.md", "/b.md"]], "written without a flush, once quiet");
    }

    #[test]
    fn nothing_worth_keeping_removes_the_file() {
        let (_dir, path, target) = scratch();
        let writer = Writer::spawn(target, Duration::from_secs(30));
        writer.change(|store| store.publish(0, window(&["/a.md"])));
        writer.flush();
        assert!(path.exists());
        writer.change(|store| store.publish(0, Window { tabs: vec![Tab::default()], active: 0 }));
        writer.flush();
        assert!(!path.exists());
    }
}

/// Keep the draft paired with its own successful open. A missing or
/// unreadable file with text becomes an independent Untitled recovery.
pub fn recover<T>(tab: crate::session::Tab, open: impl FnOnce(&Path) -> Option<T>) -> Option<(Option<T>, Option<String>)> {
    let view = tab.path.as_deref().and_then(open);
    if view.is_none() && tab.draft.as_deref().is_none_or(str::is_empty) {
        return None;
    }
    Some((view, tab.draft))
}

#[test]
fn a_failed_open_recovers_the_draft_without_a_file_to_autosave_over() {
    use crate::session::Tab;
    let broken = Tab { path: Some("broken.reze".into()), draft: Some("unsaved".into()) };
    assert_eq!(recover(broken.clone(), |_| None::<usize>), Some((None, Some("unsaved".into()))));
    assert_eq!(recover(broken.clone(), |_| Some(2)), Some((Some(2), Some("unsaved".into()))));
    assert_eq!(recover(Tab { draft: None, ..broken }, |_| None::<usize>), None);
}
