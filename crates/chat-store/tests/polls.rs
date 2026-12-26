//! The poll-secret fallback: rows compacted before votes existed carry no
//! secret in their proto, so the vote reads the library's own secret index.

// Tests exercise the raw buffa API.
#![allow(clippy::disallowed_methods)]

mod common;

use common::*;
use wacore::store::traits::{MsgSecretEntry, MsgSecretStore};

/// Unsupported V5 rows are still classified as polls; a keyset page lets the
/// session skip them without letting them occupy the requested supported-poll
/// result count.
#[tokio::test]
async fn poll_pages_continue_past_unsupported_variants() {
    let (_store, chat_store) = test_store().await;
    let chat = jid(PEER);
    let supported = {
        let mut constructed: wa::Message = Default::default();
        constructed.poll_creation_message_v3 = buffa::MessageField::some(Default::default());
        constructed
    };
    let unsupported = {
        let mut constructed: wa::Message = Default::default();
        constructed.poll_creation_message_v5 = buffa::MessageField::some(Default::default());
        constructed
    };
    chat_store
        .record_outgoing(&chat, "POLL-LEGACY", &supported, ts(1_700_000_100))
        .unwrap();
    chat_store
        .record_outgoing(&chat, "POLL-V5", &unsupported, ts(1_700_000_200))
        .unwrap();
    chat_store.flush().await.unwrap();

    let first = chat_store
        .poll_messages_page(Some(&chat), None, 1)
        .await
        .unwrap();
    assert_eq!(first[0].id, "POLL-V5");
    assert_eq!(first[0].kind, MessageKind::Poll);
    assert!(first[0].message.as_deref().is_none_or(|message| {
        velo_chat_store::supported_poll_creation_message(message).is_none()
    }));
    let cursor = MessageCursor::from(&first[0]);
    let next = chat_store
        .poll_messages_page(Some(&chat), Some(cursor), 1)
        .await
        .unwrap();
    assert_eq!(next[0].id, "POLL-LEGACY");
    assert_eq!(next[0].kind, MessageKind::Poll);
    assert!(next[0].message.as_deref().is_some_and(|message| {
        velo_chat_store::supported_poll_creation_message(message).is_some()
    }));
}

/// A secret the library captured at receive time is readable back for the
/// vote, even though the stored proto carries no envelope at all.
#[tokio::test]
async fn poll_secret_falls_back_to_the_library_secret_index() {
    let (store, chat_store) = test_store().await;
    let chat = jid(GROUP);
    let sender = jid(PEER);
    store
        .put_msg_secrets(vec![MsgSecretEntry::new(
            &chat,
            &sender,
            "POLL-1",
            [9u8; 32],
            0,
            1_700_000_000,
        )])
        .await
        .expect("seed secret");
    let secret = chat_store
        .poll_secret(&chat, &sender, "POLL-1")
        .await
        .expect("query");
    assert_eq!(secret.as_deref(), Some([9u8; 32].as_slice()));
}

/// Outgoing direct history rows can have an empty sender, while the
/// library indexed the secret under our own JID rather than the peer.
#[tokio::test]
async fn outgoing_direct_poll_with_empty_sender_recovers_secret() {
    let (store, chat_store) = test_store().await;
    let peer = jid(PEER);
    let mine = jid("559900000099@s.whatsapp.net");
    store
        .put_msg_secrets(vec![MsgSecretEntry::new(
            &peer,
            &mine,
            "MY-POLL",
            [5u8; 32],
            0,
            1_700_000_000,
        )])
        .await
        .expect("seed secret");
    assert_eq!(
        chat_store
            .poll_secret(&peer, &jid("559900000077@s.whatsapp.net"), "MY-POLL")
            .await
            .expect("query"),
        Some(vec![5u8; 32])
    );
}

/// An index row captured under PN is still found when the conversation
/// was later canonicalized to LID by the mapping table.
#[tokio::test]
async fn poll_secret_resolves_the_other_chat_alias() {
    let (store, chat_store) = test_store().await;
    let peer = jid(PEER);
    store
        .put_msg_secrets(vec![MsgSecretEntry::new(
            &peer,
            &peer,
            "POLL-ALIAS",
            [4u8; 32],
            0,
            1_700_000_000,
        )])
        .await
        .expect("seed secret");
    add_lid_mapping(&store).await;
    assert_eq!(
        chat_store
            .poll_secret(&jid(PEER_LID), &jid(PEER_LID), "POLL-ALIAS")
            .await
            .expect("query"),
        Some(vec![4u8; 32])
    );
}

/// No row, no secret: the vote is refused rather than guessed.
#[tokio::test]
async fn poll_secret_is_none_without_an_index_row() {
    let (_store, chat_store) = test_store().await;
    let secret = chat_store
        .poll_secret(&jid(GROUP), &jid(PEER), "MISSING")
        .await
        .expect("query");
    assert!(secret.is_none());
}

/// A direct message is filed under the chat itself, mirroring the sender
/// rule the library writes the index with.
#[tokio::test]
async fn poll_secret_in_a_direct_chat_files_under_the_chat() {
    let (store, chat_store) = test_store().await;
    let peer = jid(PEER);
    store
        .put_msg_secrets(vec![MsgSecretEntry::new(
            &peer,
            &peer,
            "POLL-DM",
            [7u8; 32],
            0,
            1_700_000_000,
        )])
        .await
        .expect("seed secret");
    let secret = chat_store
        .poll_secret(&peer, &peer, "POLL-DM")
        .await
        .expect("query");
    assert_eq!(secret.as_deref(), Some([7u8; 32].as_slice()));
}

const SECRET: [u8; 32] = [9u8; 32];
const OWN: &str = "559900000099@s.whatsapp.net";
const OWN_LID: &str = "111000099990000@lid";
const KAI: &str = "559900000002@s.whatsapp.net";

async fn own_identities(store: &SqliteStore) {
    let device_id = store.device_id();
    store
        .shared()
        .run(move |conn| {
            diesel::sql_query("UPDATE device SET pn = ?, lid = ? WHERE id = ?")
                .bind::<diesel::sql_types::Text, _>("559900000099:5@s.whatsapp.net")
                .bind::<diesel::sql_types::Text, _>(OWN_LID)
                .bind::<diesel::sql_types::Integer, _>(device_id)
                .execute(conn)
                .map_err(db_err)?;
            Ok(())
        })
        .await
        .unwrap();
}

fn poll_message() -> wa::Message {
    let mut constructed: wa::Message = Default::default();
    constructed.poll_creation_message_v3 = MessageField::some({
        let mut constructed: wa::message::PollCreationMessage = Default::default();
        constructed.name = Some("Dinner?".into());
        constructed.options = ["Rice", "Soup", "Bread"]
            .iter()
            .map(|name| {
                let mut constructed: wa::message::poll_creation_message::Option =
                    Default::default();
                constructed.option_name = Some((*name).to_owned());
                constructed
            })
            .collect();
        constructed
    });
    constructed.message_context_info = MessageField::some({
        let mut constructed: wa::MessageContextInfo = Default::default();
        constructed.message_secret = Some(SECRET.to_vec());
        constructed
    });
    constructed
}

fn hash(option: &str) -> [u8; 32] {
    wacore::poll::compute_option_hash(option)
}

/// A vote as `voter` seals it, for a poll that `creator` opened.
fn sealed_vote(creator: &str, voter: &str, chosen: &[&str], at_ms: i64) -> wa::Message {
    let hashes: Vec<Vec<u8>> = chosen.iter().map(|name| hash(name).to_vec()).collect();
    let (payload, iv) =
        wacore::poll::encrypt_poll_vote_with_secret(&hashes, &SECRET, "POLL", creator, voter)
            .expect("seal vote");
    let mut constructed: wa::Message = Default::default();
    constructed.poll_update_message = MessageField::some({
        let mut constructed: wa::message::PollUpdateMessage = Default::default();
        constructed.poll_creation_message_key = MessageField::some({
            let mut constructed: wa::MessageKey = Default::default();
            constructed.id = Some("POLL".into());
            constructed
        });
        constructed.vote = MessageField::some({
            let mut constructed: wa::message::PollEncValue = Default::default();
            constructed.enc_payload = Some(payload);
            constructed.enc_iv = Some(iv.to_vec());
            constructed
        });
        constructed.sender_timestamp_ms = Some(at_ms);
        constructed
    });
    constructed
}

fn vote_event(sender: &str, own: bool, id: &str, vote: wa::Message) -> Event {
    let mut info = incoming_info(GROUP, sender, id, 1_700_000_100);
    info.source.is_from_me = own;
    message_event(vote, info)
}

async fn group_poll(chat_store: &ChatStore) {
    feed(
        chat_store,
        [message_event(
            poll_message(),
            incoming_info(GROUP, PEER, "POLL", 1_700_000_000),
        )],
    )
    .await;
}

/// Voter address and chosen hashes, oldest first; ours has an empty address.
async fn votes(chat_store: &ChatStore, chat: &str) -> Vec<(Jid, Vec<[u8; 32]>)> {
    chat_store
        .poll_votes_for(&jid(chat), vec!["POLL".into()])
        .await
        .unwrap()
        .remove("POLL")
        .unwrap_or_default()
        .into_iter()
        .map(|vote| (vote.voter_jid, vote.selected))
        .collect()
}

#[tokio::test]
async fn a_vote_is_kept_changed_taken_back_and_survives_a_restart() {
    let (store, chat_store) = test_store().await;
    group_poll(&chat_store).await;

    feed(
        &chat_store,
        [
            vote_event(KAI, false, "V1", sealed_vote(PEER, KAI, &["Rice"], 1_000)),
            vote_event(
                PEER,
                false,
                "V2",
                sealed_vote(PEER, PEER, &["Rice", "Soup"], 2_000),
            ),
        ],
    )
    .await;
    assert_eq!(
        votes(&chat_store, GROUP).await,
        [
            (jid(KAI), vec![hash("Rice")]),
            (jid(PEER), vec![hash("Rice"), hash("Soup")]),
        ]
    );

    // Changed, then an older copy of the first vote arrives late.
    feed(
        &chat_store,
        [
            vote_event(KAI, false, "V3", sealed_vote(PEER, KAI, &["Bread"], 3_000)),
            vote_event(KAI, false, "V1", sealed_vote(PEER, KAI, &["Rice"], 1_000)),
        ],
    )
    .await;
    drop(chat_store);
    let chat_store = ChatStore::new(&store).await.unwrap();
    assert_eq!(
        votes(&chat_store, GROUP).await,
        [
            (jid(PEER), vec![hash("Rice"), hash("Soup")]),
            (jid(KAI), vec![hash("Bread")]),
        ]
    );

    // Taken back: the empty ballot stays, so the vote before it cannot return.
    feed(
        &chat_store,
        [
            vote_event(KAI, false, "V4", sealed_vote(PEER, KAI, &[], 4_000)),
            vote_event(KAI, false, "V3", sealed_vote(PEER, KAI, &["Bread"], 3_000)),
        ],
    )
    .await;
    assert_eq!(votes(&chat_store, GROUP).await[1], (jid(KAI), vec![]));
}

/// The phone's vote and this client's are one voter, whichever of the two
/// addresses sealed them.
#[tokio::test]
async fn own_votes_from_every_device_are_one_ballot() {
    let (store, chat_store) = test_store().await;
    own_identities(&store).await;
    group_poll(&chat_store).await;

    feed(
        &chat_store,
        [vote_event(
            OWN,
            true,
            "V1",
            sealed_vote(PEER, OWN, &["Rice"], 1_000),
        )],
    )
    .await;
    assert_eq!(
        votes(&chat_store, GROUP).await,
        [(Jid::default(), vec![hash("Rice")])]
    );

    chat_store
        .record_poll_vote(
            jid(GROUP),
            Arc::new(sealed_vote(PEER, OWN_LID, &["Soup"], 2_000)),
        )
        .unwrap();
    chat_store.flush().await.unwrap();
    assert_eq!(
        votes(&chat_store, GROUP).await,
        [(Jid::default(), vec![hash("Soup")])]
    );
}

/// The envelope names one address and the seal another: both belong to the
/// voter, so the vote opens.
#[tokio::test]
async fn a_vote_opens_under_the_voters_other_address() {
    let (store, chat_store) = test_store().await;
    add_lid_mapping(&store).await;
    feed(
        &chat_store,
        [message_event(
            poll_message(),
            incoming_info(GROUP, KAI, "POLL", 1_700_000_000),
        )],
    )
    .await;
    feed(
        &chat_store,
        [vote_event(
            PEER,
            false,
            "V1",
            sealed_vote(KAI, PEER_LID, &["Soup"], 1_000),
        )],
    )
    .await;
    assert_eq!(
        votes(&chat_store, GROUP).await,
        [(jid(PEER), vec![hash("Soup")])]
    );
}

/// Somebody else's seal, or a poll that is not here, adds nothing.
#[tokio::test]
async fn a_vote_that_does_not_open_is_not_counted() {
    let (_store, chat_store) = test_store().await;
    let early = vote_event(KAI, false, "V1", sealed_vote(PEER, KAI, &["Rice"], 1_000));
    feed(&chat_store, [early]).await;
    group_poll(&chat_store).await;
    feed(
        &chat_store,
        [vote_event(
            KAI,
            false,
            "V2",
            sealed_vote(PEER, PEER, &["Rice"], 1_000),
        )],
    )
    .await;
    assert!(votes(&chat_store, GROUP).await.is_empty());
}

/// Merging a direct chat's two threads moves the votes with the poll.
#[tokio::test]
async fn votes_follow_a_merged_chat() {
    let (store, chat_store) = test_store().await;
    let mut vote = incoming_info(PEER, PEER, "V1", 1_700_000_010);
    vote.source.is_group = false;
    feed(
        &chat_store,
        [
            message_event(
                poll_message(),
                incoming_info(PEER, PEER, "POLL", 1_700_000_000),
            ),
            message_event(sealed_vote(PEER, PEER, &["Rice"], 1_000), vote),
            message_event(
                wa::Message::text("via lid"),
                incoming_info(PEER_LID, PEER_LID, "OTHER", 1_700_000_100),
            ),
        ],
    )
    .await;
    add_lid_mapping(&store).await;
    chat_store.reconcile_chat(&jid(PEER)).unwrap();
    chat_store.flush().await.unwrap();
    assert_eq!(
        votes(&chat_store, PEER_LID).await,
        [(jid(PEER_LID), vec![hash("Rice")])]
    );
}

/// A history sync brings votes the phone has already opened, folded onto the
/// poll they belong to.
#[tokio::test]
async fn history_brings_the_votes_the_phone_holds() {
    let (_store, chat_store) = test_store().await;
    let update = |participant: Option<&str>, from_me: bool, option: &str, at_ms: i64| {
        let mut constructed: wa::PollUpdate = Default::default();
        constructed.poll_update_message_key = MessageField::some({
            let mut constructed: wa::MessageKey = Default::default();
            constructed.remote_jid = Some(GROUP.into());
            constructed.from_me = Some(from_me);
            constructed.participant = participant.map(Into::into);
            constructed
        });
        constructed.vote = MessageField::some({
            let mut constructed: wa::message::PollVoteMessage = Default::default();
            constructed.selected_options = vec![hash(option).to_vec()];
            constructed
        });
        constructed.sender_timestamp_ms = Some(at_ms);
        constructed
    };
    let mut poll: wa::WebMessageInfo = Default::default();
    poll.key = MessageField::some({
        let mut constructed: wa::MessageKey = Default::default();
        constructed.remote_jid = Some(GROUP.into());
        constructed.from_me = Some(false);
        constructed.id = Some("POLL".into());
        constructed.participant = Some(PEER.into());
        constructed
    });
    poll.message = MessageField::some(poll_message());
    poll.message_timestamp = Some(1_700_000_000);
    poll.poll_updates = vec![
        update(Some(KAI), false, "Rice", 1_000),
        update(None, true, "Soup", 2_000),
        // Nobody is named, so nobody is counted.
        update(None, false, "Bread", 3_000),
    ];
    let mut conversation: wa::Conversation = Default::default();
    conversation.id = GROUP.to_string();
    conversation.messages = vec![{
        let mut constructed: wa::HistorySyncMsg = Default::default();
        constructed.message = MessageField::some(poll);
        constructed
    }];
    let mut history: wa::HistorySync = Default::default();
    history.sync_type = wa::history_sync::HistorySyncType::RECENT;
    history.conversations = vec![conversation];

    feed(&chat_store, [history_sync_event(history)]).await;
    assert_eq!(
        votes(&chat_store, GROUP).await,
        [
            (jid(KAI), vec![hash("Rice")]),
            (Jid::default(), vec![hash("Soup")]),
        ]
    );
}
