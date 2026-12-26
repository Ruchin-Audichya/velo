//! "View votes": everybody known to have voted in a poll, under the option
//! they chose, and when.
//!
//! A panel over the conversation, the same one "Message info" slides in. It
//! holds only which poll it is about and reads the votes from the message, so
//! a vote that arrives while it is open is there on the next frame.

use super::*;
use crate::components::message_bubble::PollFace;
use crate::components::parts;
use crate::theme::Metrics;
use gpui::SharedString;
use gpui_component::ActiveTheme as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};
use velo_core::{PollContent, PollVote};

pub(super) struct PollVotesPanel {
    jid: String,
    message_id: String,
}

/// How many voters' pictures are asked for when the panel opens.
const PICTURES: usize = 60;

impl WhatsAppApp {
    pub(crate) fn open_poll_votes(&mut self, jid: &str, message_id: &str, cx: &mut Context<Self>) {
        if self.delete_confirmation.is_some()
            || self.chat_confirmation.is_some()
            || self.forward_picker.is_some()
        {
            return;
        }
        let Some(poll) = self.poll_of(jid, message_id) else {
            return;
        };
        let voters: Vec<String> = poll
            .votes
            .iter()
            .filter(|vote| !vote.from_me)
            .take(PICTURES)
            .map(|vote| vote.voter.clone())
            .collect();
        self.message_info = None;
        self.poll_votes = Some(PollVotesPanel {
            jid: jid.to_owned(),
            message_id: message_id.to_owned(),
        });
        self.demand_avatars_for(&voters);
        cx.notify();
    }

    /// Close the panel, if it is up. For Escape and the close button.
    pub(super) fn close_poll_votes(&mut self, cx: &mut Context<Self>) -> bool {
        if self.poll_votes.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    fn poll_of(&self, jid: &str, message_id: &str) -> Option<&PollContent> {
        self.find_chat(jid)?
            .messages
            .iter()
            .find(|message| message.id == message_id)?
            .poll
            .as_ref()
    }

    fn voter_name(&self, vote: &PollVote) -> String {
        if vote.from_me {
            return crate::tr!(You).to_string();
        }
        vote.name
            .clone()
            .or_else(|| self.reaction_sender_label(&vote.voter))
            .or_else(|| velo_core::format_phone_jid(&vote.voter))
            .unwrap_or_else(|| crate::tr!(UnknownContact).to_string())
    }
}

/// One line of the list. All are as tall as each other, which is what lets
/// only the ones on screen be built.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Option {
        name: SharedString,
        count: usize,
    },
    /// By place in the poll's votes.
    Voter(usize),
}

/// Each option followed by the people who chose it, newest first.
fn lines(poll: &PollContent) -> Vec<Line> {
    let mut lines = Vec::new();
    for (index, name) in poll.options.iter().enumerate() {
        if name.is_empty() {
            continue;
        }
        let index = index as u32;
        lines.push(Line::Option {
            name: name.clone().into(),
            count: poll.voters(index).count(),
        });
        lines.extend(
            poll.votes
                .iter()
                .enumerate()
                .filter(|(_, vote)| vote.options.contains(&index))
                .map(|(place, _)| Line::Voter(place)),
        );
    }
    lines
}

fn row_height(metrics: Metrics) -> gpui::Pixels {
    metrics.rail_target() + metrics.space_lg()
}

fn render_option(
    name: SharedString,
    count: usize,
    first: bool,
    metrics: Metrics,
    cx: &App,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(metrics.space_lg())
        .w_full()
        .h(row_height(metrics))
        .when(!first, |el| el.border_t_1().border_color(cx.theme().border))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .line_clamp(2)
                .text_size(metrics.text_body())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(name),
        )
        .child(
            parts::meta()
                .flex_shrink_0()
                .font_features(parts::tabular())
                .text_size(metrics.text_small())
                .text_color(cx.theme().muted_foreground)
                .child(count.to_string()),
        )
}

fn render_voter(
    name: String,
    face: PollFace,
    at: Option<String>,
    metrics: Metrics,
    cx: &App,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(metrics.space_lg())
        .w_full()
        .h(row_height(metrics))
        .child(
            crate::components::Avatar::new(face.jid, &name, metrics.avatar_header())
                .picture(face.picture, None)
                .on(cx.theme().background),
        )
        .child(
            parts::detail_stack()
                .child(div().truncate().text_size(metrics.text_body()).child(name))
                .children(at.map(|at| {
                    parts::meta()
                        .truncate()
                        .text_size(metrics.text_meta())
                        .text_color(cx.theme().muted_foreground)
                        .child(at)
                })),
        )
}

pub(super) fn render_poll_votes(
    panel: &PollVotesPanel,
    state: &WhatsAppApp,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    let poll = state.poll_of(&panel.jid, &panel.message_id);
    let question = poll.map_or(String::new(), |poll| poll.question.clone());
    let voted: SharedString = match poll.map_or(0, |poll| poll.votes.len()) {
        0 => crate::tr!(NoVotesYet).into(),
        1 => crate::tr!(OnePersonVoted).into(),
        count => crate::tr!(people_voted, count).into(),
    };
    let rows = poll.map(lines).unwrap_or_default();
    let list_app = app.clone();
    let (jid, message_id) = (panel.jid.clone(), panel.message_id.clone());
    let list = gpui::uniform_list("poll-votes-rows", rows.len(), move |range, _, cx| {
        let state = list_app.read(cx);
        range
            .filter_map(|index| match rows.get(index)? {
                Line::Option { name, count } => {
                    Some(render_option(name.clone(), *count, index == 0, metrics, cx))
                }
                Line::Voter(place) => {
                    let vote = state.poll_of(&jid, &message_id)?.votes.get(*place)?;
                    Some(render_voter(
                        state.voter_name(vote),
                        state.poll_face(vote),
                        vote.at.map(|at| crate::utils::format_status_time(&at)),
                        metrics,
                        cx,
                    ))
                }
            })
            .collect()
    })
    .flex_1()
    .min_h_0()
    .w_full();
    let close = app.clone();
    let dismiss = app;
    let width = metrics.details_width() * 1.25;
    let drawer = div()
        .id("poll-votes-drawer")
        .debug_selector(|| "poll-votes-drawer".into())
        .w(width)
        .max_w_full()
        .h_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .border_l_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .shadow_lg()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .h(metrics.header_height())
                .px(metrics.space_xl())
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_size(metrics.text_heading())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(crate::tr!(PollVotesTitle)),
                )
                .child(
                    Button::new("poll-votes-close")
                        .ghost()
                        .icon(gpui_component::IconName::Close)
                        .tooltip(crate::tr!(Close))
                        .accessibility_label(crate::tr!(Close))
                        .tab_stop(true)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            close.update(cx, |app, cx| {
                                app.close_poll_votes(cx);
                            });
                        }),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .px(metrics.space_xl())
                .pt(metrics.space_xl())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_shrink_0()
                        .gap(metrics.space_xs())
                        .child(
                            div()
                                .overflow_hidden()
                                .line_clamp(4)
                                .text_size(metrics.text_title())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(question),
                        )
                        .child(
                            div()
                                .text_size(metrics.text_small())
                                .text_color(cx.theme().muted_foreground)
                                .child(voted),
                        ),
                )
                .child(list),
        );
    div()
        .id("poll-votes-modal")
        .debug_selector(|| "poll-votes-modal".into())
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .justify_end()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
            cx.stop_propagation();
            dismiss.update(cx, |app, cx| {
                app.close_poll_votes(cx);
            });
        })
        .child(crate::motion::fade_in(
            div()
                .absolute()
                .inset_0()
                .bg(parts::scrim(cx).opacity(0.55)),
            "poll-votes-scrim",
        ))
        .child(crate::motion::slide_in_right(
            drawer,
            "poll-votes-in",
            width * 0.5,
        ))
        .focus_trap("poll-votes-trap", focus)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vote(voter: &str, options: &[u32]) -> PollVote {
        PollVote {
            voter: voter.into(),
            name: None,
            from_me: voter.is_empty(),
            options: options.to_vec(),
            at: Some(velo_core::fixtures::at(1)),
        }
    }

    fn poll(votes: Vec<PollVote>) -> PollContent {
        PollContent {
            question: "Where?".into(),
            options: vec!["Beach".into(), String::new(), "Forest".into()],
            selectable_count: 0,
            votes,
        }
    }

    #[test]
    fn every_option_is_listed_with_its_own_voters() {
        let poll = poll(vec![vote("a@lid", &[0, 2]), vote("", &[2])]);
        assert_eq!(
            lines(&poll),
            [
                Line::Option {
                    name: "Beach".into(),
                    count: 1
                },
                Line::Voter(0),
                Line::Option {
                    name: "Forest".into(),
                    count: 2
                },
                Line::Voter(0),
                Line::Voter(1),
            ]
        );
    }

    /// The panel opens over the conversation, takes a vote that arrives while
    /// it is up, and Escape closes it.
    #[gpui::test]
    fn the_panel_opens_keeps_up_and_closes(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
        });
        let mut held = None;
        let window = cx.open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
            let app = cx.new(|cx| {
                let mut app = WhatsAppApp::new(cx);
                app.app_state = AppState::Connected;
                app.destination = Destination::Chats;
                let mut chat = Chat::new("1@g.us".into());
                chat.is_group = true;
                let mut message =
                    ChatMessage::new_incoming("m".into(), "a@lid".into(), String::new());
                message.poll = Some(poll(vec![vote("a@lid", &[0])]));
                chat.messages.push(message);
                app.chats.push(Arc::new(chat));
                app
            });
            held = Some(app.clone());
            gpui_component::Root::new(app, window, cx)
        });
        let app = held.unwrap();
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.select_chat("1@g.us".into(), ChatOpen::ToCompose, window, cx);
                app.open_poll_votes("1@g.us", "m", cx);
                assert!(app.poll_votes.is_some());
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("poll-votes-drawer").is_some());

        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.pending_ballots
                    .insert(("1@g.us".into(), "m".into()), vec![2]);
                app.handle_event(
                    velo_core::UiEvent::PollVotesChanged {
                        chat_jid: "1@g.us".into(),
                        message_id: "m".into(),
                        votes: vec![vote("", &[2]), vote("a@lid", &[0])],
                    },
                    cx,
                );
                assert_eq!(app.poll_of("1@g.us", "m").unwrap().own_choices(), [2]);
                assert!(app.pending_ballots.is_empty(), "the request was answered");
                assert!(app.poll_votes.is_some());
            });
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| app.update(cx, |app, cx| app.close_overlay(window, cx)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(app.read_with(&cx, |app, _| app.poll_votes.is_none()));
        assert!(cx.debug_bounds("poll-votes-modal").is_none());
    }
}
