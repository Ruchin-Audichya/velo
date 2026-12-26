//! Who voted for what: the stored ballots of a poll as the votes a front end
//! draws.
//!
//! The store keeps one ballot per address and names options by hash. Here the
//! two addresses of one person become one voter, the hashes become option
//! indexes, and the voters get their names.

use std::collections::HashMap;
use std::sync::Arc;

use log::warn;
use velo_chat_store::{ChatStore, PollVoteEntry};
use velo_core::{ChatMessage, PollVote, UiEvent};
use whatsapp_rust::client::Client;
use whatsapp_rust::wacore::poll::compute_option_hash;
use whatsapp_rust::wacore_binary::jid::{Jid, observe_str};
use whatsapp_rust::waproto::whatsapp as wa;

use super::WhatsAppClient;
use super::convert::poll_creation_of;
use super::history::own_jids;
use super::ui_queue::Sender as UiEventSender;
use crate::names::NameBook;

/// One stored ballot under the identity it counts for.
struct Ballot {
    /// The canonical address; empty for this account.
    voter: String,
    entry: PollVoteEntry,
}

/// The current vote of each person, newest first.
///
/// Of two ballots by one person the newer stands, also when it is an empty
/// one: that is a vote taken back, and it leaves nothing to draw. A hash that
/// names no option is skipped rather than guessed at.
fn tally(options: &[String], ballots: Vec<Ballot>) -> Vec<PollVote> {
    let mut newest: HashMap<String, PollVoteEntry> = HashMap::new();
    for Ballot { voter, entry } in ballots {
        match newest.entry(voter) {
            std::collections::hash_map::Entry::Occupied(mut held) => {
                if held.get().timestamp <= entry.timestamp {
                    held.insert(entry);
                }
            }
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(entry);
            }
        }
    }
    let hashes: Vec<[u8; 32]> = options
        .iter()
        .map(|option| compute_option_hash(option))
        .collect();
    let mut votes: Vec<PollVote> = newest
        .into_iter()
        .filter_map(|(voter, entry)| {
            let mut chosen: Vec<u32> = entry
                .selected
                .iter()
                .filter_map(|hash| hashes.iter().position(|option| option == hash))
                .map(|index| index as u32)
                .collect();
            chosen.sort_unstable();
            chosen.dedup();
            (!chosen.is_empty()).then_some(PollVote {
                from_me: voter.is_empty(),
                voter,
                name: None,
                options: chosen,
                at: Some(entry.timestamp),
            })
        })
        .collect();
    // By voter too, so that two votes in the same instant keep their order
    // from one read to the next.
    votes.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.voter.cmp(&b.voter)));
    votes
}

/// The votes a poll's stored ballots add up to, with names.
async fn votes_of(
    client: &Arc<Client>,
    names: &NameBook,
    mine: &[String],
    options: &[String],
    entries: Vec<PollVoteEntry>,
) -> Vec<PollVote> {
    let mut ballots = Vec::with_capacity(entries.len());
    for entry in entries {
        let voter = if entry.voter_jid == Jid::default() {
            String::new()
        } else {
            let who = names.identity(client, &entry.voter_jid).await;
            if mine.contains(&who.canonical_jid)
                || mine.contains(&entry.voter_jid.to_non_ad_string())
            {
                String::new()
            } else {
                who.canonical_jid.clone()
            }
        };
        ballots.push(Ballot { voter, entry });
    }
    let mut votes = tally(options, ballots);
    for vote in votes.iter_mut().filter(|vote| !vote.from_me) {
        if let Ok(jid) = vote.voter.parse::<Jid>() {
            vote.name = names.labelled(client, &jid, None).await;
        }
    }
    votes
}

/// The poll a message votes in, if it is a vote.
pub(super) fn voted_poll(message: &wa::Message) -> Option<String> {
    velo_chat_store::normalized_message(message)
        .poll_update_message
        .as_option()?
        .poll_creation_message_key
        .as_option()?
        .id
        .clone()
}

/// The votes in one stored poll, or `None` when it is not one this client
/// draws.
async fn stored_votes(
    chat_store: &ChatStore,
    client: &Arc<Client>,
    names: &NameBook,
    chat: &Jid,
    poll_id: &str,
) -> Result<Option<Vec<PollVote>>, String> {
    let stored = chat_store
        .message(chat, poll_id)
        .await
        .map_err(|e| format!("database query failed: {e}"))?;
    let Some(options) = stored
        .as_ref()
        .and_then(|row| row.message.as_deref())
        .and_then(option_names)
    else {
        return Ok(None);
    };
    votes_in(chat_store, client, names, chat, poll_id, &options)
        .await
        .map(Some)
}

/// The votes stored for a poll whose options are at hand.
pub(super) async fn votes_in(
    chat_store: &ChatStore,
    client: &Arc<Client>,
    names: &NameBook,
    chat: &Jid,
    poll_id: &str,
    options: &[String],
) -> Result<Vec<PollVote>, String> {
    let entries = chat_store
        .poll_votes_for(chat, vec![poll_id.to_owned()])
        .await
        .map_err(|e| format!("database query failed: {e}"))?
        .remove(poll_id)
        .unwrap_or_default();
    Ok(votes_of(client, names, &own_jids(client), options, entries).await)
}

/// The options of a poll creation, in raw order.
fn option_names(message: &wa::Message) -> Option<Vec<String>> {
    Some(
        poll_creation_of(message)?
            .options
            .iter()
            .map(|option| option.option_name.clone().unwrap_or_default())
            .collect(),
    )
}

/// Tell the front ends where a poll stands now.
///
/// A store invalidation reloads the newest page of a chat only, and a poll
/// people still answer is often further up than that.
pub(super) async fn publish_votes(
    chat_store: &ChatStore,
    client: &Arc<Client>,
    names: &NameBook,
    ui: &UiEventSender,
    chat: &Jid,
    poll_id: String,
) {
    match stored_votes(chat_store, client, names, chat, &poll_id).await {
        Ok(Some(votes)) => {
            let Some(chat_jid) = names.chat_key(client, chat).await else {
                return;
            };
            let _ = ui.send(UiEvent::PollVotesChanged {
                chat_jid,
                message_id: poll_id,
                votes,
            });
        }
        Ok(None) => {}
        Err(error) => warn!(
            "could not read the votes of a poll in {}: {error}",
            observe_str(&chat.to_string())
        ),
    }
}

impl WhatsAppClient {
    /// Fold the stored votes into a page's polls. A page without one costs
    /// nothing. Best-effort, like the reactions beside it.
    pub(super) async fn hydrate_poll_votes(
        chat_store: &Arc<ChatStore>,
        client: &Arc<Client>,
        names: &NameBook,
        chat_jid: &Jid,
        msgs: &mut [ChatMessage],
    ) {
        let ids: Vec<String> = msgs
            .iter()
            .filter(|msg| msg.poll.is_some())
            .map(|msg| msg.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let mut by_poll = match chat_store.poll_votes_for(chat_jid, ids).await {
            Ok(found) => found,
            Err(e) => {
                warn!(
                    "failed to hydrate poll votes for {}: {e}",
                    observe_str(&chat_jid.to_string())
                );
                return;
            }
        };
        let mine = own_jids(client);
        for msg in msgs.iter_mut() {
            if let Some(poll) = &mut msg.poll
                && let Some(entries) = by_poll.remove(&msg.id)
            {
                poll.votes = votes_of(client, names, &mine, &poll.options, entries).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIRA: &str = "111000011112222@lid";

    fn options() -> Vec<String> {
        ["Centro", "Praia", "Serra"].map(str::to_owned).to_vec()
    }

    fn ballot(voter: &str, chosen: &[&str], secs: i64) -> Ballot {
        Ballot {
            voter: voter.to_owned(),
            entry: PollVoteEntry {
                voter_jid: Jid::default(),
                selected: chosen
                    .iter()
                    .map(|name| compute_option_hash(name))
                    .collect(),
                timestamp: chrono::DateTime::from_timestamp(secs, 0).unwrap(),
            },
        }
    }

    #[test]
    fn every_choice_is_counted_for_its_option_newest_voter_first() {
        let votes = tally(
            &options(),
            vec![
                ballot(MIRA, &["Praia"], 10),
                ballot("", &["Serra", "Centro"], 20),
            ],
        );
        assert_eq!(votes.len(), 2);
        assert!(votes[0].from_me);
        assert_eq!(votes[0].options, [0, 2]);
        assert!(!votes[1].from_me);
        assert_eq!(votes[1].voter, MIRA);
        assert_eq!(votes[1].options, [1]);
    }

    /// A phone number and a privacy ID reach here under one address, and an
    /// account's own devices under none.
    #[test]
    fn one_person_counts_once_with_their_newest_vote() {
        let votes = tally(
            &options(),
            vec![ballot(MIRA, &["Praia"], 30), ballot(MIRA, &["Centro"], 10)],
        );
        assert_eq!(votes.len(), 1);
        assert_eq!(votes[0].options, [1]);
    }

    #[test]
    fn a_vote_taken_back_under_either_address_is_gone() {
        let votes = tally(
            &options(),
            vec![ballot(MIRA, &["Praia"], 10), ballot(MIRA, &[], 20)],
        );
        assert!(votes.is_empty());
    }

    #[test]
    fn a_choice_that_names_no_option_is_left_out() {
        let votes = tally(&options(), vec![ballot(MIRA, &["Lua", "Serra"], 10)]);
        assert_eq!(votes[0].options, [2]);
        assert!(tally(&options(), vec![ballot(MIRA, &["Lua"], 10)]).is_empty());
    }
}
