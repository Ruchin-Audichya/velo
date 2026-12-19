//! The delivery indicator on an outgoing message.
//!
//! Five states, and the shape changes with every one of them: a clock while
//! it is in flight, one tick when the server has it, two when it arrived, two
//! in a contrasting colour when it was read, and a warning when it failed.
//! Colour is never the only difference — read and delivered would otherwise
//! be indistinguishable to a large share of readers, and on a custom palette
//! they might not differ at all.
//!
//! Read and delivered share the double-tick shape, so the colour step is the
//! whole signal. [`crate::theme::Ticks`] resolves both inks per ground once,
//! keeping the seen tick clear of the delivered ink and legible on the
//! surface it actually sits on.

use gpui::{App, Hsla, IntoElement, Pixels, Styled};
use gpui_component::ActiveTheme as _;
use gpui_component::{Icon, IconName};
use velo_core::MessageStatus;

use crate::theme::{ActiveProductTheme as _, Rgb, TickInks};

use super::ProductIcon;

/// The tick for `status`, sized to sit on the same line as its timestamp.
///
/// `ticks` carries the delivered and read inks resolved for the surface this
/// tick is drawn on.
pub fn status_ticks(
    status: MessageStatus,
    size: Pixels,
    ticks: TickInks,
    cx: &App,
) -> impl IntoElement + use<> {
    ticks_for(status, size, ticks.delivered, ticks.read, cx)
}

/// As [`status_ticks`], for a tick sitting on an outgoing bubble.
pub fn bubble_status_ticks(
    status: MessageStatus,
    size: Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let ticks = cx.product().ticks.sent;
    ticks_for(status, size, ticks.delivered, ticks.read, cx)
}

fn ticks_for(
    status: MessageStatus,
    size: Pixels,
    quiet: Rgb,
    read: Rgb,
    cx: &App,
) -> impl IntoElement + use<> {
    let product = cx.product();
    let (icon, colour): (Icon, Hsla) = match status {
        MessageStatus::Pending => (ProductIcon::Clock.into(), product.hsla(quiet)),
        MessageStatus::Sent => (Icon::new(IconName::Check), product.hsla(quiet)),
        MessageStatus::Delivered => (ProductIcon::CheckCheck.into(), product.hsla(quiet)),
        // The one state that earns colour: it is the answer to "did they see
        // it", which is the question the ticks exist for.
        MessageStatus::Read | MessageStatus::Played => {
            (ProductIcon::CheckCheck.into(), product.hsla(read))
        }
        MessageStatus::Failed => (Icon::new(IconName::TriangleAlert), cx.theme().danger),
    };

    icon.size(size).flex_shrink_0().text_color(colour)
}
