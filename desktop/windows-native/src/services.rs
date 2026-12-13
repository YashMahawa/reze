//! Win32 hooks for the shared desktop services (reze-services): Live Agent
//! Access and Cloud MCP, the same code GTK and the Mac run. Tasks from the
//! services' threads reach the window thread as posted messages; delayed
//! ones wait on one window timer. Agent requests go to the window's own
//! handler (`Window::agent_request`).
use super::Window;
use reze_services::{agent_bridge, cloud_mcp, platform};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// A task for the window thread (lparam: a boxed `(Duration, Task)`).
pub(super) const SERVICE_TASK: u32 = WM_APP + 90;
/// Runs the delayed tasks that are due.
pub(super) const SERVICE_TIMER: usize = 0x5BA5;

static MAIN: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static LATER: RefCell<Vec<(Instant, platform::Task)>> = const { RefCell::new(Vec::new()) };
}

/// Install the services for this window's process; call once, on its thread.
pub(super) fn install(hwnd: HWND) {
    MAIN.store(hwnd as isize, Ordering::Release);
    platform::install(platform::Platform {
        schedule,
        data_dir: local_app_data().join("Reze"),
        config_dir: None,
        sessions_dir: sessions_dir(),
        launcher: runtime,
        mcp_port: || None,
        translate: |text| crate::i18n::tr(text).to_owned(),
        load,
        save,
        request: |payload| {
            let hwnd = MAIN.load(Ordering::Acquire) as HWND;
            let window = window().ok_or("The Reze window has closed")?;
            unsafe { window.agent_request(hwnd, payload) }
        },
    });
}

/// Turn Live Agent Access back on if it was on; a failure turns it off.
pub(super) fn restore() -> Result<(), String> {
    if agent_bridge::enabled_setting() {
        if let Err(error) = agent_bridge::set_enabled(true) {
            let _ = save("agentAccess", false.into());
            return Err(crate::i18n::tr("Live Agent Access could not start: {error}").replace("{error}", &error));
        }
    }
    Ok(())
}

/// The Settings switch: turning access off also ends a cloud link.
pub(crate) fn access_switched(on: bool) -> Result<(), String> {
    if !on && cloud_mcp::status() != cloud_mcp::Status::Off {
        cloud_mcp::stop_by_user();
    }
    agent_bridge::set_enabled(on)
        .map_err(|error| crate::i18n::tr("Live Agent Access could not start: {error}").replace("{error}", &error))?;
    if let Err(error) = save("agentAccess", json!(on)) {
        agent_bridge::stop();
        return Err(error.to_string());
    }
    Ok(())
}

/// Before the window goes: the link and the bridge end with Reze.
pub(super) fn shutdown() {
    cloud_mcp::shutdown();
    agent_bridge::stop();
}

fn schedule(delay: Duration, task: platform::Task) {
    let hwnd = MAIN.load(Ordering::Acquire) as HWND;
    let boxed = Box::into_raw(Box::new((delay, task)));
    // SAFETY: the window thread takes the box back in `task`; when the post
    // fails (no window), it is freed here.
    unsafe {
        if hwnd.is_null() || PostMessageW(hwnd, SERVICE_TASK, 0, boxed as isize) == 0 {
            drop(Box::from_raw(boxed));
        }
    }
}

/// `SERVICE_TASK`: run it now, or when its delay is up.
pub(super) unsafe fn task(hwnd: HWND, lparam: isize) {
    let (delay, task) = *Box::from_raw(lparam as *mut (Duration, platform::Task));
    if delay.is_zero() {
        task();
        return;
    }
    LATER.with(|later| later.borrow_mut().push((Instant::now() + delay, task)));
    arm(hwnd);
}

/// `SERVICE_TIMER`: run what is due, then wait for the next.
pub(super) unsafe fn timer(hwnd: HWND) {
    let now = Instant::now();
    let due: Vec<platform::Task> = LATER.with(|later| {
        let mut later = later.borrow_mut();
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *later).into_iter().partition(|(at, _)| *at <= now);
        *later = rest;
        due.into_iter().map(|(_, task)| task).collect()
    });
    for task in due {
        task();
    }
    arm(hwnd);
}

unsafe fn arm(hwnd: HWND) {
    let next = LATER.with(|later| later.borrow().iter().map(|(at, _)| *at).min());
    match next {
        Some(at) => {
            let wait = at.saturating_duration_since(Instant::now()).as_millis().clamp(1, u32::MAX as u128) as u32;
            SetTimer(hwnd, SERVICE_TIMER, wait, None);
        }
        None => {
            KillTimer(hwnd, SERVICE_TIMER);
        }
    }
}

fn window() -> Option<&'static Window> {
    let hwnd = MAIN.load(Ordering::Acquire) as HWND;
    if hwnd.is_null() {
        return None;
    }
    // SAFETY: the main window keeps its Window here for its whole life.
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref() }
}

/// The services' settings: Live Agent Access is the session's own switch,
/// the Cloud MCP keys (`cloudMode`, `cloudHostname`…) a map beside it.
fn load() -> Value {
    let Some(window) = window() else { return json!({}) };
    let Ok(session) = window.session.try_borrow() else { return json!({}) };
    let mut value = Value::Object(session.services.clone());
    value["agentAccess"] = session.live_agents.into();
    value
}

fn save(key: &str, value: Value) -> std::io::Result<()> {
    let window = window().ok_or(std::io::ErrorKind::NotFound)?;
    {
        let mut session = window.session.try_borrow_mut().map_err(std::io::Error::other)?;
        if key == "agentAccess" {
            session.live_agents = value == true;
        } else {
            session.services.insert(key.to_owned(), value);
        }
    }
    window.persist().map_err(std::io::Error::other)
}

fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("AppData").join("Local")))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The folder the agent tools (super-md-cli.exe) read: Windows' own
/// %LOCALAPPDATA%\Reze\agent-sessions, unless XDG_DATA_HOME is set (as the
/// agent's sessions_dir() decides the same way).
pub(crate) fn sessions_dir() -> PathBuf {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|path| path.is_absolute()) {
        return data.join("SuperMD").join("super-md").join("qt-studio").join("agent-sessions");
    }
    local_app_data().join("Reze").join("agent-sessions")
}

/// The agent tools beside the app: what MCP configs and Cloud MCP start.
pub(crate) fn runtime() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|path| path.with_file_name("super-md-cli.exe"))
        .filter(|path| path.is_file())
}
