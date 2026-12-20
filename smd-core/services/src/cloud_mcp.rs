//! Cloud MCP is opt-in. The main run loop owns the link, its processes and
//! its listeners. Worker threads only read pipes for one generation.
use crate::{
    agent_bridge,
    platform::{get, tr},
    private,
};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The port a named tunnel's public hostname points at.
pub const NAMED_PORT: u16 = 8765;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Quick,
    Named,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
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

pub fn status() -> Status {
    STATE.with(|state| state.borrow().status.clone().unwrap_or(Status::Off))
}

/// Call `listener` on every status change while it returns true.
pub fn subscribe(listener: impl Fn(&Status) -> bool + 'static) {
    STATE.with(|state| state.borrow_mut().listeners.push(Box::new(listener)));
}

fn set_status(status: Status) {
    let listeners = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.status = Some(status.clone());
        std::mem::take(&mut state.listeners)
    });
    let kept: Vec<_> = listeners
        .into_iter()
        .filter(|listener| listener(&status))
        .collect();
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        let added = std::mem::take(&mut state.listeners);
        state.listeners = kept;
        state.listeners.extend(added);
    });
}

// ── Settings and secrets ───────────────────────────────────────────────────

/// A single settings read for the page. Keep both secrets out of the snapshot.
pub struct SettingsSnapshot {
    pub mode: Mode,
    pub hostname: String,
    pub token_in_link: bool,
    pub expired_quick_url: Option<String>,
    pub has_tunnel_token: bool,
    pub status: Status,
}

pub fn snapshot_for_settings() -> SettingsSnapshot {
    let settings = (get().load)();
    let status = status();
    SettingsSnapshot {
        mode: saved_mode(&settings),
        hostname: settings["cloudHostname"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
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

pub fn mode() -> Mode {
    saved_mode(&(get().load)())
}

pub fn set_mode(mode: Mode) {
    let _ = (get().save)(
        "cloudMode",
        if mode == Mode::Named {
            "named"
        } else {
            "quick"
        }
        .into(),
    );
}

pub fn hostname() -> String {
    (get().load)()["cloudHostname"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

pub fn set_hostname(host: &str) {
    let host = host
        .trim()
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .to_ascii_lowercase();
    let _ = (get().save)("cloudHostname", host.into());
}

pub fn token_in_link() -> bool {
    (get().load)()["cloudTokenInLink"].as_bool().unwrap_or(true)
}

pub fn set_token_in_link(on: bool) {
    let _ = (get().save)("cloudTokenInLink", on.into());
}

pub fn expired_quick_url() -> Option<String> {
    expired_url(&(get().load)(), &status())
}

fn expired_url(settings: &serde_json::Value, status: &Status) -> Option<String> {
    let url = settings["cloudQuickUrl"].as_str()?;
    (!url.is_empty() && *status == Status::Off).then(|| url.to_owned())
}

fn remember_quick_url(url: &str) {
    let _ = (get().save)("cloudQuickUrl", url.into());
}

pub fn connector_url(url: &str, token: &str) -> String {
    let base = url.trim_end_matches('/').trim_end_matches("/mcp");
    format!("{base}/s/{token}/mcp")
}

pub fn share_link(url: &str) -> String {
    if token_in_link() {
        if let Ok(token) = token() {
            return connector_url(url, &token);
        }
    }
    url.to_owned()
}

/// A plain DNS hostname (what the MCP server's --public-host accepts).
pub fn valid_hostname(host: &str) -> bool {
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
    let platform = get();
    let base = if cfg!(target_os = "macos") {
        platform
            .config_dir
            .as_ref()
            .ok_or(std::io::ErrorKind::NotFound)?
    } else {
        &platform.data_dir
    };
    let dir = base.join("cloud-mcp");
    private::directory(&dir)?;
    Ok(dir)
}

fn random_token() -> std::io::Result<String> {
    use base64::Engine;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(private::random::<32>()?))
}

fn token_path() -> std::io::Result<PathBuf> {
    Ok(private_dir()?.join("token"))
}

/// The access token every request must carry; made on first use and kept,
/// so pasted agent configs stay valid until it is replaced.
pub fn token() -> std::io::Result<String> {
    let path = token_path()?;
    match std::fs::read_to_string(&path) {
        Ok(text) if text.trim().len() >= 32 => Ok(text.trim().to_owned()),
        _ => {
            let token = random_token()?;
            private::write(&path, &token)?;
            Ok(token)
        }
    }
}

/// Replace the token: every agent configured with the old one loses access.
pub fn new_token() -> std::io::Result<String> {
    let token = random_token()?;
    private::write(&token_path()?, &token)?;
    Ok(token)
}

fn tunnel_token_path() -> std::io::Result<PathBuf> {
    Ok(private_dir()?.join("tunnel-token"))
}

pub fn has_tunnel_token() -> bool {
    tunnel_token_path()
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|text| !text.trim().is_empty())
}

pub fn set_tunnel_token(text: &str) -> std::io::Result<()> {
    // The dashboard shows `cloudflared … run --token TOKEN`; keep the token.
    let token = text.split_whitespace().last().unwrap_or_default();
    private::write(&tunnel_token_path()?, token)
}

// Mirror desktop/cloudflared_setup.py, including its private install path.
fn cloudflared_candidates(data_dir: &Path) -> Vec<PathBuf> {
    let search = std::env::var_os("SUPERMD_CLOUDFLARED_SEARCH_PATH")
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let name = if cfg!(windows) {
        "cloudflared.exe"
    } else {
        "cloudflared"
    };
    let mut paths: Vec<_> = std::env::split_paths(&search)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .collect();
    if let Some(home) = std::env::home_dir() {
        paths.push(home.join(".local/bin").join(name));
        if cfg!(target_os = "macos") {
            let data = std::env::var_os("XDG_DATA_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local/share"));
            paths.push(data.join("super-md/bin").join(name));
        }
    }
    if cfg!(windows) {
        // Where desktop/cloudflared_setup.py installs it on Windows.
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            paths.push(local.join("Super MD").join("bin").join(name));
        }
    }
    paths.push(data_dir.join("bin").join(name));
    paths
}

pub fn cloudflared() -> Option<PathBuf> {
    cloudflared_in(&get().data_dir)
}

/// `cloudflared()` for a process without the platform installed (an app's
/// own `agent cloudflared` installer), given the data folder the app
/// installs into: the same places, in the same order, with the same checks.
pub fn cloudflared_in(data_dir: &Path) -> Option<PathBuf> {
    cloudflared_candidates(data_dir)
        .into_iter()
        .find(|path| trusted_program(path, |name| name.starts_with("cloudflared")))
}

#[cfg(not(unix))]
fn trusted_program(path: &Path, named: impl Fn(&str) -> bool) -> bool {
    path.is_absolute()
        && path.is_file()
        && path.file_name().and_then(|n| n.to_str()).is_some_and(named)
}

#[cfg(unix)]
/// A program Reze may run for the person (the launcher, cloudflared): an
/// absolute path to an executable regular file whose real name passes
/// `named`, that only its owner or root can change, and, when the path is
/// a link, a link of theirs too. A binary planted by another user, a
/// world-writable one or a relative PATH entry is never run.
pub fn trusted_program(path: &Path, named: impl Fn(&str) -> bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    if !path.is_absolute() {
        return false;
    }
    let Ok(target) = path.canonicalize() else {
        return false;
    };
    let Ok(info) = std::fs::metadata(&target) else {
        return false;
    };
    // SAFETY: getuid cannot fail.
    let me = unsafe { libc::getuid() };
    let owned = |uid: u32| uid == 0 || uid == me;
    let mode = info.mode();
    info.is_file()
        && target
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(named)
        && mode & 0o111 != 0
        && mode & 0o022 == 0
        && owned(info.uid())
        && std::fs::symlink_metadata(path)
            .is_ok_and(|link| !link.file_type().is_symlink() || owned(link.uid()))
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
pub fn quick_tunnel_url(line: &str) -> Option<String> {
    let at = line.find("https://")?;
    let candidate: String = line[at..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '.' | '-'))
        .collect();
    let host = candidate.strip_prefix("https://")?.trim_end_matches('/');
    let name = host.strip_suffix(".trycloudflare.com")?;
    (!name.is_empty()
        && name != "api"
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    .then(|| format!("https://{host}"))
}

/// Drop the agent and tunnel secrets the app inherited (`SECRET_ENV`) from
/// a helper's environment, keeping any it is given on purpose.
fn scrub_secrets(command: &mut Command) {
    for name in ["SUPERMD_MCP_TOKEN", "REZE_MCP_TOKEN", "TUNNEL_TOKEN"] {
        if !command
            .get_envs()
            .any(|(key, value)| key == name && value.is_some())
        {
            command.env_remove(name);
        }
    }
}

fn spawn(mut command: Command, stdout: bool) -> std::io::Result<Child> {
    command
        .stdin(Stdio::null())
        .stdout(if stdout {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::piped());
    // Include any subprocesses of the bundled CLI in the same stop request.
    scrub_secrets(&mut command);
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(target_os = "linux")]
    // SAFETY: only an async-signal-safe system call between fork and exec.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashes up for the CLI or cloudflared.
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let child = command.spawn()?;
    #[cfg(windows)]
    windows_job::adopt(&child);
    Ok(child)
}

/// Windows has no process groups or parent-death signal: every child goes
/// into one job that closes with Reze, so the server and cloudflared (and
/// anything they start) end with the app, even when it is killed.
#[cfg(windows)]
mod windows_job {
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::*;

    struct Job(isize);
    // SAFETY: a job handle may be used from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    fn job() -> Option<isize> {
        static JOB: OnceLock<Option<Job>> = OnceLock::new();
        JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            );
            // Never closed: the job lives as long as Reze, and dies with it.
            (ok != 0).then_some(Job(job as isize))
        })
        .as_ref()
        .map(|job| job.0)
    }

    pub fn adopt(child: &std::process::Child) {
        if let Some(job) = job() {
            // SAFETY: both handles are valid; failure only loses the cleanup.
            unsafe { AssignProcessToJobObject(job as _, child.as_raw_handle() as _) };
        }
    }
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

fn poll(generation: u64, events: mpsc::Receiver<Event>) {
    (get().schedule)(
        Duration::from_millis(60),
        Box::new(move || {
            drain(generation, &events);
            if current(generation) {
                poll(generation, events);
            }
        }),
    );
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
            fail(
                readable_tunnel_error(&detail)
                    .unwrap_or_else(|| tr("Cloudflare did not answer in time. Try again.")),
            );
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
        let (Some("progress"), Some(done), Some(total)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return;
        };
        let (Ok(done), Ok(total)) = (done.parse::<u64>(), total.parse::<u64>()) else {
            return;
        };
        let text = if total > 0 {
            tr("Downloading cloudflared: {done} of {total} MB")
                .replace("{total}", &megabytes(total))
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
            return set_status(Status::Starting(
                tr("Setting up the MCP runtime (first time only)…"),
                None,
            ));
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
        let clean = line
            .split_once(" ERR ")
            .map_or(line, |(_, rest)| rest)
            .trim();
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
            STATE.with(|s| {
                s.borrow_mut().waiting = Some(Waiting::Dns(Instant::now() + QUICK_DNS_DELAY, url))
            });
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
pub fn readable_tunnel_error(detail: &str) -> Option<String> {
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
        state.sender = None;
        state.waiting = None;
        state.pending_url = None;
        std::mem::take(&mut state.children)
    });
    for mut child in children {
        // Give cloudflared a chance to unregister. Do not block the run loop
        // during a restart, but retain the cleanup handles through app quit.
        #[cfg(unix)]
        let group = -(child.id() as libc::pid_t);
        #[cfg(not(unix))]
        let _ = child.kill();
        #[cfg(unix)]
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
            #[cfg(unix)]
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

pub fn shutdown() {
    stop();
    let reapers = STATE.with(|s| std::mem::take(&mut s.borrow_mut().reapers));
    for handle in reapers {
        let _ = handle.join();
    }
}

/// Stop and forget the link: the person ended it on purpose.
pub fn stop_by_user() {
    remember_quick_url("");
    stop();
}

/// Stop both processes (also on quit, when the link is remembered as gone).
pub fn stop() {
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
fn claim_bridge_with(
    running: bool,
    enable: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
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
    if owned {
        release_bridge_with(owned, agent_bridge::enabled_setting(), agent_bridge::stop);
    }
}

pub fn start() {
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
    let Some(launcher) = (get().launcher)() else {
        return fail(tr(
            "The reze command was not found. Install Reze with its command-line tools first.",
        ));
    };
    let (tx, rx) = mpsc::channel();
    STATE.with(|s| {
        let mut state = s.borrow_mut();
        state.sender = Some(tx);
    });
    poll(generation, rx);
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
    set_status(Status::Starting(
        tr("Downloading cloudflared from Cloudflare…"),
        Some(0.0),
    ));
    if !current(generation) {
        return;
    }
    let mut command = Command::new(launcher);
    command.args(["agent", "cloudflared", "--install", "--progress"]);
    match spawn(command, true) {
        Ok(child) => watch(child, Source::Installer),
        Err(error) => fail(
            tr("Could not start the cloudflared installer: {error}")
                .replace("{error}", &error.to_string()),
        ),
    }
}

fn installed(generation: u64, text: &str) {
    let reply: serde_json::Value = serde_json::from_str(text.trim()).unwrap_or_default();
    if reply["ok"] == true {
        if let (Some(path), Some(launcher)) = (reply["path"].as_str(), (get().launcher)()) {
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
    match claim_bridge_with(agent_bridge::is_running(), agent_bridge::start) {
        Ok(owned) => STATE.with(|s| s.borrow_mut().owns_bridge = owned),
        Err(error) => {
            return fail(
                tr("Live Agent Access could not start: {error}").replace("{error}", &error),
            )
        }
    }
    let token_file = match token().and_then(|_| token_path()) {
        Ok(path) => path,
        Err(error) => {
            return fail(
                tr("Could not start the MCP server: {error}")
                    .replace("{error}", &error.to_string()),
            )
        }
    };
    let host = STATE.with(|s| s.borrow().named_host.clone());
    let port = if host.is_some() {
        NAMED_PORT
    } else {
        (get().mcp_port)().unwrap_or(0)
    };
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
    server
        .arg("--port")
        .arg(port.to_string())
        .arg("--token-file")
        .arg(token_file);
    server.arg("--live-sessions-dir").arg(&get().sessions_dir);
    if let Some(host) = host {
        server.arg("--public-host").arg(host);
    }
    match spawn(server, false) {
        Ok(child) => {
            STATE.with(|s| {
                s.borrow_mut().waiting = Some(Waiting::Server(
                    Instant::now() + Duration::from_secs(300),
                    cloudflared,
                ))
            });
            watch(child, Source::Server);
        }
        Err(error) => fail(
            tr("Could not start the MCP server: {error}").replace("{error}", &error.to_string()),
        ),
    }
}

fn start_tunnel(generation: u64, cloudflared: &Path, port: u16) {
    set_status(Status::Starting(
        tr("Opening the Cloudflare tunnel…"),
        Some(0.55),
    ));
    if !current(generation) {
        return;
    }
    let named = STATE.with(|s| s.borrow().named_host.is_some());
    let mut command = Command::new(cloudflared);
    command.args([
        "tunnel",
        "--no-autoupdate",
        "--config",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
    ]);
    if named {
        let token = tunnel_token_path()
            .and_then(std::fs::read_to_string)
            .unwrap_or_default();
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
                STATE.with(|s| {
                    s.borrow_mut().waiting =
                        Some(Waiting::Tunnel(Instant::now() + QUICK_TUNNEL_TIMEOUT))
                });
            }
        }
        Err(error) => {
            fail(tr("Could not start cloudflared: {error}").replace("{error}", &error.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_get_only_the_secrets_they_are_given() {
        let mut command = std::process::Command::new("cloudflared");
        command.env("TUNNEL_TOKEN", "given");
        super::scrub_secrets(&mut command);
        let envs: Vec<_> = command
            .get_envs()
            .map(|(key, value)| (key.to_owned(), value.map(ToOwned::to_owned)))
            .collect();
        assert!(envs.contains(&("TUNNEL_TOKEN".into(), Some("given".into()))));
        assert!(envs.contains(&("SUPERMD_MCP_TOKEN".into(), None)));
        assert!(envs.contains(&("REZE_MCP_TOKEN".into(), None)));
    }

    #[cfg(unix)]
    #[test]
    fn settings_and_secrets_round_trip_in_a_private_folder() {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        crate::platform::install(crate::platform::Platform {
            data_dir: dir.path().into(),
            config_dir: Some(dir.path().into()),
            sessions_dir: dir.path().into(),
            launcher: || None,
            mcp_port: || None,
            schedule: |_, _| unreachable!(),
            translate: str::to_owned,
            request: |_| unreachable!(),
            load: || {
                std::fs::read(get().data_dir.join("settings.json"))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_default()
            },
            save: |key, value| {
                let mut settings = (get().load)();
                settings[key] = value;
                std::fs::write(get().data_dir.join("settings.json"), settings.to_string())
            },
        });
        let initial = snapshot_for_settings();
        assert_eq!(initial.mode, Mode::Quick);
        assert!(initial.token_in_link && !initial.has_tunnel_token);
        assert!(!token_path().unwrap().exists());
        let url = "https://notes.example.com/mcp";
        let first = token().unwrap();
        assert!(share_link(url) == format!("https://notes.example.com/s/{first}/mcp"));
        assert!(new_token().unwrap() != first);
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
        let json = (get().load)().to_string();
        assert!(!json.contains("example-secret") && !json.contains(&token().unwrap()));
        remember_quick_url("https://test.trycloudflare.com");
        stop();
        assert_eq!(
            expired_quick_url().as_deref(),
            Some("https://test.trycloudflare.com")
        );
        stop_by_user();
        assert_eq!(expired_quick_url(), None);
    }

    #[test]
    fn repeated_registration_does_not_reset_the_dns_delay() {
        let generation = STATE.with(|s| s.borrow().generation);
        on_line(
            generation,
            Source::Tunnel,
            "https://first.trycloudflare.com",
        );
        on_line(generation, Source::Tunnel, "Registered tunnel connection");
        on_line(generation, Source::Server, "reze-tunnel-port 12345");
        on_line(
            generation,
            Source::Tunnel,
            "https://second.trycloudflare.com",
        );
        on_line(generation, Source::Tunnel, "Registered tunnel connection");
        STATE.with(|s| {
            assert!(matches!(&s.borrow().waiting,
            Some(Waiting::Dns(_, url)) if url == "https://first.trycloudflare.com"))
        });
        stop();
        on_exit(generation, Source::Server);
        assert_eq!(status(), Status::Off);
    }

    #[cfg(unix)]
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
        tx.send(Event::Line(
            Source::Tunnel,
            "Registered tunnel connection".into(),
        ))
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
        assert_eq!(
            quick_tunnel_url("see https://developers.cloudflare.com/cloudflare-one"),
            None
        );
        assert_eq!(
            quick_tunnel_url("https://evil.trycloudflare.com.example.org"),
            None
        );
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
        assert!(
            stopped.get(),
            "ending the link revokes the bridge token it created"
        );
        // Already on (the person's choice): the link neither owns nor stops it.
        assert_eq!(
            claim_bridge_with(true, || panic!("must not restart a running bridge")),
            Ok(false)
        );
        release_bridge_with(false, true, || panic!("must not stop the person's bridge"));
        // The person turned it on while the link ran: it stays on.
        release_bridge_with(true, true, || {
            panic!("must not stop a bridge the person enabled")
        });
        assert_eq!(
            claim_bridge_with(false, || Err("no".into())),
            Err("no".to_owned())
        );
    }

    #[test]
    fn cloudflared_failures_read_plainly() {
        let offline = "failed to request quick Tunnel: Post \"https://api.trycloudflare.com/tunnel\": dial tcp: lookup api.trycloudflare.com: no such host";
        assert!(readable_tunnel_error(offline).is_some_and(|text| text.contains("internet")));
        assert!(readable_tunnel_error("429 Too Many Requests")
            .is_some_and(|text| text.contains("minutes")));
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
