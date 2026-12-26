//! The shared desktop services (Live Agent Access and Cloud MCP) hooked up
//! to the GPUI app, as GTK's `services.rs` and AppKit's: the services run
//! their sockets and tunnels on threads and hand note work to the UI thread
//! through `schedule`, where `request` answers from the open tabs.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use gpui::{AnyWindowHandle, App, AsyncApp, Entity, WeakEntity};
use reze_services::agent_bridge::{self, Capture, Note, OFF_SCREEN};
use reze_services::{cloud_mcp, platform};
use serde_json::{json, Value};

use crate::note_view::NoteView;
use crate::workspace::Workspace;

type Job = (Duration, platform::Task);

static QUEUE: Mutex<Option<futures::channel::mpsc::UnboundedSender<Job>>> = Mutex::new(None);

thread_local! {
    /// The app, while a scheduled job runs on the UI thread.
    static APP: RefCell<Option<AsyncApp>> = const { RefCell::new(None) };
    /// Every window's workspace, for the agents' list of tabs.
    static WORKSPACES: RefCell<Vec<(WeakEntity<Workspace>, AnyWindowHandle)>> = const { RefCell::new(Vec::new()) };
}

/// Remember a window's workspace (called as each window opens).
pub fn register(workspace: WeakEntity<Workspace>, window: AnyWindowHandle) {
    WORKSPACES.with(|all| {
        let mut all = all.borrow_mut();
        all.retain(|(entry, _)| entry.upgrade().is_some());
        all.push((workspace, window));
    });
}

/// Every window's workspace, as registered (quitting asks each one).
pub fn workspaces() -> Vec<(WeakEntity<Workspace>, AnyWindowHandle)> {
    WORKSPACES.with(|all| all.borrow().clone())
}

pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    let app = APP.with(|slot| slot.borrow().clone())?;
    Some(app.update(f))
}

/// Install the services; call once, on the UI thread, before any window.
pub fn install(cx: &mut App) {
    let (sender, mut receiver) = futures::channel::mpsc::unbounded::<Job>();
    *QUEUE.lock().unwrap_or_else(|error| error.into_inner()) = Some(sender);
    cx.spawn(async move |cx: &mut AsyncApp| {
        use futures::StreamExt;
        while let Some((delay, task)) = receiver.next().await {
            let app = cx.clone();
            let run = move || {
                APP.with(|slot| slot.replace(Some(app)));
                task();
                APP.with(|slot| slot.replace(None));
            };
            if delay.is_zero() {
                run();
            } else {
                let timer = cx.background_executor().timer(delay);
                cx.spawn(async move |_| {
                    timer.await;
                    run();
                })
                .detach();
            }
        }
    })
    .detach();
    platform::install(platform::Platform {
        schedule: |delay, task| {
            if let Some(sender) = QUEUE.lock().unwrap_or_else(|error| error.into_inner()).as_ref() {
                let _ = sender.unbounded_send((delay, task));
            }
        },
        data_dir: crate::theme::data_dir().unwrap_or_else(|| std::env::temp_dir().join("reze")),
        config_dir: crate::theme::config_dir(),
        sessions_dir: crate::agent_clients::sessions_dir(),
        launcher: crate::agent_clients::launcher_path,
        mcp_port: || None,
        translate: crate::i18n::tr_dynamic,
        load: settings_load,
        save: settings_save,
        request,
    });
}

/// The services' settings: GTK's `[Agent]` group on Linux (mapped in
/// `gtk_ini`), the shared JSON on macOS.
fn settings_load() -> Value {
    crate::theme::load()
}

fn settings_save(key: &str, value: Value) -> std::io::Result<()> {
    crate::theme::save(key, value).map(drop)
}

/// Whether Live Agent Access is turned on in the settings.
pub fn access_setting() -> bool {
    settings_load()["agentAccess"] == true
}

/// Start the bridge at launch when it was left on.
pub fn restore() {
    if access_setting() {
        if let Err(error) = agent_bridge::set_enabled(true) {
            eprintln!("{}", crate::i18n::trf("Live Agent Access could not start: {error}", &[("error", &error)]));
        }
    }
    crate::agent_cli::relay::ENABLED.store(agent_bridge::is_running(), std::sync::atomic::Ordering::Release);
    crate::agent_cli::relay::start();
}

/// The Live Agent Access switch: start or stop the bridge, then keep the choice.
pub fn access_switched(on: bool) -> Result<(), String> {
    if !on && cloud_mcp::status() != cloud_mcp::Status::Off {
        cloud_mcp::stop_by_user();
    }
    agent_bridge::set_enabled(on).map_err(|error| crate::i18n::trf("Live Agent Access could not start: {error}", &[("error", &error)]))?;
    if let Err(error) = settings_save("agentAccess", json!(on)) {
        agent_bridge::stop();
        return Err(error.to_string());
    }
    crate::agent_cli::relay::ENABLED.store(on, std::sync::atomic::Ordering::Release);
    Ok(())
}

/// The bridge's requests: opening, creating and closing notes are the
/// window's business; the rest is one tab's.
fn request(payload: &Value) -> Result<Value, String> {
    let action = payload["action"].as_str().unwrap_or_default();
    let tab_id = payload["tabId"].as_str().unwrap_or_default();
    let background = payload["background"] == true;
    match action {
        "create_document" => {
            let text = payload["content"].as_str().ok_or("content must be text")?;
            let given = |key: &str| payload[key].as_str().filter(|value| !value.is_empty());
            let name = given("title")
                .or_else(|| given("filename").and_then(|name| Path::new(name).file_stem()?.to_str()))
                .map(|title| (title.to_owned(), if payload["format"] == "reze" { "reze" } else { "md" }));
            front(|workspace, window, cx| {
                let view = workspace.agent_new(text, name, background, window, cx);
                let mut result = opened(cx.entity().entity_id().as_u64(), view.entity_id().as_u64(), &view.read(cx).text, None);
                result["title"] = view.read(cx).title().into();
                Ok(result)
            })
        }
        "open_document" if tab_id.is_empty() => {
            let name = payload["filename"].as_str().unwrap_or_default();
            front(|workspace, window, cx| {
                let path = find_note(name, workspace.folder_path())?;
                let previous = workspace.tab_views().get(workspace.active_index()).cloned();
                workspace.open_path(&path, window, cx);
                let view = workspace.tab_views().iter().find(|tab| tab.read(cx).path.as_deref() == Some(path.as_path()))
                    .or_else(|| workspace.tab_views().get(workspace.active_index()))
                    .filter(|tab| tab.read(cx).path.is_some())
                    .cloned().ok_or("Reze could not open this note")?;
                if background {
                    if let Some(index) = previous.and_then(|front| workspace.tab_views().iter().position(|tab| *tab == front)) {
                        workspace.show_tab(index, window, cx);
                    }
                }
                let view_ref = view.read(cx);
                Ok(opened(cx.entity().entity_id().as_u64(), view.entity_id().as_u64(), &view_ref.text, view_ref.path.as_deref()))
            })
        }
        "close_document" => close(payload),
        _ => agent_bridge::dispatch(payload, tabs()),
    }
}

fn opened(window: u64, view: u64, text: &str, path: Option<&Path>) -> Value {
    json!({"tabId": format!("t{view}"), "windowId": format!("w{window}"), "revision": agent_bridge::revision(text),
        "path": path.map(|path| path.display().to_string()).unwrap_or_default(), "saved": path.is_some(), "opened": true})
}

/// Run `f` on the front window's workspace.
fn front<R>(f: impl FnOnce(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>) -> Result<R, String>) -> Result<R, String> {
    let windows = workspaces();
    with_app(|cx| {
        let active = cx.active_window();
        let (workspace, handle) = windows.iter().find(|(_, handle)| Some(*handle) == active)
            .or_else(|| windows.iter().rev().find(|(workspace, _)| workspace.upgrade().is_some()))
            .and_then(|(workspace, handle)| Some((workspace.upgrade()?, *handle)))
            .ok_or("No Reze window is open")?;
        handle.update(cx, |_, window, cx| workspace.update(cx, |workspace, cx| f(workspace, window, cx)))
            .map_err(|_| "No Reze window is open".to_owned())?
    })
    .unwrap_or_else(|| Err("No Reze window is open".into()))
}

/// The note `name` means: a full path, or a file name in the open folder or
/// among recent notes.
fn find_note(name: &str, folder: Option<PathBuf>) -> Result<PathBuf, String> {
    let given = PathBuf::from(name);
    let mut found: Vec<PathBuf> = if given.is_absolute() {
        vec![given]
    } else {
        folder.map(|folder| folder.join(name)).into_iter()
            .chain(crate::recent::list().into_iter().filter(|path| path.file_name().is_some_and(|file| file == name)))
            .collect()
    };
    found.retain(|path| path.is_file() && agent_bridge::note_path(path));
    found.dedup();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(format!("No note named {name:?} in the open folder or recent notes")),
        _ => Err(format!("Several notes are named {name:?}; give the server --root and the full path")),
    }
}

fn close(payload: &Value) -> Result<Value, String> {
    let id = payload["tabId"].as_str().unwrap_or_default();
    let window_id = payload["windowId"].as_str();
    let tab = tabs().into_iter().find(|tab| tab.id == id && window_id.is_none_or(|window| window == tab.window_id))
        .ok_or("The requested live tab is no longer open")?;
    let note = agent_bridge::Tab::note(&tab);
    let revision = agent_bridge::revision(&note.source);
    if payload["expectedRevision"].as_str() != Some(revision.as_str()) {
        return Err("Revision conflict: the note changed; read it again before closing".into());
    }
    // An empty Untitled holds nothing to lose.
    let holds_words = note.dirty && (note.path.is_some() || !note.source.trim().is_empty());
    if holds_words && payload["discardChanges"] != true {
        return Err("This note has unsaved changes; save it first, or pass discard_changes to lose them".into());
    }
    let closed = with_app(|cx| {
        tab.window.update(cx, |_, window, cx| {
            tab.workspace.update(cx, |workspace, cx| {
                workspace.tab_views().iter().position(|view| *view == tab.view)
                    .is_some_and(|index| workspace.agent_close(index, window, cx))
            })
        })
        .unwrap_or(false)
    })
    .unwrap_or(false);
    if !closed {
        return Err("Reze is waiting for the person to answer about this tab; try again afterwards".into());
    }
    Ok(json!({"tabId": id, "windowId": tab.window_id, "closed": true}))
}

struct Tab {
    workspace: Entity<Workspace>,
    window: AnyWindowHandle,
    view: Entity<NoteView>,
    index: usize,
    id: String,
    window_id: String,
}

fn tabs() -> Vec<Tab> {
    let windows = WORKSPACES.with(|all| all.borrow().clone());
    with_app(|cx| {
        let mut result = Vec::new();
        for (workspace, window) in windows {
            let Some(workspace) = workspace.upgrade() else { continue };
            let window_id = format!("w{}", workspace.entity_id().as_u64());
            for (index, view) in workspace.read(cx).tab_views().iter().enumerate() {
                result.push(Tab { workspace: workspace.clone(), window, view: view.clone(), index, id: format!("t{}", view.entity_id().as_u64()), window_id: window_id.clone() });
            }
        }
        result
    })
    .unwrap_or_default()
}

impl agent_bridge::Tab for Tab {
    fn id(&self) -> &str {
        &self.id
    }

    fn window(&self) -> &str {
        &self.window_id
    }

    fn note(&self) -> Note {
        with_app(|cx| {
            let view = self.view.read(cx);
            let active = self.workspace.read(cx).active_index() == self.index;
            let path = view.path.clone();
            let portable = path.as_ref().and_then(|path| path.extension()).is_some_and(|extension| extension.eq_ignore_ascii_case("reze"));
            Note {
                title: path.as_ref().and_then(|path| path.file_stem()).map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| view.agent_name.as_ref().map_or_else(|| crate::i18n::tr("Untitled").to_owned(), |(title, _)| title.clone())),
                path,
                source: view.text.clone(),
                format: if portable { "reze" } else { "markdown" },
                dirty: view.dirty(),
                mode: view.mode.agent_name(),
                active,
            }
        })
        .unwrap_or(Note { title: String::new(), path: None, source: String::new(), format: "markdown", dirty: false, mode: "read", active: false })
    }

    fn save_as(&self, path: &Path) -> Result<String, String> {
        with_app(|cx| {
            self.view.update(cx, |view, cx| {
                view.save_as(path.to_path_buf(), cx)
                    .map_err(|error| crate::i18n::trf("Could not save note. {error}", &[("error", &error.to_string())]))?;
                Ok(view.text.clone())
            })
        })
        .unwrap_or_else(|| Err(OFF_SCREEN.to_owned()))
    }

    fn replace(&self, source: &str, next: &str) -> Result<bool, String> {
        with_app(|cx| {
            self.view.update(cx, |view, cx| {
                if view.text != source {
                    return Err(crate::i18n::tr("The note changed; read it again and retry.").to_owned());
                }
                view.replace_text(next, cx);
                Ok(view.dirty())
            })
        })
        .unwrap_or_else(|| Err(OFF_SCREEN.to_owned()))
    }

    /// `latex_apply`: the repairs go in as the Fix LaTeX panel applies them
    /// (`NoteView::apply_repairs`, GTK's `repair_panel::apply`), as one
    /// "repair" undo step that keeps the caret, skipping any repair whose
    /// text no longer matches or that overlaps one already applied.
    fn apply(&self, source: &str, repairs: &[&reze_document::repair::Repair]) -> Result<(String, usize), String> {
        with_app(|cx| {
            self.view.update(cx, |view, cx| -> Result<(String, usize), String> {
                let applied = view
                    .apply_repairs(source, repairs, cx)
                    .ok_or_else(|| crate::i18n::tr("The note changed; read it again and retry.").to_owned())?;
                Ok((view.text.clone(), applied))
            })
        })
        .unwrap_or_else(|| Err(OFF_SCREEN.to_owned()))
    }

    fn context(&self, note: &Note, limit: usize) -> Value {
        let (visible, selection) = with_app(|cx| {
            let view = self.view.read(cx);
            (view.visible_source(), view.selection())
        })
        .unwrap_or((0..note.source.len(), 0..0));
        let chars = |byte: usize| note.source.get(..byte.min(note.source.len())).map_or(0, |text| text.chars().count());
        let selection = (!selection.is_empty()).then(|| agent_bridge::Selection {
            text: note.source.get(selection.clone()).unwrap_or_default().to_owned(),
            start: chars(selection.start),
            end: chars(selection.end),
            exact: true,
        });
        agent_bridge::reading_context(&note.source, chars(visible.start), chars(visible.end), limit, selection)
    }

    fn capture(&self, width: u32, jpeg: bool) -> Result<Capture, String> {
        let shot = with_app(|cx| self.view.read(cx).snapshot(width, jpeg)).flatten().ok_or("The window cannot render a picture right now")?;
        let (data, width, height) = shot;
        Ok(Capture { data, width, height, mime_type: if jpeg { "image/jpeg" } else { "image/png" } })
    }

    fn activate(&self) {
        let (workspace, index, window) = (self.workspace.clone(), self.index, self.window);
        with_app(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                window.activate_window();
                workspace.update(cx, |workspace, cx| workspace.show_tab(index, window, cx));
            });
        });
    }

    fn save(&self) -> bool {
        with_app(|cx| self.view.update(cx, |view, cx| view.save(cx).is_ok())).unwrap_or(false)
    }
}

/// Schedule only while this process still shares its workspace. An expired
/// request must not open a tab when the UI thread becomes responsive again.
pub(crate) fn relay_ui<T: Send + 'static>(f: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    let timeout = Duration::from_secs(10);
    let start = std::time::Instant::now();
    let task = move || {
        if start.elapsed() < timeout && crate::agent_cli::relay::sharing() {
            let _ = tx.send(f());
        }
    };
    QUEUE.lock().ok()?.as_ref()?.unbounded_send((Duration::ZERO, Box::new(task))).ok()?;
    rx.recv_timeout(timeout).ok().flatten()
}

/// Never fall back to recent files or the CLI's configured roots.
pub(crate) fn relay_window<T: Send + 'static>(
    f: impl FnOnce(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>) -> Option<T> + Send + 'static,
) -> Option<T> {
    relay_ui(move || front(|ws, window, cx| Ok(f(ws, window, cx))).ok().flatten())
}

pub(crate) fn relay_outputs(id: String, revision: String) -> Vec<crate::note_view::CompletedCell> {
    relay_ui(move || {
        let session = agent_bridge::session_id()?;
        let tab = tabs().into_iter().find(|tab| format!("{session}:{}:{}", tab.window_id, tab.id) == id)?;
        with_app(|cx| {
            let view = tab.view.read(cx);
            (agent_bridge::revision(&view.text) == revision).then(|| view.relay_outputs())
        }).flatten()
    }).unwrap_or_default()
}
