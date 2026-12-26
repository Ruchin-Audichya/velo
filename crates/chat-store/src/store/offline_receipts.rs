//! Receipts drained before their messages. Evidence stays private until a row
//! owns it, and survives writer batches and restarts: an outgoing message a
//! peer's receipt named first, or a status update this account watched on
//! another device before history delivered it.
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Integer};

use super::writer::ChangeSet;
use crate::schema::{messages, offline_receipts as pending};

const MAX_PENDING: i64 = 4096;
const RETENTION_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// The one chat whose rows are incoming updates rather than a conversation.
/// A view of it is recorded in each row's own ack column, so its evidence is
/// matched against incoming rows instead of the outgoing owner below.
const STATUS_BROADCAST: &str = "status@broadcast";

/// Check for deferred evidence before scanning affected chat components.
pub(super) fn has_pending(conn: &mut SqliteConnection, device: i32) -> QueryResult<bool> {
    diesel::select(diesel::dsl::exists(
        pending::table.filter(pending::device_id.eq(device)),
    ))
    .get_result(conn)
}

/// Retain one offline observation without publishing it; the batch prunes once.
#[allow(clippy::too_many_arguments)]
pub(super) fn retain(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    id: &str,
    user: &str,
    status: i32,
    timestamp: i64,
) -> QueryResult<()> {
    use diesel::query_dsl::methods::FilterDsl;
    let now = wacore::time::now_utc().timestamp_millis();
    diesel::insert_into(pending::table)
        .values((
            pending::device_id.eq(device),
            pending::chat_jid.eq(chat),
            pending::msg_id.eq(id),
            pending::user_jid.eq(user),
            pending::receipt_type.eq(status),
            pending::ts_ms.eq(timestamp),
            pending::received_at_ms.eq(now),
        ))
        .on_conflict((
            pending::device_id,
            pending::chat_jid,
            pending::msg_id,
            pending::user_jid,
            pending::receipt_type,
        ))
        .do_update()
        .set(pending::ts_ms.eq(timestamp))
        .filter(pending::ts_ms.gt(timestamp))
        .execute(conn)?;
    Ok(())
}

/// Enforce retention once per batch, after matching available outgoing rows.
pub(super) fn prune(conn: &mut SqliteConnection, device: i32) -> QueryResult<()> {
    let now = wacore::time::now_utc().timestamp_millis();
    diesel::sql_query(
        "DELETE FROM offline_receipts WHERE device_id = ? AND \
        (received_at_ms < ? OR rowid IN (SELECT rowid FROM offline_receipts \
        WHERE device_id = ? ORDER BY received_at_ms DESC, rowid DESC LIMIT -1 OFFSET ?))",
    )
    .bind::<Integer, _>(device)
    .bind::<BigInt, _>(now - RETENTION_MS)
    .bind::<Integer, _>(device)
    .bind::<BigInt, _>(MAX_PENDING)
    .execute(conn)?;
    Ok(())
}

/// Match outgoing owners across known aliases and invalidate both chat keys.
/// Applied evidence is consumed in the same transaction as the message update.
pub(super) fn apply(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    changes: &mut ChangeSet,
) -> QueryResult<()> {
    let keys = crate::lid::chat_key_candidates(conn, device, chat)?;
    let rows = pending::table
        .filter(pending::device_id.eq(device))
        .filter(pending::chat_jid.eq_any(&keys))
        .select((
            pending::chat_jid,
            pending::msg_id,
            pending::user_jid,
            pending::receipt_type,
            pending::ts_ms,
            pending::received_at_ms,
        ))
        .load::<(String, String, String, i32, i64, i64)>(conn)?;
    let cutoff = wacore::time::now_utc().timestamp_millis() - RETENTION_MS;
    for (wire_chat, id, user, status, timestamp, received) in rows {
        // A status view names the broadcast, and the row it is about is
        // incoming: "watched" lives in that row's ack column. The evidence is
        // kept until history brings the row and dropped once the id is known,
        // either way, or has lapsed.
        if wire_chat == STATUS_BROADCAST {
            if received >= cutoff {
                let known = diesel::select(diesel::dsl::exists(
                    messages::table
                        .filter(messages::device_id.eq(device))
                        .filter(messages::chat_jid.eq(&wire_chat))
                        .filter(messages::msg_id.eq(&id)),
                ))
                .get_result::<bool>(conn)?;
                if !known {
                    // Not delivered yet: keep the evidence for the history
                    // that will bring it.
                    continue;
                }
                let watched: Option<i32> = messages::table
                    .filter(messages::device_id.eq(device))
                    .filter(messages::chat_jid.eq(&wire_chat))
                    .filter(messages::msg_id.eq(&id))
                    .filter(messages::from_me.eq(false))
                    .select(messages::status)
                    .first(conn)
                    .optional()?;
                if let Some(watched) = watched
                    && watched < waproto::whatsapp::web_message_info::Status::READ as i32
                {
                    diesel::update(
                        messages::table
                            .filter(messages::device_id.eq(device))
                            .filter(messages::chat_jid.eq(&wire_chat))
                            .filter(messages::msg_id.eq(&id))
                            .filter(messages::from_me.eq(false))
                            .filter(
                                messages::status
                                    .lt(waproto::whatsapp::web_message_info::Status::READ as i32),
                            ),
                    )
                    .set(
                        messages::status
                            .eq(waproto::whatsapp::web_message_info::Status::READ as i32),
                    )
                    .execute(conn)?;
                    super::read_state::recount_unread(conn, device, &wire_chat, changes)?;
                    changes.message_chats.insert(wire_chat.clone());
                }
            }
            diesel::delete(
                pending::table
                    .filter(pending::device_id.eq(device))
                    .filter(pending::chat_jid.eq(&wire_chat))
                    .filter(pending::msg_id.eq(&id))
                    .filter(pending::user_jid.eq(&user))
                    .filter(pending::receipt_type.eq(status)),
            )
            .execute(conn)?;
            continue;
        }
        let owner = messages::table
            .filter(messages::device_id.eq(device))
            .filter(messages::chat_jid.eq_any(&keys))
            .filter(messages::msg_id.eq(&id))
            .filter(messages::from_me.eq(true))
            .select((messages::chat_jid, messages::revoked))
            .first::<(String, bool)>(conn)
            .optional()?;
        if received >= cutoff {
            let Some((key, revoked)) = owner else {
                continue;
            };
            if !revoked {
                // One member's receipt does not speak for a group.
                let group = super::group_ticks::is_group(&key);
                let advanced =
                    !group && super::receipt::advance_status(conn, device, &key, &id, status)?;
                let recorded = super::receipt::record_receipt(
                    conn, device, &key, &id, &user, status, timestamp,
                )?;
                if group && recorded {
                    changes.group_receipt(&key, &id);
                }
                if advanced || recorded {
                    changes.message_chats.insert(wire_chat.clone());
                    changes.message_chats.insert(key);
                }
            }
        }
        diesel::delete(
            pending::table
                .filter(pending::device_id.eq(device))
                .filter(pending::chat_jid.eq(&wire_chat))
                .filter(pending::msg_id.eq(&id))
                .filter(pending::user_jid.eq(&user))
                .filter(pending::receipt_type.eq(status)),
        )
        .execute(conn)?;
    }
    Ok(())
}

/// Discard unowned evidence after deletion, preserving receipts for survivors.
pub(super) fn forget_unowned(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
) -> QueryResult<()> {
    let keys = crate::lid::chat_key_candidates(conn, device, chat)?;
    let surviving = messages::table
        .filter(messages::device_id.eq(device))
        .filter(messages::chat_jid.eq_any(&keys))
        .filter(messages::msg_id.eq(pending::msg_id))
        .filter(messages::from_me.eq(true));
    diesel::delete(
        pending::table
            .filter(pending::device_id.eq(device))
            .filter(pending::chat_jid.eq_any(&keys))
            .filter(diesel::dsl::not(diesel::dsl::exists(surviving))),
    )
    .execute(conn)?;
    Ok(())
}
