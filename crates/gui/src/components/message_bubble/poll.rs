//! A poll in the conversation: the question, a stack of answers that fill up
//! with their votes, and how many people voted on the line of the time.
//!
//! How one answer looks is [`crate::components::poll_row`]'s business. Here
//! each answer becomes a button that votes for it.
//!
//! A poll nobody is known to have voted in draws its answers bare, without
//! fills or zeros: votes cast before this device was linked are not known
//! here, and a zero would deny them. A tap is drawn at once as the vote it
//! asks for, with a clock for its mark until the vote is through. One that
//! did not go through is marked on the answer that was tapped, and tapping it
//! tries again.

use gpui::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement, Pixels, Role,
    SharedString, StatefulInteractiveElement as _, Styled, div, prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};

use crate::app::WhatsAppApp;
use crate::components::parts;
use crate::components::poll_row::{
    AroundTally, PollFace, PollInks, PollMark, PollRow, PollTally, render_poll_row, row_corners,
    voted_text,
};
use crate::responsive::ResponsiveLayout;
use crate::theme::Metrics;
use velo_core::PollContent;

/// How many voters an answer shows by their picture before it says "+N".
pub const POLL_FACES: usize = 3;
/// The same in a narrow window, where the answer needs the room.
const POLL_FACES_NARROW: usize = 2;

/// What the window adds to a poll's own content. Read out by the list, since
/// a row cannot look anything up in the app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PollMarks {
    /// The poll with the ballot tapped here in it, while that has no answer.
    pub drawn: Option<PollContent>,
    /// The answers that ballot adds to the vote we had.
    pub sending: Vec<u32>,
    /// The answers a tap was lost on: the vote did not go through.
    pub failed: Vec<u32>,
    /// The newest voters of each answer, at most [`POLL_FACES`] of them.
    pub faces: Vec<Vec<PollFace>>,
    /// Whether people may have voted whom this device does not know of.
    pub more_voters: bool,
}

impl PollMarks {
    fn mark(&self, option: u32, own: &[u32]) -> PollMark {
        if self.failed.contains(&option) {
            PollMark::Failed
        } else if self.sending.contains(&option) {
            PollMark::Sending
        } else if own.contains(&option) {
            PollMark::Chosen
        } else {
            PollMark::Open
        }
    }
}

/// The answers a poll can draw, by index. An unnamed raw option keeps its
/// index (see `PollContent`) but has no name to show and no vote to take.
fn named(poll: &PollContent) -> Vec<(u32, &str)> {
    (0u32..)
        .zip(&poll.options)
        .filter(|(_, option)| !option.is_empty())
        .map(|(ix, option)| (ix, option.as_str()))
        .collect()
}

/// How wide a poll is inside its bubble. Always the same, so it does not
/// change its size as votes come in, and less where the picture and the
/// buttons beside the bubble would push it out of the window.
fn poll_width(layout: ResponsiveLayout) -> Pixels {
    let metrics = layout.metrics();
    let widest = metrics
        .scaled(268.)
        .min(layout.max_bubble_width() - metrics.bubble_padding_x() * 2.);
    if layout.is_mobile() {
        widest
            .min(layout.viewport().width - metrics.scaled(188.))
            .max(metrics.scaled(180.))
    } else {
        widest
    }
}

/// The question and its answers, each one a vote for that answer.
#[allow(clippy::too_many_arguments)]
pub fn render_poll(
    poll: &PollContent,
    chat_jid: SharedString,
    message_id: &str,
    marks: &PollMarks,
    is_from_me: bool,
    entity: Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = *layout.metrics();
    let poll = marks.drawn.as_ref().unwrap_or(poll);
    let limit = poll.choice_limit();
    let own = poll.own_choices();
    let voters = poll.votes.len();
    let inks = PollInks::on_bubble(is_from_me, cx);
    let answers = named(poll);
    let stack = answers.len();
    let most_faces = if layout.is_mobile() {
        POLL_FACES_NARROW
    } else {
        POLL_FACES
    };
    // How many may be chosen shows in the shape of the marks. Only a limit
    // between one and all of them needs saying.
    let limited = limit > 1 && limit < stack;
    let hint: SharedString = if limit == 1 {
        crate::tr!(SelectOne).into()
    } else if limited {
        crate::tr!(select_up_to, limit).into()
    } else {
        crate::tr!(SelectOneOrMore).into()
    };
    let rows = answers.into_iter().enumerate().map(|(place, (ix, text))| {
        let count = poll.voters(ix).count();
        let faces = marks
            .faces
            .get(ix as usize)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mark = marks.mark(ix, own);
        let corners = row_corners(place, stack, metrics);
        let key = SharedString::from(format!("{message_id}-{ix}"));
        let id = SharedString::from(format!("poll-vote-{key}"));
        let selector = id.clone();
        let vote_entity = entity.clone();
        let vote_chat = chat_jid.clone();
        let vote_id = message_id.to_string();
        // The faces and the count open who they are. Nobody, nothing to open.
        let around_tally = (count > 0).then(|| {
            let id = SharedString::from(format!("poll-faces-{key}"));
            let look = inks.faces_button(cx);
            let label = crate::tr!(who_voted_for, text);
            let entity = entity.clone();
            let chat = chat_jid.clone();
            let message_id = message_id.to_string();
            Box::new(move |tally: AnyElement| {
                let selector = id.clone();
                Button::new(id)
                    .custom(look)
                    .debug_selector(move || selector.to_string())
                    // The answer under it is neither lit nor voted for.
                    .block_mouse_except_scroll()
                    .flex_shrink_0()
                    .h_auto()
                    .p_0()
                    .px(metrics.space_sm())
                    .py(metrics.space_xs())
                    .mx(-metrics.space_sm())
                    .my(-metrics.space_xs())
                    .rounded(metrics.scaled(9.))
                    .cursor_pointer()
                    .accessibility_label(label)
                    .on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        let by_key = event.is_keyboard();
                        entity.update(cx, |app, cx| {
                            app.open_poll_votes(&chat, &message_id, Some(ix), by_key, window, cx);
                        });
                    })
                    .child(tally)
                    .into_any_element()
            }) as AroundTally
        });
        Button::new(id)
            .custom(inks.button(cx))
            .bg(inks.row)
            .debug_selector(move || selector.to_string())
            .w_full()
            .h_auto()
            .p_0()
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
            .cursor_pointer()
            .toggled(own.contains(&ix))
            .accessibility_label(spoken_answer(text, count, voters))
            .when(mark == PollMark::Failed, |el| {
                el.tooltip(crate::tr!(VoteNotSent))
            })
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                vote_entity.update(cx, |app, cx| app.vote_poll(&vote_chat, &vote_id, ix, cx));
            })
            .child(render_poll_row(
                PollRow {
                    key,
                    text: text.to_string().into(),
                    single: limit == 1,
                    mark: Some(mark),
                    quiet: false,
                    around_tally,
                    tally: (voters > 0).then(|| PollTally {
                        count,
                        voters,
                        faces: &faces[..faces.len().min(most_faces)],
                    }),
                    corners,
                },
                inks,
                metrics,
                cx,
            ))
    });
    let question = SharedString::from(poll.question.clone());
    v_flex()
        .id(SharedString::from(format!("poll-{message_id}")))
        .role(Role::Group)
        .aria_label(SharedString::from(format!("{question}. {hint}")))
        .w(poll_width(layout))
        .gap(metrics.space_md())
        .child(
            h_flex()
                .items_start()
                .justify_between()
                .gap(metrics.space_md())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(metrics.text_message())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(question),
                )
                .when(limited, |el| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .text_size(metrics.text_small())
                            .text_color(parts::subtle(cx))
                            .child(crate::tr!(poll_max, limit)),
                    )
                }),
        )
        .child(
            // Closer to the edge of the bubble than its text, so the answers'
            // own padding brings their marks near the question's left edge.
            v_flex()
                .mx(-row_outset(metrics))
                .gap(metrics.space_xxs())
                .children(rows),
        )
}

/// How far the answers reach into the padding of the bubble.
fn row_outset(metrics: Metrics) -> Pixels {
    metrics.bubble_padding_x() - metrics.space_sm()
}

/// An answer as a screen reader says it. Whether it is chosen is the state of
/// the button.
fn spoken_answer(text: &str, count: usize, voters: usize) -> String {
    match (voters, count) {
        (0, _) => text.to_string(),
        (_, 1) => crate::tr!(option_one_vote, text),
        _ => crate::tr!(option_votes, text, count),
    }
}

/// What stands beside the time: how many voted, which opens who did, and
/// that a vote was not sent. Takes the room there is, so that the time stays
/// at the right edge.
#[allow(clippy::too_many_arguments)]
pub fn render_poll_footer(
    poll: &PollContent,
    chat_jid: SharedString,
    message_id: &str,
    marks: &PollMarks,
    is_from_me: bool,
    unsent: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    if unsent {
        return render_unsent(message_id, entity, metrics, cx);
    }
    let poll = marks.drawn.as_ref().unwrap_or(poll);
    let inks = PollInks::on_bubble(is_from_me, cx);
    let message_id = message_id.to_string();
    h_flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(metrics.space_md())
        .when(!marks.failed.is_empty(), |el| {
            let selector = format!("poll-not-sent-{message_id}");
            el.child(
                div()
                    .debug_selector(move || selector)
                    .flex_shrink_0()
                    .text_size(metrics.text_small())
                    .text_color(cx.theme().danger)
                    .child(crate::tr!(NotSent)),
            )
        })
        .children(
            voted_text(poll.votes.len(), marks.more_voters).map(|voted| {
                let id = SharedString::from(format!("poll-view-votes-{message_id}"));
                let selector = id.clone();
                let pad = metrics.space_sm();
                Button::new(id)
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .hover(inks.accent.opacity(0.18))
                            .active(inks.accent.opacity(0.36)),
                    )
                    .debug_selector(move || selector.to_string())
                    .h_auto()
                    .p_0()
                    .px(pad)
                    .py(metrics.space_xxs())
                    // The text stands on the bubble's own left edge.
                    .ml(-pad)
                    .rounded(metrics.radius_sm())
                    .cursor_pointer()
                    .accessibility_label(format!("{}: {voted}", crate::tr!(ViewVotes)))
                    .when(marks.more_voters, |el| {
                        el.tooltip(crate::tr!(EarlierVotesMayBeMissing))
                    })
                    .on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        let by_key = event.is_keyboard();
                        entity.update(cx, |app, cx| {
                            app.open_poll_votes(&chat_jid, &message_id, None, by_key, window, cx);
                        });
                    })
                    .child(
                        h_flex()
                            .items_center()
                            .gap(metrics.space_xxs())
                            .text_size(metrics.text_small())
                            .text_color(inks.accent)
                            .child(voted)
                            .child(
                                Icon::new(IconName::ChevronRight)
                                    .size(metrics.icon_small())
                                    .text_color(inks.accent),
                            ),
                    )
            }),
        )
        .into_any_element()
}

/// The foot of a poll that was not sent: the way to try again.
fn render_unsent(
    message_id: &str,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let id = SharedString::from(format!("poll-unsent-{message_id}"));
    let selector = id.clone();
    let message_id = message_id.to_string();
    let danger = cx.theme().danger;
    let pad = metrics.space_sm();
    h_flex()
        .flex_1()
        .min_w_0()
        .child(
            Button::new(id)
                .custom(
                    ButtonCustomVariant::new(cx)
                        .hover(danger.opacity(0.14))
                        .active(danger.opacity(0.24)),
                )
                .debug_selector(move || selector.to_string())
                .h_auto()
                .p_0()
                .px(pad)
                .py(metrics.space_xxs())
                .ml(-pad)
                .rounded(metrics.radius_sm())
                .cursor_pointer()
                .accessibility_label(crate::tr!(PollNotSentRetry))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    entity.update(cx, |app, cx| app.retry_send(&message_id, window, cx));
                })
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(danger)
                        .child(crate::tr!(PollNotSentRetry)),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::responsive::MobilePanel;
    use crate::theme::metrics::Density;
    use gpui::{px, size};

    #[test]
    fn the_mark_says_where_our_vote_stands() {
        let marks = PollMarks {
            sending: vec![1],
            failed: vec![2],
            ..Default::default()
        };
        let own = [0, 1];
        assert_eq!(marks.mark(0, &own), PollMark::Chosen);
        assert_eq!(marks.mark(1, &own), PollMark::Sending);
        assert_eq!(marks.mark(2, &own), PollMark::Failed);
        assert_eq!(marks.mark(3, &own), PollMark::Open);
    }

    #[test]
    fn an_unnamed_answer_is_left_out_and_keeps_its_index() {
        let poll = PollContent {
            question: "Where?".into(),
            options: vec!["Beach".into(), String::new(), "Forest".into()],
            selectable_count: 0,
            votes: Vec::new(),
        };
        assert_eq!(named(&poll), [(0, "Beach"), (2, "Forest")]);
    }

    /// The picture, the bubble and the buttons beside it fit a narrow window.
    #[test]
    fn a_narrow_window_holds_the_poll_and_what_is_beside_it() {
        let metrics = Metrics::new(16.0, Density::Comfortable);
        let width = |window: f32| {
            poll_width(ResponsiveLayout::new(
                size(px(window), px(800.)),
                MobilePanel::Chat,
                metrics,
            ))
        };
        assert_eq!(width(1200.), px(268.));
        assert_eq!(width(460.), px(268.));
        assert_eq!(width(400.), px(212.));
    }
}
