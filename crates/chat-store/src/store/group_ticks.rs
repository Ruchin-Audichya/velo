//! The ticks of our own messages in a group.
//!
//! A receipt there is one member's, and WhatsApp's ticks speak for all of
//! them: two once everybody has the message, blue once everybody has read it.
//! So a receipt is only filed, and this settles the ticks from the filed ones
//! at the end of the writer batch, which makes a burst one count per message.
//!
//! Everybody is who was in the group when the message was sent: the library's
//! saved member list, with the joins and leaves the timeline recorded since
//! taken back. Without a list nothing moves; the session asks for one and
//! [`ChatStore::group_members_known`](crate::ChatStore::group_members_known)
//! settles what waited.

use std::collections::{BTreeSet, HashMap};

use diesel::prelude::*;
use velo_core::{GroupMembership, MembershipAction};
use wacore::client::context::GroupRoutingInfo;
use wacore_binary::{Jid, JidExt as _};
use waproto::whatsapp as wa;
use waproto::whatsapp::web_message_info::Status;

use super::message_rows::message_row;
use super::receipt::{advance_status, record_receipt};
use super::writer::ChangeSet;
use crate::schema::{
    group_metadata, group_tick_repairs as repairs, message_receipts as receipts, messages,
};

/// How many waiting messages a new member list settles, newest first.
const WAITING_MAX: i64 = 200;

pub(super) fn is_group(chat: &str) -> bool {
    chat.parse::<Jid>().is_ok_and(|jid| jid.is_group())
}

/// One of our messages whose ticks may move.
#[derive(QueryableByName)]
struct Sent {
    #[diesel(sql_type = diesel::sql_types::Text)]
    msg_id: String,
    #[diesel(sql_type = diesel::sql_types::BigInt)]
    timestamp_ms: i64,
    #[diesel(sql_type = diesel::sql_types::Integer)]
    status: i32,
}

/// Everybody a group has or had since the oldest message being settled.
struct Members {
    /// The person behind each address. One person can have several.
    people: HashMap<String, usize>,
    /// Whether each person is in the group now.
    now: Vec<bool>,
    /// Joins and leaves, newest first.
    moves: Vec<(i64, MembershipAction, Vec<usize>)>,
    /// This account, which sends itself no receipts.
    own: Vec<usize>,
}

impl Members {
    fn load(
        conn: &mut SqliteConnection,
        device: i32,
        chat: &str,
        info: &GroupRoutingInfo,
        since_ms: i64,
    ) -> QueryResult<Self> {
        let mut members = Self {
            people: HashMap::with_capacity(info.participants.len() * 2),
            now: Vec::with_capacity(info.participants.len()),
            moves: Vec::new(),
            own: Vec::new(),
        };
        for participant in &info.participants {
            let mut addresses = vec![participant.to_non_ad_string()];
            if participant.is_lid() {
                addresses.extend(
                    info.phone_jid_for_lid_user(&participant.user)
                        .map(Jid::to_non_ad_string),
                );
            }
            let person = members.known(&addresses);
            let person = members.keep(person, addresses);
            members.now[person] = true;
        }

        let notices: Vec<(i64, Option<String>)> = messages::table
            .filter(messages::device_id.eq(device))
            .filter(messages::chat_jid.eq(chat))
            .filter(messages::timestamp_ms.ge(since_ms))
            .filter(messages::group_membership.is_not_null())
            .order((messages::timestamp_ms.desc(), messages::id.desc()))
            .select((messages::timestamp_ms, messages::group_membership))
            .load(conn)?;
        for (at_ms, notice) in notices {
            let Some(notice) =
                notice.and_then(|json| serde_json::from_str::<GroupMembership>(&json).ok())
            else {
                continue;
            };
            if !matches!(
                notice.action,
                MembershipAction::Add | MembershipAction::Remove
            ) {
                continue;
            }
            let mut moved = Vec::with_capacity(notice.participants.len());
            for participant in notice.participants {
                let addresses: Vec<String> = [
                    Some(participant.jid),
                    participant.phone_jid,
                    participant.lid,
                ]
                .into_iter()
                .flatten()
                .filter_map(|jid| jid.parse::<Jid>().ok())
                .map(|jid| jid.to_non_ad_string())
                .collect();
                let person = members.find(conn, device, &addresses)?;
                moved.push(members.keep(person, addresses));
            }
            members.moves.push((at_ms, notice.action, moved));
        }

        for own in super::message_identity::own_participant_jids(conn, device)? {
            if let Some(person) = members.find(conn, device, &[own])? {
                members.own.push(person);
            }
        }
        Ok(members)
    }

    fn known(&self, addresses: &[String]) -> Option<usize> {
        addresses
            .iter()
            .find_map(|address| self.people.get(address).copied())
    }

    /// The person behind any of `addresses`, also by the PN/LID pairs learned
    /// outside the member list. Those are asked for only on a miss.
    fn find(
        &self,
        conn: &mut SqliteConnection,
        device: i32,
        addresses: &[String],
    ) -> QueryResult<Option<usize>> {
        if let Some(person) = self.known(addresses) {
            return Ok(Some(person));
        }
        for address in addresses {
            let aliases = crate::lid::chat_key_candidates(conn, device, address)?;
            if let Some(person) = self.known(&aliases) {
                return Ok(Some(person));
            }
        }
        Ok(None)
    }

    /// File `addresses` under `person`, or under somebody new.
    fn keep(&mut self, person: Option<usize>, addresses: Vec<String>) -> usize {
        let person = person.unwrap_or(self.now.len());
        if person == self.now.len() {
            self.now.push(false);
        }
        for address in addresses {
            self.people.entry(address).or_insert(person);
        }
        person
    }

    /// Who a message sent at `sent_ms` went to.
    fn at(&self, sent_ms: i64) -> Vec<bool> {
        let mut present = self.now.clone();
        for (at_ms, action, people) in &self.moves {
            // Times are whole seconds. A move in the message's own second can
            // be on either side of it, and is read as the side that asks for
            // one more receipt rather than one fewer.
            let later = match action {
                MembershipAction::Add => *at_ms > sent_ms,
                MembershipAction::Remove => *at_ms >= sent_ms,
                MembershipAction::Promote | MembershipAction::Demote => false,
            };
            if later {
                for &person in people {
                    present[person] = *action == MembershipAction::Remove;
                }
            }
        }
        for &person in &self.own {
            present[person] = false;
        }
        present
    }

    /// The state everybody reached with a message and the furthest anybody
    /// did, both 0 for none.
    fn reached(
        &self,
        conn: &mut SqliteConnection,
        device: i32,
        chat: &str,
        sent: &Sent,
    ) -> QueryResult<(i32, i32)> {
        let filed: Vec<(String, i32)> = receipts::table
            .filter(receipts::device_id.eq(device))
            .filter(receipts::chat_jid.eq(chat))
            .filter(receipts::msg_id.eq(&sent.msg_id))
            .select((receipts::user_jid, receipts::receipt_type))
            .load(conn)?;
        let mut furthest = vec![0; self.now.len()];
        let mut anybody = 0;
        for (user, state) in filed {
            let person = self.find(conn, device, &[user])?;
            if person.is_some_and(|person| self.own.contains(&person)) {
                continue;
            }
            anybody = anybody.max(state);
            if let Some(person) = person {
                // Read says delivered too, and played says read.
                furthest[person] = furthest[person].max(state);
            }
        }
        let everybody = self
            .at(sent.timestamp_ms)
            .into_iter()
            .zip(furthest)
            .filter_map(|(present, state)| present.then_some(state))
            .min()
            .unwrap_or(0);
        Ok((everybody, anybody))
    }
}

/// Settle the ticks of `named` messages, or of everything in the group that
/// still waits for somebody.
///
/// Ticks only go forward, with one exception: the first time a group listed in
/// `group_tick_repairs` is settled, a status its receipts account for but do
/// not carry for everybody is taken back. One that is further than any receipt
/// came from the phone's history, and stays.
pub(super) fn settle(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    named: Option<&BTreeSet<String>>,
    changes: &mut ChangeSet,
) -> QueryResult<()> {
    let list: Option<Vec<u8>> = group_metadata::table
        .filter(group_metadata::group_jid.eq(chat))
        .filter(group_metadata::device_id.eq(device))
        .select(group_metadata::info)
        .first(conn)
        .optional()?;
    let Some(list) = list else {
        return Ok(());
    };
    let repair = || {
        repairs::table
            .filter(repairs::device_id.eq(device))
            .filter(repairs::chat_jid.eq(chat))
    };
    let repairing: bool = diesel::select(diesel::dsl::exists(repair())).get_result(conn)?;
    let sent = match named {
        Some(ids) if !repairing => sent_named(conn, device, chat, ids)?,
        _ => sent_waiting(conn, device, chat, repairing)?,
    };
    if let Some(oldest_ms) = sent.iter().map(|sent| sent.timestamp_ms).min() {
        let Some(info) = serde_json::from_slice::<GroupRoutingInfo>(&list)
            .ok()
            .filter(|info| !info.participants.is_empty())
        else {
            return Ok(());
        };
        let members = Members::load(conn, device, chat, &info, oldest_ms)?;
        for sent in &sent {
            let (everybody, anybody) = members.reached(conn, device, chat, sent)?;
            let moved = if everybody > sent.status {
                advance_status(conn, device, chat, &sent.msg_id, everybody)?
            } else if repairing && everybody < sent.status && sent.status <= anybody {
                let honest = everybody.max(Status::SERVER_ACK as i32);
                diesel::update(
                    message_row(device, chat, &sent.msg_id).filter(messages::from_me.eq(true)),
                )
                .set(messages::status.eq(honest))
                .execute(conn)?
                    > 0
            } else {
                false
            };
            if moved {
                changes.message_chats.insert(chat.to_string());
            }
        }
    }
    if repairing {
        diesel::delete(repair()).execute(conn)?;
    }
    Ok(())
}

/// Put right the groups whose member list is already saved. Runs before
/// anything is read, so their wrong ticks are never shown again.
pub(super) fn repair_known(
    conn: &mut SqliteConnection,
    device: i32,
    changes: &mut ChangeSet,
) -> QueryResult<()> {
    let chats: Vec<String> = repairs::table
        .filter(repairs::device_id.eq(device))
        .select(repairs::chat_jid)
        .load(conn)?;
    for chat in chats {
        settle(conn, device, &chat, None, changes)?;
    }
    Ok(())
}

/// File what the phone's history says each member did with one of our
/// messages, so that the receipts still to come can complete it.
///
/// The status beside it is already the group's own. Once that says `last`,
/// the furthest this kind of message gets, there is nothing left to wait for,
/// and a big group's rows are not worth keeping.
pub(super) fn file_history(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    message: &wa::WebMessageInfo,
    last: Status,
    changes: &mut ChangeSet,
) -> QueryResult<()> {
    if message.status.map_or(0, |status| status as i32) >= last as i32 {
        return Ok(());
    }
    let Some(msg_id) = message.key.as_option().and_then(|key| key.id.as_deref()) else {
        return Ok(());
    };
    for person in &message.user_receipt {
        let Ok(user) = person.user_jid.parse::<Jid>() else {
            continue;
        };
        let user = user.to_non_ad_string();
        for (status, at) in [
            (Status::DELIVERY_ACK, person.receipt_timestamp),
            (Status::READ, person.read_timestamp),
            (Status::PLAYED, person.played_timestamp),
        ] {
            let Some(at) = at.filter(|&at| at > 0) else {
                continue;
            };
            let at_ms = crate::types::secs_to_ms(at);
            if record_receipt(conn, device, chat, msg_id, &user, status as i32, at_ms)? {
                changes.group_receipt(chat, msg_id);
            }
        }
    }
    Ok(())
}

fn sent_named(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    ids: &BTreeSet<String>,
) -> QueryResult<Vec<Sent>> {
    let mut sent = Vec::with_capacity(ids.len());
    for id in ids {
        let row: Option<(i64, i32)> = message_row(device, chat, id)
            .filter(messages::from_me.eq(true))
            .select((messages::timestamp_ms, messages::status))
            .first(conn)
            .optional()?;
        if let Some((timestamp_ms, status)) = row
            && (Status::PENDING as i32..Status::PLAYED as i32).contains(&status)
        {
            sent.push(Sent {
                msg_id: id.clone(),
                timestamp_ms,
                status,
            });
        }
    }
    Ok(sent)
}

/// Our messages in the group that have receipts: all of them for a repair,
/// otherwise the newest that can still move.
fn sent_waiting(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    all: bool,
) -> QueryResult<Vec<Sent>> {
    use diesel::sql_types::{BigInt, Integer, Text};
    let (below, limit) = if all {
        (Status::PLAYED as i32 + 1, -1)
    } else {
        (Status::PLAYED as i32, WAITING_MAX)
    };
    diesel::sql_query(
        "SELECT msg_id, timestamp_ms, status FROM messages \
         WHERE device_id = ? AND chat_jid = ? AND from_me = 1 AND status >= ? AND status < ? \
           AND EXISTS (SELECT 1 FROM message_receipts r \
                        WHERE r.device_id = messages.device_id \
                          AND r.chat_jid = messages.chat_jid \
                          AND r.msg_id = messages.msg_id) \
         ORDER BY timestamp_ms DESC LIMIT ?",
    )
    .bind::<Integer, _>(device)
    .bind::<Text, _>(chat)
    .bind::<Integer, _>(Status::PENDING as i32)
    .bind::<Integer, _>(below)
    .bind::<BigInt, _>(limit)
    .load(conn)
}
