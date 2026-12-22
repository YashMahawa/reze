//! Settings › Updates for a copy that updates itself: check, download,
//! verify, and install as the app quits, shared by every window. What differs per
//! platform (which file runs, how it is replaced) is in `platform`; only
//! the Linux AppImage installs so far. Package-managed copies never come
//! here: they get their package manager's command (`app_pages`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use futures::StreamExt;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global};

#[cfg_attr(target_os = "linux", path = "updater_linux.rs")]
#[cfg_attr(not(target_os = "linux"), path = "updater_other.rs")]
mod platform;

/// The one switch: download by itself, install on quit. On by default.
pub const AUTO_UPDATE: &str = "updateAutomatically";
/// The downloaded release waiting to be installed, kept across restarts.
const PENDING: &str = "updatePending";
const LAST_CHECK: &str = "updateLastCheck";
const DAY: u64 = 24 * 60 * 60;

/// A downloaded release with what proves it.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Staged {
    pub version: String,
    pub file: PathBuf,
    pub sums: Vec<u8>,
    pub signature: Vec<u8>,
}

/// What a check found.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Current,
    /// A newer release without the files this build updates from.
    NoBuild(String),
    Update(String),
}

#[derive(Clone, PartialEq, Eq)]
pub enum Stage {
    Idle,
    Checking,
    UpToDate,
    NoBuild(String),
    Available(String),
    Downloading(String, u8),
    Downloaded(String),
    Failed(String),
}

/// The stage is worth telling the reader about (a toast).
pub struct Notice;

pub struct Updater {
    /// The file that updates replace; `None` when this copy can't.
    pub target: Option<PathBuf>,
    pub stage: Stage,
    staged: Option<Staged>,
}

impl EventEmitter<Notice> for Updater {}

struct Shared(Entity<Updater>);

impl Global for Shared {}

/// The app's one updater. Made with the first window, which is also when
/// the once-a-day automatic check happens: nothing polls while idle.
pub fn shared(cx: &mut App) -> Entity<Updater> {
    let existing = cx.try_global::<Shared>().map(|shared| shared.0.clone());
    let updater = existing.unwrap_or_else(|| {
        let updater = cx.new(|_| {
            let target = platform::target();
            let staged = target.as_deref().and_then(pending);
            let stage = staged.as_ref().map_or(Stage::Idle, |staged| Stage::Downloaded(staged.version.clone()));
            Updater { target, stage, staged }
        });
        cx.set_global(Shared(updater.clone()));
        updater
    });
    updater.update(cx, |this, cx| {
        if this.target.is_some() && due(crate::theme::load()[LAST_CHECK].as_u64(), now()) {
            this.check(cx);
        }
    });
    updater
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs()).unwrap_or(0)
}

/// A day has passed since the last check (or the clock went back).
fn due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|last| now < last || now - last >= DAY)
}

pub fn auto_update() -> bool {
    crate::settings::flag(AUTO_UPDATE, true)
}

/// A kept download is still worth installing: newer than this build, in
/// the AppImage's own folder (the swap is one rename) and still there.
fn usable(staged: &Staged, current: &str, target: &Path) -> bool {
    let release = serde_json::json!({ "tag_name": format!("v{}", staged.version) });
    matches!(crate::app_pages::newer(&release, current), Ok(Some(_)))
        && staged.file.parent() == target.parent()
        && staged.file.is_file()
}

fn pending(target: &Path) -> Option<Staged> {
    let staged: Staged = serde_json::from_value(crate::theme::load()[PENDING].clone()).ok()?;
    usable(&staged, env!("CARGO_PKG_VERSION"), target).then_some(staged)
}

fn keep_pending(staged: Option<&Staged>) {
    let value = staged.and_then(|staged| serde_json::to_value(staged).ok()).unwrap_or(serde_json::Value::Null);
    if let Err(error) = crate::theme::save(PENDING, value) {
        log::error!("could not keep the downloaded update: {error}");
    }
}

/// Called as the app really quits, every note saved or let go: put a
/// downloaded release in place, verifying it again first.
pub fn install_on_quit() {
    // `None` unless this is a running AppImage: dev runs never install.
    let Some(target) = platform::target() else { return };
    let Some(staged) = pending(&target) else { return };
    match platform::install(&staged, &target) {
        Ok(()) => keep_pending(None),
        Err(error) => {
            log::error!("the update was not installed: {error}");
            // A damaged download is fetched again; a sound one waits.
            if !platform::sound(&staged) {
                platform::discard(&staged);
                keep_pending(None);
            }
        }
    }
}

impl Updater {
    /// Look for a newer release, off the UI thread.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Checking | Stage::Downloading(..)) {
            return;
        }
        let _ = crate::theme::save(LAST_CHECK, serde_json::Value::from(now()));
        self.stage = Stage::Checking;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async { platform::check() }).await;
            let _ = this.update(cx, |this, cx| this.checked(found, cx));
        })
        .detach();
    }

    fn checked(&mut self, found: Result<Found, String>, cx: &mut Context<Self>) {
        // What is already downloaded stays on offer when the check fails.
        let kept = self.staged.as_ref().filter(|staged| staged.file.is_file()).map(|staged| staged.version.clone());
        match found {
            Ok(Found::Current) => {
                // The release was withdrawn: don't install it on quit.
                if let Some(staged) = self.staged.take() {
                    platform::discard(&staged);
                    keep_pending(None);
                }
                self.stage = Stage::UpToDate;
            }
            Ok(Found::NoBuild(version)) => self.stage = kept.map_or(Stage::NoBuild(version), Stage::Downloaded),
            Ok(Found::Update(version)) => {
                if kept.as_ref() == Some(&version) {
                    self.stage = Stage::Downloaded(version);
                    cx.emit(Notice);
                } else {
                    self.stage = Stage::Available(version);
                    if auto_update() {
                        self.download(cx);
                    } else {
                        cx.emit(Notice);
                    }
                }
            }
            Err(reason) => self.stage = kept.map_or(Stage::Failed(reason), Stage::Downloaded),
        }
        cx.notify();
    }

    /// Download and verify the available release, showing progress.
    pub fn download(&mut self, cx: &mut Context<Self>) {
        let (Stage::Available(version), Some(target)) = (self.stage.clone(), self.target.clone()) else { return };
        self.stage = Stage::Downloading(version.clone(), 0);
        cx.notify();
        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<u8>();
        let wanted = version.clone();
        let task = cx.background_executor().spawn(async move {
            platform::download(&wanted, &target, |percent| {
                let _ = sender.unbounded_send(percent);
            })
        });
        cx.spawn(async move |this, cx| {
            // Ends when the download drops its sender.
            while let Some(percent) = receiver.next().await {
                let _ = this.update(cx, |this, cx| {
                    this.stage = Stage::Downloading(version.clone(), percent);
                    cx.notify();
                });
            }
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    Ok(staged) => {
                        this.stage = Stage::Downloaded(staged.version.clone());
                        keep_pending(Some(&staged));
                        this.staged = Some(staged);
                        cx.emit(Notice);
                    }
                    Err(reason) => {
                        this.stage = Stage::Failed(reason);
                        cx.emit(Notice);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Install and restart": quit, which installs, then start again. A
    /// cancelled quit installs nothing.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Downloaded(_)) {
            ask_restart(cx);
        }
    }

    pub fn set_auto_update(&mut self, on: bool, cx: &mut Context<Self>) {
        crate::settings::set_flag(AUTO_UPDATE, on);
        if on {
            self.download(cx);
        }
        cx.notify();
    }
}

static RESTART: AtomicBool = AtomicBool::new(false);

/// Quit as Ctrl+Q does (asking about unsaved notes), then start again.
fn ask_restart(cx: &mut App) {
    RESTART.store(true, Ordering::SeqCst);
    cx.defer(crate::workspace::quit);
}

/// An ordinary Quit after a cancelled restart must only quit.
pub fn cancel_restart() {
    RESTART.store(false, Ordering::SeqCst);
}

/// Called as the app really quits, every note answered for.
pub fn relaunch_if_asked() {
    if RESTART.swap(false, Ordering::SeqCst) {
        platform::relaunch();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn checks_at_most_once_a_day() {
        assert!(super::due(None, 100));
        assert!(!super::due(Some(100), 100 + super::DAY - 1));
        assert!(super::due(Some(100), 100 + super::DAY));
        assert!(super::due(Some(100), 50));
    }

    #[test]
    fn a_kept_download_must_be_newer_present_and_beside_the_appimage() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("Reze.AppImage");
        let file = folder.path().join(".reze-update-new");
        std::fs::write(&file, b"new").unwrap();
        let staged = super::Staged { version: "9.0.0".into(), file, sums: vec![1], signature: vec![2] };
        assert!(super::usable(&staged, "0.8.0", &target));
        assert!(!super::usable(&staged, "9.0.0", &target));
        assert!(!super::usable(&staged, "0.8.0", std::path::Path::new("/elsewhere/Reze.AppImage")));
        std::fs::remove_file(&staged.file).unwrap();
        assert!(!super::usable(&staged, "0.8.0", &target));
    }
}
