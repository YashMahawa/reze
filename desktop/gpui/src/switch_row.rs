//! A settings switch in its row: the title, what it does, and the switch
//! centred at the row's end. `gpui-material-components`' own `SwitchTile`
//! takes two lines of text for three once they grow past Material's 14 and
//! 16 px, and turns the row 92 px tall with the switch at its top.

use gpui::prelude::*;
use gpui::{div, px, App, Hsla, MouseButton, SharedString, Window};

use crate::i18n::UiLayout;
use crate::palette::Palette;

type Change = std::rc::Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct SwitchRow {
    id: SharedString,
    title: SharedString,
    supporting: Option<SharedString>,
    on: bool,
    muted: Hsla,
    hover: Hsla,
    change: Option<Change>,
}

impl SwitchRow {
    pub fn new(p: &Palette, id: impl Into<SharedString>, title: impl Into<SharedString>, on: bool) -> Self {
        Self { id: id.into(), title: title.into(), supporting: None, on, muted: p.muted, hover: Palette::alpha(p.text, 0.05), change: None }
    }

    pub fn supporting(mut self, text: impl Into<SharedString>) -> Self {
        self.supporting = Some(text.into());
        self
    }

    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(std::rc::Rc::new(change));
        self
    }
}

impl RenderOnce for SwitchRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (on, muted, hover) = (self.on, self.muted, self.hover);
        let mut control = gpui_material_components::Switch::new(self.id.clone(), self.title.clone(), on).show_label(false);
        if let Some(change) = self.change.clone() {
            control = control.on_change(move |next, window, cx| change(next, window, cx));
        }
        div()
            .id(SharedString::from(format!("{}-row", self.id)))
            .w_full()
            .min_h(px(66.0))
            .ui_row()
            .items_center()
            .gap(px(14.0))
            .px(px(18.0))
            .py(px(9.0))
            .rounded(px(18.0))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .when_some(self.change, |d, change| d.on_click(move |_, window, cx| change(!on, window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(div().text_size(crate::theme::ui(crate::theme::BODY)).line_height(gpui::relative(1.35)).child(self.title))
                    .children(self.supporting.map(|text| div().text_size(crate::theme::ui(crate::theme::LABEL)).line_height(gpui::relative(1.4)).text_color(muted).child(text))),
            )
            // The switch answers its own press, so the row must not flip it back.
            .child(div().flex_none().mr(px(-4.0)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(control))
    }
}
