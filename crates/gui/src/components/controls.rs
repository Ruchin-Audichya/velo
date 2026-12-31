//! The controls every list and page has, each in its one shape: the field a
//! search is typed into and the tab that narrows a list.

use gpui::{App, Background, Div, ElementId, Entity, Hsla, IntoElement, SharedString, div};
use gpui::{ParentElement as _, Styled as _, prelude::FluentBuilder as _};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::{ActiveTheme as _, Icon, IconName, Selectable as _};

use crate::components::{parts, text_field};
use crate::theme::{ActiveProductTheme as _, Metrics};

/// A search field on the window's ground, where the lists are.
pub fn search_field(input: &Entity<InputState>, cx: &App) -> Input {
    text_field(input)
        .rounded_full()
        .prefix(Icon::new(IconName::Search).text_color(cx.theme().muted_foreground))
        .cleanable(true)
}

/// A search field on a page, a panel or a floating bar, whose own colour the
/// field would otherwise have.
pub fn search_field_on_page(input: &Entity<InputState>, cx: &App) -> Input {
    search_field(input, cx).bg(cx.theme().secondary)
}

/// What the chosen tab is filled with.
pub fn chosen_fill(cx: &App) -> Background {
    let primary = cx.theme().primary;
    gpui::linear_gradient(
        165.,
        gpui::linear_color_stop(primary.opacity(0.32), 0.),
        gpui::linear_color_stop(primary.opacity(0.12), 1.),
    )
}

/// And its outline.
pub fn chosen_edge(cx: &App) -> Hsla {
    cx.theme().primary.opacity(0.68)
}

/// A tab that narrows what is listed: a word, and a pill behind the chosen one.
pub fn filter_tab(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    chosen: bool,
    cx: &App,
) -> Button {
    filter_tab_label(id, label, chosen, cx)
        .border_1()
        .border_color(gpui::transparent_black())
        .when(chosen, |tab| {
            tab.bg(chosen_fill(cx)).border_color(chosen_edge(cx))
        })
}

/// The same tab without its pill, for a row that draws one and lets it slide.
pub fn filter_tab_label(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    chosen: bool,
    cx: &App,
) -> Button {
    let metrics = cx.product().metrics;
    let label = label.into();
    Button::new(id)
        .ghost()
        .h(metrics.filter_chip_height())
        .px(metrics.space_sm())
        .rounded_full()
        .selected(chosen)
        .toggled(chosen)
        .tab_stop(true)
        .accessibility_label(label.clone())
        .flex()
        .items_center()
        .gap(metrics.space_sm())
        .flex_shrink_0()
        .text_size(metrics.text_small())
        // Use one weight across states so a click cannot wrap a neighbour.
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(if chosen {
            cx.theme().foreground
        } else {
            cx.theme().muted_foreground
        })
        .when(chosen, |tab| tab.bg(gpui::transparent_black()))
        .child(label)
        .cursor_pointer()
}

/// How many a tab would show, behind its word.
pub fn tab_count(count: usize, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .font_features(parts::tabular())
        .text_size(metrics.text_meta())
        .text_color(cx.theme().foreground)
        .child(count.to_string())
}

/// A row of tabs, which wraps where it is narrow rather than push one off the
/// edge.
pub fn tab_row(metrics: Metrics) -> Div {
    div()
        .flex_shrink_0()
        .flex()
        .flex_wrap()
        .gap(metrics.space_xs())
}
