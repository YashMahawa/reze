//! The bars and the side pane as cached views of their own, so a frame that
//! only scrolls or edits the note reuses them instead of building them again.
//!
//! GPUI redraws a cached view only when it is told it changed. Two things
//! tell these: every `notify` of the workspace (`observe_self`), and a note
//! changing something they show (`Seen`).

use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{div, AnyElement, AnyView, Context, Entity, EntityId, StyleRefinement, WeakEntity, Window};

use super::{SidebarTab, Workspace};
use crate::note_view::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Bars,
    Sidebar,
}

pub(super) struct PartView {
    workspace: WeakEntity<Workspace>,
    part: Part,
    /// How often it has been built, for the tests.
    pub renders: usize,
}

impl Render for PartView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let part = self.part;
        self.workspace
            .update(cx, |workspace, cx| -> AnyElement {
                match part {
                    Part::Bars => workspace.top_bars(window, cx),
                    Part::Sidebar => workspace.sidebar(window, cx),
                }
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}

/// What the bars and the side pane show of the notes.
#[derive(Default, PartialEq)]
pub(super) struct Seen {
    /// Each tab's title, whether it is unsaved or conflicted, and its file.
    tabs: Vec<(EntityId, String, bool, bool, Option<PathBuf>)>,
    active: usize,
    mode: Option<Mode>,
    /// The zoom, in the steps the percentage can show.
    zoom: i32,
    /// The text the Contents list was read from, while it shows.
    revision: Option<u64>,
    recent: u64,
}

pub(super) struct Parts {
    pub bars: Entity<PartView>,
    pub sidebar: Entity<PartView>,
    seen: Seen,
}

impl Parts {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let workspace = cx.entity().downgrade();
        let part = |part, cx: &mut Context<Workspace>| {
            let workspace = workspace.clone();
            cx.new(|_| PartView { workspace, part, renders: 0 })
        };
        cx.observe_self(|this, cx| this.refresh_parts(cx)).detach();
        Self { bars: part(Part::Bars, cx), sidebar: part(Part::Sidebar, cx), seen: Seen::default() }
    }

    pub(super) fn view(part: &Entity<PartView>, style: StyleRefinement) -> AnyElement {
        AnyView::from(part.clone()).cached(style).into_any_element()
    }
}

impl Workspace {
    fn seen(&self, cx: &Context<Self>) -> Seen {
        let current = self.current().map(|view| view.read(cx));
        Seen {
            tabs: self
                .tabs
                .iter()
                .map(|tab| {
                    let view = tab.read(cx);
                    (tab.entity_id(), view.title(), view.dirty(), view.conflict.is_some(), view.path.clone())
                })
                .collect(),
            active: self.active,
            mode: current.map(|view| view.mode),
            zoom: current.map_or(0, |view| (view.shown_zoom() * 1000.0).round() as i32),
            revision: current.filter(|_| self.sidebar && self.sidebar_tab == SidebarTab::Contents).map(|view| view.revision()),
            recent: crate::recent::changes(),
        }
    }

    fn refresh_parts(&mut self, cx: &mut Context<Self>) {
        self.parts.seen = self.seen(cx);
        for part in [&self.parts.bars, &self.parts.sidebar] {
            part.update(cx, |_, cx| cx.notify());
        }
    }

    /// A note changed: redraw the bars and the pane only if they show it.
    pub(super) fn follow_parts(&mut self, cx: &mut Context<Self>) {
        if self.seen(cx) != self.parts.seen {
            self.refresh_parts(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    /// How often the bars and the side pane have been built.
    fn built(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (usize, usize) {
        cx.run_until_parked();
        cx.update(|_, cx| {
            let parts = &workspace.read(cx).parts;
            (parts.bars.read(cx).renders, parts.sidebar.read(cx).renders)
        })
    }

    /// The tab keys as typed, with the note's editor or reader focused.
    fn tab_keys(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            crate::actions::bind(cx);
            workspace.update(cx, |this, cx| {
                this.new_note(window, cx);
                this.new_note(window, cx);
                this.activate(0, window, cx);
            });
        });
        let (next, previous): (&[&str], &[&str]) = if cfg!(target_os = "macos") {
            (&["ctrl-tab", "cmd-}", "cmd-alt-right", "cmd-pagedown"], &["ctrl-shift-tab", "cmd-{", "cmd-alt-left", "cmd-pageup"])
        } else {
            (&["ctrl-tab", "ctrl-pagedown"], &["ctrl-shift-tab", "ctrl-pageup"])
        };
        let number = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
        for mode in [Mode::Source, Mode::Read] {
            cx.update(|window, cx| workspace.update(cx, |this, cx| {
                this.activate(0, window, cx);
                this.set_mode(mode, window, cx);
            }));
            let mut press = |keys: &str, expected: usize| {
                cx.run_until_parked();
                cx.simulate_keystrokes(keys);
                assert_eq!(cx.update(|_, cx| workspace.read(cx).active), expected, "{keys}");
            };
            for (next, previous) in next.iter().zip(previous) {
                press(next, 1);
                press(previous, 0);
            }
            // While writing, Ctrl+1…6 are headings; ⌘1…9 always pick a tab.
            if cfg!(target_os = "macos") || mode == Mode::Read {
                press(&format!("{number}-3"), 2);
                // The tab now in front may be one being written in.
                if cfg!(target_os = "macos") {
                    press(&format!("{number}-1"), 0);
                }
            }
        }
    }

    /// The app's keys in study full screen, wherever the keyboard is, or
    /// with nothing holding it.
    fn full_screen_keys(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
        let main = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
        cx.update(|window, _| window.toggle_fullscreen());
        for mode in [Mode::Live, Mode::Source, Mode::Read] {
            for focus in ["note", "window", "nothing"] {
                cx.update(|window, cx| {
                    workspace.update(cx, |this, cx| {
                        this.activate(0, window, cx);
                        this.set_mode(mode, window, cx);
                        assert!(!this.modal_open());
                        cx.notify();
                    });
                    window.refresh();
                });
                cx.run_until_parked();
                cx.update(|window, cx| match focus {
                    "note" => {}
                    "window" => window.focus(&workspace.read(cx).focus.clone(), cx),
                    _ => window.blur(cx),
                });
                cx.run_until_parked();
                let at = format!("{mode:?}, {focus} focused");
                assert!(cx.update(|_, cx| workspace.read(cx).study), "{at}");
                for id in ["settings", "find", "replace", "save", "save_as", "open", "new_note", "close_tab", "next_tab", "quick_switcher", "search_folder",
                    "toggle_sidebar", "mode_live", "mode_editor", "mode_reader", "zoom_in", "zoom_out", "zoom_reset", "fullscreen", "export_pdf", "close_window"] {
                    let action = crate::actions::app_action(id).unwrap();
                    assert!(cx.update(|window, cx| window.is_action_available(action.as_ref(), cx)), "{id} with {at}");
                }
                cx.simulate_keystrokes(&format!("{main}-,"));
                assert!(cx.update(|_, cx| workspace.read(cx).settings_open), "Settings with {at}");
                cx.run_until_parked();
                cx.simulate_keystrokes("escape");
                assert!(!cx.update(|_, cx| workspace.read(cx).settings_open), "closing Settings with {at}");
                cx.simulate_keystrokes(&format!("{main}-f"));
                assert!(cx.update(|_, cx| workspace.read(cx).find_open), "Find with {at}");
                cx.simulate_keystrokes("escape");
                cx.simulate_keystrokes(&format!("{main}-p"));
                assert!(cx.update(|_, cx| workspace.read(cx).switcher.is_some()), "Quick switcher with {at}");
                cx.simulate_keystrokes("escape");
                cx.run_until_parked();
            }
        }
        cx.update(|window, _| window.toggle_fullscreen());
    }

    #[gpui::test]
    fn each_input_refreshes_the_bars_and_the_side_pane(cx: &mut TestAppContext) {
        let config = tempfile::tempdir().unwrap();
        std::env::set_var("REZE_CONFIG_DIR", config.path());
        std::fs::write(config.path().join("native-gtk-theme.json"), r#"{"updateAutomatically":false}"#).unwrap();
        // An unsaved note with no folder: nothing is watched on a real
        // thread, which the test scheduler forbids.
        cx.update(|cx| {
            let palette = crate::palette::Palette::resolve(&crate::theme::load(), true);
            crate::material::init(&palette, cx);
        });
        let (workspace, cx) = cx.add_window_view(|window, cx| Workspace::new(Vec::new(), None, Default::default(), window, cx));
        cx.update(|window, cx| {
            workspace.update(cx, |this, cx| {
                this.sidebar = true;
                cx.notify();
            });
            window.refresh();
        });
        let mut before = built(&workspace, cx);
        assert!(before.0 > 0 && before.1 > 0, "{before:?}");

        // Nothing changed: a note repainting leaves both parts as built.
        let view = cx.update(|_, cx| workspace.read(cx).current().cloned().unwrap());
        view.update(cx, |_, cx| cx.notify());
        assert_eq!(built(&workspace, cx), before);

        let mut refreshed = |what: &str, cx: &mut VisualTestContext| {
            let now = built(&workspace, cx);
            assert!(now.0 > before.0 && now.1 > before.1, "{what}: {before:?} {now:?}");
            before = now;
        };
        // The text: the tab turns unsaved.
        view.update(cx, |view, cx| view.edit(0..0, "x", None, "type", cx));
        refreshed("edit", cx);
        cx.update(|window, cx| workspace.update(cx, |this, cx| this.set_mode(Mode::Source, window, cx)));
        refreshed("mode", cx);
        view.update(cx, |view, cx| view.slider_zoom(1.5, true, cx));
        refreshed("zoom", cx);
        cx.update(|window, cx| workspace.update(cx, |this, cx| this.new_note(window, cx)));
        refreshed("new tab", cx);
        cx.update(|window, cx| workspace.update(cx, |this, cx| this.activate(0, window, cx)));
        refreshed("tab switch", cx);
        cx.update(|_, cx| {
            workspace.update(cx, |this, cx| {
                this.sidebar_tab = SidebarTab::Contents;
                cx.notify();
            })
        });
        refreshed("side tab", cx);
        // With Contents showing, a new heading alone redraws the list, though
        // the tab's title and marks stay as they are.
        view.update(cx, |view, cx| view.edit(0..0, "# Second\n\n", None, "type", cx));
        refreshed("heading", cx);
        cx.update(|window, cx| workspace.update(cx, |this, cx| this.close_tab(1, window, cx)));
        refreshed("close tab", cx);
        tab_keys(&workspace, cx);
        full_screen_keys(&workspace, cx);
        std::env::remove_var("REZE_CONFIG_DIR");
    }
}
