use serde_json::Value;
use std::{path::PathBuf, sync::OnceLock, thread::ThreadId, time::Duration};

pub type Task = Box<dyn FnOnce() + Send>;

pub struct Platform {
    /// Enqueue a one-shot task on this same UI thread, even for zero delay.
    pub schedule: fn(Duration, Task),
    pub data_dir: PathBuf,
    pub config_dir: Option<PathBuf>,
    pub sessions_dir: PathBuf,
    pub launcher: fn() -> Option<PathBuf>,
    /// A preferred quick server port. The server reports its actual binding.
    pub mcp_port: fn() -> Option<u16>,
    pub translate: fn(&str) -> String,
    /// Map native settings to the JSON keys used by the services.
    pub load: fn() -> Value,
    pub save: fn(&str, Value) -> std::io::Result<()>,
    pub bridge_running: fn() -> bool,
    pub start_bridge: fn() -> Result<(), String>,
    pub stop_bridge: fn(),
}

static PLATFORM: OnceLock<(ThreadId, Platform)> = OnceLock::new();

pub fn install(platform: Platform) {
    assert!(
        PLATFORM
            .set((std::thread::current().id(), platform))
            .is_ok(),
        "platform already installed"
    );
}

pub(crate) fn get() -> &'static Platform {
    let (thread, platform) = PLATFORM.get().expect("install Reze services before use");
    assert_eq!(
        *thread,
        std::thread::current().id(),
        "services require the UI thread"
    );
    platform
}

pub(crate) fn tr(text: &str) -> String {
    PLATFORM
        .get()
        .map_or_else(|| text.to_owned(), |(_, p)| (p.translate)(text))
}
