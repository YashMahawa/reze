//! Cloud MCP is opt-in. The main run loop owns the link, its processes and
//! its listeners. Worker threads only read pipes for one generation.
use crate::i18n::tr;
#[cfg(target_os = "macos")]
use objc2::{rc::Retained, MainThreadMarker};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSRunLoop, NSTimer};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The port a named tunnel's public hostname points at.
pub(crate) const NAMED_PORT: u16 = 8765;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Quick,
    Named,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Status {
    Off,
    /// A step to show, and its progress (0–1) when it is measurable.
    Starting(String, Option<f64>),
    /// `url` is the MCP endpoint, ending in /mcp.
    Online {
        url: String,
    },
    Failed(String),
}

#[derive(Default)]
struct State {
    status: Option<Status>,
    generation: u64,
    children: Vec<Child>,
    reapers: Vec<std::thread::JoinHandle<()>>,
    #[cfg(target_os = "macos")]
    timer: Option<Retained<NSTimer>>,
    sender: Option<mpsc::Sender<Event>>,
    named_host: Option<String>,
    waiting: Option<Waiting>,
    last_error: String,
    /// The quick-tunnel address, until its first connection registers.
    pending_url: Option<String>,
    listeners: Vec<Box<dyn Fn(&Status) -> bool>>,
    /// The link started Live Agent Access itself (the person had it off), so
    /// the link must stop it again when it ends.
    owns_bridge: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub(crate) fn status() -> Status {
    STATE.with(|state| state.borrow().status.clone().unwrap_or(Status::Off))
}

/// Call `listener` on every status change while it returns true.
pub(crate) fn subscribe(listener: impl Fn(&Status) -> bool + 'static) {
    STATE.with(|state| state.borrow_mut().listeners.push(Box::new(listener)));
}

fn set_status(status: Status) {
    let listeners = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.status = Some(status.clone());
        std::mem::take(&mut state.listeners)
    });
    let kept: Vec<_> = listeners.into_iter().filter(|listener| listener(&status)).collect();
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let added = std::mem::take(&mut state.listeners);
        state.listeners = kept;
        state.listeners.extend(added);
    });
}

// ── Settings and secrets ───────────────────────────────────────────────────

/// A single settings read for the page. Keep both secrets out of the snapshot.
pub(crate) struct SettingsSnapshot {
    pub mode: Mode,
    pub hostname: String,
    pub token_in_link: bool,
    pub expired_quick_url: Option<String>,
    pub has_tunnel_token: bool,
    pub status: Status,
}

pub fn snapshot_for_settings() -> SettingsSnapshot {
    let settings = crate::theme::load();
    let status = status();
    SettingsSnapshot {
        mode: saved_mode(&settings),
        hostname: settings["cloudHostname"].as_str().unwrap_or_default().to_owned(),
        token_in_link: settings["cloudTokenInLink"].as_bool().unwrap_or(true),
        expired_quick_url: expired_url(&settings, &status),
        has_tunnel_token: has_tunnel_token(),
        status,
    }
}

fn saved_mode(settings: &serde_json::Value) -> Mode {
    if settings["cloudMode"] == "named" {
        Mode::Named
    } else {
        Mode::Quick
    }
}

pub(crate) fn mode() -> Mode {
    saved_mode(&crate::theme::load())
}

pub(crate) fn set_mode(mode: Mode) {
    let _ = crate::theme::save("cloudMode", if mode == Mode::Named { "named" } else { "quick" }.into());
}

pub(crate) fn hostname() -> String {
    crate::theme::load()["cloudHostname"].as_str().unwrap_or_default().to_owned()
}

pub(crate) fn set_hostname(host: &str) {
    let host = host
        .trim()
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let _ = crate::theme::save("cloudHostname", host.into());
}

pub(crate) fn token_in_link() -> bool {
    crate::theme::load()["cloudTokenInLink"].as_bool().unwrap_or(true)
}

pub(crate) fn set_token_in_link(on: bool) {
    let _ = crate::theme::save("cloudTokenInLink", on.into());
}

pub(crate) fn expired_quick_url() -> Option<String> {
    expired_url(&crate::theme::load(), &status())
}

fn expired_url(settings: &serde_json::Value, status: &Status) -> Option<String> {
    let url = settings["cloudQuickUrl"].as_str()?;
    (!url.is_empty() && *status == Status::Off).then(|| url.to_owned())
}

fn remember_quick_url(url: &str) {
    let _ = crate::theme::save("cloudQuickUrl", url.into());
}

pub(crate) fn share_link(url: &str) -> String {
    if token_in_link() {
        if let Ok(token) = token() {
            let base = url.trim_end_matches('/').trim_end_matches("/mcp");
            return format!("{base}/s/{token}/mcp");
        }
    }
    url.to_owned()
}

/// A plain DNS hostname (what the MCP server's --public-host accepts).
pub(crate) fn valid_hostname(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    host.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
        && labels
            .last()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_lowercase()))
}

fn private_dir() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = crate::theme::config_dir()
        .ok_or(std::io::ErrorKind::NotFound)?
        .join("cloud-mcp");
    if dir.is_symlink() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

fn write_secret(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let temp = path.with_extension(format!("{}.tmp", random_token()?));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&temp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}

fn random_token() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        bytes,
    ))
}

fn token_path() -> std::io::Result<PathBuf> {
    Ok(private_dir()?.join("token"))
}

/// The access token every request must carry; made on first use and kept,
/// so pasted agent configs stay valid until it is replaced.
pub(crate) fn token() -> std::io::Result<String> {
    let path = token_path()?;
    match std::fs::read_to_string(&path) {
        Ok(text) if text.trim().len() >= 32 => Ok(text.trim().to_owned()),
        _ => {
            let token = random_token()?;
            write_secret(&path, &token)?;
            Ok(token)
        }
    }
}

/// Replace the token: every agent configured with the old one loses access.
pub(crate) fn new_token() -> std::io::Result<String> {
    let token = random_token()?;
    write_secret(&token_path()?, &token)?;
    Ok(token)
}

fn tunnel_token_path() -> std::io::Result<PathBuf> {
    Ok(private_dir()?.join("tunnel-token"))
}

pub(crate) fn has_tunnel_token() -> bool {
    tunnel_token_path()
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|text| !text.trim().is_empty())
}

pub(crate) fn set_tunnel_token(text: &str) -> std::io::Result<()> {
    // The dashboard shows `cloudflared … run --token TOKEN`; keep the token.
    let token = text.split_whitespace().last().unwrap_or_default();
    write_secret(&tunnel_token_path()?, token)
}

// Mirror desktop/cloudflared_setup.py, including its private install path.
fn cloudflared_candidates() -> Vec<PathBuf> {
    let search = std::env::var_os("SUPERMD_CLOUDFLARED_SEARCH_PATH")
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let mut paths: Vec<_> = std::env::split_paths(&search)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("cloudflared"))
        .collect();
    if let Some(home) = std::env::home_dir() {
        paths.push(home.join(".local/bin/cloudflared"));
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        paths.push(data.join("super-md/bin/cloudflared"));
    }
    paths
}

pub(crate) fn cloudflared() -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::getuid() };
    let trusted = |meta: &std::fs::Metadata| meta.uid() == uid || meta.uid() == 0;
    cloudflared_candidates().into_iter().find(|path| {
        let Ok(target) = path.canonicalize() else { return false };
        target
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().starts_with(b"cloudflared"))
            && path.symlink_metadata().is_ok_and(|meta| trusted(&meta))
            && target
                .metadata()
                .is_ok_and(|meta| meta.is_file() && trusted(&meta) && meta.mode() & 0o022 == 0 && meta.mode() & 0o111 != 0)
    })
}

// ── Processes ──────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Installer,
    Server,
    Tunnel,
}

/// Seconds between cloudflared's first registered connection and public
/// DNS answering for a new trycloudflare.com name (measured under 1.5 s).
/// Showing the link earlier invites a resolver to cache "no such host".
const QUICK_DNS_DELAY: Duration = Duration::from_millis(2500);
/// How long a quick tunnel may take to get an address and connect.
const QUICK_TUNNEL_TIMEOUT: Duration = Duration::from_secs(45);

/// The public quick-tunnel address in a cloudflared log line.
pub(crate) fn quick_tunnel_url(line: &str) -> Option<String> {
    let at = line.find("https://")?;
    let candidate: String = line[at..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '.' | '-'))
        .collect();
    let host = candidate.strip_prefix("https://")?.trim_end_matches('/');
    let name = host.strip_suffix(".trycloudflare.com")?;
    (!name.is_empty() && name != "api" && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| format!("https://{host}"))
}

fn spawn(mut command: Command, stdout: bool) -> std::io::Result<Child> {
    command
        .stdin(Stdio::null())
        .stdout(if stdout { Stdio::piped() } else { Stdio::null() })
        .stderr(Stdio::piped());
    // Include any subprocesses of the bundled CLI in the same stop request.
    command.process_group(0).spawn()
}

enum Waiting {
    Server(Instant, PathBuf),
    Tunnel(Instant),
    Dns(Instant, String),
}

enum Event {
    Line(Source, String),
    Exit(Source),
    Installed(String),
}

fn watch(mut child: Child, source: Source) {
    let tx = STATE.with(|s| s.borrow().sender.clone().unwrap());
    let stderr = child.stderr.take().unwrap();
    let stdout = child.stdout.take();
    STATE.with(|s| s.borrow_mut().children.push(child));
    std::thread::spawn(move || {
        // Drain both installer pipes concurrently, delivering its final JSON
        // after all progress events, even if stdout closes first.
        let reply = stdout.map(|mut pipe| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = pipe.read_to_string(&mut text);
                text
            })
        });
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if tx.send(Event::Line(source, line)).is_err() {
                return;
            }
        }
        let _ = tx.send(match reply {
            Some(reply) => Event::Installed(reply.join().unwrap_or_default()),
            None => Event::Exit(source),
        });
    });
}

#[cfg(target_os = "macos")]
fn poll(generation: u64, events: mpsc::Receiver<Event>) -> Retained<NSTimer> {
    let block = block2::RcBlock::new(move |_: std::ptr::NonNull<NSTimer>| {
        drain(generation, &events);
    });
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(0.06, true, &block);
        NSRunLoop::mainRunLoop().addTimer_forMode(&timer, objc2_foundation::NSDefaultRunLoopMode);
        timer
    }
}

fn current(generation: u64) -> bool {
    STATE.with(|state| state.borrow().generation == generation)
}

fn drain(generation: u64, events: &mpsc::Receiver<Event>) {
    for event in events.try_iter().take(128) {
        if !current(generation) {
            return;
        }
        match event {
            Event::Line(source, line) => on_line(generation, source, &line),
            Event::Exit(source) => on_exit(generation, source),
            Event::Installed(text) => installed(generation, &text),
        }
    }
    if !current(generation) {
        return;
    }
    let elapsed = STATE.with(|s| {
        let mut state = s.borrow_mut();
        let deadline = match state.waiting.as_ref()? {
            Waiting::Server(at, _) | Waiting::Tunnel(at) | Waiting::Dns(at, _) => *at,
        };
        if Instant::now() >= deadline {
            state.waiting.take()
        } else {
            None
        }
    });
    match elapsed {
        Some(Waiting::Server(..)) => fail(tr("The MCP server did not start in time.")),
        Some(Waiting::Tunnel(_)) => {
            let detail = STATE.with(|s| s.borrow().last_error.clone());
            fail(readable_tunnel_error(&detail).unwrap_or_else(|| tr("Cloudflare did not answer in time. Try again.")));
        }
        Some(Waiting::Dns(_, url)) => {
            remember_quick_url(&url);
            set_status(Status::Online {
                url: format!("{url}/mcp"),
            });
        }
        None => {}
    }
}

fn on_line(generation: u64, source: Source, line: &str) {
    if !current(generation) {
        return;
    }
    if source == Source::Installer {
        let mut parts = line.split_whitespace();
        let (Some("progress"), Some(done), Some(total)) = (parts.next(), parts.next(), parts.next()) else {
            return;
        };
        let (Ok(done), Ok(total)) = (done.parse::<u64>(), total.parse::<u64>()) else {
            return;
        };
        let text = if total > 0 {
            tr("Downloading cloudflared: {done} of {total} MB").replace("{total}", &megabytes(total))
        } else {
            tr("Downloading cloudflared: {done} MB")
        };
        return set_status(Status::Starting(
            text.replace("{done}", &megabytes(done)),
            (total > 0).then(|| done as f64 / total as f64),
        ));
    }
    if source == Source::Server {
        if let Some(port) = line
            .strip_prefix("reze-tunnel-port ")
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|p| *p != 0)
        {
            let path = STATE.with(|s| {
                let mut state = s.borrow_mut();
                match &state.waiting {
                    Some(Waiting::Server(_, path)) => {
                        let path = path.clone();
                        state.waiting = None;
                        Some(path)
                    }
                    _ => None,
                }
            });
            if let Some(path) = path {
                start_tunnel(generation, &path, port);
            }
            return;
        }
        if line.contains("setting up the MCP runtime") {
            return set_status(Status::Starting(tr("Setting up the MCP runtime (first time only)…"), None));
        }
    }
    let lower = line.to_ascii_lowercase();
    if lower.contains("error")
        || lower.contains(" err ")
        || line.starts_with("Reze MCP server:")
        || line.starts_with("Super MD MCP server:")
        || line.starts_with("super-md:")
        || line.starts_with("reze:")
    {
        let clean = line.split_once(" ERR ").map_or(line, |(_, rest)| rest).trim();
        STATE.with(|state| state.borrow_mut().last_error = clean.chars().take(240).collect());
    }
    if source != Source::Tunnel || matches!(status(), Status::Online { .. }) {
        return;
    }
    // Reconnects can repeat both the URL and the registration line.
    // Once DNS is settling they must not postpone publication.
    if STATE.with(|s| matches!(s.borrow().waiting, Some(Waiting::Dns(..)))) {
        return;
    }
    let registered = line.contains("Registered tunnel connection");
    if let Some(host) = STATE.with(|s| s.borrow().named_host.clone()) {
        if registered {
            set_status(Status::Online {
                url: format!("https://{host}/mcp"),
            });
        }
    } else if registered {
        if let Some(url) = STATE.with(|s| s.borrow_mut().pending_url.take()) {
            STATE.with(|s| s.borrow_mut().waiting = Some(Waiting::Dns(Instant::now() + QUICK_DNS_DELAY, url)));
            set_status(Status::Starting(tr("Publishing the link…"), Some(0.92)));
        }
    } else if let Some(url) = quick_tunnel_url(line) {
        STATE.with(|s| {
            s.borrow_mut().pending_url.get_or_insert(url);
        });
        set_status(Status::Starting(tr("Connecting to Cloudflare…"), Some(0.8)));
    }
}

fn on_exit(generation: u64, source: Source) {
    if !current(generation) {
        return;
    }
    let detail = STATE.with(|state| state.borrow().last_error.clone());
    let message = match source {
        Source::Installer => return,
        Source::Server => tr("The Reze MCP server stopped."),
        Source::Tunnel => tr("cloudflared stopped."),
    };
    fail(match (source, readable_tunnel_error(&detail)) {
        (Source::Tunnel, Some(reason)) => reason.to_owned(),
        _ if detail.is_empty() => message.to_owned(),
        _ => format!("{message} {detail}"),
    });
}

/// A plain-language reason for common cloudflared failures.
pub(crate) fn readable_tunnel_error(detail: &str) -> Option<String> {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("429") || lower.contains("too many requests") {
        Some(tr(
            "Cloudflare is limiting new quick tunnels from this network. Wait a few minutes and try again.",
        ))
    } else if [
        "no such host",
        "network is unreachable",
        "dial tcp",
        "i/o timeout",
        "connection refused",
        "failed to request quick tunnel",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
    {
        Some(tr(
            "Could not reach Cloudflare. Check your internet connection and try again.",
        ))
    } else {
        None
    }
}

fn stop_processes() {
    let children = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.generation += 1;
        #[cfg(target_os = "macos")]
        if let Some(timer) = state.timer.take() {
            timer.invalidate();
        }
        state.sender = None;
        state.waiting = None;
        state.pending_url = None;
        std::mem::take(&mut state.children)
    });
    for mut child in children {
        // Give cloudflared a chance to unregister. Do not block the run loop
        // during a restart, but retain the cleanup handles through app quit.
        let group = -(child.id() as libc::pid_t);
        unsafe {
            libc::kill(group, libc::SIGTERM);
        }
        let reaper = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            unsafe {
                libc::kill(group, libc::SIGKILL);
            }
            let _ = child.wait();
        });
        STATE.with(|s| {
            let mut state = s.borrow_mut();
            state.reapers.retain(|handle| !handle.is_finished());
            state.reapers.push(reaper);
        });
    }
}

pub(crate) fn shutdown() {
    stop();
    let reapers = STATE.with(|s| std::mem::take(&mut s.borrow_mut().reapers));
    for handle in reapers {
        let _ = handle.join();
    }
}

/// Stop and forget the link: the person ended it on purpose.
pub(crate) fn stop_by_user() {
    remember_quick_url("");
    stop();
}

/// Stop both processes (also on quit, when the link is remembered as gone).
pub(crate) fn stop() {
    stop_processes();
    release_bridge();
    if status() != Status::Off {
        set_status(Status::Off);
    }
}

fn fail(message: String) {
    stop_processes();
    release_bridge();
    set_status(Status::Failed(message));
}

/// Start the local bridge for the link without turning the person's Live
/// Agent Access setting on. Returns whether the link now owns the bridge.
fn claim_bridge_with(running: bool, enable: impl FnOnce() -> Result<(), String>) -> Result<bool, String> {
    if running {
        return Ok(false);
    }
    enable().map(|()| true)
}

/// A bridge the link started stops with the link, unless the person has since
/// turned Live Agent Access on themselves. Its discovery token goes with it.
fn release_bridge_with(owned: bool, user_enabled: bool, stop: impl FnOnce()) {
    if owned && !user_enabled {
        stop();
    }
}

fn release_bridge() {
    let owned = STATE.with(|state| std::mem::take(&mut state.borrow_mut().owns_bridge));
    #[cfg(target_os = "macos")]
    release_bridge_with(owned, crate::theme::agent_access(), crate::agent_bridge::stop);
    #[cfg(not(target_os = "macos"))]
    debug_assert!(!owned);
}

#[cfg(target_os = "macos")]
pub(crate) fn start() {
    MainThreadMarker::new().expect("AppKit main thread");
    stop_processes();
    release_bridge();
    let generation = STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.last_error.clear();
        state.named_host = (mode() == Mode::Named).then(hostname);
        state.generation
    });
    if STATE.with(|s| {
        s.borrow()
            .named_host
            .as_ref()
            .is_some_and(|host| !valid_hostname(host) || !has_tunnel_token())
    }) {
        return fail(tr("Enter the tunnel's public hostname and token first."));
    }
    let Some(launcher) = crate::agent_clients::launcher_path() else {
        return fail(tr(
            "The reze command was not found. Install Reze with its command-line tools first.",
        ));
    };
    let (tx, rx) = mpsc::channel();
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.sender = Some(tx);
        state.timer = Some(poll(generation, rx));
    });
    set_status(Status::Starting(tr("Checking cloudflared…"), Some(0.05)));
    if current(generation) {
        match cloudflared() {
            Some(path) => start_server(generation, launcher, path),
            None => install_cloudflared(generation, launcher),
        }
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.0}", bytes as f64 / 1_048_576.0)
}

// The bundled CLI downloads and checks the official Darwin archive.
fn install_cloudflared(generation: u64, launcher: PathBuf) {
    set_status(Status::Starting(tr("Downloading cloudflared from Cloudflare…"), Some(0.0)));
    if !current(generation) {
        return;
    }
    let mut command = Command::new(launcher);
    command.args(["agent", "cloudflared", "--install", "--progress"]);
    match spawn(command, true) {
        Ok(child) => watch(child, Source::Installer),
        Err(error) => fail(tr("Could not start the cloudflared installer: {error}").replace("{error}", &error.to_string())),
    }
}

fn installed(generation: u64, text: &str) {
    let reply: serde_json::Value = serde_json::from_str(text.trim()).unwrap_or_default();
    if reply["ok"] == true {
        if let (Some(path), Some(launcher)) = (reply["path"].as_str(), crate::agent_clients::launcher_path()) {
            STATE.with(|s| {
                s.borrow_mut()
                    .children
                    .retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_))))
            });
            return start_server(generation, launcher, PathBuf::from(path));
        }
    }
    fail(match reply["error"]["message"].as_str() {
        Some(message) => tr("Could not install cloudflared: {reason}").replace("{reason}", message),
        None => tr("Could not install cloudflared. Check your internet connection and try again."),
    });
}

fn start_server(generation: u64, launcher: PathBuf, cloudflared: PathBuf) {
    set_status(Status::Starting(tr("Starting the MCP server…"), Some(0.3)));
    if !current(generation) {
        return;
    }
    #[cfg(target_os = "macos")]
    match claim_bridge_with(crate::agent_bridge::is_running(), crate::agent_bridge::start) {
        Ok(owned) => STATE.with(|s| s.borrow_mut().owns_bridge = owned),
        Err(error) => return fail(tr("Live Agent Access could not start: {error}").replace("{error}", &error)),
    }
    let token_file = match token().and_then(|_| token_path()) {
        Ok(path) => path,
        Err(error) => return fail(tr("Could not start the MCP server: {error}").replace("{error}", &error.to_string())),
    };
    let host = STATE.with(|s| s.borrow().named_host.clone());
    let port = if host.is_some() { NAMED_PORT } else { 0 };
    let mut server = Command::new(launcher);
    server.args([
        "agent",
        "mcp",
        "--transport",
        "streamable-http",
        "--host",
        "127.0.0.1",
        "--tunnel",
        "--report-tunnel-port",
    ]);
    if token_in_link() {
        server.arg("--path-token");
    }
    server.arg("--port").arg(port.to_string()).arg("--token-file").arg(token_file);
    server.arg("--live-sessions-dir").arg(crate::agent_clients::sessions_dir());
    if let Some(host) = host {
        server.arg("--public-host").arg(host);
    }
    match spawn(server, false) {
        Ok(child) => {
            STATE.with(|s| {
                s.borrow_mut().waiting = Some(Waiting::Server(Instant::now() + Duration::from_secs(300), cloudflared))
            });
            watch(child, Source::Server);
        }
        Err(error) => fail(tr("Could not start the MCP server: {error}").replace("{error}", &error.to_string())),
    }
}

fn start_tunnel(generation: u64, cloudflared: &Path, port: u16) {
    set_status(Status::Starting(tr("Opening the Cloudflare tunnel…"), Some(0.55)));
    if !current(generation) {
        return;
    }
    let named = STATE.with(|s| s.borrow().named_host.is_some());
    let mut command = Command::new(cloudflared);
    command.args(["tunnel", "--no-autoupdate", "--config", "/dev/null"]);
    if named {
        let token = tunnel_token_path().and_then(std::fs::read_to_string).unwrap_or_default();
        if token.trim().is_empty() {
            return fail(tr("Enter the tunnel's public hostname and token first."));
        }
        command.arg("run").env("TUNNEL_TOKEN", token.trim());
    } else {
        let origin = format!("127.0.0.1:{port}");
        command
            .arg("--url")
            .arg(format!("http://{origin}"))
            .arg("--http-host-header")
            .arg(origin);
    }
    match spawn(command, false) {
        Ok(child) => {
            watch(child, Source::Tunnel);
            if !named {
                STATE.with(|s| s.borrow_mut().waiting = Some(Waiting::Tunnel(Instant::now() + QUICK_TUNNEL_TIMEOUT)));
            }
        }
        Err(error) => fail(tr("Could not start cloudflared: {error}").replace("{error}", &error.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_and_secrets_round_trip_in_a_private_folder() {
        use std::os::unix::fs::PermissionsExt;
        // A separate process keeps the config override private to this test.
        if std::env::var_os("REZE_CLOUD_SETTINGS_TEST").is_none() {
            let dir = tempfile::tempdir().unwrap();
            let result = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "cloud_mcp::tests::settings_and_secrets_round_trip_in_a_private_folder",
                ])
                .env("REZE_CONFIG_DIR", dir.path())
                .env("REZE_CLOUD_SETTINGS_TEST", "1")
                .status()
                .unwrap();
            assert!(result.success());
            assert!(dir.path().join("cloud-mcp/token").is_file());
            return;
        }
        let initial = snapshot_for_settings();
        assert_eq!(initial.mode, Mode::Quick);
        assert!(initial.token_in_link && !initial.has_tunnel_token);
        assert!(!token_path().unwrap().exists());
        let url = "https://notes.example.com/mcp";
        let first = token().unwrap();
        assert_eq!(share_link(url), format!("https://notes.example.com/s/{first}/mcp"));
        assert_ne!(new_token().unwrap(), first);
        set_token_in_link(false);
        assert_eq!(share_link(url), url);
        set_mode(Mode::Named);
        set_hostname(" https://Notes.Example.Com/ ");
        set_tunnel_token("cloudflared tunnel run --token example-secret").unwrap();
        let saved = snapshot_for_settings();
        assert_eq!(saved.mode, Mode::Named);
        assert_eq!(saved.hostname, "notes.example.com");
        assert!(saved.has_tunnel_token && !saved.token_in_link);
        assert_eq!(
            std::fs::read_to_string(tunnel_token_path().unwrap()).unwrap(),
            "example-secret"
        );
        let permissions = |path: PathBuf| path.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(permissions(private_dir().unwrap()), 0o700);
        for path in [token_path().unwrap(), tunnel_token_path().unwrap()] {
            assert_eq!(permissions(path), 0o600);
        }
        let json = crate::theme::load().to_string();
        assert!(!json.contains("example-secret") && !json.contains(&token().unwrap()));
        remember_quick_url("https://test.trycloudflare.com");
        stop();
        assert_eq!(expired_quick_url().as_deref(), Some("https://test.trycloudflare.com"));
        stop_by_user();
        assert_eq!(expired_quick_url(), None);
    }

    #[test]
    fn repeated_registration_does_not_reset_the_dns_delay() {
        let generation = STATE.with(|s| s.borrow().generation);
        on_line(generation, Source::Tunnel, "https://first.trycloudflare.com");
        on_line(generation, Source::Tunnel, "Registered tunnel connection");
        on_line(generation, Source::Server, "reze-tunnel-port 12345");
        on_line(generation, Source::Tunnel, "https://second.trycloudflare.com");
        on_line(generation, Source::Tunnel, "Registered tunnel connection");
        STATE.with(|s| {
            assert!(matches!(&s.borrow().waiting,
            Some(Waiting::Dns(_, url)) if url == "https://first.trycloudflare.com"))
        });
        stop();
        on_exit(generation, Source::Server);
        assert_eq!(status(), Status::Off);
    }

    #[test]
    fn shutdown_reaps_the_child_and_closes_its_pipe() {
        let (tx, events) = mpsc::channel();
        STATE.with(|s| s.borrow_mut().sender = Some(tx));
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "echo ready >&2; exec sleep 30"]);
        let child = spawn(command, false).unwrap();
        watch(child, Source::Tunnel);
        let ready = events.recv_timeout(Duration::from_secs(5));
        shutdown();
        assert!(matches!(ready, Ok(Event::Line(Source::Tunnel, line)) if line == "ready"));
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(5)),
            Ok(Event::Exit(Source::Tunnel))
        ));
        STATE.with(|s| {
            let state = s.borrow();
            assert!(state.children.is_empty() && state.reapers.is_empty());
        });
    }

    #[test]
    fn only_the_current_run_notifies_subscribers() {
        let generation = STATE.with(|s| {
            let mut state = s.borrow_mut();
            state.named_host = Some("notes.example.com".into());
            state.generation
        });
        let (tx, events) = mpsc::channel();
        let (updates, received) = mpsc::channel();
        subscribe(move |status| {
            updates.send(status.clone()).unwrap();
            false
        });
        tx.send(Event::Line(Source::Tunnel, "Registered tunnel connection".into()))
            .unwrap();
        drain(generation, &events);
        assert_eq!(
            received.try_recv().unwrap(),
            Status::Online {
                url: "https://notes.example.com/mcp".into()
            }
        );
        stop();
        assert!(received.try_recv().is_err());
        tx.send(Event::Exit(Source::Server)).unwrap();
        drain(generation, &events);
        assert_eq!(status(), Status::Off);
    }

    #[test]
    fn finds_the_quick_tunnel_address() {
        let line = "2026-12-05T06:00:00Z INF |  https://able-baker-charlie.trycloudflare.com                    |";
        assert_eq!(
            quick_tunnel_url(line).as_deref(),
            Some("https://able-baker-charlie.trycloudflare.com")
        );
        assert_eq!(
            quick_tunnel_url("INF Requesting new quick Tunnel on https://api.trycloudflare.com..."),
            None
        );
        assert_eq!(quick_tunnel_url("see https://developers.cloudflare.com/cloudflare-one"), None);
        assert_eq!(quick_tunnel_url("https://evil.trycloudflare.com.example.org"), None);
    }

    #[test]
    fn the_link_stops_only_the_bridge_it_started() {
        use std::cell::Cell;
        // Off before the link: the link starts it, owns it, and stops it.
        let started = Cell::new(false);
        let owned = claim_bridge_with(false, || {
            started.set(true);
            Ok(())
        });
        assert_eq!(owned, Ok(true));
        assert!(started.get());
        let stopped = Cell::new(false);
        release_bridge_with(true, false, || stopped.set(true));
        assert!(stopped.get(), "ending the link revokes the bridge token it created");
        // Already on (the person's choice): the link neither owns nor stops it.
        assert_eq!(
            claim_bridge_with(true, || panic!("must not restart a running bridge")),
            Ok(false)
        );
        release_bridge_with(false, true, || panic!("must not stop the person's bridge"));
        // The person turned it on while the link ran: it stays on.
        release_bridge_with(true, true, || panic!("must not stop a bridge the person enabled"));
        assert_eq!(claim_bridge_with(false, || Err("no".into())), Err("no".to_owned()));
    }

    #[test]
    fn cloudflared_failures_read_plainly() {
        let offline = "failed to request quick Tunnel: Post \"https://api.trycloudflare.com/tunnel\": dial tcp: lookup api.trycloudflare.com: no such host";
        assert!(readable_tunnel_error(offline).is_some_and(|text| text.contains("internet")));
        assert!(readable_tunnel_error("429 Too Many Requests").is_some_and(|text| text.contains("minutes")));
        assert_eq!(readable_tunnel_error("some other problem"), None);
    }

    #[test]
    fn hostnames_are_plain_dns_names() {
        assert!(valid_hostname("notes.example.com"));
        assert!(valid_hostname("a-b.c.example.co"));
        for bad in [
            "",
            "localhost",
            "notes.example.com/mcp",
            "-a.example.com",
            "a..com",
            "Notes.Example.com",
            "x.c0m",
        ] {
            assert!(!valid_hostname(bad), "{bad}");
        }
    }
}
