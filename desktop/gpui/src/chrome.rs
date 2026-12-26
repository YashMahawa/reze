//! Window chrome buttons, drawn with gpui-material-components so they get
//! Material 3 state layers, ripples, the press shape morph, keyboard focus
//! rings and accessibility names, while keeping the GTK build's sizes
//! (44 px header buttons, 22 px icons, 40 px pills).

use gpui::{px, svg, App, Context, IntoElement, SharedString, Styled, Window};
use gpui_material_components::{
    button_composition::ButtonPart, ButtonColors, ButtonVariant,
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

pub(crate) fn icon(name: &str, size: f32) -> gpui::Svg {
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

/// The maximize button. GPUI's `zoom` on Windows only ever maximizes, so
/// restoring is asked of Windows directly.
pub fn toggle_maximized(window: &mut Window) {
    #[cfg(windows)]
    if window.is_maximized() {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        #[link(name = "user32")]
        extern "system" {
            fn ShowWindowAsync(window: isize, command: i32) -> i32;
        }
        const RESTORE: i32 = 9;
        if let Ok(RawWindowHandle::Win32(handle)) = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            // SAFETY: the handle of the window being drawn.
            unsafe { ShowWindowAsync(handle.hwnd.get(), RESTORE) };
        }
        return;
    }
    window.zoom_window();
}

/// The keys a button's action is on, by its id.
fn action_keys(id: &str) -> Option<&'static str> {
    Some(match id {
        "open-note" => "open",
        "save" => "save",
        "find" => "find",
        "settings" => "settings",
        "new-tab" => "new_note",
        "undo" => "undo",
        "redo" => "redo",
        "fullscreen" => "fullscreen",
        _ => return None,
    })
}

/// `button` with its tip: the label, and its keys if it has any.
pub fn tipped(id: &'static str, label: &'static str, button: impl IntoElement) -> impl IntoElement {
    use gpui::prelude::*;
    let text: SharedString = match action_keys(id).map(crate::actions::keys).filter(|keys| !keys.is_empty() && keys != "Disabled") {
        Some(keys) if !label.ends_with(')') => format!("{label} ({keys})").into(),
        _ => label.into(),
    };
    gpui::div()
        .id(SharedString::from(format!("{id}-tip")))
        .flex_none()
        .child(button)
        .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(text.clone(), 4.0)).into())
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
    let button = ButtonPart::new(id, label, px(44.0))
        .height(px(44.0))
        .variant(ButtonVariant::Text)
        .colors(ButtonColors { content: Some(p.text), ..Default::default() })
        .icon(crate::motion::pressable(id, icon(name, 24.0).text_color(ink), if name == "GearSix" { 0.8 } else { 0.0 }))
        .disabled(!enabled)
        .on_activate(move |window, cx| {
            crate::motion::pressed(id);
            on(window, cx);
        });
    tipped(id, label, button)
}

/// A transparent round icon button with a custom vector icon (used by the animated sidebar toggle).
pub fn icon_button_with(
    id: &'static str,
    label: &'static str,
    p: &Palette,
    icon: impl IntoElement,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let button = ButtonPart::new(id, label, px(44.0))
        .height(px(44.0))
        .variant(ButtonVariant::Text)
        .colors(ButtonColors { content: Some(p.text), ..Default::default() })
        .icon(icon)
        .on_activate(on);
    tipped(id, label, button)
}

/// An icon button with a tonal circle behind it while `on`.
pub fn toggle_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    on_state: bool,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let ink = if on_state { p.on_secondary_container } else { p.text };
    let button = ButtonPart::new(id, label, px(44.0))
        .height(px(44.0))
        .variant(if on_state { ButtonVariant::Filled } else { ButtonVariant::Text })
        .colors(ButtonColors { container: on_state.then_some(p.secondary_container), content: Some(ink), ..Default::default() })
        .icon(icon(name, 24.0).text_color(ink))
        .on_activate(on);
    tipped(id, label, button)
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
        .leading_icon(icon(name, 24.0).text_color(p.text))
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

/// The muted pill with an icon (the toolbar's Export).
pub fn tonal_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    ButtonPart::intrinsic(id, label)
        .height(px(46.0))
        .variant(ButtonVariant::Filled)
        .colors(ButtonColors { container: Some(p.secondary_container), content: Some(p.on_secondary_container), ..Default::default() })
        .leading_icon(icon(name, 24.0).text_color(p.on_secondary_container))
        .on_activate(on)
}
