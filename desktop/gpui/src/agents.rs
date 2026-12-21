//! The shared desktop services (Live Agent Access and Cloud MCP) hooked up
//! to the GPUI app, as GTK's `services.rs` and AppKit's: the services run
//! their sockets and tunnels on threads and hand note work to the UI thread
//! through `schedule`, where `request` answers from the open tabs.

use std::cell::RefCell;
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
        request: |payload| agent_bridge::dispatch(payload, tabs()),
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
    Ok(())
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
                title: path.as_ref().and_then(|path| path.file_stem()).map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| crate::i18n::tr("Untitled").to_owned()),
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
    fn apply(&self, source: &str, repairs: &[&smd_document::repair::Repair]) -> Result<(String, usize), String> {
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
