//! Settings › Updates for a copy that updates itself: check, download,
//! verify, install and restart, shared by every window. What differs per
//! platform (which file runs, how it is replaced) is in `platform`; only
//! the Linux AppImage installs so far. Package-managed copies never come
//! here: they get their package manager's command (`app_pages`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use futures::StreamExt;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global};

#[cfg_attr(target_os = "linux", path = "updater_linux.rs")]
#[cfg_attr(not(target_os = "linux"), path = "updater_other.rs")]
mod platform;

pub const AUTO_DOWNLOAD: &str = "updateAutoDownload";
pub const AUTO_INSTALL: &str = "updateAutoInstall";
const LAST_CHECK: &str = "updateLastCheck";
const DAY: u64 = 24 * 60 * 60;

/// A downloaded release with what proves it.
#[derive(Clone)]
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
    Installing(String),
    Installed(String),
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
        let updater = cx.new(|_| Updater { target: platform::target(), stage: Stage::Idle, staged: None });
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

pub fn auto_download() -> bool {
    crate::settings::flag(AUTO_DOWNLOAD, false)
}

pub fn auto_install() -> bool {
    crate::settings::flag(AUTO_INSTALL, false)
}

impl Updater {
    /// Look for a newer release, off the UI thread.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Checking | Stage::Downloading(..) | Stage::Installing(_) | Stage::Installed(_)) {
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
        match found {
            Ok(Found::Current) => self.stage = Stage::UpToDate,
            Ok(Found::NoBuild(version)) => self.stage = Stage::NoBuild(version),
            Ok(Found::Update(version)) => {
                if self.staged.as_ref().is_some_and(|staged| staged.version == version) {
                    self.stage = Stage::Downloaded(version);
                    cx.emit(Notice);
                } else {
                    self.stage = Stage::Available(version);
                    if auto_download() {
                        self.download(cx);
                    } else {
                        cx.emit(Notice);
                    }
                }
            }
            Err(reason) => self.stage = Stage::Failed(reason),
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
                        this.staged = Some(staged);
                        if auto_install() {
                            this.install(false, cx);
                        } else {
                            cx.emit(Notice);
                        }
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

    /// Put the downloaded release in place; `restart` when a click asked to.
    fn install(&mut self, restart: bool, cx: &mut Context<Self>) {
        let (Stage::Downloaded(version), Some(target)) = (self.stage.clone(), self.target.clone()) else { return };
        let Some(staged) = self.staged.clone() else { return };
        self.stage = Stage::Installing(version.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = cx.background_executor().spawn(async move { platform::install(&staged, &target) }).await;
            let _ = this.update(cx, |this, cx| {
                this.staged = None;
                match outcome {
                    Ok(()) => {
                        this.stage = Stage::Installed(version);
                        if restart {
                            ask_restart(cx);
                        } else {
                            cx.emit(Notice);
                        }
                    }
                    Err(error) => {
                        this.stage = Stage::Failed(crate::i18n::trf("The update was not installed: {error}", &[("error", &error)]));
                        cx.emit(Notice);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Restart to update": install first if that hasn't happened.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        match self.stage {
            Stage::Downloaded(_) => self.install(true, cx),
            Stage::Installed(_) => ask_restart(cx),
            _ => {}
        }
    }

    /// The download switch; installing by itself needs it.
    pub fn set_auto_download(&mut self, on: bool, cx: &mut Context<Self>) {
        crate::settings::set_flag(AUTO_DOWNLOAD, on);
        if on {
            self.download(cx);
        } else {
            crate::settings::set_flag(AUTO_INSTALL, false);
        }
        cx.notify();
    }

    pub fn set_auto_install(&mut self, on: bool, cx: &mut Context<Self>) {
        crate::settings::set_flag(AUTO_INSTALL, on);
        if on {
            crate::settings::set_flag(AUTO_DOWNLOAD, true);
            self.download(cx);
            self.install(false, cx);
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
}
