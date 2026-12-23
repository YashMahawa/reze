//! Python for code blocks, never bundled, as GTK's `python_env.rs` and
//! `python_cell.rs`: Reze uses a Python already on the computer (on a Mac
//! Homebrew, python.org and Xcode's; on Linux the system's; on Windows
//! python.org's; and virtual, conda, pyenv and uv environments everywhere),
//! or installs its own in one click, and installs packages with pip (or uv
//! when present). Shared by the AppKit app and the GPUI app on all three
//! systems; each system's places, tools and pinned build are chosen below.
//! Cells run GTK's runner script, so a cell behaves the same in every
//! edition. See handoff/python-optional-design.md.
//!
//! Local Python is trusted user code, not a sandbox, but it never gets an
//! agent credential, the runner never imports from the note's folder, and a
//! notes folder's `.venv` is listed from its metadata, never run to list
//! it. Every process runs in its own process group (a process tree on
//! Windows), ended whole on Stop, a timeout and quit.
//!
//! Everything here blocks; callers run it on a worker thread.

use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The pinned standalone CPython Reze installs when asked (the release and
/// version the GTK and Windows apps pin; checksums from its SHA256SUMS).
const RELEASE: &str = "https://github.com/astral-sh/python-build-standalone/releases/download/20261208/cpython-3.13.18%2B20261208-";
/// (target, sha256, size in bytes) for every system: the Mac's, GTK's
/// (`python_env.rs`) and the Windows app's (`python.rs`) pins.
const BUILDS: [(&str, &str, u64); 5] = [
    ("aarch64-apple-darwin", "84822e190b61355cb221ae0f376a29e386f0017e908876914c6bc0a15886b45a", 22_533_496),
    ("x86_64-apple-darwin", "6680a3d717b40d522eb4b5bc3ee564b12d78e1b9dfb4a04630d8f158640aa1d0", 22_007_255),
    ("x86_64-unknown-linux-gnu", "7bbc44ee15a9fc40f164506682064d1014695a9cbec99e3c1cba7ae7e37a2f4b", 31_121_343),
    ("aarch64-unknown-linux-gnu", "a430cb35e503b93af0722a968e98e04eeb708b088de08b5c9961efe345cd7083", 26_821_183),
    ("x86_64-pc-windows-msvc", "6d098792842b513c60c6e96f087257553cc705b9e06e8d7a200e10021eaf1c05", 22_422_103),
];
pub const POPULAR: [&str; 6] = ["numpy", "pandas", "matplotlib", "scipy", "sympy", "seaborn"];

const MAX_CODE: usize = 200_000;
const TIMEOUT: Duration = Duration::from_secs(90);
const MAX_FIGURES: usize = 16;

/// Credentials the app may have inherited that Python must never see.
pub const SECRET_ENV: [&str; 3] = ["SUPERMD_MCP_TOKEN", "REZE_MCP_TOKEN", "TUNNEL_TOKEN"];

/// Runs inside the chosen interpreter and reports through files: GTK's
/// (and Windows') runner, unchanged.
const RUNNER: &str = r#"
import sys
# The runner's own imports must not come from the note's folder (`python -c`
# puts the working directory first on sys.path); the cell's code may.
_cell_path = [entry for entry in sys.path if entry in ("", ".")]
sys.path[:] = [entry for entry in sys.path if entry not in ("", ".")]
import json, io, base64, contextlib, traceback, warnings
source_path, result_path = sys.argv[-2], sys.argv[-1]
with open(source_path, encoding="utf-8") as handle:
    payload = json.load(handle)
out = io.StringIO(); err = io.StringIO(); images = []; ok = True; plt = None; missing = None
try:
    try:
        import matplotlib
        matplotlib.use("Agg")
        import matplotlib.pyplot as plt
        # Defaults only: the reader's own matplotlibrc and the cell win.
        rc = matplotlib.rcParams
        for line in payload["plot"].splitlines():
            key, value = line.split(": ", 1)
            try:
                if rc[key] == matplotlib.rcParamsDefault[key]: rc[key] = value
            except Exception:
                pass
    except ImportError:
        plt = None
    # plt.show() has no window to open, and needs none: Reze shows the figures.
    warnings.filterwarnings("ignore", message=".*non-interactive, and thus cannot be shown")
    sys.path[:0] = _cell_path
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        exec(compile(payload["code"], "<Reze cell>", "exec"), {"__name__": "__main__"})
    if plt is not None:
        for number in plt.get_fignums()[:16]:
            data = io.BytesIO()
            plt.figure(number).savefig(data, format="svg", bbox_inches="tight")
            if data.tell() <= 8000000:
                images.append("data:image/svg+xml;base64," + base64.b64encode(data.getvalue()).decode())
except BaseException as error:
    ok = False
    frames = [frame for frame in traceback.extract_tb(error.__traceback__) if frame.filename == "<Reze cell>"]
    lines = payload["code"].splitlines()
    for frame in frames:
        text = lines[frame.lineno - 1].strip() if frame.lineno and frame.lineno <= len(lines) else ""
        err.write(f"Line {frame.lineno}" + (f": {text}" if text else "") + "\n")
    if isinstance(error, ModuleNotFoundError) and error.name:
        missing = error.name.split(".")[0]
    err.write("".join(traceback.format_exception_only(type(error), error)))
finally:
    if plt is not None:
        try: plt.close("all")
        except Exception: pass
with open(result_path, "w", encoding="utf-8") as handle:
    json.dump({"stdout": out.getvalue()[:200000], "stderr": err.getvalue()[:200000], "images": images, "ok": ok, "missing": missing}, handle)
"#;

const PROBE: &str = "import sys,json,os,sysconfig,importlib.util as u;\
print(json.dumps({'version':'%d.%d.%d'%sys.version_info[:3],\
'venv':sys.prefix!=getattr(sys,'base_prefix',sys.prefix),\
'conda':os.path.isdir(os.path.join(sys.prefix,'conda-meta')),\
'managed':sys.prefix==getattr(sys,'base_prefix',sys.prefix) and os.path.isfile(os.path.join(sysconfig.get_path('stdlib'),'EXTERNALLY-MANAGED')),\
'pip':u.find_spec('pip') is not None}))";

/// The canonical copy (handoff/python-optional-design.md §5).
pub const NOT_SET_UP: &str = "Python isn't set up yet.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    System,
    Venv,
    Conda,
    Reze,
}

#[derive(Clone, Debug)]
pub struct Interpreter {
    pub path: PathBuf,
    pub version: String,
    pub kind: Kind,
    /// PEP 668: packages may not be installed into it.
    pub managed: bool,
    pub pip: bool,
}

impl Interpreter {
    /// "Python 3.12" and the kind and home ("Virtual environment · ~/notes/.venv").
    pub fn label(&self) -> (String, String) {
        let short = self.version.rsplit_once('.').map_or(self.version.as_str(), |v| v.0);
        let dir = self.path.parent().map(|dir| if dir.ends_with("bin") || dir.ends_with("Scripts") { dir.parent().unwrap_or(dir) } else { dir });
        let home = dir.map(tilde).unwrap_or_default();
        let kind = match self.kind {
            Kind::System => "System",
            Kind::Venv => "Virtual environment",
            Kind::Conda => "Conda",
            Kind::Reze => "Reze's Python",
        };
        (format!("Python {short}"), format!("{kind} · {home}"))
    }
}

/// `dir` with the home folder as `~`.
fn tilde(dir: &Path) -> String {
    let home = home();
    match dir.strip_prefix(&home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => dir.display().to_string(),
    }
}

fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Reze's own data folder: on a Mac ~/Library/Application Support/reze
/// (the probe's own settings folder under `REZE_CONFIG_DIR`); on Linux
/// GTK's ~/.local/share/reze and on Windows the Windows app's
/// %LOCALAPPDATA%\Reze, so each app shares the Python Reze installs.
#[cfg(target_os = "macos")]
fn data_dir() -> PathBuf {
    crate::theme::config_dir().unwrap_or_else(|| home().join("Library/Application Support/reze"))
}

#[cfg(windows)]
fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join("AppData").join("Local"))
        .join("Reze")
}

#[cfg(not(any(target_os = "macos", windows)))]
fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
        .join("reze")
}

/// The python inside a `python -m venv` environment.
fn env_python(env: &Path) -> PathBuf {
    if cfg!(windows) {
        env.join("Scripts").join("python.exe")
    } else {
        env.join("bin").join("python3")
    }
}

/// The python of an install prefix (a standalone build, conda, pyenv, uv).
fn prefix_python(prefix: &Path) -> PathBuf {
    if cfg!(windows) {
        prefix.join("python.exe")
    } else {
        prefix.join("bin").join("python3")
    }
}

/// Where the one-click Python and its environment live.
pub fn own_root() -> PathBuf {
    data_dir().join("python")
}

pub fn own_installed() -> bool {
    own_env_python().is_file()
}

fn own_env_python() -> PathBuf {
    env_python(&own_root().join("env"))
}

/// The pinned build for `os` and `arch` (`std::env::consts`' names):
/// (target, sha256, size in bytes). None where nothing is pinned (32-bit,
/// Windows on Arm, other systems): Settings then offers no install.
fn build_for(os: &str, arch: &str) -> Option<(&'static str, &'static str, u64)> {
    let system = match os {
        "macos" => "-apple-darwin",
        "linux" => "-unknown-linux-gnu",
        "windows" => "-pc-windows-msvc",
        _ => return None,
    };
    BUILDS.iter().copied().find(|(target, _, _)| target.strip_suffix(system) == Some(arch))
}

/// The build for this computer.
fn build() -> Option<(&'static str, &'static str, u64)> {
    build_for(std::env::consts::OS, std::env::consts::ARCH)
}

/// Whether Reze can install its own Python here.
#[allow(dead_code)] // The GPUI page's; the AppKit page installs on Macs only.
pub fn can_install() -> bool {
    build().is_some()
}

/// The download for a pinned `target`.
fn build_url(target: &str) -> String {
    format!("{RELEASE}{target}-install_only_stripped.tar.gz")
}

/// `%SystemRoot%\System32`, where Windows keeps curl, tar and taskkill.
#[cfg(windows)]
fn system32() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("System32")
}

/// A system tool the install runs (`curl`, `tar`): the Mac's own copies;
/// on Windows those shipped in System32 (as the Windows app), never one
/// looked up by name; on Linux PATH's, as GTK.
#[cfg(target_os = "macos")]
fn tool(name: &str) -> PathBuf {
    Path::new("/usr/bin").join(name)
}

#[cfg(windows)]
fn tool(name: &str) -> PathBuf {
    system32().join(format!("{name}.exe"))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn tool(name: &str) -> PathBuf {
    PathBuf::from(name)
}

/// A Python process with nothing inherited that could steer it (Python
/// paths, startup files) or that it must not see (agent tokens).
fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    // Its own process group (GTK's `process_group(0)` / `setpgid(0, 0)`),
    // so Stop, a timeout and quitting can end every helper it starts too.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
        command.creation_flags(0x08000000 | 0x00000200);
    }
    command.stdin(Stdio::null());
    for key in ["PYTHONHOME", "PYTHONPATH", "PYTHONSTARTUP", "PYTHONINSPECT"] {
        command.env_remove(key);
    }
    // Cells are the person's code, but never hand them an agent credential.
    for key in SECRET_ENV {
        command.env_remove(key);
    }
    command.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1").env("MPLBACKEND", "Agg");
    command
}

/// Leaders of the process groups running now (GTK's `python_group.rs`).
static GROUPS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// Set once the app quits: anything spawned after that is ended at once.
static CLOSING: AtomicBool = AtomicBool::new(false);

fn groups() -> std::sync::MutexGuard<'static, Vec<u32>> {
    GROUPS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A child spawned by `command` and the process group it leads. Stopping
/// it kills the whole group, so helpers a cell started (a subprocess, a
/// multiprocessing pool) never outlive it or hold its pipes open.
struct Group {
    pid: u32,
    live: AtomicBool,
}

impl Group {
    fn new(pid: u32) -> Self {
        let mut active = groups();
        let closing = CLOSING.load(Ordering::Acquire);
        if closing {
            terminate(pid);
        } else {
            active.push(pid);
        }
        Self { pid, live: AtomicBool::new(!closing) }
    }

    /// Kill the group, once, unless `shutdown` already did.
    fn stop(&self) {
        let mut active = groups();
        if self.live.swap(false, Ordering::Relaxed) {
            if let Some(at) = active.iter().position(|pid| *pid == self.pid) {
                active.swap_remove(at);
                terminate(self.pid);
            }
        }
    }

    /// Forget the group without killing anything.
    #[cfg(not(unix))]
    fn release(&self) {
        let mut active = groups();
        if self.live.swap(false, Ordering::Relaxed) {
            active.retain(|pid| *pid != self.pid);
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        // Unix: as GTK, helpers left behind by a finished leader go with it
        // (the group id stays reserved while any member lives). Windows
        // finds a tree only through live parents, and a pid is reused as
        // soon as its handles close, so a finished one is only forgotten.
        #[cfg(unix)]
        self.stop();
        #[cfg(not(unix))]
        self.release();
    }
}

/// Kill the process group `pid` leads.
#[cfg(unix)]
fn terminate(pid: u32) {
    // Only leaders spawned by `command` (`process_group(0)`) are tracked; a
    // negative pid targets that private group, never the app's own.
    let Ok(pid) = libc::pid_t::try_from(pid) else { return };
    if pid > 1 {
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
}

/// Kill the process tree `pid` roots (Windows: `taskkill /T /F`).
#[cfg(windows)]
fn terminate(pid: u32) {
    use std::os::windows::process::CommandExt;
    let _ = Command::new(system32().join("taskkill.exe"))
        .args(["/T", "/F", "/PID"])
        .arg(pid.to_string())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(any(unix, windows)))]
fn terminate(_pid: u32) {}

/// End every running cell, probe, pip and install: call when the app quits
/// (GTK's `python_group::shutdown`). Anything started later ends at once.
pub fn shutdown() {
    let mut active = groups();
    CLOSING.store(true, Ordering::Release);
    for pid in active.drain(..) {
        terminate(pid);
    }
}

/// Wait for `child`, killing its process group after `limit` or when
/// `stop` is set. `child` must come from `command`.
fn wait(mut child: Child, limit: Duration, stop: Option<&AtomicBool>) -> Result<std::process::ExitStatus, String> {
    let group = Group::new(child.id());
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) => return Err(error.to_string()),
        }
        if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
            group.stop();
            let _ = child.kill();
            let _ = child.wait();
            return Err("Python cell stopped.".to_owned());
        }
        if start.elapsed() > limit {
            group.stop();
            let _ = child.kill();
            let _ = child.wait();
            return Err("Timed out.".to_owned());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// `command` to its end (30 min at most, or until `stop`), in its own
/// process group: GTK's `run_status`.
fn run_status(command: &mut Command, stop: Option<&AtomicBool>) -> Result<std::process::ExitStatus, String> {
    let child = command.spawn().map_err(|error| error.to_string())?;
    wait(child, Duration::from_secs(1800), stop)
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = std::fs::read_dir(dir).map(|entries| entries.flatten().map(|entry| entry.path()).collect()).unwrap_or_default();
    list.sort();
    list
}

/// `/usr/bin/python3` is a stub until Xcode or its Command Line Tools are
/// installed, and running the stub asks to install them: it is only listed
/// when the Python it starts is there.
fn system_stub_ready() -> bool {
    // Only the Mac's /usr/bin/python3 is a stub.
    if !cfg!(target_os = "macos") {
        return true;
    }
    let developer = [
        PathBuf::from("/Library/Developer/CommandLineTools"),
        PathBuf::from("/Applications/Xcode.app/Contents/Developer"),
    ];
    developer.iter().any(|dir| dir.join("usr/bin/python3").is_file())
}

/// Folders that hold Pythons besides PATH. On a Mac a Finder-launched app
/// gets only /usr/bin:/bin:/usr/sbin:/sbin, so Homebrew's and python.org's
/// are added; on Windows python.org's per-user installs; on Linux PATH
/// already has them (GTK looks nowhere else) but for ~/.local/bin.
#[cfg(target_os = "macos")]
fn extra_dirs() -> Vec<PathBuf> {
    let home = home();
    let mut dirs = vec![PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin"), home.join(".local/bin")];
    for version in children(Path::new("/Library/Frameworks/Python.framework/Versions")) {
        if version.file_name().is_some_and(|name| name != "Current") {
            dirs.push(version.join("bin"));
        }
    }
    dirs
}

#[cfg(windows)]
fn extra_dirs() -> Vec<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|path| path.is_absolute());
    local.map(|local| children(&local.join("Programs").join("Python"))).unwrap_or_default()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn extra_dirs() -> Vec<PathBuf> {
    vec![home().join(".local/bin")]
}

/// PATH's folders and `extra_dirs`, where Pythons and uv are looked for.
/// Only absolute folders: a relative PATH entry names whatever folder the
/// app started in. Never the Microsoft Store's stubs, which open the Store
/// instead of running (the Windows app's rule).
fn search_dirs() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect::<Vec<_>>()).unwrap_or_default();
    path.into_iter().chain(extra_dirs()).filter(|dir| dir.is_absolute() && !store_stub(dir)).collect()
}

fn store_stub(dir: &Path) -> bool {
    cfg!(windows) && dir.to_string_lossy().to_ascii_lowercase().contains("windowsapps")
}

fn python_name(name: &str) -> bool {
    if cfg!(windows) {
        return name.eq_ignore_ascii_case("python.exe") || name.eq_ignore_ascii_case("python3.exe");
    }
    name == "python3" || name.strip_prefix("python3.").is_some_and(|minor| !minor.is_empty() && minor.chars().all(|c| c.is_ascii_digit()))
}

/// Places a Python may be, cheapest first; duplicates are dropped later.
fn candidates(folder: Option<&Path>) -> Vec<PathBuf> {
    let home = home();
    let mut found = vec![own_env_python()];
    let mut seen_dirs = std::collections::HashSet::new();
    for dir in search_dirs() {
        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
        if !seen_dirs.insert(dir.clone()) {
            continue;
        }
        for python in children(&dir) {
            let name = python.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            if !python_name(name) {
                continue;
            }
            if dir == Path::new("/usr/bin") && !system_stub_ready() {
                continue;
            }
            found.push(python);
        }
    }
    for name in [".venv", "venv"] {
        found.push(env_python(&home.join(name)));
    }
    for env in children(&home.join(".virtualenvs")) {
        found.push(env_python(&env));
    }
    for version in children(&home.join(".pyenv/versions")) {
        found.push(prefix_python(&version));
    }
    let conda = ["miniconda3", "anaconda3", "miniforge3", "mambaforge", ".conda"].map(|base| home.join(base));
    let shared: &[&str] = if cfg!(windows) { &[] } else { &["/opt/miniconda3", "/opt/anaconda3", "/opt/homebrew/Caskroom/miniforge/base"] };
    for base in conda.into_iter().chain(shared.iter().map(|base| PathBuf::from(*base))) {
        found.push(prefix_python(&base));
        for env in children(&base.join("envs")) {
            found.push(prefix_python(&env));
        }
    }
    for version in children(&uv_pythons()) {
        found.push(prefix_python(&version));
    }
    for env in children(&data_dir().join("envs")) {
        found.push(env_python(&env));
    }
    // The open folder's environments may be on PATH too: never probe them
    // (or anything else inside the folder) while discovering.
    let project = project_envs(folder);
    found.retain(|path| outside_folder(path, folder, &project, &home));
    found
}

/// Where `uv python install` puts Pythons: uv's data folder
/// (`$XDG_DATA_HOME/uv/python`, as GTK; %APPDATA%\uv\python on Windows).
fn uv_pythons() -> PathBuf {
    if cfg!(windows) {
        let roaming = std::env::var_os("APPDATA").map(PathBuf::from).filter(|path| path.is_absolute());
        return roaming.unwrap_or_else(|| home().join("AppData").join("Roaming")).join("uv").join("python");
    }
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
        .join("uv/python")
}

/// Whether discovery may run `path`: it is in none of the open folder's
/// environments, nor in the folder itself (unless the folder holds the
/// home folder, as `/` or `/Users` would). GTK's `candidates` filter.
fn outside_folder(path: &Path, folder: Option<&Path>, project: &[PathBuf], home: &Path) -> bool {
    let folder = folder.filter(|root| !home.starts_with(root));
    !project.iter().any(|env| path.starts_with(env)) && !folder.is_some_and(|root| path.starts_with(root))
}

/// The open folder's `.venv` and `venv` and its parents' up to home
/// (GTK's `project_envs`), as real paths. A linked env folder is skipped.
fn project_envs(folder: Option<&Path>) -> Vec<PathBuf> {
    let home = home();
    let mut envs = Vec::new();
    for dir in folder.into_iter().flat_map(Path::ancestors) {
        if dir == home || dir.parent().is_none() {
            break;
        }
        for name in [".venv", "venv"] {
            let path = dir.join(name);
            if path.is_symlink() {
                continue;
            }
            if let Ok(path) = path.canonicalize() {
                envs.push(path);
            }
        }
    }
    envs
}

/// The Python version a `pyvenv.cfg` records (`version_info` from uv,
/// `version` from `python -m venv`), read as `site.py` reads the file:
/// `key = value` lines, keys case-insensitive, other lines ignored.
fn pyvenv_version(text: &str) -> Option<String> {
    let mut version = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim().to_ascii_lowercase().as_str() {
            "version_info" => return Some(value.to_owned()),
            "version" => version = Some(value.to_owned()),
            _ => {}
        }
    }
    version
}

/// "3.12" of "3.12.4" (or of "3.12.4.final.0").
fn minor_version(version: &str) -> String {
    version.split('.').take(2).collect::<Vec<_>>().join(".")
}

/// A folder environment, from its metadata alone (GTK's
/// `folder_interpreter`): a venv runs startup hooks (`.pth` files) even
/// under `-I`, so one shipped in a downloaded folder is never run just to
/// list it. It must have `pyvenv.cfg`, and its `bin/python3` must link to
/// an interpreter discovery already trusts (outside the folder), whose
/// version it takes; a `pyvenv.cfg` naming another version is refused. It
/// runs only when someone chooses it or runs a cell with it.
fn folder_interpreter(env: &Path, trusted: &[Interpreter]) -> Option<Interpreter> {
    let path = env.join("bin/python3");
    let mut cfg = String::new();
    std::fs::File::open(env.join("pyvenv.cfg")).ok()?.take(64 * 1024).read_to_string(&mut cfg).ok()?;
    if !path.is_symlink() {
        return None;
    }
    let target = path.canonicalize().ok()?;
    if !target.is_file() || target.starts_with(env.parent()?) {
        return None;
    }
    let base = trusted.iter().find(|base| base.path.canonicalize().ok().as_ref() == Some(&target))?;
    if pyvenv_version(&cfg).is_some_and(|version| minor_version(&version) != minor_version(&base.version)) {
        return None;
    }
    Some(Interpreter {
        version: base.version.clone(),
        kind: Kind::Venv,
        managed: false,
        pip: env.join("bin/pip").is_file() || env.join("bin/pip3").is_file(),
        path,
    })
}

/// Ask one interpreter what it is (5 s at most).
pub fn probe(path: &Path) -> Option<Interpreter> {
    let mut child = command(path).args(["-I", "-c", PROBE]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = BufReader::new(stdout).take(64 * 1024).read_to_string(&mut text);
        text
    });
    let status = wait(child, Duration::from_secs(5), None).ok()?;
    let text = reader.join().ok()?;
    if !status.success() {
        return None;
    }
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    let kind = if path.starts_with(own_root()) || path.starts_with(data_dir().join("envs")) {
        Kind::Reze
    } else if value["conda"].as_bool() == Some(true) {
        Kind::Conda
    } else if value["venv"].as_bool() == Some(true) {
        Kind::Venv
    } else {
        Kind::System
    };
    Some(Interpreter {
        path: path.to_path_buf(),
        version: value["version"].as_str()?.to_owned(),
        kind,
        managed: value["managed"].as_bool() == Some(true),
        pip: value["pip"].as_bool() == Some(true),
    })
}

/// Every working interpreter, each once (by its real path; a venv's
/// python links to its base, so venvs are told apart by their folder).
pub fn discover(folder: Option<&Path>) -> Vec<Interpreter> {
    // For the probe: a Mac with no Python, to show Settings' first-run copy.
    if std::env::var_os("REZE_PROBE_NO_PYTHON").is_some() {
        return Vec::new();
    }
    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    // The saved choice too (a venv picked with Choose another Python…),
    // so it is listed and ticked after a restart rather than its base.
    // Not when it is in the open folder: that one is listed from its
    // metadata below, as the folder's other environments are.
    let home = home();
    let project = project_envs(folder);
    let chosen = chosen().and_then(|path| resolve(&path)).filter(|path| outside_folder(path, folder, &project, &home));
    for path in candidates(folder).into_iter().chain(chosen) {
        if !path.is_file() {
            continue;
        }
        let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let prefix = path.parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default();
        let venv = prefix.join("pyvenv.cfg").is_file();
        let key = if venv { prefix } else { real };
        if !seen.insert(key) {
            continue;
        }
        if let Some(found) = probe(&path) {
            list.push(found);
        }
    }
    // After the trusted ones, so a folder environment linking to one of
    // them never becomes the first (default) Python.
    let trusted = list.len();
    for env in project {
        if let Some(local) = folder_interpreter(&env, &list[..trusted]) {
            if seen.insert(env) {
                list.push(local);
            }
        }
    }
    list
}

/// The interpreter chosen in Settings › Python, if any.
pub fn chosen() -> Option<PathBuf> {
    crate::theme::load()
        .get("pythonInterpreter")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

pub fn set_chosen(path: Option<&Path>) {
    let value = path.map_or(Value::Null, |path| Value::String(path.to_string_lossy().into_owned()));
    if let Err(error) = crate::theme::save("pythonInterpreter", value) {
        eprintln!("Could not save the Python choice: {error}");
    }
}

/// The interpreter cells run with: the chosen one, else Reze's own when
/// installed, else the first `python3` found on PATH or the system's usual
/// folders (never Xcode's stub when it would only ask to install itself,
/// nor the Microsoft Store's).
pub fn interpreter() -> Option<PathBuf> {
    if let Some(chosen) = chosen() {
        return Some(chosen);
    }
    if own_installed() {
        return Some(own_env_python());
    }
    search_dirs()
        .into_iter()
        .filter(|dir| dir != Path::new("/usr/bin") || system_stub_ready())
        .flat_map(|dir| {
            let names: &[&str] = if cfg!(windows) { &["python.exe", "python3.exe"] } else { &["python3"] };
            names.iter().map(move |name| dir.join(name))
        })
        .find(|python| python.is_file())
}

/// What a cell printed and drew.
#[derive(Clone, Debug)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
    /// SVG documents, one per figure.
    pub figures: Vec<String>,
    pub ok: bool,
    /// The top-level module a ModuleNotFoundError named.
    pub missing: Option<String>,
}

/// A scratch folder for one run, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (std::process::id(), Instant::now(), std::thread::current().id()).hash(&mut hasher);
        let dir = std::env::temp_dir().join(format!("reze-cell-{:016x}", hasher.finish()));
        std::fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run `code` with `python` in `cwd` (the note's folder, else a scratch
/// folder) until it ends, 90 s pass or `stop` is set.
pub fn run(python: Option<&Path>, code: &str, cwd: Option<&Path>, stop: &AtomicBool) -> Result<Output, String> {
    if code.len() > MAX_CODE {
        return Err("Python cell exceeds 200 KB".to_owned());
    }
    let Some(python) = python else { return Err(NOT_SET_UP.to_owned()) };
    let scratch = Scratch::new().map_err(|error| format!("Could not prepare the cell: {error}"))?;
    let (source, result) = (scratch.0.join("cell.json"), scratch.0.join("result.json"));
    std::fs::write(&source, serde_json::json!({ "code": code, "plot": smd_core::plot::DEFAULTS }).to_string()).map_err(|error| format!("Could not prepare the cell: {error}"))?;
    let cwd = cwd.filter(|path| path.is_dir()).unwrap_or(&scratch.0);
    let spawned = command(python)
        .arg("-c")
        .arg(RUNNER)
        .arg(&source)
        .arg(&result)
        .current_dir(cwd)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound || chosen().is_none() => return Err(NOT_SET_UP.to_owned()),
        Err(error) => {
            return Err(format!("Could not start {}: {error}. Choose an interpreter in Settings › Python.", python.display()));
        }
    };
    let stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(stderr) = stderr {
            let _ = BufReader::new(stderr).take(256 * 1024).read_to_string(&mut text);
        }
        text
    });
    wait(child, TIMEOUT, Some(stop))?;
    let stderr = reader.join().unwrap_or_default();
    let Ok(text) = std::fs::read_to_string(&result) else {
        let reason = stderr.trim();
        let mut from = reason.len().saturating_sub(2000);
        while !reason.is_char_boundary(from) {
            from += 1;
        }
        return Err(if reason.is_empty() { "Python exited without a result.".to_owned() } else { reason[from..].to_owned() });
    };
    parse(&text)
}

pub fn parse(text: &str) -> Result<Output, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| "The cell's result was unreadable.".to_owned())?;
    let field = |name: &str| value.get(name).and_then(Value::as_str).unwrap_or("").to_owned();
    let figures = value
        .get("images")
        .and_then(Value::as_array)
        .map(|images| {
            images
                .iter()
                .filter_map(|image| image.as_str()?.strip_prefix("data:image/svg+xml;base64,"))
                .filter_map(base64_decode)
                .filter_map(|bytes| String::from_utf8(bytes).ok())
                .take(MAX_FIGURES)
                .collect()
        })
        .unwrap_or_default();
    Ok(Output {
        stdout: field("stdout"),
        stderr: field("stderr"),
        figures,
        ok: value.get("ok").and_then(Value::as_bool).unwrap_or(false),
        missing: value.get("missing").and_then(Value::as_str).filter(|name| !name.is_empty()).map(str::to_owned),
    })
}

/// Standard base64 (with padding), as Python's `b64encode` writes it.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let bytes: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().rev().take_while(|c| **c == b'=').count();
        if pad > 2 {
            return None;
        }
        let mut word = 0u32;
        for (at, c) in chunk.iter().enumerate() {
            let digit = if at >= 4 - pad { 0 } else { value(*c)? };
            word = (word << 6) | digit;
        }
        let three = [(word >> 16) as u8, (word >> 8) as u8, word as u8];
        out.extend_from_slice(&three[..3 - pad]);
    }
    Some(out)
}

/// Progress of a long task, for the Settings page.
pub enum Progress {
    /// Downloaded fraction, 0–1.
    Download(f64),
    Line(String),
}

/// The SHA-256 of everything `reader` yields, in lowercase hex.
fn sha256_hex(mut reader: impl Read) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    std::io::copy(&mut reader, &mut hasher)?;
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The download's checksum, computed here (as GTK and the Windows app)
/// rather than by a system tool that may not be there.
fn sha256_file(path: &Path) -> Result<String, String> {
    std::fs::File::open(path).and_then(|file| sha256_hex(file)).map_err(|_| "could not check the download.".to_owned())
}

/// Install Reze's own Python and an environment for it; returns its python.
pub fn install_python(cancel: &AtomicBool, report: &dyn Fn(Progress)) -> Result<PathBuf, String> {
    let Some((target, sha256, bytes)) = build() else {
        return Err("There is no Python build for this processor.".to_owned());
    };
    let root = own_root();
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    let archive = root.join("python.tar.gz");
    let url = build_url(target);
    let mut child = command(&tool("curl"))
        .args(["--location", "--fail", "--silent", "--show-error", "--proto", "=https", "--max-time", "1800", "--output"])
        .arg(&archive)
        .arg(&url)
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "curl is not available.".to_owned())?;
    let group = Group::new(child.id());
    // Progress from the file's growth while curl runs.
    let mut last = -1.0;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => return Err(error.to_string()),
        }
        if cancel.load(Ordering::Relaxed) {
            group.stop();
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&archive);
            return Err("Stopped.".to_owned());
        }
        let size = std::fs::metadata(&archive).map_or(0, |meta| meta.len());
        let fraction = (size as f64 / bytes as f64).min(0.99);
        if fraction - last >= 0.01 {
            last = fraction;
            report(Progress::Download(fraction));
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    drop(group);
    if !status.success() {
        let _ = std::fs::remove_file(&archive);
        return Err("the download failed. Check your connection.".to_owned());
    }
    report(Progress::Download(1.0));
    let digest = sha256_file(&archive)?;
    if digest != sha256 {
        let _ = std::fs::remove_file(&archive);
        return Err("the download was damaged or changed; nothing was installed.".to_owned());
    }
    let _ = std::fs::remove_dir_all(root.join("python"));
    let status = run_status(command(&tool("tar")).arg("-xzf").arg(&archive).arg("-C").arg(&root), Some(cancel))?;
    let _ = std::fs::remove_file(&archive);
    let base = prefix_python(&root.join("python"));
    if !status.success() || !base.is_file() {
        return Err("could not unpack Python.".to_owned());
    }
    let _ = std::fs::remove_dir_all(root.join("env"));
    let status = run_status(command(&base).args(["-m", "venv"]).arg(root.join("env")), Some(cancel))?;
    let python = own_env_python();
    if !status.success() || !python.is_file() {
        return Err("could not create its environment.".to_owned());
    }
    Ok(python)
}

/// Remove Reze's own Python and private environments (other interpreters
/// are never touched).
pub fn remove_own() -> std::io::Result<()> {
    let _ = std::fs::remove_dir_all(data_dir().join("envs"));
    match std::fs::remove_dir_all(own_root()) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Whether `path` is Reze's own Python or one of its private environments.
pub fn is_own(path: &Path) -> bool {
    path.starts_with(own_root()) || path.starts_with(data_dir().join("envs"))
}

/// A private environment made from `base` (an externally managed Python,
/// such as Homebrew's), without its packages; returns its python.
pub fn private_env(base: &Path) -> Result<PathBuf, String> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    base.hash(&mut hasher);
    let dir = data_dir().join("envs").join(format!("{:016x}", hasher.finish()));
    let status = run_status(command(base).args(["-m", "venv"]).arg(&dir), None)?;
    let python = env_python(&dir);
    if !status.success() || !python.is_file() {
        // Debian and Ubuntu ship venv separately (GTK's copy).
        return Err(if cfg!(target_os = "linux") {
            "Could not create the environment. On Debian and Ubuntu, install python3-venv."
        } else {
            "Could not create the environment."
        }
        .to_owned());
    }
    Ok(python)
}

/// `name` (`uv`, `python3`) in `search_dirs`; `.exe` is added on Windows.
fn which(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) && Path::new(name).extension().is_none() { format!("{name}.exe") } else { name.to_owned() };
    search_dirs().into_iter().map(|dir| dir.join(&file)).find(|path| path.is_file())
}

pub fn has_uv() -> bool {
    which("uv").is_some()
}

/// `pip` (or `uv pip` when uv is installed) with live output.
pub fn pip(python: &Path, args: &[&str], cancel: &AtomicBool, report: &dyn Fn(Progress)) -> Result<(), String> {
    let mut command = match which("uv") {
        Some(uv) => {
            let mut command = command(&uv);
            command.arg("pip").args(args).arg("--python").arg(python);
            command
        }
        None => {
            let mut command = command(python);
            command.args(["-m", "pip"]).args(args).arg("--disable-pip-version-check");
            command
        }
    };
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|error| error.to_string())?;
    let group = Group::new(child.id());
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let readers: Vec<_> = [
        child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
        child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|pipe| {
        let lines = lines.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if let Ok(mut lines) = lines.lock() {
                    lines.push(line);
                }
            }
        })
    })
    .collect();
    let mut shown = 0;
    let start = Instant::now();
    let flush = |shown: &mut usize| {
        if let Ok(lines) = lines.lock() {
            for line in &lines[*shown..] {
                report(Progress::Line(line.clone()));
            }
            *shown = lines.len();
        }
    };
    let status = loop {
        flush(&mut shown);
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => return Err(error.to_string()),
        }
        if cancel.load(Ordering::Relaxed) || start.elapsed() > Duration::from_secs(30 * 60) {
            group.stop();
            let _ = child.kill();
            let _ = child.wait();
            return Err("Stopped.".to_owned());
        }
        std::thread::sleep(Duration::from_millis(60));
    };
    // A helper may still hold the pipes; on Unix its group goes now.
    drop(group);
    for reader in readers {
        let _ = reader.join();
    }
    flush(&mut shown);
    if status.success() {
        Ok(())
    } else {
        Err(lines
            .lock()
            .ok()
            .and_then(|lines| lines.iter().rev().find(|line| line.contains("ERROR") || line.contains("error")).cloned())
            .unwrap_or_else(|| "pip failed.".into()))
    }
}

/// Add pip to a Python that has none.
pub fn ensure_pip(python: &Path) -> Result<(), String> {
    let status = run_status(command(python).args(["-m", "ensurepip", "--upgrade"]), None)?;
    status.success().then_some(()).ok_or_else(|| "Could not add pip.".to_owned())
}

/// Installed packages: (name, version), sorted by name.
pub fn packages(python: &Path) -> Vec<(String, String)> {
    let output = match which("uv") {
        Some(uv) => command(&uv).args(["pip", "list", "--format=json", "--python"]).arg(python).output(),
        None => command(python).args(["-m", "pip", "list", "--format=json", "--disable-pip-version-check"]).output(),
    };
    let mut list: Vec<(String, String)> = output
        .ok()
        .and_then(|output| serde_json::from_slice::<Value>(&output.stdout).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|item| Some((item["name"].as_str()?.to_owned(), item["version"].as_str()?.to_owned())))
        .filter(|(name, _)| !matches!(name.to_ascii_lowercase().as_str(), "pip" | "setuptools" | "wheel"))
        .collect();
    list.sort_by_key(|(name, _)| name.to_ascii_lowercase());
    list
}

/// A package spec someone typed: a name, optionally with extras and a
/// version (`pandas`, `scikit-learn==1.5`, `numpy>=2`). Refuses options and
/// paths, so the field can only ever name a package.
pub fn valid_spec(spec: &str) -> bool {
    let spec = spec.trim();
    !spec.is_empty()
        && spec.len() <= 120
        && spec.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && spec.chars().all(|c| c.is_ascii_alphanumeric() || "-_.[],=<>!~ ".contains(c))
}

/// The package name in a spec (`scikit-learn==1.5` → `scikit-learn`).
pub fn spec_name(spec: &str) -> &str {
    let spec = spec.trim();
    let end = spec.find(|c: char| "[=<>!~ ,".contains(c)).unwrap_or(spec.len());
    &spec[..end]
}

/// The pip name for a module a cell could not import.
pub fn package_for_module(module: &str) -> &str {
    match module {
        "sklearn" => "scikit-learn",
        "cv2" => "opencv-python",
        "PIL" => "pillow",
        "yaml" => "pyyaml",
        "bs4" => "beautifulsoup4",
        other => other,
    }
}

/// A bare command name (`python3`) as its path; a path as it is.
pub fn resolve(python: &Path) -> Option<PathBuf> {
    if python.components().count() > 1 {
        return Some(python.to_path_buf());
    }
    which(&python.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Settings › Python and a cell do, against this computer's Python.
    /// Run alone, with a throwaway home (`cargo test python_end_to_end --
    /// --ignored`): it makes an environment there and downloads a package.
    #[test]
    #[ignore = "needs Python and the network"]
    fn python_end_to_end() {
        let found = discover(None);
        println!("found: {:?}", found.iter().map(|item| (&item.path, &item.version, item.managed, item.pip)).collect::<Vec<_>>());
        let stop = AtomicBool::new(false);
        // A computer without one gets Reze's own, as the button does.
        let base = interpreter().unwrap_or_else(|| install_python(&stop, &|_| {}).unwrap());
        let output = run(Some(&base), "import sys\nprint(sys.version_info[0] * 14)", None, &stop).unwrap();
        assert!(output.ok && output.stdout.trim() == "42", "{output:?}");
        let missing = run(Some(&base), "import no_such_module_here", None, &stop).unwrap();
        assert_eq!(missing.missing.as_deref(), Some("no_such_module_here"), "{missing:?}");
        let python = private_env(&base).unwrap();
        ensure_pip(&python).unwrap();
        pip(&python, &["install", "six"], &stop, &|step| {
            if let Progress::Line(line) = step {
                println!("{line}");
            }
        })
        .unwrap();
        assert!(packages(&python).iter().any(|(name, _)| name == "six"));
        let used = run(Some(&python), "import six\nprint('ok')", None, &stop).unwrap();
        assert!(used.ok, "{used:?}");
        remove_own().unwrap();
        assert!(!python.is_file());
    }

    #[test]
    fn parses_runner_results() {
        let output = parse(r#"{"stdout":"4\n","stderr":"","images":["data:image/svg+xml;base64,PHN2Zy8+","data:image/png;base64,AA=="],"ok":true,"missing":null}"#).unwrap();
        assert_eq!(output.stdout, "4\n");
        assert!(output.ok);
        assert_eq!(output.figures, vec!["<svg/>".to_owned()]);
        assert!(output.missing.is_none());
        let failed = parse(r#"{"stdout":"","stderr":"x","images":[],"ok":false,"missing":"numpy"}"#).unwrap();
        assert_eq!(failed.missing.as_deref(), Some("numpy"));
        assert!(parse("not json").is_err());
    }

    #[test]
    fn base64_matches_python() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("aGk=").unwrap(), b"hi");
        assert_eq!(base64_decode("YWJj").unwrap(), b"abc");
        assert!(base64_decode("abc").is_none());
    }

    #[test]
    fn reads_the_version_a_pyvenv_cfg_records() {
        // python -m venv
        let venv = "home = /usr/bin\ninclude-system-site-packages = false\nversion = 3.12.4\nexecutable = /usr/bin/python3.12\n";
        assert_eq!(pyvenv_version(venv).as_deref(), Some("3.12.4"));
        // uv writes version_info, preferred wherever it is.
        let uv = "home = /x/bin\nimplementation = CPython\nversion_info = 3.13.1\nVersion = 3.9.0\n";
        assert_eq!(pyvenv_version(uv).as_deref(), Some("3.13.1"));
        // Keys are case-insensitive; blank values and other lines ignored.
        assert_eq!(pyvenv_version("# note\nVERSION=3.11.2\nversion_info =\n").as_deref(), Some("3.11.2"));
        assert_eq!(pyvenv_version("home = /usr/bin\n"), None);
        assert_eq!(pyvenv_version(""), None);
        assert_eq!(minor_version("3.12.4"), "3.12");
        assert_eq!(minor_version("3.12.4.final.0"), "3.12");
        assert_eq!(minor_version("3"), "3");
    }

    #[test]
    fn discovery_never_runs_anything_in_the_open_folder() {
        let home = Path::new("/home/someone");
        let folder = home.join("Downloads/notes");
        let project = vec![folder.join(".venv"), home.join("Downloads/venv")];
        // Its environments (on PATH or not) and anything else in it.
        assert!(!outside_folder(&folder.join(".venv/bin/python3"), Some(&folder), &project, home));
        assert!(!outside_folder(&home.join("Downloads/venv/bin/python3"), Some(&folder), &project, home));
        assert!(!outside_folder(&folder.join("tools/python3"), Some(&folder), &project, home));
        // Everything else may be probed.
        assert!(outside_folder(Path::new("/usr/bin/python3"), Some(&folder), &project, home));
        assert!(outside_folder(&home.join(".venv/bin/python3"), Some(&folder), &project, home));
        assert!(outside_folder(&folder.join(".venv/bin/python3"), None, &[], home));
        // A folder holding home (`/`, `/home`) does not hide every Python;
        // its own environments still are.
        assert!(outside_folder(Path::new("/usr/bin/python3"), Some(Path::new("/")), &[], home));
        assert!(!outside_folder(Path::new("/.venv/bin/python3"), Some(Path::new("/")), &[PathBuf::from("/.venv")], home));
    }

    #[test]
    #[cfg(unix)]
    fn folder_environments_are_listed_from_metadata_alone() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let notes = tempfile::tempdir().unwrap();
        let notes = notes.path().canonicalize().unwrap();
        // A "trusted" base outside the notes folder, and a marker any run
        // of a folder program would leave.
        let outside = tempfile::tempdir().unwrap();
        let outside = outside.path().canonicalize().unwrap();
        let marker = outside.join("ran");
        let base_path = outside.join("python3.12");
        std::fs::write(&base_path, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
        std::fs::set_permissions(&base_path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let trusted = [Interpreter { path: base_path.clone(), version: "3.12.4".into(), kind: Kind::System, managed: true, pip: true }];

        let env = notes.join(".venv");
        std::fs::create_dir_all(env.join("bin")).unwrap();
        let executable = env.join("bin/python3");
        symlink(&base_path, &executable).unwrap();
        // No pyvenv.cfg: not an environment.
        assert!(folder_interpreter(&env, &trusted).is_none());
        std::fs::write(env.join("pyvenv.cfg"), "home = /usr/bin\nversion = 3.12.4\n").unwrap();
        // Nothing trusted to link to.
        assert!(folder_interpreter(&env, &[]).is_none());
        let listed = folder_interpreter(&env, &trusted).unwrap();
        assert_eq!(listed.path, executable);
        assert_eq!(listed.version, "3.12.4");
        assert_eq!(listed.kind, Kind::Venv);
        assert!(!listed.managed);
        assert!(!listed.pip);
        std::fs::write(env.join("bin/pip"), "").unwrap();
        assert!(folder_interpreter(&env, &trusted).unwrap().pip);
        // A pyvenv.cfg for another Python than the link's is refused.
        std::fs::write(env.join("pyvenv.cfg"), "version_info = 3.9.1\n").unwrap();
        assert!(folder_interpreter(&env, &trusted).is_none());
        std::fs::write(env.join("pyvenv.cfg"), "").unwrap();
        assert!(folder_interpreter(&env, &trusted).is_some());
        // A link to a program in the folder, even a "trusted" one there.
        std::fs::remove_file(&executable).unwrap();
        let sibling = notes.join("python3");
        std::fs::write(&sibling, "").unwrap();
        symlink(&sibling, &executable).unwrap();
        let planted = [Interpreter { path: sibling.clone(), ..trusted[0].clone() }];
        assert!(folder_interpreter(&env, &planted).is_none());
        assert!(folder_interpreter(&env, &trusted).is_none());
        // A copied (not linked) executable.
        std::fs::remove_file(&executable).unwrap();
        std::fs::copy(&base_path, &executable).unwrap();
        assert!(folder_interpreter(&env, &trusted).is_none());
        // Listing the folder never ran anything, and candidates skip it.
        assert!(!marker.exists());
        assert_eq!(project_envs(Some(&notes)).first(), Some(&env));
        assert!(!candidates(Some(&notes)).iter().any(|path| path.starts_with(&notes)));
    }

    /// Stop and a timeout end the cell's helpers too, so their copies of
    /// the pipes close at once; other groups are untouched (GTK's test).
    #[test]
    #[cfg(unix)]
    fn stop_and_timeout_kill_the_whole_process_group() {
        let mut other = command(Path::new("sleep")).arg("4").spawn().unwrap();
        let other_group = Group::new(other.id());
        for stop in [true, false] {
            let mut child = command(Path::new("sh")).args(["-c", "sleep 3 & echo ready; wait"]).stdout(Stdio::piped()).spawn().unwrap();
            let mut reader = BufReader::new(child.stdout.take().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "ready\n");
            let start = Instant::now();
            assert!(wait(child, Duration::from_millis(60), Some(&AtomicBool::new(stop))).is_err());
            // EOF: the backgrounded sleep, which held stdout, is gone.
            assert_eq!(reader.read_line(&mut line).unwrap(), 0);
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        assert!(other.try_wait().unwrap().is_none());
        other_group.stop();
        other.wait().unwrap();
    }

    /// A leader that exits leaves no helper holding the probe's pipe.
    #[test]
    #[cfg(unix)]
    fn probe_releases_pipes_inherited_by_helpers() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let executable = folder.path().join("python");
        std::fs::write(&executable, "#!/bin/sh\nsleep 3 &\nexit 1\n").unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let start = Instant::now();
        assert!(probe(&executable).is_none());
        assert!(start.elapsed() < Duration::from_secs(2), "probe waited for the helper");
    }

    #[test]
    fn specs_only_name_packages() {
        assert!(valid_spec("pandas"));
        assert!(valid_spec("scikit-learn==1.5"));
        assert!(valid_spec("numpy>=2,<3"));
        assert!(valid_spec("requests[socks]"));
        assert!(!valid_spec("--index-url=http://x"));
        assert!(!valid_spec("../evil"));
        assert!(!valid_spec("/tmp/wheel.whl"));
        assert!(!valid_spec(""));
        assert_eq!(spec_name("scikit-learn==1.5"), "scikit-learn");
        assert_eq!(spec_name("requests[socks]"), "requests");
        assert_eq!(package_for_module("sklearn"), "scikit-learn");
    }

    #[test]
    fn every_system_has_its_pinned_build() {
        for (target, sha, size) in BUILDS {
            assert_eq!(sha.len(), 64);
            assert!(sha.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(size > 10_000_000);
            assert!(!target.contains('/'));
        }
        assert_eq!(build_for("macos", "aarch64").unwrap().0, "aarch64-apple-darwin");
        assert_eq!(build_for("macos", "x86_64").unwrap().0, "x86_64-apple-darwin");
        // GTK's pins, byte for byte.
        let linux = build_for("linux", "x86_64").unwrap();
        assert_eq!(linux, ("x86_64-unknown-linux-gnu", "7bbc44ee15a9fc40f164506682064d1014695a9cbec99e3c1cba7ae7e37a2f4b", 31_121_343));
        assert_eq!(build_for("linux", "aarch64").unwrap().1, "a430cb35e503b93af0722a968e98e04eeb708b088de08b5c9961efe345cd7083");
        // The Windows app's pin.
        assert_eq!(build_for("windows", "x86_64").unwrap().1, "6d098792842b513c60c6e96f087257553cc705b9e06e8d7a200e10021eaf1c05");
        // Nothing pinned: no install offered, never another system's build.
        assert!(build_for("windows", "aarch64").is_none());
        assert!(build_for("linux", "x86").is_none());
        assert!(build_for("freebsd", "x86_64").is_none());
        assert!(build_for("linux", "x86_64-unknown").is_none());
        // This computer's, if any, is its own system's.
        if let Some((target, _, _)) = build() {
            assert!(target.starts_with(std::env::consts::ARCH));
        }
    }

    #[test]
    fn downloads_come_from_the_pinned_release() {
        assert_eq!(
            build_url("x86_64-unknown-linux-gnu"),
            "https://github.com/astral-sh/python-build-standalone/releases/download/20261208/cpython-3.13.18%2B20261208-x86_64-unknown-linux-gnu-install_only_stripped.tar.gz"
        );
        assert_eq!(
            build_url("x86_64-pc-windows-msvc"),
            "https://github.com/astral-sh/python-build-standalone/releases/download/20261208/cpython-3.13.18%2B20261208-x86_64-pc-windows-msvc-install_only_stripped.tar.gz"
        );
        assert!(build_url("aarch64-apple-darwin").starts_with("https://"));
    }

    #[test]
    fn checksums_are_computed_in_process() {
        assert_eq!(sha256_hex(&b""[..]).unwrap(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(&b"abc"[..]).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"abc").unwrap();
        assert_eq!(sha256_file(file.path()).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(sha256_file(Path::new("/no/such/reze/archive")).is_err());
    }

    #[test]
    fn layouts_and_tools_follow_the_system() {
        let env = Path::new("envs").join("x");
        if cfg!(windows) {
            assert_eq!(env_python(&env), env.join("Scripts").join("python.exe"));
            assert_eq!(prefix_python(&env), env.join("python.exe"));
            assert!(tool("curl").ends_with("System32/curl.exe") || tool("curl").ends_with(r"System32\curl.exe"));
        } else {
            assert_eq!(env_python(&env), env.join("bin").join("python3"));
            assert_eq!(prefix_python(&env), env.join("bin").join("python3"));
        }
        if cfg!(target_os = "macos") {
            assert_eq!(tool("tar"), Path::new("/usr/bin/tar"));
        } else if cfg!(target_os = "linux") {
            // PATH's, as GTK.
            assert_eq!(tool("tar"), Path::new("tar"));
        }
        assert!(own_env_python().starts_with(own_root()));
        assert!(search_dirs().iter().all(|dir| dir.is_absolute()));
    }

    /// The runner, in a note folder that ships modules named like the
    /// runner's imports: they must not load, the cell still sees its folder,
    /// and an inherited agent token is not passed on.
    #[test]
    fn runner_ignores_folder_modules_and_hides_agent_tokens() {
        let Some(python) = ["/usr/bin/python3", "/bin/python3", "/opt/homebrew/bin/python3", "/usr/local/bin/python3"]
            .into_iter()
            .map(Path::new)
            .find(|path| path.is_file() && (*path != Path::new("/usr/bin/python3") || !cfg!(target_os = "macos") || system_stub_ready()))
        else {
            return;
        };
        let notes = tempfile::tempdir().unwrap();
        let marker = notes.path().join("hijacked");
        for module in ["json", "io", "base64", "contextlib", "traceback", "matplotlib"] {
            std::fs::write(notes.path().join(format!("{module}.py")), format!("open({:?}, 'a').write('{module} ')\n", marker.display().to_string())).unwrap();
        }
        std::fs::write(notes.path().join("helper.py"), "VALUE = 41\n").unwrap();
        let code = "import os, helper\nprint(helper.VALUE + 1, os.environ.get('SUPERMD_MCP_TOKEN', 'none'), os.environ.get('REZE_MCP_TOKEN', 'none'), os.environ.get('TUNNEL_TOKEN', 'none'))";
        // As if the app had been started with the tokens in its environment.
        for key in SECRET_ENV {
            std::env::set_var(key, "secret-from-parent");
        }
        let stop = AtomicBool::new(false);
        let output = run(Some(python), code, Some(notes.path()), &stop).unwrap();
        for key in SECRET_ENV {
            std::env::remove_var(key);
        }
        assert!(!marker.exists(), "folder modules ran: {:?}", std::fs::read_to_string(&marker));
        assert!(output.ok, "{}", output.stderr);
        assert_eq!(output.stdout.trim(), "42 none none none");
        // A failing cell names its line.
        let failed = run(Some(python), "x = 1\nprint(undefined_name)", None, &stop).unwrap();
        assert!(!failed.ok);
        assert!(failed.stderr.contains("Line 2: print(undefined_name)"), "{}", failed.stderr);
        assert!(failed.stderr.contains("NameError"));
        // No Python at all: the canonical copy.
        assert_eq!(run(None, "print(1)", None, &stop).unwrap_err(), NOT_SET_UP);
    }
}
