//! Keyboard-accessible conversation filters.

use gpui::{
    App, Bounds, Div, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement,
    Pixels, SharedString, Styled, canvas, div, prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon};
use std::{cell::Cell, rc::Rc, time::Duration};

use crate::app::{ChatFilter, WhatsAppApp};
use crate::components::ProductIcon;
use crate::components::centred_count::centred_count;
use crate::components::nav_rail::badge_label;
use crate::theme::Metrics;

const HEIGHT: f32 = 38.;
/// An icon keeps this much when the name of the chosen filter is long.
const NARROWEST: f32 = 30.;

/// The filters above the list, in one line at every width.
///
/// Each is an icon, and the chosen one also says its name: which one is
/// active has to stay visible while the list is being read, or nothing tells
/// why the list is short.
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
        .px(metrics.space_lg())
        .pb(metrics.space_sm())
        .child(selection(selected.clone()))
        .children(ChatFilter::ALL.into_iter().map(|filter| {
            // Only Unread carries a count: it is the one whose number tells
            // you whether pressing it is worth anything.
            let count = if filter == ChatFilter::Unread {
                unread_count
            } else {
                0
            };
            let chosen = filter == active;
            let selected = selected.clone();
            div()
                .relative()
                .map(|cell| {
                    if chosen {
                        cell.min_w_0().child(
                            canvas(
                                move |bounds, _, _| selected.set(Some(bounds)),
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                    } else {
                        cell.flex_1().min_w(metrics.scaled(NARROWEST))
                    }
                })
                .child(render_filter(
                    filter,
                    count,
                    chosen,
                    entity.clone(),
                    metrics,
                    cx,
                ))
        }))
}

fn icon(filter: ChatFilter, count: usize) -> ProductIcon {
    match filter {
        ChatFilter::All => ProductIcon::Messages,
        // The number stands where the dot would be.
        ChatFilter::Unread if count > 0 => ProductIcon::MessageSquare,
        ChatFilter::Unread => ProductIcon::MessageDot,
        ChatFilter::Personal => ProductIcon::Person,
        ChatFilter::Groups => ProductIcon::Users,
        ChatFilter::Archived => ProductIcon::Archive,
    }
}

fn render_filter(
    filter: ChatFilter,
    count: usize,
    chosen: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let id = SharedString::from(format!("filter-{}", filter.id()));
    let said = if count > 0 {
        format!("{} {count}", filter.label())
    } else {
        filter.label().to_owned()
    };
    Button::new(id.clone())
        .ghost()
        .debug_selector(move || id.to_string())
        .h(metrics.scaled(HEIGHT))
        .w_full()
        .min_w_0()
        .px(metrics.scaled(if chosen { 14. } else { 0. }))
        .rounded_full()
        .toggled(chosen)
        .accessibility_label(said)
        .when(!chosen, |button| button.tooltip(filter.label()))
        .text_color(if chosen {
            cx.theme().foreground
        } else {
            cx.theme().muted_foreground
        })
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(metrics.scaled(7.))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(Icon::new(icon(filter, count)).size(metrics.scaled(19.)))
                        .when(!chosen && count > 0, |el| {
                            el.child(
                                number(count, metrics, cx)
                                    .absolute()
                                    .left(metrics.scaled(11.))
                                    .top(metrics.scaled(-8.)),
                            )
                        }),
                )
                .when(chosen, |el| {
                    el.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(metrics.text_secondary())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(filter.label()),
                    )
                    .when(count > 0, |el| el.child(number(count, metrics, cx)))
                }),
        )
        .cursor_pointer()
        .on_click(move |_, _window, cx| {
            entity.update(cx, |app, cx| app.set_chat_filter(filter, cx));
        })
}

fn number(count: usize, metrics: Metrics, cx: &App) -> Div {
    let pill = div()
        .flex_none()
        .h(metrics.scaled(17.))
        .min_w(metrics.scaled(17.))
        .px(metrics.scaled(4.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(cx.theme().primary)
        .text_color(cx.theme().primary_foreground);
    centred_count(
        pill,
        badge_label(count),
        metrics.scaled(11.),
        FontWeight::BOLD,
        "filter-count",
    )
}

/// The chosen filter reports its bounds in prepaint. A single layer beneath
/// every icon slides and changes width without moving hit boxes.
fn selection(selected: Rc<Cell<Option<Bounds<Pixels>>>>) -> impl IntoElement + use<> {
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
            bounds.size.width =
                gpui_base::spring("filter-pill-width", bounds.size.width, profile, window, cx);
            window.paint_quad(
                gpui::fill(bounds, cx.theme().primary.opacity(0.28))
                    .corner_radii(bounds.size.height * 0.5),
            );
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_filter_has_an_icon_of_its_own() {
        for count in [0, 3] {
            let mut paths = ChatFilter::ALL
                .map(|filter| icon(filter, count).path())
                .to_vec();
            paths.sort_unstable();
            paths.dedup();
            assert_eq!(paths.len(), ChatFilter::ALL.len());
        }
    }
}
