//! The part above the message box that shows what is being answered or edited.
//!
//! What is answered stands in it as itself: the photo, the sticker, the
//! waveform, the poll's bars. Words are only for what a picture cannot say, and
//! the kind is only named to a screen reader.

use gpui::{
    App, Corners, Hsla, ImageSource, ObjectFit, Pixels, Role, SharedString, Stateful, div, img,
    prelude::*, relative,
};
use gpui_component::{ActiveTheme as _, Disableable as _, Icon, IconName};

use super::link_preview::LinkPart;
use super::{InputAreaEvent, InputAreaView, ReplyDraft, tool};
use crate::components::file_badge::document_colour;
use crate::components::floating_bar::floating_surface;
use crate::components::{Avatar, ProductIcon, parts};
use crate::i18n::{Language, TextKey};
use crate::theme::{ActiveProductTheme as _, Metrics, Rgb};

/// Bars drawn of a voice note.
pub const WAVE_BARS: usize = 22;
/// Options drawn of a poll.
pub const POLL_BARS: usize = 3;

/// A message as the reply part shows it: what it looks like, and what that
/// does not say.
#[derive(Clone, Default)]
pub struct ReplyTarget {
    pub picture: ReplyPicture,
    /// One line, empty where the picture says it all.
    pub line: SharedString,
}

/// What stands in front. `None` inside a kind means its picture is not on
/// this computer, and the kind's glyph takes its place.
#[derive(Clone, Default)]
pub enum ReplyPicture {
    /// Words have no picture: the arrow of a reply.
    #[default]
    Words,
    Photo(Option<ImageSource>),
    /// The photo answered, over another of its set.
    Album {
        front: ImageSource,
        back: ImageSource,
    },
    Video(Option<ImageSource>),
    /// The shape of a voice note, [`WAVE_BARS`] levels up to 100.
    Voice(Vec<u8>),
    /// A sound file, which has a name and no shape.
    Sound,
    Sticker(Option<ImageSource>),
    /// The share of the voters each of the first [`POLL_BARS`] options has.
    Poll(Vec<f32>),
    /// The extension on the page, where there is one.
    Document(Option<String>),
    Link(Option<ImageSource>),
    Contact {
        /// Whose colour the silhouette takes.
        identity: String,
        name: String,
        picture: Option<String>,
    },
    Location(Option<ImageSource>),
}

impl ReplyPicture {
    /// What a screen reader calls it. Words are read out instead.
    fn kind(&self) -> Option<TextKey> {
        Some(match self {
            Self::Words => return None,
            Self::Photo(_) | Self::Album { .. } => TextKey::Photo,
            Self::Video(_) => TextKey::Video,
            Self::Voice(_) => TextKey::VoiceMessage,
            Self::Sound => TextKey::AttachAudio,
            Self::Sticker(_) => TextKey::StickerText,
            Self::Poll(_) => TextKey::AttachPoll,
            Self::Document(_) => TextKey::Document,
            Self::Link(_) => TextKey::Link,
            Self::Contact { .. } => TextKey::AttachContact,
            Self::Location(_) => TextKey::Location,
        })
    }
}

/// What the part shows, kept while it goes back behind the box. A message box
/// has one at most.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub(super) enum Part {
    Reply(ReplyDraft, ReplyTarget),
    /// The message being edited, as it was.
    Edit {
        original: SharedString,
    },
    /// The link in what is being written.
    Link(LinkPart),
}

/// The place the part is given: the row of the box below it, once more.
#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub height: Pixels,
    pub cell: Pixels,
    /// From the outside of the bar to a cell.
    pub edge: Pixels,
}

impl InputAreaView {
    pub(super) fn render_part(
        &self,
        part: &Part,
        slot: Slot,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let palette = cx.product().palette;
        let ground = palette.reply_part();
        let round = metrics.composer_radius();
        let joint = metrics.reply_part_joint();
        let tile_size = metrics.composer_cell();

        let (hue, name, line, front, arrow, label) = match part {
            Part::Reply(draft, target) => {
                let language = Language::current();
                let hue = palette.legible(palette.speaker(&draft.sender), ground);
                let name = draft.sender_label(language).to_owned();
                let mut label = crate::tr!(replying_to, name);
                for said in target
                    .picture
                    .kind()
                    .map(|kind| language.text(kind))
                    .into_iter()
                    .chain((!target.line.is_empty()).then_some(&*target.line))
                {
                    label.push_str(", ");
                    label.push_str(said);
                }
                (
                    hue,
                    name,
                    render_line(target, metrics, cx),
                    render_picture(&target.picture, hue, ground, tile_size, metrics, cx),
                    !matches!(target.picture, ReplyPicture::Words),
                    label,
                )
            }
            Part::Edit { original } => {
                let hue = palette.legible(palette.primary, ground);
                let name = if self.edit_pending {
                    crate::tr!(SavingEdit)
                } else {
                    crate::tr!(EditingMessage)
                };
                (
                    hue,
                    name.to_owned(),
                    Some(words(original.clone(), metrics, cx).into_any_element()),
                    tile(
                        Icon::new(ProductIcon::Pencil),
                        cx.product().hsla(hue),
                        tile_size,
                    )
                    .into_any_element(),
                    false,
                    format!("{name}, {original}"),
                )
            }
            Part::Link(link) => (
                palette.foreground,
                link.name().to_string(),
                link.line(metrics, cx),
                link.front(ground, metrics, cx),
                false,
                format!("{}, {}", crate::tr!(Link), link.site),
            ),
        };
        let ink = cx.product().hsla(hue);
        let close = match part {
            Part::Reply(..) => tool(
                "cancel-reply",
                Icon::new(IconName::Close),
                crate::tr!(CancelReply),
                slot.cell,
            )
            .cursor_pointer()
            .on_click(cx.listener(|view, _, _, cx| view.clear_reply(cx))),
            Part::Edit { .. } => tool(
                "cancel-edit",
                Icon::new(IconName::Close),
                crate::tr!(Cancel),
                slot.cell,
            )
            .disabled(self.edit_pending)
            .when(!self.edit_pending, |button| button.cursor_pointer())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(InputAreaEvent::CancelEdit))),
            Part::Link(_) => self.link_close(slot.cell, cx),
        }
        .text_color(cx.theme().muted_foreground)
        .debug_selector(|| "reply-part-close".into());

        floating_surface(
            Corners {
                top_left: round,
                top_right: round,
                bottom_left: joint,
                bottom_right: joint,
            },
            cx,
        )
        .bg(cx.product().hsla(ground))
        .id("reply-part")
        .role(Role::Group)
        .aria_label(label)
        .debug_selector(|| "reply-part".into())
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .h(slot.height - metrics.hairline() * 2.)
                .px(slot.edge - metrics.hairline())
                .child(
                    div()
                        .debug_selector(|| "reply-part-front".into())
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .size(slot.cell)
                        .child(front),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pl(metrics.composer_words_start())
                        .pr(metrics.composer_words_end())
                        .child(
                            div()
                                .debug_selector(|| "reply-part-words".into())
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .text_size(metrics.reply_part_text())
                                .line_height(metrics.reply_part_line())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(metrics.space_xs())
                                        .text_color(ink)
                                        .when(arrow, |row| {
                                            row.child(
                                                Icon::new(ProductIcon::Reply)
                                                    .size(metrics.icon_small())
                                                    .flex_shrink_0(),
                                            )
                                        })
                                        .child(
                                            parts::one_line()
                                                .min_w_0()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(name),
                                        ),
                                )
                                .children(line),
                        ),
                )
                .child(close),
        )
    }
}

pub(super) fn words(text: SharedString, metrics: Metrics, cx: &App) -> gpui::Div {
    parts::one_line()
        .min_w_0()
        .h(metrics.reply_part_line())
        .text_color(cx.theme().muted_foreground)
        .child(text)
}

/// The second line, or nothing where the picture says it all.
fn render_line(target: &ReplyTarget, metrics: Metrics, cx: &App) -> Option<gpui::AnyElement> {
    let ReplyPicture::Voice(levels) = &target.picture else {
        return (!target.line.is_empty())
            .then(|| words(target.line.clone(), metrics, cx).into_any_element());
    };
    let full = metrics.reply_part_line();
    Some(
        div()
            .flex()
            .items_center()
            .gap(metrics.space_md())
            .h(full)
            .text_color(cx.theme().muted_foreground)
            .child(
                div()
                    .debug_selector(|| "reply-part-wave".into())
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(metrics.waveform_bar_gap())
                    .h_full()
                    .children(levels.iter().map(|level| {
                        div()
                            .flex_shrink_0()
                            .w(metrics.waveform_bar_width())
                            .h((full * (f32::from(*level) / 100.)).max(metrics.bar_thin()))
                            .rounded_full()
                            .bg(cx.theme().muted_foreground)
                    })),
            )
            .child(
                parts::one_line()
                    .min_w_0()
                    .font_features(parts::tabular())
                    .child(target.line.clone()),
            )
            .into_any_element(),
    )
}

/// A glyph on a round of its writer's colour.
fn tile(icon: Icon, ink: Hsla, size: Pixels) -> gpui::Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(size)
        .rounded_full()
        .bg(ink.opacity(0.17))
        .child(icon.size(size * 0.5).text_color(ink))
}

fn covered(source: ImageSource, size: Pixels, radius: Pixels, cx: &App) -> gpui::Div {
    div()
        .relative()
        .flex_shrink_0()
        .size(size)
        .child(
            // Out of the flow: in it, a picture's own shape decides its
            // height, and a tall one stands out of its square.
            img(source)
                .absolute()
                .inset_0()
                .size_full()
                .rounded(radius)
                .object_fit(ObjectFit::Cover)
                .debug_selector(|| "reply-part-picture".into()),
        )
        // A pale picture has an edge on a pale ground.
        .when(!cx.product().preset.is_dark(), |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .border_1()
                    .border_color(cx.theme().foreground.opacity(0.12)),
            )
        })
}

pub(super) fn render_picture(
    picture: &ReplyPicture,
    hue: Rgb,
    ground: Rgb,
    size: Pixels,
    metrics: Metrics,
    cx: &App,
) -> gpui::AnyElement {
    let product = cx.product();
    let ink = product.hsla(hue);
    let radius = metrics.radius_md();
    let glyph = |icon: Icon| tile(icon, ink, size).into_any_element();
    match picture {
        ReplyPicture::Words => glyph(Icon::new(ProductIcon::Reply)),
        ReplyPicture::Photo(None) => glyph(Icon::new(ProductIcon::Image)),
        ReplyPicture::Video(None) => glyph(Icon::new(ProductIcon::Film)),
        ReplyPicture::Sticker(None) => glyph(Icon::new(ProductIcon::Sticker)),
        ReplyPicture::Link(None) => glyph(Icon::new(ProductIcon::Link)),
        ReplyPicture::Location(None) => glyph(Icon::new(IconName::Map)),
        ReplyPicture::Voice(_) => glyph(Icon::new(ProductIcon::Mic)),
        ReplyPicture::Sound => glyph(Icon::new(ProductIcon::AttachAudio)),
        ReplyPicture::Photo(Some(source)) | ReplyPicture::Link(Some(source)) => {
            covered(source.clone(), size, radius, cx).into_any_element()
        }
        ReplyPicture::Album { front, back } => {
            let one = size * 0.8;
            let corner = radius * 0.75;
            let ring = metrics.space_xxs();
            div()
                .relative()
                .flex_shrink_0()
                .size(size)
                .child(
                    covered(back.clone(), one, corner, cx)
                        .absolute()
                        .top_0()
                        .right_0(),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(-ring)
                        .left(-ring)
                        .p(ring)
                        .rounded(corner + ring)
                        .bg(product.hsla(ground))
                        .child(covered(front.clone(), one, corner, cx)),
                )
                .into_any_element()
        }
        ReplyPicture::Video(Some(source)) => covered(source.clone(), size, radius, cx)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius)
                    .bg(parts::scrim(cx).opacity(0.27))
                    .child(
                        Icon::new(ProductIcon::Play)
                            .size(size * 0.45)
                            .text_color(parts::on_scrim(cx)),
                    ),
            )
            .into_any_element(),
        ReplyPicture::Sticker(Some(source)) => img(source.clone())
            .size(size)
            .flex_shrink_0()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        ReplyPicture::Poll(shares) => div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .justify_center()
            .gap(size * 0.125)
            .size(size)
            .children(shares.iter().map(|share| {
                div()
                    .w_full()
                    .h(size * 0.175)
                    .rounded_full()
                    .bg(cx.theme().muted_foreground.opacity(0.28))
                    .when(*share > 0., |bar| {
                        bar.child(
                            div()
                                .h_full()
                                .w(relative(share.clamp(0., 1.)))
                                // Never shorter than its own round ends.
                                .min_w(size * 0.175)
                                .rounded_full()
                                .bg(cx.theme().primary),
                        )
                    })
            }))
            .into_any_element(),
        ReplyPicture::Document(label) => page(label.as_deref(), size, metrics, cx),
        ReplyPicture::Contact {
            identity,
            name,
            picture,
        } => Avatar::new(identity.clone(), name, size)
            .picture(picture.clone(), None)
            .on(product.hsla(ground))
            .into_any_element(),
        // The picture of a map comes without the pin that WhatsApp draws on it.
        ReplyPicture::Location(Some(source)) => covered(source.clone(), size, radius, cx)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(metrics.space_lg())
                            .rounded_full()
                            .border_2()
                            .border_color(parts::on_scrim(cx))
                            .bg(cx.theme().danger)
                            .shadow_sm(),
                    ),
            )
            .into_any_element(),
    }
}

/// A sheet of paper with the document's extension at its foot.
fn page(label: Option<&str>, size: Pixels, metrics: Metrics, cx: &App) -> gpui::AnyElement {
    let product = cx.product();
    let colour = document_colour(label, &product.palette);
    let corner = metrics.reply_part_joint();
    let inset = size * 0.15;
    div()
        .relative()
        .flex_shrink_0()
        .w(size * 0.8)
        .h(size)
        .rounded(corner)
        .bg(parts::on_scrim(cx))
        .border_1()
        .border_color(parts::scrim(cx).opacity(0.12))
        .child(
            div()
                .absolute()
                .top(size * 0.17)
                .left(inset)
                .right(inset)
                .flex()
                .flex_col()
                .gap(size * 0.075)
                .children([1., 1., 0.6].map(|length| {
                    div()
                        .h(metrics.hairline() * 2.)
                        .w(relative(length))
                        .rounded_full()
                        .bg(parts::scrim(cx).opacity(0.25))
                })),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(size * 0.32)
                .flex()
                .items_center()
                .justify_center()
                .rounded_b(corner - metrics.hairline())
                .bg(product.hsla(colour))
                .text_color(product.hsla(product.palette.on(colour)))
                .text_size(size * 0.21)
                .line_height(size * 0.3)
                .font_weight(gpui::FontWeight::BOLD)
                .children(label.map(|label| SharedString::from(label.to_owned()))),
        )
        .into_any_element()
}
