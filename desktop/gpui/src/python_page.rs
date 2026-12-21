//! Settings › Python, as GTK's: the Pythons on this computer to choose
//! from (the choice shared with GTK on Linux), Reze's own Python on macOS,
//! and the chosen one's packages with pip, the popular ones a click away.
//! Discovery, listing and pip run off the main thread.

use crate::i18n::UiLayout;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gpui::{AnimationExt, div, prelude::*, px, ClickEvent, Context, Entity, FontWeight, IntoElement, SharedString, Window};

use crate::focus_ring::KeyFocus;
use crate::palette::Palette;
use crate::python::{self, Interpreter};
use crate::text_field::{FieldEvent, TextField};

pub struct PythonPage {
    pub palette: Palette,
    found: Option<Vec<Interpreter>>,
    packages: Option<Vec<(String, String)>>,
    /// The running pip or install, with its last line of progress.
    busy: Option<(Arc<AtomicBool>, Arc<Mutex<String>>)>,
    message: Option<SharedString>,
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
        let mut page = Self { palette, found: None, packages: None, busy: None, message: None, spec, folder, generation: 0, _spec_events: events };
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

    /// The interpreter cells use: the chosen one, else the first found.
    fn current(&self) -> Option<Interpreter> {
        let found = self.found.as_ref()?;
        let chosen = python::interpreter();
        chosen
            .and_then(|path| {
                let real = std::fs::canonicalize(&path).unwrap_or(path.clone());
                found.iter().find(|item| item.path == path || std::fs::canonicalize(&item.path).is_ok_and(|other| other == real)).cloned()
            })
            .or_else(|| found.first().cloned())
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
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
            let alive = this.update(cx, |page, cx| {
                if page.busy.is_some() {
                    cx.notify();
                }
                page.busy.is_some()
            });
            if !matches!(alive, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn stop(&mut self) {
        if let Some((stop, _)) = &self.busy {
            stop.store(true, Ordering::Relaxed);
        }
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
        let chosen = python::chosen();
        let current = self.current();
        let mut list = panel(&p);
        match &self.found {
            None => list = list.child(div().p(px(12.0)).text_color(p.muted).child("Looking for Python on this computer…")),
            Some(found) if found.is_empty() => {
                list = list.child(
                    div()
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().font_weight(FontWeight(600.0)).child(crate::i18n::tr("No Python found")))
                        .child(div().text_color(p.muted).child(if cfg!(target_os = "macos") {
                            "Install Python from python.org or Homebrew, or let Reze install its own."
                        } else {
                            "Install python3 with your package manager, then come back here."
                        })),
                );
            }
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
                if chosen.is_some() {
                    list = list.child(
                        div().pt(px(6.0)).px(px(4.0)).ui_row().child(crate::chrome::text_button(
                            "python-default",
                            "Use the default Python",
                            &p,
                            crate::chrome::act(cx, |page: &mut PythonPage, _, cx| page.choose(None, cx)),
                        )),
                    );
                }
            }
        }
        let mut packages = panel(&p);
        let busy = self.busy.as_ref().map(|(_, line)| line.lock().map(|line| line.clone()).unwrap_or_default());
        if let Some(current) = &current {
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
            packages = packages.child(div().p(px(8.0)).text_color(p.muted).child("Choose a Python first."));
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
            .child(list)
            .child(heading(&p, crate::i18n::tr("Packages")))
            .child(packages)
            .children(status)
            .child(div().pt(px(8.0)).text_color(p.muted).child(crate::i18n::tr("Local Python is not sandboxed. Only run cells from notes you trust.")))
    }
}
