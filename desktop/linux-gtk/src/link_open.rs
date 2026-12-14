//! Opening web links. Every link Reze opens goes through [`open_uri`].
//!
//! Under Hyprland a compositor rule can keep a browser from taking focus when
//! it is asked to show a page (so automation cannot steal it), and then a
//! clicked link opens behind Reze. After the browser has been handed a web
//! link, Reze asks Hyprland itself to focus the browser's window. Everywhere
//! else, and for anything but http(s) links, the launch is unchanged.

use gtk::gio;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Browsers to look for when the default one cannot be worked out.
const KNOWN_BROWSER_CLASSES: &[&str] = &[
    "google-chrome",
    "google-chrome-beta",
    "google-chrome-unstable",
    "chromium",
    "chromium-browser",
    "firefox",
    "firefox-developer-edition",
    "librewolf",
    "brave-browser",
    "vivaldi-stable",
    "microsoft-edge",
    "zen",
    "org.qutebrowser.qutebrowser",
    "epiphany",
    "org.gnome.Epiphany",
];

/// How long a newly opened browser window may take to appear: briefly when
/// the browser is already open (the link usually becomes a tab), longer when
/// it has to start.
const NEW_WINDOW_WAIT: Duration = Duration::from_millis(1500);
const BROWSER_START_WAIT: Duration = Duration::from_secs(5);
const POLL_EVERY: Duration = Duration::from_millis(75);

/// Opens `uri` with the system handler, then (for web links under Hyprland)
/// brings the browser to the front. `done` gets the launch result.
pub fn open_uri(
    window: Option<&gtk::Window>,
    uri: &str,
    done: impl FnOnce(Result<(), gtk::glib::Error>) + 'static,
) {
    let focus = is_web_link(uri).then(hyprland_socket).flatten().map(|socket| {
        let (launched, wait) = mpsc::channel::<bool>();
        std::thread::spawn(move || focus_browser_after_launch(&socket, &wait));
        launched
    });
    gtk::UriLauncher::new(uri).launch(window, gio::Cancellable::NONE, move |result| {
        if let Some(launched) = focus {
            let _ = launched.send(result.is_ok());
        }
        done(result);
    });
}

/// Only http and https links go to the browser; mailto, files and folders
/// keep their usual handling.
fn is_web_link(uri: &str) -> bool {
    let scheme = uri.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("http" | "https"))
}

fn hyprland_socket() -> Option<PathBuf> {
    let signature = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|value| !value.is_empty())?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|value| !value.is_empty())?;
    let socket = Path::new(&runtime).join("hypr").join(signature).join(".socket.sock");
    socket.exists().then_some(socket)
}

/// Runs on a worker thread: notes the browser windows already open, waits
/// for the launch to succeed, then focuses the browser at once (a link that
/// opens as a tab) and once more if a new browser window turns up shortly.
fn focus_browser_after_launch(socket: &Path, launched: &mpsc::Receiver<bool>) {
    let classes = browser_classes();
    let before: HashSet<String> = clients(socket)
        .map(|list| browser_windows(&list, &classes).into_iter().map(|window| window.address).collect())
        .unwrap_or_default();
    if !matches!(launched.recv_timeout(Duration::from_secs(15)), Ok(true)) {
        return;
    }
    let mut focused: Option<String> = None;
    let wait = if before.is_empty() { BROWSER_START_WAIT } else { NEW_WINDOW_WAIT };
    let start = Instant::now();
    loop {
        if let Some(list) = clients(socket) {
            if let Some(address) = pick_window(&list, &classes, &before, focused.is_none()) {
                if focused.as_deref() != Some(address.as_str()) {
                    dispatch_focus(socket, &address);
                    if !before.contains(&address) {
                        return; // The new window is in front: done.
                    }
                    focused = Some(address);
                }
            }
        }
        if start.elapsed() >= wait {
            return;
        }
        std::thread::sleep(POLL_EVERY);
    }
}

#[derive(Debug, Clone, PartialEq)]
struct BrowserWindow {
    address: String,
    focus_history: i64,
}

/// The browser's windows in `clients` (Hyprland's `j/clients` JSON).
fn browser_windows(clients: &serde_json::Value, classes: &[String]) -> Vec<BrowserWindow> {
    let Some(list) = clients.as_array() else { return Vec::new() };
    list.iter()
        .filter(|client| client.get("mapped").and_then(|value| value.as_bool()).unwrap_or(true))
        .filter(|client| !client.get("hidden").and_then(|value| value.as_bool()).unwrap_or(false))
        .filter(|client| {
            ["class", "initialClass"].iter().any(|key| {
                client
                    .get(*key)
                    .and_then(|value| value.as_str())
                    .is_some_and(|class| classes.iter().any(|wanted| wanted.eq_ignore_ascii_case(class)))
            })
        })
        .filter_map(|client| {
            Some(BrowserWindow {
                address: client.get("address")?.as_str()?.to_owned(),
                focus_history: client.get("focusHistoryID").and_then(|value| value.as_i64()).unwrap_or(i64::MAX),
            })
        })
        .collect()
}

/// The window to focus: a browser window that was not there before the link
/// opened, else (when `allow_existing`) the browser window used most
/// recently. `None` when that window already has focus or none exists.
fn pick_window(
    clients: &serde_json::Value,
    classes: &[String],
    before: &HashSet<String>,
    allow_existing: bool,
) -> Option<String> {
    let windows = browser_windows(clients, classes);
    let new = windows.iter().filter(|window| !before.contains(&window.address)).min_by_key(|window| window.focus_history);
    let chosen = match new {
        Some(window) => window,
        None if allow_existing => windows.iter().min_by_key(|window| window.focus_history)?,
        None => return None,
    };
    (chosen.focus_history != 0).then(|| chosen.address.clone())
}

/// The focus request in Hyprland's Lua dispatch syntax (0.56 and later with
/// a Lua config), and in the classic syntax as a fallback.
fn focus_commands(address: &str) -> [String; 2] {
    let address: String = address.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    [
        format!("dispatch hl.dsp.focus({{ window = \"address:{address}\" }})"),
        format!("dispatch focuswindow address:{address}"),
    ]
}

fn dispatch_focus(socket: &Path, address: &str) {
    for command in focus_commands(address) {
        if request(socket, &command).is_some_and(|reply| reply.trim() == "ok") {
            return;
        }
    }
}

fn clients(socket: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&request(socket, "j/clients")?).ok()
}

fn request(socket: &Path, command: &str) -> Option<String> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
    stream.write_all(command.as_bytes()).ok()?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).ok()?;
    Some(reply)
}

/// The default browser's window classes, or the known browsers' when the
/// default cannot be found.
fn browser_classes() -> Vec<String> {
    let desktop_id = std::process::Command::new("xdg-settings")
        .args(["get", "default-web-browser"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|id| id.trim().to_owned())
        .filter(|id| id.ends_with(".desktop"));
    if let Some(id) = desktop_id {
        let contents = desktop_file(&id).and_then(|path| std::fs::read_to_string(path).ok());
        let classes = classes_for_desktop(&id, contents.as_deref());
        if !classes.is_empty() {
            return classes;
        }
    }
    KNOWN_BROWSER_CLASSES.iter().map(|class| (*class).to_owned()).collect()
}

fn desktop_file(id: &str) -> Option<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")));
    let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".to_owned());
    data_home
        .into_iter()
        .chain(data_dirs.split(':').filter(|dir| !dir.is_empty()).map(PathBuf::from))
        .map(|dir| dir.join("applications").join(id))
        .find(|path| path.is_file())
}

/// Window classes for a browser's desktop entry: its `StartupWMClass` (from
/// the main `[Desktop Entry]` group) and the entry's own name, which is the
/// class for most Wayland browsers (`firefox.desktop` → `firefox`).
fn classes_for_desktop(id: &str, contents: Option<&str>) -> Vec<String> {
    let mut classes = Vec::new();
    if let Some(class) = contents.and_then(startup_wm_class) {
        classes.push(class);
    }
    let stem = id.trim_end_matches(".desktop");
    if !stem.is_empty() && !classes.iter().any(|class: &String| class.eq_ignore_ascii_case(stem)) {
        classes.push(stem.to_owned());
    }
    classes
}

fn startup_wm_class(contents: &str) -> Option<String> {
    let mut in_entry = false;
    for line in contents.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "StartupWMClass" && !value.trim().is_empty() {
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CHROME: &str = "[Desktop Entry]\nName=Google Chrome\nExec=/usr/bin/google-chrome-stable %U\nStartupWMClass=Google-chrome\n\n[Desktop Action new-window]\nStartupWMClass=other\n";

    #[test]
    fn only_web_links_bring_the_browser_forward() {
        assert!(is_web_link("https://example.com"));
        assert!(is_web_link("HTTP://example.com/a?b"));
        assert!(!is_web_link("mailto:someone@example.com"));
        assert!(!is_web_link("file:///home/user/note.md"));
        assert!(!is_web_link("/home/user/note.md"));
    }

    #[test]
    fn classes_come_from_the_desktop_entry() {
        assert_eq!(classes_for_desktop("google-chrome.desktop", Some(CHROME)), ["Google-chrome"]);
        assert_eq!(classes_for_desktop("firefox.desktop", Some("[Desktop Entry]\nName=Firefox\n")), ["firefox"]);
        assert_eq!(classes_for_desktop("chromium.desktop", None), ["chromium"]);
        // Only the main group's key counts.
        assert_eq!(startup_wm_class("[Desktop Action x]\nStartupWMClass=nope\n[Desktop Entry]\nName=A\n"), None);
        assert_eq!(classes_for_desktop("brave-browser.desktop", Some("[Desktop Entry]\nStartupWMClass=brave-browser\n")), ["brave-browser"]);
    }

    fn client(address: &str, class: &str, history: i64) -> serde_json::Value {
        json!({ "address": address, "mapped": true, "hidden": false, "class": class, "initialClass": class, "focusHistoryID": history })
    }

    #[test]
    fn picks_the_most_recent_browser_window() {
        let classes = classes_for_desktop("google-chrome.desktop", Some(CHROME));
        let list = json!([client("0xa", "dev.agichaos.Reze", 0), client("0xb", "google-chrome", 4), client("0xc", "google-chrome", 2), client("0xd", "firefox", 1)]);
        let before: HashSet<String> = ["0xb", "0xc"].map(String::from).into();
        assert_eq!(pick_window(&list, &classes, &before, true).as_deref(), Some("0xc"));
        // Once an existing window has been focused, only a new one counts.
        assert_eq!(pick_window(&list, &classes, &before, false), None);
    }

    #[test]
    fn a_new_browser_window_wins() {
        let classes = vec!["google-chrome".to_owned()];
        let list = json!([client("0xb", "google-chrome", 1), client("0xe", "google-chrome", 5), client("0xa", "dev.agichaos.Reze", 0)]);
        let before: HashSet<String> = ["0xb".to_owned()].into();
        assert_eq!(pick_window(&list, &classes, &before, false).as_deref(), Some("0xe"));
        assert_eq!(pick_window(&list, &classes, &before, true).as_deref(), Some("0xe"));
    }

    #[test]
    fn nothing_to_do_when_the_browser_already_has_focus_or_is_missing() {
        let classes = vec!["google-chrome".to_owned()];
        let focused = json!([client("0xb", "google-chrome", 0), client("0xa", "dev.agichaos.Reze", 1)]);
        assert_eq!(pick_window(&focused, &classes, &HashSet::new(), true), None);
        let none = json!([client("0xa", "dev.agichaos.Reze", 0)]);
        assert_eq!(pick_window(&none, &classes, &HashSet::new(), true), None);
        let mut hidden = client("0xc", "google-chrome", 3);
        hidden["hidden"] = json!(true);
        assert_eq!(pick_window(&json!([hidden]), &classes, &HashSet::new(), true), None);
        assert_eq!(pick_window(&json!({"error": 1}), &classes, &HashSet::new(), true), None);
    }

    #[test]
    fn focus_command_uses_lua_then_classic_syntax() {
        assert_eq!(
            focus_commands("0x5559e539af20"),
            ["dispatch hl.dsp.focus({ window = \"address:0x5559e539af20\" })", "dispatch focuswindow address:0x5559e539af20"]
        );
        // An address can never smuggle in Lua.
        assert_eq!(focus_commands("0x1\" }) os.exit() --")[1], "dispatch focuswindow address:0x1osexit");
    }
}
