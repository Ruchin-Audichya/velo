//! Keyboard-accessible conversation filters.

use gpui::{App, Entity, IntoElement, ParentElement, SharedString, Styled, div};
use gpui_component::ActiveTheme as _;
use gpui_component::Selectable as _;
use gpui_component::button::{Button, ButtonVariants as _};

use crate::app::{ChatFilter, WhatsAppApp};
use crate::theme::Metrics;

/// The filter chips above the list.
///
/// Chips rather than a `Select`: there are three, they are mutually
/// exclusive, and which one is active has to stay visible while the list is
/// being read — a collapsed control would hide the reason the list is short.
pub fn render_filters(
    active: ChatFilter,
    unread_count: usize,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    div()
        .flex_shrink_0()
        .flex()
        // Five chips: on a narrow list they wrap to a second line rather
        // than push Archived off the edge.
        .flex_wrap()
        .gap(metrics.space_xs())
        .px(metrics.space_lg())
        .pb(metrics.space_md())
        .children(ChatFilter::ALL.into_iter().map(|filter| {
            // Only Unread carries a count: it is the one whose number tells
            // you whether pressing it is worth anything.
            let count = (filter == ChatFilter::Unread).then_some(unread_count);
            render_chip(filter, count, filter == active, entity.clone(), metrics, cx)
        }))
}

fn render_chip(
    filter: ChatFilter,
    count: Option<usize>,
    is_selected: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let primary = cx.theme().primary;

    let glass =
        crate::theme::liquid_glass::active(cx) || crate::theme::material::native_enabled(cx);
    let ink = cx.theme().foreground;
    let idle = cx.theme().muted_foreground;
    let button = Button::new(SharedString::from(format!("filter-{}", filter.id())))
        .ghost()
        .selected(is_selected)
        .h(metrics.filter_chip_height())
        .px(metrics.space_sm())
        .rounded(if glass {
            metrics.filter_chip_height() * 0.5
        } else {
            metrics.radius_md()
        })
        .border_b_2()
        .border_color(primary.opacity(0.))
        .toggled(is_selected)
        .accessibility_label(filter.label())
        .flex()
        .items_center()
        .gap(metrics.space_sm())
        .flex_shrink_0()
        .text_size(metrics.text_small())
        // Use one weight across states so a click cannot wrap a neighbour.
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(if is_selected { ink } else { idle })
        .child(filter.label())
        .children(count.filter(|c| *c > 0).map(|count| {
            div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .font_features(crate::components::parts::tabular())
                .text_size(metrics.text_meta())
                .text_color(cx.theme().foreground)
                .child(count.to_string())
        }))
        .cursor_pointer()
        .on_click(move |_, _window, cx| {
            entity.update(cx, |app, cx| app.set_chat_filter(filter, cx));
        });
    crate::motion::transition(
        button,
        SharedString::from(format!("filter-surface-{}", filter.id())),
        is_selected,
        move |button, value| {
            let amount = value.clamp(0., 1.);
            if amount == 0. {
                return button;
            }
            if glass {
                return button
                    .bg(gpui::linear_gradient(
                        160.,
                        gpui::linear_color_stop(primary.opacity(0.23 * amount), 0.),
                        gpui::linear_color_stop(primary.opacity(0.09 * amount), 1.),
                    ))
                    .shadow(vec![
                        gpui::BoxShadow::new(
                            metrics.hairline(),
                            metrics.hairline(),
                            ink.opacity(0.32 * amount),
                        )
                        .inset(),
                    ])
                    .border_color(primary.opacity(0.70 * amount));
            }
            button
                .bg(primary.opacity(0.16 * amount))
                .border_color(primary.opacity(0.80 * amount))
        },
    )
}
