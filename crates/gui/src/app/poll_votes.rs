//! Who voted for what in a poll: the answers as they stand in the poll, and
//! under them the people, each once, with what they chose.
//!
//! A panel beside the conversation, which stays usable and makes room for it.
//! In a window too narrow for both it takes the conversation's place. It
//! holds only which poll it is about and reads the votes from the message, so
//! a vote that arrives while it is open is there on the next frame.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::components::poll_row::{
    PollFace, PollInks, PollMark, PollRow, PollTally, letter_of, render_face, render_poll_row,
    row_corners, voted_text,
};
use crate::components::{ProductIcon, parts};
use crate::motion::{self, Passage};
use crate::responsive::ResponsiveLayout;
use crate::theme::Metrics;
use gpui::{AnyElement, Pixels, Role, SharedString};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex, v_virtual_list};
use velo_core::{GroupMember, PollContent, PollVote};

/// From how many people on they can be searched.
const SEARCHED_FROM: usize = 20;

/// Open from the menu of a poll.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = message, no_json)]
pub struct ShowPollVotes {
    pub jid: SharedString,
    pub id: SharedString,
}

/// Take our own vote in a poll back, from its menu.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = message, no_json)]
pub struct TakeBackVote {
    pub jid: SharedString,
    pub id: SharedString,
}

/// Whose names are listed: those of one answer, or of none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Chosen {
    Answer(u32),
    NotVoted,
}

pub(super) struct PollVotesPanel {
    jid: String,
    message_id: String,
    /// `None` lists everybody who voted.
    chosen: Option<Chosen>,
    slide: Passage,
    /// Where the rows were drawn last, for the ring to come from.
    places: Rc<RefCell<HashMap<Chosen, Pixels>>>,
    /// How far above its row the ring starts, and a new number for each time
    /// it moves.
    ring: (usize, Pixels),
    search: Entity<InputState>,
    scroll: VirtualListScrollHandle,
    focus: FocusHandle,
}

/// Somebody in the list, by place in the poll's votes or in the group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Person {
    Voter(usize),
    Waiting(usize),
}

/// The people under the answers: ourselves first, then the newest vote first.
fn people(poll: &PollContent, chosen: Option<Chosen>, waiting: &[usize]) -> Vec<Person> {
    if chosen == Some(Chosen::NotVoted) {
        return waiting.iter().copied().map(Person::Waiting).collect();
    }
    let listed = |vote: &PollVote| match chosen {
        Some(Chosen::Answer(answer)) => vote.options.contains(&answer),
        _ => true,
    };
    let of = |own: bool| {
        poll.votes
            .iter()
            .enumerate()
            .filter(move |(_, vote)| vote.from_me == own && listed(vote))
            .map(|(place, _)| Person::Voter(place))
    };
    of(true).chain(of(false)).collect()
}

/// A telephone number out of an address that is one.
fn number_of(jid: &str) -> Option<String> {
    let digits = velo_core::format_phone_jid(jid)?;
    Some(digits.chars().filter(char::is_ascii_digit).collect())
}

/// An address without the device it was used from.
fn person_of(jid: &str) -> String {
    jid.parse::<Jid>()
        .map_or_else(|_| jid.to_owned(), |jid| jid.to_non_ad().to_string())
}

/// Which members have not voted, by place, ourselves first.
///
/// A group knows its members by one of two kinds of address and a vote may
/// carry the other. `None` when a voter could be one of the members without
/// it showing: a number that is wrong would be worse than none.
fn not_voted(
    votes: &[PollVote],
    members: &[GroupMember],
    phone_of: impl Fn(&str) -> Option<String>,
) -> Option<Vec<usize>> {
    if members.is_empty() {
        return None;
    }
    let digits = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
    // Each member's own address, and their number where it is known.
    let known: Vec<(String, Option<String>)> = members
        .iter()
        .map(|member| {
            let number = number_of(&member.jid)
                .or_else(|| member.phone.as_deref().map(digits))
                .or_else(|| phone_of(&member.jid));
            (person_of(&member.jid), number)
        })
        .collect();
    let mut voted = vec![false; members.len()];
    for vote in votes {
        if vote.from_me {
            for (place, member) in members.iter().enumerate() {
                voted[place] |= member.is_self;
            }
            continue;
        }
        let jid = person_of(&vote.voter);
        let number = number_of(&jid).or_else(|| phone_of(&jid));
        let found = known.iter().position(|(address, member_number)| {
            *address == jid || (number.is_some() && number == *member_number)
        });
        match found {
            Some(place) => voted[place] = true,
            None => {
                // Somebody who left, unless the group has members whose
                // address of this kind it does not say.
                let server = jid.rsplit_once('@').map(|(_, server)| server);
                let could_be = |(address, member_number): &(String, Option<String>)| {
                    let same_kind = address.rsplit_once('@').map(|(_, server)| server) == server;
                    !same_kind && (number.is_none() || member_number.is_none())
                };
                if known.iter().any(could_be) {
                    return None;
                }
            }
        }
    }
    let voted = &voted;
    let waiting = |own: bool| {
        members
            .iter()
            .enumerate()
            .filter(move |(place, member)| !voted[*place] && member.is_self == own)
            .map(|(place, _)| place)
    };
    Some(waiting(true).chain(waiting(false)).collect())
}

/// What somebody chose, in the order of the answers.
fn choices(poll: &PollContent, vote: &PollVote) -> String {
    vote.options
        .iter()
        .filter_map(|&option| poll.options.get(option as usize))
        .filter(|name| !name.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(", ")
}

impl WhatsAppApp {
    /// Open the votes of a poll beside its chat, at one answer or at all of
    /// them. Opened from the keyboard, it takes the keyboard.
    pub(crate) fn open_poll_votes(
        &mut self,
        jid: &str,
        message_id: &str,
        answer: Option<u32>,
        by_key: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.poll_of(jid, message_id).is_none() {
            return;
        }
        let chosen = answer.map(Chosen::Answer);
        let same = self
            .poll_votes
            .as_ref()
            .is_some_and(|panel| panel.jid == jid && panel.message_id == message_id);
        if same {
            if let Some(panel) = self.poll_votes.as_mut() {
                panel.slide.set(true);
            }
            self.choose_votes(chosen, cx);
        } else {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder(crate::tr!(Search)));
            cx.subscribe(
                &search,
                |_, _, event: &gpui_component::input::InputEvent, cx| {
                    if matches!(event, gpui_component::input::InputEvent::Change) {
                        cx.notify();
                    }
                },
            )
            .detach();
            // Another poll's votes take the place of the ones that are open.
            let slide = match self.poll_votes.take() {
                Some(mut panel) => {
                    panel.slide.set(true);
                    panel.slide
                }
                None => Passage::opening(),
            };
            self.poll_votes = Some(PollVotesPanel {
                jid: jid.to_owned(),
                message_id: message_id.to_owned(),
                chosen,
                slide,
                places: Rc::default(),
                ring: (0, Pixels::ZERO),
                search,
                scroll: VirtualListScrollHandle::new(),
                focus: cx.focus_handle(),
            });
        }
        self.message_info = None;
        self.member_search = None;
        self.group_panel = None;
        self.contact_info_open = false;
        self.shared_files_open = false;
        if let Some(panel) = self.poll_votes.as_ref().filter(|_| by_key) {
            window.focus(&panel.focus, cx);
        }
        self.request_group_members(jid);
        self.demand_people(self.own_addresses());
        self.ask_earlier_votes_again(jid, message_id, cx);
        cx.notify();
    }

    /// Let the panel go, if it is up. For Escape and the close button.
    pub(super) fn close_poll_votes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(panel) = self
            .poll_votes
            .as_mut()
            .filter(|panel| panel.slide.is_open())
        else {
            return false;
        };
        panel.slide.set(false);
        if panel.focus.contains_focused(window, cx) {
            window.focus(&self.root_focus, cx);
        }
        cx.notify();
        true
    }

    /// Whether the panel is up, and not on its way out.
    #[cfg(test)]
    pub(super) fn poll_votes_open(&self) -> bool {
        self.poll_votes
            .as_ref()
            .is_some_and(|panel| panel.slide.is_open())
    }

    /// How far the panel is open on this frame, which must be known before
    /// the conversation is laid out beside it. `covers`: it takes the
    /// conversation's place, so there is nothing to slide beside.
    pub(crate) fn sample_poll_votes(
        &mut self,
        covers: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> f32 {
        // Contact info and shared files stand in the same place, and were
        // opened later.
        if self.contact_info_open || self.shared_files_open {
            self.poll_votes = None;
        }
        let Some(panel) = self.poll_votes.as_mut() else {
            return 0.;
        };
        if covers {
            panel.slide.finish();
        }
        let open = panel.slide.sample(window, cx);
        if open <= 0. && !panel.slide.is_open() {
            self.poll_votes = None;
        }
        open
    }

    /// Choose the people who have not voted, for a review scene.
    #[cfg(test)]
    pub(super) fn review_not_voted(&mut self, cx: &mut Context<Self>) {
        self.choose_votes(Some(Chosen::NotVoted), cx);
    }

    /// Whether there is a panel to draw, on its way out included.
    pub(crate) fn poll_votes_shown(&self) -> bool {
        self.poll_votes.is_some()
    }

    /// List the people of one row, or everybody again.
    fn choose_votes(&mut self, chosen: Option<Chosen>, cx: &mut Context<Self>) {
        let Some(panel) = self.poll_votes.as_mut() else {
            return;
        };
        if panel.chosen == chosen {
            return;
        }
        let from = {
            let places = panel.places.borrow();
            let place = |row: Option<Chosen>| row.and_then(|row| places.get(&row).copied());
            match (place(panel.chosen), place(chosen)) {
                (Some(from), Some(to)) => from - to,
                _ => Pixels::ZERO,
            }
        };
        panel.ring = (panel.ring.0 + 1, from);
        panel.chosen = chosen;
        panel.scroll = VirtualListScrollHandle::new();
        cx.notify();
    }

    pub(super) fn poll_of(&self, jid: &str, message_id: &str) -> Option<&PollContent> {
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

    fn member_name(&self, member: &GroupMember) -> String {
        if member.is_self {
            return crate::tr!(You).to_string();
        }
        member
            .name
            .clone()
            .or_else(|| self.reaction_sender_label(&member.jid))
            .or_else(|| member.phone.clone())
            .or_else(|| velo_core::format_phone_jid(&member.jid))
            .unwrap_or_else(|| crate::tr!(UnknownContact).to_string())
    }

    /// The members who have not voted, or `None` where that is not certain.
    fn poll_not_voted(
        &self,
        jid: &str,
        message_id: &str,
        poll: &PollContent,
    ) -> Option<Vec<usize>> {
        if !self.find_chat(jid)?.is_group
            || self.earlier_votes_missing(jid, message_id)
            || self.earlier_votes_awaited(jid, message_id)
        {
            return None;
        }
        not_voted(&poll.votes, &self.group_members(jid)?.members, |jid| {
            self.known_phone(jid)
        })
    }

    /// What one line of the list says: who, by which picture, what they
    /// chose and when.
    fn describe_person(
        &self,
        jid: &str,
        poll: &PollContent,
        person: Person,
    ) -> Option<(String, PollFace, String, Option<String>)> {
        match person {
            Person::Voter(place) => {
                let vote = poll.votes.get(place)?;
                Some((
                    self.voter_name(vote),
                    self.poll_face(vote),
                    choices(poll, vote),
                    vote.at.map(|at| crate::utils::format_status_time(&at)),
                ))
            }
            Person::Waiting(place) => {
                let member = self.group_members(jid)?.members.get(place)?;
                let name = self.member_name(member);
                let face = PollFace {
                    letter: letter_of(&name),
                    picture: self.person_picture(&member.jid),
                    jid: member.jid.clone().into(),
                };
                Some((name, face, String::new(), None))
            }
        }
    }
}

fn person_height(with_choices: bool, metrics: Metrics) -> Pixels {
    metrics.scaled(if with_choices { 48. } else { 42. })
}

/// Somebody in the list.
#[allow(clippy::too_many_arguments)]
fn render_person(
    place: usize,
    count: usize,
    name: String,
    face: &PollFace,
    choices: Option<String>,
    at: Option<String>,
    inks: PollInks,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let corners = row_corners(place, count, metrics);
    let said: Vec<&str> = [Some(name.as_str()), choices.as_deref(), at.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let label = said.join(", ");
    h_flex()
        .id(("poll-person", place))
        .role(Role::ListItem)
        .aria_label(label)
        .w_full()
        .h(person_height(choices.is_some(), metrics))
        .items_center()
        .gap(metrics.scaled(10.))
        .pl(metrics.space_md())
        .pr(metrics.space_lg())
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_bl(corners.bottom_left)
        .rounded_br(corners.bottom_right)
        .bg(inks.person)
        .child(render_face(
            face,
            metrics.scaled(32.),
            cx.product().hsla(cx.product().palette.message_received),
            cx,
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().truncate().text_size(metrics.text_body()).child(name))
                .children(choices.map(|choices| {
                    div()
                        .truncate()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(choices)
                })),
        )
        .children(at.map(|at| {
            parts::meta()
                .flex_shrink_0()
                .text_size(metrics.text_meta())
                .text_color(cx.theme().muted_foreground)
                .child(at)
        }))
}

/// The answers, and under them who has not voted.
#[allow(clippy::too_many_arguments)]
fn render_answers(
    panel: &PollVotesPanel,
    poll: &PollContent,
    waiting: Option<usize>,
    chosen: Option<Chosen>,
    inks: PollInks,
    app: &Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let voters = poll.votes.len();
    let own = poll.own_choices();
    // Without votes the answers have nothing to tell here.
    let answers = (0u32..)
        .zip(&poll.options)
        .filter(|(_, name)| voters > 0 && !name.is_empty())
        .map(|(ix, name)| {
            (
                Chosen::Answer(ix),
                name.clone(),
                poll.voters(ix).count(),
                own.contains(&ix),
            )
        });
    let rows: Vec<_> = answers
        .chain(waiting.map(|count| {
            (
                Chosen::NotVoted,
                crate::tr!(NotVoted).to_string(),
                count,
                false,
            )
        }))
        .collect();
    let stack = rows.len();
    let single = poll.choice_limit() == 1;
    let (turn, from) = panel.ring;
    let accent = cx.theme().primary;
    v_flex()
        .w_full()
        .gap(metrics.space_xxs())
        .children(
            rows.into_iter()
                .enumerate()
                .map(|(place, (row, name, count, is_own))| {
                    let corners = row_corners(place, stack, metrics);
                    let is_chosen = chosen == Some(row);
                    let quiet = row == Chosen::NotVoted;
                    let key = match row {
                        Chosen::Answer(ix) => SharedString::from(format!("votes-{ix}")),
                        Chosen::NotVoted => SharedString::from("votes-waiting"),
                    };
                    let id = SharedString::from(format!("poll-{key}"));
                    let selector = id.clone();
                    let label = match (quiet, count) {
                        (true, _) => format!("{name}: {count}"),
                        (false, 1) => crate::tr!(option_one_vote, &name),
                        (false, _) => crate::tr!(option_votes, &name, count),
                    };
                    let app = app.clone();
                    let places = panel.places.clone();
                    let ring = is_chosen.then(|| {
                        motion::play(
                            motion::CHANGE,
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .border(metrics.scaled(1.5))
                                .border_color(accent)
                                .rounded_tl(corners.top_left)
                                .rounded_tr(corners.top_right)
                                .rounded_bl(corners.bottom_left)
                                .rounded_br(corners.bottom_right),
                            ("poll-votes-ring", turn),
                            move |el, t| {
                                let away = from * (1. - t);
                                el.top(away).bottom(-away)
                            },
                        )
                    });
                    div()
                        .relative()
                        .w_full()
                        .flex_shrink_0()
                        .child(
                            gpui::canvas(
                                move |bounds, _, _| {
                                    places.borrow_mut().insert(row, bounds.origin.y);
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .child(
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
                                .toggled(is_chosen)
                                .accessibility_label(label)
                                .on_click(move |_, _, cx| {
                                    app.update(cx, |app, cx| {
                                        app.choose_votes((!is_chosen).then_some(row), cx)
                                    });
                                })
                                .child(render_poll_row(
                                    PollRow {
                                        key,
                                        text: name.into(),
                                        single,
                                        mark: is_own.then_some(PollMark::Chosen),
                                        quiet,
                                        tally: Some(PollTally {
                                            count,
                                            voters: if quiet { 0 } else { voters },
                                            faces: &[],
                                        }),
                                        around_tally: None,
                                        corners,
                                    },
                                    inks,
                                    metrics,
                                    cx,
                                )),
                        )
                        .children(ring)
                }),
        )
}

/// The panel, `None` when none is open or its poll has gone. `covers`: it
/// stands in the conversation's place instead of beside it.
pub(crate) fn render_poll_votes(
    state: &WhatsAppApp,
    app: &Entity<WhatsAppApp>,
    layout: ResponsiveLayout,
    covers: bool,
    cx: &App,
) -> Option<AnyElement> {
    let panel = state.poll_votes.as_ref()?;
    let poll = state.poll_shown(&panel.jid, &panel.message_id)?;
    let poll = poll.as_ref();
    let metrics = *layout.metrics();
    let inks = PollInks::on_bubble(false, cx);
    let surface = cx.product().hsla(cx.product().palette.message_received);
    let missing = state.earlier_votes_missing(&panel.jid, &panel.message_id);
    let waiting = state.poll_not_voted(&panel.jid, &panel.message_id, poll);
    // A row that is not there any more cannot be the chosen one.
    let chosen = panel
        .chosen
        .filter(|chosen| *chosen != Chosen::NotVoted || waiting.is_some());
    let everybody = poll.votes.len().max(waiting.as_ref().map_or(0, Vec::len));
    let searched = everybody >= SEARCHED_FROM;
    let query = panel.search.read(cx).value().trim().to_lowercase();
    let mut listed = people(poll, chosen, waiting.as_deref().unwrap_or_default());
    if searched && !query.is_empty() {
        listed.retain(|person| {
            state
                .describe_person(&panel.jid, poll, *person)
                .is_some_and(|(name, ..)| name.to_lowercase().contains(&query))
        });
    }
    // What they chose is said by the row above them once one is chosen.
    let with_choices = chosen.is_none();
    let gap = metrics.space_xxs();
    let row = person_height(with_choices, metrics);
    let count = listed.len();
    let sizes = Rc::new(vec![gpui::size(layout.details_width(), row + gap); count]);
    let list_jid = panel.jid.clone();
    let list_id = panel.message_id.clone();
    let people_app = app.clone();
    // The app is only updated for something new, see `ChatListRows`.
    let list = v_virtual_list(
        state.chat_list_rows().clone(),
        "poll-votes-people",
        sizes,
        move |_, range, _, cx| {
            let state = people_app.read(cx);
            let Some(poll) = state
                .poll_shown(&list_jid, &list_id)
                .map(std::borrow::Cow::into_owned)
            else {
                return Vec::new();
            };
            let drawn: Vec<_> = range
                .filter_map(|place| {
                    let person = *listed.get(place)?;
                    let said = state.describe_person(&list_jid, &poll, person)?;
                    Some((place, said))
                })
                .collect();
            super::people::ask_for_people(
                &people_app,
                drawn.iter().map(|(_, (_, face, ..))| &face.jid),
                cx,
            );
            drawn
                .into_iter()
                .map(|(place, (name, face, choices, at))| {
                    div().w_full().h(row + gap).child(render_person(
                        place,
                        count,
                        name,
                        &face,
                        with_choices.then_some(choices),
                        at,
                        inks,
                        metrics,
                        cx,
                    ))
                })
                .collect::<Vec<_>>()
        },
    )
    .track_scroll(&panel.scroll)
    .size_full();
    let list = div()
        .id("poll-votes-list")
        .role(Role::List)
        .relative()
        .size_full()
        .child(list)
        .child(
            div()
                .absolute()
                .inset_0()
                .child(gpui_component::scroll::Scrollbar::vertical(&panel.scroll)),
        );
    // Not as the panel opens: only once somebody has chosen a row.
    let list = if panel.ring.0 == 0 {
        list.into_any_element()
    } else {
        motion::play(
            motion::CHANGE,
            list,
            ("poll-votes-people-in", panel.ring.0),
            |el, t| el.opacity(t),
        )
    };

    let close = app.clone();
    let close_button = Button::new("poll-votes-close")
        .ghost()
        .debug_selector(|| "poll-votes-close".into())
        .size(metrics.icon_button())
        .rounded_full()
        .icon(if covers {
            IconName::ArrowLeft
        } else {
            IconName::Close
        })
        .tooltip(crate::tr!(Close))
        .accessibility_label(crate::tr!(Close))
        .tab_stop(true)
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            close.update(cx, |app, cx| {
                app.close_poll_votes(window, cx);
            });
        });
    let inset = metrics.space_md();
    let head = h_flex()
        .flex_shrink_0()
        .items_start()
        .gap(metrics.space_sm())
        .pl(metrics.space_lg())
        .pb(metrics.space_md())
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .pt(metrics.space_sm())
                .child(
                    div()
                        .overflow_hidden()
                        .line_clamp(4)
                        .text_size(metrics.text_strong())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(poll.question.clone()),
                )
                .children(voted_text(poll.votes.len(), missing).map(|voted| {
                    div()
                        .text_size(metrics.text_small())
                        .text_color(cx.theme().muted_foreground)
                        .child(voted)
                }))
                .when(missing, |el| {
                    el.child(
                        div()
                            .debug_selector(|| "poll-votes-earlier-missing".into())
                            .text_size(metrics.text_small())
                            .text_color(cx.theme().muted_foreground)
                            .child(crate::tr!(EarlierVotesMayBeMissing)),
                    )
                }),
        )
        .map(|el| if covers { el.flex_row_reverse() } else { el })
        .child(close_button);
    let nobody = poll.votes.is_empty();
    let body = v_flex()
        .id("poll-votes")
        .debug_selector(|| "poll-votes-drawer".into())
        .track_focus(&panel.focus)
        .role(Role::Region)
        .aria_label(SharedString::from(format!(
            "{}: {}",
            crate::tr!(PollVotesTitle),
            poll.question
        )))
        .size_full()
        .occlude()
        .overflow_hidden()
        .p(inset)
        .bg(surface)
        .text_color(cx.theme().foreground)
        .child(head)
        .when(nobody, |el| {
            el.child(
                v_flex()
                    .debug_selector(|| "poll-votes-nobody".into())
                    .flex_shrink_0()
                    .items_center()
                    .gap(metrics.space_lg())
                    .py(metrics.space_xxl())
                    .text_color(cx.theme().muted_foreground)
                    .child(Icon::from(ProductIcon::AttachPoll).size(metrics.scaled(28.)))
                    .child(
                        div()
                            .text_size(metrics.text_body())
                            .child(crate::tr!(NoVotesYet)),
                    ),
            )
        })
        .child(
            // As tall as its rows, and no more than leaves room for people.
            div()
                .id("poll-votes-answers")
                .flex_shrink_0()
                .max_h(gpui::relative(0.46))
                .overflow_y_scroll()
                .child(render_answers(
                    panel,
                    poll,
                    waiting.as_ref().map(Vec::len),
                    chosen,
                    inks,
                    app,
                    metrics,
                    cx,
                )),
        )
        .when(searched, |el| {
            el.child(
                div().flex_shrink_0().pt(metrics.scaled(9.)).child(
                    crate::components::text_field(&panel.search)
                        .h(metrics.scaled(36.))
                        .rounded_full()
                        .aria_label(crate::tr!(Search))
                        .prefix(Icon::new(IconName::Search).text_color(cx.theme().muted_foreground))
                        .cleanable(true),
                ),
            )
        })
        .child(div().flex_1().min_h_0().pt(metrics.scaled(9.)).map(|el| {
            if count == 0 && !query.is_empty() && searched {
                el.child(
                    div()
                        .p(metrics.space_lg())
                        .text_size(metrics.text_body())
                        .text_color(cx.theme().muted_foreground)
                        .child(crate::tr!(NoMatches)),
                )
            } else {
                el.child(list)
            }
        }));
    if covers {
        return Some(
            motion::slide_in_right(
                div().flex_1().min_w_0().h_full().child(body),
                "poll-votes-in",
                metrics.space_xxl(),
            )
            .into_any_element(),
        );
    }
    // The panel keeps its width and comes in from the edge of the window as
    // the conversation makes room.
    let gap = metrics.scaled(7.);
    let width = layout.details_width();
    Some(
        div()
            .relative()
            .flex_shrink_0()
            .h_full()
            .w(width * layout.details_fraction())
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(width)
                    .p(gap)
                    .child(
                        body.rounded(metrics.scaled(24.))
                            .border_1()
                            .border_color(cx.theme().border),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, VisualTestContext, px, size};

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

    fn member(jid: &str, phone: Option<&str>) -> GroupMember {
        GroupMember {
            jid: jid.into(),
            name: None,
            phone: phone.map(str::to_owned),
            is_self: jid.starts_with("me"),
            is_admin: false,
        }
    }

    #[test]
    fn everybody_is_listed_once_and_we_come_first() {
        let poll = poll(vec![
            vote("a@lid", &[0, 2]),
            vote("", &[2]),
            vote("b@lid", &[0]),
        ]);
        use Person::{Voter, Waiting};
        assert_eq!(people(&poll, None, &[]), [Voter(1), Voter(0), Voter(2)]);
        assert_eq!(
            people(&poll, Some(Chosen::Answer(0)), &[]),
            [Voter(0), Voter(2)]
        );
        assert_eq!(
            people(&poll, Some(Chosen::Answer(2)), &[]),
            [Voter(1), Voter(0)]
        );
        assert_eq!(
            people(&poll, Some(Chosen::NotVoted), &[3, 1]),
            [Waiting(3), Waiting(1)]
        );
        assert_eq!(choices(&poll, &poll.votes[0]), "Beach, Forest");
    }

    #[test]
    fn who_has_not_voted_is_found_over_both_kinds_of_address() {
        let members = [
            member("11@lid", None),
            member("me@lid", None),
            member("12@lid", Some("+1 212 555 0100")),
        ];
        let nobody = |_: &str| None;
        assert_eq!(not_voted(&[], &members, nobody), Some(vec![1, 0, 2]));
        assert_eq!(
            not_voted(&[vote("", &[0]), vote("11:3@lid", &[0])], &members, nobody),
            Some(vec![2])
        );
        // The same person by the number the group says is theirs.
        let by_number = [
            member("me@lid", None),
            member("12@lid", Some("+1 212 555 0100")),
        ];
        assert_eq!(
            not_voted(
                &[vote("12125550100@s.whatsapp.net", &[0])],
                &by_number,
                |jid| { (jid == "me@lid").then(|| "12125550199".to_owned()) }
            ),
            Some(vec![0])
        );
    }

    /// A voter who may be a member nobody can match makes every number wrong.
    #[test]
    fn an_uncertain_voter_leaves_no_number() {
        let members = [member("11@lid", None), member("me@lid", None)];
        let nobody = |_: &str| None;
        let stranger = [vote("12125550100@s.whatsapp.net", &[0])];
        assert_eq!(not_voted(&stranger, &members, nobody), None);
        // Of the same kind they are simply not in the group any more.
        assert_eq!(
            not_voted(&[vote("99@lid", &[0])], &members, nobody),
            Some(vec![1, 0])
        );
        assert_eq!(not_voted(&[], &[], nobody), None);
    }

    fn fixture(
        cx: &mut gpui::TestAppContext,
        width: f32,
    ) -> (VisualTestContext, Entity<WhatsAppApp>) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
            cx.set_reduce_motion(true);
        });
        let mut held = None;
        let window = cx.open_window(size(px(width), px(800.)), |window, cx| {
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
                app.group_rosters.insert(
                    "1@g.us".into(),
                    velo_core::GroupRoster {
                        jid: "1@g.us".into(),
                        members: vec![
                            member("a@lid", None),
                            member("b@lid", None),
                            member("me@lid", None),
                        ],
                        posting_blocked: None,
                        details: None,
                        posting_known: true,
                    },
                );
                app
            });
            held = Some(app.clone());
            gpui_component::Root::new(app, window, cx)
        });
        let app = held.unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.select_chat("1@g.us".into(), ChatOpen::ToCompose, window, cx);
            });
        });
        draw(&mut cx);
        (cx, app)
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let at = cx.debug_bounds(selector).expect(selector).center();
        cx.simulate_click(at, Modifiers::none());
        draw(cx);
    }

    /// The panel stands beside the conversation, takes a vote that arrives
    /// while it is up, and Escape closes it.
    #[gpui::test]
    fn the_panel_opens_keeps_up_and_closes(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = fixture(cx, 1300.);
        let row = cx.debug_bounds("poll-vote-m-0").expect("the answer");
        click(&mut cx, "poll-view-votes-m");
        let panel = cx.debug_bounds("poll-votes-drawer").expect("the panel");
        let answer = cx.debug_bounds("poll-vote-m-0").expect("the chat stays");
        assert!(answer.right() < panel.left() && row.size == answer.size);
        assert!(cx.debug_bounds("poll-votes-waiting").is_some());

        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.handle_event(
                    velo_core::UiEvent::PollVotesChanged {
                        chat_jid: "1@g.us".into(),
                        message_id: "m".into(),
                        votes: vec![vote("", &[2]), vote("a@lid", &[0])],
                    },
                    cx,
                );
                assert_eq!(app.poll_of("1@g.us", "m").unwrap().own_choices(), [2]);
                assert!(app.poll_votes_open());
            });
        });
        draw(&mut cx);
        assert!(cx.debug_bounds("poll-votes-earlier-missing").is_none());
        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.earlier_votes_unanswered("1@g.us", "m");
                cx.notify();
            });
        });
        draw(&mut cx);
        assert!(cx.debug_bounds("poll-votes-earlier-missing").is_some());
        assert!(
            cx.debug_bounds("poll-votes-waiting").is_none(),
            "nobody can say who has not voted while votes are missing"
        );
        cx.update(|window, cx| app.update(cx, |app, cx| app.close_overlay(window, cx)));
        draw(&mut cx);
        assert!(app.read_with(&cx, |app, _| !app.poll_votes_shown()));
        assert!(cx.debug_bounds("poll-votes-drawer").is_none());
    }

    /// The faces open the votes at their answer and do not vote; the rest of
    /// the row votes and opens nothing.
    #[gpui::test]
    fn the_faces_open_their_answer_and_do_not_vote(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = fixture(cx, 1300.);
        assert!(
            cx.debug_bounds("poll-faces-m-2").is_none(),
            "no votes, no faces"
        );
        click(&mut cx, "poll-faces-m-0");
        app.read_with(&cx, |app, _| {
            assert_eq!(
                app.poll_votes.as_ref().unwrap().chosen,
                Some(Chosen::Answer(0))
            );
            let poll = app.poll_shown("1@g.us", "m").unwrap();
            assert!(poll.own_choices().is_empty());
        });
        // The chosen answer is let go of by choosing it again.
        click(&mut cx, "poll-votes-0");
        app.read_with(&cx, |app, _| {
            assert_eq!(app.poll_votes.as_ref().unwrap().chosen, None);
        });
        click(&mut cx, "poll-votes-waiting");
        app.read_with(&cx, |app, _| {
            assert_eq!(
                app.poll_votes.as_ref().unwrap().chosen,
                Some(Chosen::NotVoted)
            );
        });
    }

    /// Message info of our own poll says how it stands, and opens the votes.
    #[gpui::test]
    fn message_info_of_a_poll_opens_its_votes(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = fixture(cx, 1300.);
        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                let chat = app.find_chat_mut("1@g.us").unwrap();
                chat.messages.first_mut().unwrap().is_from_me = true;
                app.open_message_info("1@g.us", "m", cx);
            });
        });
        draw(&mut cx);
        click(&mut cx, "message-info-poll");
        app.read_with(&cx, |app, _| {
            assert!(app.message_info.is_none());
            assert!(app.poll_votes_open());
        });
    }

    /// Too narrow for both, the votes take the place of the conversation.
    #[gpui::test]
    fn in_a_narrow_window_the_votes_cover_the_chat(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = fixture(cx, 460.);
        click(&mut cx, "poll-view-votes-m");
        assert!(cx.debug_bounds("poll-votes-drawer").is_some());
        assert!(cx.debug_bounds("poll-vote-m-0").is_none());
        click(&mut cx, "poll-votes-close");
        assert!(app.read_with(&cx, |app, _| !app.poll_votes_shown()));
        assert!(cx.debug_bounds("poll-vote-m-0").is_some());
    }
}
