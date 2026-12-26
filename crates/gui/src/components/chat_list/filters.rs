//! Keyboard-accessible conversation filters.

use gpui::{
    App, Bounds, Entity, IntoElement, ParentElement, Pixels, SharedString, Styled, canvas, div,
    prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;

use gpui_component::button::{Button, ButtonVariants as _};
use std::{cell::Cell, rc::Rc, time::Duration};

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
    let selected = Rc::new(Cell::new(None));
    div()
        .relative()
        .flex_shrink_0()
        .flex()
        // Five chips: on a narrow list they wrap to a second line rather
        // than push Archived off the edge.
        .flex_wrap()
        .gap(metrics.space_xs())
        .px(metrics.space_lg())
        .pb(metrics.space_md())
        .child(selection(selected.clone(), metrics))
        .children(ChatFilter::ALL.into_iter().map(|filter| {
            // Only Unread carries a count: it is the one whose number tells
            // you whether pressing it is worth anything.
            let count = (filter == ChatFilter::Unread).then_some(unread_count);
            let chip = render_chip(filter, count, filter == active, entity.clone(), metrics, cx);
            let selected = selected.clone();
            div()
                .relative()
                .flex_shrink_0()
                .when(filter == active, |cell| {
                    cell.child(
                        canvas(
                            move |bounds, _, _| selected.set(Some(bounds)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                })
                .child(chip)
                .into_any_element()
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
    let ink = cx.theme().foreground;
    let idle = cx.theme().muted_foreground;
    Button::new(SharedString::from(format!("filter-{}", filter.id())))
        .ghost()
        .h(metrics.filter_chip_height())
        // Wide enough that the shortest label is still a pill, not a circle.
        .min_w(metrics.filter_chip_height() * 1.5)
        .px(metrics.space_sm())
        .rounded_full()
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
        })
}

/// The selected chip reports its final wrapped bounds in prepaint. A single
/// layer beneath every label slides and changes width without moving hit boxes.
fn selection(
    selected: Rc<Cell<Option<Bounds<Pixels>>>>,
    metrics: Metrics,
) -> impl IntoElement + use<> {
    canvas(
        |_, _, _| (),
        move |row, _, window, cx| {
            let Some(mut bounds) = selected.get() else {
                return;
            };
            let profile = gpui_base::Spring::new(Duration::from_millis(220))
                .with_epsilon(0.1)
                .with_travel(crate::motion::continuous(crate::motion::level()));
            let offset = bounds.origin - row.origin;
            bounds.origin.x =
                row.origin.x + gpui_base::spring("filter-pill-x", offset.x, profile, window, cx);
            bounds.origin.y =
                row.origin.y + gpui_base::spring("filter-pill-y", offset.y, profile, window, cx);
            bounds.size.width =
                gpui_base::spring("filter-pill-width", bounds.size.width, profile, window, cx);
            let primary = cx.theme().primary;
            let fill = gpui::linear_gradient(
                165.,
                gpui::linear_color_stop(primary.opacity(0.32), 0.),
                gpui::linear_color_stop(primary.opacity(0.12), 1.),
            );
            window.paint_quad(gpui::quad(
                bounds,
                bounds.size.height * 0.5,
                fill,
                metrics.hairline(),
                primary.opacity(0.68),
                Default::default(),
            ));
        },
    )
    .absolute()
    .inset_0()
}
