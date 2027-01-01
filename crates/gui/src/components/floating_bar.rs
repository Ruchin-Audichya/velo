//! The bars that float over a conversation: the one with the name above it and
//! the message box below it.
//!
//! Both are this one shape, and what belongs to either is a row inside it
//! rather than a strip of its own: a search or a running call makes the upper
//! bar taller, a scheduled message or a reply the lower one.

use gpui::{App, Div, InteractiveElement as _, Pixels, Styled as _, div};
use gpui_component::ActiveTheme as _;

use crate::theme::liquid_glass::{self, Surface};
use crate::theme::{ActiveProductTheme as _, Metrics};

/// The bar itself, as a column for its rows.
///
/// Solid under every ordinary theme, a see-through window included: messages
/// pass behind it, and its words are not to be read over theirs.
pub fn floating_bar(cx: &App) -> Div {
    let bar = div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .occlude()
        .rounded(cx.product().metrics.composer_radius())
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().popover);
    if liquid_glass::active(cx) {
        liquid_glass::glass_panel(
            liquid_glass::composer_glints(bar, cx),
            Surface::Composer,
            cx,
        )
    } else {
        bar.shadow_md()
    }
}

/// The row that gives a bar its height, `height` counting the bar's outline.
pub fn bar_row(height: Pixels, metrics: Metrics) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .min_h(height - metrics.hairline() * 2.)
}

/// A further row under the name, clear of the bar's round corners.
pub fn bar_extra_row(metrics: Metrics) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(metrics.space_md())
        .px(metrics.space_xl())
        .pb(metrics.space_md())
        .w_full()
}
