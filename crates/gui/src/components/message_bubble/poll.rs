//! A poll in the WhatsApp Web shape: the question, how many options a vote
//! takes, and one full-width row per option with its count, its share of the
//! voters and the faces of the newest of them.
//!
//! A poll nobody is known to have voted in draws its options bare, without
//! bars or zeros: votes cast before this device was linked are not known
//! here, and a zero would deny them. A tap is not painted as a vote either.
//! The mark fills when the poll's own votes hold it; until then the option
//! says it was requested.

use gpui::{
    App, ClickEvent, Entity, Hsla, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};

use crate::app::WhatsAppApp;
use crate::components::{Avatar, parts};
use crate::theme::{ActiveProductTheme as _, Metrics};
use velo_core::PollContent;

/// How many voters an option shows by their picture before it says "+N".
pub const POLL_FACES: usize = 3;

/// One voter's picture.
#[derive(Clone, Debug, PartialEq)]
pub struct PollFace {
    pub jid: SharedString,
    /// The cache key of their profile picture, when there is one.
    pub picture: Option<String>,
}

/// What the window adds to a poll's own content. Read out by the list, since
/// a row cannot look anything up in the app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PollMarks {
    /// The ballot asked for and not yet confirmed.
    pub pending: Option<Vec<u32>>,
    /// The newest voters of each option, at most [`POLL_FACES`] of them.
    pub faces: Vec<Vec<PollFace>>,
}

/// A poll and its options, each one a vote for that option.
#[allow(clippy::too_many_arguments)]
pub fn render_poll(
    poll: &PollContent,
    chat_jid: SharedString,
    message_id: &str,
    marks: &PollMarks,
    is_from_me: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let limit = poll.choice_limit();
    let own = poll.own_choices();
    let pending = marks.pending.as_deref().filter(|ballot| *ballot != own);
    let voters = poll.votes.len();
    let palette = cx.product().palette;
    let ground = cx.product().hsla(if is_from_me {
        palette.message_sent
    } else {
        palette.message_received
    });
    let hint: SharedString = if pending.is_some() {
        crate::tr!(VoteRequestedNotConfirmedTapToRetry).into()
    } else if limit == 1 {
        crate::tr!(SelectOne).into()
    } else if limit < poll.options.len() {
        crate::tr!(select_up_to, limit).into()
    } else {
        crate::tr!(SelectOneOrMore).into()
    };
    let view_entity = entity.clone();
    let view_chat = chat_jid.clone();
    let view_id = message_id.to_string();
    v_flex()
        .w_full()
        .min_w(metrics.scaled(220.0))
        .gap(metrics.space_xs())
        .child(
            div()
                .text_size(metrics.text_message())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(SharedString::from(poll.question.clone())),
        )
        .child(
            div()
                .text_size(metrics.text_small())
                .text_color(cx.theme().muted_foreground)
                .child(hint),
        )
        .children(
            poll.options
                .iter()
                .enumerate()
                // Unnamed raw options keep their index (see `PollContent`)
                // but draw nothing to tap: there is no name to show and no
                // ballot to cast for them.
                .filter(|(_, option)| !option.is_empty())
                .map(|(ix, option)| {
                    let vote_entity = entity.clone();
                    let vote_chat = chat_jid.clone();
                    let vote_id = message_id.to_string();
                    let index = ix as u32;
                    let chosen = own.contains(&index);
                    let requested = pending.is_some_and(|ballot| ballot.contains(&index) != chosen);
                    let count = poll.voters(index).count();
                    let faces = marks.faces.get(ix).map(Vec::as_slice).unwrap_or_default();
                    Button::new(SharedString::from(format!("poll-vote-{message_id}-{ix}")))
                        .ghost()
                        .w_full()
                        .h_auto()
                        .py(metrics.space_xs())
                        .cursor_pointer()
                        .toggled(chosen)
                        .accessibility_label(option.clone())
                        .tooltip(if chosen {
                            crate::tr!(TakeBackVote).to_string()
                        } else {
                            crate::tr!(vote_for, option)
                        })
                        .on_click(move |event: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            // The second half of a double click would undo
                            // what the first one asked for.
                            if event.click_count() > 1 {
                                return;
                            }
                            vote_entity.update(cx, |app, cx| {
                                app.vote_poll(&vote_chat, &vote_id, index, cx)
                            });
                        })
                        .child(
                            h_flex()
                                .w_full()
                                .items_start()
                                .gap(metrics.space_sm())
                                .child(render_mark(chosen, limit == 1, metrics, cx))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(metrics.space_xs())
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .items_start()
                                                .gap(metrics.space_sm())
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        // A button keeps its text on one line.
                                                        .whitespace_normal()
                                                        .text_size(metrics.text_message())
                                                        .text_color(cx.theme().foreground)
                                                        .child(SharedString::from(option.clone())),
                                                )
                                                .children(requested.then(|| {
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(metrics.text_small())
                                                        .text_color(cx.theme().primary)
                                                        .child(crate::tr!(Requested))
                                                }))
                                                .when(voters > 0, |el| {
                                                    el.child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .font_features(parts::tabular())
                                                            .text_size(metrics.text_small())
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child(count.to_string()),
                                                    )
                                                }),
                                        )
                                        .when(voters > 0, |el| {
                                            el.child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .gap(metrics.space_sm())
                                                    .child(render_share(
                                                        count as f32 / voters as f32,
                                                        metrics,
                                                        cx,
                                                    ))
                                                    .when(!faces.is_empty(), |el| {
                                                        el.child(render_faces(
                                                            faces, count, ground, metrics, cx,
                                                        ))
                                                    }),
                                            )
                                        }),
                                ),
                        )
                }),
        )
        .when(voters > 0, |el| {
            el.child(
                Button::new(SharedString::from(format!("poll-view-votes-{message_id}")))
                    .ghost()
                    .w_full()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        view_entity.update(cx, |app, cx| {
                            app.open_poll_votes(&view_chat, &view_id, cx);
                        });
                    })
                    .child(
                        div()
                            .text_size(metrics.text_small())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().primary)
                            .child(crate::tr!(ViewVotes)),
                    ),
            )
        })
}

/// How much of the voters an option has, as a bar.
fn render_share(share: f32, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .flex_1()
        .min_w_0()
        .h(metrics.space_xs())
        .rounded_full()
        .bg(cx.theme().muted_foreground.opacity(0.2))
        .when(share > 0.0, |el| {
            el.child(
                div()
                    .h_full()
                    .rounded_full()
                    .bg(cx.theme().primary)
                    .w(gpui::relative(share.min(1.0))),
            )
        })
}

/// The newest voters, overlapping, and how many more there are.
fn render_faces(
    faces: &[PollFace],
    count: usize,
    ground: Hsla,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let size = metrics.avatar_inline() * 0.65;
    let ring = metrics.bar_thin() * 0.75;
    let more = count.saturating_sub(faces.len());
    h_flex()
        .flex_shrink_0()
        .items_center()
        .children(faces.iter().enumerate().map(|(place, face)| {
            // The ring is the bubble itself, so one face reads as lying over
            // the next rather than running into it.
            div()
                .flex_shrink_0()
                .when(place > 0, |el| el.ml(-(size * 0.35)))
                .p(ring)
                .rounded_full()
                .bg(ground)
                .child(
                    Avatar::new(face.jid.clone(), "", size)
                        .picture(face.picture.clone(), None)
                        .on(ground),
                )
        }))
        .when(more > 0, |el| {
            el.child(
                div()
                    .pl(metrics.space_xxs())
                    .font_features(parts::tabular())
                    .text_size(metrics.text_micro())
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("+{more}")),
            )
        })
}

/// Round where one option can be chosen, square where several can. Filled
/// only for a vote the poll holds.
fn render_mark(chosen: bool, single: bool, metrics: Metrics, cx: &App) -> impl IntoElement + use<> {
    div()
        .flex_shrink_0()
        .mt(metrics.space_xxs())
        .size(metrics.icon_small())
        .flex()
        .items_center()
        .justify_center()
        .map(|el| {
            if single {
                el.rounded_full()
            } else {
                el.rounded(metrics.radius_sm() * 0.5)
            }
        })
        .border_1()
        .map(|el| {
            if chosen {
                el.border_color(cx.theme().primary)
                    .bg(cx.theme().primary)
                    .child(
                        Icon::new(IconName::Check)
                            .size(metrics.icon_small() * 0.75)
                            .text_color(cx.theme().primary_foreground),
                    )
            } else {
                el.border_color(cx.theme().muted_foreground)
            }
        })
}
