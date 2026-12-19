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
//! whole signal. [`Palette::read_tick`] picks and, when needed, lifts a
//! colour that clears the contrast floor on the surface the tick actually
//! sits on and stays clearly apart from the delivered ink.

use gpui::{App, Hsla, IntoElement, Pixels, Styled};
use gpui_component::ActiveTheme as _;
use gpui_component::{Icon, IconName};
use velo_core::MessageStatus;

use crate::theme::{ActiveProductTheme as _, Palette, Rgb};

use super::ProductIcon;

/// The tick for `status`, sized to sit on the same line as its timestamp.
///
/// `ground` is the surface behind the tick: the quiet ink is the theme's
/// metadata ink, and the read colour is measured against that ground.
pub fn status_ticks(
    status: MessageStatus,
    size: Pixels,
    ground: Rgb,
    cx: &App,
) -> impl IntoElement + use<> {
    let product = cx.product();
    let quiet = product.palette.subtle_foreground;
    ticks(status, size, quiet, ground, &product.palette, cx)
}

/// As [`status_ticks`], for a tick sitting on an outgoing bubble.
///
/// The bubble is already the brand colour, so the quiet ink lifts out of the
/// bubble's own hue, and the read colour is measured against the bubble.
pub fn bubble_status_ticks(
    status: MessageStatus,
    size: Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let product = cx.product();
    let palette = &product.palette;
    let quiet = palette.bubble_tick();
    ticks(status, size, quiet, palette.message_sent, palette, cx)
}

fn ticks(
    status: MessageStatus,
    size: Pixels,
    quiet: Rgb,
    ground: Rgb,
    palette: &Palette,
    cx: &App,
) -> impl IntoElement + use<> {
    let product = cx.product();
    let (icon, colour): (Icon, Hsla) = match status {
        MessageStatus::Pending => (ProductIcon::Clock.into(), product.hsla(quiet)),
        MessageStatus::Sent => (Icon::new(IconName::Check), product.hsla(quiet)),
        MessageStatus::Delivered => (ProductIcon::CheckCheck.into(), product.hsla(quiet)),
        // The one state that earns colour: it is the answer to "did they see
        // it", which is the question the ticks exist for. Measured against
        // the surface it is drawn on, and against the double tick it was a
        // moment ago, so "read" never looks like "delivered".
        MessageStatus::Read | MessageStatus::Played => (
            ProductIcon::CheckCheck.into(),
            product.hsla(palette.read_tick(ground, quiet)),
        ),
        MessageStatus::Failed => (Icon::new(IconName::TriangleAlert), cx.theme().danger),
    };

    icon.size(size).flex_shrink_0().text_color(colour)
}
