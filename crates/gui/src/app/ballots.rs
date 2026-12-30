//! What a tap on a poll does before WhatsApp has answered it.
//!
//! A vote is a whole ballot that replaces the one before it, so taps add up
//! here: each one changes the ballot on show, which is drawn at once and is
//! what gets sent. One ballot per poll is on its way at a time. Taps made
//! meanwhile wait and leave together as one, so the last ballot sent is always
//! the last one asked for, whatever order the network keeps.
//!
//! Also here is the question for the votes a poll had before this device could
//! see them. It goes to the user's phone, so it is asked for one poll at a
//! time and once per connection, and again when somebody opens the votes of a
//! poll whose question had no answer.

use super::*;
use crate::components::message_bubble::{POLL_FACES, PollMarks};
use crate::components::poll_row::{PollFace, letter_of};

/// A poll by chat and message.
type PollKey = (String, String);

/// The ballot after a tap on `option`, or `None` when the ballot is full.
///
/// A tap takes a chosen option off and adds any other. A poll that allows one
/// choice moves the vote instead.
fn toggled(shown: &[u32], option: u32, limit: usize) -> Option<Vec<u32>> {
    let mut ballot = shown.to_vec();
    if ballot.contains(&option) {
        ballot.retain(|held| *held != option);
    } else if limit == 1 {
        ballot = vec![option];
    } else if ballot.len() < limit {
        ballot.push(option);
        ballot.sort_unstable();
    } else {
        return None;
    }
    Some(ballot)
}

/// The answers a tap was about, from the ballot before it and the one it asked
/// for: what it added, or what it took off if it added nothing.
fn tapped(before: &[u32], wanted: &[u32]) -> Vec<u32> {
    let missing = |from: &[u32], other: &[u32]| -> Vec<u32> {
        from.iter()
            .copied()
            .filter(|option| !other.contains(option))
            .collect()
    };
    let added = missing(wanted, before);
    if added.is_empty() {
        missing(before, wanted)
    } else {
        added
    }
}

struct Ballot {
    /// What the taps add up to, and what is drawn.
    wanted: Vec<u32>,
    /// What is on its way.
    sent: Vec<u32>,
}

/// What an answer to a ballot leaves to be done.
#[derive(Debug, PartialEq, Eq)]
struct Answered {
    /// The ballot that is now our vote.
    cast: Option<Vec<u32>>,
    /// The ballot to send next, tapped together while this one was out.
    next: Option<Vec<u32>>,
    /// The ballot that was asked for last and is lost.
    lost: Option<Vec<u32>>,
}

/// The ballots asked for in this window that have no answer yet, and the
/// answers whose tap was lost.
#[derive(Default)]
pub(super) struct Ballots {
    out: HashMap<PollKey, Ballot>,
    failed: HashMap<PollKey, Vec<u32>>,
}

impl Ballots {
    pub(super) fn clear(&mut self) {
        self.out.clear();
        self.failed.clear();
    }

    fn shown(&self, key: &PollKey) -> Option<&[u32]> {
        self.out.get(key).map(|ballot| ballot.wanted.as_slice())
    }

    /// Show this ballot, and say whether it can leave now.
    fn want(&mut self, key: PollKey, wanted: Vec<u32>) -> bool {
        self.failed.remove(&key);
        match self.out.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut held) => {
                held.get_mut().wanted = wanted;
                false
            }
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(Ballot {
                    sent: wanted.clone(),
                    wanted,
                });
                true
            }
        }
    }

    /// The ballot on its way was cast, or was not. With nothing newer to send
    /// it is let go of, and the poll's own votes are what is drawn again.
    fn answered(&mut self, key: &PollKey, cast: bool) -> Option<Answered> {
        let ballot = self.out.get_mut(key)?;
        let sent = ballot.sent.clone();
        let lost = (!cast && ballot.wanted == sent).then(|| sent.clone());
        let next = (ballot.wanted != sent).then(|| ballot.wanted.clone());
        match &next {
            Some(next) => ballot.sent.clone_from(next),
            None => {
                self.out.remove(key);
            }
        }
        Some(Answered {
            cast: cast.then_some(sent),
            next,
            lost,
        })
    }
}

/// How many polls wait to be asked about. Scrolling through a long group
/// passes more than anybody stays to read.
const MAX_WAITING: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Earlier {
    Waiting,
    Asking,
    /// Every vote is here.
    Complete,
    /// The phone did not say, so some may not be.
    Missing,
}

/// What is known of the votes polls had before this device could see them.
#[derive(Default)]
pub(super) struct EarlierVotes {
    polls: HashMap<PollKey, Earlier>,
    /// The one to ask about next is the last.
    waiting: Vec<PollKey>,
    asking: bool,
}

impl EarlierVotes {
    /// Forget the answers of the last connection. A question still out keeps
    /// its place, so there is never a second beside it.
    pub(super) fn new_connection(&mut self) {
        self.polls.clear();
        self.waiting.clear();
    }

    fn want(&mut self, key: PollKey) {
        if self.polls.contains_key(&key) {
            return;
        }
        if self.waiting.len() >= MAX_WAITING {
            let dropped = self.waiting.remove(0);
            self.polls.remove(&dropped);
        }
        self.polls.insert(key.clone(), Earlier::Waiting);
        self.waiting.push(key);
    }

    /// Somebody wants to see this poll's votes. A question that had no answer
    /// is asked again; one that is waiting or out is not asked twice.
    fn want_again(&mut self, key: PollKey) {
        if self.polls.get(&key) == Some(&Earlier::Missing) {
            self.polls.remove(&key);
        }
        self.want(key);
    }

    /// The poll to ask about now, if none is being asked about.
    fn next(&mut self) -> Option<PollKey> {
        if self.asking {
            return None;
        }
        let key = self.waiting.pop()?;
        self.asking = true;
        self.polls.insert(key.clone(), Earlier::Asking);
        Some(key)
    }

    fn answered(&mut self, key: &PollKey, complete: bool) {
        self.asking = false;
        // An answer to a question from before a reconnect finds the poll
        // unknown, or waiting to be asked about again.
        if let Some(state) = self.polls.get_mut(key)
            && *state == Earlier::Asking
        {
            *state = if complete {
                Earlier::Complete
            } else {
                Earlier::Missing
            };
        }
    }
}

impl WhatsAppApp {
    /// Tap one option of a poll.
    ///
    /// The tap works from the ballot on show: what earlier taps asked for, or
    /// else our vote as the poll holds it, whichever device cast it.
    pub fn vote_poll(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        option_index: u32,
        cx: &mut Context<Self>,
    ) {
        // Nobody can vote in a poll that has not been sent.
        if is_local_id(message_id) {
            return;
        }
        if !self.can_send() {
            self.notify_user(crate::tr!(VoteNotSent), notices::Tone::Problem, cx);
            return;
        }
        let key = (chat_jid.to_string(), message_id.to_string());
        let Some(ballot) = self.poll_of(chat_jid, message_id).and_then(|poll| {
            let shown = self
                .ballots
                .shown(&key)
                .unwrap_or_else(|| poll.own_choices());
            toggled(shown, option_index, poll.choice_limit())
        }) else {
            return;
        };
        if self.ballots.want(key.clone(), ballot.clone()) {
            self.send_ballot(key, ballot, cx);
        }
        self.invalidate_message_cache(chat_jid, cx);
        cx.notify();
    }

    /// Take our whole vote back: a ballot with nothing on it.
    pub(super) fn take_back_vote(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        cx: &mut Context<Self>,
    ) {
        if !self
            .poll_shown(chat_jid, message_id)
            .is_some_and(|poll| !poll.own_choices().is_empty())
        {
            return;
        }
        if !self.can_send() {
            self.notify_user(crate::tr!(VoteNotSent), notices::Tone::Problem, cx);
            return;
        }
        let key = (chat_jid.to_string(), message_id.to_string());
        if self.ballots.want(key.clone(), Vec::new()) {
            self.send_ballot(key, Vec::new(), cx);
        }
        self.invalidate_message_cache(chat_jid, cx);
        cx.notify();
    }

    fn send_ballot(&mut self, key: PollKey, ballot: Vec<u32>, cx: &mut Context<Self>) {
        let Some(client) = self.client.as_ref() else {
            self.ballot_answered(&key, false, cx);
            return;
        };
        let answer = client.vote_poll(&key.0, &key.1, ballot);
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let cast = matches!(answer.await, Ok(Ok(())));
            let _ = entity.update(cx, |app, cx| app.ballot_answered(&key, cast, cx));
        })
        .detach();
    }

    /// A ballot was cast, or it was not and the poll shows the vote before it
    /// again, with a mark on the answer that was tapped. Only the last of
    /// several taps says that it failed.
    fn ballot_answered(&mut self, key: &PollKey, cast: bool, cx: &mut Context<Self>) {
        let Some(answered) = self.ballots.answered(key, cast) else {
            return;
        };
        if let Some(ballot) = answered.cast
            && let Some(poll) = self.poll_of_mut(&key.0, &key.1)
            && poll.own_choices() != ballot
        {
            // The poll's votes say the same in a moment. Until then the vote
            // must not blink out.
            poll.set_own_vote(ballot, velo_core::clock::now_utc());
        }
        if let Some(next) = answered.next {
            self.send_ballot(key.clone(), next, cx);
        }
        if let Some(lost) = answered.lost {
            let answers = self
                .poll_of(&key.0, &key.1)
                .map(|poll| tapped(poll.own_choices(), &lost))
                .unwrap_or_default();
            if !answers.is_empty() {
                self.ballots.failed.insert(key.clone(), answers);
            }
            // The poll says so itself, to somebody who still has it open.
            if self.selected_chat.as_deref() != Some(key.0.as_str()) {
                self.notify_user(crate::tr!(VoteNotSent), notices::Tone::Problem, cx);
            }
        }
        self.invalidate_message_cache(&key.0, cx);
        cx.notify();
    }

    /// The poll as it is drawn: with the ballot tapped here in it, while that
    /// has no answer.
    pub(super) fn poll_shown(
        &self,
        chat_jid: &str,
        message_id: &str,
    ) -> Option<std::borrow::Cow<'_, velo_core::PollContent>> {
        let poll = self.poll_of(chat_jid, message_id)?;
        let key = (chat_jid.to_string(), message_id.to_string());
        Some(match self.ballots.shown(&key) {
            Some(ballot) => {
                let mut poll = poll.clone();
                poll.set_own_vote(ballot.to_vec(), velo_core::clock::now_utc());
                std::borrow::Cow::Owned(poll)
            }
            None => std::borrow::Cow::Borrowed(poll),
        })
    }

    /// What a poll's bubble draws beyond the poll itself: the poll as it will
    /// be with the ballot tapped here, and the faces on each option.
    pub(crate) fn poll_marks(&self, chat_jid: &str, message: &ChatMessage) -> PollMarks {
        let Some(poll) = &message.poll else {
            return PollMarks::default();
        };
        let key = (chat_jid.to_string(), message.id.clone());
        let ballot = self.ballots.shown(&key);
        let sending = ballot
            .map(|ballot| {
                let own = poll.own_choices();
                ballot
                    .iter()
                    .copied()
                    .filter(|option| !own.contains(option))
                    .collect()
            })
            .unwrap_or_default();
        let drawn = ballot.map(|ballot| {
            let mut poll = poll.clone();
            poll.set_own_vote(ballot.to_vec(), velo_core::clock::now_utc());
            poll
        });
        let poll = drawn.as_ref().unwrap_or(poll);
        PollMarks {
            faces: (0..poll.options.len() as u32)
                .map(|option| {
                    poll.voters(option)
                        .take(POLL_FACES)
                        .map(|vote| self.poll_face(vote))
                        .collect()
                })
                .collect(),
            drawn,
            sending,
            failed: self.ballots.failed.get(&key).cloned().unwrap_or_default(),
            more_voters: self.earlier_votes_missing(chat_jid, &message.id),
        }
    }

    /// Whose picture stands for a vote. Ours is found under whichever of the
    /// account's two addresses has one.
    pub(crate) fn poll_face(&self, vote: &velo_core::PollVote) -> PollFace {
        let jid = if vote.from_me {
            let own = self.own_addresses();
            own.iter()
                .find(|jid| self.person_picture(jid).is_some())
                .or(own.first())
                .cloned()
                .unwrap_or_default()
        } else {
            vote.voter.clone()
        };
        let name = if vote.from_me {
            self.account_name.clone()
        } else {
            vote.name
                .clone()
                .or_else(|| self.reaction_sender_label(&jid))
        };
        PollFace {
            letter: name.as_deref().and_then(letter_of),
            picture: self.person_picture(&jid),
            jid: jid.into(),
        }
    }

    /// Whether a message on screen is a poll whose earlier votes nobody has
    /// asked about in this connection.
    pub(crate) fn poll_unasked(&self, chat_jid: &str, message: &ChatMessage) -> bool {
        message.poll.is_some()
            && crate::labs::tries(crate::labs::Trial::EarlierVotes)
            && self.client.is_some()
            && !self
                .earlier_votes
                .polls
                .contains_key(&(chat_jid.to_string(), message.id.clone()))
    }

    /// Have a poll's earlier votes fetched, if any are missing. What arrives
    /// comes the way every vote does.
    pub(crate) fn ask_earlier_votes(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        cx: &mut Context<Self>,
    ) {
        if self.client.is_none() || is_local_id(message_id) {
            return;
        }
        self.earlier_votes
            .want((chat_jid.to_string(), message_id.to_string()));
        self.ask_next_poll(cx);
    }

    /// [`Self::ask_earlier_votes`] for a poll whose votes are being opened,
    /// which asks again where the phone did not answer before.
    pub(super) fn ask_earlier_votes_again(
        &mut self,
        chat_jid: &str,
        message_id: &str,
        cx: &mut Context<Self>,
    ) {
        if self.client.is_none() || !crate::labs::tries(crate::labs::Trial::EarlierVotes) {
            return;
        }
        self.earlier_votes
            .want_again((chat_jid.to_string(), message_id.to_string()));
        self.ask_next_poll(cx);
    }

    fn ask_next_poll(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let Some(key) = self.earlier_votes.next() else {
            return;
        };
        let answer = client.complete_poll_votes(&key.0, &key.1);
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let complete = matches!(answer.await, Ok(Ok(())));
            let _ = entity.update(cx, |app, cx| {
                app.earlier_votes.answered(&key, complete);
                app.ask_next_poll(cx);
                // The poll itself says whether votes may be missing.
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether this poll may have votes nobody here has seen.
    pub(super) fn earlier_votes_missing(&self, chat_jid: &str, message_id: &str) -> bool {
        self.earlier_votes
            .polls
            .get(&(chat_jid.to_string(), message_id.to_string()))
            == Some(&Earlier::Missing)
    }

    /// Whether the phone is still to say which votes there were. Who has not
    /// voted is not known before that.
    pub(super) fn earlier_votes_awaited(&self, chat_jid: &str, message_id: &str) -> bool {
        matches!(
            self.earlier_votes
                .polls
                .get(&(chat_jid.to_string(), message_id.to_string())),
            Some(Earlier::Waiting | Earlier::Asking)
        )
    }

    /// Stand in for a vote that is on its way, and for one that was lost.
    #[cfg(test)]
    pub(super) fn review_ballots(&mut self, chat_jid: &str, sending: &str, failed: &str) {
        let key = |id: &str| (chat_jid.to_string(), id.to_string());
        self.ballots.want(key(sending), vec![0]);
        self.ballots.failed.insert(key(failed), vec![0]);
    }

    /// Stand in for a phone that did not answer.
    #[cfg(test)]
    pub(super) fn earlier_votes_unanswered(&mut self, chat_jid: &str, message_id: &str) {
        self.earlier_votes.polls.insert(
            (chat_jid.to_string(), message_id.to_string()),
            Earlier::Missing,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: &str) -> PollKey {
        ("1@g.us".into(), id.into())
    }

    #[test]
    fn one_choice_moves_and_comes_off() {
        assert_eq!(toggled(&[], 1, 1), Some(vec![1]));
        assert_eq!(toggled(&[1], 2, 1), Some(vec![2]));
        assert_eq!(toggled(&[1], 1, 1), Some(vec![]));
    }

    #[test]
    fn several_choices_add_up_to_the_limit() {
        assert_eq!(toggled(&[2], 0, 3), Some(vec![0, 2]));
        assert_eq!(toggled(&[0, 2], 1, 2), None);
        assert_eq!(toggled(&[0, 2], 0, 2), Some(vec![2]));
    }

    /// Quick taps show at once and leave one after the other: the first alone,
    /// then all the others as one ballot.
    #[test]
    fn taps_while_a_ballot_is_out_leave_together_after_it() {
        let mut ballots = Ballots::default();
        assert!(ballots.want(key("m"), vec![0]));
        assert!(!ballots.want(key("m"), vec![0, 1]));
        assert!(!ballots.want(key("m"), vec![0, 1, 2]));
        // Off again while the ballot that put it on is still out.
        assert!(!ballots.want(key("m"), vec![1, 2]));
        assert_eq!(ballots.shown(&key("m")), Some(&[1, 2][..]));

        let first = ballots.answered(&key("m"), true).unwrap();
        assert_eq!(first.cast, Some(vec![0]));
        assert_eq!(first.next, Some(vec![1, 2]));
        assert_eq!(ballots.shown(&key("m")), Some(&[1, 2][..]));

        let last = ballots.answered(&key("m"), true).unwrap();
        assert_eq!(last.cast, Some(vec![1, 2]));
        assert_eq!(last.next, None);
        assert_eq!(ballots.shown(&key("m")), None);
        assert_eq!(ballots.answered(&key("m"), true), None);
    }

    #[test]
    fn a_failed_ballot_is_let_go_of_unless_a_newer_one_waits() {
        let mut ballots = Ballots::default();
        ballots.want(key("m"), vec![0]);
        ballots.want(key("m"), vec![1]);
        let first = ballots.answered(&key("m"), false).unwrap();
        assert_eq!((first.cast, first.next), (None, Some(vec![1])));
        let last = ballots.answered(&key("m"), false).unwrap();
        assert_eq!((last.cast, last.next), (None, None));
        assert_eq!((first.lost, last.lost), (None, Some(vec![1])));
        assert_eq!(ballots.shown(&key("m")), None);
    }

    #[test]
    fn a_lost_tap_is_told_by_what_it_would_have_changed() {
        assert_eq!(tapped(&[], &[1]), [1]);
        assert_eq!(tapped(&[0], &[1]), [1], "a moved vote is about where to");
        assert_eq!(tapped(&[0, 2], &[2]), [0]);
        assert!(tapped(&[1], &[1]).is_empty());
    }

    #[test]
    fn earlier_votes_are_asked_for_one_poll_at_a_time_and_once() {
        let mut earlier = EarlierVotes::default();
        earlier.want(key("old"));
        earlier.want(key("new"));
        assert_eq!(earlier.next(), Some(key("new")));
        assert_eq!(earlier.next(), None, "one at a time");
        earlier.answered(&key("new"), true);
        assert_eq!(earlier.next(), Some(key("old")));
        earlier.answered(&key("old"), false);
        assert_eq!(earlier.polls[&key("old")], Earlier::Missing);
        earlier.want(key("old"));
        assert_eq!(earlier.next(), None, "once per connection");
    }

    #[test]
    fn opening_the_votes_asks_again_only_where_there_was_no_answer() {
        let mut earlier = EarlierVotes::default();
        earlier.want_again(key("m"));
        earlier.want_again(key("m"));
        assert_eq!(earlier.next(), Some(key("m")));
        earlier.want_again(key("m"));
        earlier.answered(&key("m"), false);
        assert_eq!(earlier.next(), None, "one question while it was out");

        earlier.want_again(key("m"));
        assert_eq!(earlier.next(), Some(key("m")), "no answer, so again");
        earlier.answered(&key("m"), true);
        earlier.want_again(key("m"));
        assert_eq!(earlier.next(), None, "every vote is here");
    }

    #[test]
    fn a_new_connection_asks_again_and_ignores_the_old_answer() {
        let mut earlier = EarlierVotes::default();
        earlier.want(key("m"));
        earlier.next();
        earlier.new_connection();
        earlier.want(key("m"));
        assert_eq!(earlier.next(), None, "the old question is still out");
        earlier.answered(&key("m"), false);
        assert_eq!(earlier.polls[&key("m")], Earlier::Waiting);
        assert_eq!(earlier.next(), Some(key("m")));
    }

    fn app_with_poll(cx: &mut gpui::TestAppContext) -> Entity<WhatsAppApp> {
        let app = cx.new(WhatsAppApp::new);
        app.update(cx, |app, _| {
            let mut chat = Chat::new("1@g.us".into());
            chat.is_group = true;
            let mut message = ChatMessage::new_incoming("m".into(), "a@lid".into(), String::new());
            message.poll = Some(velo_core::PollContent {
                question: "Where?".into(),
                options: vec!["Beach".into(), "Forest".into()],
                selectable_count: 0,
                votes: Vec::new(),
            });
            chat.messages.push(message);
            app.chats.push(Arc::new(chat));
        });
        app
    }

    /// A ballot is drawn while it is out, stays when it is cast although the
    /// poll's votes have not come back yet, and goes when it failed.
    #[gpui::test]
    fn the_poll_shows_the_ballot_and_takes_a_failed_one_back(cx: &mut gpui::TestAppContext) {
        let app = app_with_poll(cx);
        app.update(cx, |app, cx| {
            let drawn = |app: &WhatsAppApp| {
                let chat = app.find_chat("1@g.us").unwrap();
                let marks = app.poll_marks("1@g.us", &chat.messages[0]);
                (
                    marks.drawn.map(|poll| poll.own_choices().to_vec()),
                    marks.faces[1].len(),
                )
            };
            app.ballots.want(key("m"), vec![1]);
            assert_eq!(drawn(app), (Some(vec![1]), 1));
            app.ballot_answered(&key("m"), true, cx);
            assert_eq!(drawn(app), (None, 1));
            assert_eq!(app.poll_of("1@g.us", "m").unwrap().own_choices(), [1]);

            app.ballots.want(key("m"), vec![]);
            assert_eq!(drawn(app), (Some(vec![]), 0));
            app.ballot_answered(&key("m"), false, cx);
            assert_eq!(drawn(app), (None, 1), "the vote before it stands");

            let marks = |app: &WhatsAppApp| {
                let chat = app.find_chat("1@g.us").unwrap();
                let marks = app.poll_marks("1@g.us", &chat.messages[0]);
                (marks.sending, marks.failed)
            };
            assert_eq!(marks(app), (vec![], vec![1]), "taking it off was lost");
            app.ballots.want(key("m"), vec![0, 1]);
            assert_eq!(marks(app), (vec![0], vec![]), "a new tap clears it");
            app.ballot_answered(&key("m"), false, cx);
            assert_eq!(marks(app), (vec![], vec![0]));
        });
    }

    /// The whole vote comes off at once, however many answers it had.
    #[gpui::test]
    fn a_vote_taken_back_is_an_empty_ballot(cx: &mut gpui::TestAppContext) {
        let app = app_with_poll(cx);
        app.update(cx, |app, cx| {
            app.app_state = AppState::Connected;
            app.take_back_vote("1@g.us", "m", cx);
            assert!(app.ballots.failed.is_empty(), "no vote, nothing to take");
            app.poll_of_mut("1@g.us", "m")
                .unwrap()
                .set_own_vote(vec![0, 1], velo_core::clock::now_utc());
            app.take_back_vote("1@g.us", "m", cx);
            // There is no session to take it, and the vote stands.
            assert_eq!(app.ballots.failed[&key("m")], [0, 1]);
            assert_eq!(app.poll_of("1@g.us", "m").unwrap().own_choices(), [0, 1]);

            app.ballots.want(key("m"), vec![0]);
            app.take_back_vote("1@g.us", "m", cx);
            assert_eq!(app.ballots.shown(&key("m")), Some(&[][..]));
            assert_eq!(app.ballots.out[&key("m")].sent, [0], "one at a time");
        });
    }

    /// Drawn in a window: the answers stand under each other in one width, and
    /// a tap that cannot leave is said on the poll itself.
    #[gpui::test]
    fn a_lost_tap_is_shown_on_the_poll(cx: &mut gpui::TestAppContext) {
        let (mut visual, app) = body::tests::connected_app_fixture(cx);
        let draw = |visual: &mut gpui::VisualTestContext| {
            visual.run_until_parked();
            visual.update(|window, cx| window.draw(cx).clear(cx));
        };
        visual.update(|_, cx| {
            app.update(cx, |app, cx| {
                let mut message =
                    ChatMessage::new_incoming("m".into(), "a@lid".into(), String::new());
                message.poll = Some(velo_core::PollContent {
                    question: "Where?".into(),
                    options: vec!["Beach".into(), "A much longer answer than that".into()],
                    selectable_count: 1,
                    votes: Vec::new(),
                });
                app.find_chat_mut("peer@example.invalid")
                    .unwrap()
                    .messages
                    .push(message);
                app.invalidate_message_cache("peer@example.invalid", cx);
                cx.notify();
            });
        });
        draw(&mut visual);
        let first = visual.debug_bounds("poll-vote-m-0").unwrap();
        let second = visual.debug_bounds("poll-vote-m-1").unwrap();
        assert_eq!(first.left(), second.left());
        assert_eq!(first.size.width, second.size.width);
        assert!(first.bottom() < second.top());
        assert!(visual.debug_bounds("poll-view-votes-m").is_none());
        assert!(visual.debug_bounds("poll-not-sent-m").is_none());

        // There is no session behind this window, so the vote is lost at once.
        visual.simulate_click(first.center(), gpui::Modifiers::none());
        draw(&mut visual);
        assert!(visual.debug_bounds("poll-not-sent-m").is_some());
        app.read_with(&visual, |app, _| {
            assert!(
                app.poll_of("peer@example.invalid", "m")
                    .unwrap()
                    .votes
                    .is_empty()
            );
        });
    }

    #[gpui::test]
    fn our_own_vote_has_our_own_picture(cx: &mut gpui::TestAppContext) {
        let app = app_with_poll(cx);
        app.update(cx, |app, cx| {
            app.account_lid = Some("111000099990000:5@lid".into());
            app.account_jid = Some("15550000009:5@s.whatsapp.net".into());
            let vote = velo_core::PollVote {
                voter: String::new(),
                name: None,
                from_me: true,
                options: vec![0],
                at: None,
            };
            assert_eq!(app.poll_face(&vote).picture, None);
            app.avatar_ready("15550000009@s.whatsapp.net", "a-own".into(), cx);
            assert_eq!(app.poll_face(&vote).picture.as_deref(), Some("a-own"));
        });
    }
}
