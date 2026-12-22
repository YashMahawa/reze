//! A Reze window, laid out as the GTK app's: the header bar (sidebar,
//! open folder, open note, save, undo, redo; find, Fix LaTeX, share, more,
//! Export, Settings and the window controls), the tab strip, the mode bar
//! (Live, Source, Read, Split; zoom), the side pane (the folder's files or
//! the note's contents) and the note itself, with the find bar over it.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    div, px, svg, Animation, AnimationExt, AnyElement, App, ClickEvent, Context, Entity, FocusHandle, Focusable,
    FontWeight, Hsla, MouseButton, PathPromptOptions, SharedString, Subscription, Window, WindowAppearance,
};

use crate::actions::*;
use crate::focus_ring::KeyFocus;
use crate::motion;
use reze_services::unsaved;
use crate::note_view::{Mode, NoteEvent, NoteView};
use crate::palette::Palette;
use crate::text_field::{FieldEvent, TextField};

mod entry_menu;
mod folder_tree;
mod mode_pill;
mod outline;
mod placement;
mod popup;
mod recent_panel;
mod resize;
mod tab_drag;
mod tab_strip;

/// What a close in progress ends with, once every unsaved note is saved or
/// let go: this window closing, or the whole app quitting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Closing {
    Window,
    App,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarTab {
    Folder,
    Contents,
}

pub struct Workspace {
    tabs: Vec<Entity<NoteView>>,
    active: usize,
    sidebar: bool,
    sidebar_slide: Option<(std::time::Instant, f32)>,
    sidebar_tab: SidebarTab,
    sidebar_width: f32,
    /// The pane's edge is being dragged; kept when let go.
    resizing: bool,
    /// The open context menu or name prompt.
    popup: Option<popup::Popup>,
    recent: recent_panel::RecentList,
    outline: outline::OutlineState,
    folder: Option<PathBuf>,
    /// The workspace's root; `folder` is what the list shows, at or below it.
    root: Option<PathBuf>,
    files: folder_tree::FolderState,
    /// Each tab's own folder list (root and folder shown), and the tab the
    /// list shows now.
    places: std::collections::HashMap<gpui::EntityId, (PathBuf, PathBuf)>,
    located: Option<gpui::EntityId>,
    filter: Entity<TextField>,
    find: Entity<TextField>,
    replace: Entity<TextField>,
    find_open: bool,
    /// A search of a long note waiting for the typing to pause.
    find_pending: Option<gpui::Task<()>>,
    /// Counts followed links: a note found late for an earlier one is dropped.
    link_request: u64,
    replace_open: bool,
    find_options: crate::find::Options,
    pub palette: Palette,
    focus: FocusHandle,
    settings_open: bool,
    /// Whether a modal layer was up at the last render (`follow_modal`).
    modal_shown: bool,
    /// The modal layers' container: the keyboard rests there while one is
    /// up, and `Tab` stays inside it.
    modal_focus: FocusHandle,
    /// What held focus at the last render with no modal layer, and so when
    /// one opened; it gets focus back when the layer closes (GTK's dialog
    /// `prior_focus`).
    last_focus: Option<FocusHandle>,
    prior_focus: Option<FocusHandle>,
    settings_page: usize,
    untitled: usize,
    switcher: Option<(Entity<crate::switcher::QuickSwitcher>, Subscription)>,
    folder_search: Option<(Entity<crate::folder_search::FolderSearch>, Subscription)>,
    /// Where the header's More button was last drawn: its menu hangs there.
    more_anchor: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    repair: Option<(Entity<crate::repair_panel::RepairPanel>, Subscription)>,
    /// Whether the note has anything for Fix LaTeX, the note and revision
    /// that was last looked at, and the pending look.
    repairable: bool,
    repair_seen: Option<(gpui::EntityId, u64)>,
    repair_check: Option<gpui::Task<()>>,
    /// The picture and diagram viewer, while open.
    picture_load: Option<gpui::Task<()>>,
    viewer: Option<(Entity<crate::viewer::Viewer>, Subscription)>,
    /// A step deck presented full screen (GTK's presenter), and whether
    /// presenting made the window full screen (Esc puts it back).
    presenter: Option<(Entity<NoteView>, bool, gpui::WeakEntity<NoteView>, usize)>,
    export_error: Option<(String, String)>,
    exporting: Option<(crate::export::Format, crate::export::ExportJob, Entity<NoteView>)>,
    export: Option<(Entity<crate::export_dialog::ExportDialog>, Subscription)>,
    pdf_review: Option<(usize, serde_json::Value)>,
    close_prompt: Option<Entity<NoteView>>,
    /// A window close or quit waiting on `close_prompt` (or on the Save
    /// dialog it opened); `None` when the prompt is for one tab only.
    closing: Option<Closing>,
    window_title: String,
    zoom_slider: Entity<gpui_material_components::SliderState>,
    /// The editable zoom percentage (GTK's `content-zoom-percent` entry),
    /// and the zoom it last showed: it follows the zoom only when the zoom
    /// changes, so typing is never overwritten.
    zoom_field: Entity<TextField>,
    zoom_field_shown: f32,
    snackbars: Entity<gpui_material_components::SnackbarHost>,
    toast_paint: crate::toast::Paint,
    /// Settings › Keyboard shortcuts: the row waiting for keys, and the
    /// interceptor that takes them before any action does.
    pub recording: Option<(&'static str, Subscription)>,
    /// A row's message (a refused combination), as GTK shows under it.
    pub shortcut_note: Option<(&'static str, SharedString)>,
    /// Settings › Updates: the last check's message, and whether one runs.
    pub update_message: Option<SharedString>,
    pub installation: crate::app_pages::Installation,
    pub update_checking: bool,
    /// The self-updater, shared by every window.
    pub updater: Entity<crate::updater::Updater>,
    /// Settings › Storage: the caches' size, the breakdown when shown,
    /// and the last message.
    pub storage_bytes: Option<u64>,
    pub storage_measuring: bool,
    pub storage_rows: Option<(Vec<(&'static str, crate::app_pages::Class, u64, u64)>, bool)>,
    pub storage_message: Option<SharedString>,
    /// Settings › AI agents, made when the page first opens.
    pub agents_page: Option<Entity<crate::agents_page::AgentsPage>>,
    /// Settings › Python, made when the page first opens.
    pub python_page: Option<Entity<crate::python_page::PythonPage>>,
    /// Settings › Appearance's custom colour picker, while Custom is chosen.
    pub seed_picker: Option<(Entity<crate::seed_picker::SeedPicker>, Subscription)>,
    /// A setting saved where no window was at hand: applied on next render.
    pending_settings: bool,
    /// Study full screen, as GTK's: the window is full screen, the header,
    /// tabs and mode bar step aside, and a bar slides down from the top edge
    /// while the pointer is there. The sidebar to put back on leaving, the
    /// bar's slide, whether the pointer rests on it, and its hide timer.
    study: bool,
    /// Closing the presenter asked to leave full screen and the window has
    /// not yet: that moment is not study full screen.
    leaving_presenter: bool,
    study_sidebar: bool,
    study_shown: bool,
    study_slide: Option<(std::time::Instant, f32)>,
    study_hover: bool,
    study_hide: Option<gpui::Task<()>>,
    /// The study bar's own node, to tell when a control on it has focus.
    study_focus: FocusHandle,
    mode_pill: std::rc::Rc<std::cell::RefCell<mode_pill::ModePill>>,
    /// Settings sliders (Reading): key, state, the value last saved from or
    /// shown on it, and its subscription. Made when the page first opens.
    pub setting_sliders: Vec<(&'static str, Entity<gpui_material_components::SliderState>, f64, Subscription)>,
    _subscriptions: Vec<Subscription>,
    /// Each tab's events, dropped when it closes or leaves the window.
    tab_subscriptions: std::collections::HashMap<gpui::EntityId, [Subscription; 2]>,
    /// This window's tabs in `session.json`, beside every other window's.
    session_slot: crate::session_store::Slot,
    /// Tabs shown since they opened, their reading place put back
    /// (`crate::positions`): only these record where they are read, so a
    /// tab never shown cannot forget its place.
    placed: HashSet<gpui::EntityId>,
    place_timer: Option<gpui::Task<()>>,
    place_seen: Option<(gpui::EntityId, usize)>,
    /// Tabs whose file changed on disk under unsaved edits.
    conflicted: HashSet<gpui::EntityId>,
    /// The tab being dragged, until it is dropped or let go.
    dragging: Option<Entity<NoteView>>,
    /// Where a tab dragged from another window would land in this strip.
    incoming: Option<usize>,
    tab_motion: tab_drag::TabMotion,
    tab_scroll: gpui::ScrollHandle,
    /// The tab last scrolled into view, so scrolling away by hand holds.
    revealed_tab: Option<gpui::EntityId>,
}

impl Workspace {
    pub fn new(paths: Vec<PathBuf>, folder: Option<PathBuf>, restore: crate::session::Window, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::agents::register(cx.entity().downgrade(), window.window_handle());
        // The compositor's or system's close (title bar, Alt+F4, the dock)
        // asks first, as GTK's close-request: unsaved words are never lost.
        let closing = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            closing.update(cx, |this, cx| this.ready_to_close(Closing::Window, window, cx)).unwrap_or(true)
        });
        let palette = Palette::resolve(&crate::theme::load(), is_dark(window.appearance()));
        let filter = cx.new(|cx| TextField::new(crate::i18n::tr("Filter this folder"), cx));
        let find = cx.new(|cx| TextField::new(crate::i18n::tr("Find in note"), cx));
        let replace = cx.new(|cx| TextField::new(crate::i18n::tr("Replace with"), cx));
        let zoom_slider = cx.new(|_| gpui_material_components::SliderState::new().min(crate::zoom::MIN).max(crate::zoom::MAX).step(0.05).default_value(1.0f32));
        let zoom_field = cx.new(|cx| {
            let mut field = TextField::new("100%", cx);
            field.centered = true;
            field.show_text("100%", cx);
            field
        });
        let zoom_focus = zoom_field.read(cx).focus_handle(cx);
        let mut subscriptions = vec![
            cx.subscribe_in(&zoom_slider, window, Self::zoom_dragged),
            cx.subscribe_in(&zoom_field, window, Self::zoom_field_event),
            // GTK commits a typed zoom on Enter and when focus leaves.
            cx.on_blur(&zoom_focus, window, |this: &mut Self, window, cx| this.commit_zoom_field(window, cx)),
            cx.observe_window_appearance(window, |this: &mut Self, window, cx| this.refresh_palette(window, cx)),
            // The desktop changed which caption buttons it wants.
            window.observe_button_layout_changed(|window, _| window.refresh()),
            // Leaving the window ends a shortcut recording (GTK's focus-leave).
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if !window.is_window_active() && this.recording.take().is_some() {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&filter, window, Self::filter_event),
            cx.subscribe_in(&find, window, Self::find_event),
            cx.subscribe_in(&replace, window, Self::replace_event),
        ];
        subscriptions.shrink_to_fit();
        let updater = crate::updater::shared(cx);
        subscriptions.push(cx.observe(&updater, |_, _, cx| cx.notify()));
        subscriptions.push(cx.subscribe_in(&updater, window, Self::update_notice));
        let toast_paint = crate::toast::Paint::default();
        let mut this = Self {
            tabs: Vec::new(),
            active: 0,
            sidebar: false,
            sidebar_slide: None,
                    sidebar_tab: SidebarTab::Folder,
            sidebar_width: resize::saved_width(),
            resizing: false,
            popup: None,
            recent: Default::default(),
            outline: Default::default(),
            folder: None,
            root: None,
            files: Default::default(),
            places: Default::default(),
            located: None,
            filter,
            find,
            replace,
            find_open: false,
            find_pending: None,
            link_request: 0,
            replace_open: false,
            find_options: Default::default(),
            palette,
            focus: cx.focus_handle(),
            settings_open: false,
            modal_shown: false,
            modal_focus: cx.focus_handle(),
            last_focus: None,
            prior_focus: None,
            settings_page: 0,
            untitled: 0,
            switcher: None,
            folder_search: None,
            picture_load: None,
            viewer: None,
            presenter: None,
            recording: None,
            shortcut_note: None,
            update_message: None,
            installation: Default::default(),
            update_checking: false,
            updater,
            storage_bytes: None,
            storage_measuring: false,
            storage_rows: None,
            storage_message: None,
            python_page: None,
            agents_page: None,
            seed_picker: None,
            pending_settings: false,
            study: false,
            leaving_presenter: false,
            study_sidebar: false,
            study_shown: false,
            study_slide: None,
            study_hover: false,
            study_hide: None,
            study_focus: cx.focus_handle(),
            mode_pill: Default::default(),
            setting_sliders: Vec::new(),
            more_anchor: Default::default(),
            repair: None,
            repairable: true,
            repair_seen: None,
            repair_check: None,
            export_error: None,
            exporting: None,
            export: None,
            pdf_review: None,
            close_prompt: None,
            closing: None,
            window_title: String::new(),
            zoom_slider,
            zoom_field,
            zoom_field_shown: 1.0,
            snackbars: cx.new(|_| crate::toast::host(toast_paint.clone())),
            toast_paint,
            _subscriptions: subscriptions,
            tab_subscriptions: Default::default(),
            session_slot: crate::session_store::Slot::new(),
            placed: HashSet::new(),
            place_timer: None,
            place_seen: None,
            conflicted: HashSet::new(),
            dragging: None,
            incoming: None,
            tab_motion: Default::default(),
            tab_scroll: Default::default(),
            revealed_tab: None,
        };
        this.restore(restore, window, cx);
        this.receive_tab(window, cx);
        for path in paths {
            this.open_path(&path, window, cx);
        }
        if this.tabs.is_empty() {
            this.new_note(window, cx);
        }
        if let Some(folder) = folder {
            this.set_folder(folder, cx);
        }
        this.follow_location(cx);
        this.style_fields(cx);
        this
    }

    fn refresh_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = crate::theme::load();
        let scheme = crate::theme::window_scheme(&value, is_dark(window.appearance()), self.study);
        let palette = Palette::with_scheme(&value, scheme);
        if palette != self.palette {
            self.palette = palette.clone();
            for tab in &self.tabs {
                tab.update(cx, |view, cx| view.set_palette(palette.clone(), cx));
            }
            self.style_fields(cx);
            crate::material::apply(&palette, window, cx);
            cx.notify();
        }
    }

    fn style_fields(&mut self, cx: &mut Context<Self>) {
        let p = self.palette.clone();
        for field in [&self.filter, &self.find, &self.replace] {
            field.update(cx, |field, cx| {
                field.set_colors(p.text, p.muted, p.primary);
                cx.notify();
            });
        }
        self.zoom_field.update(cx, |field, cx| {
            field.set_colors(p.on_secondary_container, Palette::alpha(p.on_secondary_container, 0.6), p.primary);
            cx.notify();
        });
    }

    // ---- Tabs ---------------------------------------------------------------

    fn current(&self) -> Option<&Entity<NoteView>> {
        self.tabs.get(self.active)
    }

    fn add_tab(&mut self, view: Entity<NoteView>, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        view.update(cx, |view, _| view.workspace_root = root);
        let subscription = cx.subscribe_in(&view, window, |this, view, event: &NoteEvent, window, cx| match event {
            NoteEvent::Edited | NoteEvent::Saved => {
                this.persist(cx);
                cx.notify();
            }
            NoteEvent::OpenLink(target) => this.follow_link(view.clone(), target.clone(), window, cx),
            NoteEvent::Drop(paths) => this.drop_paths(paths, window, cx),
            NoteEvent::Notify(message, file) => this.notify_with_file(message.clone(), file.clone(), window, cx),
            NoteEvent::View(viewable, image, editable) => {
                let note = editable.then(|| view.downgrade());
                this.open_viewer(viewable.clone(), image.clone(), note, window, cx)
            }
            NoteEvent::PythonSetup(package) => {
                let folder = this.folder_path();
                let palette = this.palette.clone();
                let page = this.python_page.get_or_insert_with(|| {
                    cx.new(|cx| crate::python_page::PythonPage::new(palette, folder.clone(), cx))
                });
                page.update(cx, |page, cx| {
                    page.set_folder(folder, cx);
                    page.suggest_package(package, cx);
                });
                this.settings_open = true;
                this.set_settings_page(5, cx);
            }
            NoteEvent::Present(source, deck, step) => this.present(view.downgrade(), source, *deck, *step, window, cx),
        });
        // Scrolling and caret moves mark the Contents section in view and
        // save the reading place once it settles; a disk conflict dots the tab.
        let watch = cx.observe(&view, |this, view, cx| {
            this.follow_section(&view, cx);
            this.follow_conflict(&view, cx);
            this.track_place(&view, cx);
        });
        self.tab_subscriptions.insert(view.entity_id(), [subscription, watch]);
        self.record_place(cx);
        // The startup Untitled gives way to the first opened note, as GTK.
        if self.tabs.len() == 1 && self.tabs[0].read(cx).path.is_none() && !self.tabs[0].read(cx).dirty() && self.tabs[0].read(cx).text.is_empty() {
            self.tabs.clear();
        }
        self.release_inactive(cx);
        self.tabs.push(view);
        self.active = self.tabs.len() - 1;
        self.focus_note(window, cx);
        self.persist(cx);
        cx.notify();
    }

    fn focus_note(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.current() {
            let focus = view.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
    }

    /// Files dropped on the window: each opens in a tab of its own, a
    /// folder in the sidebar.
    fn drop_paths(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_open() {
            return;
        }
        for path in paths {
            if path.is_dir() {
                self.set_sidebar(true);
                self.sidebar_tab = SidebarTab::Folder;
                self.set_folder(path.clone(), cx);
            } else {
                self.open_path(path, window, cx);
            }
        }
        window.activate_window();
        cx.notify();
    }

    pub fn open_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if crate::pictures::viewer_path(path) {
            self.open_picture(path.to_path_buf(), window, cx);
            return;
        }
        let same = |other: &Path| other == path || (other.canonicalize().ok().is_some() && other.canonicalize().ok() == path.canonicalize().ok());
        if let Some(index) = self.tabs.iter().position(|tab| tab.read(cx).path.as_deref().is_some_and(same)) {
            self.activate(index, window, cx);
            return;
        }
        let opened = NoteView::open_entity(path, self.palette.clone(), cx);
        match opened {
            Ok(view) => {
                crate::recent::remember(path);
                self.add_tab(view, window, cx);
            }
            Err(error) => self.notify_text(format!("{} · {error}", crate::i18n::tr("Could not open note")), window, cx),
        }
    }

    /// The last session's tabs: notes reopened with any unsaved words over
    /// the file's, and Untitled notes that had words, as GTK does.
    fn restore(&mut self, saved: crate::session::Window, window: &mut Window, cx: &mut Context<Self>) {
        let mut selected = 0;
        for (index, tab) in saved.tabs.into_iter().enumerate() {
            // Never use current() after a failed open. It may still be the
            // previous file, and applying another draft would autosave over it.
            let Some((opened, draft)) = crate::session_store::recover(tab, |path| {
                if !path.is_file() {
                    return None;
                }
                let view = NoteView::open_entity(path, self.palette.clone(), cx).ok()?;
                crate::recent::remember(path);
                Some(view)
            }) else { continue };
            let view = opened.unwrap_or_else(|| self.untitled_view(cx));
            if let Some(draft) = draft {
                view.update(cx, |view, cx| view.apply_draft(draft, cx));
            }
            selected += usize::from(index < saved.active);
            self.add_tab(view, window, cx);
        }
        if !self.tabs.is_empty() {
            self.activate(selected.min(self.tabs.len() - 1), window, cx);
        }
    }

    fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.untitled_view(cx);
        self.add_tab(view, window, cx);
    }

    fn untitled_view(&mut self, cx: &mut Context<Self>) -> Entity<NoteView> {
        self.untitled += 1;
        let number = self.untitled;
        let palette = self.palette.clone();
        cx.new(|cx| {
            let mut view = NoteView::new(None, String::new(), None, crate::settings::mode_for(""), palette, cx);
            view.untitled_number = number;
            view
        })
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let view = self.tabs[index].clone();
        if self.close_prompt.is_some() {
            return;
        }
        if self.exporting.as_ref().is_some_and(|(_, _, tab)| tab == &view) {
            self.show_export_progress(window, cx);
            return;
        }
        if !self.flush_for_close(&view, window, cx) {
            self.active = index;
            window.focus(&self.focus, cx);
            self.close_prompt = Some(view);
            cx.notify();
            return;
        }
        self.remove_tab(index, window, cx);
    }

    fn flush_for_close(&mut self, view: &Entity<NoteView>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let note = view.read(cx);
        if !needs_close_prompt(note.dirty(), note.path.is_some(), note.text.trim().is_empty()) {
            return true;
        }
        if !may_autosave_on_close(note.path.is_some(), crate::settings::autosave()) {
            return false;
        }
        self.save_existing(view, window, cx)
    }

    fn save_existing(&mut self, view: &Entity<NoteView>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match view.update(cx, |view, cx| view.save(cx)) {
            Ok(()) => true,
            Err(error) => {
                self.notify_text(crate::i18n::trf("Could not save note. {error}", &[("error", &error.to_string())]), window, cx);
                false
            }
        }
    }

    fn remove_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.tabs[index].clone();
        self.record_view_place(&view, cx);
        self.placed.remove(&view.entity_id());
        self.tab_subscriptions.remove(&view.entity_id());
        self.places.remove(&view.entity_id());
        if self.located == Some(view.entity_id()) {
            self.located = None;
        }
        if let Some(path) = view.read(cx).path.clone() {
            crate::closed_tabs::closed(path);
        }
        self.tabs.remove(index);
        // Its pages, pictures and undo history are freed: return them to
        // the system once closing settles (GTK's close_tab → trim_soon).
        crate::memory::trim_soon();
        if self.tabs.is_empty() {
            self.new_note(window, cx);
        }
        self.active = self.active.min(self.tabs.len() - 1);
        self.focus_note(window, cx);
        self.persist(cx);
        cx.notify();
    }

    fn finish_close_prompt(&mut self, choice: unsaved::Choice, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.close_prompt.take() else { return };
        cx.notify();
        let Some(index) = self.tabs.iter().position(|tab| *tab == view) else {
            self.closing = None;
            return;
        };
        self.activate(index, window, cx);
        match unsaved::step(choice, view.read(cx).path.is_none()) {
            unsaved::Step::SaveAs => self.choose_save_path(true, window, cx),
            unsaved::Step::Save => {
                if self.save_existing(&view, window, cx) {
                    self.saved_for_close(&view, window, cx);
                } else {
                    self.closing = None;
                }
            }
            unsaved::Step::Close => {
                self.remove_tab(index, window, cx);
                self.continue_close(window, cx);
            }
            unsaved::Step::Stay => self.closing = None,
        }
    }

    fn saved_for_close(&mut self, view: &Entity<NoteView>, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing.is_some() {
            self.continue_close(window, cx);
        } else if let Some(index) = self.tabs.iter().position(|tab| tab == view) {
            self.remove_tab(index, window, cx);
        }
    }

    /// GTK's close-request: save what autosave hasn't written yet, then
    /// ask about each note whose words would still be lost. True when the
    /// window may go now (the session is kept); otherwise a prompt is up
    /// and answering it goes on with the close, or Cancel ends it.
    fn ready_to_close(&mut self, closing: Closing, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.exporting.is_some() {
            self.show_export_progress(window, cx);
            return false;
        }
        // Quitting outranks closing one window.
        let closing = if self.closing == Some(Closing::App) { Closing::App } else { closing };
        if self.close_prompt.is_some() {
            self.closing = Some(closing);
            return false;
        }
        // Stop at the first unsaved tab. Cancelling must leave later
        // notes alone, especially when the writer disabled autosave.
        for index in 0..self.tabs.len() {
            let tab = self.tabs[index].clone();
            if self.flush_for_close(&tab, window, cx) {
                continue;
            }
            self.closing = Some(closing);
            self.activate(index, window, cx);
            window.focus(&self.focus, cx);
            self.close_prompt = Some(tab);
            cx.notify();
            return false;
        }
        self.closing = None;
        self.record_place(cx);
        self.persist(cx);
        true
    }

    /// The header's close button and Close window.
    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ready_to_close(Closing::Window, window, cx) {
            window.remove_window();
        }
    }

    /// After a prompt was answered: on to the next unsaved note, or close.
    fn continue_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(closing) = self.closing else { return };
        if !self.ready_to_close(closing, window, cx) {
            return;
        }
        match closing {
            Closing::Window => window.remove_window(),
            // Out of this window's update first: quitting asks every window.
            Closing::App => cx.spawn(async move |_, cx| cx.update(quit)).detach(),
        }
    }

    /// The open notes, in tab order (for agents).
    pub fn tab_views(&self) -> &[Entity<NoteView>] {
        &self.tabs
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    /// Bring tab `index` forward (an agent's activate_tab).
    pub fn show_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(index, window, cx);
    }

    fn release_inactive(&self, cx: &mut Context<Self>) {
        if let Some(view) = self.current() {
            view.update(cx, |view, cx| view.release_large_layout(cx));
        }
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.tabs.len() {
            if index != self.active {
                self.record_place(cx);
                self.release_inactive(cx);
                self.active = index;
                self.persist(cx);
            }
            self.focus_note(window, cx);
            cx.notify();
        }
    }

    /// A link followed from a note, as GTK's follow_link: web and mail
    /// open outside, `#headings` scroll, notes open (a missing
    /// `[[New note]]` is made beside this one), pictures open in the viewer.
    fn follow_link(&mut self, view: Entity<NoteView>, target: String, window: &mut Window, cx: &mut Context<Self>) {
        use crate::links::Destination;
        self.link_request = self.link_request.wrapping_add(1);
        let request = self.link_request;
        match Destination::parse(target.trim()) {
            Some(Destination::External(uri)) => crate::links::open_url(&uri, cx),
            Some(Destination::Heading(heading)) => view.update(cx, |view, cx| view.open_heading(&heading, cx)),
            Some(Destination::Note { relative, heading }) => {
                let Some(source) = view.read(cx).path.clone() else { return };
                let root = self.root.clone().filter(|folder| source.canonicalize().ok().zip(folder.canonicalize().ok()).is_some_and(|(note, folder)| note.starts_with(folder))).or_else(|| source.parent().map(Path::to_path_buf));
                let Some(root) = root else { return };
                // A linked picture opens in the viewer, in its own colours.
                // Other files are never launched from a note.
                if let Some(path) = crate::links::resolve_file(&source, &root, &relative) {
                    self.open_picture(path, window, cx);
                    return;
                }
                let handle = window.window_handle();
                cx.spawn(async move |this, cx| {
                    let found = cx
                        .background_executor()
                        .spawn(async move {
                            crate::links::resolve_link(&source, &root, &relative).map(Ok).or_else(|| {
                                let path = crate::links::new_note_path(&source, &relative)?;
                                Some(crate::links::create_note(&path).map(|_| path))
                            })
                        })
                        .await;
                    let _ = handle.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| if !link_wanted(request, this.link_request, this.current() == Some(&view), this.overlay_open()) {
                            // Another link, tab or sheet came first (GTK's
                            // `link_request`); a note just made stays made.
                        } else { match found {
                            Some(Ok(path)) => {
                                // A note the link just made shows in the folder list too.
                                if this.folder.as_ref().is_some_and(|folder| path.starts_with(folder)) {
                                    this.rescan_folder(cx);
                                }
                                this.open_within(&path, window, cx);
                                if let Some(opened) = this.current().cloned() {
                                    // A named heading outranks where the
                                    // note was last read.
                                    if !heading.trim().is_empty() {
                                        this.placed.insert(opened.entity_id());
                                    }
                                    opened.update(cx, |view, cx| view.open_heading(&heading, cx));
                                }
                            }
                            Some(Err(error)) => this.notify_text(crate::i18n::trf("Could not create the note. {error}", &[("error", &error.to_string())]), window, cx),
                            None => this.notify_text(crate::i18n::tr("Could not find the linked note in this workspace."), window, cx),
                        }});
                    });
                })
                .detach();
            }
            None => self.notify_text(crate::i18n::tr("This link format is unsupported."), window, cx),
        }
    }

    /// Whether a sheet or overlay is over the note.
    fn overlay_open(&self) -> bool {
        self.popup.is_some() || self.switcher.is_some() || self.folder_search.is_some() || self.settings_open
            || self.viewer.is_some() || self.export.is_some() || self.repair.is_some() || self.pdf_review.is_some()
            || self.close_prompt.is_some()
    }

    /// GTK's `record_position`: remember where the shown tab is read.
    fn record_place(&self, cx: &App) {
        if let Some(view) = self.current() {
            self.record_view_place(view, cx);
        }
    }

    fn record_view_place(&self, view: &Entity<NoteView>, cx: &App) {
        if !self.placed.contains(&view.entity_id()) {
            return;
        }
        let note = view.read(cx);
        let (Some(path), Some(top)) = (note.path.as_deref(), note.reading_offset()) else { return };
        crate::positions::record(path, &note.text, top);
    }

    /// GTK's `track_position`: a place settles a moment after scrolling,
    /// so it survives the app being killed. One timer at a time; nothing is
    /// written while the place stands still.
    fn track_place(&mut self, view: &Entity<NoteView>, cx: &mut Context<Self>) {
        if self.place_timer.is_some() || self.current() != Some(view) {
            return;
        }
        self.place_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
            let _ = this.update(cx, |this, cx| {
                this.place_timer = None;
                let now = this.current().and_then(|view| Some((view.entity_id(), view.read(cx).reading_offset()?)));
                if now != this.place_seen {
                    this.place_seen = now;
                    this.record_place(cx);
                }
            });
        }));
    }

    /// GTK's `restore_position`: the first time a tab with a file shows,
    /// scroll it back to where it was last read.
    fn restore_place(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else { return };
        if !self.placed.insert(view.entity_id()) {
            return;
        }
        let place = {
            let note = view.read(cx);
            note.path.as_deref().and_then(|path| crate::positions::find(path, &note.text))
        };
        if let Some(offset) = place {
            view.update(cx, |view, cx| view.reveal_place(offset, cx));
        }
    }

    /// Keep the session and unsaved drafts, as GTK does after each change:
    /// this window's tabs go to the session store, which writes them with
    /// every other window's a moment later, off the UI thread.
    fn persist(&self, cx: &App) {
        let tabs: Vec<crate::session::Tab> = self
            .tabs
            .iter()
            .map(|tab| {
                let view = tab.read(cx);
                crate::session::Tab { path: view.path.clone(), draft: view.dirty().then(|| view.text.clone()) }
            })
            .collect();
        self.session_slot.publish(crate::session::Window { tabs, active: self.active });
    }

    // ---- Folder ---------------------------------------------------------------

    fn set_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.keep_location();
        self.located = self.current().map(Entity::entity_id);
        self.folder = Some(folder.clone());
        self.root = Some(folder.clone());
        for tab in &self.tabs {
            let root = folder.clone();
            tab.update(cx, |view, _| view.workspace_root = Some(root));
        }
        self.watch_folder(cx);
    }

    /// The folder list's "Open folder" and "Parent folder": show another
    /// folder of the same workspace (GTK's `Location`).
    fn browse_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.folder = Some(folder);
        self.watch_folder(cx);
        cx.notify();
    }

    // ---- Find -----------------------------------------------------------------

    fn find_event(&mut self, _: &Entity<TextField>, event: &FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else { return };
        match event {
            FieldEvent::Changed(term) => {
                let options = self.find_options;
                let term = term.clone();
                self.find_pending = None;
                if find_waits(&term, view.read(cx).text.len()) {
                    self.find_pending = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(75)).await;
                        let _ = this.update(cx, |this, cx| {
                            this.find_pending = None;
                            view.update(cx, |view, cx| view.set_find(term, options, cx));
                            cx.notify();
                        });
                    }));
                } else {
                    view.update(cx, |view, cx| view.set_find(term, options, cx));
                }
            }
            // A search still waiting runs now and shows its first match.
            FieldEvent::Submit { back } => {
                if !self.flush_find(cx) {
                    view.update(cx, |view, cx| view.find_step(!back, cx));
                }
            }
            FieldEvent::Escape => self.close_find(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn replace_event(&mut self, _: &Entity<TextField>, event: &FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else { return };
        match event {
            FieldEvent::Submit { back } => {
                let with = self.replace.read(cx).text.clone();
                let all = *back;
                self.flush_find(cx);
                view.update(cx, |view, cx| view.replace(&with, all, cx));
            }
            FieldEvent::Escape => self.close_find(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Run a search that is still waiting; whether one was.
    fn flush_find(&mut self, cx: &mut Context<Self>) -> bool {
        if self.find_pending.take().is_none() {
            return false;
        }
        let term = self.find.read(cx).text.clone();
        let options = self.find_options;
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.set_find(term, options, cx));
        }
        true
    }

    fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = true;
        self.replace_open = replace || self.replace_open;
        if replace {
            self.markdown_for_replace(window, cx);
        }
        // The selected words become the search, as GTK.
        if let Some(view) = self.current() {
            let (text, selection) = {
                let view = view.read(cx);
                (view.text.clone(), view.selection())
            };
            if !selection.is_empty() && !text[selection.clone()].contains('\n') {
                let term = text[selection].to_owned();
                self.find.update(cx, |field, cx| field.set_text(&term, cx));
            }
        }
        let term = self.find.read(cx).text.clone();
        let options = self.find_options;
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.set_find(term, options, cx));
        }
        let focus = self.find.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Turning Replace on in Read or Live opens Source, where the Markdown
    /// it edits is shown (GTK's replace toggle). The note's default mode is
    /// left alone: this is a detour, not a choice of mode.
    fn markdown_for_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.current().cloned() {
            if !view.read(cx).shows_markdown() {
                view.update(cx, |view, cx| view.set_mode(Mode::Source, window, cx));
            }
        }
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = false;
        self.find_pending = None;
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.close_find(cx));
        }
        self.focus_note(window, cx);
        cx.notify();
    }

    fn toggle_option(&mut self, which: u8, cx: &mut Context<Self>) {
        match which {
            0 => self.find_options.case = !self.find_options.case,
            1 => self.find_options.word = !self.find_options.word,
            _ => self.find_options.regex = !self.find_options.regex,
        }
        let term = self.find.read(cx).text.clone();
        let options = self.find_options;
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.set_find(term, options, cx));
        }
        cx.notify();
    }

    // ---- Commands ---------------------------------------------------------------

    /// GTK's "Insert image or file…": pictures are copied into the note
    /// (or linked when already beside it), other files linked.
    fn insert_media(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else { return };
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(crate::i18n::tr("Insert").into()) });
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = view.update(cx, |view, cx| view.insert_files(paths, cx));
            }
        })
        .detach();
    }

    fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(crate::i18n::tr("Open").into()) });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        for path in paths {
                            this.open_path(&path, window, cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    fn open_folder_dialog(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(crate::i18n::tr("Open folder").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = paths.await {
                if let Some(folder) = paths.pop() {
                    let _ = this.update(cx, |this, cx| {
                        this.set_sidebar(true);
                        this.sidebar_tab = SidebarTab::Folder;
                        this.set_folder(folder, cx);
                    });
                }
            }
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else { return };
        if view.read(cx).path.is_none() {
            self.save_as(window, cx);
            return;
        }
        if self.save_existing(&view, window, cx) {
            self.notify_text(crate::i18n::tr("Note saved"), window, cx);
        }
    }

    fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_save_path(false, window, cx);
    }

    fn choose_save_path(&mut self, close_after_save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else { return };
        // GTK's `draft_folder`, else Settings › Writing › New note location.
        let directory = view.read(cx).path.as_deref().and_then(Path::parent).map(Path::to_path_buf).or_else(|| self.folder.clone().filter(|folder| folder.is_dir())).or_else(crate::settings::new_note_folder).unwrap_or_else(|| PathBuf::from("."));
        let name = view.read(cx).path.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Untitled.md".into());
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let path = match chosen.await {
                Ok(Ok(Some(path))) => Some(path),
                _ => None,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let saved = path.is_some_and(|path| {
                    match view.update(cx, |view, cx| view.save_as(path, cx)) {
                        Ok(()) => true,
                        Err(error) => {
                            this.notify_text(crate::i18n::trf("Could not save note. {error}", &[("error", &error.to_string())]), window, cx);
                            false
                        }
                    }
                });
                if saved && !close_after_save {
                    this.notify_text(crate::i18n::tr("Note saved"), window, cx);
                }
                if close_after_save {
                    if unsaved::closes_after_save(saved) {
                        this.saved_for_close(&view, window, cx);
                    } else {
                        this.closing = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn export_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_export(false, window, cx);
    }

    /// GTK's export sheet; Share opens it on the portable format.
    fn show_export_progress(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((format, job, _)) = &self.exporting else { return };
        let toast = if *format == crate::export::Format::Pdf {
            let job = job.clone();
            self.snackbar(crate::i18n::tr("Typesetting PDF…"))
                .action(crate::i18n::tr("Cancel"), move |_, _| job.cancel())
                .show_dismiss(false)
        } else {
            self.snackbar(crate::i18n::tr("Exporting note…"))
        };
        self.snackbars.update(cx, |host, cx| host.replace(toast.timeout(None), window, cx));
    }

    fn open_export(&mut self, sharing: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.exporting.is_some() {
            self.show_export_progress(window, cx);
            return;
        }
        if self.export.is_some() || self.current().is_none() {
            return;
        }
        let palette = self.palette.clone();
        let dialog = cx.new(|cx| crate::export_dialog::ExportDialog::new(sharing, palette, window, cx));
        let subscription = cx.subscribe_in(&dialog, window, |this, _, event: &crate::export_dialog::ExportEvent, window, cx| {
            this.export = None;
            if let crate::export_dialog::ExportEvent::Export { format, options, sharing } = event {
                this.export_to(*format, options.clone(), *sharing, window, cx);
            }
            cx.notify();
        });
        self.export = Some((dialog, subscription));
        cx.notify();
    }

    fn export_to(&mut self, format: crate::export::Format, options: serde_json::Value, sharing: bool, window: &mut Window, cx: &mut Context<Self>) {
        use crate::export::Format;
        let Some(view) = self.current().cloned() else { return };
        if format == Format::Pdf {
            if let Err(error) = crate::export::save_options(&options) {
                self.notify_text(crate::i18n::trf("Could not save PDF settings. {error}", &[("error", &error.to_string())]), window, cx);
            }
            // GTK's review before typesetting: broken delimiters otherwise
            // print as raw TeX or fail the export.
            let count = smd_document::repair::suggest_repairs(&view.read(cx).text).len();
            if count > 0 {
                window.focus(&self.focus, cx);
                self.pdf_review = Some((count, options));
                cx.notify();
                return;
            }
        }
        self.pick_and_export(format, options, sharing, window, cx);
    }

    /// GTK's "N LaTeX issues found" before a PDF: repair and export, export
    /// as it is, or cancel.
    fn finish_pdf_review(&mut self, choice: u8, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, options)) = self.pdf_review.take() else { return };
        cx.notify();
        if !matches!(choice, 1 | 2) {
            self.focus_note(window, cx);
            return;
        }
        if choice == 2 {
            if let Some(view) = self.current().cloned() {
                view.update(cx, |view, cx| {
                    let text = view.text.clone();
                    let repairs = smd_document::repair::suggest_repairs(&text);
                    let all: Vec<&smd_document::repair::Repair> = repairs.iter().collect();
                    view.apply_repairs(&text, &all, cx);
                });
            }
        }
        self.pick_and_export(crate::export::Format::Pdf, options, false, window, cx);
    }

    fn close_prompt_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.close_prompt.as_ref()?;
        let title = unsaved::title(crate::i18n::tr(unsaved::TITLE), &view.read(cx).title());
        Some(self.choice_modal(
            "close-prompt",
            title,
            crate::i18n::tr(unsaved::BODY),
            unsaved::BUTTONS.map(|button| crate::i18n::tr(button.label())),
            cx,
            |this, choice, window, cx| this.finish_close_prompt(unsaved::Choice::at(Some(choice.into())), window, cx),
        ))
    }

    fn pdf_review_prompt(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (count, _) = self.pdf_review.as_ref()?;
        let title = if *count == 1 { crate::i18n::tr("1 LaTeX issue found").to_owned() } else { crate::i18n::trf("{count} LaTeX issues found", &[("count", &count.to_string())]) };
        Some(self.choice_modal(
            "pdf-review",
            title,
            crate::i18n::tr("Some formulas may print as raw TeX. Repair them before exporting, or export the note as it is."),
            [crate::i18n::tr("Cancel"), crate::i18n::tr("Export anyway"), crate::i18n::tr("Repair & Export")],
            cx,
            |this, choice, window, cx| this.finish_pdf_review(choice, window, cx),
        ))
    }

    /// A Material dialog with three answers: a text button (0, also a click
    /// outside), a tonal one (1) and the filled main one (2).
    fn choice_modal(
        &self,
        id: &'static str,
        title: String,
        body: impl Into<SharedString>,
        labels: [&'static str; 3],
        cx: &mut Context<Self>,
        answer: fn(&mut Self, u8, &mut Window, &mut Context<Self>),
    ) -> AnyElement {
        let p = &self.palette;
        let button = |index: usize, kind: u8| {
            let (bg, fg) = match kind {
                2 => (Some(p.primary), p.on_primary),
                1 => (Some(p.secondary_container), p.on_secondary_container),
                _ => (None, p.primary),
            };
            div()
                .id((id, index))
                .h(px(44.0))
                .px(px(20.0))
                .ui_row()
                .items_center()
                .rounded_full()
                .when_some(bg, |d, bg| d.bg(bg))
                .text_color(fg)
                .font_weight(FontWeight(650.0))
                .cursor_pointer()
                .hover(|s| s.opacity(0.92))
                .child(labels[index])
                .named(gpui::Role::Button, labels[index])
                .key_focus(p.primary)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| answer(this, kind, window, cx)))
        };
        let body: SharedString = body.into();
        let close = crate::chrome::icon_button("modal-close", "X", crate::i18n::tr("Close"), p, crate::chrome::act(cx, move |this, window, cx| answer(this, u8::MAX, window, cx)));
        let card = crate::export_dialog::sheet(p, if id == "export-error" { 560.0 } else { 490.0 })
            .max_w(gpui::relative(0.94))
            .id((id, 9usize))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(crate::export_dialog::heading(title.clone(), close))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(20.0))
                    .px(px(18.0))
                    .pt(px(8.0))
                    .pb(px(18.0))
                    .child(div().id((id, 10usize)).max_h(px(240.0)).overflow_y_scroll().child(body.clone()))
                    .child(div().ui_row().justify_end().gap(px(8.0))
                        .when(!labels[0].is_empty(), |d| d.child(button(0, 0)))
                        .child(button(1, 1)).child(button(2, 2))),
            );
        let scrimmed = div()
            .id(id)
            .dialog(title)
            .aria_description(body)
            .occlude()
            .absolute()
            .inset_0()
            .ui_row()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| answer(this, u8::MAX, window, cx)))
            .child(crate::export_dialog::frost_sheet(crate::export_dialog::enter(card, id), p));
        crate::glass::frosted(scrimmed, 0.0, crate::export_dialog::scrim(p), 1.0).into_any_element()
    }

    fn pick_and_export(&mut self, format: crate::export::Format, options: serde_json::Value, sharing: bool, window: &mut Window, cx: &mut Context<Self>) {
        use crate::export::Format;
        let Some(view) = self.current().cloned() else { return };
        let source = {
            let view = view.read(cx);
            let held = match &view.container {
                Some(crate::note::Container::Portable { note: smd_portable::Note::Portable { document, .. } }) => document.assets.clone(),
                _ => Default::default(),
            };
            crate::export::Source {
                text: view.text.clone(),
                held,
                folder: view.path.as_deref().and_then(Path::parent).map(Path::to_path_buf),
                stem: view.path.as_deref().and_then(Path::file_stem).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| crate::i18n::tr("Note").into()),
            }
        };
        let own = view.read(cx).path.clone();
        let extension = format.extension();
        let directory = source.folder.clone().or_else(dirs_home).unwrap_or_else(|| PathBuf::from("."));
        let same_kind = own.as_deref().and_then(Path::extension).is_some_and(|e| e.eq_ignore_ascii_case(extension));
        let name = format!("{}{}.{extension}", source.stem, if same_kind { crate::i18n::tr(" (export)") } else { "" });
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(target))) = chosen.await else { return };
            let refuse = |this: &gpui::WeakEntity<Self>, message: String, cx: &mut gpui::AsyncWindowContext| {
                let _ = this.update_in(cx, |this, window, cx| this.notify_text(message, window, cx));
            };
            if !target.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)) {
                return refuse(&this, crate::i18n::trf("Choose a filename ending in .{extension}.", &[("extension", extension)]), cx);
            }
            if own.as_deref().is_some_and(|own| own == target ||
                own.canonicalize().ok().zip(target.canonicalize().ok()).is_some_and(|(a, b)| a == b)) {
                return refuse(&this, crate::i18n::tr("Choose a different path to preserve the original note.").into(), cx);
            }
            let job = crate::export::ExportJob::default();
            let started = this.update_in(cx, |this, window, cx| {
                if this.exporting.is_some() || !this.tabs.contains(&view) { return false; }
                this.exporting = Some((format, job.clone(), view));
                this.show_export_progress(window, cx);
                true
            });
            if !matches!(started, Ok(true)) { return; }
            let written = target.clone();
            let worker = job.clone();
            let result = cx.background_executor().spawn(async move { crate::export::run(format, &source, &options, &written, &worker) }).await;
            let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let _ = this.update_in(cx, |this, window, cx| {
                this.exporting = None;
                if job.cancelled() {
                    this.notify_text(crate::i18n::tr("PDF export canceled."), window, cx);
                    return;
                }
                match result {
                    Ok(()) if sharing => {
                        let path = target.clone();
                        let snackbar = this.snackbar(crate::i18n::trf("Share copy ready: {name}", &[("name", &name)]))
                            .action(crate::i18n::tr("Open with…"), move |_, cx| cx.open_with_system(&path))
                            .show_dismiss(false)
                            .timeout(Some(std::time::Duration::from_secs(12)));
                        this.snackbars.update(cx, |host, cx| host.replace(snackbar, window, cx));
                    }
                    Ok(()) => {
                        let snackbar = this.snackbar(crate::i18n::trf("Exported {name}", &[("name", &name)])).timeout(Some(std::time::Duration::from_secs(6)));
                        this.snackbars.update(cx, |host, cx| host.replace(snackbar, window, cx));
                    }
                    Err(error) => {
                        let title = crate::i18n::tr(if format == Format::Pdf { "Could not export the PDF." } else { "Could not export the note." });
                        let reason = crate::i18n::tr_dynamic(&format!("{error:#}"));
                        let weak = cx.entity().downgrade();
                        let snackbar = this.snackbar(title)
                            .timeout(None)
                            .show_dismiss(false)
                            .action(crate::i18n::tr("Show details"), move |_, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.export_error = Some((title.to_owned(), reason.clone()));
                                    cx.notify();
                                });
                            });
                        this.snackbars.update(cx, |host, cx| host.replace(snackbar, window, cx));
                    }
                }
            });
        })
        .detach();
    }

    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.set_mode(mode, window, cx));
        }
        crate::settings::set_default_mode(mode);
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.undo(cx));
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.redo(cx));
        }
    }

    // ---- Drawing ----------------------------------------------------------------

    fn header(&mut self, sidebar_shown: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let mac = cfg!(target_os = "macos");
        let layout = HeaderLayout::for_width(window.viewport_size().width.into(), crate::theme::text_scale() as f32);
        let left = div()
            .ui_row()
            .items_center()
            .gap(px(6.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                crate::chrome::icon_button_with(
                    "sidebar",
                    crate::i18n::tr("Workspace folders"),
                    &p,
                    crate::sidebar_icon::element(sidebar_shown, p.text),
                    crate::chrome::act(cx, |this, _, cx| {
                        this.set_sidebar(!this.sidebar);
                        cx.notify();
                    }),
                ),
            )
            .when(!layout.compact, |d| d.child(crate::chrome::icon_button("open-folder", "FolderOpen", crate::i18n::tr("Open folder"), &p, crate::chrome::act(cx, |this, window, cx| this.open_folder_dialog(window, cx)))))
            .when(!layout.tiny, |d| d.when(!layout.icons, |d| d.child(crate::chrome::labeled_button("open-note", "File", crate::i18n::tr("Open note"), &p, crate::chrome::act(cx, |this, window, cx| this.open_dialog(window, cx)))))
            .when(layout.icons, |d| d.child(crate::chrome::icon_button("open-note", "File", crate::i18n::tr("Open note"), &p, crate::chrome::act(cx, |this, window, cx| this.open_dialog(window, cx))))))
            .when(!layout.tiny, |d| d.child(crate::chrome::icon_button("save", "FloppyDisk", crate::i18n::tr("Save note"), &p, crate::chrome::act(cx, |this, window, cx| this.save(window, cx)))))
            .when(!layout.compact, |d| d.child(crate::chrome::icon_button("undo", "Undo", crate::i18n::tr("Undo"), &p, crate::chrome::act(cx, |this, _, cx| this.undo(cx)))))
            .when(!layout.compact, |d| d.child(crate::chrome::icon_button("redo", "Redo", crate::i18n::tr("Redo"), &p, crate::chrome::act(cx, |this, _, cx| this.redo(cx)))));
        let right = div()
            .ui_row()
            .items_center()
            .gap(px(6.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(!layout.tiny, |d| d.child(crate::chrome::icon_button("find", "MagnifyingGlass", crate::i18n::tr("Find in note"), &p, crate::chrome::act(cx, |this, window, cx| this.open_find(false, window, cx)))))
            .when(!layout.compact, |d| {
                let label = if self.repairable { "Fix LaTeX" } else { crate::repair_panel::NOTHING_TO_FIX };
                d.child(crate::chrome::icon_button_enabled("repair", "Wrench", crate::i18n::tr(label), &p, self.repairable, crate::chrome::act(cx, |this, window, cx| this.open_repairs(window, cx))))
            })
            .when(!layout.compact, |d| d.child(crate::chrome::icon_button("share", "ShareNetwork", crate::i18n::tr("Share note"), &p, crate::chrome::act(cx, |this, window, cx| this.open_export(true, window, cx)))))
            .child(self.more_button(&p, layout, cx))
            .when(!layout.icons, |d| d.child(crate::chrome::filled_button("export", "Export", crate::i18n::tr("Export"), &p, crate::chrome::act(cx, |this, window, cx| this.export_pdf(window, cx)))))
            .when(layout.icons, |d| d.child(crate::chrome::round_button("export", "Export", crate::i18n::tr("Export"), &p, true, crate::chrome::act(cx, |this, window, cx| this.export_pdf(window, cx)))))
            .when(!layout.tiny, |d| d.child(crate::chrome::icon_button("settings", "GearSix", crate::i18n::tr("Settings"), &p, crate::chrome::act(cx, |this, _, cx| {
                this.settings_open = true;
                cx.notify();
            }))))
            .when(!mac, |d| {
                let listed = cx.button_layout().map(|layout| {
                    let has = |wanted: gpui::WindowButton| layout.left.iter().chain(layout.right.iter()).flatten().any(|button| *button == wanted);
                    (has(gpui::WindowButton::Minimize), has(gpui::WindowButton::Maximize))
                });
                let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
                let (minimize, maximize) = crate::chrome::caption_buttons(listed, &desktop);
                let supported = window.window_controls();
                let (icon, label) = if window.is_maximized() {
                    ("Restore", crate::i18n::tr("Restore window"))
                } else {
                    ("Maximize", crate::i18n::tr("Maximize"))
                };
                d.when(minimize && supported.minimize, |d| d.child(crate::chrome::icon_button("minimize", "Minimize", crate::i18n::tr("Minimize"), &p, |window: &mut Window, _: &mut App| window.minimize_window())))
                    .when(maximize && supported.maximize, |d| d.child(crate::chrome::icon_button("maximize", icon, label, &p, |window: &mut Window, _: &mut App| crate::chrome::toggle_maximized(window))))
                    .child(crate::chrome::icon_button("close", "X", crate::i18n::tr("Close"), &p, crate::chrome::act(cx, |this, window, cx| this.close_window(window, cx))))
            });
        // Only empty space between button groups moves or zooms the window.
        let drag_space = div()
            .id("header-drag")
            .flex_1()
            .min_w(px(8.0))
            .h_full()
            // GTK passes its header an empty caption: no note name here.
            // Windows moves, maximizes and snaps a caption area itself.
            .when(cfg!(windows), |d| d.window_control_area(gpui::WindowControlArea::Drag))
            .when(!cfg!(windows), |d| {
                d.on_mouse_down(MouseButton::Left, |event, window, _| {
                    if event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                })
            });
        let dense = crate::chrome::dense(window.viewport_size().height.into());
        div()
            .id("header")
            .ui_row()
            .items_center()
            .justify_between()
            // GTK's `.window-header`: 14 px above the buttons, 8 below.
            .h(px(if dense { 56.0 } else { 68.0 }))
            .pt(px(if dense { 5.0 } else { 14.0 }))
            .pb(px(if dense { 3.0 } else { 8.0 }))
            .px(px(14.0)).when(mac, |d| d.pl(px(90.0)))
            .bg(crate::glass::chrome(p.surface_low, p.dark))
            .when_some(p.artwork.toolbar.as_ref(), |d, layer| d.child(layer.backdrop(p.surface_low)))
            .child(left)
            .child(drag_space)
            .child(right)
            .into_any_element()
    }

    fn mode_bar(&mut self, width: f32, dense: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let mode = self.current().map(|view| view.read(cx).mode).unwrap_or(Mode::Live);
        let scale = crate::theme::text_scale() as f32;
        let compact = width < 930.0 * scale;
        let stacked = width < 600.0 * scale;
        let allow_split = Mode::split_fits(width, scale);
        let shown_mode = mode.visible(allow_split);
        let mut modes = div().id("mode-strip").role(gpui::Role::RadioGroup).min_w(px(0.0)).overflow_x_scroll().ui_row().items_center().gap(px(4.0)).pl(px(4.0));
        if let Some(active) = Mode::ALL.into_iter().position(|each| each == shown_mode) {
            modes = modes.child(mode_pill::pill(&self.mode_pill, active, p.primary));
        }
        for (index, each) in Mode::ALL.into_iter().filter(|each| allow_split || *each != Mode::Split).enumerate() {
            let active = each == shown_mode;
            let pill = div()
                .id(("mode", index)).flex_none().whitespace_nowrap()
                .named(gpui::Role::RadioButton, crate::i18n::tr(each.label()))
                .aria_toggled(gpui::Toggled::from(active))
                .h(px(36.0))
                .px(px(if compact { 10.0 } else { 16.0 }))
                .ui_row()
                .items_center()
                .rounded_full()
                .text_size(crate::theme::ui(15.0))
                .cursor_pointer()
                // The fill is the sliding pill underneath.
                .relative()
                .child(mode_pill::place(&self.mode_pill, Mode::ALL.into_iter().position(|mode| mode == each).unwrap_or(0)))
                .when(active, |d| d.text_color(p.on_primary).font_weight(FontWeight(600.0)))
                .when(!active, |d| d.text_color(p.text).hover(|s| s.bg(Palette::alpha(p.text, 0.06))))
                .child(crate::i18n::tr(each.label()))
                .key_focus_keeping(p.primary)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.set_mode(each, window, cx)));
            modes = modes.child(pill);
        }
        let locked = crate::reading::centered();
        let zoom_bar = div().flex_none()
            .ui_row()
            .items_center()
            .gap(px(5.0))
            // GTK: the slider only from 1000 px wide, and no step buttons.
            // GTK's 140 px track and 6×32 handle. The component pads its
            // track 8 px a side, so its box is that much wider.
            .when(width >= 1000.0 * scale, |d| d.child(div().w(px(140.0)).mr(px(4.0)).child(div().w(px(156.0)).ml(px(-8.0)).child(
                gpui_material_components::Slider::new("zoom-slider", "Zoom", &self.zoom_slider)
                    .show_stop_indicators(false)
                    .track_style(gpui_material_components::SliderTrackStyle { thickness: Some(px(18.0)), outer_radius: Some(px(9.0)), ..Default::default() })
                    .single_thumb_style(gpui_material_components::SliderThumbStyle { size: Some(gpui::size(px(6.0), px(32.0))), pressed_width: Some(px(4.0)), ..Default::default() }),
            ))))
            .child(
                // GTK's editable percentage: type 40–300 and press Enter
                // (or leave the field); a double-click resets to 100 %.
                div()
                    .id("zoom-percent")
                    .named(gpui::Role::Group, crate::i18n::tr("Zoom percentage"))
                    .h(px(38.0))
                    // Keep the slider stationary when the percentage changes digits.
                    .w(crate::theme::ui(92.0))
                    .px(px(8.0))
                    .ui_row()
                    .items_center()
                    .relative()
                    .rounded(px(12.0))
                    .bg(p.secondary_container)
                    .text_color(p.on_secondary_container)
                    .hover(|s| s.opacity(0.9))
                    .tooltip(|_, cx| cx.new(|_| crate::tooltip::Tooltip(crate::i18n::tr("Zoom percentage").into())).into())
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        if event.click_count >= 2 {
                            this.zoom_reset(window, cx);
                        }
                    }))
                    .child(self.zoom_field.clone())
                    .child(crate::focus_ring::field(&self.zoom_field, 12.0, cx)),
            )
            .child(filled_circle(&p, true, crate::chrome::icon_button("fullscreen", "Fullscreen", crate::i18n::tr("Study fullscreen (F11)"), &p, |window: &mut Window, _: &mut App| window.toggle_fullscreen())))
            .when(width >= 900.0 * scale, |d| d.child(filled_circle(&p, locked, crate::chrome::icon_button(
                "center-lock", if locked { "Lock" } else { "LockOpen" },
                crate::i18n::tr(if locked { "Centre locked · click to allow horizontal movement" } else { "Lock document to centre" }),
                &p, crate::chrome::act(cx, move |this, window, cx| {
                    let _ = crate::theme::save("centerLock", serde_json::json!(!locked));
                    this.settings_changed(window, cx);
                }),
            ))));
        div()
            .ui_row()
            .items_center()
            .justify_between()
            .h(px(if stacked { 100.0 } else if dense { 54.0 } else { 68.0 })).flex_none()
            .when(stacked, |d| d.flex_col().py(px(6.0)))
            .px(px(12.0))
            .bg(crate::glass::chrome(Palette::alpha(p.surface_low, 1.0), p.dark))
            .border_b_1()
            .border_color(Palette::alpha(p.outline, 0.5))
            .child(modes)
            .child(zoom_bar)
            .into_any_element()
    }

    fn zoom_field_event(&mut self, _: &Entity<TextField>, event: &FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Submit { .. } => self.commit_zoom_field(window, cx),
            FieldEvent::Escape => {
                // Drop what was typed and give the keys back to the note
                // (the blur then commits the unchanged value: a no-op).
                let zoom = self.current().map(|view| view.read(cx).shown_zoom()).unwrap_or(1.0);
                let label = crate::zoom::label(zoom);
                self.zoom_field.update(cx, |field, cx| field.show_text(&label, cx));
                self.focus_note(window, cx);
                cx.notify();
            }
            _ => {}
        }
    }

    /// Apply a typed 40–300 % (GTK's `update`); anything else, or a value
    /// the zoom already shows, leaves the zoom alone. The field then shows
    /// the zoom as it is.
    fn commit_zoom_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.zoom_field.read(cx).text.clone();
        if let (Some(zoom), Some(view)) = (crate::zoom::parse_percent(&typed), self.current().cloned()) {
            // Leaving the field without typing must not round a pinched
            // 123.4 % to 123 %.
            let current = view.read(cx).shown_zoom();
            if crate::zoom::parse_percent(&crate::zoom::label(current)) != Some(zoom) {
                view.update(cx, |view, cx| view.slider_zoom(zoom, true, cx));
                self.zoom_slider.update(cx, |slider, cx| slider.set_value(zoom, window, cx));
            }
        }
        // Rewritten on the next frame from the zoom itself.
        self.zoom_field_shown = -1.0;
        cx.notify();
    }

    fn zoom_reset(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.glide_zoom(1.0, cx));
        }
        self.zoom_field_shown = -1.0;
        cx.notify();
    }

    /// One of GTK's round zoom steps up (`direction` > 0) or down.
    fn zoom(&mut self, direction: i32, _: &mut Window, cx: &mut Context<Self>) {
        // The slider and field follow the zoom on each frame.
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| view.glide_zoom(crate::zoom::step(view.zoom_target(), direction), cx));
        }
        cx.notify();
    }

    /// The zoom slider moved: the note follows.
    fn zoom_dragged(&mut self, _: &Entity<gpui_material_components::SliderState>, event: &gpui_material_components::SliderEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (gpui_material_components::SliderEvent::Change(value) | gpui_material_components::SliderEvent::Release(value)) = event;
        let zoom = match value {
            gpui_material_components::SliderValue::Single(zoom) => *zoom,
            gpui_material_components::SliderValue::Range(_, zoom) => *zoom,
        };
        if let Some(view) = self.current().cloned() {
            view.update(cx, |view, cx| {
                let commit = matches!(event, gpui_material_components::SliderEvent::Release(_));
                view.slider_zoom(crate::zoom::clamp(zoom), commit, cx);
            });
        }
        cx.notify();
    }

    fn set_sidebar(&mut self, open: bool) {
        if self.sidebar == open { return; }
        let now = std::time::Instant::now();
        let position = self.slide_position(now);
        self.sidebar = open;
        self.sidebar_slide = crate::theme::expressive().then_some((now, position));
    }

    fn slide_position(&mut self, now: std::time::Instant) -> f32 {
        let destination = if self.sidebar { 1.0 } else { 0.0 };
        let Some((start, from)) = self.sidebar_slide else { return destination };
        let progress = now.duration_since(start).as_secs_f32() * 1000.0 / motion::MEDIUM as f32;
        if progress >= 1.0 {
            self.sidebar_slide = None;
            return destination;
        }
        from + (destination - from) * motion::emphasized(progress)
    }

    fn sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let tab = self.sidebar_tab;
        let chip = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .h(px(42.0))
                .px(px(20.0))
                .ui_row()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .when(on, |d| d.bg(p.primary).text_color(p.on_primary))
                .when(!on, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container))
                .key_focus_keeping(p.primary)
                .named(gpui::Role::Tab, label)
                .aria_selected(on)
                .child(label)
        };
        let chips = div()
            .ui_row()
            .gap(px(6.0))
            .child(chip("chip-folder", crate::i18n::tr("Folder"), tab == SidebarTab::Folder).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.sidebar_tab = SidebarTab::Folder;
                cx.notify();
            })))
            .child(chip("chip-contents", crate::i18n::tr("Contents"), tab == SidebarTab::Contents).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.sidebar_tab = SidebarTab::Contents;
                cx.notify();
            })));
        let body = match tab {
            SidebarTab::Folder => self.folder_list(window, cx),
            SidebarTab::Contents => self.contents_list(window, cx),
        };
        let recent = self.recent_panel(cx);
        div()
            .relative()
            .w(self.pane_width())
            .when(crate::i18n::rtl(), |d| d.text_right())
            .h_full()
            .flex()
            .flex_col()
            .flex_none()
            .bg(p.surface)
            .when_some(p.artwork.sidebar.as_ref(), |d, layer| d.child(layer.backdrop(p.surface)))
            .ui_divider()
            .border_color(Palette::alpha(p.outline, 0.6))
            .px(px(12.0))
            .pt(px(18.0))
            .pb(px(12.0))
            .gap(px(12.0))
            .child(div().px(px(6.0)).text_size(crate::theme::ui(21.0)).font_weight(FontWeight(750.0)).text_color(p.text).child(crate::i18n::tr("Your files")))
            .child(chips)
            .child(div().flex_1().min_h(px(0.0)).child(body))
            .children(recent)
            .child(
                div()
                    .id("new-window")
                    .named(gpui::Role::Button, crate::i18n::tr("New window"))
                    .h(px(44.0))
                    .ui_row()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(p.secondary_container)
                    .text_color(p.on_secondary_container)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .child(crate::i18n::tr("New window"))
                    .key_focus(p.primary)
                    .on_click(|_, _, cx| cx.dispatch_action(&NewWindow)),
            )
            .child(self.resize_handle())
            .into_any_element()
    }

    fn find_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let status = self.current().map(|view| view.read(cx).find_status()).unwrap_or_default();
        let loose = self.current().is_some_and(|view| view.read(cx).find_loose());
        let options = self.find_options;
        // `.find-bar button.find-option`: 44 px circles on the page's
        // surface, the accent while on.
        let option = |id: &'static str, icon: &'static str, label: &'static str, on: bool| {
            let fill = if on { p.primary } else { p.surface };
            let hover = if on { p.primary } else { p.surface.blend(Palette::alpha(p.text, 0.1)) };
            let ink = if on { p.on_primary } else { p.text };
            div()
                .id(id)
                .named(gpui::Role::Button, label)
                .flex_none()
                .size(px(44.0))
                .ui_row()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .bg(fill)
                .hover(move |s| s.bg(hover))
                .child(crate::chrome::icon(icon, 20.0).text_color(ink))
                .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(label.into())).into())
                .key_focus(p.primary)
        };
        // The Replace pills (`.find-option.find-text`).
        let pill = |id: &'static str, label: &'static str| {
            let hover = p.surface.blend(Palette::alpha(p.text, 0.1));
            div()
                .id(id)
                .named(gpui::Role::Button, label)
                .flex_none()
                .h(px(44.0))
                .px(px(16.0))
                .ui_row()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .bg(p.surface)
                .hover(move |s| s.bg(hover))
                .child(label)
                .key_focus(p.primary)
        };
        let field_box = |child: Entity<TextField>| div().ui_row().items_center().flex_1().min_w(px(0.0)).h(px(44.0)).px(px(14.0)).rounded(px(14.0)).bg(p.surface).border_1().border_color(p.outline).relative().child(child);
        let tr = crate::i18n::tr;
        let mut bar = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(14.0))
            .rounded(px(24.0))
            .bg(p.surface_high)
            .border_1()
            .border_color(p.outline)
            .shadow(Palette::drop_shadow(6.0, 24.0, 0.34))
            .text_color(p.text)
            .text_size(crate::theme::ui(16.0))
            .child(
                div()
                    .ui_row()
                    .items_center()
                    .gap(px(7.0))
                    .child(field_box(self.find.clone()).child(crate::focus_ring::entry(&self.find, 14.0, cx)))
                    .child(find_status_chip(status, loose, &p))
                    .child(option("find-prev", "FindPrevious", tr("Previous match (Shift+Enter)"), false).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if !this.flush_find(cx) {
                            if let Some(view) = this.current().cloned() {
                                view.update(cx, |view, cx| view.find_step(false, cx));
                            }
                        }
                    })))
                    .child(option("find-next", "FindNext", tr("Next match (Enter)"), false).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if !this.flush_find(cx) {
                            if let Some(view) = this.current().cloned() {
                                view.update(cx, |view, cx| view.find_step(true, cx));
                            }
                        }
                    })))
                    .child(option("case", "MatchCase", tr("Match case"), options.case).aria_toggled(gpui::Toggled::from(options.case)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_option(0, cx))))
                    // Whole word and regular expression show only while on
                    // (Alt+W, Alt+R), as GTK's.
                    .when(options.word, |d| d.child(option("word", "WholeWord", tr("Match whole word"), true).aria_toggled(gpui::Toggled::from(true)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_option(1, cx)))))
                    .when(options.regex, |d| d.child(option("regex", "Regex", tr("Regular expression"), true).aria_toggled(gpui::Toggled::from(true)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_option(2, cx)))))
                    .child(option("find-replace", "FindReplace", tr("Find and replace"), self.replace_open).aria_toggled(gpui::Toggled::from(self.replace_open)).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.replace_open = !this.replace_open;
                        if this.replace_open {
                            this.markdown_for_replace(window, cx);
                        }
                        cx.notify();
                    })))
                    .child(option("find-close", "X", tr("Close search (Esc)"), false).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_find(window, cx)))),
            );
        // Replace edits the Markdown: its row shows only where the Markdown
        // is (Source, Split), as GTK's.
        let markdown = self.current().is_some_and(|view| view.read(cx).shows_markdown());
        if self.replace_open && markdown {
            bar = bar.child(
                div()
                    .ui_row()
                    .items_center()
                    .gap(px(7.0))
                    .child(field_box(self.replace.clone()).child(crate::focus_ring::entry(&self.replace, 14.0, cx)))
                    .child(pill("replace-one", tr("Replace")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let with = this.replace.read(cx).text.clone();
                        this.flush_find(cx);
                        if let Some(view) = this.current().cloned() {
                            view.update(cx, |view, cx| view.replace(&with, false, cx));
                        }
                    })))
                    .child(pill("replace-all", tr("Replace all")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let with = this.replace.read(cx).text.clone();
                        this.flush_find(cx);
                        if let Some(view) = this.current().cloned() {
                            view.update(cx, |view, cx| view.replace(&with, true, cx));
                        }
                    }))),
            );
        }
        // GTK shows the card at once: no entrance.
        bar.into_any_element()
    }
}

/// GTK's tonal `icon-button` in the mode bar: a filled, outlined circle
/// behind the button while `filled`.
fn filled_circle(p: &Palette, filled: bool, button: impl IntoElement) -> gpui::Div {
    div()
        .flex_none()
        .size(px(44.0))
        .relative()
        .rounded_full()
        .when(filled, |d| d.bg(p.surface_high))
        .child(button)
        .when(filled, |d| d.child(div().absolute().inset_0().rounded_full().border_1().border_color(p.outline)))
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

pub fn is_dark(appearance: WindowAppearance) -> bool {
    // GTK's `system_dark`: Caelestia's palette mode first, then the
    // desktop's preference (GNOME's colour-scheme reaches GPUI through the
    // appearance portal), then GTK's own settings.
    #[cfg(target_os = "linux")]
    if let Some(dark) = crate::theme::caelestia_dark() { return dark; }
    #[cfg(target_os = "linux")]
    if crate::theme::desktop_dark() { return true; }
    matches!(appearance, WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

/// Stops a command before any handler sees it (the capture phase).
fn stop<A: gpui::Action>(_: &A, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// While a modal layer is up, GTK guards the tab, mode, study and window
/// commands with `!chrome::modal_open`, refuses the switcher and folder
/// search over another layer, and the insensitive page takes no note keys.
/// Here they all stop at the window root. Still allowed: Quit, New window
/// and Save (GTK leaves them unguarded), Esc (it closes the layer) and the
/// zoom keys (left to the zoom shortcuts' own handling). Divergence: GTK
/// lets New note, Reopen tab, Save as and Export through to the window
/// behind; they stop here, as nothing should change behind a dialog.
fn block_while_modal(root: gpui::Div) -> gpui::Div {
    root.capture_action(stop::<NewNote>)
        .capture_action(stop::<Open>)
        .capture_action(stop::<OpenFolder>)
        .capture_action(stop::<SaveAs>)
        .capture_action(stop::<Find>)
        .capture_action(stop::<Replace>)
        .capture_action(stop::<FindNext>)
        .capture_action(stop::<FindPrevious>)
        .capture_action(stop::<FindWord>)
        .capture_action(stop::<FindRegex>)
        .capture_action(stop::<QuickSwitcher>)
        .capture_action(stop::<SearchFolder>)
        .capture_action(stop::<CloseTab>)
        .capture_action(stop::<NextTab>)
        .capture_action(stop::<PreviousTab>)
        .capture_action(stop::<MoveTabLeft>)
        .capture_action(stop::<MoveTabRight>)
        .capture_action(stop::<ReopenTab>)
        .capture_action(stop::<Tab1>)
        .capture_action(stop::<Tab2>)
        .capture_action(stop::<Tab3>)
        .capture_action(stop::<Tab4>)
        .capture_action(stop::<Tab5>)
        .capture_action(stop::<Tab6>)
        .capture_action(stop::<Tab7>)
        .capture_action(stop::<Tab8>)
        .capture_action(stop::<Tab9>)
        .capture_action(stop::<CloseWindow>)
        .capture_action(stop::<Settings>)
        .capture_action(stop::<Fullscreen>)
        .capture_action(stop::<TypewriterScroll>)
        .capture_action(stop::<ModeLive>)
        .capture_action(stop::<ModeSource>)
        .capture_action(stop::<ModeRead>)
        .capture_action(stop::<ModeSplit>)
        .capture_action(stop::<ToggleSidebar>)
        .capture_action(stop::<ExportPdf>)
        .capture_action(stop::<About>)
        .capture_action(stop::<ReviewRepairs>)
        .capture_action(stop::<DetachTab>)
        .capture_action(stop::<InsertMedia>)
        .capture_action(stop::<ShareNote>)
        .capture_action(stop::<ToggleTheme>)
        .capture_action(stop::<Undo>)
        .capture_action(stop::<Redo>)
}

/// A 46 px round icon button with Material's hover and press state layers.
impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The study bar's height and slide (GTK: 56 px, a 220 ms slide down),
/// and how near the top edge the pointer brings it in.
const STUDY_BAR: f32 = 56.0;
const FIND_GAP: f32 = 12.0;

/// The find card's natural width, as GTK's: a 40-character entry, the
/// status and its round buttons (`toggles`: whole word and regex, shown
/// only while on) 7 px apart, inside 14 px padding and a 1 px border.
fn find_bar_width(toggles: usize) -> f32 {
    const ENTRY: f32 = 390.0;
    const STATUS: f32 = 70.0;
    let buttons = (5 + toggles) as f32;
    2.0 * (14.0 + 1.0) + ENTRY + 7.0 + STATUS + buttons * (7.0 + 44.0)
}

/// The Find bar's top edge, below the study bar's visible part when the
/// window is in study full screen (`study` is how far the bar has slid in).
fn find_top(study: Option<f32>) -> f32 {
    FIND_GAP + STUDY_BAR * study.unwrap_or(0.0).clamp(0.0, 1.0)
}
const STUDY_SLIDE_MS: f32 = 220.0;

/// The find bar's height: 14 px padding and a 1 px border around a row of
/// 44 px controls, and the replace row 8 px under it when shown.
fn find_bar_height(replace_row: bool) -> f32 {
    let rows = if replace_row { 44.0 + 8.0 + 44.0 } else { 44.0 };
    rows + 2.0 * 14.0 + 2.0
}

/// The note's top inset while the find bar is open: the bar's top, its
/// height and GTK's 8 px gap (`find::reserve_inset`).
fn find_inset(find_y: f32, replace_row: bool) -> f32 {
    const GAP: f32 = 8.0;
    find_y + find_bar_height(replace_row) + GAP
}
const STUDY_EDGE: f32 = 56.0;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Accessibility › Interface text size: unsized chrome text grows too.
        window.set_rem_size(crate::theme::ui(16.0));
        if std::mem::take(&mut self.pending_settings) {
            self.settings_changed(window, cx);
        }
        self.follow_study(window, cx);
        self.follow_modal(window, cx);
        self.restore_place(cx);
        self.follow_location(cx);
        self.follow_repairable(cx);
        let modal = self.modal_open();
        let p = self.palette.clone();
        self.toast_paint.set([p.surface_high, p.outline, p.text]);
        if let Some(view) = self.current() {
            let title = view.read(cx).title_ref();
            if self.window_title != title {
                window.set_window_title(&format!("{title} — Reze"));
                self.window_title = title.into_owned();
            }
        }
        // The zoom slider shows this tab's zoom, the one the window's tabs share.
        if let Some(view) = self.current().cloned() {
            let id = window.window_handle().window_id();
            view.update(cx, |view, _| view.follow_zoom(id));
        }
        if let Some(zoom) = self.current().map(|view| view.read(cx).shown_zoom()) {
            let shown = match self.zoom_slider.read(cx).value() {
                gpui_material_components::SliderValue::Single(value) => value,
                gpui_material_components::SliderValue::Range(_, value) => value,
            };
            if (shown - zoom).abs() > 0.001 {
                self.zoom_slider.update(cx, |slider, cx| slider.set_value(zoom, window, cx));
            }
            // And the percentage field, whenever the zoom changed (GTK's
            // value-changed handler sets the entry's text).
            if (self.zoom_field_shown - zoom).abs() > 0.0005 {
                self.zoom_field_shown = zoom;
                let label = crate::zoom::label(zoom);
                self.zoom_field.update(cx, |field, cx| field.show_text(&label, cx));
            }
        }
        // Move an overlay, never reflow a long document on every animation frame.
        let slide = self.slide_position(std::time::Instant::now());
        if self.sidebar_slide.is_some() { window.request_animation_frame(); }
        let study = self.study;
        let header = (!study).then(|| self.header(slide, window, cx));
        let tabs = (!study).then(|| self.tab_strip(window, cx));
        let modes = (!study).then(|| self.mode_bar(window.viewport_size().width.into(), crate::chrome::dense(window.viewport_size().height.into()), cx));
        let study_bar = study.then(|| self.study_bar(window, cx));
        // In study full screen the sidebar only ever overlays the page.
        let docked = !study && self.sidebar && window.viewport_size().width >= px(800.0);
        let sidebar = (slide > 0.0).then(|| {
            let offset = self.pane_width() * (slide - 1.0);
            div().id("sidebar-drawer").occlude().absolute().top_0().bottom_0()
                .when(crate::i18n::rtl(), |d| d.right(offset))
                .when(!crate::i18n::rtl(), |d| d.left(offset))
                .w(self.pane_width()).child(self.sidebar(window, cx))
        });
        let note = self.current().cloned();
        // Strong focus rings: the note, when the keyboard is in use (GTK's
        // `*:focus:focus-visible`), hugging the inside of its area.
        let note_ring = note.as_ref().map(|view| {
            crate::focus_ring::ring(view.read(cx).focus_handle(cx), crate::focus_ring::When::Keyboard, p.primary, 0.0, 0.0)
        });
        let find = self.find_open.then(|| self.find_bar(cx));
        // The study bar slides in over the page: the Find bar moves down
        // with it, frame by frame, and back up as it leaves (GTK's
        // `clear_of_study`).
        let find_y = find_top(study.then(|| self.study_position(std::time::Instant::now())));
        // The bar floats over the note, which stays where it is; the note is
        // told how much it covers so a match is not left underneath.
        let covered = if self.find_open {
            let replace_row = self.replace_open && self.current().is_some_and(|view| view.read(cx).shows_markdown());
            find_inset(find_y, replace_row)
        } else {
            0.0
        };
        if let Some(view) = self.current() {
            view.update(cx, |view, _| view.find_cover = covered);
        }
        let settings = self.settings_open.then(|| crate::settings_panel::render(self, window, cx));
        let switcher = self.switcher.as_ref().map(|(view, _)| view.clone());
        let folder_search = self.folder_search.as_ref().map(|(view, _)| view.clone());
        let viewer = self.viewer.as_ref().map(|(view, _)| view.clone());
        let presenter = self.presenter.as_ref().map(|(view, ..)| {
            div()
                .absolute()
                .inset_0()
                .bg(p.surface)
                .child(view.clone())
        });
        let repair = self.repair.as_ref().map(|(view, _)| view.clone());
        let export = self.export.as_ref().map(|(view, _)| view.clone());
        let pdf_review = self.pdf_review_prompt(cx);
        let export_error = self.export_error.as_ref().map(|(title, reason)| {
            self.choice_modal("export-error", title.clone(), reason.clone(),
                ["", crate::i18n::tr("Copy"), crate::i18n::tr("Close")], cx,
                |this, choice, _, cx| {
                    if let Some((_, reason)) = this.export_error.take() {
                        if choice == 1 { cx.write_to_clipboard(gpui::ClipboardItem::new_string(reason)); }
                    }
                    cx.notify();
                })
        });
        let close_prompt = self.close_prompt_modal(cx);
        let popup = self.popup_layer(cx);
        div()
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_drag_move::<resize::ResizeEdge>(cx.listener(Self::resize_dragged))
            .on_drag_move::<tab_drag::DraggedTab>(cx.listener(Self::tab_dragged))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                this.resize_done();
                this.tab_released(event.position, window, cx);
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                this.resize_done();
                this.tab_released(event.position, window, cx);
            }))
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| this.drop_paths(paths.paths(), window, cx)))
            .when(modal, block_while_modal)
            .size_full()
            .flex()
            .flex_col()
            // The bars are glass on Windows: only the page row has a ground.
            .when(!cfg!(windows), |d| d.bg(Palette::window_paper(p.surface)))
            .text_color(p.text)
            .font_family(crate::fonts::SANS)
            .text_size(crate::theme::ui(16.0))
            .on_action(cx.listener(|this, _: &NewNote, window, cx| this.new_note(window, cx)))
            .on_action(cx.listener(|this, _: &Open, window, cx| this.open_dialog(window, cx)))
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| this.open_folder_dialog(window, cx)))
            .on_action(cx.listener(|this, _: &Save, window, cx| this.save(window, cx)))
            .on_action(cx.listener(|this, _: &SaveAs, window, cx| this.save_as(window, cx)))
            .on_action(cx.listener(|this, _: &Find, window, cx| this.open_find(false, window, cx)))
            .on_action(cx.listener(|this, _: &Replace, window, cx| this.open_find(true, window, cx)))
            .on_action(cx.listener(|this, _: &FindWord, _, cx| this.toggle_option(1, cx)))
            .on_action(cx.listener(|this, _: &FindRegex, _, cx| this.toggle_option(2, cx)))
            .on_action(cx.listener(|this, _: &FindNext, _, cx| {
                if !this.flush_find(cx) {
                    if let Some(view) = this.current().cloned() {
                        view.update(cx, |view, cx| view.find_step(true, cx));
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &FindPrevious, _, cx| {
                if !this.flush_find(cx) {
                    if let Some(view) = this.current().cloned() {
                        view.update(cx, |view, cx| view.find_step(false, cx));
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if cx.has_active_drag() && this.dragging.take().is_some() {
                    // GTK: Escape keeps the tab where it was.
                    this.end_drag_hints(cx);
                    cx.stop_active_drag(window);
                } else if this.current().cloned().is_some_and(|view| view.update(cx, |view, cx| view.close_menu(cx))) {
                } else if this.close_popup(window, cx) {
                } else if this.close_prompt.is_some() {
                    this.finish_close_prompt(unsaved::ESCAPE, window, cx);
                } else if this.export_error.take().is_some() {
                    cx.notify();
                } else if this.pdf_review.is_some() {
                    this.finish_pdf_review(0, window, cx);
                } else if this.picture_load.take().is_some() || this.viewer.take().is_some() {
                    this.focus_note(window, cx);
                    cx.notify();
                } else if this.close_presenter(window, cx) {
                    return;
                } else if this.export.take().is_some() || this.repair.take().is_some()
                    || this.switcher.take().is_some() || this.folder_search.take().is_some()
                {
                    this.focus_note(window, cx);
                    cx.notify();
                } else if this.settings_open {
                    this.close_settings(cx);
                } else if this.sidebar && window.viewport_size().width < px(800.0) {
                    this.set_sidebar(false);
                    cx.notify();
                } else if this.find_open {
                    this.close_find(window, cx);
                } else if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                let index = this.active;
                this.close_tab(index, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                let next = (this.active + 1) % this.tabs.len().max(1);
                this.activate(next, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                let count = this.tabs.len().max(1);
                let previous = (this.active + count - 1) % count;
                this.activate(previous, window, cx)
            }))
            .on_action(cx.listener(|this, _: &MoveTabLeft, _, cx| {
                if this.active > 0 {
                    this.tabs.swap(this.active, this.active - 1);
                    this.active -= 1;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &MoveTabRight, _, cx| {
                if this.active + 1 < this.tabs.len() {
                    this.tabs.swap(this.active, this.active + 1);
                    this.active += 1;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ReopenTab, window, cx| {
                if let Some(path) = crate::closed_tabs::take() {
                    this.open_path(&path, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Tab1, window, cx| this.activate(0, window, cx)))
            .on_action(cx.listener(|this, _: &Tab2, window, cx| this.activate(1, window, cx)))
            .on_action(cx.listener(|this, _: &Tab3, window, cx| this.activate(2, window, cx)))
            .on_action(cx.listener(|this, _: &Tab4, window, cx| this.activate(3, window, cx)))
            .on_action(cx.listener(|this, _: &Tab5, window, cx| this.activate(4, window, cx)))
            .on_action(cx.listener(|this, _: &Tab6, window, cx| this.activate(5, window, cx)))
            .on_action(cx.listener(|this, _: &Tab7, window, cx| this.activate(6, window, cx)))
            .on_action(cx.listener(|this, _: &Tab8, window, cx| this.activate(7, window, cx)))
            .on_action(cx.listener(|this, _: &Tab9, window, cx| {
                let last = this.tabs.len().saturating_sub(1);
                this.activate(last, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ModeLive, window, cx| this.set_mode(Mode::Live, window, cx)))
            .on_action(cx.listener(|this, _: &ModeSource, window, cx| this.set_mode(Mode::Source, window, cx)))
            .on_action(cx.listener(|this, _: &ModeRead, window, cx| this.set_mode(Mode::Read, window, cx)))
            .on_action(cx.listener(|this, _: &ModeSplit, window, cx| this.set_mode(Mode::Split, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.set_sidebar(!this.sidebar);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ExportPdf, window, cx| this.export_pdf(window, cx)))
            .on_action(cx.listener(|this, _: &Settings, _, cx| {
                this.settings_open = true;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &QuickSwitcher, window, cx| this.open_switcher(window, cx)))
            .on_action(cx.listener(|this, _: &SearchFolder, window, cx| this.open_folder_search(window, cx)))
            .on_action(cx.listener(|this, _: &ReviewRepairs, window, cx| this.open_repairs(window, cx)))
            .on_action(cx.listener(|this, _: &DetachTab, window, cx| {
                if let Some(view) = this.current().cloned() {
                    this.detach_tab(view, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &InsertMedia, window, cx| this.insert_media(window, cx)))
            .on_action(cx.listener(|this, _: &ShareNote, window, cx| this.open_export(true, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| this.toggle_theme(window, cx)))
            .on_action(cx.listener(|this, _: &TypewriterScroll, window, cx| {
                let on = !crate::settings::typewriter();
                crate::settings::set_typewriter(on);
                this.notify_text(crate::i18n::tr(if on { "Typewriter scrolling on" } else { "Typewriter scrolling off" }), window, cx);
            }))
            .on_action(cx.listener(|this, _: &About, _, cx| {
                this.settings_page = crate::settings_panel::ABOUT;
                this.settings_open = true;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Fullscreen, window, _| {
                if !this.modal_open() {
                    window.toggle_fullscreen();
                }
            }))
            // Zoom answers wherever focus is (sidebar, find bar, tabs, the
            // zoom field), as GTK binds it at window level (`Zoom::bind`).
            // A focused note handles these itself first.
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| this.zoom(1, window, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| this.zoom(-1, window, cx)))
            .on_action(cx.listener(|this, _: &ZoomReset, window, cx| this.zoom_reset(window, cx)))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close_window(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                let now = crate::theme::scheme(&crate::theme::load(), is_dark(window.appearance()));
                if let Err(error) = crate::theme::save("scheme", serde_json::json!(toggled_scheme(now))) {
                    this.notify_text(error.to_string(), window, cx);
                }
                this.settings_changed(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Copy, window, cx| {
                let Some(view) = this.current().cloned().filter(|_| !this.modal_open()) else { return };
                if view.update(cx, |view, cx| view.copy_selected(window, cx)) {
                    let toast = this.snackbar(crate::i18n::tr("Copied")).timeout(Some(crate::toast::BRIEF));
                    this.show_toast(toast, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| this.move_focus(true, window, cx)))
            .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| this.move_focus(false, window, cx)))
            .children(header)
            .children(tabs)
            .children(modes)
            .child(
                div()
                    .ui_row()
                    .flex_1()
                    .min_h(px(0.0))
                    .relative()
                    .overflow_hidden()
                    .when(cfg!(windows), |d| d.bg(Palette::window_paper(p.surface)))
                    .when(docked, |d| d.child(div().w(self.pane_width()).flex_none()))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w(px(0.0))
                            .h_full()
                            .child(div().absolute().left_0().right_0().bottom_0().top_0().children(note).children(note_ring))
                            // `occlude`: a click in the bar (e.g. into "Replace with") must not
                            // also reach the note under it and move its caret.
                            // Centred over the note, 24 px clear of its sides.
                            .children(find.map(|bar| {
                                let options = self.find_options;
                                let width = find_bar_width(usize::from(options.word) + usize::from(options.regex));
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(find_y))
                                    .px(px(24.0))
                                    .flex()
                                    .justify_center()
                                    .child(div().id("find-bar").occlude().w(px(width)).max_w_full().min_w(px(0.0)).child(bar))
                            })),
                    )
                    // Intercept outside taps only while the drawer overlays
                    // the note. Docked sidebars leave the editor interactive.
                    .when(self.sidebar && !docked, |d| d.child(
                        div().id("drawer-dismiss").absolute().inset_0().occlude()
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.set_sidebar(false);
                                cx.stop_propagation();
                                cx.notify();
                            })),
                    ))
                    .children(sidebar),
            )
            .children(study_bar)
            // The presenter under the modal layers: Settings or the viewer
            // opened while presenting show over the deck.
            .children(presenter)
            .children(modal.then(|| {
                div()
                    .track_focus(&self.modal_focus)
                    // A click on a layer's bare surface leaves focus where it
                    // is (the switcher's field keeps typing), as in GTK.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    // A recording shortcut row lets go when the pointer
                    // goes elsewhere (GTK's focus-leave).
                    .capture_any_mouse_down(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                        if this.recording.take().is_some() {
                            cx.notify();
                        }
                    }))
                    .absolute()
                    .inset_0()
                    .children(settings)
                    .children(switcher)
                    .children(folder_search)
                    .children(repair)
                    .children(export)
                    .children(viewer)
                    .children(pdf_review)
                    .children(export_error)
                    .children(close_prompt)
            }))
            .children(popup)
            // GTK's toasts: centred, 30 px off the bottom edge.
            .child(
                div().absolute().left_0().right_0().bottom(px(30.0)).flex().justify_center()
                    .child(div().w(px(672.0)).max_w_full().child(self.snackbars.clone())),
            )
    }
}

impl Workspace {
    /// GTK's `chrome::modal_open`: a modal layer is over the page (Settings,
    /// Export, LaTeX repairs, a prompt, the quick switcher, folder search or
    /// the viewer). The presenter is not one: GTK shows it in its own window.
    fn modal_open(&self) -> bool {
        self.settings_open
            || self.export_error.is_some()
            || self.export.is_some()
            || self.repair.is_some()
            || self.pdf_review.is_some()
            || self.close_prompt.is_some()
            || self.switcher.is_some()
            || self.folder_search.is_some()
            || self.viewer.is_some()
    }

    /// Whether the keyboard is on the page under the modal layers: a note,
    /// the Find bar or the sidebar filter.
    fn page_focused(&self, window: &Window, cx: &App) -> bool {
        let notes = self.tabs.iter().chain(self.presenter.as_ref().map(|(view, ..)| view));
        let mut handles: Vec<FocusHandle> = notes.map(|view| view.read(cx).focus_handle(cx)).collect();
        handles.extend([&self.find, &self.replace, &self.filter].into_iter().map(|field| field.read(cx).focus_handle(cx)));
        handles.iter().any(|handle| handle.contains_focused(window, cx))
    }

    /// GTK's `chrome::dialog` makes the page behind a modal layer
    /// insensitive, so typing and the note's keys can't reach it: while a
    /// layer is up the keyboard leaves the page for the layer, and when the
    /// last layer closes, what held focus before it opened gets it back
    /// (GTK's `prior_focus`), unless closing already put focus somewhere
    /// (a note the switcher opened). Deferred: focus moves outside render.
    fn follow_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.modal_open();
        if !open {
            self.last_focus = window.focused(cx);
        }
        if open && self.page_focused(window, cx) {
            cx.defer_in(window, |this, window, cx| {
                if this.modal_open() {
                    window.focus(&this.modal_focus, cx);
                }
            });
        }
        if open == self.modal_shown {
            return;
        }
        self.modal_shown = open;
        if open {
            self.prior_focus = self.last_focus.take();
            return;
        }
        let prior = self.prior_focus.take();
        cx.defer_in(window, move |this, window, cx| {
            if this.modal_open() || this.page_focused(window, cx) {
                return;
            }
            match prior {
                Some(prior) if this.restorable(&prior, cx) => window.focus(&prior, cx),
                _ => this.focus_note(window, cx),
            }
        });
    }

    /// Whether `handle` is on screen to take focus back: the current note,
    /// or the Find, Replace or filter field while shown.
    fn restorable(&self, handle: &FocusHandle, cx: &App) -> bool {
        let shown = [
            (self.current().map(|view| view.read(cx).focus_handle(cx)), true),
            (Some(self.find.read(cx).focus_handle(cx)), self.find_open),
            (Some(self.replace.read(cx).focus_handle(cx)), self.find_open && self.replace_open),
            (Some(self.filter.read(cx).focus_handle(cx)), self.sidebar && self.sidebar_tab == SidebarTab::Folder),
        ];
        shown.into_iter().any(|(each, visible)| visible && each.as_ref() == Some(handle))
    }

    /// Tab and Shift+Tab: the next focus stop in layout order; while a modal
    /// layer is up, only stops inside it (GTK's insensitive page).
    fn move_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut first: Option<FocusHandle> = None;
        for _ in 0..512 {
            if forward {
                window.focus_next(cx);
            } else {
                window.focus_prev(cx);
            }
            if !self.modal_open() || self.modal_focus.contains_focused(window, cx) {
                return;
            }
            let now = window.focused(cx);
            if now.is_none() || now == first {
                break;
            }
            if first.is_none() {
                first = now;
            }
        }
        window.focus(&self.modal_focus, cx);
    }

    /// Study full screen follows the window, however it went full screen
    /// (F11, the header button, the system's own control): GTK's set_study.
    fn follow_study(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leaving_presenter &= window.is_fullscreen();
        let study = window.is_fullscreen() && self.presenter.is_none() && !self.leaving_presenter;
        if study == self.study {
            return;
        }
        self.study = study;
        self.refresh_palette(window, cx);
        self.study_shown = false;
        self.study_slide = None;
        self.study_hover = false;
        self.study_hide = None;
        if study {
            self.study_sidebar = self.sidebar;
            self.sidebar = false;
            self.sidebar_slide = None;
        } else {
            self.sidebar = self.study_sidebar;
            self.sidebar_slide = None;
        }
        // The header (or study bar) button that was pressed is gone now, and
        // keys sent to a vanished focus miss the window's Escape.
        if !self.modal_open() && self.popup.is_none() {
            let finding = self.find_open
                && [&self.find, &self.replace].into_iter().any(|field| field.read(cx).focus_handle(cx).contains_focused(window, cx));
            if !finding {
                if self.current().is_some() {
                    self.focus_note(window, cx);
                } else {
                    window.focus(&self.focus, cx);
                }
            }
        }
    }

    fn study_position(&mut self, now: std::time::Instant) -> f32 {
        let destination = if self.study_shown { 1.0 } else { 0.0 };
        let Some((start, from)) = self.study_slide else { return destination };
        let progress = now.duration_since(start).as_secs_f32() * 1000.0 / STUDY_SLIDE_MS;
        if progress >= 1.0 {
            self.study_slide = None;
            return destination;
        }
        from + (destination - from) * motion::emphasized(progress)
    }

    fn reveal_study(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.study_shown == shown {
            return;
        }
        let now = std::time::Instant::now();
        let position = self.study_position(now);
        self.study_shown = shown;
        self.study_slide = crate::theme::expressive().then_some((now, position));
        cx.notify();
    }

    /// The pointer moved: near the top edge the bar slides in, and it slides
    /// away 2.2 s after the pointer last moved, unless it rests on the bar.
    /// Event driven, so nothing runs while the reader is still.
    fn study_moved(&mut self, y: gpui::Pixels, window: &mut Window, cx: &mut Context<Self>) {
        if !self.study || self.settings_open {
            return;
        }
        if y < px(STUDY_EDGE) {
            self.reveal_study(true, cx);
        }
        if !self.study_shown {
            return;
        }
        self.study_hide = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(2200)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.study_hide = None;
                // Resting on the bar, or on one of its controls with the
                // keyboard (GTK's `focus_child`), keeps it.
                let control = this.study_focus.contains_focused(window, cx) && !this.study_focus.is_focused(window);
                if !this.study_hover && !control {
                    this.reveal_study(false, cx);
                }
            });
        }));
    }

    fn study_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let shown = self.study_position(std::time::Instant::now());
        if self.study_slide.is_some() {
            window.request_animation_frame();
        }
        let weak = cx.entity().downgrade();
        // Watch the pointer everywhere, even over the page, which takes its
        // own mouse events: a listener, not a hitbox.
        let watcher = gpui::canvas(|_, _, _| {}, move |_, _, window, _| {
            let weak = weak.clone();
            window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                if phase == gpui::DispatchPhase::Capture {
                    let _ = weak.update(cx, |this, cx| this.study_moved(event.position.y, window, cx));
                }
            });
        })
        .absolute()
        .size_0();
        let title = self.current().map(|view| view.read(cx).title_ref().into_owned()).unwrap_or_default();
        let locked = crate::reading::centered();
        let bar = (shown > 0.0).then(|| {
            div()
                .id("study-bar")
                .track_focus(&self.study_focus)
                .role(gpui::Role::Toolbar)
                .occlude()
                .absolute()
                .left_0()
                .right_0()
                .top(px(-STUDY_BAR * (1.0 - shown)))
                .h(px(STUDY_BAR))
                .px(px(12.0))
                .ui_row()
                .items_center()
                .gap(px(8.0))
                .bg(p.surface)
                .border_b_1()
                .border_color(Palette::alpha(p.outline, 0.55))
                .on_hover(cx.listener(|this, hovered: &bool, _, _| this.study_hover = *hovered))
                .child(crate::chrome::icon_button("study-contents", "Contents", crate::i18n::tr("Table of contents"), &p, crate::chrome::act(cx, |this: &mut Self, _, cx| {
                    let open = !(this.sidebar && this.sidebar_tab == SidebarTab::Contents);
                    this.sidebar_tab = SidebarTab::Contents;
                    this.set_sidebar(open);
                    cx.notify();
                })))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .mx(px(6.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(crate::theme::ui(15.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text)
                        .child(title),
                )
                .child(crate::chrome::icon_button("study-save", "FloppyDisk", crate::i18n::tr("Save note"), &p, crate::chrome::act(cx, |this: &mut Self, window, cx| this.save(window, cx))))
                .child(crate::chrome::icon_button("study-export", "Export", crate::i18n::tr("Export note"), &p, crate::chrome::act(cx, |this: &mut Self, window, cx| this.open_export(false, window, cx))))
                .child(crate::chrome::icon_button("study-exit", "FullscreenExit", crate::i18n::tr("Exit fullscreen (Esc · F11)"), &p, |window: &mut Window, _: &mut App| window.toggle_fullscreen()))
                .child(crate::chrome::icon_button(
                    "study-lock", if locked { "Lock" } else { "LockOpen" },
                    crate::i18n::tr(if locked { "Centre locked · click to allow horizontal movement" } else { "Lock document to centre" }),
                    &p, crate::chrome::act(cx, move |this: &mut Self, window, cx| {
                        let _ = crate::theme::save("centerLock", serde_json::json!(!locked));
                        this.settings_changed(window, cx);
                    }),
                ))
        });
        div().absolute().top_0().left_0().right_0().child(watcher).children(bar).into_any_element()
    }

    /// A short message at the bottom of the window (GTK's notify_text).
    pub fn notify_text(&mut self, message: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let toast = self.snackbar(message);
        self.show_toast(toast, window, cx);
    }

    fn snackbar(&self, message: impl Into<SharedString>) -> gpui_material_components::Snackbar {
        crate::toast::snackbar(&self.palette, message)
    }

    /// The newest message takes the place of the last, as GTK's sit atop.
    fn show_toast(&mut self, toast: gpui_material_components::Snackbar, window: &mut Window, cx: &mut Context<Self>) {
        self.snackbars.update(cx, |host, cx| {
            host.replace(toast, window, cx);
        });
    }

    /// A message that offers to open a file ("Open copy").
    fn notify_with_file(&mut self, message: String, file: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = file else { return self.notify_text(message, window, cx) };
        let weak = cx.entity().downgrade();
        let snackbar = self.snackbar(message)
            .action(crate::i18n::tr("Open copy"), move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.open_path(&file, window, cx));
            })
            .timeout(Some(std::time::Duration::from_secs(12)))
            .show_dismiss(false);
        self.show_toast(snackbar, window, cx);
    }

    /// GTK's `watch_button`: once typing pauses for 0.9 s, look off the UI
    /// thread for something to repair. A newer edit replaces the pending look.
    fn follow_repairable(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.current().cloned() else { return };
        let seen = (view.entity_id(), view.read(cx).revision());
        if self.repair_seen == Some(seen) {
            return;
        }
        self.repair_seen = Some(seen);
        let view = view.downgrade();
        self.repair_check = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(900)).await;
            let Ok(text) = view.update(cx, |view, _| view.text.clone()) else { return };
            let found = cx.background_executor().spawn(async move { crate::repair_panel::fixable(&text) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.repairable != found {
                    this.repairable = found;
                    cx.notify();
                }
            });
        }));
    }

    fn open_repairs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.repair.is_some() {
            return;
        }
        let Some(view) = self.current().cloned() else { return };
        let text = view.read(cx).text.clone();
        let repairs = smd_document::repair::suggest_repairs(&text);
        if repairs.is_empty() {
            self.notify_text(crate::i18n::tr(crate::repair_panel::NOTHING_TO_FIX), window, cx);
            return;
        }
        let palette = self.palette.clone();
        let panel = cx.new(|_| crate::repair_panel::RepairPanel::new(text, repairs, palette));
        let subscription = cx.subscribe_in(&panel, window, move |this, panel, event: &crate::repair_panel::RepairEvent, window, cx| {
            if let crate::repair_panel::RepairEvent::Apply = event {
                let applied = panel.update(cx, |panel, cx| {
                    let (text, selected) = (panel.text.clone(), panel.selected().into_iter().cloned().collect::<Vec<_>>());
                    let selected: Vec<&smd_document::repair::Repair> = selected.iter().collect();
                    view.update(cx, |view, cx| view.apply_repairs(&text, &selected, cx))
                });
                let message = match applied {
                    None => crate::i18n::tr("The note changed. Open the review again to see current repairs.").to_owned(),
                    Some(1) => crate::i18n::tr("Applied 1 repair.").to_owned(),
                    Some(count) => crate::i18n::trf("Applied {count} repairs.", &[("count", &count.to_string())]),
                };
                this.notify_text(message, window, cx);
            }
            this.repair = None;
            this.focus_note(window, cx);
            cx.notify();
        });
        self.repair = Some((panel, subscription));
        cx.notify();
    }

    /// The More button, noting where it is for the menu under it.
    fn more_button(&self, p: &Palette, layout: HeaderLayout, cx: &mut Context<Self>) -> impl IntoElement {
        let slot = self.more_anchor.clone();
        div()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(bounds) = bounds.first() {
                    slot.set(*bounds);
                }
            })
            .child(crate::chrome::icon_button("more", "More", crate::i18n::tr("More note actions"), p, crate::chrome::act(cx, move |this, window, cx| this.open_more(layout, window, cx))))
    }

    /// GTK's note menu: what the narrow header dropped, insert, reopen a
    /// closed tab, save as, the quick switcher, then the note's counts.
    fn open_more(&mut self, layout: HeaderLayout, window: &mut Window, cx: &mut Context<Self>) {
        use crate::actions::keys;
        use self::popup::Item;
        let tr = crate::i18n::tr;
        let (words, characters) = self.current().map(|view| {
            let text = &view.read(cx).text;
            (text.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).count(),
             text.chars().filter(|c| !matches!(c, '\n' | '\r')).count())
        }).unwrap_or_default();
        let counts = crate::i18n::trf("{words} words · {characters} characters · {minutes} min read",
            &[("words", &words.to_string()), ("characters", &characters.to_string()), ("minutes", &words.div_ceil(200).to_string())]);
        let mut items = Vec::new();
        if layout.compact {
            items.push(Item::new("more-open-folder", tr("Open folder"), |this, window, cx| this.open_folder_dialog(window, cx)).icon("FolderOpen"));
        }
        if layout.tiny {
            items.push(Item::new("more-open-note", tr("Open note"), |this, window, cx| this.open_dialog(window, cx)).icon("File"));
            items.push(Item::new("more-save", tr("Save note"), |this, window, cx| this.save(window, cx)).icon("FloppyDisk"));
            items.push(Item::new("more-find", tr("Find in note"), |this, window, cx| this.open_find(false, window, cx)).icon("MagnifyingGlass"));
        }
        if layout.compact {
            items.push(Item::new("more-undo", tr("Undo"), |this, _, cx| this.undo(cx)).icon("Undo"));
            items.push(Item::new("more-redo", tr("Redo"), |this, _, cx| this.redo(cx)).icon("Redo"));
        }
        if layout.tiny {
            items.push(Item::new("more-settings", tr("Settings"), |this, _, cx| {
                this.settings_open = true;
                cx.notify();
            }).icon("GearSix"));
        }
        items.push(Item::new("more-insert", tr("Insert image or file…"), |this, window, cx| this.insert_media(window, cx)).icon("Image"));
        items.push(Item::new("more-reopen", tr("Reopen closed tab"), |this, window, cx| {
            if let Some(path) = crate::closed_tabs::take() {
                this.open_path(&path, window, cx);
            }
        }).icon("Undo").keys(keys("reopen_tab")).disabled(!crate::closed_tabs::any()));
        items.push(Item::new("more-save-as", tr("Save as"), |this, window, cx| this.save_as(window, cx)).icon("FloppyDisk").keys(keys("save_as")));
        items.push(Item::new("more-switcher", tr("Quick switcher"), |this, window, cx| this.open_switcher(window, cx)).icon("File").keys(keys("quick_switcher")));
        if layout.compact {
            items.push(Item::new("more-repair", tr("Fix LaTeX"), |this, window, cx| this.open_repairs(window, cx)).icon("Wrench"));
            items.push(Item::new("more-share", tr("Share note"), |this, window, cx| this.open_export(true, window, cx)).icon("ShareNetwork"));
        }
        self.open_note_menu(self.more_anchor.get(), items, counts.into(), window, cx);
    }

    /// The immersive viewer over the whole window, as GTK's.
    fn open_picture(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // A second request or Escape drops the previous task. On launch the
        // workspace has time to establish a host tab before the viewer opens.
        self.picture_load = Some(cx.spawn_in(window, async move |this, cx| {
            let loaded = cx.background_executor().spawn(async move { crate::pictures::for_viewer(path) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.picture_load = None;
                match loaded {
                    Some((view, image)) => this.open_viewer(view, image, None, window, cx),
                    None => this.notify_text(crate::i18n::tr("The picture could not be read."), window, cx),
                }
            });
        }));
    }

    fn open_viewer(&mut self, view: std::sync::Arc<crate::page::Viewable>, image: Option<std::sync::Arc<gpui::RenderImage>>, note: Option<gpui::WeakEntity<NoteView>>, window: &mut Window, cx: &mut Context<Self>) {
        let palette = self.palette.clone();
        self.picture_load = None;
        let target = view.target.clone().filter(|_| note.is_some());
        let viewer = cx.new(|cx| crate::viewer::Viewer::new(palette, view, image, target.is_some(), cx));
        let subscription = cx.subscribe_in(&viewer, window, move |this, _, event: &crate::viewer::ViewerEvent, window, cx| match event {
            crate::viewer::ViewerEvent::Close => {
                this.viewer = None;
                this.focus_note(window, cx);
                cx.notify();
            }
            crate::viewer::ViewerEvent::Edit(action) => {
                this.viewer = None;
                this.focus_note(window, cx);
                cx.notify();
                let (Some((target, occurrence)), Some(note)) = (target.clone(), note.clone().and_then(|note| note.upgrade())) else { return };
                if *action == "remove" {
                    note.update(cx, |note, cx| note.remove_image(&target, occurrence, cx));
                    return;
                }
                let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(crate::i18n::tr("Replace image").into()) });
                cx.spawn(async move |_, cx| {
                    if let Ok(Ok(Some(mut paths))) = paths.await {
                        if let Some(file) = paths.pop() {
                            let _ = note.update(cx, |note, cx| note.replace_image(&target, occurrence, &file, cx));
                        }
                    }
                })
                .detach();
            }
            crate::viewer::ViewerEvent::Notify(message) => this.notify_text(message.clone(), window, cx),
        });
        let focus = viewer.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.viewer = Some((viewer, subscription));
        cx.notify();
    }

    /// GTK's presenter: the deck alone, full screen, at 1.45x, on the
    /// reader's step; arrows, Home and End step, Esc returns.
    fn present(&mut self, owner: gpui::WeakEntity<NoteView>, source: &SharedString, deck: usize, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.presenter.is_some() {
            return;
        }
        let fence = smd_document::steps::fence_for(source);
        let text = format!("{fence}smd-steps\n{source}\n{fence}\n");
        let palette = self.palette.clone();
        let view = cx.new(|cx| {
            let mut view = NoteView::new(None, text, None, Mode::Read, palette, cx);
            view.show_step(0, step, cx);
            // Set directly: a slide's zoom is its own, never the shared one.
            view.zoom = 1.45;
            view.presenter_owner = Some(owner.clone());
            view
        });
        let subscription = cx.subscribe_in(&view, window, |this, _, event: &NoteEvent, window, cx| match event {
            NoteEvent::OpenLink(target) => {
                if let Some(note) = this.current().cloned() {
                    this.follow_link(note, target.clone(), window, cx);
                }
            }
            NoteEvent::View(viewable, image, _) => this.open_viewer(viewable.clone(), image.clone(), None, window, cx),
            NoteEvent::Notify(message, file) => this.notify_with_file(message.clone(), file.clone(), window, cx),
            // The presented deck's own button closes it.
            NoteEvent::Present(..) => {
                this.close_presenter(window, cx);
            }
            _ => {}
        });
        self._subscriptions.push(subscription);
        let fullscreen = !window.is_fullscreen();
        if fullscreen {
            window.toggle_fullscreen();
        }
        let focus = view.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.presenter = Some((view, fullscreen, owner, deck));
        cx.notify();
    }

    fn close_presenter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((slide, fullscreen, owner, deck)) = self.presenter.take() else { return false };
        let step = slide.read(cx).shown_step(0);
        if let Some(note) = owner.upgrade() {
            note.update(cx, |note, cx| note.show_step(deck, step, cx));
        }
        if fullscreen && window.is_fullscreen() {
            self.leaving_presenter = true;
            window.toggle_fullscreen();
        }
        self.focus_note(window, cx);
        cx.notify();
        true
    }

    fn open_folder_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder_search.is_some() {
            return;
        }
        self.switcher = None;
        let root = self.folder.clone().map(|folder| folder.canonicalize().unwrap_or(folder));
        let snapshots: Vec<(PathBuf, String)> = self
            .tabs
            .iter()
            .filter_map(|tab| {
                let view = tab.read(cx);
                view.path.clone().map(|path| (path.canonicalize().unwrap_or(path), view.text.clone()))
            })
            .collect();
        // Start from the note's selection when it's a short phrase.
        let initial = self
            .current()
            .map(|view| {
                let view = view.read(cx);
                let range = view.selection();
                view.text.get(range).unwrap_or_default().to_owned()
            })
            .filter(|text| !text.contains('\n') && text.len() <= 200)
            .unwrap_or_default();
        let palette = self.palette.clone();
        let view = cx.new(|cx| crate::folder_search::FolderSearch::new(root, snapshots, initial, palette, window, cx));
        let subscription = cx.subscribe_in(&view, window, |this, _, event: &crate::folder_search::SearchEvent, window, cx| {
            this.folder_search = None;
            window.focus(&this.focus, cx);
            if let crate::folder_search::SearchEvent::Open(hit) = event {
                this.open_within(&hit.path, window, cx);
                if let Some(view) = this.current().cloned() {
                    let span = hit.span.clone();
                    view.update(cx, |view, cx| view.select_range(span, cx));
                }
                this.focus_note(window, cx);
            }
            cx.notify();
        });
        self.folder_search = Some((view, subscription));
        cx.notify();
    }

    fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.switcher.is_some() {
            return;
        }
        self.folder_search = None;
        use smd_document::switcher::Candidate;
        let root = self.folder.clone().map(|folder| folder.canonicalize().unwrap_or(folder));
        let mut known = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            if let Some(path) = tab.read(cx).path.clone() {
                let mut item = Candidate::new(path.canonicalize().unwrap_or(path), root.as_deref());
                item.open = true;
                item.active = index == self.active;
                known.push(item);
            }
        }
        for (rank, path) in crate::recent::list().into_iter().enumerate() {
            if path.is_file() {
                let mut item = Candidate::new(path.canonicalize().unwrap_or(path), root.as_deref());
                item.recent = Some(rank);
                known.push(item);
            }
        }
        let palette = self.palette.clone();
        let view = cx.new(|cx| crate::switcher::QuickSwitcher::new(known, root, palette, window, cx));
        let subscription = cx.subscribe_in(&view, window, |this, _, event: &crate::switcher::SwitcherEvent, window, cx| {
            use crate::switcher::{Choice, SwitcherEvent};
            this.switcher = None;
            window.focus(&this.focus, cx);
            if let SwitcherEvent::Chosen(choice) = event {
                match choice {
                    Choice::Note(path) => this.open_within(path, window, cx),
                    Choice::Command(id) => {
                        if let Some(action) = crate::actions::app_action(id) {
                            window.dispatch_action(action, cx);
                        }
                    }
                }
            }
            cx.notify();
        });
        self.switcher = Some((view, subscription));
        cx.notify();
    }
}

impl Workspace {
    pub fn settings_page(&self) -> usize {
        self.settings_page
    }

    pub fn set_settings_page(&mut self, page: usize, cx: &mut Context<Self>) {
        self.settings_page = page;
        cx.notify();
    }

    /// The open folder, else the current note's.
    pub fn folder_path(&self) -> Option<PathBuf> {
        self.folder.clone()
    }

    /// Settings › Updates › Check for updates, off the main thread.
    pub fn check_updates(&mut self, cx: &mut Context<Self>) {
        // A copy that updates itself; the others only hear about releases.
        if self.updater.read(cx).target.is_some() {
            self.installation = crate::app_pages::installation();
            self.updater.update(cx, |updater, cx| updater.check(cx));
            return;
        }
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.update_message = Some(crate::i18n::tr("Asking GitHub for the latest release…").into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (message, installation) = cx.background_executor().spawn(async {
                (crate::app_pages::check(), crate::app_pages::installation())
            }).await;
            let _ = this.update(cx, |this, cx| {
                this.installation = installation;
                this.update_checking = false;
                this.update_message = Some(message.into());
                cx.notify();
            });
        })
        .detach();
    }

    /// A toast for an update found, downloaded, installed or failed.
    fn update_notice(&mut self, updater: &Entity<crate::updater::Updater>, _: &crate::updater::Notice, window: &mut Window, cx: &mut Context<Self>) {
        use crate::updater::Stage;
        let stage = updater.read(cx).stage.clone();
        let (message, action) = match stage {
            Stage::Available(latest) => (crate::i18n::trf("Reze {latest} is available.", &[("latest", &latest)]), Some(crate::i18n::tr("Download update"))),
            Stage::Downloaded(latest) => (crate::i18n::trf("Reze {latest} is downloaded. Restart to install it.", &[("latest", &latest)]), Some(crate::i18n::tr("Install and restart"))),
            Stage::Failed(reason) => (reason, None),
            _ => return,
        };
        let mut toast = self.snackbar(message);
        if let Some(label) = action {
            let updater = updater.clone();
            toast = toast.action(label, move |_, cx| {
                updater.update(cx, |updater, cx| {
                    if matches!(updater.stage, Stage::Available(_)) {
                        updater.download(cx);
                    } else {
                        updater.restart(cx);
                    }
                });
            });
        }
        self.show_toast(toast, window, cx);
    }

    /// Settings › Storage: measure the caches (and the breakdown when it shows).
    pub fn measure_storage(&mut self, details: bool, cx: &mut Context<Self>) {
        self.storage_measuring = true;
        cx.spawn(async move |this, cx| {
            let (bytes, rows) = cx
                .background_executor()
                .spawn(async move { (crate::app_pages::cache_bytes(), details.then(crate::app_pages::breakdown)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.storage_bytes = Some(bytes);
                this.storage_measuring = false;
                if rows.is_some() {
                    this.storage_rows = rows;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn clear_storage(&mut self, cx: &mut Context<Self>) {
        self.storage_message = Some(match crate::app_pages::clear_caches() {
            Ok(()) => crate::i18n::tr("Cleared. The cache is rebuilt when needed.").into(),
            Err(error) => crate::i18n::trf("Could not clear it: {error}", &[("error", &error.to_string())]).into(),
        });
        let details = self.storage_rows.is_some();
        self.measure_storage(details, cx);
        cx.notify();
    }

    /// Start listening for a new combination for `id` (GTK's recorder).
    pub fn record_shortcut(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let subscription = cx.intercept_keystrokes(move |event, window, cx| {
            let keystroke = event.keystroke.clone();
            let handled = weak.update(cx, |this, cx| this.recorded_key(&keystroke, window, cx)).unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        });
        self.shortcut_note = None;
        self.recording = Some((id, subscription));
        cx.notify();
    }

    /// A key while a row records: Esc cancels, Backspace disables, a usable
    /// combination is bound unless another action has it (as GTK refuses).
    fn recorded_key(&mut self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((id, _)) = &self.recording else { return false };
        let id = *id;
        let m = &keystroke.modifiers;
        let plain = !(m.control || m.alt || m.platform || m.shift);
        let outcome = if plain && keystroke.key == "escape" {
            None
        } else if plain && matches!(keystroke.key.as_str(), "backspace" | "delete") {
            Some(None)
        } else {
            let Some(combo) = crate::keymap::from_keystroke(keystroke) else {
                // A bare modifier: keep listening.
                return true;
            };
            if !combo.usable() || m.platform && !cfg!(target_os = "macos") {
                self.shortcut_note = Some((id, crate::i18n::tr("Use Ctrl, Alt or a function key.").into()));
                cx.notify();
                return true;
            }
            Some(Some(combo))
        };
        self.recording = None;
        if let Some(combo) = outcome {
            let mut bindings = crate::keymap::current();
            let taken = combo.as_ref().and_then(|combo| {
                reze_services::shortcuts::SHORTCUTS
                    .iter()
                    .find(|other| other.id != id && bindings.combos(other.id).contains(combo))
            });
            if let Some(other) = taken {
                self.shortcut_note = Some((id, crate::i18n::trf("That shortcut conflicts with {action}.", &[("action", crate::i18n::tr(other.label))]).into()));
            } else {
                bindings.set(id, combo);
                self.apply_shortcuts(bindings, window, cx);
            }
        }
        cx.notify();
        true
    }

    /// Keep and bind new shortcuts.
    pub fn apply_shortcuts(&mut self, bindings: reze_services::shortcuts::Bindings, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = crate::keymap::store(bindings) {
            self.notify_text(crate::i18n::trf("Could not save shortcuts. {error}", &[("error", &error.to_string())]), window, cx);
        }
        cx.clear_key_bindings();
        crate::actions::bind(cx);
        crate::menus::set(cx);
        // Clearing took the text fields' and viewer's own keys too.
        crate::text_field::bind(cx);
        crate::viewer::bind(cx);
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.recording = None;
        self.settings_open = false;
        cx.notify();
    }

    /// The custom colour picker for `seed`, made the first time Custom is
    /// shown; its choices save the accent as GTK's picker does.
    pub fn seed_picker(&mut self, seed: crate::seed::Rgb, cx: &mut Context<Self>) -> Entity<crate::seed_picker::SeedPicker> {
        if let Some((picker, _)) = &self.seed_picker {
            let palette = self.palette.clone();
            picker.update(cx, |picker, cx| {
                picker.palette = palette;
                picker.show(seed, cx);
            });
            return picker.clone();
        }
        let palette = self.palette.clone();
        let picker = cx.new(|cx| crate::seed_picker::SeedPicker::new(palette, seed, cx));
        let events = cx.subscribe(&picker, |this: &mut Self, _, event: &crate::seed_picker::SeedEvent, cx| {
            let accent = match event {
                crate::seed_picker::SeedEvent::Apply(rgb) => crate::seed::hex(*rgb),
                crate::seed_picker::SeedEvent::Reset => "red".to_owned(),
            };
            let _ = crate::theme::save("accent", serde_json::json!(accent));
            if matches!(event, crate::seed_picker::SeedEvent::Reset) {
                this.seed_picker = None;
            }
            this.pending_settings = true;
            cx.notify();
        });
        self.seed_picker = Some((picker.clone(), events));
        picker
    }

    /// Settings › Writing › New note location: pick the folder Untitled
    /// notes are first offered to be saved in (GTK's `[Session]
    /// NewNoteLocation`, shared with the GTK app).
    pub fn choose_new_note_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(crate::i18n::tr("New note location").into()) });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else { return };
            let Some(folder) = paths.pop() else { return };
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    match crate::theme::save("newNoteLocation", serde_json::Value::String(folder.to_string_lossy().into_owned())) {
                        Ok(_) => this.settings_changed(window, cx),
                        Err(error) => this.notify_text(crate::i18n::trf("Could not save the setting. {error}", &[("error", &error.to_string())]), window, cx),
                    }
                });
            });
        })
        .detach();
    }

    /// Import theme…: a theme file checked by the shared validator.
    pub fn import_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(crate::i18n::tr("Import Reze theme").into()) });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else { return };
            let Some(path) = paths.pop() else { return };
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| match crate::theme_controls::import(&path) {
                    Ok(theme) => {
                        let _ = crate::theme::save("theme", theme);
                        this.settings_changed(window, cx);
                    }
                    Err(message) => this.notify_text(message, window, cx),
                });
            });
        })
        .detach();
    }

    pub fn import_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(crate::i18n::tr("Import font…").into()) });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else { return };
            let Some(path) = paths.pop() else { return };
            let loaded = cx.background_executor().spawn(async move { crate::fonts::import(&path) }).await;
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    let result = loaded.and_then(|(family, bytes)| {
                        cx.text_system().add_fonts(vec![std::borrow::Cow::Owned(bytes)])?;
                        crate::theme::save("readingFont", serde_json::json!(family))?;
                        Ok(())
                    });
                    match result {
                        Ok(()) => this.settings_changed(window, cx),
                        Err(error) => this.notify_text(error.to_string(), window, cx),
                    }
                });
            });
        }).detach();
    }

    /// Export template…: the active theme, or a starter file.
    pub fn export_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (theme, name) = crate::theme_controls::export_target(&crate::theme::load());
        let directory = self.folder.clone().or_else(dirs_home).unwrap_or_else(|| PathBuf::from("."));
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else { return };
            let text = serde_json::to_string_pretty(&theme).unwrap_or_default() + "\n";
            let message = match std::fs::write(&path, text) {
                Ok(()) => crate::i18n::trf("Exported {name}", &[("name", &path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())]),
                Err(error) => crate::i18n::trf("Could not export the note. {error}", &[("error", &error.to_string())]),
            };
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.notify_text(message, window, cx));
            });
        })
        .detach();
    }

    /// The theme authoring reference, opened as a note tab.
    pub fn open_theme_guide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match crate::theme_controls::guide_path() {
            Ok(path) => {
                self.close_settings(cx);
                self.open_path(&path, window, cx);
            }
            Err(error) => self.notify_text(crate::i18n::trf("Could not open link. {error}", &[("error", &error.to_string())]), window, cx),
        }
    }

    /// GTK's `toggle_dark`: light and dark, from what the workspace shows.
    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = crate::theme::scheme(&crate::theme::load(), is_dark(window.appearance()));
        let next = if shown == "light" { "dark" } else { "light" };
        match crate::theme::save("scheme", serde_json::json!(next)) {
            Ok(_) => self.settings_changed(window, cx),
            Err(error) => self.notify_text(error.to_string(), window, cx),
        }
    }

    /// Settings changed something every window shows: read them again.
    pub fn settings_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reread_settings(window, cx);
        let me = cx.entity();
        cx.defer(move |cx| {
            for (workspace, handle) in crate::agents::workspaces() {
                let Some(workspace) = workspace.upgrade().filter(|workspace| *workspace != me) else { continue };
                let _ = handle.update(cx, |_, window, cx| workspace.update(cx, |this, cx| this.reread_settings(window, cx)));
            }
        });
    }

    /// Take the saved settings into this window.
    pub fn reread_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = crate::theme::load();
        window.set_low_power_frame_interval(crate::settings::saver_interval(crate::settings::saver_rate(&settings)));
        crate::reading::apply(&settings);
        self.palette.scheme = "";
        self.refresh_palette(window, cx);
        for tab in &self.tabs {
            tab.update(cx, |view, cx| view.invalidate_reading(cx));
        }
        cx.notify();
    }
}

#[allow(dead_code)]
fn unused(_: Hsla) {}

/// GTK's "Toggle light and dark theme": light goes dark, anything dark
/// goes light.
fn toggled_scheme(now: &str) -> &'static str {
    if now == "light" { "dark" } else { "light" }
}

#[test]
fn the_theme_toggle_flips_between_light_and_dark() {
    assert_eq!(toggled_scheme("light"), "dark");
    assert_eq!(toggled_scheme("black"), "light");
}

fn may_autosave_on_close(has_path: bool, autosave: bool) -> bool {
    has_path && autosave
}

#[test]
fn close_respects_disabled_autosave_and_never_discards_a_failed_write() {
    assert!(!may_autosave_on_close(true, false));
    assert!(!may_autosave_on_close(false, true));
    assert!(may_autosave_on_close(true, true));
    assert!(!unsaved::closes_after_save(false));
    assert_eq!(unsaved::Choice::at(Some(u8::MAX.into())), unsaved::Choice::Cancel);
}

/// Whether closing must ask about a tab, after the autosaves were drained:
/// an Untitled note with words, or a note with a file that still couldn't
/// save (changed on disk, unwritable). A blank Untitled note just goes, as
/// closing its tab does.
fn needs_close_prompt(dirty: bool, has_path: bool, blank: bool) -> bool {
    dirty && (has_path || !blank)
}

/// GTK's quit: every window closes as its close button would, asking about
/// unsaved notes one window at a time; Cancel in any of them stops it.
pub fn quit(cx: &mut App) {
    for (workspace, handle) in crate::agents::workspaces() {
        let Some(workspace) = workspace.upgrade() else { continue };
        let ready = handle
            .update(cx, |_, window, cx| {
                let ready = workspace.update(cx, |this, cx| this.ready_to_close(Closing::App, window, cx));
                if !ready {
                    window.activate_window();
                }
                ready
            })
            .unwrap_or(true);
        if !ready {
            // Answering the prompt there goes on quitting.
            return;
        }
    }
    cx.quit();
}

/// Compact headers move secondary actions into More. Reserve room for
/// three window controls and a drag region even at the 360px minimum.
#[derive(Clone, Copy)]
struct HeaderLayout { tiny: bool, compact: bool, icons: bool }

impl HeaderLayout {
    fn for_width(width: f32, scale: f32) -> Self {
        Self { tiny: width < 560.0, compact: width < 820.0, icons: width < 820.0 + 280.0 * scale }
    }
}

#[test]
fn closing_asks_only_about_words_that_would_be_lost() {
    // Clean notes close as they are.
    assert!(!needs_close_prompt(false, true, false));
    assert!(!needs_close_prompt(false, false, false));
    assert!(!needs_close_prompt(false, false, true));
    // Untitled: words ask; a blank note just goes.
    assert!(needs_close_prompt(true, false, false));
    assert!(!needs_close_prompt(true, false, true));
    // A note with a file still dirty after the flush couldn't save.
    assert!(needs_close_prompt(true, true, false));
    assert!(needs_close_prompt(true, true, true));
}

/// GTK's debounce: a long note (32k) is searched once the typing pauses.
fn find_waits(term: &str, length: usize) -> bool {
    !term.is_empty() && length >= 32_768
}

#[test]
fn only_long_notes_wait_to_search() {
    assert!(!find_waits("a", 32_767));
    assert!(find_waits("a", 32_768));
    assert!(!find_waits("", 100_000), "clearing is instant");
}

/// Whether a note found for link number `request` is still the one to open.
fn link_wanted(request: u64, latest: u64, same_note: bool, overlay: bool) -> bool {
    request == latest && same_note && !overlay
}

#[test]
fn late_links_are_dropped() {
    assert!(link_wanted(2, 2, true, false));
    assert!(!link_wanted(1, 2, true, false), "a later link");
    assert!(!link_wanted(2, 2, false, false), "another tab");
    assert!(!link_wanted(2, 2, true, true), "a sheet opened");
}

/// The find bar's count. Close matches (no exact one) say so plainly in
/// a cooler pill that matches their wash, with GTK's tooltip
/// (`.find-status.loose`).
fn find_status_chip(status: String, loose: bool, p: &Palette) -> AnyElement {
    let chip = div().id("find-status").named(gpui::Role::Status, status.clone()).live().flex_none().min_w(px(70.0)).px(px(5.0)).text_color(p.muted)
        .font_features(gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))).child(status);
    if !loose {
        return chip.into_any_element();
    }
    let cool = crate::read_find::loose_color();
    chip.text_color(cool)
        .bg(Palette::alpha(cool, 0.12))
        .rounded_full()
        .px(px(10.0))
        .py(px(3.0))
        .font_weight(gpui::FontWeight(650.0))
        .tooltip(|_, cx| {
            cx.new(|_| crate::tooltip::Tooltip(crate::i18n::tr("No exact match. Showing close matches: spacing and punctuation ignored, small typos allowed.").into())).into()
        })
        .into_any_element()
}

#[test]
fn the_find_bar_covers_its_height() {
    assert_eq!(find_inset(find_top(None), false), 12.0 + 74.0 + 8.0);
    assert_eq!(find_inset(find_top(None), true), 12.0 + 126.0 + 8.0);
    // It follows the study bar sliding in.
    assert_eq!(find_inset(find_top(Some(1.0)), false), 12.0 + 56.0 + 74.0 + 8.0);
}

#[test]
fn the_find_card_grows_with_the_toggles_that_are_on() {
    assert_eq!(find_bar_width(0), 752.0);
    assert_eq!(find_bar_width(2), 854.0);
}

#[test]
fn find_bar_clears_the_study_bar() {
    assert_eq!(find_top(None), 12.0);
    assert_eq!(find_top(Some(0.0)), 12.0);
    assert_eq!(find_top(Some(0.5)), 12.0 + 28.0);
    assert_eq!(find_top(Some(1.0)), 12.0 + 56.0);
}

#[test]
fn header_fits_without_shrinking_touch_targets() {
    for width in [360, 559, 560, 634, 819, 820, 1099] {
        let layout = HeaderLayout::for_width(width as f32, 1.0);
        let buttons = if layout.tiny { 6 } else if layout.compact { 10 } else { 15 };
        assert!(layout.icons && buttons * 50 + 28 <= width);
    }
    assert!(!HeaderLayout::for_width(1440.0, 1.0).icons);
}
