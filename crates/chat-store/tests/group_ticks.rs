//! The ticks of our own group messages: everybody's, never one member's.
#![allow(clippy::disallowed_methods)]
mod common;
use common::*;
use wacore::stanza::groups::{GroupNotificationAction, GroupParticipantInfo};
use wacore::types::events::GroupUpdate;

const ANA: &str = "559900000002@s.whatsapp.net";
const BEN: &str = "559900000003@s.whatsapp.net";
const CAL: &str = "559900000004@s.whatsapp.net";
const SENT_AT: i64 = 1_700_000_000;

async fn send(store: &ChatStore, id: &str, at: i64) {
    store
        .record_outgoing(&jid(GROUP), id, &wa::Message::text("synthetic"), ts(at))
        .unwrap();
    feed(store, [ack(id, jid(GROUP))]).await;
}

/// A group holding `members`, with "M" sent to them and acknowledged.
async fn sent_to(members: &[(&str, Option<&str>)]) -> (SqliteStore, Arc<ChatStore>) {
    let (db, store) = test_store().await;
    save_members(&db, members).await;
    send(&store, "M", SENT_AT).await;
    (db, store)
}

fn from(who: &str, ty: ReceiptType) -> Event {
    receipt(jid(GROUP), jid(who), &["M"], ty, ts(SENT_AT + 10))
}

async fn status_of(store: &ChatStore, id: &str) -> MessageStatus {
    store
        .own_message(&jid(GROUP), id)
        .await
        .unwrap()
        .unwrap()
        .status
}

async fn sql(db: &SqliteStore, statements: &'static [&'static str]) {
    db.shared()
        .run(move |conn| {
            for statement in statements {
                diesel::sql_query(*statement)
                    .execute(conn)
                    .map_err(db_err)?;
            }
            Ok(())
        })
        .await
        .unwrap();
}

fn moved(id: &str, who: &str, joined: bool, at: i64) -> Event {
    let people = vec![GroupParticipantInfo::builder().jid(jid(who)).build()];
    let action = if joined {
        GroupNotificationAction::add().participants(people).build()
    } else {
        GroupNotificationAction::remove()
            .participants(people)
            .build()
    };
    Event::GroupUpdate(
        GroupUpdate::builder()
            .group_jid(jid(GROUP))
            .notification_id(id.to_owned())
            .timestamp(velo_core::clock::library(ts(at)))
            .is_lid_addressing_mode(false)
            .action(Box::new(action))
            .build(),
    )
}

#[tokio::test]
async fn each_tick_waits_for_the_last_member() {
    let (_db, store) = sent_to(&[(ANA, None), (BEN, None)]).await;
    for (event, expected) in [
        (from(ANA, ReceiptType::Delivered), MessageStatus::ServerAck),
        // Read before anybody else has it, and before their own delivery.
        (from(ANA, ReceiptType::Read), MessageStatus::ServerAck),
        (from(BEN, ReceiptType::Delivered), MessageStatus::Delivered),
        // The same news again is still one person's.
        (from(ANA, ReceiptType::Read), MessageStatus::Delivered),
        (from(BEN, ReceiptType::Read), MessageStatus::Read),
        // Nothing late takes it back.
        (from(BEN, ReceiptType::Delivered), MessageStatus::Read),
        // A voice note counts as played when everybody played it.
        (from(ANA, ReceiptType::Played), MessageStatus::Read),
        (from(BEN, ReceiptType::Played), MessageStatus::Played),
    ] {
        feed(&store, [event]).await;
        assert_eq!(status_of(&store, "M").await, expected);
    }
}

#[tokio::test]
async fn read_and_played_stand_in_for_what_was_never_said() {
    let (_db, store) = sent_to(&[(ANA, None), (BEN, None)]).await;
    feed(
        &store,
        [from(ANA, ReceiptType::Read), from(BEN, ReceiptType::Played)],
    )
    .await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::Read);
}

#[tokio::test]
async fn a_person_counts_once_under_every_address_and_device() {
    // Listed by privacy ID with a number, and receipts come under both.
    let (db, store) = sent_to(&[(PEER_LID, Some(PEER)), (ANA, None)]).await;
    feed(
        &store,
        [
            from(PEER, ReceiptType::Read),
            from(PEER_LID, ReceiptType::Read),
            from("111000011112222:48@lid", ReceiptType::Read),
        ],
    )
    .await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::ServerAck);
    feed(&store, [from(ANA, ReceiptType::Read)]).await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::Read);

    // The list has no number for them, but the account learned the pair.
    save_members(&db, &[(PEER_LID, None)]).await;
    add_lid_mapping(&db).await;
    send(&store, "N", SENT_AT + 20).await;
    feed(
        &store,
        [receipt(
            jid(GROUP),
            jid(PEER),
            &["N"],
            ReceiptType::Read,
            ts(SENT_AT + 30),
        )],
    )
    .await;
    assert_eq!(status_of(&store, "N").await, MessageStatus::Read);
}

#[tokio::test]
async fn this_account_is_not_waited_for() {
    let (db, store) = sent_to(&[("111000099990000@lid", None), (ANA, None)]).await;
    sql(
        &db,
        &["UPDATE device SET pn = '559900000099@s.whatsapp.net', \
           lid = '111000099990000@lid' WHERE id = 1"],
    )
    .await;
    // Our own phone's receipt is nobody's.
    feed(
        &store,
        [from("559900000099@s.whatsapp.net", ReceiptType::Read)],
    )
    .await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::ServerAck);
    feed(&store, [from(ANA, ReceiptType::Read)]).await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::Read);
}

#[tokio::test]
async fn the_members_are_those_of_the_moment_it_was_sent() {
    // Cal joined after the message, Ben left after it.
    let (_db, store) = sent_to(&[(ANA, None), (CAL, None)]).await;
    feed(
        &store,
        [
            moved("JOIN", CAL, true, SENT_AT + 5),
            moved("LEAVE", BEN, false, SENT_AT + 6),
            from(ANA, ReceiptType::Read),
        ],
    )
    .await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::ServerAck);
    feed(&store, [from(BEN, ReceiptType::Read)]).await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::Read);

    // For a later message it is the other way round.
    send(&store, "N", SENT_AT + 20).await;
    let read = |who| {
        receipt(
            jid(GROUP),
            jid(who),
            &["N"],
            ReceiptType::Read,
            ts(SENT_AT + 30),
        )
    };
    feed(&store, [read(ANA), read(BEN)]).await;
    assert_eq!(status_of(&store, "N").await, MessageStatus::ServerAck);
    feed(&store, [read(CAL)]).await;
    assert_eq!(status_of(&store, "N").await, MessageStatus::Read);
}

/// The library saves the longer list before the notice about it is stored.
#[tokio::test]
async fn a_join_recorded_after_the_last_receipt_settles_the_message() {
    let (_db, store) = sent_to(&[(ANA, None), (CAL, None)]).await;
    feed(&store, [from(ANA, ReceiptType::Read)]).await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::ServerAck);
    feed(&store, [moved("JOIN", CAL, true, SENT_AT + 5)]).await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::Read);
}

#[tokio::test]
async fn without_a_member_list_nothing_moves_until_it_comes() {
    let (db, store) = test_store().await;
    send(&store, "M", SENT_AT).await;
    feed(
        &store,
        [from(ANA, ReceiptType::Read), from(BEN, ReceiptType::Read)],
    )
    .await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::ServerAck);

    save_members(&db, &[(ANA, None), (BEN, None)]).await;
    store.group_members_known(&jid(GROUP)).unwrap();
    store.flush().await.unwrap();
    assert_eq!(status_of(&store, "M").await, MessageStatus::Read);
}

#[tokio::test]
async fn receipts_from_before_a_phone_sent_message_count_once_it_is_here() {
    let (db, store) = test_store().await;
    save_members(&db, &[(ANA, None), (BEN, None)]).await;
    let early = |who| {
        offline_receipt(
            jid(GROUP),
            jid(who),
            &["PHONE"],
            ReceiptType::Read,
            ts(SENT_AT + 10),
        )
    };
    feed(&store, [early(ANA)]).await;
    send(&store, "PHONE", SENT_AT).await;
    assert_eq!(status_of(&store, "PHONE").await, MessageStatus::ServerAck);
    feed(&store, [early(BEN)]).await;
    assert_eq!(status_of(&store, "PHONE").await, MessageStatus::Read);
}

fn history(id: &str, status: wa::web_message_info::Status, readers: &[&str]) -> Event {
    history_of(id, status, wa::Message::text("synthetic"), readers, |_| {})
}

fn history_of(
    id: &str,
    status: wa::web_message_info::Status,
    message: wa::Message,
    readers: &[&str],
    also: impl Fn(&mut wa::UserReceipt),
) -> Event {
    let mut key = wa::MessageKey::default();
    key.remote_jid = Some(GROUP.into());
    key.from_me = Some(true);
    key.id = Some(id.into());
    let mut row = wa::WebMessageInfo::default();
    row.key = MessageField::some(key);
    row.message = MessageField::some(message);
    row.message_timestamp = Some(SENT_AT as u64);
    row.status = Some(status);
    row.user_receipt = readers
        .iter()
        .map(|reader| {
            let mut receipt = wa::UserReceipt::default();
            receipt.user_jid = (*reader).into();
            receipt.read_timestamp = Some(SENT_AT + 5);
            also(&mut receipt);
            receipt
        })
        .collect();
    let mut item = wa::HistorySyncMsg::default();
    item.message = MessageField::some(row);
    let mut conversation = wa::Conversation::default();
    conversation.id = GROUP.into();
    conversation.messages = vec![item];
    let mut sync = wa::HistorySync::default();
    sync.sync_type = wa::history_sync::HistorySyncType::RECENT;
    sync.conversations = vec![conversation];
    history_sync_event(sync)
}

#[tokio::test]
async fn history_brings_the_total_and_who_had_read_already() {
    use wa::web_message_info::Status;
    let (db, store) = test_store().await;
    save_members(&db, &[(ANA, None), (BEN, None)]).await;
    feed(
        &store,
        [
            history("M", Status::DELIVERY_ACK, &[ANA]),
            history("DONE", Status::READ, &[]),
        ],
    )
    .await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::Delivered);
    assert_eq!(status_of(&store, "DONE").await, MessageStatus::Read);
    feed(&store, [from(BEN, ReceiptType::Read)]).await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::Read);
}

/// Everybody saw this voice note before Velo was linked, and one of them had
/// played it. The other's play is what turns the microphone blue.
#[tokio::test]
async fn a_seen_voice_note_from_history_still_waits_for_the_last_play() {
    use wa::web_message_info::Status;
    let (db, store) = test_store().await;
    save_members(&db, &[(ANA, None), (BEN, None)]).await;
    let mut audio = wa::message::AudioMessage::default();
    audio.ptt = Some(true);
    let mut note = wa::Message::default();
    note.audio_message = MessageField::some(audio);
    let played_by_ana = |id: &str, message: wa::Message| {
        history_of(id, Status::READ, message, &[ANA], |receipt| {
            receipt.played_timestamp = Some(SENT_AT + 6);
        })
    };
    feed(
        &store,
        [
            played_by_ana("NOTE", note),
            // Text is done once it is read, and its rows are not kept.
            played_by_ana("TEXT", wa::Message::text("synthetic")),
        ],
    )
    .await;
    assert_eq!(status_of(&store, "NOTE").await, MessageStatus::Read);
    feed(
        &store,
        ["NOTE", "TEXT"].map(|id| {
            receipt(
                jid(GROUP),
                jid(BEN),
                &[id],
                ReceiptType::Played,
                ts(SENT_AT + 10),
            )
        }),
    )
    .await;
    assert_eq!(status_of(&store, "NOTE").await, MessageStatus::Played);
    assert_eq!(status_of(&store, "TEXT").await, MessageStatus::Read);
}

/// What the old rule left behind: read, on one member's word.
const ONE_READER: &[&str] = &[
    "UPDATE messages SET status = 4 WHERE msg_id = 'M'",
    "INSERT INTO group_tick_repairs VALUES (1, '120363000000000001@g.us')",
];

#[tokio::test]
async fn a_saved_wrong_blue_is_taken_back_when_the_store_opens() {
    let (db, store) = sent_to(&[(ANA, None), (BEN, None)]).await;
    feed(
        &store,
        [
            from(ANA, ReceiptType::Read),
            // Further than any receipt: the phone's word, which stands.
            history("DONE", wa::web_message_info::Status::READ, &[]),
            receipt(
                jid(GROUP),
                jid(ANA),
                &["DONE"],
                ReceiptType::Delivered,
                ts(SENT_AT + 10),
            ),
        ],
    )
    .await;
    sql(&db, ONE_READER).await;
    drop(store);
    let store = ChatStore::new(&db).await.unwrap();
    assert_eq!(status_of(&store, "M").await, MessageStatus::ServerAck);
    assert_eq!(status_of(&store, "DONE").await, MessageStatus::Read);
    feed(&store, [from(BEN, ReceiptType::Read)]).await;
    assert_eq!(status_of(&store, "M").await, MessageStatus::Read);

    // Once only: nobody who turns up in the list later takes it back again.
    save_members(&db, &[(ANA, None), (BEN, None), (CAL, None)]).await;
    store.group_members_known(&jid(GROUP)).unwrap();
    store.flush().await.unwrap();
    assert_eq!(status_of(&store, "M").await, MessageStatus::Read);
}

#[tokio::test]
async fn a_saved_wrong_blue_waits_for_the_member_list() {
    let (db, store) = test_store().await;
    send(&store, "M", SENT_AT).await;
    feed(&store, [from(ANA, ReceiptType::Read)]).await;
    sql(&db, ONE_READER).await;
    save_members(&db, &[(ANA, None), (BEN, None)]).await;
    store.group_members_known(&jid(GROUP)).unwrap();
    store.flush().await.unwrap();
    assert_eq!(status_of(&store, "M").await, MessageStatus::ServerAck);
}
