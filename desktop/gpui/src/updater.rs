//! Settings › Updates for a copy that updates itself: check, download (with
//! pause and resume), verify, and install as the app quits, shared by every
//! window. What differs per platform (which file is fetched, where it waits,
//! how it is put in place) is in `platform`. Package-managed copies never
//! come here: they get their package manager's command (`app_pages`).

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::StreamExt;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global};
use ring::signature::{UnparsedPublicKey, ED25519};

#[cfg_attr(target_os = "linux", path = "updater_linux.rs")]
#[cfg_attr(target_os = "macos", path = "updater_macos.rs")]
#[cfg_attr(windows, path = "updater_windows.rs")]
mod platform;

// The signed checksum list, shared with the GTK app's updater: a 0.8 copy
// and this one read the same files.
#[path = "../../linux-gtk/src/update_core.rs"]
#[allow(dead_code)]
mod update_core;

/// The one switch: download by itself, install on quit. On by default.
pub const AUTO_UPDATE: &str = "updateAutomatically";
/// The verified download waiting to be installed, kept across restarts.
const PENDING: &str = "updatePending";
/// An unfinished download, to go on with later.
const PARTIAL: &str = "updatePartial";
const LAST_CHECK: &str = "updateLastCheck";
const DAY: u64 = 24 * 60 * 60;
/// Staged downloads and partial files.
const PREFIX: &str = ".reze-update-";
const PUBLIC_KEY: &str = include_str!("../../../packaging/keys/update-signing.pub");
const LATEST_API: &str = "https://api.github.com/repos/YashMahawa/reze/releases/latest";
const DOWNLOADS: &str = "https://github.com/YashMahawa/reze/releases/download";

/// A downloaded release with what proves it.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Staged {
    pub version: String,
    pub file: PathBuf,
    pub sums: Vec<u8>,
    pub signature: Vec<u8>,
}

/// How far an unfinished download got, and whether the reader stopped it.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Partial {
    version: String,
    percent: u8,
    paused: bool,
}

/// What a check found.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Current,
    /// A newer release without the files this build updates from.
    NoBuild(String),
    Update(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Idle,
    Checking,
    UpToDate,
    NoBuild(String),
    Available(String),
    Downloading(String, u8),
    Paused(String, u8),
    Downloaded(String),
    Failed(String),
}

/// The stage is worth telling the reader about (a toast).
pub struct Notice;

pub struct Updater {
    /// What updates replace; `None` when this copy can't update itself.
    pub target: Option<PathBuf>,
    pub stage: Stage,
    staged: Option<Staged>,
    /// Set to stop the running download, keeping what it has.
    stop: Arc<AtomicBool>,
}

impl EventEmitter<Notice> for Updater {}

struct Shared(Entity<Updater>);

impl Global for Shared {}

/// The app's one updater. Made with the first window, which is also when
/// the once-a-day automatic check happens: nothing polls while idle.
pub fn shared(cx: &mut App) -> Entity<Updater> {
    if let Some(shared) = cx.try_global::<Shared>() {
        let updater = shared.0.clone();
        updater.update(cx, |this, cx| this.check_if_due(cx));
        return updater;
    }
    let updater = cx.new(|_| {
        let target = platform::target();
        let staged = target.as_deref().and_then(pending);
        let stage = match &staged {
            Some(staged) => Stage::Downloaded(staged.version.clone()),
            None => target.as_deref().and_then(partial).map_or(Stage::Idle, |partial| Stage::Paused(partial.version, partial.percent)),
        };
        Updater { target, stage, staged, stop: Arc::default() }
    });
    cx.set_global(Shared(updater.clone()));
    updater.update(cx, |this, cx| {
        // A download cut short by quitting goes on by itself, unless the
        // reader had paused it or automatic updates are off.
        if let Some(target) = this.target.clone() {
            if auto_update() && this.staged.is_none() && partial(&target).is_some_and(|partial| !partial.paused) {
                this.resume(cx);
            }
        }
        this.check_if_due(cx);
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

fn newer_than(version: &str, current: &str) -> bool {
    let release = serde_json::json!({ "tag_name": format!("v{version}") });
    matches!(crate::app_pages::newer(&release, current), Ok(Some(_)))
}

fn kept<T: serde::de::DeserializeOwned>(key: &str) -> Option<T> {
    serde_json::from_value(crate::theme::load()[key].clone()).ok()
}

fn keep<T: serde::Serialize>(key: &str, value: Option<&T>) {
    let value = value.and_then(|value| serde_json::to_value(value).ok()).unwrap_or(serde_json::Value::Null);
    if let Err(error) = crate::theme::save(key, value) {
        log::error!("could not keep the update's state: {error}");
    }
}

/// A kept download is still worth installing: newer than this build, where
/// this copy stages downloads, and still there.
fn usable(staged: &Staged, current: &str, folder: &Path) -> bool {
    newer_than(&staged.version, current) && staged.file.parent() == Some(folder) && staged.file.is_file()
}

fn pending(target: &Path) -> Option<Staged> {
    let staged: Staged = kept(PENDING)?;
    usable(&staged, env!("CARGO_PKG_VERSION"), &platform::staging(target)?).then_some(staged)
}

fn partial(target: &Path) -> Option<Partial> {
    let partial: Partial = kept(PARTIAL)?;
    let folder = platform::staging(target)?;
    (newer_than(&partial.version, env!("CARGO_PKG_VERSION")) && part_path(&folder, &partial.version).is_file()).then_some(partial)
}

fn staged_path(folder: &Path, version: &str) -> PathBuf {
    folder.join(format!("{PREFIX}{}", platform::asset(version)))
}

fn part_path(folder: &Path, version: &str) -> PathBuf {
    folder.join(format!("{PREFIX}{}.part", platform::asset(version)))
}

/// Delete a download that will not be installed (only ever our own files).
fn discard(file: &Path) {
    if file.file_name().is_some_and(|name| name.to_string_lossy().starts_with(PREFIX)) {
        let _ = fs::remove_file(file);
    }
}

/// Drop what a superseded update left.
fn sweep(folder: &Path, keep: &[&Path]) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(PREFIX) && !keep.contains(&entry.path().as_path()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

// ── Test overrides ──────────────────────────────────────────────────────
// Only debug and test builds have them: a release build neither reads the
// environment nor speaks plain HTTP here.

/// `REZE_UPDATE_URL` (a `http://127.0.0.1:` folder holding `release.json`
/// and the assets) and `REZE_UPDATE_KEY` (a base64 public key).
#[cfg(any(test, debug_assertions))]
fn override_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[cfg(any(test, debug_assertions))]
fn test_server() -> Option<String> {
    override_var("REZE_UPDATE_URL").filter(|url| url.starts_with("http://127.0.0.1:"))
}

fn key() -> String {
    #[cfg(any(test, debug_assertions))]
    if let Some(key) = override_var("REZE_UPDATE_KEY") {
        return key;
    }
    PUBLIC_KEY.to_owned()
}

fn verify(key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    UnparsedPublicKey::new(&ED25519, &key[..]).verify(message, signature).is_ok()
}

fn offline() -> String {
    crate::i18n::tr("Could not reach the update service. Check your connection and try again.").to_owned()
}

fn failed() -> String {
    crate::i18n::tr("The download failed. Check your connection and try again.").to_owned()
}

/// The body of `url` from byte `from`, what the server says is left, and
/// where it really starts (0 when it ignored the range).
struct Body {
    stream: Box<dyn Read>,
    length: Option<u64>,
    from: u64,
}

fn open(url: &str, from: u64) -> Result<Body, u16> {
    #[cfg(any(test, debug_assertions))]
    let response = match test_server() {
        Some(_) => {
            let client = reqwest::blocking::Client::builder().no_proxy().build().map_err(|_| 0u16)?;
            ranged(client.get(url), from)
        }
        None => ranged(crate::http::client().ok_or(0u16)?.get(url), from),
    };
    #[cfg(not(any(test, debug_assertions)))]
    let response = ranged(crate::http::client().ok_or(0u16)?.get(url), from);
    let response = response.map_err(|_| 0u16)?;
    let status = response.status().as_u16();
    let resumed = status == 206
        && response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|range| range.to_str().ok())
            .is_some_and(|range| range.starts_with(&format!("bytes {from}-")));
    if !(status == 200 || resumed) {
        return Err(status);
    }
    let length = response.content_length();
    Ok(Body { stream: Box::new(response), length, from: if resumed { from } else { 0 } })
}

fn ranged(request: reqwest::blocking::RequestBuilder, from: u64) -> reqwest::Result<reqwest::blocking::Response> {
    let request = request.header(reqwest::header::ACCEPT, "application/octet-stream").timeout(Duration::from_secs(3 * 3600));
    match from {
        0 => request.send(),
        from => request.header(reqwest::header::RANGE, format!("bytes={from}-")).send(),
    }
}

fn asset_url(version: &str, name: &str) -> String {
    #[cfg(any(test, debug_assertions))]
    if let Some(server) = test_server() {
        return format!("{server}/{name}");
    }
    format!("{DOWNLOADS}/v{version}/{name}")
}

fn small(version: &str, name: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    open(&asset_url(version, name), 0).map_err(|_| failed())?.stream.take(100_000).read_to_end(&mut bytes).map_err(|_| failed())?;
    Ok(bytes)
}

fn check_latest() -> Result<Found, String> {
    #[cfg(any(test, debug_assertions))]
    let body = match test_server() {
        Some(server) => open(&format!("{server}/release.json"), 0).ok().and_then(|body| {
            let mut bytes = Vec::new();
            body.stream.take(1_000_000).read_to_end(&mut bytes).ok().map(|_| bytes)
        }),
        None => crate::http::get(LATEST_API, 1_000_000, 15, "application/vnd.github+json"),
    };
    #[cfg(not(any(test, debug_assertions)))]
    let body = crate::http::get(LATEST_API, 1_000_000, 15, "application/vnd.github+json");
    let release = serde_json::from_slice::<serde_json::Value>(&body.ok_or_else(offline)?)
        .map_err(|_| crate::i18n::tr("The update service sent an unreadable reply.").to_owned())?;
    found(&release, env!("CARGO_PKG_VERSION"))
}

/// Only a newer release carrying this build's three files is an update.
fn found(release: &serde_json::Value, current: &str) -> Result<Found, String> {
    let Some(latest) = crate::app_pages::newer(release, current)? else { return Ok(Found::Current) };
    let has = |wanted: &str| {
        release["assets"].as_array().is_some_and(|assets| assets.iter().any(|a| a["name"].as_str() == Some(wanted)))
    };
    let complete = has(&platform::asset(&latest)) && has(platform::SUMS) && has(platform::SIGNATURE);
    Ok(if complete { Found::Update(latest) } else { Found::NoBuild(latest) })
}

enum Outcome {
    Ready(Staged),
    Stopped(u8),
}

/// Fetch and verify `version` into `folder`, going on from what a stopped
/// download left. `progress` gets whole percents.
fn fetch(key: &str, version: &str, folder: &Path, stop: &AtomicBool, mut progress: impl FnMut(u8)) -> Result<Outcome, String> {
    fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let name = platform::asset(version);
    let sums = small(version, platform::SUMS)?;
    let signature = small(version, platform::SIGNATURE)?;
    // Unsigned or wrongly signed releases stop here, before the big file.
    let expected = update_core::signed_digest(key, verify, &sums, &signature, &name)?;
    let (file, part) = (staged_path(folder, version), part_path(folder, version));
    sweep(folder, &[&file, &part]);
    let staged = Staged { version: version.to_owned(), file, sums, signature };
    if update_core::sha256_file(&staged.file).is_ok_and(|digest| digest == expected) {
        return Ok(Outcome::Ready(staged));
    }
    let have = fs::metadata(&part).map_or(0, |meta| meta.len());
    let url = asset_url(version, &name);
    let body = match open(&url, have) {
        // Nothing past what we have: it is complete, or not this file.
        Err(416) if update_core::sha256_file(&part).is_ok_and(|digest| digest == expected) => None,
        Err(416) => Some(open(&url, 0).map_err(|_| failed())?),
        other => Some(other.map_err(|_| failed())?),
    };
    if let Some(mut body) = body {
        let mut out = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(body.from > 0)
            .truncate(body.from == 0)
            .open(&part)
            .map_err(|error| error.to_string())?;
        let total = body.length.filter(|length| *length > 0).map(|length| body.from + length);
        let percent = |done: u64| total.map_or(0, |total| (done * 100 / total).min(100) as u8);
        let mut buffer = vec![0u8; 1 << 16];
        let (mut done, mut shown) = (body.from, percent(body.from));
        progress(shown);
        loop {
            if stop.load(Ordering::SeqCst) {
                return Ok(Outcome::Stopped(shown));
            }
            let read = body.stream.read(&mut buffer).map_err(|_| failed())?;
            if read == 0 {
                break;
            }
            done += read as u64;
            if done > 1 << 30 {
                return Err(failed());
            }
            out.write_all(&buffer[..read]).map_err(|error| error.to_string())?;
            if percent(done) != shown {
                shown = percent(done);
                progress(shown);
            }
        }
        out.sync_all().map_err(|error| error.to_string())?;
        // A connection that closed early keeps what it got, to resume.
        if total.is_some_and(|total| done < total) {
            return Err(failed());
        }
    }
    if update_core::sha256_file(&part).map_err(|error| error.to_string())? != expected {
        discard(&part);
        return Err(crate::i18n::tr("The download does not match its signed checksum and was deleted.").to_owned());
    }
    let _ = fs::remove_file(&staged.file);
    fs::rename(&part, &staged.file).map_err(|error| error.to_string())?;
    Ok(Outcome::Ready(staged))
}

/// The signed digest of a staged download, when the file still matches it.
fn sound(key: &str, staged: &Staged) -> Result<String, String> {
    let name = platform::asset(&staged.version);
    let expected = update_core::signed_digest(key, verify, &staged.sums, &staged.signature, &name)?;
    if update_core::sha256_file(&staged.file).map_err(|error| error.to_string())? != expected {
        return Err("The download does not match its signed checksum".into());
    }
    Ok(expected)
}

static RESTART: AtomicBool = AtomicBool::new(false);

/// Called as the app really quits, every note saved or let go: put a
/// downloaded release in place (verified again first) when updates are
/// automatic or the reader asked, then start again if they asked.
pub fn install_on_quit() {
    let restart = RESTART.swap(false, Ordering::SeqCst);
    // `None` unless this copy can update itself: dev runs never install.
    let Some(target) = platform::target() else { return };
    let staged = (restart || auto_update()).then(|| pending(&target)).flatten();
    if let Some(staged) = staged {
        let outcome = sound(&key(), &staged)
            .map_err(|error| (error, true))
            .and_then(|expected| platform::install(&staged.file, &expected, &target, restart).map_err(|error| (error, false)));
        match outcome {
            Ok(()) => {
                keep::<Staged>(PENDING, None);
                // Windows' setup program, which runs after this process,
                // starts Reze again itself.
                if restart && !cfg!(windows) {
                    platform::relaunch(&target);
                }
                return;
            }
            Err((error, damaged)) => {
                log::error!("the update was not installed: {error}");
                // A damaged download is fetched again; a sound one waits.
                if damaged {
                    discard(&staged.file);
                    keep::<Staged>(PENDING, None);
                }
            }
        }
    }
    if restart {
        platform::relaunch(&target);
    }
}

impl Updater {
    fn check_if_due(&mut self, cx: &mut Context<Self>) {
        if self.target.is_some() && due(crate::theme::load()[LAST_CHECK].as_u64(), now()) {
            self.check(cx);
        }
    }

    /// Look for a newer release, off the UI thread.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Checking | Stage::Downloading(..)) {
            return;
        }
        let _ = crate::theme::save(LAST_CHECK, serde_json::Value::from(now()));
        let before = std::mem::replace(&mut self.stage, Stage::Checking);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async { check_latest() }).await;
            let _ = this.update(cx, |this, cx| this.checked(found, before, cx));
        })
        .detach();
    }

    fn checked(&mut self, found: Result<Found, String>, before: Stage, cx: &mut Context<Self>) {
        // What is already downloaded, or half downloaded, stays on offer
        // when the check fails.
        let kept = self.staged.as_ref().filter(|staged| staged.file.is_file()).map(|staged| Stage::Downloaded(staged.version.clone()));
        let kept = kept.or_else(|| matches!(before, Stage::Paused(..)).then_some(before));
        match found {
            Ok(Found::Current) => {
                // The release was withdrawn: don't install it on quit.
                if let Some(staged) = self.staged.take() {
                    discard(&staged.file);
                    keep::<Staged>(PENDING, None);
                }
                self.stage = Stage::UpToDate;
            }
            Ok(Found::NoBuild(version)) => self.stage = kept.unwrap_or(Stage::NoBuild(version)),
            Ok(Found::Update(version)) => match kept {
                Some(Stage::Downloaded(have)) if have == version => {
                    self.stage = Stage::Downloaded(have);
                    cx.emit(Notice);
                }
                Some(Stage::Paused(have, percent)) if have == version => self.stage = Stage::Paused(have, percent),
                _ => {
                    self.stage = Stage::Available(version);
                    if auto_update() {
                        self.download(cx);
                    } else {
                        cx.emit(Notice);
                    }
                }
            },
            Err(reason) => self.stage = kept.unwrap_or(Stage::Failed(reason)),
        }
        cx.notify();
    }

    /// Download and verify the available or paused release, showing progress.
    pub fn download(&mut self, cx: &mut Context<Self>) {
        let (version, percent) = match &self.stage {
            Stage::Available(version) => (version.clone(), 0),
            Stage::Paused(version, percent) => (version.clone(), *percent),
            _ => return,
        };
        let Some(folder) = self.target.as_deref().and_then(platform::staging) else { return };
        self.stage = Stage::Downloading(version.clone(), percent);
        keep(PARTIAL, Some(&Partial { version: version.clone(), percent, paused: false }));
        self.stop = Arc::default();
        let stop = self.stop.clone();
        cx.notify();
        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<u8>();
        let wanted = version.clone();
        let task = cx.background_executor().spawn(async move {
            fetch(&key(), &wanted, &folder, &stop, |percent| {
                let _ = sender.unbounded_send(percent);
            })
        });
        cx.spawn(async move |this, cx| {
            // Ends when the download drops its sender.
            let mut last = percent;
            while let Some(percent) = receiver.next().await {
                last = percent;
                let _ = this.update(cx, |this, cx| {
                    this.stage = Stage::Downloading(version.clone(), percent);
                    cx.notify();
                });
            }
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    Ok(Outcome::Ready(staged)) => {
                        this.stage = Stage::Downloaded(staged.version.clone());
                        keep(PENDING, Some(&staged));
                        keep::<Partial>(PARTIAL, None);
                        this.staged = Some(staged);
                        cx.emit(Notice);
                    }
                    Ok(Outcome::Stopped(percent)) => {
                        keep(PARTIAL, Some(&Partial { version: version.clone(), percent, paused: true }));
                        this.stage = Stage::Paused(version, percent);
                    }
                    Err(reason) => {
                        keep(PARTIAL, Some(&Partial { version, percent: last, paused: false }));
                        this.stage = Stage::Failed(reason);
                        cx.emit(Notice);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stop the download, keeping what it has.
    pub fn pause(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    pub fn resume(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Paused(..)) {
            self.download(cx);
        }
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

/// Quit as Ctrl+Q does (asking about unsaved notes), then start again.
fn ask_restart(cx: &mut App) {
    RESTART.store(true, Ordering::SeqCst);
    cx.defer(crate::workspace::quit);
}

/// An ordinary Quit after a cancelled restart must only quit.
pub fn cancel_restart() {
    RESTART.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::io::BufRead;

    #[test]
    fn checks_at_most_once_a_day() {
        assert!(due(None, 100));
        assert!(!due(Some(100), 100 + DAY - 1));
        assert!(due(Some(100), 100 + DAY));
        assert!(due(Some(100), 50));
    }

    #[test]
    fn a_kept_download_must_be_newer_present_and_where_staged() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(".reze-update-new");
        fs::write(&file, b"new").unwrap();
        let staged = Staged { version: "9.0.0".into(), file, sums: vec![1], signature: vec![2] };
        assert!(usable(&staged, "0.8.0", folder.path()));
        assert!(!usable(&staged, "9.0.0", folder.path()));
        assert!(!usable(&staged, "0.8.0", Path::new("/elsewhere")));
        fs::remove_file(&staged.file).unwrap();
        assert!(!usable(&staged, "0.8.0", folder.path()));
    }

    #[test]
    fn the_0_9_beta_is_newer_than_every_0_8() {
        for current in ["0.8.0-beta.1", "0.8.0-beta.3", "0.8.0"] {
            assert!(newer_than("0.9.0-beta.1", current), "{current}");
        }
        assert!(newer_than("0.9.0-beta.2", "0.9.0-beta.1"));
        assert!(newer_than("0.9.0", "0.9.0-beta.1"));
        assert!(!newer_than("0.9.0-beta.1", "0.9.0-beta.1"));
    }

    fn throwaway() -> (Ed25519KeyPair, String) {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7u8; 32]).unwrap();
        let public = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, pair.public_key().as_ref());
        (pair, public)
    }

    #[test]
    fn only_a_release_with_this_builds_files_is_an_update() {
        let release = |names: &[&str]| {
            let assets: Vec<_> = names.iter().map(|name| serde_json::json!({ "name": name })).collect();
            serde_json::json!({ "tag_name": "v9.0.0", "assets": assets })
        };
        let name = platform::asset("9.0.0");
        let all = [name.as_str(), platform::SUMS, platform::SIGNATURE];
        assert_eq!(found(&release(&all), "0.8.0"), Ok(Found::Update("9.0.0".into())));
        assert_eq!(found(&release(&all[..1]), "0.8.0"), Ok(Found::NoBuild("9.0.0".into())));
        assert_eq!(found(&release(&all), "9.0.0"), Ok(Found::Current));
    }

    /// A one-file-at-a-time HTTP server on this machine, with ranges.
    fn serve(folder: PathBuf, ranges: Arc<std::sync::Mutex<Vec<u64>>>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = std::io::BufReader::new(&stream);
                let (mut request, mut line, mut from) = (String::new(), String::new(), 0u64);
                reader.read_line(&mut request).unwrap();
                while reader.read_line(&mut line).unwrap() > 2 {
                    if let Some(range) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = range.trim().trim_end_matches('-').parse().unwrap();
                        ranges.lock().unwrap().push(from);
                    }
                    line.clear();
                }
                let name = request.split(' ').nth(1).unwrap().trim_start_matches('/').to_owned();
                let mut stream = &stream;
                let _ = match fs::read(folder.join(name)) {
                    Ok(bytes) if from > 0 => {
                        let rest = &bytes[from as usize..];
                        write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\nConnection: close\r\n\r\n", rest.len(), bytes.len() - 1, bytes.len())
                            .and_then(|_| stream.write_all(rest))
                    }
                    Ok(bytes) => write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len())
                        .and_then(|_| stream.write_all(&bytes)),
                    Err(_) => write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                };
            }
        });
        url
    }

    /// The one test that sets the process's environment: a signed release on
    /// a local server is paused, resumed from where it stopped and verified;
    /// an altered or wrongly signed one is refused.
    #[test]
    fn a_download_pauses_resumes_and_is_verified() {
        let (server, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (pair, public) = throwaway();
        let name = platform::asset("9.9.9");
        let payload: Vec<u8> = (0..1_000_000u32).map(|n| (n % 251) as u8).collect();
        fs::write(server.path().join(&name), &payload).unwrap();
        let sums = format!("{}  {name}\n", update_core::sha256_file(&server.path().join(&name)).unwrap());
        fs::write(server.path().join(platform::SUMS), &sums).unwrap();
        fs::write(server.path().join(platform::SIGNATURE), pair.sign(sums.as_bytes()).as_ref()).unwrap();
        let ranges = Arc::new(std::sync::Mutex::new(Vec::new()));
        std::env::set_var("REZE_UPDATE_URL", serve(server.path().to_owned(), ranges.clone()));

        let stop = AtomicBool::new(false);
        let paused = fetch(&public, "9.9.9", work.path(), &stop, |percent| {
            if percent >= 30 {
                stop.store(true, Ordering::SeqCst);
            }
        });
        assert!(matches!(paused, Ok(Outcome::Stopped(percent)) if (30..100).contains(&percent)));
        let have = fs::metadata(part_path(work.path(), "9.9.9")).unwrap().len();
        assert!(have > 0 && have < payload.len() as u64);

        stop.store(false, Ordering::SeqCst);
        let mut first = None;
        let Ok(Outcome::Ready(staged)) = fetch(&public, "9.9.9", work.path(), &stop, |percent| {
            first.get_or_insert(percent);
        }) else {
            panic!("the download did not finish")
        };
        assert_eq!(*ranges.lock().unwrap(), [have]);
        assert!(first.unwrap() >= 30, "progress goes on, not from zero");
        assert_eq!(fs::read(&staged.file).unwrap(), payload);
        assert!(sound(&public, &staged).is_ok());

        // Not the release key; an old list offered as newer; altered bytes.
        assert!(sound(PUBLIC_KEY, &staged).is_err());
        let mut replayed = staged.clone();
        replayed.version = "10.0.0".into();
        assert!(sound(&public, &replayed).is_err());
        fs::write(&staged.file, b"altered").unwrap();
        assert!(sound(&public, &staged).is_err());
        assert!(fetch(PUBLIC_KEY, "9.9.9", work.path(), &stop, |_| {}).is_err());
        // A part that is wrong is deleted, not kept to fail forever.
        fs::remove_file(&staged.file).unwrap();
        fs::write(part_path(work.path(), "9.9.9"), vec![0u8; 100]).unwrap();
        assert!(fetch(&public, "9.9.9", work.path(), &stop, |_| {}).is_err());
        assert!(!part_path(work.path(), "9.9.9").exists());
        std::env::remove_var("REZE_UPDATE_URL");
    }
}
