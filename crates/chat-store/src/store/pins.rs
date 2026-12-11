//! Ordered pin and unpin updates. Unpin tombstones protect against stale history.
use super::message_identity::{own_participant_jids, stored_sender};
use diesel::{
    prelude::*,
    sql_types::{BigInt, Integer, Text},
};
use waproto::whatsapp as wa;

pub(super) fn apply(
    conn: &mut SqliteConnection,
    device: i32,
    chat: &str,
    message: &wa::Message,
    actor: &str,
    own_actor: bool,
    fallback_ms: i64,
) -> QueryResult<bool> {
    use wa::message::pin_in_chat_message::Type;
    let message = crate::normalized_message(message);
    let Some(pin) = message.pin_in_chat_message.as_option() else {
        return Ok(false);
    };
    let Some(key) = pin.key.as_option() else {
        return Ok(false);
    };
    let Some(id) = key.id.as_deref().filter(|id| !id.is_empty()) else {
        return Ok(false);
    };
    let timestamp = pin.sender_timestamp_ms.unwrap_or(fallback_ms);
    let expires = match pin.r#type {
        Some(Type::PinForAll) => {
            let Some(duration) = message
                .message_context_info
                .as_option()
                .and_then(|ctx| ctx.message_add_on_duration_in_secs)
                .filter(|v| *v > 0)
            else {
                return Ok(false);
            };
            timestamp.saturating_add(i64::from(duration) * 1000)
        }
        Some(Type::UnpinForAll) => 0,
        _ => return Ok(false),
    };
    // Direct conversations have one possible peer; normalize its route key
    // so PN/LID changes cannot create two identities for the same pin.
    let group = chat.ends_with("@g.us");
    let target_is_actor = key.from_me == Some(true);
    let author = if !group {
        stored_sender(chat, target_is_actor == own_actor)
    } else if target_is_actor {
        stored_sender(actor, own_actor)
    } else if let Some(participant) = key.participant.as_deref() {
        let author = stored_sender(participant, false);
        if own_participant_jids(conn, device)?.contains(&author) {
            String::new()
        } else {
            author
        }
    } else {
        return Ok(false);
    };
    let changed = diesel::sql_query("INSERT INTO message_pins
        (device_id,chat_jid,msg_id,sender_jid,updated_ms,expires_ms) VALUES (?,?,?,?,?,?)
        ON CONFLICT(device_id,chat_jid,msg_id,sender_jid) DO UPDATE SET
          updated_ms=excluded.updated_ms,expires_ms=excluded.expires_ms
        WHERE excluded.updated_ms > message_pins.updated_ms
           OR (excluded.updated_ms = message_pins.updated_ms AND excluded.expires_ms = 0 AND message_pins.expires_ms != 0)")
        .bind::<Integer,_>(device).bind::<Text,_>(chat).bind::<Text,_>(id)
        .bind::<Text,_>(author).bind::<BigInt,_>(timestamp).bind::<BigInt,_>(expires)
        .execute(conn)?;
    Ok(changed != 0)
}

/// Move both active pins and unpin tombstones when a direct chat is rekeyed.
pub(crate) fn merge_direct_chat(
    conn: &mut SqliteConnection,
    device: i32,
    source: &str,
    destination: &str,
) -> QueryResult<()> {
    diesel::sql_query("INSERT INTO message_pins (device_id,chat_jid,msg_id,sender_jid,updated_ms,expires_ms)
         SELECT device_id, ?3, msg_id, CASE sender_jid WHEN '' THEN '' ELSE ?3 END, updated_ms, expires_ms
         FROM message_pins WHERE device_id=?1 AND chat_jid=?2
         ON CONFLICT(device_id,chat_jid,msg_id,sender_jid) DO UPDATE SET
           updated_ms=excluded.updated_ms, expires_ms=excluded.expires_ms
         WHERE excluded.updated_ms > message_pins.updated_ms
           OR (excluded.updated_ms = message_pins.updated_ms AND excluded.expires_ms = 0 AND message_pins.expires_ms != 0)")
         .bind::<Integer,_>(device).bind::<Text,_>(source).bind::<Text,_>(destination).execute(conn)?;
    diesel::sql_query("DELETE FROM message_pins WHERE device_id=? AND chat_jid=?")
        .bind::<Integer, _>(device)
        .bind::<Text, _>(source)
        .execute(conn)?;
    Ok(())
}
