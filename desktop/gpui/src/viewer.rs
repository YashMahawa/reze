//! The immersive picture and diagram viewer, as GTK's `diagram_viewer.rs`:
//! an edge-to-edge canvas that zooms (wheel, Ctrl+wheel or pinch, buttons,
//! keys, double-click) and pans (drag, two-finger scroll, arrows), with a
//! slim title bar and a floating pill of controls that fade when idle.
//! Vector diagrams are drawn again, sharper, once the zoom settles.

use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    canvas, div, point, prelude::*, px, size, Bounds, ClickEvent, ContentMask, Context, EventEmitter, FocusHandle,
    Focusable, FontWeight, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PinchEvent, Pixels, Point, RenderImage, ScrollDelta, ScrollEvent, SharedString, Task, Window,
};

use crate::crisp::{Raster, Sharp};
use crate::i18n::tr;
use crate::page::Viewable;
use crate::palette::Palette;

const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 16.0;
/// Room left around a fitted picture.
const FIT_MARGIN: f32 = 16.0;
/// The controls fade this long after the pointer stops.
const IDLE: Duration = Duration::from_millis(1500);
const SPRING: Duration = Duration::from_millis(420);

gpui::actions!(viewer, [CloseViewer]);

/// Esc closes the viewer before the window's own Esc bindings see it.
pub fn bind(cx: &mut gpui::App) {
    cx.bind_keys([crate::actions::key(cx, "escape", CloseViewer, Some("Viewer"))]);
}

pub enum ViewerEvent {
    Close,
    /// Replace or Remove the note's own picture ("replace", "remove").
    Edit(&'static str),
    Notify(String),
}

struct Spring {
    start: Instant,
    from: (f32, Point<f32>),
    to: (f32, Point<f32>),
}

pub struct Viewer {
    pub palette: Palette,
    view: Arc<Viewable>,
    image: Option<Arc<RenderImage>>,
    /// The picture's own pixels, for 1:1 and the readout.
    natural: (f32, f32),
    /// A sharper drawing of a vector at a zoom, the one last asked for,
    /// and the timer and drawing behind it.
    detail: Option<Sharp>,
    wanted: Option<Raster>,
    detail_task: Option<Task<()>>,
    /// Draws the whole of a vector that came without a raster.
    base_task: Option<Task<()>>,
    pinch_start: Option<(f32, Point<f32>)>,
    zoom: f32,
    pan: Point<f32>,
    spring: Option<Spring>,
    drag: Option<(Point<Pixels>, Point<f32>)>,
    /// The copy choices, open at this window point.
    menu: Option<Point<Pixels>>,
    pointer: Option<Point<Pixels>>,
    active_at: Instant,
    over_controls: bool,
    hide_scheduled: bool,
    fade: f32,
    fade_anim: Option<(Instant, f32, f32)>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    focus: FocusHandle,
    /// The picture is the note's own: offer Replace and Remove.
    editable: bool,
}

impl EventEmitter<ViewerEvent> for Viewer {}

impl Focusable for Viewer {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Viewer {
    pub fn new(palette: Palette, view: Arc<Viewable>, image: Option<Arc<RenderImage>>, editable: bool, cx: &mut Context<Self>) -> Self {
        // The page may hold it smaller than its file.
        let image = image.map(|image| crate::pictures::full(&image));
        let natural = match (&view.svg, &image) {
            (Some(svg), _) => (svg.natural.0 as f32, svg.natural.1 as f32),
            (None, Some(image)) => crate::pictures::pixel_size(image),
            _ => (400.0, 300.0),
        };
        // A GIF file opened on its own plays too (one shown from a page
        // already knows its frames' source).
        if let (Some(path), Some(image)) = (&view.path, &image) {
            crate::gif::register_file(image, path.clone());
        }
        Self {
            palette,
            view,
            image,
            natural,
            detail: None,
            wanted: None,
            detail_task: None,
            base_task: None,
            pinch_start: None,
            zoom: 1.0,
            pan: point(0.0, 0.0),
            spring: None,
            drag: None,
            menu: None,
            pointer: None,
            active_at: Instant::now(),
            over_controls: false,
            hide_scheduled: false,
            fade: 1.0,
            fade_anim: None,
            bounds: Rc::new(Cell::new(Bounds::default())),
            focus: cx.focus_handle(),
            editable,
        }
    }

    fn vector(&self) -> bool {
        self.view.svg.is_some()
    }

    fn canvas_size(&self) -> (f32, f32) {
        let bounds = self.bounds.get();
        (f32::from(bounds.size.width), f32::from(bounds.size.height))
    }

    /// The picture's size at zoom 1: vectors fill the window; bitmaps fit
    /// without enlarging past their own pixels.
    fn fitted(&self, scale: f32) -> (f32, f32) {
        fit_size(self.canvas_size(), self.natural, self.vector(), scale)
    }

    fn actual_zoom(&self, scale: f32) -> f32 {
        let (fitted, _) = self.fitted(scale);
        let device = if self.vector() { self.natural.0 } else { self.natural.0 / scale.max(1.0) };
        if fitted > 1.0 { (device / fitted).clamp(MIN_ZOOM, MAX_ZOOM) } else { 2.0 }
    }

    fn percent(&self, scale: f32) -> String {
        let (fitted, _) = self.fitted(scale);
        let natural = if self.vector() { self.natural.0 } else { self.natural.0 / scale.max(1.0) };
        format!("{:.0}%", self.zoom * fitted / natural.max(1.0) * 100.0)
    }

    fn wake(&mut self, cx: &mut Context<Self>) {
        self.active_at = Instant::now();
        cx.notify();
    }

    /// Zoom to `value` keeping the canvas point `focal` still.
    fn zoom_at(&mut self, value: f32, focal: Option<Point<Pixels>>) {
        let value = value.clamp(MIN_ZOOM, MAX_ZOOM);
        let ratio = value / self.zoom;
        self.zoom = value;
        let bounds = self.bounds.get();
        let (dx, dy) = match focal {
            Some(at) => (f32::from(at.x - bounds.center().x), f32::from(at.y - bounds.center().y)),
            None => (0.0, 0.0),
        };
        self.pan = point(dx - (dx - self.pan.x) * ratio, dy - (dy - self.pan.y) * ratio);
    }

    /// Spring to `value` (about `focal`), or back to fit and centre.
    fn animate_to(&mut self, value: f32, focal: Option<Point<Pixels>>, fit: bool, cx: &mut Context<Self>) {
        let from = (self.zoom, self.pan);
        let (zoom, pan) = (self.zoom, self.pan);
        if fit {
            self.zoom = 1.0;
            self.pan = point(0.0, 0.0);
        } else {
            self.zoom_at(value, focal);
        }
        let to = (self.zoom, self.pan);
        self.zoom = zoom;
        self.pan = pan;
        if crate::theme::expressive() {
            self.spring = Some(Spring { start: Instant::now(), from, to });
        } else {
            self.zoom = to.0;
            self.pan = to.1;
        }
        self.wake(cx);
    }

    fn step(&mut self, window: &mut Window) {
        if let Some((start, from, to)) = self.fade_anim {
            let duration = if to > from { 0.18 } else { 0.26 };
            let t = (start.elapsed().as_secs_f32() / duration).clamp(0.0, 1.0);
            let eased = if to > from { crate::motion::emphasized_decelerate(t) } else { t * t };
            self.fade = from + (to - from) * eased;
            if t >= 1.0 {
                self.fade = to;
                self.fade_anim = None;
            } else {
                window.request_animation_frame();
            }
        }
        let Some(spring) = &self.spring else { return };
        let t = spring.start.elapsed().as_secs_f32() / SPRING.as_secs_f32();
        if t >= 1.0 {
            (self.zoom, self.pan) = spring.to;
            self.spring = None;
            return;
        }
        let k = crate::motion::spring(t);
        let mix = |a: f32, b: f32| a + (b - a) * k;
        self.zoom = mix(spring.from.0, spring.to.0).clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = point(mix(spring.from.1.x, spring.to.1.x), mix(spring.from.1.y, spring.to.1.y));
        window.request_animation_frame();
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        self.animate_to(1.0, None, true, cx);
    }

    fn actual(&mut self, focal: Option<Point<Pixels>>, window: &Window, cx: &mut Context<Self>) {
        let target = self.actual_zoom(window.scale_factor());
        self.animate_to(target, focal, false, cx);
    }

    fn pan_by(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        self.spring = None;
        self.pan = point(self.pan.x + dx, self.pan.y + dy);
        self.wake(cx);
    }

    /// A vector drawn again at the zoom it is shown at, once it settles.
    fn want_detail(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(svg) = self.view.svg.clone() else { return };
        if self.spring.is_some() || self.bounds.get().size.width < px(40.0) {
            return;
        }
        let scale = window.scale_factor();
        let (w, h) = self.fitted(scale);
        let pass = self.view.pass;
        // A file opened on its own has no raster yet: without one, panning
        // and zooming out would leave holes around the redrawn part.
        if self.image.is_none() && self.base_task.is_none() {
            if let Some(raster) = crate::crisp::plan((f64::from(w * scale), f64::from(h * scale)), [0.0, 0.0, 1.0, 1.0]) {
                let svg = svg.clone();
                self.base_task = Some(cx.spawn(async move |this, cx| {
                    let image = cx.background_executor().spawn(async move { crate::crisp::render(&svg.text, raster, pass) }).await;
                    let _ = this.update(cx, |viewer, cx| {
                        viewer.image = image;
                        cx.notify();
                    });
                }));
            }
        }
        let (w, h) = (w * self.zoom, h * self.zoom);
        let shown = shown_part(self.canvas_size(), (w, h), (self.pan.x, self.pan.y));
        let full = (f64::from(w * scale), f64::from(h * scale));
        if self.wanted.is_some_and(|raster| raster.covers(full, shown)) {
            return;
        }
        let Some(raster) = crate::crisp::plan(full, shown) else { return };
        self.wanted = Some(raster);
        // Replacing the task drops the obsolete timer and its result, so
        // nothing is drawn during a continuous zoom.
        self.detail_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(140)).await;
            let image = cx.background_executor().spawn(async move { crate::crisp::render(&svg.text, raster, pass) }).await;
            let _ = this.update(cx, |viewer, cx| {
                if let Some(image) = image.filter(|_| viewer.wanted == Some(raster)) {
                    viewer.detail = Some(Sharp { raster, image });
                    cx.notify();
                }
            });
        }));
    }

    /// The picture as PNG bytes: the file itself when it is one, else drawn.
    fn png(&self) -> Option<Vec<u8>> {
        picture_png(&self.view, self.image.as_ref(), self.natural, self.palette.surface)
    }

    /// The Copy button (GTK's `copy_now`): the one choice at once, or a
    /// menu of them at `at`.
    fn copy(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        match choices(&self.view, self.image.as_ref())[..] {
            [only] => self.copy_as(only, cx),
            _ => self.open_menu(at, cx),
        }
    }

    fn open_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag = None;
        self.menu = Some(at);
        self.wake(cx);
    }

    fn escape(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            self.wake(cx);
        } else {
            cx.emit(ViewerEvent::Close);
        }
    }

    fn copy_as(&mut self, what: CopyAs, cx: &mut Context<Self>) {
        let message = if copy_to_clipboard(&self.view, self.image.as_ref(), self.natural, self.palette.surface, what, cx) {
            "Copied"
        } else {
            "Could not copy the picture."
        };
        cx.emit(ViewerEvent::Notify(tr(message).to_owned()));
    }

    /// Save a copy…: the picture's own file, or a PNG of it.
    fn save(&mut self, cx: &mut Context<Self>) {
        let (extension, bytes) = match self.view.path.as_ref().and_then(|path| Some((path.extension()?.to_string_lossy().to_lowercase(), std::fs::read(path).ok()?))) {
            Some(found) => found,
            None => match self.png() {
                Some(bytes) => ("png".to_owned(), bytes),
                None => return cx.emit(ViewerEvent::Notify(tr("Could not save the picture.").to_owned())),
            },
        };
        let stem: String = self.view.title.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '-' }).collect::<String>().trim().chars().take(60).collect();
        let stem = if stem.is_empty() { tr("Picture").to_owned() } else { stem };
        let directory = self.view.path.as_ref().and_then(|path| path.parent().map(PathBuf::from)).or_else(|| std::env::var_os("HOME").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."));
        let chosen = cx.prompt_for_new_path(&directory, Some(&format!("{stem}.{extension}")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else { return };
            let saved = std::fs::write(&path, &bytes).is_ok();
            let _ = this.update(cx, |_, cx| cx.emit(ViewerEvent::Notify(tr(if saved { "Saved" } else { "Could not save the picture." }).to_owned())));
        })
        .detach();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let step = if event.keystroke.modifiers.shift { 240.0 } else { 60.0 };
        match event.keystroke.key.as_str() {
            "escape" => self.escape(cx),
            // The keypad's "add" and "subtract"; its digits and arrows
            // arrive as the main ones (GTK's `KP_*`).
            "+" | "=" | "add" => self.animate_to(self.zoom * 1.25, None, false, cx),
            "-" | "_" | "subtract" => self.animate_to(self.zoom / 1.25, None, false, cx),
            "0" => self.fit(cx),
            "1" => self.actual(None, window, cx),
            "left" => self.pan_by(step, 0.0, cx),
            "right" => self.pan_by(-step, 0.0, cx),
            "up" => self.pan_by(0.0, step, cx),
            "down" => self.pan_by(0.0, -step, cx),
            _ => return self.wake(cx),
        }
        cx.stop_propagation();
    }

    fn scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.spring = None;
        let zooming = event.modifiers.secondary(cx) || event.modifiers.control;
        match event.delta {
            // Two-finger touchpad movement pans; Ctrl zooms (a pinch arrives so).
            ScrollDelta::Pixels(delta) if !zooming => self.pan_by(f32::from(delta.x), f32::from(delta.y), cx),
            ScrollDelta::Pixels(delta) => {
                let value = self.zoom * (f32::from(delta.y) * 0.006).exp();
                self.zoom_at(value, Some(event.position));
                self.wake(cx);
            }
            ScrollDelta::Lines(delta) => {
                let value = self.zoom * wheel_factor(delta.y);
                self.zoom_at(value, Some(event.position));
                self.wake(cx);
            }
        }
        let _ = window;
    }

    fn pinch(&mut self, event: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        use gpui::TouchPhase::*;
        match event.phase {
            Started => {
                self.spring = None;
                self.pinch_start = Some((self.zoom, self.pan));
            }
            Moved if event.delta.is_finite() && event.delta != 0.0 => {
                self.spring = None;
                let (start, _) = *self.pinch_start.get_or_insert((self.zoom, self.pan));
                let value = crate::note_view::pinch_delta(start, self.zoom, event.delta);
                self.zoom_at(value, Some(event.position));
                self.wake(cx);
            }
            Cancelled => {
                if let Some((zoom, pan)) = self.pinch_start.take() {
                    self.zoom = zoom;
                    self.pan = pan;
                    self.wake(cx);
                }
            }
            Ended => self.pinch_start = None,
            _ => {}
        }
    }

    fn button(&self, id: &'static str, label: impl Into<SharedString>, icon: Option<&'static str>, on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let p = &self.palette;
        let label: SharedString = label.into();
        let mut button = div()
            .id(id)
            .named(gpui::Role::Button, label.clone())
            .flex_none()
            .h(px(40.0))
            .min_w(px(40.0))
            .ui_row()
            .items_center()
            .justify_center()
            .rounded_full()
            .text_color(p.text)
            .font_weight(FontWeight(600.0))
            .cursor_pointer()
            .hover(|style| style.bg(Palette::alpha(p.text, 0.09)))
            .active(|style| style.bg(Palette::alpha(p.primary, 0.24)))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on(this, window, cx)));
        button = match icon {
            Some(icon) => button.child(gpui::svg().path(SharedString::from(format!("icons/{icon}.svg"))).size(px(20.0)).text_color(p.text)),
            None => button.px(px(14.0)).child(label.clone()),
        };
        let tip = label.clone();
        button.tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(tip.clone(), 4.0)).into())
    }

    /// The copy choices (GTK's `popup_choices`): right-click on the picture,
    /// or the Copy button of a drawing.
    fn copy_menu(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let at = self.menu?;
        let p = &self.palette;
        let mut list = div()
            .id("viewer-menu")
            .role(gpui::Role::Menu)
            .occlude()
            .min_w(px(200.0))
            .p(px(6.0))
            .flex()
            .flex_col()
            .rounded(px(16.0))
            .border_1()
            .border_color(Palette::alpha(p.outline, 0.6))
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .text_color(p.text);
        for what in choices(&self.view, self.image.as_ref()) {
            list = list.child(
                div()
                    .id(SharedString::from(format!("viewer-menu-{what:?}")))
                    .named(gpui::Role::MenuItem, what.label())
                    .h(px(36.0))
                    .px(px(14.0))
                    .ui_row()
                    .items_center()
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .hover(|style| style.bg(Palette::alpha(p.text, 0.08)))
                    .child(what.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.menu = None;
                        this.copy_as(what, cx);
                        this.wake(cx);
                    })),
            );
        }
        let list = list.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let list = crate::glass::frosted(list, 16.0, p.surface_high, crate::glass::menu_alpha(p.dark)).shadow(Palette::drop_shadow(6.0, 20.0, 0.3));
        Some(gpui::deferred(gpui::anchored().position(at).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(2).into_any_element())
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.step(window);
        self.want_detail(window, cx);
        let p = self.palette.clone();
        let scale = window.scale_factor();
        let idle = !self.over_controls && self.drag.is_none() && self.menu.is_none() && self.active_at.elapsed() >= IDLE;
        let target_fade = if idle { 0.0 } else { 1.0 };
        if !crate::theme::expressive() {
            self.fade = target_fade;
            self.fade_anim = None;
        } else if self.fade_anim.map_or((self.fade - target_fade).abs() > 0.005, |(_, _, to)| (to - target_fade).abs() > 0.005) {
            self.fade_anim = Some((Instant::now(), self.fade, target_fade));
            window.request_animation_frame();
        }
        // One timer per viewer, independent of frame rate and pointer traffic.
        if !idle && !self.hide_scheduled && !self.over_controls && self.drag.is_none() && self.menu.is_none() {
            self.hide_scheduled = true;
            let wait = IDLE.saturating_sub(self.active_at.elapsed()) + Duration::from_millis(30);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |viewer, cx| { viewer.hide_scheduled = false; cx.notify(); });
            })
            .detach();
        }
        // Recoloured for the page (as Read), a diagram keeps the page's paper.
        let on_page = sits_on_page(self.vector(), self.view.pass.map(|look| look.mode));
        let backdrop = if on_page { p.surface } else { p.surface.blend(Palette::alpha(p.text, 0.045)) };
        let (image, detail, zoom, pan, bounds_cell) = (self.image.clone(), self.detail.clone(), self.zoom, self.pan, self.bounds.clone());
        let (natural, vector) = (self.natural, self.vector());
        let picture = canvas(
            move |area, window, _| {
                if bounds_cell.replace(area).size != area.size {
                    window.request_animation_frame();
                }
                fit_size((area.size.width.into(), area.size.height.into()), natural, vector, scale)
            },
            move |area, fitted, window, cx| {
                let (w, h) = (fitted.0 * zoom, fitted.1 * zoom);
                let origin = point(area.center().x - px(w / 2.0) + px(pan.x), area.center().y - px(h / 2.0) + px(pan.y));
                let placed = Bounds::new(origin, size(px(w), px(h)));
                window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                    let base = |window: &mut Window| {
                        let Some(image) = &image else { return };
                        // A GIF plays while the viewer shows it (`gif`).
                        let (image, frame) = crate::gif::shown(image);
                        let _ = window.paint_image(placed, placed, Default::default(), image, frame, false);
                    };
                    match &detail {
                        Some(sharp) => crate::crisp::paint(placed, sharp, px(0.0), window, base),
                        None => base(window),
                    }
                });
                crate::gif::pump(window, cx);
            },
        )
        .size_full();
        let fade = self.fade;
        let top = div()
            .id("viewer-top")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .pb(px(26.0))
            .ui_padding(px(18.0), px(10.0))
            // macOS: clear of the window buttons and centred on them, as the
            // header is (main.rs puts them 22 px in, 30 px down).
            .when(cfg!(target_os = "macos"), |d| d.pt(px(15.0)).pl(px(MAC_BUTTONS)))
            .when(!cfg!(target_os = "macos"), |d| d.pt(px(8.0)))
            .ui_row()
            .items_center()
            .justify_between()
            .opacity(fade)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .bg(gpui::linear_gradient(180.0, gpui::linear_color_stop(Palette::alpha(p.surface, 0.82), 0.0), gpui::linear_color_stop(Palette::alpha(p.surface, 0.0), 1.0)))
            .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight(600.0)).text_color(Palette::alpha(p.text, 0.86)).max_w(px(640.0)).truncate().child(self.view.title.clone()))
            .child(
                div()
                    .id("viewer-close")
                    .named(gpui::Role::Button, tr("Close (Esc)"))
                    .flex_none()
                    .size(px(44.0))
                    .rounded(px(8.0))
                    .ui_row()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(Palette::alpha(p.text, 0.09)))
                    .child(gpui::svg().path("icons/X.svg").size(px(20.0)).text_color(p.text))
                    .tooltip(|_, cx| cx.new(|_| crate::tooltip::Tooltip(tr("Close (Esc)").into(), 4.0)).into())
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ViewerEvent::Close))),
            )
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                this.over_controls = *over;
                this.wake(cx);
            }));
        let divider = || div().w(px(1.0)).h(px(24.0)).mx(px(4.0)).bg(Palette::alpha(p.text, 0.16));
        let controls = div()
            .id("viewer-controls")
            .max_w(gpui::relative(0.96))
            .flex_wrap()
            .justify_center()
            .ui_row()
            .items_center()
            .gap(px(4.0))
            .px(px(6.0))
            .py(px(4.0))
            .rounded(px(26.0))
            .border_1()
            .border_color(Palette::alpha(p.text, 0.14))
            .opacity(fade)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.button("viewer-out", tr("Zoom out (−)"), Some("Minus"), |this, _, cx| this.animate_to(this.zoom / 1.25, None, false, cx), cx))
            .child(div().min_w(px(56.0)).ui_row().justify_center().text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight(600.0)).child(self.percent(scale)))
            .child(self.button("viewer-in", tr("Zoom in (+)"), Some("Plus"), |this, _, cx| this.animate_to(this.zoom * 1.25, None, false, cx), cx))
            .child(divider())
            .child(self.button("viewer-fit", tr("Fit"), None, |this, _, cx| this.fit(cx), cx))
            .child(self.button("viewer-actual", "1:1", None, |this, window, cx| this.actual(None, window, cx), cx))
            .child(divider())
            .map(|d| {
                // A drawing shows every way to copy it.
                let ways = choices(&self.view, self.image.as_ref());
                if ways.len() < 2 {
                    return d.child(self.button("viewer-copy", tr("Copy picture"), Some("ContentCopy"), |this, window, cx| this.copy(window.mouse_position(), cx), cx));
                }
                let word = |text: &'static str| div().text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight(600.0)).child(text);
                d.child(word(tr("Copy")).pl(px(10.0)).pr(px(2.0)).text_color(Palette::alpha(p.text, 0.7)))
                    .children(ways.into_iter().map(|what| {
                        let (id, icon, name) = what.button();
                        self.button(id, what.label(), Some(icon), move |this, _, cx| this.copy_as(what, cx), cx).px(px(12.0)).gap(px(6.0)).child(word(name))
                    }))
                    .child(divider())
            })
            .child(self.button("viewer-save", tr("Save a copy…"), Some("DownloadSimple"), |this, _, cx| this.save(cx), cx))
            .when(self.editable, |d| {
                d.child(divider())
                    .child(self.button("viewer-replace", tr("Replace"), None, |_, _, cx| cx.emit(ViewerEvent::Edit("replace")), cx))
                    .child(self.button("viewer-remove", tr("Remove"), None, |_, _, cx| cx.emit(ViewerEvent::Edit("remove")), cx))
            })
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                this.over_controls = *over;
                this.wake(cx);
            }));
        let controls = crate::glass::frosted(controls, 26.0, p.surface_high, crate::glass::panel_alpha(p.dark))
            .shadow(Palette::drop_shadow(2.0, 8.0, 0.18))
            .fade(fade);
        div()
            .id("viewer")
            .track_focus(&self.focus)
            .key_context("Viewer")
            .on_action(cx.listener(|this, _: &CloseViewer, _, cx| this.escape(cx)))
            .occlude()
            .absolute()
            .inset_0()
            .bg(backdrop)
            .cursor(if self.drag.is_some() { gpui::CursorStyle::ClosedHand } else { gpui::CursorStyle::OpenHand })
            .capture_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(Self::scroll))
            .on_pinch(cx.listener(Self::pinch))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.pointer = Some(event.position);
                if let Some((start, pan)) = this.drag {
                    this.pan = point(pan.x + f32::from(event.position.x - start.x), pan.y + f32::from(event.position.y - start.y));
                }
                this.wake(cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.click_count == 2 {
                    // Double-click: in to actual size (or 2.5×) where clicked, or back to fit.
                    if this.zoom > 1.01 {
                        this.fit(cx);
                    } else {
                        let actual = this.actual_zoom(window.scale_factor());
                        let target = if actual > 1.05 { actual } else { 2.5 };
                        this.animate_to(target, Some(event.position), false, cx);
                    }
                    return;
                }
                // A click beside the menu only closes it.
                if this.menu.take().is_some() {
                    return this.wake(cx);
                }
                this.spring = None;
                this.drag = Some((event.position, this.pan));
                this.wake(cx);
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, _, cx| this.open_menu(event.position, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                this.drag = None;
                this.wake(cx);
            }))
            .child(picture)
            // An invisible control must not intercept the tap that wakes the viewer.
            .when(fade > 0.0, |d| {
                d.child(top)
                    .child(div().absolute().bottom(px(18.0)).left_0().right_0().ui_row().justify_center().child(controls))
            })
            .children(self.copy_menu(cx))
    }
}

/// A diagram recoloured onto the reading page's paper is shown on that paper;
/// photos, and drawings kept in their own colours, get a tinted backdrop
/// (GTK's `sits_on_page`).
fn sits_on_page(vector: bool, mode: Option<crate::media::Mode>) -> bool {
    vector && matches!(mode, Some(crate::media::Mode::Auto | crate::media::Mode::Monochrome))
}

#[test]
fn only_themed_drawings_sit_on_the_page() {
    use crate::media::Mode;
    assert!(sits_on_page(true, Some(Mode::Auto)));
    assert!(!sits_on_page(true, Some(Mode::Original)));
    assert!(!sits_on_page(true, None));
    assert!(!sits_on_page(false, Some(Mode::Auto)));
}

/// The fractions (left, top, right, bottom) in view of a picture `shown`
/// large, centred on the canvas and moved by `pan`.
fn shown_part(canvas: (f32, f32), shown: (f32, f32), pan: (f32, f32)) -> [f64; 4] {
    let side = |canvas: f32, shown: f32, pan: f32| {
        let start = (canvas - shown) / 2.0 + pan;
        let share = |at: f32| f64::from((at - start) / shown.max(1.0)).clamp(0.0, 1.0);
        (share(0.0), share(canvas))
    };
    let (x, y) = (side(canvas.0, shown.0, pan.0), side(canvas.1, shown.1, pan.1));
    [x.0, y.0, x.1, y.1]
}

#[test]
fn the_viewer_knows_which_part_of_a_picture_is_in_view() {
    assert_eq!(shown_part((800.0, 600.0), (400.0, 300.0), (0.0, 0.0)), [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(shown_part((800.0, 600.0), (1600.0, 1200.0), (0.0, 0.0)), [0.25, 0.25, 0.75, 0.75]);
    assert_eq!(shown_part((800.0, 600.0), (1600.0, 1200.0), (400.0, -300.0)), [0.0, 0.5, 0.5, 1.0]);
    let gone = shown_part((800.0, 600.0), (400.0, 300.0), (900.0, 0.0));
    assert_eq!((gone[0], gone[2]), (0.0, 0.0));
}

/// Compute from the current canvas, including the first frame after a resize.
fn fit_size(canvas: (f32, f32), natural: (f32, f32), vector: bool, scale: f32) -> (f32, f32) {
    let width = (canvas.0 - 2.0 * FIT_MARGIN).max(1.0);
    let height = (canvas.1 - 2.0 * FIT_MARGIN).max(1.0);
    let (w, h) = (natural.0.max(1.0), natural.1.max(1.0));
    let fit = (width / w).min(height / h);
    let fit = if vector { fit } else { fit.min(1.0 / scale.max(1.0)) };
    (w * fit, h * fit)
}

#[test]
fn vectors_fit_one_axis_without_clipping_or_distortion() {
    for viewport in [(360.0, 420.0), (634.0, 1072.0), (3840.0, 2160.0)] {
        for (w, h) in [(10.0, 12000.0), (4000.0, 20.0), (100.0, 100.0)] {
            let (x, y) = fit_size(viewport, (w, h), true, 2.0);
            let dx = viewport.0 - 2.0 * FIT_MARGIN - x;
            let dy = viewport.1 - 2.0 * FIT_MARGIN - y;
            assert!(dx >= -0.001 && dy >= -0.001 && dx.min(dy).abs() < 0.001);
            assert!((x * h / (y * w) - 1.0).abs() < 0.0001);
        }
    }
    assert_eq!(fit_size((1200.0, 800.0), (80.0, 40.0), false, 2.0), (40.0, 20.0));
}

/// A Linux wheel detent arrives as three lines. Keep it near a 16% step
/// and bound coalesced events before taking the exponential.
fn wheel_factor(lines: f32) -> f32 {
    (lines.clamp(-9.0, 9.0) * 0.05).exp()
}

#[test]
fn wheel_zoom_is_reversible_and_bounded() {
    assert!((1.15..1.17).contains(&wheel_factor(3.0)));
    assert!((wheel_factor(3.0) * wheel_factor(-3.0) - 1.0).abs() < 0.00001);
    assert!(wheel_factor(120.0) < 1.6);
}

/// Room the macOS window buttons take at the top left (main.rs places them).
const MAC_BUTTONS: f32 = 90.0;

/// A way to copy a picture (GTK's `media_copy::choices`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyAs {
    Source,
    Svg,
    Png,
    Gif,
    Image,
}

impl CopyAs {
    /// Its button in the viewer: id, icon and the word beside it.
    fn button(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Source => ("viewer-copy-source", "Code", tr("Source")),
            Self::Svg => ("viewer-copy-svg", "Polyline", "SVG"),
            Self::Png => ("viewer-copy-png", "Image", "PNG"),
            Self::Gif => ("viewer-copy-gif", "PlayArrow", "GIF"),
            Self::Image => ("viewer-copy-image", "Image", tr("Picture")),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Source => tr("Copy source"),
            Self::Svg => tr("Copy as SVG"),
            Self::Png => tr("Copy as PNG"),
            Self::Gif => tr("Copy GIF"),
            Self::Image => tr("Copy image"),
        }
    }
}

/// What a picture can be copied as, the plain picture last.
pub fn copy_choices(vector: bool, gif: bool) -> &'static [CopyAs] {
    match (vector, gif) {
        (true, _) => &[CopyAs::Svg, CopyAs::Png],
        (false, true) => &[CopyAs::Gif],
        (false, false) => &[CopyAs::Image],
    }
}

/// What `view` offers: a drawn block gives its source as well as the drawing.
pub fn choices(view: &Viewable, image: Option<&Arc<RenderImage>>) -> Vec<CopyAs> {
    match view.source {
        Some(_) if view.svg.is_some() => vec![CopyAs::Png, CopyAs::Svg, CopyAs::Source],
        Some(_) => vec![CopyAs::Source, CopyAs::Image],
        None => copy_choices(view.svg.is_some(), is_gif(view, image)).to_vec(),
    }
}

fn gif_file(view: &Viewable) -> Option<&PathBuf> {
    view.path.as_ref().filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gif")))
}

pub fn is_gif(view: &Viewable, image: Option<&Arc<RenderImage>>) -> bool {
    view.svg.is_none() && (gif_file(view).is_some() || image.is_some_and(crate::gif::known))
}

/// The clipboard entries for one choice. An SVG goes as text and as
/// `image/svg+xml`, a GIF keeps its frames. `crate::clipboard` puts them on
/// the clipboard.
pub fn clipboard_item(view: &Viewable, image: Option<&Arc<RenderImage>>, natural: (f32, f32), paper: gpui::Hsla, what: CopyAs) -> Option<gpui::ClipboardItem> {
    let picture = |format, bytes| gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(format, bytes));
    match what {
        CopyAs::Source => Some(gpui::ClipboardItem::new_string(view.source.as_ref()?.to_string())),
        CopyAs::Svg => {
            let text = view.svg.as_ref()?.text.to_string();
            let mut item = gpui::ClipboardItem::new_string(text.clone());
            item.entries.extend(picture(gpui::ImageFormat::Svg, text.into_bytes()).entries);
            Some(item)
        }
        CopyAs::Gif => {
            let bytes = match gif_file(view) {
                Some(path) => std::fs::read(path).ok()?,
                None => crate::gif::source_bytes(image?)?,
            };
            Some(picture(gpui::ImageFormat::Gif, bytes))
        }
        CopyAs::Png | CopyAs::Image => Some(picture(gpui::ImageFormat::Png, picture_png(view, image, natural, paper)?)),
    }
}

/// Copies a picture as `what`; `false` if it could not be. Where the copy is
/// served here, an SVG or GIF also goes as a PNG, which clipboard histories
/// and most apps take.
pub fn copy_to_clipboard(view: &Viewable, image: Option<&Arc<RenderImage>>, natural: (f32, f32), paper: gpui::Hsla, what: CopyAs, cx: &mut gpui::App) -> bool {
    let Some(mut item) = clipboard_item(view, image, natural, paper, what) else { return false };
    if matches!(what, CopyAs::Svg | CopyAs::Gif) && crate::clipboard::served_here() {
        if let Some(png) = picture_png(view, image, natural, paper) {
            item.entries.extend(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(gpui::ImageFormat::Png, png)).entries);
        }
    }
    crate::clipboard::copy(item, None, cx)
}

/// Straight-alpha RGBA laid over an opaque `paper`, so a drawing themed for
/// a dark page stays visible when pasted onto white (GTK's `on_paper`).
fn on_paper(rgba: &mut [u8], paper: [u8; 3]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        for channel in 0..3 {
            pixel[channel] = ((u32::from(pixel[channel]) * alpha + u32::from(paper[channel]) * (255 - alpha)) / 255) as u8;
        }
        pixel[3] = 255;
    }
}

fn encode_png(buffer: &image::RgbaImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    buffer.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// A picture as PNG bytes: an SVG drawn at twice its size on `paper`, or
/// the picture's own pixels (for Copy picture here and in the note's
/// right-click menu, and Save a copy).
pub fn picture_png(view: &Viewable, image: Option<&Arc<RenderImage>>, natural: (f32, f32), paper: gpui::Hsla) -> Option<Vec<u8>> {
    if let Some(svg) = &view.svg {
        let natural = if natural.0 > 0.0 { natural } else { (svg.natural.0 as f32, svg.natural.1 as f32) };
        // Twice its size, but no more than a large screen shows.
        let scale = (4096.0 / f64::from(natural.0.max(natural.1)).max(1.0)).min(2.0);
        let (w, h) = (f64::from(natural.0) * scale, f64::from(natural.1) * scale);
        let png = crate::render_cache::svg_png(&svg.text, (w, h), 1.0)?;
        let mut drawn = image::load_from_memory(&png.png).ok()?.into_rgba8();
        on_paper(&mut drawn, Palette::bytes(paper));
        return encode_png(&drawn);
    }
    let image = crate::pictures::full(image?);
    let size = image.size(0);
    let mut rgba = image.as_bytes(0)?.to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    encode_png(&image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, rgba)?)
}

#[test]
fn copy_choices_follow_the_picture_and_png_sits_on_paper() {
    assert_eq!(copy_choices(true, false), [CopyAs::Svg, CopyAs::Png]);
    assert_eq!(copy_choices(false, true), [CopyAs::Gif]);
    assert_eq!(copy_choices(false, false), [CopyAs::Image]);
    let mut pixels = [0, 0, 0, 0, 10, 20, 30, 255, 200, 0, 0, 51];
    on_paper(&mut pixels, [100, 110, 120]);
    assert_eq!(pixels, [100, 110, 120, 255, 10, 20, 30, 255, 120, 88, 96, 255]);
}

#[test]
fn a_drawing_offers_png_svg_and_source_each_with_its_own_icon() {
    let palette = Palette::resolve(&serde_json::json!({}), true);
    let markdown = "```reze-steps\n# Tree\n\n## One\n\n~~~reze-tree\n{\"values\":[\"5\",\"3\"]}\n~~~\nWords.\n```\n";
    for presenting in [false, true] {
        let mut cx = crate::read::Context::new(&palette, 18.0, 1.0, None);
        cx.presenting = presenting;
        let mut page = crate::read::build(markdown, &mut cx);
        for _ in 0..3 {
            crate::render_cache::run_now(cx.take_jobs());
            page = crate::read::build(markdown, &mut cx);
        }
        let view = page.items.iter().find_map(|item| match &item.kind {
            crate::page::ItemKind::Figure { view: Some(view), .. } => Some(view.clone()),
            _ => None,
        }).expect("a diagram in a card opens in the viewer");
        let ways = choices(&view, None);
        assert_eq!(ways, [CopyAs::Png, CopyAs::Svg, CopyAs::Source]);
        let icons: std::collections::HashSet<_> = ways.iter().map(|what| what.button().1).collect();
        assert_eq!(icons.len(), 3);
        for what in ways {
            assert!(clipboard_item(&view, None, (0.0, 0.0), palette.surface, what).is_some(), "{what:?}");
        }
    }
}
