//! Drawing the cards of [`crate::app::message_pile`].

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, HighlightStyle, Hsla, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement as _, Pixels, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, StyledText, Window, div, img, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, IconName, Sizable as _};

use crate::app::WhatsAppApp;
use crate::app::message_pile::{Card, Look, MessagePile, Person, Said};
use crate::components::file_badge::{FileKind, file_badge};
use crate::components::message_bubble::audio::resample;
use crate::components::{Avatar, ProductIcon};
use crate::motion::{rise_in, transition};
use crate::theme::{ActiveProductTheme as _, Metrics};

const WIDTH: f32 = 312.;
const HEIGHT: f32 = 62.;
const GAP: f32 = 8.;
const ROUND: f32 = 20.;
/// How far each card behind looks out, and how much narrower it is.
const STEP: f32 = 7.;
const INSET: f32 = 13.;
/// How many lie on the pile. The others are a number.
const PILED: usize = 3;
const FACES: usize = 2;
const BARS: usize = 24;

/// Everything a card is drawn with.
struct Ink {
    metrics: Metrics,
    ground: Hsla,
    edge: Hsla,
    quiet: Hsla,
}

impl Ink {
    fn u(&self, design: f32) -> Pixels {
        self.metrics.scaled(design)
    }
}

pub fn render(
    pile: &MessagePile,
    window: &mut Window,
    cx: &mut Context<MessagePile>,
) -> AnyElement {
    let cards = pile.cards();
    if cards.is_empty() {
        return div().into_any_element();
    }
    let product = cx.product();
    // Opaque in every look, or the cards behind would show through.
    let ground = product.hsla(product.palette.elevated);
    let ink = Ink {
        metrics: product.metrics,
        ground,
        // The theme's border is hardly there on a raised ground, and the
        // cards of the pile are told apart by it.
        edge: ground.blend(cx.theme().foreground.opacity(0.14)),
        quiet: cx.theme().muted_foreground,
    };
    let screen = window.viewport_size();
    let width = ink.u(WIDTH).min(screen.width - ink.u(GAP) * 2.);
    let laid_out = pile.laid_out();
    let row = ink.u(HEIGHT + GAP);
    // As many as leave the message box free. The others are counted.
    let fitting = (((screen.height - ink.u(280.)) / row).floor().max(1.)) as usize;
    let drawn = cards.len().min(if laid_out { fitting } else { PILED });
    let behind = drawn - 1;
    let place = move |index: usize, ink: &Ink| -> (Pixels, Pixels) {
        let index = index as f32;
        (ink.u(STEP * index), ink.u((HEIGHT + GAP) * index))
    };
    let height = ink.u(HEIGHT)
        + if laid_out {
            row * behind as f32
        } else {
            ink.u(STEP) * behind as f32
        };

    let layers: Vec<AnyElement> = cards
        .iter()
        .take(drawn)
        .enumerate()
        // The one in front is painted last.
        .rev()
        .map(|(index, card)| {
            let front = index == 0;
            let others = if front && !laid_out { &cards[1..] } else { &[] };
            let body = transition(
                body(&ink, card, others, pile, cx),
                ("pile-words", card.serial as usize),
                front || laid_out,
                |el, there| el.opacity(there),
            );
            let surface = div()
                .id(("pile-card", card.serial as usize))
                .debug_selector(|| "message-card".into())
                .size_full()
                .rounded(ink.u(ROUND))
                .bg(ink.ground)
                .border_1()
                .border_color(ink.edge)
                .shadow_lg()
                .when(front || laid_out, |el| {
                    let (app, chat) = (pile.app().clone(), card.chat.clone());
                    let pile = cx.entity().downgrade();
                    // Not a listener of the pile: opening the chat tells the
                    // pile that it has been read.
                    el.cursor_pointer().on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        let _ = app.update(cx, |app, cx| {
                            app.open_message_card(&chat, window, cx);
                        });
                        let _ = pile.update(cx, |pile, cx| pile.read(&chat, cx));
                    })
                })
                .child(body);
            let (piled, listed) = place(index, &ink);
            let inset = ink.u(INSET * index as f32);
            transition(
                div().absolute().h(ink.u(HEIGHT)).child(rise_in(
                    surface,
                    ("pile-in", card.serial as usize),
                    -ink.u(GAP),
                )),
                ("pile-place", card.serial as usize),
                laid_out,
                move |el, there| {
                    let inset = inset * (1. - there);
                    el.top(piled + (listed - piled) * there)
                        .left(inset)
                        .right(inset)
                },
            )
        })
        .collect();

    div()
        .id("message-pile")
        .debug_selector(|| "message-pile".into())
        .relative()
        .w(width)
        // The conversation underneath is not what the mouse is on.
        .occlude()
        .on_hover(cx.listener(|pile, over, _, cx| pile.hover(*over, cx)))
        .child(div().relative().w_full().h(height).children(layers))
        .when(laid_out, |el| {
            let rest = &cards[drawn..];
            el.child(
                div()
                    .h(ink.u(GAP + 28.))
                    .pt(ink.u(GAP))
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(ink.u(GAP))
                    .children(chat_faces(&ink, rest, pile, cx))
                    .child(
                        div()
                            .id("message-pile-clear")
                            .debug_selector(|| "message-pile-clear".into())
                            .h(ink.u(28.))
                            .px(ink.u(12.))
                            .rounded_full()
                            .bg(ink.ground)
                            .border_1()
                            .border_color(ink.edge)
                            .shadow_md()
                            .flex()
                            .items_center()
                            .text_size(ink.metrics.text_secondary())
                            .cursor_pointer()
                            .hover(|style| style.bg(cx.theme().secondary))
                            .child(crate::tr!(CloseAllCards))
                            .on_click(cx.listener(|pile, _, _, cx| pile.close_all(cx))),
                    ),
            )
        })
        .into_any_element()
}

fn picture_key(pile: &MessagePile, jid: &str, cx: &App) -> Option<String> {
    let app: &WhatsAppApp = pile.app().upgrade()?.read(cx);
    app.person_picture(jid)
}

/// The chat's picture as the card's whole side, or its letter.
fn side(ink: &Ink, card: &Card, pile: &MessagePile, cx: &App) -> Div {
    let picture =
        picture_key(pile, &card.chat, cx).and_then(|key| crate::session::get_avatar_image(&key));
    let hue = cx.product().speaker(&card.chat);
    // One less than the card, whose edge is drawn around it.
    let round = ink.u(ROUND) - px(1.);
    div()
        .relative()
        .flex_none()
        .w(ink.u(HEIGHT))
        .h_full()
        .child(
            div()
                .size_full()
                .rounded_l(round)
                .bg(ink.ground.blend(hue.opacity(0.32)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(ink.u(23.))
                .line_height(ink.u(28.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hue)
                .when(picture.is_none(), |el| {
                    el.child(crate::utils::first_letter(&card.title))
                }),
        )
        .children(picture.map(|picture| {
            img(picture)
                .absolute()
                .inset_0()
                .size_full()
                .rounded_l(round)
                .object_fit(ObjectFit::Cover)
        }))
}

fn body(
    ink: &Ink,
    card: &Card,
    others: &[Card],
    pile: &MessagePile,
    cx: &Context<MessagePile>,
) -> Div {
    let newest = card.newest();
    let crowd = card.group && card.people > FACES;
    let look = look(ink, newest, cx);
    // Whoever wrote stands on the edge of the group's picture, unless so many
    // did that they have their own place.
    let writer = (card.group && !(crowd && others.is_empty() && look.is_none())).then(|| {
        let size = ink.u(22.);
        div()
            .absolute()
            .right(-size * 0.5)
            .top(ink.u(HEIGHT * 0.5) - size * 0.5 - px(2.))
            .child(ringed(ink, face(&newest.sender, size, pile, cx)))
    });
    let on_the_edge = writer.is_some();
    let faces = if others.is_empty() {
        (crowd && look.is_none())
            .then(|| people_faces(ink, &card.writers, card.people, pile, cx))
            .flatten()
    } else if look.is_some() {
        // The picture that came has the room.
        Some(row(ink, vec![number(ink, others.len(), cx)]))
    } else {
        chat_faces(ink, others, pile, cx)
    };
    let chat = card.chat.clone();
    div()
        .size_full()
        .flex()
        .items_center()
        .child(side(ink, card, pile, cx).children(writer))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pl(ink.u(if on_the_edge { 19. } else { 12. }))
                .flex()
                .flex_col()
                .text_size(ink.metrics.text_secondary())
                .line_height(ink.u(18.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(ink.u(6.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(card.title.clone()),
                        )
                        .when(card.count > 1, |el| el.child(count(ink, card.count, cx))),
                )
                .children(words(ink, card, cx)),
        )
        .children(look.map(|look| div().flex_none().pl(ink.u(8.)).child(look)))
        .children(faces.map(|faces| div().flex_none().pl(ink.u(8.)).child(faces)))
        .child(
            Button::new(("pile-close", card.serial as usize))
                .icon(IconName::Close)
                .ghost()
                .xsmall()
                .size(ink.u(22.))
                .flex_none()
                .self_start()
                .mt(ink.u(6.))
                .ml(ink.u(4.))
                .mr(ink.u(7.))
                .tab_stop(false)
                .accessibility_label(crate::tr!(Close))
                .on_click(cx.listener(move |pile, _, _, cx| {
                    cx.stop_propagation();
                    // Without a mouse the pile is never laid out, and its
                    // cross is for all of it.
                    if pile.laid_out() {
                        pile.close(&chat, cx);
                    } else {
                        pile.close_all(cx);
                    }
                })),
        )
}

/// One person's last two messages in a line each, or the last one in two.
fn words(ink: &Ink, card: &Card, cx: &App) -> Vec<AnyElement> {
    let newest = card.newest();
    if let Look::Voice(shape, seconds) = &newest.look {
        let who = card.group.then(|| {
            div()
                .flex_none()
                .max_w(ink.u(96.))
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.product().speaker(&newest.sender.id))
                .child(newest.sender.name.clone())
        });
        let bars = resample(shape.as_ref().map(|shape| shape.as_slice()), BARS);
        return vec![
            div()
                .h(ink.u(20.))
                .flex()
                .items_center()
                .gap(ink.u(8.))
                .children(who)
                .child(
                    Icon::new(ProductIcon::Mic)
                        .size(ink.metrics.icon_small())
                        .text_color(ink.quiet),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(ink.u(2.))
                        .children(bars.into_iter().map(|level| {
                            div()
                                .w(ink.u(2.))
                                .h(ink.u((16. * f32::from(level) / 100.).max(3.)))
                                .rounded_full()
                                .bg(ink.quiet)
                        })),
                )
                .children(seconds.map(|seconds| {
                    div()
                        .text_size(ink.metrics.text_small())
                        .text_color(ink.quiet)
                        .child(format!("{}:{:02}", seconds / 60, seconds % 60))
                }))
                .into_any_element(),
        ];
    }
    let earlier = card
        .said
        .iter()
        .rev()
        .nth(1)
        .filter(|said| !card.group && plain(said) && plain(newest));
    if let Some(earlier) = earlier {
        return [earlier, newest]
            .map(|said| {
                div()
                    .truncate()
                    .child(one_line(&said.text))
                    .into_any_element()
            })
            .into();
    }
    let mut text = one_line(&newest.text);
    let mut marks = Vec::new();
    if card.group {
        let name = &newest.sender.name;
        marks.push((
            0..name.len(),
            HighlightStyle {
                color: Some(cx.product().speaker(&newest.sender.id)),
                font_weight: Some(FontWeight::MEDIUM),
                ..Default::default()
            },
        ));
        text = format!("{name}\u{2002}{text}");
    }
    if text.is_empty() {
        return Vec::new();
    }
    let poll = matches!(newest.look, Look::Poll).then(|| {
        Icon::new(ProductIcon::AttachPoll)
            .size(ink.metrics.icon_small())
            .flex_none()
            .mt(ink.u(2.))
            .text_color(ink.quiet)
    });
    vec![
        div()
            .flex()
            .gap(ink.u(6.))
            .children(poll)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(StyledText::new(text).with_highlights(marks)),
            )
            .into_any_element(),
    ]
}

fn plain(said: &Said) -> bool {
    matches!(said.look, Look::Nothing) && !said.text.is_empty()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What came with the message, at the right.
fn look(ink: &Ink, said: &Said, cx: &App) -> Option<AnyElement> {
    let size = ink.u(42.);
    let round = ink.u(11.);
    let badge =
        |kind, label: Option<&str>| file_badge(kind, label, ink.u(38.), cx).into_any_element();
    Some(match &said.look {
        Look::Nothing | Look::Voice(..) | Look::Poll => return None,
        Look::File(label) => badge(FileKind::Document, label.as_deref()),
        Look::Photo(None) => badge(FileKind::Image, None),
        Look::Video(None) => badge(FileKind::Video, None),
        Look::Sticker(None) => badge(FileKind::Sticker, None),
        Look::Sticker(Some(picture)) => img(picture.source(false))
            .size(ink.u(46.))
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        Look::Photo(Some(picture)) | Look::Video(Some(picture)) => div()
            .relative()
            .size(size)
            .child(
                img(picture.source(false))
                    .size(size)
                    .rounded(round)
                    .object_fit(ObjectFit::Cover),
            )
            .when(matches!(said.look, Look::Video(_)), |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(ink.u(20.))
                                .rounded_full()
                                .bg(gpui::black().opacity(0.6))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(ProductIcon::Play)
                                        .size(ink.u(10.))
                                        .text_color(gpui::white()),
                                ),
                        ),
                )
            })
            .into_any_element(),
    })
}

fn count(ink: &Ink, count: usize, cx: &App) -> Div {
    let pill = div()
        .flex_none()
        .h(ink.u(17.))
        .min_w(ink.u(17.))
        .px(ink.u(5.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(cx.theme().primary)
        .text_color(cx.theme().primary_foreground);
    crate::components::centred_count::centred_count(
        pill,
        crate::components::nav_rail::badge_label(count),
        ink.metrics.text_meta(),
        FontWeight::SEMIBOLD,
        "pile-count",
    )
}

fn face(who: &Person, size: Pixels, pile: &MessagePile, cx: &App) -> Avatar {
    Avatar::new(who.id.clone(), &who.name, size).picture(picture_key(pile, &who.id, cx), None)
}

/// A picture with a rim of the card's own colour around it.
fn ringed(ink: &Ink, face: impl IntoElement) -> Div {
    div().p(px(2.)).rounded_full().bg(ink.ground).child(face)
}

fn number(ink: &Ink, more: usize, cx: &App) -> AnyElement {
    div()
        .h(ink.u(24.))
        .min_w(ink.u(24.))
        .px(ink.u(5.))
        .rounded_full()
        .bg(cx.theme().secondary)
        .flex()
        .items_center()
        .justify_center()
        .text_size(ink.metrics.text_small())
        .font_weight(FontWeight::SEMIBOLD)
        .child(format!("+{more}"))
        .into_any_element()
}

/// Pictures that lie a little over each other, the first on the left.
fn row(ink: &Ink, faces: Vec<AnyElement>) -> Div {
    div().flex().items_center().children(
        faces
            .into_iter()
            .enumerate()
            .map(|(index, face)| ringed(ink, face).when(index > 0, |el| el.ml(-ink.u(8.)))),
    )
}

fn people_faces(
    ink: &Ink,
    who: &[Person],
    people: usize,
    pile: &MessagePile,
    cx: &App,
) -> Option<Div> {
    let mut faces: Vec<AnyElement> = who
        .iter()
        .take(FACES)
        .map(|who| face(who, ink.u(24.), pile, cx).into_any_element())
        .collect();
    let more = people.saturating_sub(faces.len());
    if more > 0 {
        faces.push(number(ink, more, cx));
    }
    (!faces.is_empty()).then(|| row(ink, faces))
}

/// The chats that are not laid out, as pictures and a number.
fn chat_faces(ink: &Ink, chats: &[Card], pile: &MessagePile, cx: &App) -> Option<Div> {
    let mut faces: Vec<AnyElement> = chats
        .iter()
        .take(FACES)
        .map(|card| {
            Avatar::new(card.chat.clone(), &card.title, ink.u(24.))
                .unmarked_group(card.group)
                .picture(picture_key(pile, &card.chat, cx), None)
                .into_any_element()
        })
        .collect();
    let more = chats.len().saturating_sub(faces.len());
    if more > 0 {
        faces.push(number(ink, more, cx));
    }
    (!faces.is_empty()).then(|| row(ink, faces))
}
