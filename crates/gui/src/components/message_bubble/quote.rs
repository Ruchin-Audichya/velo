//! The message a reply answers, on a tile inside the replying bubble.

use gpui::{
    App, Div, Entity, Hsla, InteractiveElement as _, IntoElement, ObjectFit, ParentElement, Pixels,
    SharedString, Styled, StyledImage as _, div, img, prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::{Icon, h_flex, v_flex};
use velo_core::{QuotedKind, QuotedMessage, plain_message_text, with_short_addresses};

use super::rounded_corners;
use crate::app::{PreviewGlyph, QuotePicture, WhatsAppApp, single_line};
use crate::components::chat_item::icon_for;
use crate::components::{ProductIcon, emoji_art, emoji_grid, parts};
use crate::theme::{ActiveProductTheme as _, Metrics};

/// Where a quote is drawn, which decides its corners, its colours and what it
/// calls the writer.
#[derive(Clone)]
pub(super) struct QuotePlace {
    /// The quoted message is one of ours.
    pub sender_is_self: bool,
    /// The answer is.
    pub in_own_bubble: bool,
    pub starts_run: bool,
    /// The answer's writer is named over the tile.
    pub under_name: bool,
    /// The name of the group the original is in, for an answer in private.
    pub from_group: Option<SharedString>,
}

/// The message being replied to, as a tile that jumps to it.
///
/// The name takes the quoted writer's colour, the same hue they carry in the
/// member list and their own bubbles, so who is being answered is legible
/// before the name is read.
pub(super) fn render_quote(
    quoted: &QuotedMessage,
    place: QuotePlace,
    picture: Option<&QuotePicture>,
    answer_id: &str,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let language = crate::i18n::Language::current();
    let target = quoted.message_id.clone();
    let name: SharedString = language
        .quote_author(quoted, place.sender_is_self)
        .to_owned()
        .into();
    let name = if quoted.from_status {
        format!("{name} · {}", crate::tr!(Status)).into()
    } else if let Some(group) = &place.from_group {
        format!("{name} · {group}").into()
    } else {
        name
    };
    // The markers and the line breaks come out, the same way they do in a
    // chat row's preview. A file is named as it is.
    let clean = |text: &str| -> SharedString {
        if quoted.kind == Some(QuotedKind::Document) {
            single_line(text).into()
        } else {
            single_line(&with_short_addresses(&plain_message_text(text))).into()
        }
    };
    // Nobody needs to be told that a photo they see is one.
    let summary = if picture.is_some() {
        clean(&quoted.words())
    } else {
        clean(&language.quoted_summary(quoted))
    };
    let description = clean(&language.quoted_description(quoted));
    let only_emoji = quoted.kind.is_none() && emoji_grid::glyph_index(&summary).is_some();
    let from_chat = quoted.from_chat.clone();

    let product = cx.product();
    let colours = product.quote_tile(place.in_own_bubble, &quoted.sender);
    let wash = |strength| product.hsla(colours.wash).opacity(strength);
    let words = product.hsla(colours.words);
    let words_hover = product.hsla(colours.words_hover);
    let group: SharedString = format!("quote-tile-{answer_id}").into();

    let round = metrics.radius_quote();
    let near = if place.starts_run {
        round
    } else {
        metrics.radius_bubble_joint()
    };
    let corners = gpui::Corners {
        top_left: if place.in_own_bubble { round } else { near },
        top_right: if place.in_own_bubble { near } else { round },
        ..gpui::Corners::all(round)
    };

    let author = h_flex()
        .min_w_0()
        .gap(metrics.quote_inset())
        .text_color(product.hsla(colours.name))
        .child(
            Icon::from(ProductIcon::Reply)
                .size(metrics.icon_inline())
                .flex_shrink_0(),
        )
        .child(
            parts::one_line()
                .min_w_0()
                .text_size(metrics.text_secondary())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(name.clone()),
        );

    let line = div()
        .debug_selector(|| format!("quote-summary-{answer_id}"))
        .flex()
        .min_w_0()
        .gap(metrics.quote_inset())
        .text_size(metrics.text_secondary())
        .text_color(words)
        .group_hover(group.clone(), |style| style.text_color(words_hover))
        .map(|el| {
            if only_emoji {
                return el
                    .h(metrics.scaled(26.))
                    .items_center()
                    .child(emoji_art::symbol(&summary, metrics.reaction_emoji()));
            }
            el.when_some(quoted.kind, |el, kind| {
                // Beside the first line, however many there are.
                el.child(h_flex().h(metrics.quote_line()).flex_shrink_0().child(
                    Icon::new(icon_for(PreviewGlyph::quoted(kind))).size(metrics.icon_inline()),
                ))
            })
            .when(!summary.is_empty(), |el| {
                el.child(
                    div()
                        .min_w_0()
                        // A title is known by its start.
                        .line_clamp(if quoted.media.link_title.is_some() {
                            1
                        } else {
                            2
                        })
                        .text_ellipsis()
                        .child(summary.clone()),
                )
            })
        });

    // Jumping to the original is a command, so it is a `Button`: that is what
    // carries focus and keyboard activation.
    let tile = Button::new(SharedString::from(format!("quote-{target}")))
        .custom(
            ButtonCustomVariant::new(cx)
                .hover(wash(colours.hover))
                .active(wash(colours.pressed)),
        )
        .bg(wash(colours.rest))
        .accessibility_label(format!("{name}: {description}"))
        .w_full()
        .h_auto()
        .pt(metrics.quote_gap())
        .pb(metrics.space_md())
        .pl(metrics.quote_padding_left())
        .pr(if picture.is_some() {
            metrics.space_md()
        } else {
            metrics.quote_padding_right()
        })
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(metrics.quote_picture_gap())
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        // A button keeps its label on one line.
                        .whitespace_normal()
                        .line_height(metrics.quote_line())
                        .child(author)
                        .child(line),
                )
                .children(picture.map(|picture| {
                    render_picture(picture, quoted.kind, words, metrics)
                        .debug_selector(|| format!("quote-picture-{answer_id}"))
                })),
        )
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            entity.update(cx, |app, cx| {
                app.reveal_quoted(&target, from_chat.as_deref(), window, cx);
            });
        });

    // The bubble pads for words and spaces its parts evenly. The tile takes
    // back what is more than its own distances, and is stretched by that.
    let over = if place.under_name {
        metrics.space_md()
    } else {
        metrics.bubble_padding_y()
    };
    div()
        .group(group)
        .debug_selector(|| format!("quote-tile-{answer_id}"))
        .mx(metrics.quote_inset() - metrics.bubble_padding_x())
        .mt(metrics.quote_inset() - over)
        .mb(metrics.quote_gap() - metrics.space_md())
        .child(rounded_corners(tile, corners))
}

/// What a quoted photo, video or sticker looks like, at the end of the tile.
///
/// The box has its size before the picture is decoded, and shows the kind's
/// icon if that fails.
/// Without a kind it is that of a link.
fn render_picture(
    picture: &QuotePicture,
    kind: Option<QuotedKind>,
    colour: Hsla,
    metrics: Metrics,
) -> Div {
    let is_sticker = kind == Some(QuotedKind::Sticker);
    let (width, height) = if is_sticker {
        (metrics.quote_sticker(), metrics.quote_sticker())
    } else {
        let height = metrics.quote_picture();
        (picture_width(picture.size, height), height)
    };
    let icon = kind.map_or_else(
        || Icon::from(ProductIcon::Link),
        |kind| Icon::new(icon_for(PreviewGlyph::quoted(kind))),
    );
    let icon_size = metrics.icon_inline();
    div().relative().flex_shrink_0().w(width).h(height).child(
        img(picture.image.quote_source())
            .absolute()
            .inset_0()
            .size_full()
            .map(|el| {
                if is_sticker {
                    el.object_fit(ObjectFit::Contain)
                } else {
                    el.object_fit(ObjectFit::Cover).rounded(metrics.radius_sm())
                }
            })
            .with_fallback(move || {
                h_flex()
                    .size_full()
                    .justify_center()
                    .text_color(colour)
                    .child(icon.clone().size(icon_size))
                    .into_any_element()
            }),
    )
}

/// Three shapes, so that quotes under each other line up: wide, square and
/// tall. A picture of unknown size is square.
fn picture_width(size: Option<(u32, u32)>, height: Pixels) -> Pixels {
    let ratio = match size {
        Some((width, height)) if width > 0 && height > 0 => width as f32 / height as f32,
        _ => 1.,
    };
    if ratio > 1.2 {
        height * 1.5
    } else if ratio < 0.84 {
        height * 0.75
    } else {
        height
    }
}
