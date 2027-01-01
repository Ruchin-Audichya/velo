//! A number in the middle of its pill.
//!
//! Centring a line of text centres its box. The digits are not in the middle
//! of that: a font keeps more room above them than below, and a `1` stands to
//! one side of its own width. The pill is also drawn on whole pixels, and the
//! line beside where that moved it. On a pill of 17 pixels this is a pixel or
//! two, which shows. So the ink is measured, and put in the middle of the pill
//! as it is drawn.

use gpui::prelude::*;
use gpui::{
    App, Bounds, Font, FontFeatures, FontWeight, Pixels, SharedString, TextAlign, TextSystem,
    Window, canvas, div, point, px,
};

/// `pill` with `label` in its middle. The pill centres its content, and has
/// the colour of the text. The room `label` takes is found by `selector`.
pub fn centred_count<P: ParentElement>(
    pill: P,
    label: impl Into<SharedString>,
    size: Pixels,
    weight: FontWeight,
    selector: &'static str,
) -> P {
    let label = label.into();
    // Holds the room, so a long count makes the pill longer.
    let room = div()
        .invisible()
        .debug_selector(move || selector.into())
        .flex_none()
        .whitespace_nowrap()
        .text_size(size)
        .line_height(size)
        .font_weight(weight)
        .font_features(FontFeatures::default())
        .child(label.clone());
    pill.child(room).child(
        canvas(
            |_, _, _| (),
            move |pill, (), window, cx| paint(pill, label, size, weight, window, cx),
        )
        .absolute()
        .inset_0(),
    )
}

fn paint(
    pill: Bounds<Pixels>,
    label: SharedString,
    size: Pixels,
    weight: FontWeight,
    window: &mut Window,
    cx: &mut App,
) {
    let mut style = window.text_style();
    style.font_weight = weight;
    // As wide as they are by themselves, which is how they are measured.
    style.font_features = FontFeatures::default();
    let text = window.text_system().clone();
    let line = text.shape_line(label.clone(), size, &[style.to_run(label.len())], None);
    // Without a measure, the middle of the line is near enough.
    let ink = ink(&text, &style.font(), size, &label).unwrap_or_else(|| {
        Bounds::from_corners(point(px(0.), -line.ascent), point(line.width, line.descent))
    });
    let middle = Bounds::from_corners(
        window.pixel_snap_point(pill.origin),
        window.pixel_snap_point(pill.bottom_right()),
    )
    .center();
    let origin = middle - ink.center() - point(px(0.), line.ascent);
    let height = line.ascent + line.descent;
    if let Err(error) = line.paint(origin, height, TextAlign::Left, None, window, cx) {
        log::warn!("a count could not be drawn: {error:#}");
    }
}

/// Where the ink of `label` is, from the start of its baseline, downwards.
pub(crate) fn ink(
    text: &TextSystem,
    font: &Font,
    size: Pixels,
    label: &str,
) -> Option<Bounds<Pixels>> {
    let id = text.resolve_font(font);
    let mut width = px(0.);
    let mut ink: Option<Bounds<Pixels>> = None;
    for letter in label.chars() {
        // Measured upwards from the baseline.
        let up = text.typographic_bounds(id, size, letter).ok()?;
        let (left, right) = (width + up.left(), width + up.right());
        let (mut top, mut bottom) = (-up.bottom(), -up.top());
        width += text.advance(id, size, letter).ok()?.width;
        // The plus of `99+` hangs beside the digits, and counts for its width.
        if let Some(ink) = ink.filter(|_| !letter.is_ascii_digit()) {
            (top, bottom) = (ink.top(), ink.bottom());
        }
        let letter = Bounds::from_corners(point(left, top), point(right, bottom));
        ink = Some(ink.map_or(letter, |ink| ink.union(&letter)));
    }
    ink
}
