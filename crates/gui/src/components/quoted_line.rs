//! The message being answered, in the two places that show it.

use gpui::{
    App, Div, Hsla, InteractiveElement as _, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _,
};
use gpui_component::{ActiveTheme as _, Icon};
use velo_core::{QuotedKind, plain_message_text};

use super::chat_item::icon_for;
use super::parts;
use crate::app::{PreviewGlyph, single_line};
use crate::theme::Metrics;

/// A bar in the author's colour beside their name and one line of what they
/// said.
///
/// Inside a bubble and above the message box are the same thing before and
/// after sending, so both draw this rather than each their own.
pub(super) fn quoted_line(
    name: SharedString,
    hue: Hsla,
    kind: Option<QuotedKind>,
    summary: &str,
    metrics: Metrics,
    cx: &App,
) -> Div {
    // One line with nowhere to put emphasis or a line break: the markers and
    // the breaks come out, the same way they do in a chat row's preview.
    let summary = single_line(&plain_message_text(summary));

    // No `items_center`: the bar has no height of its own and takes the
    // text's by stretching to it.
    div()
        .flex()
        .min_w_0()
        .gap(metrics.space_md())
        .line_height(gpui::relative(1.25))
        .child(
            div()
                .when(cfg!(test), |el| {
                    el.debug_selector(|| "quoted-line-bar".into())
                })
                .w(metrics.selection_bar_width())
                .flex_shrink_0()
                .rounded_full()
                .bg(hue),
        )
        .child(
            parts::detail_stack()
                .when(cfg!(test), |el| {
                    el.debug_selector(|| "quoted-line-text".into())
                })
                .gap(metrics.space_xxs())
                .child(
                    parts::one_line()
                        .text_size(metrics.text_small())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(hue)
                        .child(name),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_xs())
                        .text_size(metrics.text_secondary())
                        .text_color(cx.theme().muted_foreground)
                        .when_some(kind, |el, kind| {
                            el.child(
                                Icon::new(icon_for(PreviewGlyph::quoted(kind)))
                                    .size(metrics.icon_small())
                                    .flex_shrink_0(),
                            )
                        })
                        .child(parts::one_line().min_w_0().child(summary)),
                ),
        )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{Context, IntoElement, Render, Window, px, size};

    use super::*;
    use crate::theme::ActiveProductTheme as _;

    struct Quote(Rc<RefCell<&'static str>>);

    impl Render for Quote {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            quoted_line(
                "Mira".into(),
                cx.theme().primary,
                Some(QuotedKind::Image),
                *self.0.borrow(),
                cx.product().metrics,
                cx,
            )
        }
    }

    #[gpui::test]
    fn the_bar_is_as_tall_as_the_text_and_line_breaks_add_no_rows(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let summary = Rc::new(RefCell::new("One line"));
        let shown = summary.clone();
        let (_, cx) = cx.add_window_view(|_, _| Quote(shown));
        let mut heights = Vec::new();
        for text in ["One line", "One\nmessage\n\nof many\nlines"] {
            *summary.borrow_mut() = text;
            cx.simulate_resize(size(px(300. + heights.len() as f32), px(200.)));
            cx.run_until_parked();
            let bar = cx.debug_bounds("quoted-line-bar").expect("bar");
            let body = cx.debug_bounds("quoted-line-text").expect("text");
            assert_eq!(bar.size.height, body.size.height);
            assert!(bar.size.height > px(20.));
            heights.push(bar.size.height);
        }
        assert_eq!(heights[0], heights[1]);
    }
}
