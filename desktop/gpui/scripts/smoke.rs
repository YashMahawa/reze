//! Run from the repository root. Usage: smoke APP OUT [GTK_ENGINE].
//! Keep the benchmark driver separate from the application being measured.
use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    path::Path,
    process::{Child, Command},
    thread,
    time::Duration,
};

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(target_os = "linux")]
fn rss(child: &Child) -> Option<u64> {
    let status = fs::read_to_string(format!("/proc/{}/status", child.id())).ok()?;
    status
        .lines()
        .find_map(|s| s.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

#[cfg(target_os = "macos")]
fn rss(child: &Child) -> Option<u64> {
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p"])
        .arg(child.id().to_string())
        .output()
        .ok()?;
    String::from_utf8(out.stdout).ok()?.trim().parse().ok()
}

#[cfg(windows)]
fn rss(child: &Child) -> Option<u64> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle};
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        size: u32,
        faults: u32,
        peak: usize,
        working_set: usize,
        quota_and_pagefile: [usize; 6],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut Counters, size: u32)
            -> i32;
    }
    let mut data = Counters::default();
    let size = std::mem::size_of::<Counters>() as u32;
    data.size = size;
    // SAFETY: the child owns the process handle and data is a writable PROCESS_MEMORY_COUNTERS.
    let ok = unsafe { K32GetProcessMemoryInfo(child.as_raw_handle(), &mut data, size) };
    (ok != 0).then_some(data.working_set as u64 / 1024)
}

fn screenshot(path: &Path) {
    #[cfg(target_os = "linux")]
    if env::var_os("WAYLAND_DISPLAY").is_some() {
        // X11 root capture cannot see native Wayland surfaces.
        eprintln!("Use the compositor to capture Wayland windows.");
        return;
    }
    #[cfg(target_os = "linux")]
    let result = Command::new("import")
        .args(["-window", "root"])
        .arg(path)
        .status();
    #[cfg(target_os = "macos")]
    let result = Command::new("screencapture").arg("-x").arg(path).status();
    #[cfg(unix)]
    if !result.is_ok_and(|s| s.success()) {
        eprintln!("::warning::Could not capture {}", path.display());
    }
    #[cfg(windows)]
    let _ = path;
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().collect();
    let app = fs::canonicalize(&args[1])?;
    let out = Path::new(&args[2]);
    fs::create_dir_all(out)?;
    let engine = args.get(3).map(fs::canonicalize).transpose()?;
    let seconds = env::var("SMOKE_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(14);
    let folder = fs::canonicalize("docs/assets/showcase")?;
    let mut memory = File::create(out.join(if engine.is_some() {
        "gtk-memory.txt"
    } else {
        "memory.txt"
    }))?;
    let mut failed = false;
    let cases = [
        ("live", "light"),
        ("source", "light"),
        ("read", "light"),
        ("split", "light"),
        ("read", "dark"),
        ("live", "dark"),
    ];
    for &(mode, scheme) in &cases {
        let name = if engine.is_some() {
            if scheme != "light" || !matches!(mode, "live" | "read") {
                continue;
            }
            format!("gtk-{mode}")
        } else {
            format!("{mode}-{scheme}")
        };
        let home = env::temp_dir().join(format!("reze-{}-{name}", std::process::id()));
        fs::create_dir(&home)?;
        let config = home.join(".config/reze");
        fs::create_dir_all(&config)?;
        let log = out.join(format!("{name}.log"));
        let file = File::create(&log)?;
        let mut command = Command::new(&app);
        command
            .arg(folder.join("fourier-series.md"))
            .stdout(file.try_clone()?)
            .stderr(file);
        if let Some(engine) = &engine {
            fs::write(
                config.join("native-gtk.ini"),
                format!("[Session]\nMode={mode}\n"),
            )?;
            command
                .env("HOME", &home)
                .env("XDG_CONFIG_HOME", home.join(".config"))
                .env("SUPERMD_ENGINE_PATH", engine);
        } else {
            fs::write(
                config.join("native-gtk-theme.json"),
                format!(r#"{{"scheme":"{scheme}","accent":"red"}}"#),
            )?;
            command
                .env("REZE_CONFIG_DIR", &config)
                .env("REZE_MODE", mode)
                .arg(&folder);
        }
        let mut app = Running(command.spawn()?);
        thread::sleep(Duration::from_secs(seconds));
        let sample = rss(&app.0).filter(|&kb| kb > 0);
        if app.0.try_wait()?.is_none() {
            screenshot(&out.join(format!("{name}.png")));
        }
        let exited = app.0.try_wait()?.is_some();
        drop(app);
        fs::remove_dir_all(home)?;
        let bytes = fs::read(log)?;
        let log = String::from_utf8_lossy(&bytes);
        if exited || log.contains("panicked") || sample.is_none() {
            eprintln!("::error::{name}: early exit, panic or missing RSS\n{log}");
            failed = true;
        } else if log.contains("no text will be rendered") {
            // A GPUI platform built without its text backend draws every
            // control but no letters (macOS without `font-kit`).
            eprintln!("::error::{name}: built without a text backend, so no text is drawn\n{log}");
            failed = true;
        } else if let Some(kb) = sample {
            writeln!(memory, "{name} {kb}")?;
            println!("{name} {kb}");
        }
    }
    if failed {
        return Err(io::Error::other("smoke checks failed"));
    }
    Ok(())
}
