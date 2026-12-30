//! The number on an item of the side rail: how much is waiting there.
//!
//! Anything of the rail's that is `target` wide can carry it, an icon or the
//! picture of an account. It stands at the upper right, half way between the
//! glyph and the edge of the rail, and a ring in the rail's own colour cuts it
//! out of whatever it touches. Beside a label it is a plain pill.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, div};

use crate::components::parts;
use crate::theme::{ActiveProductTheme as _, Palette, Rgb, material};

/// The unread label a badge shows: the count, or "99+" past ninety-nine.
#[must_use]
pub fn badge_label(count: usize) -> String {
    if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    }
}

/// How many there are, and whether every one of them is muted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub count: usize,
    pub muted: bool,
}

/// The least a number has to stand out from its own pill.
const READABLE: f32 = 4.5;

/// The pill's colour and the number's, on a rail coloured `ground`.
fn colours(p: &Palette, ground: Rgb, muted: bool) -> (Rgb, Rgb) {
    if !muted {
        // An accent can be any colour, and one of the last two always reads.
        let fill = p.primary;
        let ink = [p.on(fill), ground, Rgb(0xffffff), Rgb(0)]
            .into_iter()
            .find(|ink| ink.contrast(fill) >= READABLE);
        return (fill, ink.unwrap_or(Rgb(0)));
    }
    // As quiet a grey as the number can still be cut out of.
    (72..=100)
        .step_by(4)
        .map(|step| ground.mix(p.muted_foreground, step as f32 / 100.))
        .find(|fill| ground.contrast(*fill) >= READABLE)
        .map_or_else(
            || {
                let fill = p.muted_foreground;
                let white = Rgb(0xffffff);
                let reads = white.contrast(fill) >= READABLE;
                (fill, if reads { white } else { Rgb(0) })
            },
            |fill| (fill, ground),
        )
}

fn pill(id: &str, waiting: Waiting, height: Pixels, cx: &App) -> Div {
    let product = cx.product();
    let (fill, ink) = colours(&product.palette, material::rail_colour(cx), waiting.muted);
    let selector = format!("nav-badge-{id}");
    div()
        .debug_selector(move || selector)
        .flex_shrink_0()
        .h(height)
        .min_w(height)
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .rounded_full()
        .line_height(gpui::relative(1.))
        .font_features(parts::tabular())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .bg(gpui::rgb(fill.0))
        .text_color(gpui::rgb(ink.0))
        .child(
            div()
                .debug_selector(|| "nav-badge-label".into())
                .child(badge_label(waiting.count)),
        )
}

/// The number on an icon or a picture in the middle of a square `target`
/// wide, which has to be `relative`.
pub fn count_on_corner(
    id: &str,
    waiting: Waiting,
    target: Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    let ring = metrics.space_xxs();
    // One digit is a circle, and its middle is where the others have theirs.
    let reach = if waiting.count < 10 {
        metrics.rail_badge_reach() - metrics.hairline()
    } else {
        metrics.rail_badge_reach()
    };
    // Measured from the glyph, so it is as far from it in a wider target.
    div()
        .absolute()
        .top(target / 2. - metrics.rail_badge_rise() - ring)
        .right(target / 2. - reach - ring)
        .p(ring)
        .rounded_full()
        .bg(material::rail_ring(cx))
        .child(
            pill(id, waiting, metrics.rail_badge(), cx)
                .px(metrics.scaled(3.5))
                .text_size(metrics.text_micro()),
        )
}

/// The number at the end of an item with a label.
pub fn count_beside_label(id: &str, waiting: Waiting, cx: &App) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    pill(id, waiting, metrics.rail_badge() + metrics.space_xxs(), cx)
        .px(metrics.space_sm())
        .text_size(metrics.text_meta())
}

#[cfg(test)]
mod tests {
    use super::{READABLE, badge_label, colours};
    use crate::theme::{Preset, Rgb};

    #[test]
    fn counts_past_ninety_nine_read_99_plus() {
        assert_eq!(badge_label(1), "1");
        assert_eq!(badge_label(99), "99");
        assert_eq!(badge_label(100), "99+");
        assert_eq!(badge_label(12_345), "99+");
    }

    #[test]
    fn a_number_reads_on_its_pill_in_every_theme_and_accent() {
        for preset in Preset::ALL {
            let theme = preset.palette();
            for ground in [theme.sidebar, theme.elevated, theme.background] {
                let accents = [0x21c063, 0x767676, 0x808080, 0xffff00, 0x0000ff, 0xe91e63];
                for accent in accents.map(Rgb).into_iter().chain([theme.primary]) {
                    let mut palette = theme;
                    palette.primary = accent;
                    for muted in [false, true] {
                        let (fill, ink) = colours(&palette, ground, muted);
                        assert!(
                            ink.contrast(fill) >= READABLE,
                            "{preset:?}, muted {muted}: {ink} on {fill}"
                        );
                    }
                }
            }
        }
    }
}
