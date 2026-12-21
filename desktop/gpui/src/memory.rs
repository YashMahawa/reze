//! Returning memory to the system after notes close (GTK's `memory.rs`).
//!
//! A closed tab or a released hidden view frees its pages, pictures and
//! shaped text, but glibc keeps freed heap in its arenas, so the process
//! stays as large as its peak. `trim_soon` asks glibc to hand that back once
//! the app has been quiet for a moment (never on the hot path), and
//! `tune_allocator` limits arenas so freed blocks are not scattered across
//! per-thread heaps that are never trimmed. Both are glibc-only: on macOS,
//! Windows and musl they do nothing.
//!
//! `REZE_DEBUG_MEMORY=1` logs the process memory around each trim.

use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::Duration;

/// How long the app must be quiet after the last request before trimming.
const SETTLE: Duration = Duration::from_millis(1500);

pub fn debugging() -> bool {
    std::env::var_os("REZE_DEBUG_MEMORY").is_some_and(|value| value != "0")
}

/// Cap glibc's malloc arenas. Worker threads (formula typesetting, image
/// decoding, file walks, gpui's executor) each get an arena by default, up
/// to eight per core; memory freed in them is rarely returned. Two keeps
/// contention low for our few workers while letting `malloc_trim` reach
/// almost everything. Must run before any thread starts.
pub fn tune_allocator() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
}

/// Return freed heap pages to the system now.
pub fn trim() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        let before = debugging().then(rollup);
        unsafe {
            libc::malloc_trim(0);
        }
        if let Some(before) = before {
            eprintln!("memory: trim {} -> {}", before, rollup());
        }
    }
}

/// Trim once the app has been quiet for `SETTLE`: repeated calls (closing
/// several tabs, a sweep after a release) collapse into one trim, made on a
/// small thread of its own so the window never waits for it. Without glibc
/// this does nothing and starts no thread.
pub fn trim_soon() {
    if !cfg!(all(target_os = "linux", target_env = "gnu")) {
        return;
    }
    static REQUESTS: OnceLock<Option<mpsc::Sender<()>>> = OnceLock::new();
    let requests = REQUESTS.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("reze-trim".into())
            .spawn(move || {
                // Each request restarts the quiet period; the trim runs
                // once none came for `SETTLE`.
                while receiver.recv().is_ok() {
                    loop {
                        match receiver.recv_timeout(SETTLE) {
                            Ok(()) => continue,
                            Err(mpsc::RecvTimeoutError::Timeout) => break,
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        }
                    }
                    trim();
                }
            })
            .ok()
            .map(|_| sender)
    });
    if let Some(sender) = requests {
        let _ = sender.send(());
    }
}

/// RSS, PSS and anonymous memory from `/proc/self/smaps_rollup` (Linux).
#[cfg_attr(not(all(target_os = "linux", target_env = "gnu")), allow(dead_code))]
pub fn rollup() -> String {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    rollup_of(&text)
}

fn rollup_of(text: &str) -> String {
    let field = |name: &str| {
        text.lines()
            .find(|line| line.starts_with(name))
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|kb| kb.parse::<u64>().ok())
            .unwrap_or(0)
    };
    format!("Rss {} MB, Pss {} MB, Anon {} MB", field("Rss:") / 1024, field("Pss:") / 1024, field("Anonymous:") / 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollup_reads_the_kernels_fields_in_megabytes() {
        let text = "55d0-7ffd ---p 00000000 00:00 0 [rollup]\nRss:              296960 kB\nPss:              250880 kB\nPss_Anon:         102400 kB\nAnonymous:        102400 kB\n";
        assert_eq!(rollup_of(text), "Rss 290 MB, Pss 245 MB, Anon 100 MB");
        assert_eq!(rollup_of(""), "Rss 0 MB, Pss 0 MB, Anon 0 MB");
    }

    #[test]
    fn trim_requests_never_block_the_caller() {
        let started = std::time::Instant::now();
        for _ in 0..100 {
            trim_soon();
        }
        assert!(started.elapsed() < SETTLE, "trim_soon must only queue");
    }
}
