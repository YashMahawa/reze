//! Settings, as GTK's dialog: pages on the left (Appearance, Reading,
//! Writing, Language, Accessibility, Python, Updates, Storage, AI agents,
//! Keyboard shortcuts, About) and the chosen page's cards on the right.
//! Choices are written to the shared settings file, so the GTK and AppKit
//! apps see them too.

use crate::a11y::Named;
use crate::focus_ring::KeyFocus;
use crate::i18n::UiLayout;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{div, px, Animation, AnimationExt, AnyElement, ClickEvent, Context, Div, FontWeight, SharedString, Window};
use serde_json::{json, Value};

use crate::motion;
use crate::palette::Palette;
use crate::switch_row::SwitchRow;
use crate::workspace::Workspace;

pub const SHORTCUTS: usize = 9;
pub const ABOUT: usize = 11;

/// The pages as listed, by their number in `PAGES`.
const GROUPS: [(&str, &[usize]); 3] = [("Notes", &[0, 1, 2, 3, 4]), ("Tools", &[5, 8, 9]), ("App", &[6, 7, 10, 11])];

const PAGES: [(&str, &str); 12] = [
    ("Appearance", "Palette"),
    ("Reading", "MenuBook"),
    ("Writing", "EditNote"),
    ("Language", "Translate"),
    ("Accessibility", "Accessibility"),
    ("Python", "Code"),
    ("Updates", "DownloadSimple"),
    ("Storage", "HardDrive"),
    ("AI agents", "SmartToy"),
    ("Keyboard shortcuts", "Keyboard"),
    ("Battery", "Battery"),
    ("About", "Info"),
];

pub fn render(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let p = workspace.palette.clone();
    let page = workspace.settings_page();
    let compact = window.viewport_size().width < crate::theme::ui(900.0);
    let mut nav = div().id("settings-nav").overflow_y_scroll()
        .w(if compact { px(72.0) } else { crate::theme::ui(272.0) }).flex_none().h_full().flex().flex_col().gap(px(2.0)).p(px(if compact { 10.0 } else { 14.0 })).bg(p.surface_low)
        // The dialog clips squarely, so the pane rounds its own corners.
        .when(!crate::i18n::rtl(), |d| d.rounded_l(px(27.0)))
        .when(crate::i18n::rtl(), |d| d.rounded_r(px(27.0)));
    if !compact {
        nav = nav.child(div().flex_none().px(px(14.0)).pt(px(4.0)).text_size(crate::theme::ui(crate::theme::DISPLAY)).font_weight(FontWeight(800.0)).child(crate::i18n::tr("Settings")));
    }
    for (group, pages) in GROUPS {
        if !compact {
            nav = nav.child(div().flex_none().px(px(16.0)).pt(px(10.0)).pb(px(3.0)).text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight(700.0)).text_color(p.muted).child(crate::i18n::tr(group)));
        }
        for &index in pages {
            let (label, icon) = PAGES[index];
            let on = index == page;
            let title = crate::i18n::tr(label);
            nav = nav.child(
                div()
                    .id(("settings-page", index)).flex_none()
                    .named(gpui::Role::Tab, title)
                    .aria_selected(on)
                    .when(compact, |d| d.justify_center().tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(title.into(), 4.0)).into()))
                    .h(px(48.0))
                    .px(px(16.0))
                    .ui_row()
                    .items_center()
                    .gap(px(14.0))
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(crate::theme::ui(crate::theme::MENU))
                    .font_weight(FontWeight(if on { 700.0 } else { 500.0 }))
                    .when(on, |d| d.bg(p.secondary_container).text_color(p.on_secondary_container))
                    .when(!on, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.06))))
                    .child(crate::chrome::icon(icon, 24.0).flex_none().text_color(if on { p.on_secondary_container } else { p.muted }))
                    .when(!compact, |d| d.child(div().min_w(px(0.0)).truncate().child(title)))
                    .key_focus(p.primary)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_settings_page(index, cx))),
            );
        }
    }
    let content = match page {
        0 => appearance(&p, workspace, cx),
        1 => reading(&p, workspace, window, cx),
        2 => writing(&p, workspace, cx),
        3 => language(&p, workspace, cx),
        4 => accessibility(&p, workspace, cx),
        5 => python(&p, workspace, cx),
        6 => updates(&p, workspace, cx),
        7 => storage(&p, workspace, cx),
        8 => agents(&p, workspace, cx),
        SHORTCUTS => shortcuts(&p, workspace, cx),
        10 => battery(&p, workspace, window, cx),
        11 => about(&p),
        _ => section(&p, crate::i18n::tr("This page is being rebuilt for the GPUI app. Its choices are kept in the shared settings file, so the GTK app's values still apply."), Vec::new()),
    };
    let motion = crate::theme::expressive();
    let content = if motion {
        div().w_full().min_w(px(0.0)).child(content)
            .with_animation(("settings-page-in", page),
                Animation::new(Duration::from_millis(motion::SHORT)).with_easing(motion::emphasized_decelerate),
                |el, delta| el.opacity(0.45 + 0.55 * delta))
            .into_any_element()
    } else { content };
    let close = crate::chrome::icon_button("settings-close", "X", crate::i18n::tr("Close"), &p,
        crate::chrome::act(cx, |this, _, cx| this.close_settings(cx)));
    let title = || div().flex_none().ui_padding(px(0.0), px(56.0)).text_size(crate::theme::ui(crate::theme::DISPLAY)).font_weight(FontWeight(700.0)).child(crate::i18n::tr(PAGES[page].0));
    let dialog = div()
        .id("settings")
        .dialog(crate::i18n::tr("Settings"))
        .when(crate::i18n::rtl(), |d| d.text_right())
        .w(px(1062.0))
        // Tall enough for the whole list of pages, About included.
        .h(crate::theme::ui(808.0))
        .max_w(gpui::relative(0.94))
        .max_h(gpui::relative(0.92))
        .ui_row()
        .rounded(px(28.0))
        .border_1()
        .border_color(Palette::alpha(p.outline, 0.7))
        .overflow_hidden()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(nav)
        .child(
            div()
                .relative()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex().flex_col()
                .when(compact, |d| d.child(
                    div().flex_none().ui_row().items_center()
                        .ui_padding(px(18.0), px(68.0)).min_h(px(60.0))
                        .child(div().font_weight(FontWeight(650.0)).child(crate::i18n::tr("Settings"))),
                ))
                // The page's name stays put, the same size on every page, and
                // what scrolls passes under it, never under Close.
                .when(!compact, |d| d.child(div().flex_none().pt(px(26.0)).pb(px(9.0)).px(px(40.0)).child(title())))
                .child(
                    div().id(("settings-scroll", page))
                        .w_full().flex_1().min_h(px(0.0)).overflow_y_scroll().overflow_x_hidden()
                        .when(compact, |d| d.px(px(18.0)).pt(px(8.0)))
                        .when(!compact, |d| d.px(px(40.0)))
                        .pb(px(24.0))
                        .flex().flex_col().gap(px(9.0))
                        .when(compact, |d| d.child(title()))
                        .child(div().flex_none().w_full().min_w(px(0.0)).child(content)),
                )
                .child(div().absolute().top(px(if compact { 8.0 } else { 16.0 })).ui_end(px(16.0)).child(close)),
        );
    let dialog = if motion {
        dialog
            // Up to its place and a little past it.
            .with_animation("settings-in", Animation::new(Duration::from_millis(motion::MEDIUM)), |el, delta| {
                el.opacity(motion::emphasized_decelerate(delta)).mt(px(24.0 * (1.0 - motion::spring(delta))))
            })
            .into_any_element()
    } else { dialog.into_any_element() };
    let dialog = crate::glass::frosted(dialog, 28.0, p.surface, crate::glass::panel_alpha(p.dark)).shadow(Palette::drop_shadow(25.0, 50.0, 0.25));
    let scrimmed = div()
        .id("settings-scrim")
        .occlude()
        .absolute()
        .inset_0()
        .ui_row()
        .items_center()
        .justify_center()
        // macOS: the sheet stays below the window buttons in a small window,
        // with the same room underneath so it sits in the middle.
        .when(cfg!(target_os = "macos"), |d| d.py(px(44.0)))
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| this.close_settings(cx)))
        .child(dialog);
    crate::glass::frosted(scrimmed, 0.0, gpui::hsla(0.0, 0.0, 0.0, 0.32), 1.0).into_any_element()
}

fn section(p: &Palette, intro: &str, cards: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(9.0))
        .child(div().w_full().min_w(px(0.0)).text_color(p.muted).pb(px(6.0)).child(intro.to_owned()))
        .children(cards)
        .into_any_element()
}

/// A section's name over its cards.
fn heading(p: &Palette, text: &'static str) -> Div {
    div().pt(px(8.0)).px(px(6.0)).text_size(crate::theme::ui(crate::theme::BODY)).font_weight(FontWeight(700.0)).text_color(p.primary).child(text)
}

/// Settings rows as one segmented stack: round at its ends, 3 px apart.
struct Rows {
    palette: Palette,
    rows: Vec<AnyElement>,
}

impl Rows {
    fn new(p: &Palette) -> Self {
        Self { palette: p.clone(), rows: Vec::new() }
    }

    fn child(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    fn done(self) -> Div {
        let count = self.rows.len();
        let palette = self.palette;
        div().w_full().flex().flex_col().gap(px(3.0)).children(self.rows.into_iter().enumerate().map(|(index, row)| {
            let row = div().w_full().min_h(px(66.0)).flex().flex_col().justify_center().child(row);
            crate::export_dialog::carded(row, index, count, 18.0, &palette).bg(palette.surface_mid())
        }))
    }
}

/// A choice from a list: its name, and the value in a pill that opens it.
#[allow(clippy::too_many_arguments)]
fn choice(
    p: &Palette,
    workspace: &Workspace,
    id: &'static str,
    title: &'static str,
    options: Vec<(SharedString, SharedString)>,
    chosen: impl Into<SharedString>,
    pick: impl Fn(&mut Workspace, SharedString, &mut Window, &mut Context<Workspace>) + 'static,
    cx: &mut Context<Workspace>,
) -> Div {
    let weak = cx.entity().downgrade();
    let toggle: crate::dropdown::Toggle = std::rc::Rc::new(move |open, _, cx| {
        let _ = weak.update(cx, |this, cx| {
            this.open_choice = open.then_some(id);
            cx.notify();
        });
    });
    let weak = cx.entity().downgrade();
    let pick: crate::dropdown::Pick = std::rc::Rc::new(move |value, window, cx| {
        let _ = weak.update(cx, |this, cx| {
            pick(this, value, window, cx);
            cx.notify();
        });
    });
    let pill = crate::dropdown::Dropdown { id, title: title.into(), options: std::rc::Rc::new(options), chosen: chosen.into(), open: workspace.open_choice == Some(id), scroll: &workspace.choice_scroll, height: 40.0 }
        .element(p, toggle, pick);
    div()
        .ui_row()
        .items_center()
        .gap(px(14.0))
        .px(px(18.0))
        .py(px(8.0))
        .child(div().flex_1().min_w(px(0.0)).text_size(crate::theme::ui(crate::theme::BODY)).font_weight(FontWeight(600.0)).child(title))
        .child(pill)
}

/// A helper line inside a card, under its control (GTK's `settings::note`).
fn note(p: &Palette, text: &'static str) -> Div {
    div().px(px(20.0)).pb(px(16.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(text)
}

/// A settings tile inside a rounded card. Its own square `Surface` fill
/// would cut the card's corners (gpui clips to rectangles), so the card
/// shows through and only the rounded hover is painted.
pub(crate) trait InCard {
    fn in_card(self) -> Self;
}

macro_rules! in_card {
    ($($tile:ident),*) => {$(
        impl InCard for gpui_material_components::$tile {
            fn in_card(self) -> Self {
                use gpui_material_components::{ListItemColors, ListItemStateColors, ListVariant};
                let clear = ListItemStateColors { container: Some(gpui::transparent_black()), ..Default::default() };
                self.variant(ListVariant::Segmented).colors(ListItemColors { normal: clear, disabled: clear, ..Default::default() })
            }
        }
    )*};
}
in_card!(SliderTile);

fn card(p: &Palette, title: &str, body: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .px(px(18.0))
        .py(px(14.0))
        .rounded(px(18.0))
        .bg(p.surface_mid())
        .child(div().text_size(crate::theme::ui(crate::theme::BODY)).font_weight(FontWeight(600.0)).child(title.to_owned()))
        .child(body)
        .into_any_element()
}

fn save(key: &str, value: Value, cx: &mut Context<Workspace>, window_refresh: bool) {
    let _ = crate::theme::save(key, value);
    if window_refresh {
        // Every window reads the new choice.
        cx.notify();
    }
}

/// A connected group of exclusive choices: (words, whether chosen).
fn connected_choice(
    p: &Palette,
    group: crate::connected::State,
    id: &'static str,
    options: Vec<(&'static str, bool)>,
    pick: impl Fn(&mut Workspace, usize, &mut Window, &mut Context<Workspace>) + 'static,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let pick = std::rc::Rc::new(pick);
    let chosen = options.iter().position(|(_, on)| *on);
    let count = options.len();
    let mut row = div().w_full().ui_row().gap(px(crate::connected::GAP)).child(crate::connected::ground(
        &group,
        (0..options.len()).collect(),
        chosen.unwrap_or(usize::MAX),
        p.secondary_container,
        p.primary,
    ));
    for (index, (label, on)) in options.into_iter().enumerate() {
        let pick = pick.clone();
        row = row.child(
            div()
                .id((id, index))
                .named(gpui::Role::RadioButton, label)
                .aria_toggled(gpui::Toggled::from(on))
                .flex_1()
                .min_w(px(0.0))
                .px(px(8.0))
                .h(crate::theme::ui(44.0))
                .ui_row()
                .items_center()
                .justify_center()
                .relative()
                .map(|d| if on { d.rounded_full() } else { crate::connected::shaped(d, index, count) })
                .cursor_pointer()
                .font_weight(FontWeight(600.0))
                .when(on, |d| d.text_color(p.on_primary))
                .when(!on, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.07))))
                .child(crate::connected::place(&group, index))
                .child(div().min_w(px(0.0)).truncate().child(label))
                .key_focus(p.primary)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| pick(this, index, window, cx))),
        );
    }
    row.into_any_element()
}

fn segmented(p: &Palette, workspace: &mut Workspace, id: &'static str, options: &'static [(&'static str, &'static str)], chosen: &str, key: &'static str, cx: &mut Context<Workspace>) -> AnyElement {
    let shown = options.iter().map(|(value, label)| (crate::i18n::tr(label), *value == chosen)).collect();
    let group = workspace.group(id);
    connected_choice(p, group, id, shown, move |this, index, window, cx| {
        save(key, json!(options[index].0), cx, true);
        this.settings_changed(window, cx);
    }, cx)
}

fn appearance(p: &Palette, workspace: &mut Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let value = crate::theme::load();
    let scheme = crate::theme::chosen_scheme(&value).to_owned();
    let accent = crate::theme::accent(&value).to_owned();
    let custom_seed = crate::seed::seed_of(&accent);
    // A theme document chooses its own colours, as GTK greys the swatches.
    let themed = value["theme"]["variants"].is_object();
    let schemes = segmented(p, workspace, "scheme", &crate::theme::SCHEMES, &scheme, "scheme", cx);
    let fullscreen = segmented(p, workspace, "fullscreen-scheme", &crate::theme::SCHEMES, crate::theme::study_choice(&value), "fullscreen", cx);
    let mut swatches = div().ui_row().flex_wrap().gap(px(8.0)).when(themed, |d| d.opacity(0.42));
    for (index, (id, label)) in crate::theme::ACCENTS.iter().enumerate() {
        let on = if *id == "custom" { custom_seed.is_some() } else { *id == accent };
        let id = *id;
        let primary = p.primary;
        swatches = swatches.child(
            crate::theme_controls::swatch(id, on, p.dark, p)
                .id(("accent", index))
                .aria_toggled(gpui::Toggled::from(on))
                .named(gpui::Role::RadioButton, crate::i18n::tr(label))
                .key_focus(p.primary)
                .when(!themed, |d| d.cursor_pointer())
                .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(crate::i18n::tr(label).into(), 4.0)).into())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    if themed {
                        return;
                    }
                    let current = crate::theme::accent(&crate::theme::load()).to_owned();
                    let next = if id == "custom" {
                        if crate::seed::seed_of(&current).is_some() {
                            current.clone()
                        } else {
                            let rgba = primary.to_rgb();
                            let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
                            crate::seed::hex(crate::seed::near((channel(rgba.r) << 16) | (channel(rgba.g) << 8) | channel(rgba.b)))
                        }
                    } else {
                        id.to_owned()
                    };
                    if next != current {
                        let before = if crate::seed::seed_of(&current).is_some() { "custom" } else { current.as_str() };
                        crate::theme_controls::picked(id, before);
                        save("accent", json!(next), cx, true);
                        this.settings_changed(window, cx);
                        if crate::theme_controls::kind(id) == crate::theme_controls::Kind::Cat {
                            crate::theme_controls::meow();
                        }
                    } else {
                        cx.notify();
                    }
                })),
        );
    }
    let caption = crate::theme_controls::caption(&accent);
    let picker = custom_seed.filter(|_| !themed).map(|seed| workspace.seed_picker(seed, cx));
    let weak = cx.entity().downgrade();
    let motion_tile = Rows::new(p)
        .child(
            SwitchRow::new(p, "appearance-motion", crate::i18n::tr("Expressive motion"), crate::theme::motion_setting())
                .supporting(crate::i18n::tr("Springy transitions. Off when the desktop turns animations off."))
                .on_change(move |next, window, cx| {
                    let _ = crate::theme::set_expressive(next);
                    let _ = weak.update(cx, |this, cx| this.settings_changed(window, cx));
                }),
        )
        .done()
        .into_any_element();
    let colors = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(swatches)
        .child(div().text_color(p.muted).child(caption))
        .children(picker)
        .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(crate::i18n::tr(
            "Each color tints the whole app, paper included. System follows your desktop accent; multicolor palettes add a quiet background pattern.",
        )));
    let custom = custom_theme(p, workspace, &value, cx);
    let media = media_card(p, workspace, cx);
    section(
        p,
        crate::i18n::tr("System follows your desktop colors. Fullscreen can have a different theme."),
        vec![
            card(p, crate::i18n::tr("Workspace theme"), schemes),
            card(p, crate::i18n::tr("Fullscreen theme"), fullscreen),
            card(p, crate::i18n::tr("Theme color"), colors),
            motion_tile,
            custom,
            media,
        ],
    )
}

/// GTK's Custom theme: a preset or an imported theme document, which wins
/// over the theme colour, and the files to make one.
fn custom_theme(p: &Palette, workspace: &mut Workspace, value: &serde_json::Value, cx: &mut Context<Workspace>) -> AnyElement {
    let presets = crate::theme_controls::presets();
    let theme = &value["theme"];
    let active = theme.is_object() && theme["variants"].is_object();
    let mut options: Vec<(SharedString, SharedString)> = vec![("builtin".into(), crate::i18n::tr("Built-in appearance").into())];
    for (index, preset) in presets.iter().enumerate() {
        options.push((format!("preset-{index}").into(), crate::theme_controls::name(preset).to_owned().into()));
    }
    let chosen = if !active {
        "builtin".to_owned()
    } else if let Some(index) = presets.iter().position(|preset| preset == theme).filter(|_| value["themeId"].is_null()) {
        format!("preset-{index}")
    } else {
        // An imported theme shows as its own choice, as GTK's show_custom.
        options.push(("imported".into(), crate::theme_controls::name(theme).to_owned().into()));
        "imported".to_owned()
    };
    let tile = choice(p, workspace, "theme-preset", crate::i18n::tr("Theme preset"), options, chosen, move |this, id, window, cx| {
        let next = match id.as_ref() {
            "builtin" => serde_json::Value::Null,
            "imported" => return,
            other => other.strip_prefix("preset-").and_then(|n| n.parse::<usize>().ok()).and_then(|n| presets.get(n)).cloned().unwrap_or_default(),
        };
        this.choose_theme(next, None, window, cx);
    }, cx);
    let active_name = if active { crate::theme_controls::name(theme).to_owned() } else { crate::i18n::tr("Built-in appearance").to_owned() };
    let actions = div()
        .ui_row()
        .flex_wrap()
        .gap(px(8.0))
        .child(crate::chrome::text_button("theme-import", crate::i18n::tr("Import theme…"), p, crate::chrome::act(cx, |this, window, cx| this.import_theme(window, cx))))
        .child(crate::chrome::text_button("theme-export", crate::i18n::tr(if active { "Export theme…" } else { "Export template…" }), p, crate::chrome::act(cx, |this, window, cx| this.export_theme(window, cx))))
        .child(crate::chrome::text_button("theme-guide", crate::i18n::tr("Authoring guide"), p, crate::chrome::act(cx, |this, window, cx| this.open_theme_guide(window, cx))));
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(heading(p, crate::i18n::tr("Custom theme")))
        .child(
            Rows::new(p)
                .child(tile)
                .child(
                    div()
                        .px(px(18.0))
                        .py(px(14.0))
                        .flex()
                        .flex_col()
                        .child(div().text_size(crate::theme::ui(crate::theme::BODY)).font_weight(FontWeight(600.0)).child(crate::i18n::tr("Active theme")))
                        .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(active_name)),
                )
                .done(),
        )
        .children(crate::theme_shelf::list(p, workspace, value, cx))
        .child(actions)
        .into_any_element()
}

/// GTK's Images & diagrams: how pictures and diagrams meet the theme, as
/// two Material choice tiles kept in the same settings as GTK.
fn media_card(p: &Palette, workspace: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    use crate::media::Mode;
    let tile = |vector: bool, id: &'static str, title: &'static str, cx: &mut Context<Workspace>| {
        let options = Mode::CHOICES.iter().map(|(label, id)| (SharedString::from(*id), SharedString::from(crate::i18n::tr(label)))).collect();
        choice(p, workspace, id, title, options, crate::media::mode(vector).id().to_owned(), move |this, id, window, cx| {
            crate::media::set_mode(vector, Mode::read(&id));
            this.settings_changed(window, cx);
        }, cx)
    };
    let plots = [("Theme", "theme"), ("Original", "original")].map(|(label, id)| (SharedString::from(id), SharedString::from(crate::i18n::tr(label)))).to_vec();
    let plots = choice(p, workspace, "media-plots", crate::i18n::tr("Python plot appearance"), plots, if crate::media::plots_themed() { "theme" } else { "original" }.to_owned(), |this, id, window, cx| {
        crate::media::set_plots(id.as_ref() == "theme");
        this.settings_changed(window, cx);
    }, cx);
    let tiles = Rows::new(p)
        .child(tile(false, "media-images", crate::i18n::tr("Image appearance"), cx))
        .child(tile(true, "media-diagrams", crate::i18n::tr("Diagram appearance"), cx))
        .child(plots)
        .done();
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(9.0))
        .child(heading(p, crate::i18n::tr("Images & diagrams")))
        .child(div().px(px(6.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(
            crate::i18n::tr("Auto adapts neutral ink and paper, preserving readable colours. Theme monochrome recolours the whole image. Separation keeps original colours and adds a readable backing. Original files and PDF exports are unchanged."),
        ))
        .child(tiles)
        .into_any_element()
}

/// GTK's AI agents page, kept as its own view (it runs `reze agent` and
/// follows the tunnel).
fn agents(p: &Palette, workspace: &mut Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let page = workspace.agents_page.get_or_insert_with(|| cx.new(|cx| crate::agents_page::AgentsPage::new(p.clone(), cx))).clone();
    page.update(cx, |page, _| page.palette = p.clone());
    page.into_any_element()
}

/// GTK's Python page, kept as its own view (it discovers and runs pip).
fn python(p: &Palette, workspace: &mut Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let folder = workspace.folder_path();
    let page = workspace
        .python_page
        .get_or_insert_with(|| cx.new(|cx| crate::python_page::PythonPage::new(p.clone(), folder.clone(), cx)))
        .clone();
    page.update(cx, |page, cx| {
        page.palette = p.clone();
        // Another folder opened since: list its environments instead.
        page.set_folder(folder, cx);
    });
    page.into_any_element()
}

/// GTK's Updates page: the version, a check of the latest published
/// release, and its page. A copy that can also downloads and installs it.
fn updates(p: &Palette, workspace: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let (own, stage) = {
        let updater = workspace.updater.read(cx);
        (updater.target.is_some(), updater.stage.clone())
    };
    let checking = workspace.update_checking || stage == crate::updater::Stage::Checking;
    let check = crate::chrome::filled_button(
        "updates-check",
        "ArrowClockwise",
        if checking { crate::i18n::tr("Checking…") } else { crate::i18n::tr("Check for updates") },
        p,
        crate::chrome::act(cx, |this, _, cx| this.check_updates(cx)),
    );
    let open = crate::chrome::labeled_button("updates-open", "Export", crate::i18n::tr("Open latest release on GitHub"), p, |_, cx| {
        crate::links::open_url(crate::app_pages::RELEASES, cx);
    });
    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(div().ui_row().flex_wrap().gap(px(8.0)).child(check).child(open));
    if workspace.installation.duplicate {
        body = body.child(crate::i18n::tr("Reze is installed twice: by your package manager and as an AppImage in your home folder. The copy in your home folder runs instead of the package."));
    }
    if let Some(command) = workspace.installation.command {
        let copy = crate::chrome::labeled_button("updates-copy", "ContentCopy", crate::i18n::tr("Copy command"), p, move |_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(command.to_owned()));
        });
        body = body.child(div().ui_row().flex_wrap().gap(px(10.0)).child(command).child(copy));
    }
    if own {
        body = body.child(self_update(p, &workspace.updater, stage));
    } else if let Some(message) = workspace.update_message.clone() {
        body = body.child(div().pt(px(4.0)).child(message));
    }
    section(
        p,
        &if own {
            crate::i18n::tr("This copy updates itself: Reze downloads the new version, checks its signature and puts it in place.").to_owned()
        } else {
            crate::i18n::trf("Reze {version} (GPUI). Checking asks GitHub for the latest published release; nothing is downloaded or installed.", &[("version", env!("CARGO_PKG_VERSION"))])
        },
        vec![card(p, &crate::i18n::trf("Version {version}", &[("version", env!("CARGO_PKG_VERSION"))]), body)],
    )
}

/// A self-updating copy's part of the Updates page: the switch, where the
/// update stands, how far a download is, and the button for the next step.
fn self_update(p: &Palette, updater: &gpui::Entity<crate::updater::Updater>, stage: crate::updater::Stage) -> AnyElement {
    use crate::updater::Stage;
    let message = match &stage {
        Stage::Idle => None,
        Stage::Checking => Some(crate::i18n::tr("Asking GitHub for the latest release…").to_owned()),
        Stage::UpToDate => Some(crate::i18n::trf("You have the latest version ({version}).", &[("version", env!("CARGO_PKG_VERSION"))])),
        Stage::NoBuild(latest) => Some(crate::i18n::trf("Reze {latest} has no update for this build yet.", &[("latest", latest)])),
        Stage::Available(latest) => Some(crate::i18n::trf("Reze {latest} is available.", &[("latest", latest)])),
        Stage::Downloading(latest, percent) => Some(format!("{} {percent}%", crate::i18n::trf("Downloading Reze {latest}…", &[("latest", latest)]))),
        Stage::Paused(latest, percent) => Some(format!("{} {percent}%", crate::i18n::trf("Download of Reze {latest} paused.", &[("latest", latest)]))),
        Stage::Downloaded(latest) => Some(crate::i18n::trf("Reze {latest} is downloaded. Restart to install it.", &[("latest", latest)])),
        Stage::Failed(reason) => Some(reason.clone()),
    };
    let toggle = updater.clone();
    let mut column = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            SwitchRow::new(p, "updates-automatic", crate::i18n::tr("Download and install updates automatically"), crate::updater::auto_update())
                .supporting(crate::i18n::tr("A downloaded version is installed when you close Reze."))
                .on_change(move |on, _, cx| toggle.update(cx, |updater, cx| updater.set_auto_update(on, cx))),
        )
        .children(message.map(|message| div().child(message)));
    if let Stage::Downloading(_, percent) | Stage::Paused(_, percent) = &stage {
        column = column.child(
            gpui_material_components::LinearProgress::new("updates-progress", crate::i18n::tr("Download progress"))
                .value(f32::from(*percent) / 100.0),
        );
        let paused = matches!(stage, Stage::Paused(..));
        let updater = updater.clone();
        let label = if paused { crate::i18n::tr("Resume download") } else { crate::i18n::tr("Pause download") };
        let button = crate::chrome::filled_button("updates-pause", if paused { "PlayArrow" } else { "Pause" }, label, p, move |_, cx| {
            updater.update(cx, |updater, cx| if paused { updater.resume(cx) } else { updater.pause() });
        });
        column = column.child(div().ui_row().child(button));
    } else if matches!(stage, Stage::Available(_)) {
        let updater = updater.clone();
        let button = crate::chrome::filled_button("updates-download", "ArrowClockwise", crate::i18n::tr("Download update"), p, move |_, cx| {
            updater.update(cx, |updater, cx| updater.download(cx));
        });
        column = column.child(div().ui_row().child(button));
    } else if matches!(stage, Stage::Downloaded(_)) {
        let updater = updater.clone();
        let button = crate::chrome::filled_button("updates-restart", "ArrowClockwise", crate::i18n::tr("Install and restart"), p, move |_, cx| {
            updater.update(cx, |updater, cx| updater.restart(cx));
        });
        column = column.child(div().ui_row().child(button));
    }
    column.into_any_element()
}

/// GTK's Storage page: what the picture caches take, Clear cache, and a
/// breakdown of everything Reze keeps on request.
fn storage(p: &Palette, workspace: &mut Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    if workspace.storage_bytes.is_none() && !workspace.storage_measuring {
        workspace.measure_storage(false, cx);
    }
    let bytes = workspace.storage_bytes;
    let shown = workspace.storage_rows.is_some();
    let clear = if crate::app_pages::can_clear(bytes) {
        crate::chrome::filled_button("storage-clear", "X", crate::i18n::tr("Clear cache"), p, crate::chrome::act(cx, |this, _, cx| this.clear_storage(cx))).into_any_element()
    } else {
        // Nothing to clear: GTK greys the button out.
        div()
            .h(px(46.0))
            .px(px(24.0))
            .ui_row()
            .items_center()
            .rounded_full()
            .bg(Palette::alpha(p.text, 0.12))
            .text_color(Palette::alpha(p.text, 0.38))
            .font_weight(FontWeight(600.0))
            .child(crate::i18n::tr("Clear cache"))
            .into_any_element()
    };
    let details = crate::chrome::labeled_button(
        "storage-details",
        "Contents",
        if shown { crate::i18n::tr("Hide details") } else { crate::i18n::tr("Show details") },
        p,
        crate::chrome::act(cx, move |this, _, cx| {
            if shown {
                this.storage_rows = None;
                cx.notify();
            } else {
                this.measure_storage(true, cx);
            }
        }),
    );
    let mut summary = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_color(p.muted)
                .child(crate::i18n::tr("YouTube thumbnails and rendered pictures are kept to open notes faster. Clearing them is safe: they come back when needed.")),
        )
        .child(div().ui_row().flex_wrap().gap(px(8.0)).child(clear).child(details));
    if let Some(message) = workspace.storage_message.clone() {
        summary = summary.child(div().text_color(p.muted).child(message));
    }
    let size_line = match bytes {
        Some(bytes) => crate::i18n::trf("Cached previews and thumbnails: {size}", &[("size", &crate::app_pages::format_bytes(bytes))]),
        None => crate::i18n::tr("Measuring…").to_owned(),
    };
    let mut cards = vec![card(p, &size_line, summary)];
    if let Some((rows, complete)) = &workspace.storage_rows {
        if !complete {
            cards.push(div().text_color(p.muted).child(crate::i18n::tr("Some folders could not be measured fully.")).into_any_element());
        }
        let mut list = div().w_full().flex().flex_col().rounded(px(18.0)).bg(p.surface_low).p(px(8.0));
        for (label, class, bytes, files) in rows {
            let count = if *files == 1 { crate::i18n::tr("1 file").to_owned() } else { crate::i18n::trf("{count} files", &[("count", &files.to_string())]) };
            list = list.child(
                div()
                    .ui_row()
                    .items_center()
                    .gap(px(12.0))
                    .min_h(px(48.0))
                    .px(px(12.0))
                    .child(div().flex_1().font_weight(FontWeight(600.0)).child(crate::i18n::tr(label)))
                    .child(div().text_color(p.muted).child(match class {
                        crate::app_pages::Class::Protected => crate::i18n::tr("Protected"),
                        crate::app_pages::Class::Clearable => crate::i18n::tr("Clearable"),
                    }))
                    .child(div().text_color(p.muted).child(format!("{} · {count}", crate::app_pages::format_bytes(*bytes)))),
            );
        }
        cards.push(list.into_any_element());
    }
    section(p, crate::i18n::tr("What Reze keeps on this computer."), cards)
}

/// GTK's Language page: the interface language (after a restart) and the
/// spell-check dictionaries, kept with GTK's (or the AppKit app's) keys.
fn language(p: &Palette, workspace: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    use crate::i18n::tr;
    let weak = cx.entity().downgrade();
    let system = crate::i18n::system_language();
    let mut options: Vec<(SharedString, SharedString)> = vec![("system".into(), format!("{} ({})", tr("System"), crate::i18n::native(system)).into())];
    options.extend(crate::i18n::LANGUAGES.iter().map(|(code, native, _)| (SharedString::from(*code), SharedString::from(*native))));
    let chosen = crate::i18n::chosen();
    let interface = choice(p, workspace, "ui-language", tr("Interface language"), options, chosen.clone(), |_, code, _, _| crate::i18n::choose(&code), cx);
    let restart = (crate::i18n::resolve(&chosen) != crate::i18n::current())
        .then(|| div().id("language-restart").named(gpui::Role::Status, tr("Restart Reze to apply.")).live().px(px(18.0)).py(px(12.0)).font_weight(FontWeight(600.0)).child(tr("Restart Reze to apply.")));
    let mut interface_card = Rows::new(p).child(interface);
    if let Some(restart) = restart {
        interface_card = interface_card.child(restart);
    }
    let installed = crate::spell::installed();
    let picked = crate::spell::effective();
    let mut dictionaries = Rows::new(p);
    if installed.is_empty() {
        dictionaries = dictionaries.child(div().p(px(16.0)).text_color(p.muted).child(tr("No dictionaries are installed.")));
    } else if cfg!(target_os = "macos") {
        let mut options: Vec<(SharedString, SharedString)> = vec![("".into(), tr("Automatic").into())];
        options.extend(installed.iter().map(|tag| (SharedString::from(tag.clone()), SharedString::from(crate::spell::dictionary_name(tag)))));
        let current = picked.first().cloned().unwrap_or_default();
        dictionaries = dictionaries.child(choice(p, workspace, "spell-language", tr("Spell-check dictionaries"), options, current, |_, tag, _, _| {
            crate::spell::set_chosen(&[tag.to_string()].into_iter().filter(|tag| !tag.is_empty()).collect::<Vec<_>>());
        }, cx));
    } else {
        for (index, tag) in installed.iter().enumerate() {
            let on = picked.iter().any(|known| known.eq_ignore_ascii_case(tag));
            let key = tag.clone();
            let weak = weak.clone();
            dictionaries = dictionaries.child(
                SwitchRow::new(p, SharedString::from(format!("dictionary-{index}")), crate::spell::dictionary_name(tag), on)
                    .supporting(tag.clone())
                    .on_change(move |next, _, cx| {
                        let mut list = crate::spell::effective();
                        list.retain(|known| !known.eq_ignore_ascii_case(&key));
                        if next {
                            list.push(key.clone());
                        }
                        crate::spell::set_chosen(&list);
                        let _ = weak.update(cx, |_, cx| cx.notify());
                    }),
            );
        }
    }
    let about = |text: &'static str| div().px(px(6.0)).text_color(p.muted).child(text);
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(9.0))
        .child(interface_card.done())
        .child(about(tr("Notes can be written in any language and script. Right-to-left paragraphs (Arabic, Hebrew, Urdu) align on their own.")))
        .child(heading(p, tr("Spell-check dictionaries")))
        .child(dictionaries.done())
        .child(about(tr("Words are checked against every chosen dictionary that covers their script. Add hunspell or aspell dictionaries for more languages. A note’s lang property (for example lang: de) overrides this choice.")))
        .into_any_element()
}

/// GTK's Accessibility page: interface text size, strong focus rings and
/// reduce motion, kept in the same settings as GTK.
fn accessibility(p: &Palette, workspace: &mut Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let current = crate::theme::interface_scale();
    let shown = crate::theme::TEXT_SCALES.iter().map(|(scale, label)| (crate::i18n::tr(label), (scale - current).abs() < 0.01)).collect();
    let group = workspace.group("text-scale");
    let sizes = connected_choice(p, group, "text-scale", shown, |this, index, window, cx| {
        let _ = crate::theme::set_interface_scale(crate::theme::TEXT_SCALES[index].0);
        this.settings_changed(window, cx);
    }, cx);
    let size_card = card(
        p,
        crate::i18n::tr("Interface text size"),
        div().flex().flex_col().gap(px(10.0)).child(sizes).child(
            div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(crate::i18n::tr("Menus, buttons and settings grow with this. Note text follows Reading › Text size.")),
        ),
    );
    let weak = cx.entity().downgrade();
    let focus = SwitchRow::new(p, "a11y-focus", crate::i18n::tr("Strong focus rings"), crate::theme::strong_focus())
        .supporting(crate::i18n::tr("A thicker, fully opaque outline around whatever the keyboard focus is on."))
        .on_change({
            let weak = weak.clone();
            move |next, window, cx| {
                let _ = crate::theme::set_strong_focus(next);
                let _ = weak.update(cx, |this, cx| this.settings_changed(window, cx));
            }
        });
    let reduce = SwitchRow::new(p, "a11y-motion", crate::i18n::tr("Reduce motion"), !crate::theme::motion_setting())
        .supporting(crate::i18n::tr("Turns off springs, slides and fades."))
        .on_change(move |next, window, cx| {
            let _ = crate::theme::set_expressive(!next);
            let _ = weak.update(cx, |this, cx| this.settings_changed(window, cx));
        });
    let switches = Rows::new(p).child(focus).child(reduce).done();
    let shortcut = if cfg!(target_os = "macos") { "⌘," } else { "Ctrl+," };
    section(
        p,
        crate::i18n::tr("Larger interface text, clearer focus and calmer motion."),
        vec![
            size_card,
            switches.into_any_element(),
            div()
                .pt(px(6.0))
                .text_size(crate::theme::ui(crate::theme::LABEL))
                .text_color(p.muted)
                .child(crate::i18n::trf("{shortcut} opens Settings. Screen readers announce buttons, switches and messages where the platform lets GPUI apps take part.", &[("shortcut", shortcut)]))
                .into_any_element(),
        ],
    )
}

/// GTK's Writing page: the switches this app acts on, as Material switch
/// tiles, kept in the same settings as the GTK app.
fn writing(p: &Palette, workspace: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let startup = choice(
        p,
        workspace,
        "writing-startup",
        crate::i18n::tr("On startup"),
        vec![
            ("restore".into(), crate::i18n::tr("Restore previous tabs").into()),
            ("new".into(), crate::i18n::tr("Open a new blank note").into()),
        ],
        crate::settings::startup(),
        |this, choice, window, cx| {
            let _ = crate::theme::save("startup", json!(choice.as_ref()));
            this.settings_changed(window, cx);
        },
        cx,
    );
    let tile = |id: &'static str, key: &'static str, title: &'static str, about: &'static str, on: bool, cx: &mut Context<Workspace>| {
        let weak = cx.entity().downgrade();
        SwitchRow::new(p, id, crate::i18n::tr(title), on)
            .supporting(crate::i18n::tr(about))
            .on_change(move |next, window, cx| {
                crate::settings::set_flag(key, next);
                let _ = weak.update(cx, |this, cx| this.settings_changed(window, cx));
            })
            .into_any_element()
    };
    let list = Rows::new(p)
        .child(tile(
            "writing-autosave",
            "autosave",
            "Autosave",
            "Notes with a file are saved a moment after you stop typing.",
            crate::settings::autosave(),
            cx,
        ))
        .child(tile(
            "writing-restore-position",
            crate::positions::KEY,
            crate::i18n::tr("Continue from the last reading position"),
            "Each note with a file opens where you last read it.",
            crate::positions::restores(),
            cx,
        ))
        .child(tile(
            "writing-format-buttons",
            crate::settings::FORMAT_BUTTONS,
            crate::i18n::tr("Formatting buttons"),
            crate::i18n::tr("Shown at the bottom of the note while you write in Live, Source and Split."),
            crate::settings::format_buttons(),
            cx,
        ))
        .child(tile(
            "writing-typewriter",
            "typewriter",
            crate::i18n::tr("Typewriter scrolling"),
            "The line you're writing stays in the middle of the page.",
            crate::settings::typewriter(),
            cx,
        ));
    let assistance = Rows::new(p)
        .child(tile(
            "writing-autofix",
            "latexAutofix",
            crate::i18n::tr("LaTeX autofix on paste"),
            "Repairs validated LaTeX and escaped Markdown in pasted text (ChatGPT-style \\( \\) and \\[ \\] delimiters). Code, links and currency are protected; Undo restores the paste.",
            crate::settings::latex_autofix(),
            cx,
        ))
        .child(tile(
            "writing-numbers",
            "lineNumbers",
            crate::i18n::tr("Line numbers in Source"),
            "Number every line in Source and Split.",
            crate::settings::line_numbers(),
            cx,
        ))
        .child(tile(
            "writing-youtube-cards",
            "youtubeCards",
            crate::i18n::tr("YouTube links as cards"),
            crate::i18n::tr("A pasted YouTube link becomes a thumbnail card that opens the video. Thumbnails are fetched from YouTube when shown and cached on this computer."),
            crate::settings::youtube_cards(),
            cx,
        ))
        .child(tile(
            "writing-sync",
            "splitScrollSync",
            crate::i18n::tr("Sync scrolling in Split"),
            crate::i18n::tr("The rendered side follows the source as you scroll either one."),
            crate::settings::split_scroll_sync(),
            cx,
        ))
        .child(tile(
            "writing-thumbnails",
            crate::youtube::PREVIEWS,
            "Show YouTube thumbnails",
            "YouTube cards download their thumbnails from YouTube when shown. Off, they show a placeholder and nothing is fetched.",
            crate::youtube::web_previews(),
            cx,
        ))
        .child(tile(
            "writing-web-images",
            "webImages",
            crate::i18n::tr("Show web images"),
            crate::i18n::tr("Pictures linked from the web are downloaded when shown and cached on this computer. Off, they show their description and nothing is fetched."),
            crate::web_images::enabled(),
            cx,
        ))
        .child(tile(
            "writing-spell",
            crate::spell::SPELL_KEY,
            "Check spelling",
            "Misspelled words get a red wavy underline in Source and Live; right-click one for suggestions. Code, maths and links are skipped.",
            crate::spell::settings().0,
            cx,
        ))
        .child(tile(
            "writing-grammar",
            crate::spell::GRAMMAR_KEY,
            "Check grammar",
            "English only: a repeated word or a wrong a/an gets a blue wavy underline.",
            crate::spell::settings().1,
            cx,
        ))
        .child(tile(
            "writing-pairs",
            "autoPair",
            crate::i18n::tr("Auto-pair brackets and quotes"),
            "Typing an opening bracket, quote, backtick or $ adds its partner.",
            crate::settings::auto_pair(),
            cx,
        ));
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(9.0))
        .child(list.done())
        .child(Rows::new(p).child(startup).done())
        .child(div().px(px(4.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(crate::i18n::tr(
            "Unsaved drafts are recovered in either mode. Welcome is shown only on first use.",
        )))
        .child(new_note_location(p, cx))
        .child(div().px(px(4.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(crate::i18n::tr(
            "New notes stay recoverable until you choose a file. Empty untitled notes are discarded.",
        )))
        .child(heading(p, crate::i18n::tr("Writing assistance")))
        .child(assistance.done())
        .child(div().pt(px(6.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(
            crate::i18n::tr("Review LaTeX repairs (the wrench button in the toolbar) lists every suggested fix in the open note before anything changes."),
        ))
        .into_any_element()
}

/// GTK's "New note location" row: a tonal button naming the folder new
/// notes are first offered to be saved in ("Downloads" until one is
/// chosen), which opens a folder picker.
fn new_note_location(p: &Palette, cx: &mut Context<Workspace>) -> AnyElement {
    use gpui_material_components::{button_composition::ButtonPart, ButtonColors, ButtonVariant};
    let chosen = crate::settings::new_note_location();
    // The folder's own name, as "Downloads"; its tooltip has the whole path.
    let label: SharedString = chosen.as_ref().map_or_else(
        || crate::i18n::tr("Downloads").into(),
        |path| {
            let name = path.file_name().map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy());
            let short: String = name.chars().take(32).collect();
            SharedString::from(if short.len() < name.len() { format!("{short}…") } else { short })
        },
    );
    let full = chosen.map(|path| SharedString::from(path.to_string_lossy().into_owned()));
    let button = ButtonPart::intrinsic("writing-new-note-location", label)
        .height(px(44.0))
        .variant(ButtonVariant::FilledTonal)
        .colors(ButtonColors { container: Some(p.secondary_container), content: Some(p.on_secondary_container), ..Default::default() })
        .leading_icon(crate::chrome::icon("FolderOpen", 20.0).text_color(p.on_secondary_container))
        .on_activate(crate::chrome::act(cx, |this, window, cx| this.choose_new_note_location(window, cx)));
    let row = div()
        .ui_row()
        .items_center()
        .gap(px(14.0))
        .px(px(18.0))
        .py(px(8.0))
        .child(div().flex_1().min_w(px(0.0)).text_size(crate::theme::ui(crate::theme::BODY)).font_weight(FontWeight(600.0)).child(crate::i18n::tr("New note location")))
        .child(div().id("new-note-location-tip").flex_none().child(button).when_some(full, |d, full| {
            d.tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(full.clone(), 4.0)).into())
        }));
    Rows::new(p).child(row).done().into_any_element()
}

fn reading(p: &Palette, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let value = crate::theme::load();
    // GTK's searchable font list, each family in its own face.
    let owner = cx.entity().downgrade();
    let palette = p.clone();
    let family = window.use_keyed_state("reading-font", cx, |window, cx| crate::font_picker::FontPicker::new(owner, palette, window, cx));
    family.update(cx, |picker, _| picker.palette = p.clone());
    let weak = cx.entity().downgrade();
    let lock = SwitchRow::new(p, "center-lock", crate::i18n::tr("Lock document to centre"), crate::reading::center_lock(&value))
        .on_change(move |next, window, cx| {
            let _ = crate::theme::save("centerLock", json!(next));
            let _ = weak.update(cx, |this, cx| this.settings_changed(window, cx));
        });
    let size = crate::reading::text_percent_of(&value);
    let width = crate::reading::width(&value);
    let line = crate::reading::line_height_of(&value);
    // GTK's expressive sliders: the name and value above, the slider below,
    // applied live as it moves.
    let speed = crate::reading::speed_percent(&value);
    let size_row = setting_slider(workspace, "textSize", crate::i18n::tr("Text size"), crate::reading::TEXT_RANGE, 5.0, size, "%", window, cx);
    let width_row = setting_slider(workspace, "readingWidth", crate::i18n::tr("Reading width"), crate::reading::WIDTH_RANGE, 1.0, width, "%", window, cx);
    let line_row = setting_slider(workspace, "lineHeight", crate::i18n::tr("Vertical spacing"), crate::reading::LINE_RANGE, 0.05, line, "", window, cx);
    let speed_row = setting_slider(workspace, "touchpadScrollSpeed", crate::i18n::tr("Touchpad scroll speed"), (50.0, 500.0), 5.0, speed, "%", window, cx);
    let font_card = div()
        .w_full()
        .flex()
        .flex_col()
        .rounded(px(18.0))
        .overflow_hidden()
        .bg(p.surface_mid())
        .child(family)
        .child(
            div()
                .px(px(20.0))
                .pb(px(16.0))
                .ui_row()
                .child(crate::chrome::text_button("font-import", crate::i18n::tr("Import font…"), p, crate::chrome::act(cx, |this, window, cx| this.import_font(window, cx)))),
        )
        .child(note(p, crate::i18n::tr("TTF and OTF fonts stay private to the app and also appear in PDF export and sharing.")))
        .into_any_element();
    let adjustment = |_: &'static str, control: AnyElement| {
        div().w_full().rounded(px(18.0)).overflow_hidden().bg(p.surface_low).child(control).into_any_element()
    };
    let lock_card = div().w_full().rounded(px(18.0)).overflow_hidden().bg(p.surface_low).child(lock).into_any_element();
    // GTK's Reading opt-in (`zoom::controls`), off by default: a wide
    // equation scrolls sideways unless chosen.
    let weak = cx.entity().downgrade();
    let breaks = SwitchRow::new(p, "break-equations", crate::i18n::tr("Break long equations onto lines"), crate::read::breaks_equations())
        .supporting(crate::i18n::tr("Off: an equation wider than the page scrolls sideways (Left and Right arrows when focused). On: it is broken onto lines that fit."))
        .on_change(move |next, window, cx| {
            crate::settings::set_flag(crate::read::BREAK_EQUATIONS, next);
            let _ = weak.update(cx, |this, cx| this.settings_changed(window, cx));
        });
    let breaks_card = div().w_full().rounded(px(18.0)).overflow_hidden().bg(p.surface_low).child(breaks).into_any_element();
    // GTK's other Reading opt-in (`zoom::controls`, `ZoomOutReflow`).
    let weak = cx.entity().downgrade();
    let refit = SwitchRow::new(p, "zoom-out-reflow", crate::i18n::tr("Re-fit the page when zoomed out"), crate::zoom::refits())
        .supporting(crate::i18n::tr("Off: zoom magnifies the page like a PDF. On: a zoom below 100% lays the page out again at the wider width once it rests."))
        .on_change(move |next, window, cx| {
            crate::settings::set_flag(crate::zoom::REFIT, next);
            let _ = weak.update(cx, |this, cx| this.settings_changed(window, cx));
        });
    let refit_card = div().w_full().rounded(px(18.0)).overflow_hidden().bg(p.surface_low).child(refit).into_any_element();
    section(
        p,
        crate::i18n::tr("How notes read in every mode."),
        vec![
            font_card,
            adjustment("Text size", size_row),
            div()
                .w_full()
                .rounded(px(18.0))
                .overflow_hidden()
                .bg(p.surface_mid())
                .child(width_row)
                .child(note(p, crate::i18n::tr("Adapts to this window and fullscreen, without a fixed pixel limit.")))
                .into_any_element(),
            lock_card,
            refit_card,
            breaks_card,
            adjustment("Vertical spacing", line_row),
            adjustment("Touchpad scroll speed", speed_row),
        ],
    )
}

fn battery(p: &Palette, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let screen = window.refresh_interval(cx).map_or(120.0, |interval| 1.0 / interval.as_secs_f32());
    let slider = saver_slider(workspace, screen, window, cx);
    let rate_card = card(
        p,
        crate::i18n::tr("Frame rate while saving power"),
        div().flex().flex_col().gap(px(10.0)).child(slider).child(
            div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(crate::i18n::tr("Applies when the system's power saver is on; otherwise Reze draws at the screen's full rate. Frames land on whole screen refreshes.")),
        ),
    );
    section(p, crate::i18n::tr("How Reze behaves while the system saves power."), vec![rate_card])
}

/// The cap, from 24 to the screen's own rate; the far end saves "screen", so
/// it follows a faster screen later.
fn saver_slider(workspace: &mut Workspace, screen: f32, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    use crate::settings::{SAVER_MIN, SAVER_RATE};
    use gpui_material_components::{SliderEvent, SliderState, SliderTile, SliderValue};
    let top = (screen.round() as u32).max(SAVER_MIN + 1);
    let current = crate::settings::saver_rate(&crate::theme::load()).map_or(top, |cap| cap.min(top)) as f64;
    // The window moved to a screen with another rate: another range.
    if workspace.saver_top != top {
        workspace.saver_top = top;
        workspace.setting_sliders.retain(|(name, ..)| *name != SAVER_RATE);
    }
    let index = match workspace.setting_sliders.iter().position(|(name, ..)| *name == SAVER_RATE) {
        Some(index) => index,
        None => {
            let state = cx.new(|_| SliderState::new().min(SAVER_MIN as f32).max(top as f32).step(1.0).default_value(current as f32));
            let subscription = cx.subscribe_in(&state, window, move |this: &mut Workspace, _, event: &SliderEvent, window, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let raw = match value { SliderValue::Single(v) => *v, SliderValue::Range(_, v) => *v };
                let value = raw.round() as u32;
                let Some(slot) = this.setting_sliders.iter_mut().find(|(name, ..)| *name == SAVER_RATE) else { return };
                if slot.2 == f64::from(value) {
                    return;
                }
                slot.2 = f64::from(value);
                save(SAVER_RATE, json!(if value >= top { "screen".to_owned() } else { value.to_string() }), cx, true);
                this.settings_changed(window, cx);
            });
            workspace.setting_sliders.push((SAVER_RATE, state, current, subscription));
            workspace.setting_sliders.len() - 1
        }
    };
    let state = &workspace.setting_sliders[index].1;
    SliderTile::new("setting-saver-rate", crate::i18n::tr("Highest frame rate"), state).in_card()
        .format_value(move |value| {
            let cap = value.round() as u32;
            if cap >= top {
                return format!("{} ({top} Hz)", crate::i18n::tr("Screen rate")).into();
            }
            let shown = crate::settings::shown_rate(cap, screen).round() as u32;
            if shown == cap {
                format!("{cap} fps").into()
            } else {
                format!("{cap} fps · {shown} {}", crate::i18n::tr("on this screen")).into()
            }
        })
        .into_any_element()
}

/// Whether a shortcut answers a search: every word of it is in the action's
/// name or among its keys ("ctrl s", "Ctrl+S", "save").
fn shortcut_matches(query: &str, names: &[&str], combos: &[String]) -> bool {
    let text = names.iter().map(|name| name.to_lowercase()).chain(combos.iter().map(|combo| combo.to_lowercase())).collect::<Vec<_>>().join("\n");
    query.to_lowercase().split_whitespace().all(|word| text.contains(word))
}

#[test]
fn shortcuts_are_found_by_name_or_key() {
    let keys = ["Ctrl+Shift+S".to_owned()];
    for query in ["", "save", "SAVE as", "ctrl+shift", "shift s", " as  ctrl "] { assert!(shortcut_matches(query, &["Save as"], &keys), "{query}"); }
    for query in ["open", "save alt"] { assert!(!shortcut_matches(query, &["Save as"], &keys), "{query}"); }
}

/// GTK's Keyboard shortcuts page: select a row, press the combination;
/// Backspace disables it, Esc cancels, and Reset restores the defaults.
fn shortcuts(p: &Palette, workspace: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let recording = workspace.recording.as_ref().map(|(id, _)| *id);
    let note = workspace.shortcut_note.clone();
    let query = workspace.shortcut_search.read(cx).text.clone();
    let found: Vec<_> = reze_services::shortcuts::SHORTCUTS.iter().enumerate()
        .filter(|(_, shortcut)| recording == Some(shortcut.id) || shortcut_matches(&query, &[crate::i18n::tr(shortcut.label), shortcut.label], &crate::actions::shown(shortcut.id)))
        .collect();
    let total = found.len();
    let search = div()
        .flex_none()
        .ui_row()
        .items_center()
        .gap(px(10.0))
        .h(px(44.0))
        .px(px(14.0))
        .rounded_full()
        .bg(p.surface_low)
        .relative()
        .child(crate::chrome::icon("MagnifyingGlass", 22.0).flex_none().text_color(p.muted))
        .child(workspace.shortcut_search.clone())
        .child(crate::focus_ring::field(&workspace.shortcut_search, 22.0, cx));
    let mut list = div().w_full().flex().flex_col().rounded(px(18.0)).overflow_hidden().bg(p.surface_low).p(px(8.0));
    if found.is_empty() {
        list = list.child(div().px(px(14.0)).py(px(16.0)).text_color(p.muted).child(crate::i18n::tr("No matches")));
    }
    for (row, (index, shortcut)) in found.into_iter().enumerate() {
        let id = shortcut.id;
        let on = recording == Some(id);
        let message = note.as_ref().filter(|(row, _)| *row == id).map(|(_, text)| text.clone());
        let mut keys = div().ui_row().flex_wrap().items_center().gap(px(6.0)).text_size(crate::theme::ui(crate::theme::CAPTION));
        if on {
            keys = keys.child(
                div().px(px(12.0)).py(px(8.0)).rounded(px(12.0))
                    .bg(p.primary_container).text_color(p.on_primary_container)
                    .child(crate::i18n::tr("Press a shortcut · Esc to cancel")),
            );
        } else {
            let combos = crate::actions::shown(id);
            if combos.is_empty() {
                keys = keys.child(div().text_color(p.muted).child(crate::i18n::tr("Disabled")));
            }
            for label in combos {
                keys = keys.child(
                    div().flex_none().whitespace_nowrap()
                        .px(px(10.0)).py(px(6.0)).rounded(px(9.0))
                        .bg(p.surface_high).border_1().border_color(Palette::alpha(p.outline, 0.38))
                        .font_family(crate::fonts::MONO).child(label),
                );
            }
        }
        list = list.child(
            div()
                .id(("shortcut", index))
                .named(gpui::Role::Button, crate::i18n::tr(shortcut.label))
                .aria_value(crate::actions::shown(id).join(", "))
                .flex().flex_col().flex_none()
                .px(px(14.0)).py(px(8.0))
                .rounded(px(12.0))
                .cursor_pointer()
                .when(on, |d| d.bg(Palette::alpha(p.primary, 0.09)))
                .hover(|s| s.bg(Palette::alpha(p.text, 0.06)))
                .child(div().ui_row().flex_wrap().items_center().justify_between().gap(px(8.0)).min_h(px(40.0))
                    .child(div().child(crate::i18n::tr(shortcut.label)))
                    .child(keys))
                .when_some(message, |d, text| d.child(div().pt(px(6.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.primary).child(text)))
                .key_focus(p.primary)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.record_shortcut(id, cx))),
        );
        if row + 1 < total {
            list = list.child(div().mx(px(14.0)).h(px(1.0)).flex_none().bg(Palette::alpha(p.outline, 0.26)));
        }
    }
    let reset = crate::chrome::labeled_button(
        "shortcuts-reset",
        "Undo",
        crate::i18n::tr("Reset shortcuts to defaults"),
        p,
        crate::chrome::act(cx, |this, window, cx| {
            this.recording = None;
            this.shortcut_note = None;
            this.apply_shortcuts(reze_services::shortcuts::Bindings::default(), window, cx);
        }),
    );
    let cards = vec![search.into_any_element(), list.into_any_element(), div().pt(px(8.0)).ui_row().child(reset).into_any_element()];
    section(
        p,
        if cfg!(target_os = "macos") {
            crate::i18n::tr("Select a shortcut, then press the combination you want. ⌘, ⌥ and function keys are supported. Delete disables a shortcut.")
        } else {
            crate::i18n::tr("Select a shortcut, then press the combination you want. Ctrl, Alt and function keys are supported. Backspace disables a shortcut.")
        },
        cards,
    )
}

fn about(p: &Palette) -> AnyElement {
    let report = crate::chrome::labeled_button("about-report", "Info", crate::i18n::tr("Report a bug"), p, |_, cx| {
        crate::links::open_url(reze_services::REPORT_BUG_URL, cx);
    });
    let body = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(div().text_color(p.muted).child("© Yash Mahawar · MIT License"))
        .child(div().text_color(p.muted).child(crate::i18n::tr("Drawn with GPUI on the GPU, on the same Rust document engine as Reze for Linux, Windows, macOS and Android.")))
        .child(div().pt(px(4.0)).ui_row().child(report));
    section(
        p,
        concat!("Reze ", env!("CARGO_PKG_VERSION"), " (GPUI experimental build)"),
        vec![card(p, crate::i18n::tr("One app, every desktop"), body)],
    )
}

/// A Settings slider bound to `key` in the shared settings: made once and
/// kept on the workspace, moved to the saved value when that changes
/// elsewhere, and saved (and applied) as it is dragged.
#[allow(clippy::too_many_arguments)]
fn setting_slider(
    workspace: &mut Workspace,
    key: &'static str,
    title: &'static str,
    range: (f64, f64),
    step: f64,
    current: f64,
    suffix: &'static str,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    use gpui_material_components::{SliderEvent, SliderState, SliderTile, SliderValue};
    let index = match workspace.setting_sliders.iter().position(|(name, ..)| *name == key) {
        Some(index) => index,
        None => {
            let state = cx.new(|_| SliderState::new().min(range.0 as f32).max(range.1 as f32).step(step as f32).default_value(current as f32));
            let subscription = cx.subscribe_in(&state, window, move |this: &mut Workspace, _, event: &SliderEvent, window, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let raw = match value { SliderValue::Single(v) => *v, SliderValue::Range(_, v) => *v } as f64;
                let value = settle_value(key, raw, step);
                let Some(slot) = this.setting_sliders.iter_mut().find(|(name, ..)| *name == key) else { return };
                if (slot.2 - value).abs() < 1e-6 {
                    return;
                }
                slot.2 = value;
                save(key, json!(value), cx, true);
                this.settings_changed(window, cx);
            });
            workspace.setting_sliders.push((key, state, current, subscription));
            workspace.setting_sliders.len() - 1
        }
    };
    let (_, state, last, _) = &mut workspace.setting_sliders[index];
    if (*last - current).abs() > 1e-6 {
        *last = current;
        state.update(cx, |slider, cx| slider.set_value(current as f32, window, cx));
    }
    let digits = if step < 1.0 { 2 } else { 0 };
    SliderTile::new(SharedString::from(format!("setting-{key}")), title, state).in_card()
        .format_value(move |value| {
            let value = settle_value(key, value as f64, 1.0);
            SharedString::from(format!("{value:.digits$}{suffix}"))
        })
        .into_any_element()
}

/// A slider's value as saved: on its step, and the scroll speed in GTK's
/// steps (5% up to 150%, 25% above).
fn settle_value(key: &str, value: f64, step: f64) -> f64 {
    if key == "touchpadScrollSpeed" {
        return crate::reading::speed_percent(&json!({ "touchpadScrollSpeed": value }));
    }
    ((value / step).round() * step * 100.0).round() / 100.0
}
