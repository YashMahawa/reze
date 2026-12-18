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
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size))
}

/// A transparent round icon button, as in the GTK header bar.
pub fn icon_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    p: &Palette,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    ButtonPart::new(id, label, px(44.0))
        .height(px(44.0))
        .variant(ButtonVariant::Text)
        .colors(ButtonColors { content: Some(p.text), ..Default::default() })
        .icon(icon(name, 22.0).text_color(p.text))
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
