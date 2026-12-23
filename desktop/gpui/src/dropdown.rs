//! A setting's choice as a pill: the value and a caret, opening the list of
//! choices under it as a menu card.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{anchored, deferred, div, px, uniform_list, App, ClickEvent, ElementId, FontWeight, MouseButton, ScrollStrategy, SharedString, UniformListScrollHandle, Window};

use crate::a11y::Named;
use crate::focus_ring::KeyFocus;
use crate::i18n::UiLayout;
use crate::palette::Palette;

const ROW: f32 = 44.0;
/// How many choices show before the list scrolls.
const SHOWN: usize = 8;

pub type Pick = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
pub type Toggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;

pub struct Dropdown<'a> {
    pub id: &'static str,
    pub title: SharedString,
    /// (value, words) in order.
    pub options: Rc<Vec<(SharedString, SharedString)>>,
    pub chosen: SharedString,
    pub open: bool,
    pub scroll: &'a UniformListScrollHandle,
    pub height: f32,
}

impl Dropdown<'_> {
    pub fn element(self, p: &Palette, toggle: Toggle, pick: Pick) -> gpui::Div {
        let Self { id, title, options, chosen, open, scroll, height } = self;
        let at = options.iter().position(|(value, _)| *value == chosen);
        let label = at.map_or_else(|| chosen.clone(), |at| options[at].1.clone());
        let ground = p.surface_high.blend(Palette::alpha(p.text, 0.08));
        let hover = p.surface_high.blend(Palette::alpha(p.text, 0.13));
        let opener = toggle.clone();
        let scroller = scroll.clone();
        let pill = div()
            .id(id)
            .named(gpui::Role::Button, title)
            .aria_value(label.to_string())
            .aria_expanded(open)
            .flex_none()
            .ui_row()
            .items_center()
            .gap(px(4.0))
            .h(px(height))
            .max_w(px(300.0))
            .ui_padding(px(16.0), px(9.0))
            .rounded_full()
            .bg(ground)
            .hover(move |s| s.bg(hover))
            .cursor_pointer()
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .font_weight(FontWeight(600.0))
            .child(div().min_w(px(0.0)).truncate().child(label))
            .child(crate::chrome::icon("CaretDown", 20.0).flex_none().text_color(p.text))
            .key_focus(p.primary)
            .on_click(move |_: &ClickEvent, window, cx| {
                if let Some(at) = at {
                    scroller.scroll_to_item(at, ScrollStrategy::Center);
                }
                opener(!open, window, cx);
            });
        let list = open.then(|| {
            let count = options.len();
            let palette = p.clone();
            let close = toggle.clone();
            let rows = uniform_list((id, 1usize), count, move |range, _, _| {
                range
                    .map(|index| {
                        let (value, words) = options[index].clone();
                        let on = value == chosen;
                        let (pick, close) = (pick.clone(), toggle.clone());
                        crate::menu::row(ElementId::from((id, index + 2)), words, None, None, true, &palette)
                            .named(gpui::Role::ListBoxOption, options[index].1.clone())
                            .aria_selected(on)
                            .h(px(ROW))
                            .when(on, |d| d.bg(palette.secondary_container).text_color(palette.on_secondary_container).font_weight(FontWeight(700.0)))
                            .key_focus(palette.primary)
                            .on_click(move |_, window, cx| {
                                pick(value.clone(), window, cx);
                                close(false, window, cx);
                            })
                    })
                    .collect::<Vec<_>>()
            })
            .track_scroll(scroll)
            .h(px(ROW * count.min(SHOWN) as f32))
            .w_full();
            let card = div()
                .id((id, 0usize))
                .role(gpui::Role::ListBox)
                .occlude()
                .w(px(260.0))
                .p(px(5.0))
                .rounded(px(20.0))
                .bg(p.surface_high.blend(Palette::alpha(p.text, 0.04)))
                .border_1()
                .border_color(Palette::alpha(p.outline, 0.7))
                .shadow(Palette::drop_shadow(10.0, 30.0, 0.38))
                .text_color(p.text)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down_out(move |_, window, cx| {
                    // A press on the pill only closes; it must not reopen.
                    cx.stop_propagation();
                    close(false, window, cx);
                })
                .child(rows);
            deferred(anchored().snap_to_window_with_margin(px(8.0)).child(div().pt(px(4.0)).child(card))).with_priority(3)
        });
        div().flex_none().flex().flex_col().items_end().child(pill).children(list)
    }
}
