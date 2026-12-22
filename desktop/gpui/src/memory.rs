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
//! `REZE_DEBUG_FRAMES=1` logs slow frames.

use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Frame-to-frame times of one window: GTK's `watch_frames`.
#[derive(Default)]
struct FrameLog {
    last: Option<Instant>,
    frames: u64,
    /// A gap longer than this is slow; 0 means a 60 Hz frame.
    limit: Duration,
}

impl FrameLog {
    /// What to print for a frame at `now`; `active` is false for a window
    /// gpui paces down, whose long gaps are not slow frames.
    fn frame(&mut self, now: Instant, active: bool) -> Vec<String> {
        let mut lines = Vec::new();
        self.frames += 1;
        if let Some(gap) = self.last.replace(now).map(|last| now.saturating_duration_since(last)) {
            // A second or more is a pause (hidden window, suspend).
            let limit = if self.limit.is_zero() { Duration::from_micros(16_700) } else { self.limit };
            if active && gap > limit && gap < Duration::from_secs(1) {
                lines.push(format!("frame: slow frame {:.1} ms", gap.as_secs_f64() * 1000.0));
            }
        }
        if self.frames % 600 == 0 {
            lines.push(format!("frame: {} frames", self.frames));
        }
        lines
    }
}

/// `REZE_DEBUG_FRAMES=1`: log each frame of `window` slower than 16.7 ms,
/// or than the number of milliseconds given instead of 1 (8 for 144 Hz). It
/// keeps the frame clock running, so debugging only; without it nothing is
/// scheduled.
pub fn watch_frames(window: &mut gpui::Window) {
    if let Some(value) = std::env::var_os("REZE_DEBUG_FRAMES") {
        let ms = value.to_str().and_then(|v| v.parse::<f64>().ok()).filter(|&ms| ms > 1.0 && ms < 1000.0);
        let limit = ms.map_or(Duration::ZERO, |ms| Duration::from_secs_f64(ms / 1000.0));
        // A limit given also redraws every frame: without a draw, gpui ticks
        // at 60 Hz whatever the screen does.
        next_frame(window, FrameLog { limit, ..FrameLog::default() });
    }
}

fn next_frame(window: &mut gpui::Window, mut log: FrameLog) {
    window.on_next_frame(move |window, _| {
        for line in log.frame(Instant::now(), window.is_window_active()) {
            eprintln!("{line}");
        }
        if !log.limit.is_zero() {
            window.refresh();
        }
        next_frame(window, log);
    });
}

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
        // Decoded pictures and other large blocks go straight back to the
        // system when freed. glibc's own limit starts here too, but grows to
        // 32 MB with the first large block freed, and then a zoom's pictures
        // leave holes in the heap that no trim reaches.
        libc::mallopt(libc::M_MMAP_THRESHOLD, 512 * 1024);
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

/// Environment a person sets to choose Vulkan drivers or gpui's GPU
/// themselves: then the loader is left exactly as they set it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const CHOSEN: [&str; 6] = [
    "VK_LOADER_DRIVERS_DISABLE",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
    "GPUI_DEVICE_ID",
];

/// Whether to hide lavapipe from the Vulkan loader: only when nobody chose
/// drivers, no earlier launch needed it, the machine has a GPU render node
/// and that GPU answers a Vulkan probe. `hardware` (the probe) runs last,
/// and only when everything else allows the skip.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn skip_lavapipe(chosen: bool, needed_before: bool, render_node: bool, hardware: impl FnOnce() -> bool) -> bool {
    !chosen && !needed_before && render_node && hardware()
}

/// A Vulkan physical device gpui can draw with instead of lavapipe: not a
/// CPU device (`VK_PHYSICAL_DEVICE_TYPE_CPU` = 4), Vulkan 1.1 or newer.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn hardware_device(api_version: u32, device_type: u32) -> bool {
    let (major, minor) = ((api_version >> 22) & 0x7f, (api_version >> 12) & 0x3ff);
    device_type != 4 && (major, minor) >= (1, 1)
}

/// Keep the Vulkan loader from loading lavapipe, Mesa's CPU Vulkan driver,
/// when the machine has a GPU that Vulkan can use. gpui draws with the
/// GPU's own driver (it ranks CPU adapters last), but the loader
/// initialises every installed driver, and lavapipe pulls in LLVM, which
/// stays resident unused. GTK's `skip_software_vulkan`, made stricter
/// because gpui, unlike GTK, has no non-GPU renderer to fall back to:
///
/// - nothing changes when the person chose drivers (`CHOSEN`), or the
///   machine has no `/dev/dri/renderD*` (a VM, Xvfb on a server: there
///   lavapipe or llvmpipe is the only renderer and must stay);
/// - a probe (with lavapipe already hidden, so the probe never maps LLVM
///   either) must find a hardware Vulkan 1.1 device, else lavapipe stays;
/// - should a window still fail to open, `window_failed` remembers it and
///   the next launch keeps lavapipe (gpui also tries GL before lavapipe).
///
/// Linux only; must run before any thread starts (it sets environment).
pub fn skip_software_vulkan() {
    #[cfg(target_os = "linux")]
    linux_gpu::skip_software_vulkan();
}

/// A window could not open: if lavapipe was hidden this launch, keep it
/// from the next one (GTK's `confirm_gpu_stack` marker).
pub fn window_failed() {
    #[cfg(target_os = "linux")]
    linux_gpu::window_failed();
}

#[cfg(target_os = "linux")]
mod linux_gpu {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    const DISABLE: &str = "VK_LOADER_DRIVERS_DISABLE";
    const LAVAPIPE: &str = "*lvp_icd*";

    /// Whether this launch hid lavapipe.
    static SKIPPED: AtomicBool = AtomicBool::new(false);

    pub fn skip_software_vulkan() {
        let chosen = super::CHOSEN.iter().any(|name| std::env::var_os(name).is_some());
        let needed_before = marker().is_some_and(|marker| marker.exists());
        let skip = super::skip_lavapipe(chosen, needed_before, render_node(), || {
            std::env::set_var(DISABLE, LAVAPIPE);
            hardware_vulkan()
        });
        if skip {
            std::env::set_var(DISABLE, LAVAPIPE);
            SKIPPED.store(true, Ordering::Relaxed);
        } else if !chosen {
            // The probe may have set it; nobody else had (not `chosen`).
            std::env::remove_var(DISABLE);
        }
    }

    pub fn window_failed() {
        if !SKIPPED.load(Ordering::Relaxed) {
            return;
        }
        let Some(marker) = marker() else { return };
        eprintln!("Reze: no window opened without lavapipe; the software Vulkan driver stays loaded from the next launch");
        if let Some(folder) = marker.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(marker, "lavapipe needed\n");
    }

    /// `~/.cache/reze/gpui-needs-software-vulkan`.
    fn marker() -> Option<PathBuf> {
        let cache = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
        Some(cache.join("reze").join("gpui-needs-software-vulkan"))
    }

    fn render_node() -> bool {
        std::fs::read_dir("/dev/dri").is_ok_and(|entries| {
            entries.flatten().any(|entry| entry.file_name().to_string_lossy().starts_with("renderD"))
        })
    }

    /// Whether the Vulkan loader finds a hardware device `hardware_device`
    /// accepts. The instance is destroyed and the loader closed again.
    /// GTK's `hardware_vulkan`, with gpui's version floor.
    fn hardware_vulkan() -> bool {
        type Proc = unsafe extern "C" fn();
        type GetInstanceProc = unsafe extern "C" fn(*mut libc::c_void, *const libc::c_char) -> Option<Proc>;
        type CreateInstance = unsafe extern "C" fn(*const InstanceInfo, *const libc::c_void, *mut *mut libc::c_void) -> i32;
        type EnumerateDevices = unsafe extern "C" fn(*mut libc::c_void, *mut u32, *mut *mut libc::c_void) -> i32;
        type DeviceProperties = unsafe extern "C" fn(*mut libc::c_void, *mut Properties);
        type DestroyInstance = unsafe extern "C" fn(*mut libc::c_void, *const libc::c_void);
        /// `VkInstanceCreateInfo`.
        #[repr(C)]
        struct InstanceInfo {
            kind: u32,
            next: *const libc::c_void,
            flags: u32,
            application: *const libc::c_void,
            layers: u32,
            layer_names: *const *const libc::c_char,
            extensions: u32,
            extension_names: *const *const libc::c_char,
        }
        /// Room for `VkPhysicalDeviceProperties` (824 bytes, 8-aligned):
        /// `apiVersion` is the first word, `deviceType` the fifth.
        #[repr(C, align(8))]
        struct Properties([u32; 512]);

        unsafe {
            let library = libc::dlopen(c"libvulkan.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if library.is_null() {
                return false;
            }
            let found = (|| {
                let lookup = libc::dlsym(library, c"vkGetInstanceProcAddr".as_ptr());
                if lookup.is_null() {
                    return false;
                }
                let lookup: GetInstanceProc = std::mem::transmute::<*mut libc::c_void, GetInstanceProc>(lookup);
                let Some(create) = lookup(std::ptr::null_mut(), c"vkCreateInstance".as_ptr()) else { return false };
                let create: CreateInstance = std::mem::transmute::<Proc, CreateInstance>(create);
                let info = InstanceInfo {
                    kind: 1, // VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO
                    next: std::ptr::null(),
                    flags: 0,
                    application: std::ptr::null(),
                    layers: 0,
                    layer_names: std::ptr::null(),
                    extensions: 0,
                    extension_names: std::ptr::null(),
                };
                let mut instance: *mut libc::c_void = std::ptr::null_mut();
                if create(&info, std::ptr::null(), &mut instance) != 0 || instance.is_null() {
                    return false;
                }
                let mut found = false;
                if let (Some(enumerate), Some(properties), Some(destroy)) = (
                    lookup(instance, c"vkEnumeratePhysicalDevices".as_ptr()),
                    lookup(instance, c"vkGetPhysicalDeviceProperties".as_ptr()),
                    lookup(instance, c"vkDestroyInstance".as_ptr()),
                ) {
                    let enumerate: EnumerateDevices = std::mem::transmute::<Proc, EnumerateDevices>(enumerate);
                    let properties: DeviceProperties = std::mem::transmute::<Proc, DeviceProperties>(properties);
                    let destroy: DestroyInstance = std::mem::transmute::<Proc, DestroyInstance>(destroy);
                    let mut count = 0u32;
                    if enumerate(instance, &mut count, std::ptr::null_mut()) == 0 && count > 0 {
                        let mut devices: Vec<*mut libc::c_void> = vec![std::ptr::null_mut(); count as usize];
                        // VK_INCOMPLETE (5) still fills `count` devices.
                        if enumerate(instance, &mut count, devices.as_mut_ptr()) >= 0 {
                            for device in devices.into_iter().take(count as usize) {
                                let mut props = Properties([0; 512]);
                                properties(device, &mut props);
                                if super::hardware_device(props.0[0], props.0[4]) {
                                    found = true;
                                }
                            }
                        }
                    }
                    destroy(instance, std::ptr::null());
                }
                found
            })();
            libc::dlclose(library);
            found
        }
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
    fn only_slow_frames_of_an_active_window_are_logged() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut log = FrameLog::default();
        assert!(log.frame(at(0), true).is_empty(), "the first frame has no gap");
        assert!(log.frame(at(16), true).is_empty());
        assert_eq!(log.frame(at(56), true), ["frame: slow frame 40.0 ms"]);
        assert!(log.frame(at(96), false).is_empty(), "paced down while inactive");
        assert!(log.frame(at(2096), true).is_empty(), "a pause");
        for frame in 6..600 {
            assert!(log.frame(at(2096 + frame), true).is_empty());
        }
        assert_eq!(log.frame(at(2096 + 600), true), ["frame: 600 frames"]);
    }

    #[test]
    fn rollup_reads_the_kernels_fields_in_megabytes() {
        let text = "55d0-7ffd ---p 00000000 00:00 0 [rollup]\nRss:              296960 kB\nPss:              250880 kB\nPss_Anon:         102400 kB\nAnonymous:        102400 kB\n";
        assert_eq!(rollup_of(text), "Rss 290 MB, Pss 245 MB, Anon 100 MB");
        assert_eq!(rollup_of(""), "Rss 0 MB, Pss 0 MB, Anon 0 MB");
    }

    #[test]
    fn lavapipe_stays_unless_a_gpu_answers_and_nobody_chose() {
        let probed = std::cell::Cell::new(0);
        let gpu = || {
            probed.set(probed.get() + 1);
            true
        };
        let no_gpu = || {
            probed.set(probed.get() + 1);
            false
        };
        assert!(skip_lavapipe(false, false, true, gpu));
        assert_eq!(probed.get(), 1);
        // The only renderer stays: no GPU answered, or none at all.
        assert!(!skip_lavapipe(false, false, true, no_gpu));
        assert!(!skip_lavapipe(false, false, false, gpu));
        // The person's own driver choice, or an earlier failed launch.
        assert!(!skip_lavapipe(true, false, true, gpu));
        assert!(!skip_lavapipe(false, true, true, gpu));
        assert_eq!(probed.get(), 2, "the probe runs only when nothing else rules the skip out");
    }

    #[test]
    fn only_hardware_vulkan_1_1_devices_replace_lavapipe() {
        let version = |major: u32, minor: u32| (major << 22) | (minor << 12);
        assert!(hardware_device(version(1, 3), 1), "integrated GPU");
        assert!(hardware_device(version(1, 1), 2), "discrete GPU");
        assert!(!hardware_device(version(1, 3), 4), "lavapipe is a CPU device");
        assert!(!hardware_device(version(1, 0), 2), "too old");
        assert!(hardware_device(version(1, 4) | 250, 3), "patch bits are ignored");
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
