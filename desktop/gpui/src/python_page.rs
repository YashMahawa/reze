//! Settings › Python, as GTK's (`python_cell.rs`: `settings_page`, `Page`):
//! the Pythons on this computer to choose from (the choice shared with GTK
//! on Linux) or any other chosen in a file dialog, Reze's own Python
//! installed only when asked (a pinned, checksum-verified download) and
//! removed in one click, a private environment for a system-managed Python,
//! pip for one without, and the chosen one's packages with pip, the popular
//! ones a click away. Discovery, installs and pip run off the main thread;
//! nothing is downloaded or run until a button is pressed.

use crate::i18n::UiLayout;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{AnimationExt, div, prelude::*, px, ClickEvent, Context, Entity, FontWeight, IntoElement, PathPromptOptions, SharedString, Window};

use crate::focus_ring::KeyFocus;
use crate::palette::Palette;
use crate::python::{self, Interpreter};
use crate::text_field::{FieldEvent, TextField};

/// Reze's own Python: being installed (with its stop flag and downloaded
/// fraction), or why it couldn't be.
enum Setup {
    Idle,
    Installing { stop: Arc<AtomicBool>, fraction: Arc<Mutex<f64>> },
    Failed(String),
}

pub struct PythonPage {
    pub palette: Palette,
    found: Option<Vec<Interpreter>>,
    packages: Option<Vec<(String, String)>>,
    /// The running pip, with its last line of progress.
    busy: Option<(Arc<AtomicBool>, Arc<Mutex<String>>)>,
    message: Option<SharedString>,
    setup: Setup,
    /// A result shown under the setup buttons ("Python 3.13 is ready.").
    notice: Option<SharedString>,
    /// Making a private environment or adding pip, and why that failed.
    fixing: bool,
    fix_error: Option<SharedString>,
    /// A progress redraw loop is running.
    ticking: bool,
    spec: Entity<TextField>,
    folder: Option<PathBuf>,
    /// Bumped by each discovery, so a slower earlier one never lands last.
    generation: u64,
    _spec_events: gpui::Subscription,
}

impl PythonPage {
    pub fn new(palette: Palette, folder: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let spec = cx.new(|cx| TextField::new("Package, like numpy or pandas==2.2", cx));
        spec.update(cx, |field, cx| {
            field.set_colors(palette.text, palette.muted, palette.primary);
            cx.notify();
        });
        let events = cx.subscribe(&spec, |this: &mut Self, field, event: &FieldEvent, cx| {
            if let FieldEvent::Submit { .. } = event {
                let spec = field.read(cx).text.trim().to_owned();
                this.pip("install", spec, cx);
            }
        });
        let mut page = Self {
            palette,
            found: None,
            packages: None,
            busy: None,
            message: None,
            setup: Setup::Idle,
            notice: None,
            fixing: false,
            fix_error: None,
            ticking: false,
            spec,
            folder,
            generation: 0,
            _spec_events: events,
        };
        page.discover(cx);
        page
    }

    /// The workspace's folder, when Settings shows: a different one is
    /// looked through again, so its `.venv` is listed (GTK lists the
    /// environments of the note last shown each time the page opens).
    pub fn set_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.folder == folder {
            return;
        }
        self.folder = folder;
        self.found = None;
        self.packages = None;
        self.discover(cx);
        cx.notify();
    }

    fn discover(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder.clone();
        self.generation += 1;
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { python::discover(folder.as_deref()) }).await;
            let _ = this.update(cx, |page, cx| {
                if page.generation != generation {
                    return;
                }
                page.found = Some(found);
                page.list_packages(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Look again from scratch (after an install, a removal, a new
    /// environment or pip), showing "Looking…" meanwhile.
    fn rediscover(&mut self, cx: &mut Context<Self>) {
        self.found = None;
        self.packages = None;
        self.message = None;
        self.discover(cx);
        cx.notify();
    }

    /// The interpreter in use, as GTK's `Page::current`: the one cells run
    /// with (the saved choice, else Reze's own, else the first on PATH),
    /// else the first found when nothing was chosen.
    fn current(&self) -> Option<Interpreter> {
        let found = self.found.as_ref()?;
        let want = python::interpreter().map(|want| python::resolve(&want).unwrap_or(want));
        want.as_ref()
            .and_then(|want| {
                found.iter().find(|item| item.path == *want).or_else(|| {
                    let real = std::fs::canonicalize(want).ok()?;
                    found.iter().find(|item| std::fs::canonicalize(&item.path).ok().as_ref() == Some(&real))
                })
            })
            .or_else(|| python::chosen().is_none().then(|| found.first()).flatten())
            .cloned()
    }

    /// Something runs in the background whose progress is shown.
    fn working(&self) -> bool {
        self.busy.is_some() || matches!(self.setup, Setup::Installing { .. })
    }

    /// Redraw now and then while something runs, for its progress.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            let alive = this.update(cx, |page, cx| {
                let alive = page.working();
                if alive {
                    cx.notify();
                } else {
                    page.ticking = false;
                }
                alive
            });
            if !matches!(alive, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    /// One-click install of Reze's own Python, with progress and Cancel
    /// (GTK's `Page::install`). The pinned build is verified against its
    /// checksum before anything is unpacked.
    fn install(&mut self, cx: &mut Context<Self>) {
        if matches!(self.setup, Setup::Installing { .. }) {
            return;
        }
        let (stop, fraction) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(0.0)));
        self.setup = Setup::Installing { stop: stop.clone(), fraction: fraction.clone() };
        self.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    python::install_python(&stop, &|step| {
                        if let python::Progress::Download(part) = step {
                            if let Ok(mut shown) = fraction.lock() {
                                *shown = part;
                            }
                        }
                    })
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                match result {
                    Ok(python) => {
                        python::set_chosen(Some(&python));
                        page.setup = Setup::Idle;
                        page.notice = Some(crate::i18n::tr("Python 3.13 is ready.").into());
                        page.rediscover(cx);
                    }
                    Err(reason) => page.setup = Setup::Failed(reason),
                }
                cx.notify();
            });
        })
        .detach();
        self.tick(cx);
    }

    /// Remove Reze's own Python and its private environments; a choice
    /// of one of them goes back to the default (GTK's Remove button).
    fn remove_own(&mut self, cx: &mut Context<Self>) {
        if self.working() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let removed = cx.background_executor().spawn(async move { python::remove_own() }).await;
            let _ = this.update(cx, |page, cx| {
                if removed.is_ok() && python::chosen().is_some_and(|path| python::is_own(&path)) {
                    python::set_chosen(None);
                }
                page.notice = removed.err().map(|error| format!("Couldn't remove Reze's Python: {error}").into());
                page.rediscover(cx);
            });
        })
        .detach();
    }

    /// "Choose another Python…": any executable, used once it answers as
    /// a Python (GTK's `Page::browse`). It runs only because it was chosen.
    fn browse(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::tr("Choose another Python…").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let found = cx.background_executor().spawn(async move { python::probe(&path) }).await;
            let _ = this.update(cx, |page, cx| {
                match found {
                    Some(python) => {
                        python::set_chosen(Some(&python.path));
                        if let Some(list) = page.found.as_mut() {
                            if !list.iter().any(|known| known.path == python.path) {
                                list.push(python);
                            }
                        }
                        page.notice = None;
                        page.packages = None;
                        page.message = None;
                        page.list_packages(cx);
                    }
                    None => page.notice = Some(crate::i18n::tr("That file isn't a working Python.").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Make a private environment" for a system-managed Python, or "Add
    /// pip" to one without: then it is chosen (or listed again).
    fn fix(&mut self, base: PathBuf, private: bool, cx: &mut Context<Self>) {
        if self.fixing {
            return;
        }
        self.fixing = true;
        self.fix_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { if private { python::private_env(&base).map(Some) } else { python::ensure_pip(&base).map(|()| None) } })
                .await;
            let _ = this.update(cx, |page, cx| {
                page.fixing = false;
                match result {
                    Ok(made) => {
                        if let Some(python) = made {
                            python::set_chosen(Some(&python));
                        }
                        page.rediscover(cx);
                    }
                    Err(reason) => page.fix_error = Some(reason.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn list_packages(&mut self, cx: &mut Context<Self>) {
        let Some(python) = self.current().map(|item| item.path) else {
            self.packages = Some(Vec::new());
            return;
        };
        cx.spawn(async move |this, cx| {
            let list = cx.background_executor().spawn(async move { python::packages(&python) }).await;
            let _ = this.update(cx, |page, cx| {
                page.packages = Some(list);
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        python::set_chosen(path.as_deref());
        self.packages = None;
        self.message = None;
        self.list_packages(cx);
        cx.notify();
    }

    /// pip `action` ("install" or "uninstall") for `spec`, as GTK runs it.
    fn pip(&mut self, action: &'static str, spec: String, cx: &mut Context<Self>) {
        if self.busy.is_some() || spec.is_empty() {
            return;
        }
        if !python::valid_spec(&spec) {
            self.message = Some("That doesn't look like a package name.".into());
            cx.notify();
            return;
        }
        let Some(current) = self.current() else { return };
        if current.managed {
            self.message = Some(
                "This Python is managed by your system and doesn't take packages. Choose a virtual environment or another Python."
                    .into(),
            );
            cx.notify();
            return;
        }
        let (stop, line) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(String::new())));
        self.busy = Some((stop.clone(), line.clone()));
        self.message = Some(format!("{} {}…", if action == "install" { "Installing" } else { "Removing" }, python::spec_name(&spec)).into());
        cx.notify();
        let python = current.path.clone();
        let (progress, done_spec) = (line.clone(), spec.clone());
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let args: Vec<&str> = if action == "install" { vec!["install", spec.as_str()] } else { vec!["uninstall", "-y", spec.as_str()] };
                    python::pip(&python, &args, &stop, &|step| {
                        if let python::Progress::Line(text) = step {
                            if let Ok(mut last) = progress.lock() {
                                *last = text;
                            }
                        }
                    })
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                page.busy = None;
                let name = python::spec_name(&done_spec).to_owned();
                page.message = Some(match result {
                    Ok(()) if action == "install" => format!("Installed {name}."),
                    Ok(()) => format!("Removed {name}."),
                    Err(error) => error,
                }
                .into());
                page.spec.update(cx, |field, cx| field.set_text("", cx));
                page.list_packages(cx);
                cx.notify();
            });
        })
        .detach();
        // While pip runs, show its latest line now and then.
        self.tick(cx);
    }

    fn stop(&mut self) {
        if let Some((stop, _)) = &self.busy {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

impl PythonPage {
    /// Under the list, as GTK's `setup` box: the first-run card (No Python
    /// found, Install Python), the install's progress and Cancel, or why it
    /// failed with Try again; then Choose another Python… and Remove Reze's
    /// Python, and the last result.
    fn setup_part(&self, p: &Palette, none_found: bool, cx: &mut Context<Self>) -> gpui::Div {
        let tr = crate::i18n::tr;
        let mut part = div().w_full().flex().flex_col().gap(px(10.0));
        match &self.setup {
            Setup::Installing { fraction, .. } => {
                let fraction = fraction.lock().map(|part| *part).unwrap_or(0.0).clamp(0.0, 1.0);
                let percent = ((fraction * 100.0).round() as u32).to_string();
                return part.child(
                    panel(p)
                        .gap(px(10.0))
                        .p(px(16.0))
                        .child(crate::i18n::trf("Installing Python… {percent}%", &[("percent", &percent)]))
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded_full()
                                .bg(Palette::alpha(p.primary, 0.18))
                                .child(div().h_full().w(gpui::relative(fraction as f32)).rounded_full().bg(p.primary)),
                        )
                        .child(div().ui_row().child(crate::chrome::text_button(
                            "python-install-cancel",
                            tr("Cancel"),
                            p,
                            crate::chrome::act(cx, |page: &mut PythonPage, _, cx| {
                                if let Setup::Installing { stop, .. } = &page.setup {
                                    stop.store(true, Ordering::Relaxed);
                                }
                                cx.notify();
                            }),
                        ))),
                );
            }
            Setup::Failed(reason) => {
                part = part.child(
                    panel(p)
                        .gap(px(10.0))
                        .p(px(16.0))
                        .child(crate::i18n::trf("Couldn't install Python: {reason}", &[("reason", reason)]))
                        .child(div().ui_row().child(crate::chrome::text_button(
                            "python-install-again",
                            tr("Try again"),
                            p,
                            crate::chrome::act(cx, |page: &mut PythonPage, _, cx| page.install(cx)),
                        ))),
                );
            }
            Setup::Idle if none_found => {
                let mut card = panel(p)
                    .gap(px(8.0))
                    .p(px(16.0))
                    .child(div().font_weight(FontWeight(600.0)).child(tr("No Python found")));
                card = if python::can_install() {
                    card.child(div().text_color(p.muted).child(tr(
                        "Install Python to run code blocks. It's a one-time 25 MB download, and nothing changes elsewhere on your computer.",
                    )))
                    .child(div().pt(px(4.0)).ui_row().child(crate::chrome::filled_button(
                        "python-install-own",
                        "DownloadSimple",
                        tr("Install Python"),
                        p,
                        crate::chrome::act(cx, |page: &mut PythonPage, _, cx| page.install(cx)),
                    )))
                } else {
                    // No pinned build for this processor.
                    card.child(div().text_color(p.muted).child(tr("Install python3 with your package manager, then come back here.")))
                };
                part = part.child(card);
            }
            Setup::Idle => {}
        }
        let mut actions = div().ui_row().flex_wrap().gap(px(8.0)).child(crate::chrome::text_button(
            "python-browse",
            tr("Choose another Python…"),
            p,
            crate::chrome::act(cx, |page: &mut PythonPage, _, cx| page.browse(cx)),
        ));
        if python::own_installed() {
            actions = actions.child(crate::chrome::text_button(
                "python-remove-own",
                tr("Remove Reze's Python"),
                p,
                crate::chrome::act(cx, |page: &mut PythonPage, _, cx| page.remove_own(cx)),
            ));
        }
        if python::chosen().is_some() && !none_found {
            actions = actions.child(crate::chrome::text_button(
                "python-default",
                tr("Use the default Python"),
                p,
                crate::chrome::act(cx, |page: &mut PythonPage, _, cx| page.choose(None, cx)),
            ));
        }
        part = part.child(actions);
        if let Some(notice) = &self.notice {
            part = part.child(div().px(px(4.0)).text_color(p.muted).child(notice.clone()));
        }
        part
    }

    /// The Packages card for a Python that takes none yet (GTK's
    /// `draw_packages`): a system-managed one offers a private environment,
    /// one without pip offers to add it.
    fn fix_part(&self, p: &Palette, current: &Interpreter, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let tr = crate::i18n::tr;
        let (note, label, private) = if current.managed {
            (tr("Your system manages this Python, so packages can't be added to it here."), tr("Make a private environment"), true)
        } else if !current.pip {
            (tr("This Python has no pip."), tr("Add pip"), false)
        } else {
            return None;
        };
        let base = current.path.clone();
        let mut card = panel(p).gap(px(10.0)).p(px(16.0)).child(div().text_color(p.muted).child(note));
        card = if self.fixing {
            card.child(div().text_color(p.muted).child(tr("Working…")))
        } else {
            card.child(div().ui_row().child(crate::chrome::filled_button(
                if private { "python-private-env" } else { "python-add-pip" },
                if private { "Plus" } else { "DownloadSimple" },
                label,
                p,
                crate::chrome::act(cx, move |page: &mut PythonPage, _, cx| page.fix(base.clone(), private, cx)),
            )))
        };
        if let Some(error) = &self.fix_error {
            card = card.child(div().child(error.clone()));
        }
        Some(card)
    }
}

fn panel(p: &Palette) -> gpui::Div {
    div().w_full().flex().flex_col().gap(px(4.0)).rounded(px(22.0)).overflow_hidden().bg(p.surface_low).p(px(10.0))
}

fn heading(p: &Palette, text: &str) -> impl IntoElement {
    div().pt(px(14.0)).text_size(crate::theme::ui(17.0)).font_weight(FontWeight(700.0)).text_color(p.primary).child(text.to_owned())
}

impl Render for PythonPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette.clone();
        let current = self.current();
        let mut list = panel(&p);
        let none_found = self.found.as_ref().is_some_and(Vec::is_empty);
        match &self.found {
            None => list = list.child(div().p(px(12.0)).text_color(p.muted).child(crate::i18n::tr("Looking for Python…"))),
            // GTK hides the empty list; the setup card below says so.
            Some(found) if found.is_empty() => {}
            Some(found) => {
                for (index, item) in found.iter().enumerate() {
                    let on = current.as_ref().is_some_and(|current| current.path == item.path);
                    let (title, detail) = item.label();
                    let path = item.path.clone();
                    list = list.child(
                        div()
                            .id(("python", index))
                            .ui_row()
                            .items_center()
                            .gap(px(14.0))
                            .min_h(px(58.0))
                            .px(px(14.0))
                            .py(px(8.0))
                            .rounded(px(16.0))
                            .cursor_pointer()
                            .when(on, |d| d.bg(Palette::alpha(p.primary, 0.14)).border_1().border_color(Palette::alpha(p.primary, 0.30)).text_color(p.text))
                            .when(!on, |d| d.border_1().border_color(gpui::hsla(0.0, 0.0, 0.0, 0.0)).hover(|s| s.bg(Palette::alpha(p.text, 0.06))))
                            .child(
                                div()
                                    .size(px(20.0))
                                    .flex_none()
                                    .rounded_full()
                                    .border_2()
                                    .border_color(if on { p.primary } else { Palette::alpha(p.muted, 0.85) })
                                    .ui_row()
                                    .items_center()
                                    .justify_center()
                                    .when(on, |d| {
                                        let dot = div().size(px(10.0)).rounded_full().bg(p.primary);
                                        if crate::theme::expressive() {
                                            d.child(dot.with_animation(("python-selected", index),
                                                gpui::Animation::new(std::time::Duration::from_millis(crate::motion::SHORT))
                                                    .with_easing(crate::motion::emphasized_decelerate),
                                                |el, t| el.size(px(10.0 * t)).opacity(t)))
                                        } else { d.child(dot) }
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(div().font_weight(FontWeight(600.0)).truncate().child(title))
                                    .child(div().text_size(crate::theme::ui(13.0)).text_color(if on { Palette::alpha(p.text, 0.78) } else { p.muted }).truncate().child(detail)),
                            )
                            .key_focus(p.primary)
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.choose(Some(path.clone()), cx))),
                    );
                }
            }
        }
        let setup = self.setup_part(&p, none_found, cx);
        let mut packages = panel(&p);
        let busy = self.busy.as_ref().map(|(_, line)| line.lock().map(|line| line.clone()).unwrap_or_default());
        if self.found.is_none() {
            packages = packages.child(div().p(px(8.0)).text_color(p.muted).child(crate::i18n::tr("Looking for Python…")));
        } else if let Some(fix) = current.as_ref().and_then(|current| self.fix_part(&p, current, cx)) {
            packages = fix;
        } else if let Some(current) = &current {
            let installed: Vec<String> = self.packages.iter().flatten().map(|(name, _)| name.to_ascii_lowercase()).collect();
            let mut popular = div().ui_row().flex_wrap().gap(px(8.0)).p(px(8.0));
            for name in python::POPULAR {
                if installed.iter().any(|have| have == name) {
                    continue;
                }
                popular = popular.child(
                    div()
                        .id(SharedString::from(format!("popular-{name}")))
                        .px(px(14.0))
                        .h(px(34.0))
                        .ui_row()
                        .items_center()
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(p.outline)
                        .cursor_pointer()
                        .hover(|s| s.bg(Palette::alpha(p.text, 0.06)))
                        .child(format!("+ {name}"))
                        .key_focus(p.primary)
                        .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.pip("install", name.to_owned(), cx))),
                );
            }
            let install_row = div()
                .ui_row()
                .items_center()
                .gap(px(8.0))
                .p(px(8.0))
                .child(div().flex_1().h(px(44.0)).px(px(14.0)).ui_row().items_center().rounded(px(14.0)).border_1().border_color(p.outline).relative().child(self.spec.clone()).child(crate::focus_ring::field(&self.spec, 14.0, cx)))
                .child(if busy.is_some() {
                    crate::chrome::text_button("python-stop", crate::i18n::tr("Stop"), &p, crate::chrome::act(cx, |page: &mut PythonPage, _, cx| {
                        page.stop();
                        cx.notify();
                    }))
                    .into_any_element()
                } else {
                    crate::chrome::filled_button("python-install", "DownloadSimple", crate::i18n::tr("Install"), &p, crate::chrome::act(cx, |page: &mut PythonPage, _, cx| {
                        let spec = page.spec.read(cx).text.trim().to_owned();
                        page.pip("install", spec, cx);
                    }))
                    .into_any_element()
                });
            packages = packages
                .child(div().px(px(8.0)).pt(px(4.0)).text_color(p.muted).child(format!("Installed in {}", current.label().0)))
                .child(install_row)
                .child(popular);
            match &self.packages {
                None => packages = packages.child(div().p(px(8.0)).text_color(p.muted).child("Listing packages…")),
                Some(list) if list.is_empty() => packages = packages.child(div().p(px(8.0)).text_color(p.muted).child("No packages yet.")),
                Some(list) => {
                    for (index, (name, version)) in list.iter().enumerate() {
                        let spec = name.clone();
                        packages = packages.child(
                            div()
                                .ui_row()
                                .items_center()
                                .gap(px(10.0))
                                .min_h(px(40.0))
                                .px(px(8.0))
                                .child(div().flex_1().child(name.clone()))
                                .child(div().text_color(p.muted).child(version.clone()))
                                .child(
                                    div()
                                        .id(("python-remove", index))
                                        .px(px(10.0))
                                        .py(px(4.0))
                                        .rounded(px(8.0))
                                        .cursor_pointer()
                                        .text_color(p.primary)
                                        .hover(|s| s.bg(Palette::alpha(p.text, 0.06)))
                                        .child(crate::i18n::tr("Remove"))
                                        .key_focus(p.primary)
                                        .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.pip("uninstall", spec.clone(), cx))),
                                ),
                        );
                    }
                }
            }
        } else {
            packages = packages.child(div().p(px(8.0)).text_color(p.muted).child(crate::i18n::tr(python::NOT_SET_UP)));
        }
        let status = self.message.clone().map(|message| {
            let line = busy.filter(|line| !line.is_empty()).map(|line| format!("{message} {line}")).unwrap_or_else(|| message.to_string());
            div().pt(px(6.0)).child(line)
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(heading(&p, crate::i18n::tr("Python")))
            .child(div().text_color(p.muted).child(crate::i18n::tr("Run Python code blocks in your notes. Reze uses a Python you already have, or installs one only if you ask.")))
            .child(heading(&p, crate::i18n::tr("Python to use")))
            .when(!none_found, |d| d.child(list))
            .child(setup)
            .child(heading(&p, crate::i18n::tr("Packages")))
            .child(packages)
            .children(status)
            .child(div().pt(px(8.0)).text_color(p.muted).child(crate::i18n::tr("Local Python is not sandboxed. Only run cells from notes you trust.")))
    }
}
