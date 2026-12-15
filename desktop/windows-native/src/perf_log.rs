//! Timing spans for the real-machine probe: with `REZE_PERF_LOG` set to a
//! file, each span appends "name ms" there. Off otherwise, at no cost but
//! one environment read.

use std::io::Write as _;
use std::sync::OnceLock;
use std::time::Instant;

fn path() -> Option<&'static std::path::Path> {
    static PATH: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| std::env::var_os("REZE_PERF_LOG").map(Into::into)).as_deref()
}

/// Log how long `name` took since `started`.
pub fn span(name: &str, started: Instant) {
    let Some(path) = path() else { return };
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{name} {ms:.1}");
    }
}
