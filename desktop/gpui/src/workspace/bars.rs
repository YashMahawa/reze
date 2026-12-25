//! The two bars above the note: window controls, open buttons and tabs; then
//! the mode group, editing actions, zoom and what acts on the whole note.

use gpui::prelude::*;
use gpui::{div, px, AnyElement, App, ClickEvent, Context, FontWeight, MouseButton, Window};

use super::Workspace;
use crate::a11y::Named;
use crate::connected;
use crate::focus_ring::KeyFocus;
use crate::i18n::{tr, UiLayout};
use crate::note_view::Mode;
use crate::palette::Palette;

pub(super) const WINDOW_BAR: f32 = 56.0;
pub(super) const TOOL_BAR: f32 = 58.0;

/// What a window `width` wide has room for; the rest is in More.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BarLayout {
    /// Open folder and Open note, and Settings, in the window bar.
    pub open: bool,
    pub open_label: bool,
    pub slider: bool,
    pub export_label: bool,
    /// Fix LaTeX and Share.
    pub actions: bool,
    pub history: bool,
    pub find: bool,
    pub lock: bool,
    pub save: bool,
    pub fullscreen: bool,
    pub wide_modes: bool,
}

impl BarLayout {
    pub(super) fn for_width(width: f32, scale: f32) -> Self {
        let width = width / scale;
        Self {
            open: width >= 560.0,
            open_label: width >= 900.0,
            slider: width >= 1060.0,
            export_label: width >= 1140.0,
            actions: width >= 900.0,
            history: width >= 760.0,
            find: width >= 660.0,
            lock: width >= 660.0,
            save: width >= 610.0,
            fullscreen: width >= 420.0,
            wide_modes: width >= 930.0,
        }
    }

    /// The width steps assume short mode names and no formatting button.
    /// Where the tool bar still needs more than the window has (about 760
    /// px wide, or longer translations), move more of it into More rather
    /// than clipping the mode group. `modes` is the group's drawn width,
    /// `writing` whether the formatting button shows, `percent` the zoom
    /// field's width.
    pub(super) fn fit(mut self, width: f32, modes: f32, writing: bool, percent: f32) -> Self {
        const BUTTON: f32 = 44.0;
        const GAP: f32 = 4.0;
        let needed = |layout: &Self| {
            let buttons = [
                layout.history, layout.history, layout.save, layout.save && writing, layout.fullscreen,
                layout.lock, layout.find, layout.actions, layout.actions, true, true,
            ];
            let buttons = buttons.into_iter().filter(|shown| *shown).count() as f32;
            let mut needed = 20.0 + modes + percent + buttons * (BUTTON + GAP) + 2.0 * GAP;
            if layout.wide_modes {
                needed += 8.0 + GAP;
            }
            if layout.slider {
                needed += 150.0 + 5.0;
            }
            if layout.lock {
                needed += 17.0 + GAP;
            }
            if layout.export_label {
                needed += 60.0;
            }
            needed
        };
        if needed(&self) > width {
            self.history = false;
        }
        if needed(&self) > width {
            self.lock = false;
        }
        if needed(&self) > width {
            self.find = false;
        }
        self
    }
}

fn divider(p: &Palette) -> gpui::Div {
    div().flex_none().w(px(1.0)).h(px(20.0)).mx(px(8.0)).bg(p.outline)
}

impl Workspace {
    pub(super) fn top_bars(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = f32::from(window.viewport_size().width);
        let layout = BarLayout::for_width(width, crate::theme::text_scale() as f32);
        let shown = self.current().map(|view| view.read(cx).mode);
        let allow_split = Mode::split_fits(width, crate::theme::text_scale() as f32);
        let padding = if layout.wide_modes { 16.0 } else { 10.0 };
        let font = gpui::Font { weight: FontWeight(600.0), ..window.text_style().font() };
        let size = crate::theme::ui(crate::theme::LABEL);
        let modes: f32 = Mode::ALL
            .into_iter()
            .filter(|each| allow_split || *each != Mode::Split)
            .map(|each| {
                let label: gpui::SharedString = tr(each.label()).into();
                let run = gpui::TextRun { len: label.len(), font: font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
                f32::from(window.text_system().shape_line(label, size, &[run], None).width) + 2.0 * padding + connected::GAP
            })
            .sum();
        // The active mode of a wide group is padded 3 px more a side.
        let modes = modes + if layout.wide_modes { 6.0 } else { 0.0 };
        let writing = shown.is_some_and(|mode| mode.visible(allow_split) != Mode::Read);
        let percent = f32::from(crate::theme::ui(if layout.wide_modes { 62.0 } else { 54.0 }));
        let layout = layout.fit(width, modes, writing, percent);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.window_bar(layout, window, cx))
            .child(self.tool_bar(layout, width, cx))
            .into_any_element()
    }

    fn window_bar(&mut self, layout: BarLayout, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let mac = cfg!(target_os = "macos");
        let slide = self.slide;
        let buttons = || div().flex_none().ui_row().items_center().gap(px(4.0)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let left = buttons()
            .child(crate::chrome::icon_button_with(
                "sidebar",
                tr("Workspace folders"),
                &p,
                crate::sidebar_icon::element(slide, p.text),
                crate::chrome::act(cx, |this, _, cx| {
                    this.set_sidebar(!this.sidebar);
                    cx.notify();
                }),
            ))
            .when(layout.open, |d| {
                let open = crate::chrome::act(cx, |this: &mut Self, window, cx| this.open_dialog(window, cx));
                let d = d.child(crate::chrome::icon_button("open-folder", "FolderOpen", tr("Open folder"), &p, crate::chrome::act(cx, |this, window, cx| this.open_folder_dialog(window, cx))));
                let d = if layout.open_label {
                    d.child(crate::chrome::labeled_button("open-note", "File", tr("Open note"), &p, open))
                } else {
                    d.child(crate::chrome::icon_button("open-note", "File", tr("Open note"), &p, open))
                };
                d.child(divider(&p))
            });
        let right = buttons()
            .when(layout.open, |d| {
                d.child(crate::chrome::icon_button("settings", "GearSix", tr("Settings"), &p, crate::chrome::act(cx, |this, _, cx| {
                    this.settings_open = true;
                    cx.notify();
                })))
            })
            .when(!mac, |d| {
                let listed = cx.button_layout().map(|layout| {
                    let has = |wanted: gpui::WindowButton| layout.left.iter().chain(layout.right.iter()).flatten().any(|button| *button == wanted);
                    (has(gpui::WindowButton::Minimize), has(gpui::WindowButton::Maximize))
                });
                let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
                let (minimize, maximize) = crate::chrome::caption_buttons(listed, &desktop);
                let supported = window.window_controls();
                let (icon, label) = if window.is_maximized() { ("Restore", tr("Restore window")) } else { ("Maximize", tr("Maximize")) };
                d.when(minimize && supported.minimize, |d| d.child(crate::chrome::icon_button("minimize", "Minimize", tr("Minimize"), &p, |window: &mut Window, _: &mut App| window.minimize_window())))
                    .when(maximize && supported.maximize, |d| d.child(crate::chrome::icon_button("maximize", icon, label, &p, |window: &mut Window, _: &mut App| crate::chrome::toggle_maximized(window))))
                    .child(crate::chrome::icon_button("close", "X", tr("Close"), &p, crate::chrome::act(cx, |this, window, cx| this.close_window(window, cx))))
            });
        // Only empty space between button groups moves or zooms the window.
        let drag_space = div()
            .id("header-drag")
            .flex_1()
            .min_w(px(48.0))
            .h_full()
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
        div()
            .id("header")
            .flex_none()
            .ui_row()
            .items_center()
            .gap(px(4.0))
            .h(px(WINDOW_BAR))
            .pt(px(2.0))
            .px(px(10.0))
            // Room for the traffic lights.
            .when(mac, |d| d.pl(px(84.0)))
            .bg(crate::glass::chrome(p.surface_low, p.dark))
            .when_some(p.artwork.toolbar.as_ref(), |d, layer| d.child(layer.backdrop(p.surface_low)))
            .child(left)
            .child(self.tab_strip(window, cx))
            .child(drag_space)
            .child(right)
            .into_any_element()
    }

    fn tool_bar(&mut self, layout: BarLayout, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette.clone();
        let mode = self.current().map(|view| view.read(cx).mode).unwrap_or(Mode::Live);
        let allow_split = Mode::split_fits(width, crate::theme::text_scale() as f32);
        let shown_mode = mode.visible(allow_split);
        let number = |wanted: Mode| Mode::ALL.into_iter().position(|mode| mode == wanted).unwrap_or(0);
        let shown: Vec<Mode> = Mode::ALL.into_iter().filter(|each| allow_split || *each != Mode::Split).collect();
        let mut modes = div()
            .id("mode-strip")
            .role(gpui::Role::RadioGroup)
            .min_w(px(0.0))
            .overflow_x_scroll()
            .ui_row()
            .items_center()
            .gap(px(connected::GAP))
            .child(connected::ground(&self.mode_group, shown.iter().map(|mode| number(*mode)).collect(), number(shown_mode), p.secondary_container, p.primary));
        let count = shown.len();
        for (index, each) in shown.into_iter().enumerate() {
            let active = each == shown_mode;
            modes = modes.child(
                div()
                    .id(("mode", number(each)))
                    .flex_none()
                    .whitespace_nowrap()
                    .named(gpui::Role::RadioButton, tr(each.label()))
                    .aria_toggled(gpui::Toggled::from(active))
                    .h(px(44.0))
                    .px(px(if !layout.wide_modes { 10.0 } else if active { 19.0 } else { 16.0 }))
                    .ui_row()
                    .items_center()
                    .map(|d| if active { d.rounded_full() } else { connected::shaped(d, index, count) })
                    .text_size(crate::theme::ui(crate::theme::LABEL))
                    .font_weight(FontWeight(600.0))
                    .cursor_pointer()
                    // The ground is the group's, painted underneath.
                    .relative()
                    .child(connected::place(&self.mode_group, number(each)))
                    .text_color(if active { p.on_primary } else { p.text })
                    .when(!active, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.06))))
                    .child(tr(each.label()))
                    .key_focus_keeping(p.primary)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.set_mode(each, window, cx))),
            );
        }
        let locked = crate::reading::centered();
        let zoom = div()
            .flex_none()
            .ui_row()
            .items_center()
            .gap(px(5.0))
            // The component pads its track 8 px a side, so its box is that
            // much wider than the 150 px drawn.
            .when(layout.slider, |d| {
                d.child(div().w(px(150.0)).h(px(44.0)).child(div().w(px(166.0)).ml(px(-8.0)).child(
                    gpui_material_components::Slider::new("zoom-slider", "Zoom", &self.zoom_slider)
                        .show_stop_indicators(false)
                        .track_style(gpui_material_components::SliderTrackStyle { thickness: Some(px(20.0)), outer_radius: Some(px(10.0)), inner_radius: Some(px(3.0)), ..Default::default() })
                        .single_thumb_style(gpui_material_components::SliderThumbStyle { size: Some(gpui::size(px(6.0), px(36.0))), pressed_width: Some(px(4.0)), ..Default::default() }),
                )))
            })
            .child(
                // The editable percentage: type 40–300 and press Enter (or
                // leave the field); a double-click resets to 100 %.
                div()
                    .id("zoom-percent")
                    .named(gpui::Role::Group, tr("Zoom percentage"))
                    .h(px(44.0))
                    // Keep the slider still when the percentage changes digits.
                    .w(crate::theme::ui(if layout.wide_modes { 62.0 } else { 54.0 }))
                    .ui_row()
                    .items_center()
                    .relative()
                    .rounded(px(12.0))
                    .text_size(crate::theme::ui(crate::theme::LABEL))
                    .font_weight(FontWeight(600.0))
                    .hover(|s| s.bg(Palette::alpha(p.text, 0.06)))
                    .tooltip(|_, cx| cx.new(|_| crate::tooltip::Tooltip(tr("Zoom percentage").into(), 4.0)).into())
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        if event.click_count >= 2 {
                            this.zoom_reset(window, cx);
                        }
                    }))
                    .child(self.zoom_field.clone())
                    .child(crate::focus_ring::field(&self.zoom_field, 12.0, cx)),
            );
        let export = crate::chrome::act(cx, |this: &mut Self, window, cx| this.export_pdf(window, cx));
        div()
            .flex_none()
            .ui_row()
            .items_center()
            .gap(px(4.0))
            .h(px(TOOL_BAR))
            .pb(px(4.0))
            .px(px(10.0))
            .bg(crate::glass::chrome(Palette::alpha(p.surface_low, 1.0), p.dark))
            .border_b_1()
            .border_color(Palette::alpha(p.outline, 0.5))
            .child(modes)
            .when(layout.wide_modes, |d| d.child(div().flex_none().w(px(8.0))))
            .when(layout.history, |d| {
                d.child(crate::chrome::icon_button("undo", "Undo", tr("Undo"), &p, crate::chrome::act(cx, |this, _, cx| this.undo(cx))))
                    .child(crate::chrome::icon_button("redo", "Redo", tr("Redo"), &p, crate::chrome::act(cx, |this, _, cx| this.redo(cx))))
            })
            .when(layout.save, |d| d.child(crate::chrome::icon_button("save", "FloppyDisk", tr("Save note"), &p, crate::chrome::act(cx, |this, window, cx| this.save(window, cx)))))
            // The formatting buttons' switch: only where a note is written.
            .when(layout.save && shown_mode != Mode::Read && self.current().is_some(), |d| {
                let on = crate::settings::format_buttons();
                let label = tr(if on { "Hide formatting buttons" } else { "Show formatting buttons" });
                let button = gpui_material_components::button_composition::ButtonPart::new("format-toggle", label, px(44.0))
                    .height(px(44.0))
                    .variant(if on { gpui_material_components::ButtonVariant::Filled } else { gpui_material_components::ButtonVariant::Text })
                    .colors(gpui_material_components::ButtonColors { container: on.then_some(p.secondary_container), content: Some(if on { p.on_secondary_container } else { p.text }), ..Default::default() })
                    .icon(crate::chrome::icon("FormatA", 24.0).text_color(if on { p.on_secondary_container } else { p.text }))
                    .on_activate(crate::chrome::act(cx, |this: &mut Self, window, cx| this.toggle_format_bar(window, cx)));
                let tip: gpui::SharedString = format!("{label} ({})", crate::note_view::dock::toggle_keys()).into();
                d.child(div().id("format-toggle-tip").flex_none().child(button).tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(tip.clone(), 4.0)).into()))
            })
            .child(div().flex_1().min_w(px(0.0)))
            .child(zoom)
            .when(layout.fullscreen, |d| d.child(crate::chrome::icon_button("fullscreen", "Fullscreen", tr("Study fullscreen (F11)"), &p, |window: &mut Window, _: &mut App| window.toggle_fullscreen())))
            .when(layout.lock, |d| {
                d.child(crate::chrome::toggle_button(
                    "center-lock",
                    if locked { "Lock" } else { "LockOpen" },
                    tr(if locked { "Centre locked · click to allow horizontal movement" } else { "Lock document to centre" }),
                    &p,
                    locked,
                    crate::chrome::act(cx, move |this, window, cx| {
                        let _ = crate::theme::save("centerLock", serde_json::json!(!locked));
                        this.settings_changed(window, cx);
                    }),
                ))
                .child(divider(&p))
            })
            .when(layout.find, |d| d.child(crate::chrome::icon_button("find", "MagnifyingGlass", tr("Find in note"), &p, crate::chrome::act(cx, |this, window, cx| this.open_find(false, window, cx)))))
            .when(layout.actions, |d| {
                let label = if self.repairable { "Fix LaTeX" } else { crate::repair_panel::NOTHING_TO_FIX };
                d.child(crate::chrome::icon_button_enabled("repair", "Wrench", tr(label), &p, self.repairable, crate::chrome::act(cx, |this, window, cx| this.open_repairs(window, cx))))
                    .child(crate::chrome::icon_button("share", "ShareNetwork", tr("Share note"), &p, crate::chrome::act(cx, |this, window, cx| this.open_export(true, window, cx))))
            })
            .child(if layout.export_label {
                crate::chrome::tonal_button("export", "Export", tr("Export"), &p, export).into_any_element()
            } else {
                crate::chrome::toggle_button("export", "Export", tr("Export"), &p, true, export).into_any_element()
            })
            .child(self.more_button(&p, layout, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_window_moves_actions_into_more() {
        let wide = BarLayout::for_width(1440.0, 1.0);
        assert!(wide.open && wide.slider && wide.export_label && wide.actions && wide.history && wide.lock);
        let narrow = BarLayout::for_width(360.0, 1.0);
        assert!(!narrow.open && !narrow.history && !narrow.find && !narrow.save && !narrow.lock && !narrow.fullscreen);
        // A tool bar that would squeeze the mode group gives up undo and redo.
        let tight = BarLayout::for_width(760.0, 1.0).fit(760.0, 250.0, true, 54.0);
        assert!(!tight.history && tight.lock && tight.save);
        assert_eq!(BarLayout::for_width(1440.0, 1.0).fit(1440.0, 300.0, true, 62.0), wide);
        // Larger interface text makes every step come sooner.
        assert!(!BarLayout::for_width(1200.0, 1.5).slider);
    }
}
