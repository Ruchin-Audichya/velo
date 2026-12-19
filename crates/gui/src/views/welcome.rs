//! Shared launch and linking surfaces. Never paint account artwork before sign-in.
use crate::components::ProductIcon;
use crate::theme::ActiveProductTheme as _;
use gpui::{App, IntoElement, ParentElement, Styled, div, linear_color_stop, linear_gradient};
use gpui_component::{ActiveTheme as _, Icon};

pub(super) fn frame(
    id: &'static str,
    width: f32,
    content: gpui::Div,
    cx: &App,
) -> impl IntoElement + use<> {
    let t = cx.product();
    let p = t.palette;
    let m = t.metrics;
    let background = linear_gradient(
        135.,
        linear_color_stop(t.hsla(p.background.mix(p.ring, 0.15)), 0.),
        linear_color_stop(t.hsla(p.background.mix(p.success, 0.07)), 1.),
    );
    let card = div()
        .w_full()
        .max_w(m.scaled(width))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(m.space_xxl())
        .p(m.space_xxxl())
        .rounded(m.radius_xl())
        .bg(cx.theme().popover)
        .shadow_lg()
        .child(content);
    div().size_full().bg(background).child(
        super::centered_view(id, m.space_lg())
            .surface(gpui::transparent_black())
            .child(card),
    )
}

pub(super) fn brand(cx: &App) -> impl IntoElement + use<> {
    let m = cx.product().metrics;
    div()
        .flex()
        .items_center()
        .gap(m.space_md())
        .child(
            div()
                .size(m.scaled(48.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(m.radius_lg())
                .bg(cx.theme().primary.opacity(0.12))
                .child(
                    Icon::from(ProductIcon::VeloMark)
                        .size(m.scaled(32.))
                        .text_color(cx.theme().primary),
                ),
        )
        .child(
            div()
                .text_size(m.text_title())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child("Velo"),
        )
}
