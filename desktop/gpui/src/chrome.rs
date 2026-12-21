//! Window chrome buttons, drawn with gpui-material-components so they get
//! Material 3 state layers, ripples, the press shape morph, keyboard focus
//! rings and accessibility names, while keeping the GTK build's sizes
//! (44 px header buttons, 22 px icons, 40 px pills).

use gpui::{px, svg, App, Context, IntoElement, SharedString, Styled, Window};
use gpui_material_components::{
    button_composition::ButtonPart, ButtonColors, ButtonVariant, MaterialElementExt,
};

use crate::palette::Palette;

/// Turns a handler on an entity into the `Fn(&mut Window, &mut App)` that
/// Material controls call when they're activated.
pub fn act<T: 'static>(
    cx: &Context<T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let weak = cx.entity().downgrade();
    move |window, cx| {
        let _ = weak.update(cx, |this, cx| f(this, window, cx));
    }
}

fn icon(name: &str, size: f32) -> gpui::Svg {
    let image = svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size));
    if crate::i18n::rtl() && matches!(name, "SidebarSimple" | "SidebarClosed" | "Undo" | "Redo") {
        image.with_transformation(gpui::Transformation::scale(gpui::size(-1.0, 1.0)))
    } else {
        image
    }
}

/// GTK's `caption_buttons`: whether to show Minimize and Maximize. As the
/// desktop's decoration layout lists them (`listed`; both when it says
/// nothing), never on a tiling desktop where they do nothing.
pub fn caption_buttons(listed: Option<(bool, bool)>, desktop: &str) -> (bool, bool) {
    const TILING: [&str; 6] = ["sway", "hyprland", "i3", "river", "niri", "dwl"];
    let desktop = desktop.to_ascii_lowercase();
    if desktop.split(':').any(|name| TILING.contains(&name)) {
        return (false, false);
    }
    listed.unwrap_or((true, true))
}

#[test]
fn caption_buttons_follow_the_desktop() {
    assert_eq!(caption_buttons(None, "KDE"), (true, true));
    assert_eq!(caption_buttons(Some((false, false)), "GNOME"), (false, false));
    assert_eq!(caption_buttons(Some((true, true)), "sway"), (false, false));
    assert_eq!(caption_buttons(None, "ubuntu:Hyprland"), (false, false));
}

/// A transparent round icon button, as in the GTK header bar.
pub fn icon_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    icon_button_enabled(id, name, label, p, true, on)
}

/// [`icon_button`], greyed out and inert unless `enabled`.
pub fn icon_button_enabled(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    enabled: bool,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let ink = if enabled { p.text } else { Palette::alpha(p.text, 0.38) };
    ButtonPart::new(id, label, px(44.0))
        .height(px(44.0))
        .variant(ButtonVariant::Text)
        .colors(ButtonColors { content: Some(p.text), ..Default::default() })
        .icon(icon(name, 22.0).text_color(ink))
        .disabled(!enabled)
        .on_activate(on)
        .tooltip(SharedString::from(format!("{id}-tip")), label)
}

/// A transparent round icon button with a custom vector icon (used by the animated sidebar toggle).
pub fn icon_button_with(
    id: &'static str,
    label: &'static str,
    p: &Palette,
    icon: impl IntoElement,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    ButtonPart::new(id, label, px(44.0))
        .height(px(44.0))
        .variant(ButtonVariant::Text)
        .colors(ButtonColors { content: Some(p.text), ..Default::default() })
        .icon(icon)
        .on_activate(on)
        .tooltip(SharedString::from(format!("{id}-tip")), label)
}

/// The sidebar toggle: a filled circle that turns primary while the sidebar is open.
pub fn round_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    on_state: bool,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (bg, fg) = if on_state { (p.primary, p.on_primary) } else { (p.secondary_container, p.on_secondary_container) };
    ButtonPart::new(id, label, px(48.0))
        .height(px(48.0))
        .variant(ButtonVariant::Filled)
        .colors(ButtonColors { container: Some(bg), content: Some(fg), ..Default::default() })
        .icon(icon(name, 22.0).text_color(fg))
        .on_activate(on)
        .tooltip(SharedString::from(format!("{id}-tip")), label)
}

/// An icon with a label beside it ("Open note").
pub fn labeled_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    ButtonPart::intrinsic(id, label)
        .height(px(44.0))
        .variant(ButtonVariant::Text)
        .colors(ButtonColors { content: Some(p.text), ..Default::default() })
        .leading_icon(icon(name, 22.0).text_color(p.text))
        .on_activate(on)
}

/// A tonal pill with text only ("Replace all").
pub fn text_button(
    id: &'static str,
    label: &'static str,
    p: &Palette,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    ButtonPart::intrinsic(id, label)
        .height(px(40.0))
        .variant(ButtonVariant::FilledTonal)
        .colors(ButtonColors {
            container: Some(p.secondary_container),
            content: Some(p.on_secondary_container),
            ..Default::default()
        })
        .on_activate(on)
}

/// For buttons whose action isn't built yet: they still show Material
/// feedback, and do nothing.
pub fn nothing(_: &mut Window, _: &mut App) {}

/// The primary pill with an icon ("Export").
pub fn filled_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    ButtonPart::intrinsic(id, label)
        .height(px(46.0))
        .variant(ButtonVariant::Filled)
        .colors(ButtonColors { container: Some(p.primary), content: Some(p.on_primary), ..Default::default() })
        .leading_icon(icon(name, 20.0).text_color(p.on_primary))
        .on_activate(on)
}

/// An icon button that opens a Material menu below it ("More note
/// actions"). The caller keeps whether it's open: the button opens it and
/// the menu asks to close it.
pub fn menu_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    open: bool,
    items: Vec<gpui_material_components::MenuItem>,
    set_open: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let set_open = std::rc::Rc::new(set_open);
    let opener = set_open.clone();
    let trigger = ButtonPart::new(id, label, px(44.0))
        .height(px(44.0))
        .variant(ButtonVariant::Text)
        .colors(ButtonColors { content: Some(p.text), ..Default::default() })
        .icon(icon(name, 22.0).text_color(p.text))
        .on_activate(move |window, cx| opener(true, window, cx));
    gpui_material_components::Menu::new(SharedString::from(format!("{id}-menu")), trigger, items)
        .open(open)
        .on_open_change(move |open, window, cx| set_open(open, window, cx))
        .anchor(if crate::i18n::rtl() { gpui::Anchor::TopLeft } else { gpui::Anchor::TopRight })
}

/// A menu row with an icon and, on the right, its keys.
pub fn menu_item(
    id: &'static str,
    label: impl Into<SharedString>,
    name: Option<&'static str>,
    keys: Option<String>,
    p: &Palette,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui_material_components::MenuItem {
    let tint = p.muted;
    let mut item = gpui_material_components::MenuItem::new(id, label).on_activate(on);
    if let Some(name) = name {
        item = item.leading(move || icon(name, 20.0).text_color(tint));
    }
    if let Some(keys) = keys.filter(|keys| !keys.is_empty() && keys != "Disabled") {
        item = item.shortcut(keys);
    }
    item
}
