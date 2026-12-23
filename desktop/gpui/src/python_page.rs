//! Settings › Python, as GTK's (`python_cell.rs`: `settings_page`, `Page`):
//! the Pythons on this computer to choose from (the choice shared with GTK
//! on Linux) or any other chosen in a file dialog, Reze's own Python
//! installed only when asked (a pinned, checksum-verified download) and
//! removed in one click, a private environment for a system-managed Python,
//! pip for one without, and the chosen one's packages with pip, the popular
//! ones a click away. Discovery, installs and pip run off the main thread;
//! nothing is downloaded or run until a button is pressed.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{AnimationExt, div, prelude::*, px, svg, ClickEvent, Context, Entity, FontWeight, IntoElement, PathPromptOptions, SharedString, Window};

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
    /// The running pip's stop flag.
    busy: Option<Arc<AtomicBool>>,
    /// The last pip run's output (bounded: `push_log`), shown under Show
    /// details once a run started, opened by itself when it failed.
    log: Arc<Mutex<Vec<String>>>,
    log_shown: bool,
    log_open: bool,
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
        let spec = cx.new(|cx| TextField::new(crate::i18n::tr("Package name, e.g. pandas"), cx));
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
            log: Arc::new(Mutex::new(Vec::new())),
            log_shown: false,
            log_open: false,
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

    /// pip `action` ("install", "update" or "remove") for `spec`, as GTK's
    /// `Packages::pip`: live output into the log, then the new list and a
    /// result line ("pandas 2.2.3 installed.").
    pub fn suggest_package(&mut self, package: &str, cx: &mut Context<Self>) {
        if !package.is_empty() {
            self.spec.update(cx, |field, cx| field.set_text(package, cx));
            cx.notify();
        }
    }

    fn pip(&mut self, action: &'static str, spec: String, cx: &mut Context<Self>) {
        if self.busy.is_some() || spec.is_empty() {
            return;
        }
        if !python::valid_spec(&spec) {
            self.message = Some(crate::i18n::tr("That doesn't look like a package name.").into());
            cx.notify();
            return;
        }
        // A managed Python or one without pip gets the fix card instead.
        let Some(current) = self.current().filter(|current| !current.managed && current.pip) else { return };
        let stop = Arc::new(AtomicBool::new(false));
        self.busy = Some(stop.clone());
        if let Ok(mut log) = self.log.lock() {
            log.clear();
        }
        self.log_shown = true;
        self.log_open = false;
        let name = python::spec_name(&spec).to_owned();
        let doing = if action == "remove" { "Removing {name}…" } else { "Installing {name}…" };
        self.message = Some(crate::i18n::trf(doing, &[("name", &name)]).into());
        cx.notify();
        let python = current.path.clone();
        let log = self.log.clone();
        cx.spawn(async move |this, cx| {
            let (result, list) = cx
                .background_executor()
                .spawn(async move {
                    let args: Vec<&str> = match action {
                        "remove" if python::has_uv() => vec!["uninstall", spec.as_str()],
                        "remove" => vec!["uninstall", "--yes", spec.as_str()],
                        "update" => vec!["install", "--upgrade", spec.as_str()],
                        _ => vec!["install", spec.as_str()],
                    };
                    let result = python::pip(&python, &args, &stop, &|step| {
                        if let python::Progress::Line(text) = step {
                            if let Ok(mut log) = log.lock() {
                                push_log(&mut log, &text);
                            }
                        }
                    });
                    (result, python::packages(&python))
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                page.busy = None;
                let version = list.iter().find(|(installed, _)| same_package(installed, &name)).map(|(_, version)| version.clone()).unwrap_or_default();
                let message = match (&result, action) {
                    (Ok(()), "remove") => crate::i18n::trf("{name} removed.", &[("name", &name)]),
                    (Ok(()), _) => crate::i18n::trf("{name} {version} installed.", &[("name", &name), ("version", &version)]),
                    (Err(_), "remove") => crate::i18n::trf("Couldn't remove {name}.", &[("name", &name)]),
                    (Err(_), _) => crate::i18n::trf("Couldn't install {name}.", &[("name", &name)]),
                };
                page.message = Some(message.into());
                // A failure opens the details, as GTK's expander.
                page.log_open = result.is_err();
                if result.is_ok() {
                    page.spec.update(cx, |field, cx| field.set_text("", cx));
                }
                page.packages = Some(list);
                cx.notify();
            });
        })
        .detach();
        // While pip runs, show its latest line now and then.
        self.tick(cx);
    }

    fn stop(&mut self) {
        if let Some(stop) = &self.busy {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// Settings closed: end a running pip or install with its helpers, as
    /// GTK's page does when its window goes (`connect_destroy`).
    pub fn cancel(&mut self) {
        self.stop();
        if let Setup::Installing { stop, .. } = &self.setup {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for PythonPage {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// The most pip lines kept, and the longest line, so a long install's log
/// stays small.
const LOG_LINES: usize = 400;
const LOG_LINE_CHARS: usize = 500;

/// Add one line of pip's output to `log`: a progress bar redrawn with `\r`
/// keeps only its last state, a very long line is cut, and only the last
/// `LOG_LINES` lines are kept.
fn push_log(log: &mut Vec<String>, line: &str) {
    let line = line.trim_end();
    let line = line.rsplit('\r').find(|part| !part.trim().is_empty()).unwrap_or("");
    let mut kept: String = line.chars().take(LOG_LINE_CHARS).collect();
    if kept.len() < line.len() {
        kept.push('…');
    }
    log.push(kept);
    if log.len() > LOG_LINES {
        let extra = log.len() - LOG_LINES;
        log.drain(..extra);
    }
}

/// Whether two package names are the same package (PEP 503: case, `_`,
/// `.` and `-` don't matter), as pip compares them.
fn same_package(a: &str, b: &str) -> bool {
    let normal = |name: &str| name.trim().to_ascii_lowercase().replace(['_', '.'], "-");
    normal(a) == normal(b)
}

/// Whether `name` is among the installed packages (a popular chip's check).
fn has_package(list: &[(String, String)], name: &str) -> bool {
    list.iter().any(|(installed, _)| same_package(installed, name))
}

/// "Installed (12)", GTK's heading over the list.
fn installed_label(count: usize) -> String {
    crate::i18n::trf("Installed ({count})", &[("count", &count.to_string())])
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

    /// The Packages card, as GTK's `Packages`: the name field and Install
    /// (Stop while pip runs), the popular chips (ticked when installed), the
    /// last result, Show details with pip's whole output, and "Installed
    /// (N)" with Update and Remove on each package.
    fn packages_part(&self, p: &Palette, current: &Interpreter, busy: bool, mut packages: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let tr = crate::i18n::tr;
        let list: &[(String, String)] = self.packages.as_deref().unwrap_or(&[]);
        let mut popular = div().ui_row().flex_wrap().gap(px(8.0)).px(px(8.0)).pb(px(4.0));
        for name in python::POPULAR {
            let have = has_package(list, name);
            let click = cx.listener(move |page, _: &ClickEvent, _, cx| page.pip("install", name.to_owned(), cx));
            popular = popular.child(
                div()
                    .id(SharedString::from(format!("popular-{name}")))
                    .named(gpui::Role::Button, name)
                    .px(px(14.0))
                    .h(px(34.0))
                    .ui_row()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(10.0))
                    .border_1()
                    .when(have, |d| {
                        d.bg(Palette::alpha(p.primary, 0.14))
                            .border_color(Palette::alpha(p.primary, 0.30))
                            .child(svg().path("icons/Check.svg").size(px(16.0)).flex_none().text_color(p.primary))
                    })
                    .when(!have, |d| {
                        d.border_color(p.outline)
                            .cursor_pointer()
                            .hover(|s| s.bg(Palette::alpha(p.text, 0.06)))
                            .key_focus(p.primary)
                            .on_click(click)
                    })
                    .child(name),
            );
        }
        let install_row = div()
            .ui_row()
            .items_center()
            .gap(px(8.0))
            .p(px(8.0))
            .child(div().flex_1().h(px(44.0)).px(px(14.0)).ui_row().items_center().rounded(px(14.0)).border_1().border_color(p.outline).relative().child(self.spec.clone()).child(crate::focus_ring::field(&self.spec, 14.0, cx)))
            .child(if busy {
                crate::chrome::text_button("python-stop", tr("Stop"), p, crate::chrome::act(cx, |page: &mut PythonPage, _, cx| {
                    page.stop();
                    cx.notify();
                }))
                .into_any_element()
            } else {
                crate::chrome::filled_button("python-install", "DownloadSimple", tr("Install"), p, crate::chrome::act(cx, |page: &mut PythonPage, _, cx| {
                    let spec = page.spec.read(cx).text.trim().to_owned();
                    page.pip("install", spec, cx);
                }))
                .into_any_element()
            });
        packages = packages
            .child(div().px(px(8.0)).pt(px(4.0)).text_color(p.muted).child(crate::i18n::trf("Installed in {python}", &[("python", &current.label().0)])))
            .child(install_row)
            .child(div().px(px(8.0)).text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight(600.0)).text_color(p.muted).child(tr("Popular")))
            .child(popular);
        if let Some(message) = &self.message {
            // While pip runs, its latest line follows the result line.
            let last = if busy { self.log.lock().ok().and_then(|log| log.last().cloned()).filter(|line| !line.is_empty()) } else { None };
            let line = last.map_or_else(|| message.to_string(), |last| format!("{message} {last}"));
            packages = packages.child(div().px(px(8.0)).pt(px(4.0)).child(line));
        }
        if self.log_shown {
            let open = self.log_open;
            packages = packages.child(
                div()
                    .id("python-details")
                    .named(gpui::Role::Button, tr("Show details"))
                    .aria_expanded(open)
                    .mx(px(4.0))
                    .px(px(6.0))
                    .h(px(34.0))
                    .ui_row()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .text_color(p.muted)
                    .hover(|s| s.bg(Palette::alpha(p.text, 0.06)))
                    .child(svg().path(if open { "icons/CaretDown.svg" } else { "icons/CaretRight.svg" }).size(px(16.0)).flex_none().text_color(p.muted))
                    .child(tr("Show details"))
                    .key_focus(p.primary)
                    .on_click(cx.listener(|page, _: &ClickEvent, _, cx| {
                        page.log_open = !page.log_open;
                        cx.notify();
                    })),
            );
            if open {
                let lines = self.log.lock().map(|log| log.clone()).unwrap_or_default();
                packages = packages.child(
                    div()
                        .id("python-log")
                        .mx(px(8.0))
                        .min_h(px(140.0))
                        .max_h(px(220.0))
                        .overflow_y_scroll()
                        .rounded(px(12.0))
                        .bg(p.surface_high)
                        .p(px(10.0))
                        .flex()
                        .flex_col()
                        .font_family(crate::fonts::MONO)
                        .text_size(crate::theme::ui(crate::theme::CAPTION))
                        .children(lines.into_iter().map(|line| div().child(line))),
                );
            }
        }
        match &self.packages {
            None => packages.child(div().p(px(8.0)).text_color(p.muted).child(tr("Listing packages…"))),
            Some(list) => {
                packages = packages.child(
                    div().px(px(8.0)).pt(px(10.0)).text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight(600.0)).text_color(p.muted).child(installed_label(list.len())),
                );
                for (index, (name, version)) in list.iter().enumerate() {
                    let mut row = div()
                        .ui_row()
                        .items_center()
                        .gap(px(10.0))
                        .min_h(px(40.0))
                        .px(px(8.0))
                        .child(div().font_weight(FontWeight(600.0)).child(name.clone()))
                        .child(div().flex_1().text_color(p.muted).truncate().child(version.clone()));
                    for (label, action) in [(tr("Update"), "update"), (tr("Remove"), "remove")] {
                        let spec = name.clone();
                        row = row.child(
                            div()
                                .id((if action == "update" { "python-update" } else { "python-remove" }, index))
                                .named(gpui::Role::Button, format!("{label} {spec}"))
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .text_color(p.primary)
                                .hover(|s| s.bg(Palette::alpha(p.text, 0.06)))
                                .child(label)
                                .key_focus(p.primary)
                                .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.pip(action, spec.clone(), cx))),
                        );
                    }
                    packages = packages.child(row);
                }
                packages
            }
        }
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
    div().w_full().flex().flex_col().gap(px(4.0)).rounded(px(18.0)).overflow_hidden().bg(p.surface_mid()).p(px(10.0))
}

fn heading(p: &Palette, text: &str) -> impl IntoElement {
    div().pt(px(14.0)).text_size(crate::theme::ui(crate::theme::BODY)).font_weight(FontWeight(700.0)).text_color(p.primary).child(text.to_owned())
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
                            .named(gpui::Role::RadioButton, title.clone())
                            .aria_toggled(gpui::Toggled::from(on))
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
                                    .child(div().text_size(crate::theme::ui(crate::theme::CAPTION)).text_color(if on { Palette::alpha(p.text, 0.78) } else { p.muted }).truncate().child(detail)),
                            )
                            .key_focus(p.primary)
                            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| page.choose(Some(path.clone()), cx))),
                    );
                }
            }
        }
        let setup = self.setup_part(&p, none_found, cx);
        let mut packages = panel(&p);
        let busy = self.busy.is_some();
        if self.found.is_none() {
            packages = packages.child(div().p(px(8.0)).text_color(p.muted).child(crate::i18n::tr("Looking for Python…")));
        } else if let Some(fix) = current.as_ref().and_then(|current| self.fix_part(&p, current, cx)) {
            packages = fix;
        } else if let Some(current) = &current {
            packages = self.packages_part(&p, current, busy, packages, cx);
        } else {
            packages = packages.child(div().p(px(8.0)).text_color(p.muted).child(crate::i18n::tr(python::NOT_SET_UP)));
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(div().text_color(p.muted).child(crate::i18n::tr("Run Python code blocks in your notes. Reze uses a Python you already have, or installs one only if you ask.")))
            .child(heading(&p, crate::i18n::tr("Python to use")))
            .when(!none_found, |d| d.child(list))
            .child(setup)
            .child(heading(&p, crate::i18n::tr("Packages")))
            .child(packages)
            .child(div().pt(px(8.0)).text_color(p.muted).child(crate::i18n::tr("Local Python is not sandboxed. Only run cells from notes you trust.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pip_log_stays_bounded() {
        let mut log = Vec::new();
        for number in 0..(LOG_LINES + 25) {
            push_log(&mut log, &format!("line {number}"));
        }
        assert_eq!(log.len(), LOG_LINES);
        assert_eq!(log.first().map(String::as_str), Some("line 25"));
        assert_eq!(log.last().map(String::as_str), Some(format!("line {}", LOG_LINES + 24)).as_deref());
        // A redrawn progress bar keeps its last state; trailing space goes.
        push_log(&mut log, "  10%\r  55%\r 100% done   \r");
        assert_eq!(log.last().map(String::as_str), Some(" 100% done"));
        // A huge line is cut on a character boundary and marked.
        push_log(&mut log, &"é".repeat(LOG_LINE_CHARS * 3));
        let cut = log.last().unwrap();
        assert_eq!(cut.chars().count(), LOG_LINE_CHARS + 1);
        assert!(cut.ends_with('…'));
        push_log(&mut log, "");
        assert_eq!(log.last().map(String::as_str), Some(""));
        assert_eq!(log.len(), LOG_LINES);
    }

    #[test]
    fn installed_packages_are_counted_and_ticked() {
        let list = vec![
            ("NumPy".to_owned(), "2.1.0".to_owned()),
            ("scikit_learn".to_owned(), "1.5.2".to_owned()),
            ("zope.interface".to_owned(), "7.0".to_owned()),
        ];
        assert_eq!(installed_label(list.len()), "Installed (3)");
        assert_eq!(installed_label(0), "Installed (0)");
        assert!(has_package(&list, "numpy"));
        assert!(has_package(&list, "scikit-learn"));
        assert!(has_package(&list, "Zope-Interface"));
        assert!(!has_package(&list, "pandas"));
        assert!(!has_package(&[], "numpy"));
        assert!(same_package("Pillow", "pillow"));
        assert!(!same_package("numpy", "numpy2"));
    }
}
