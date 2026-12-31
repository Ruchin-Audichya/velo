//! One answer of a poll, as every place that lists answers draws it.
//!
//! The look of an answer is decided here and nowhere else: a row that fills
//! up from the left with its share of the voters, the mark in front, the
//! newest faces and the count at the end. Whoever lists answers says what is
//! true of each and makes the row clickable or not.

use gpui::{
    AnyElement, App, Corners, Hsla, IntoElement, ParentElement, Pixels, SharedString, Styled, div,
    prelude::FluentBuilder as _,
};
use gpui_component::button::ButtonCustomVariant;
use gpui_component::{Icon, IconName, h_flex};

use crate::components::{Avatar, ProductIcon, parts};
use crate::theme::{ActiveProductTheme as _, Metrics, Palette, Rgb};

/// One voter's picture.
#[derive(Clone, Debug, PartialEq)]
pub struct PollFace {
    pub jid: SharedString,
    /// The cache key of their profile picture, when there is one.
    pub picture: Option<String>,
    /// Drawn where there is no picture. `None` for somebody without a name.
    pub letter: Option<SharedString>,
}

/// The letter that stands for a name. Names may open with a sign or an emoji.
pub fn letter_of(name: &str) -> Option<SharedString> {
    let first = name.chars().find(|ch| ch.is_alphabetic())?;
    Some(first.to_uppercase().collect::<String>().into())
}

/// Where our own vote stands on an answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PollMark {
    #[default]
    Open,
    Chosen,
    /// Chosen here, and on its way.
    Sending,
    /// Tapped here, and the vote did not go through.
    Failed,
}

/// The inks of a poll on one kind of bubble.
#[derive(Clone, Copy)]
pub struct PollInks {
    pub accent: Hsla,
    on_accent: Hsla,
    ground: Hsla,
    pub row: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub fill: Hsla,
    /// Behind the faces of an answer while the pointer is on them.
    field: Hsla,
    /// The row of a person, quieter than an answer's.
    pub person: Hsla,
}

/// The theme's accent, or its text ink where the accent would drown in the
/// bubble: some presets make the bubble out of the accent itself.
fn accent_on(ground: Rgb, palette: &Palette) -> Rgb {
    if palette.primary.contrast(ground) >= 2.5 {
        palette.primary
    } else {
        palette.foreground
    }
}

/// How strongly the fill lies over a row: as strong as it may be with the
/// answer still easy to read on it.
fn fill_strength(row: Rgb, accent: Rgb, ink: Rgb, wanted: f32) -> f32 {
    let mut strength = wanted;
    while strength > 0.12 && row.mix(accent, strength).contrast(ink) < 4.5 {
        strength -= 0.02;
    }
    strength
}

impl PollInks {
    pub fn on_bubble(is_from_me: bool, cx: &App) -> Self {
        let product = cx.product();
        let palette = &product.palette;
        let ground = if is_from_me {
            palette.message_sent
        } else {
            palette.message_received
        };
        Self::on(ground, if is_from_me { 0.02 } else { 0. }, cx)
    }

    /// `step`: how much stronger the rows are, on a ground that is coloured.
    fn on(ground: Rgb, step: f32, cx: &App) -> Self {
        let product = cx.product();
        let palette = &product.palette;
        let accent = accent_on(ground, palette);
        let ink = product.hsla(palette.foreground);
        let wanted = if product.preset.is_dark() { 0.34 } else { 0.27 };
        let strength = fill_strength(
            ground.mix(palette.foreground, 0.07 + step),
            accent,
            palette.foreground,
            wanted,
        );
        Self {
            accent: product.hsla(accent),
            on_accent: product.hsla(palette.on(accent)),
            ground: product.hsla(ground),
            row: ink.opacity(0.07 + step),
            hover: ink.opacity(0.14 + step),
            pressed: ink.opacity(0.19 + step),
            fill: product.hsla(accent).opacity(strength),
            field: ink.opacity(0.17),
            person: ink.opacity(0.035),
        }
    }

    /// The row under the pointer, for the button that holds it. The button
    /// needs [`Self::row`] as its `bg` as well: at rest a custom button shows
    /// only a fifth of its own colour.
    pub fn button(&self, cx: &App) -> ButtonCustomVariant {
        ButtonCustomVariant::new(cx)
            .color(self.row)
            .hover(self.hover)
            .active(self.pressed)
    }

    /// The field behind the faces, which opens who they are.
    pub fn faces_button(&self, cx: &App) -> ButtonCustomVariant {
        ButtonCustomVariant::new(cx)
            .hover(self.field)
            .active(self.field)
    }
}

/// Answers in the small picture of a poll.
pub const PICTURED: usize = 3;

/// The share of the voters each of the first [`PICTURED`] answers has.
pub fn shares(poll: &velo_core::PollContent) -> Vec<f32> {
    let voters = poll.votes.len().max(1) as f32;
    (0u32..)
        .zip(&poll.options)
        .filter(|(_, name)| !name.is_empty())
        .take(PICTURED)
        .map(|(ix, _)| poll.voters(ix).count() as f32 / voters)
        .collect()
}

/// A poll in a cell of `size`: its first answers as bars, each filled as far
/// as it is in the poll itself.
pub fn render_small_bars(shares: &[f32], size: Pixels, cx: &App) -> gpui::Div {
    use gpui_component::ActiveTheme as _;
    let thick = size * 0.175;
    gpui_component::v_flex()
        .flex_shrink_0()
        .size(size)
        .justify_center()
        .gap(size * 0.125)
        .children(shares.iter().map(|share| {
            div()
                .w_full()
                .h(thick)
                .rounded_full()
                .bg(cx.theme().muted_foreground.opacity(0.28))
                .when(*share > 0., |bar| {
                    bar.child(
                        div()
                            .h_full()
                            .w(gpui::relative(share.clamp(0., 1.)))
                            // Never shorter than its own round ends.
                            .min_w(thick)
                            .rounded_full()
                            .bg(cx.theme().primary),
                    )
                })
        }))
}

/// How many voted, or `None` where nobody is known to have.
pub fn voted_text(voters: usize, more: bool) -> Option<String> {
    match (voters, more) {
        (0, _) => None,
        (1, false) => Some(crate::tr!(OneVoted).to_string()),
        (count, false) => Some(crate::tr!(voted, count)),
        (count, true) => Some(crate::tr!(voted, format!("{count}+"))),
    }
}

/// The corners of the row at `place` in a stack of `count`: round on the
/// outside of the stack, nearly square where two rows meet.
pub fn row_corners(place: usize, count: usize, metrics: Metrics) -> Corners<Pixels> {
    let round = metrics.radius_md();
    let joint = metrics.radius_bubble_joint();
    let top = if place == 0 { round } else { joint };
    let bottom = if place + 1 >= count { round } else { joint };
    Corners {
        top_left: top,
        top_right: top,
        bottom_left: bottom,
        bottom_right: bottom,
    }
}

/// The votes of an answer, once anybody is known to have voted at all.
pub struct PollTally<'a> {
    pub count: usize,
    pub voters: usize,
    /// The newest of them, as many as there is room for.
    pub faces: &'a [PollFace],
}

impl PollTally<'_> {
    fn share(&self) -> f32 {
        if self.voters == 0 {
            0.
        } else {
            (self.count as f32 / self.voters as f32).clamp(0., 1.)
        }
    }
}

/// Wraps the faces and the count of an answer, to make a button of them.
pub type AroundTally = Box<dyn FnOnce(AnyElement) -> AnyElement>;

/// What one answer has to show.
pub struct PollRow<'a> {
    /// Names the row for its fill, which glides when a vote comes in.
    pub key: SharedString,
    pub text: SharedString,
    /// Whether the poll takes one answer, which makes the mark round.
    pub single: bool,
    /// `None` draws no mark at all, where there is nothing to vote for.
    pub mark: Option<PollMark>,
    /// Not one of the answers, and said more quietly.
    pub quiet: bool,
    pub tally: Option<PollTally<'a>>,
    pub around_tally: Option<AroundTally>,
    pub corners: Corners<Pixels>,
}

/// The inside of a row. It brings its own padding and fills its container.
pub fn render_poll_row(
    row: PollRow<'_>,
    inks: PollInks,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let share = row.tally.as_ref().map_or(0., PollTally::share);
    let corners = row.corners;
    let foreground = if row.quiet {
        parts::subtle(cx)
    } else {
        cx.product().hsla(cx.product().palette.foreground)
    };
    let key = row.key.clone();
    let around = row.around_tally;
    h_flex()
        .relative()
        .w_full()
        .min_w_0()
        .min_h(metrics.icon_button() + metrics.space_sm())
        .items_center()
        .gap(metrics.space_md())
        .pl(metrics.scaled(10.))
        .pr(metrics.space_lg())
        .py(metrics.space_sm())
        .child(crate::motion::glide_over(
            crate::motion::CHANGE,
            div()
                .absolute()
                .top_0()
                .left_0()
                .h_full()
                .rounded_tl(corners.top_left)
                .rounded_bl(corners.bottom_left)
                .bg(inks.fill),
            SharedString::from(format!("poll-fill-{}", row.key)),
            share,
            move |el, share| {
                let share = share.clamp(0., 1.);
                el.w(gpui::relative(share)).when(share > 0.98, |el| {
                    el.rounded_tr(corners.top_right)
                        .rounded_br(corners.bottom_right)
                })
            },
        ))
        .children(
            row.mark
                .map(|mark| render_mark(mark, row.single, &row.key, inks, metrics, cx)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                // A button keeps its text on one line.
                .whitespace_normal()
                .text_size(metrics.text_message())
                .text_color(foreground)
                .child(row.text),
        )
        .children(row.tally.map(|tally| {
            let tally = h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(metrics.space_sm())
                .when(!tally.faces.is_empty(), |el| {
                    el.child(render_faces(
                        &key,
                        tally.faces,
                        tally.count,
                        inks.ground,
                        metrics,
                        cx,
                    ))
                })
                .child(
                    div()
                        .min_w(metrics.scaled(10.))
                        .text_right()
                        .font_features(parts::tabular())
                        .text_size(metrics.text_body())
                        .text_color(foreground)
                        .child(tally.count.to_string()),
                )
                .into_any_element();
            match around {
                Some(around) => around(tally),
                None => tally,
            }
        }))
}

/// The newest voters, overlapping, and how many more there are.
fn render_faces(
    key: &SharedString,
    faces: &[PollFace],
    count: usize,
    ground: Hsla,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let size = metrics.scaled(20.);
    let ring = metrics.bar_thin() * 0.75;
    let more = count.saturating_sub(faces.len());
    let disc = size + ring * 2.;
    let step = disc - size * 0.4;
    // Counted from the right, where the faces stay when a new one joins in
    // front and the others move over for it.
    let after = |place: usize| (faces.len() - 1 - place) as f32;
    h_flex()
        .flex_shrink_0()
        .items_center()
        .child(
            div()
                .relative()
                .flex_shrink_0()
                .h(disc)
                .w(disc + step * after(0))
                .children(faces.iter().enumerate().map(|(place, face)| {
                    // The ring is the bubble itself, so one face reads as
                    // lying over the next rather than running into it.
                    crate::motion::glide_over(
                        crate::motion::CHANGE,
                        div()
                            .absolute()
                            .top_0()
                            .p(ring)
                            .rounded_full()
                            .bg(ground)
                            .child(render_face(face, size, ground, cx)),
                        SharedString::from(format!("poll-face-{key}-{}", face.jid)),
                        after(place),
                        move |el, after| el.right(step * after),
                    )
                })),
        )
        .when(more > 0, |el| {
            el.child(
                div()
                    .pl(metrics.space_xxs())
                    .font_features(parts::tabular())
                    .text_size(metrics.text_meta())
                    .text_color(parts::subtle(cx))
                    .child(format!("+{more}")),
            )
        })
}

/// A picture, else a letter in the person's own colour, else the silhouette.
pub fn render_face(face: &PollFace, size: Pixels, ground: Hsla, cx: &App) -> AnyElement {
    let has_picture = face
        .picture
        .as_ref()
        .is_some_and(|key| crate::session::get_avatar_image(key).is_some());
    match face.letter.clone().filter(|_| !has_picture) {
        Some(letter) => {
            let product = cx.product();
            let disc = product.palette.speaker(&face.jid);
            div()
                .size(size)
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(product.hsla(disc))
                .text_size(size * 0.52)
                .line_height(size)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(product.hsla(product.palette.on(disc)))
                .child(letter)
                .into_any_element()
        }
        None => Avatar::new(face.jid.clone(), "", size)
            .picture(face.picture.clone(), None)
            .on(ground)
            .into_any_element(),
    }
}

/// Round where one answer can be chosen, square where several can.
pub fn render_mark(
    mark: PollMark,
    single: bool,
    key: &SharedString,
    inks: PollInks,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let product = cx.product();
    let danger = product.palette.danger;
    let (edge, disc, glyph) = match mark {
        PollMark::Open => (product.hsla(product.palette.muted_foreground), None, None),
        // Its disc and tick are the ones that fill in below.
        PollMark::Chosen => (inks.accent, None, None),
        PollMark::Sending => (
            inks.accent,
            None,
            Some((Icon::from(ProductIcon::ClockHands), inks.accent)),
        ),
        PollMark::Failed => (
            product.hsla(danger),
            Some(product.hsla(danger)),
            Some((
                Icon::from(ProductIcon::Exclamation),
                product.hsla(product.palette.on(danger)),
            )),
        ),
    };
    let shape = move |el: gpui::Div| {
        if single {
            el.rounded_full()
        } else {
            el.rounded(metrics.scaled(6.))
        }
    };
    let line = metrics.scaled(1.5);
    let filled = if mark == PollMark::Chosen { 1. } else { 0. };
    let tick = Icon::new(IconName::Check)
        .size(metrics.scaled(13.))
        .text_color(inks.on_accent);
    div()
        .relative()
        .flex_shrink_0()
        .size(metrics.scaled(19.))
        .flex()
        .items_center()
        .justify_center()
        .map(shape)
        .border(line)
        .border_color(edge)
        .when_some(disc, |el, disc| el.bg(disc))
        .children(glyph.map(|(icon, ink)| icon.size(metrics.scaled(13.)).text_color(ink)))
        .child(crate::motion::glide_over(
            crate::motion::CHANGE,
            div()
                .absolute()
                // Over the line of the mark as well.
                .top(-line)
                .left(-line)
                .size(metrics.scaled(19.))
                .flex()
                .items_center()
                .justify_center()
                .map(shape)
                .bg(inks.accent)
                .child(tick),
            SharedString::from(format!("poll-mark-{key}")),
            filled,
            |el, filled| el.opacity(filled.clamp(0., 1.)),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Preset;
    use crate::theme::metrics::Density;

    #[test]
    fn a_stack_is_round_outside_and_tight_inside() {
        let metrics = Metrics::new(16.0, Density::Comfortable);
        let (round, joint) = (metrics.radius_md(), metrics.radius_bubble_joint());
        for (place, count, top, bottom) in [
            (0, 1, round, round),
            (0, 3, round, joint),
            (1, 3, joint, joint),
            (2, 3, joint, round),
        ] {
            let corners = row_corners(place, count, metrics);
            assert_eq!((corners.top_left, corners.top_right), (top, top));
            assert_eq!(
                (corners.bottom_left, corners.bottom_right),
                (bottom, bottom)
            );
        }
    }

    #[test]
    fn a_letter_skips_what_is_not_one() {
        assert_eq!(letter_of("mira").as_deref(), Some("M"));
        assert_eq!(letter_of("~ élodie").as_deref(), Some("É"));
        assert_eq!(letter_of("🌿 Kai").as_deref(), Some("K"));
        assert_eq!(letter_of("+00 555 0100"), None);
        assert_eq!(letter_of(""), None);
    }

    #[test]
    fn a_share_is_of_the_voters_and_never_more_than_all() {
        let tally = |count, voters| PollTally {
            count,
            voters,
            faces: &[],
        };
        assert_eq!(tally(1, 4).share(), 0.25);
        assert_eq!(tally(0, 0).share(), 0.);
        assert_eq!(tally(5, 4).share(), 1.);
    }

    #[test]
    fn nobody_known_says_nothing_and_a_gap_says_so() {
        assert_eq!(voted_text(0, false), None);
        assert_eq!(voted_text(0, true), None);
        assert!(voted_text(3, true).unwrap().contains("3+"));
        assert!(!voted_text(3, false).unwrap().contains('+'));
    }

    #[test]
    fn the_small_picture_has_the_shares_of_the_first_answers() {
        let poll = velo_core::PollContent {
            question: "Where?".into(),
            options: ["Beach", "", "Forest", "Hills", "Town"]
                .map(String::from)
                .into(),
            selectable_count: 0,
            votes: vec![
                velo_core::PollVote {
                    voter: "a@lid".into(),
                    name: None,
                    from_me: false,
                    options: vec![0, 2],
                    at: None,
                },
                velo_core::PollVote {
                    voter: "b@lid".into(),
                    name: None,
                    from_me: false,
                    options: vec![2],
                    at: None,
                },
            ],
        };
        assert_eq!(shares(&poll), [0.5, 1., 0.]);
        let unasked = velo_core::PollContent {
            votes: Vec::new(),
            ..poll
        };
        assert_eq!(shares(&unasked), [0., 0., 0.]);
    }

    /// An answer is no harder to read on its fill than the bubble allows.
    #[test]
    fn an_answer_reads_on_its_fill_in_every_theme() {
        for preset in Preset::ALL {
            let palette = preset.palette();
            for ground in [palette.message_sent, palette.message_received] {
                let row = ground.mix(palette.foreground, 0.09);
                let accent = accent_on(ground, &palette);
                let strength = fill_strength(row, accent, palette.foreground, 0.34);
                let read = row.mix(accent, strength).contrast(palette.foreground);
                assert!(read >= 4.5 || strength <= 0.12, "{}: {read}", preset.id());
            }
        }
    }

    /// What we chose must stand out in every theme, on both bubbles.
    #[test]
    fn the_accent_shows_on_every_bubble() {
        for preset in Preset::ALL {
            let palette = preset.palette();
            for ground in [palette.message_sent, palette.message_received] {
                let accent = accent_on(ground, &palette);
                assert!(accent.contrast(ground) >= 2.5, "{}", preset.id());
            }
        }
    }
}
