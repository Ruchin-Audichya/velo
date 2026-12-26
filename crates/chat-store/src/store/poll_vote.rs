//! Ballots cast in a stored poll: one row per person, the newest one wins.
//!
//! A vote names its options by hash and is encrypted to the poll's own secret,
//! under the addresses of whoever asked and whoever answers. Both can be a
//! phone number or a privacy ID and the envelope does not say which was used,
//! so every address known for each is tried. The cipher authenticates, so a
//! wrong pair fails rather than reading as another vote.
//!
//! A vote taken back is an empty ballot, and stays stored as one: without it
//! an older copy of the vote would count again.

use diesel::{
    prelude::*,
    sql_types::{BigInt, Binary, Bool, Integer, Text},
};
use wacore::poll::{PollVoteCiphertext, decrypt_poll_vote_with_secret};
use waproto::whatsapp as wa;

use super::message_identity::{own_participant_jids, stored_sender};
use crate::schema;

/// Bytes of one option's hash (SHA-256).
pub(crate) const OPTION_HASH_LEN: usize = 32;

/// A vote as the envelope carries it.
pub(super) struct SealedVote<'a> {
    pub(super) poll_id: &'a str,
    pub(super) payload: &'a [u8],
    pub(super) iv: &'a [u8],
}

/// Open a vote and store it. `false` when nothing changed, which includes a
/// vote for a poll this device does not hold or cannot read.
pub(super) fn apply_sealed(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    vote: SealedVote<'_>,
    voter: &str,
    own_vote: bool,
    voted_ms: i64,
) -> QueryResult<bool> {
    use schema::messages::dsl;
    // Ids are chosen by the sender, so more than one message can carry this
    // one. Only the poll the vote was made for opens it.
    let polls: Vec<(bool, String, Option<Vec<u8>>, i32)> = dsl::messages
        .filter(
            dsl::device_id
                .eq(device)
                .and(dsl::chat_jid.eq(chat))
                .and(dsl::msg_id.eq(vote.poll_id))
                .and(dsl::kind.eq("poll")),
        )
        .select((dsl::from_me, dsl::sender_jid, dsl::proto, dsl::proto_codec))
        .load(conn)?;
    if polls.is_empty() {
        return Ok(false);
    }
    let own = own_participant_jids(conn, device)?;
    let voters = if own_vote {
        own.clone()
    } else {
        crate::lid::chat_key_candidates(conn, device, &stored_sender(voter, false))?
    };
    for (own_poll, creator, proto, codec) in polls {
        let creators = if own_poll {
            own.clone()
        } else {
            crate::lid::chat_key_candidates(conn, device, &creator)?
        };
        let stored = proto
            .and_then(|bytes| crate::storage_proto::decode_storage_proto(&bytes, codec).ok())
            .and_then(|message| secret_of(&message));
        let secret = match stored {
            Some(secret) => Some(secret),
            None => indexed_secret(conn, device, chat, &creators, vote.poll_id)?,
        };
        let Some(secret) = secret else {
            continue;
        };
        let opened = creators.iter().find_map(|creator| {
            voters.iter().find_map(|voter| {
                decrypt_poll_vote_with_secret(
                    PollVoteCiphertext {
                        enc_payload: vote.payload,
                        enc_iv: vote.iv,
                    },
                    &secret,
                    vote.poll_id,
                    creator,
                    voter,
                )
                .ok()
            })
        });
        if let Some(selected) = opened {
            return record(
                conn,
                device,
                chat,
                vote.poll_id,
                voter,
                own_vote,
                &selected,
                voted_ms,
            );
        }
    }
    log::debug!("a poll vote could not be opened with what is stored for its poll");
    Ok(false)
}

/// Store a ballot whose options are already known, unless a newer one is held.
#[allow(clippy::too_many_arguments)]
pub(super) fn record(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    poll_id: &str,
    voter: &str,
    own_vote: bool,
    selected: &[Vec<u8>],
    voted_ms: i64,
) -> QueryResult<bool> {
    let mut voter = stored_sender(voter, own_vote);
    if own_participant_jids(conn, device)?.contains(&voter) {
        voter.clear();
    }
    let selected: Vec<u8> = selected
        .iter()
        .filter(|hash| hash.len() == OPTION_HASH_LEN)
        .flatten()
        .copied()
        .collect();
    let changed = diesel::sql_query(
        "INSERT INTO poll_votes (device_id, chat_jid, msg_id, voter_jid, selected, voted_ms)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(device_id, chat_jid, msg_id, voter_jid) DO UPDATE SET
           selected = excluded.selected, voted_ms = excluded.voted_ms
         WHERE excluded.voted_ms > poll_votes.voted_ms
           OR (excluded.voted_ms = poll_votes.voted_ms AND excluded.selected != poll_votes.selected)",
    )
    .bind::<Integer, _>(device)
    .bind::<Text, _>(chat)
    .bind::<Text, _>(poll_id)
    .bind::<Text, _>(voter)
    .bind::<Binary, _>(selected)
    .bind::<BigInt, _>(voted_ms)
    .execute(conn)?;
    Ok(changed != 0)
}

/// Move the ballots along when a direct chat is rekeyed.
pub(crate) fn merge_direct_chat(
    conn: &mut SqliteConnection,
    device: i32,
    source: &str,
    destination: &str,
) -> QueryResult<()> {
    diesel::sql_query(
        "INSERT INTO poll_votes (device_id, chat_jid, msg_id, voter_jid, selected, voted_ms)
         SELECT device_id, ?3, msg_id, CASE voter_jid WHEN '' THEN '' ELSE ?3 END, selected, voted_ms
         FROM poll_votes WHERE device_id = ?1 AND chat_jid = ?2
         ON CONFLICT(device_id, chat_jid, msg_id, voter_jid) DO UPDATE SET
           selected = excluded.selected, voted_ms = excluded.voted_ms
         WHERE excluded.voted_ms > poll_votes.voted_ms",
    )
    .bind::<Integer, _>(device)
    .bind::<Text, _>(source)
    .bind::<Text, _>(destination)
    .execute(conn)?;
    diesel::sql_query("DELETE FROM poll_votes WHERE device_id = ? AND chat_jid = ?")
        .bind::<Integer, _>(device)
        .bind::<Text, _>(source)
        .execute(conn)?;
    Ok(())
}

/// The secret a stored poll kept in its own envelope.
fn secret_of(message: &wa::Message) -> Option<Vec<u8>> {
    [message, crate::normalized_message(message)]
        .into_iter()
        .find_map(|message| {
            message
                .message_context_info
                .as_option()
                .and_then(|context| context.message_secret.clone())
        })
}

/// The secret the library indexed when the poll arrived, for a poll stored
/// before its envelope was kept. See [`crate::ChatStore::poll_secret`].
fn indexed_secret(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    creators: &[String],
    poll_id: &str,
) -> QueryResult<Option<Vec<u8>>> {
    #[derive(QueryableByName)]
    struct SecretRow {
        #[diesel(sql_type = Binary)]
        secret: Vec<u8>,
    }
    let direct = !chat.ends_with("@g.us");
    for key in crate::lid::chat_key_candidates(conn, device, chat)? {
        for creator in creators {
            let row: Option<SecretRow> = diesel::sql_query(
                "SELECT secret FROM msg_secrets WHERE device_id = ? AND chat = ? \
                 AND (sender = ? OR ?) AND msg_id = ? LIMIT 1",
            )
            .bind::<Integer, _>(device)
            .bind::<Text, _>(&key)
            .bind::<Text, _>(creator)
            .bind::<Bool, _>(direct)
            .bind::<Text, _>(poll_id)
            .get_result(conn)
            .optional()?;
            if let Some(row) = row {
                return Ok(Some(row.secret));
            }
        }
    }
    Ok(None)
}
