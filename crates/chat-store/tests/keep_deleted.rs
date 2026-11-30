//! Velo Labs' "View deleted content": a peer's deletion keeps the content
//! when the probe says so, and your own deletions always wipe. Its own test
//! binary, because the probe is process-wide.
mod common;
use common::*;

const OWN: &str = "559900000099@s.whatsapp.net";
const OWN_LID: &str = "111000099990000@lid";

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

fn relay(chat: &str, own: bool, key_from_me: bool, participant: Option<&str>) -> Event {
    let mut info = incoming_info(chat, if own { OWN } else { PEER }, "REVOKE", 1_700_000_020);
    info.source.is_from_me = own;
    info.edit = if key_from_me {
        wacore::types::message::EditAttribute::SenderRevoke
    } else {
        wacore::types::message::EditAttribute::AdminRevoke
    };
    message_event(
        revoke_key({
            let mut constructed: wa::MessageKey = Default::default();
            constructed.id = Some("TARGET".into());
            // In a peer DM this is how the sender addresses us, not our chat key.
            constructed.remote_jid = Some(if chat == PEER && !own { OWN } else { chat }.into());
            constructed.from_me = Some(key_from_me);
            constructed.participant = participant.map(str::to_owned);
            constructed
        }),
        info,
    )
}

#[tokio::test]
async fn kept_when_asked_and_only_for_other_people() {
    velo_chat_store::set_keep_deleted_probe(|| true);
    for (envelope_own, target_own, target_sender, kept) in
        [(false, false, PEER, true), (true, true, OWN, false)]
    {
        let (store, chat_store) = test_store().await;
        own_identities(&store).await;
        let mut target_info = incoming_info(PEER, target_sender, "TARGET", 1_700_000_000);
        target_info.source.is_from_me = target_own;
        let target = message_event(wa::Message::text("deleted content"), target_info);
        feed(&chat_store, [target, relay(PEER, envelope_own, true, None)]).await;
        let row = chat_store
            .message(&jid(PEER), "TARGET")
            .await
            .unwrap()
            .unwrap();
        assert!(row.revoked);
        assert_eq!(row.text.is_some(), kept, "own={target_own}");
        assert_eq!(row.message.is_some(), kept, "own={target_own}");
    }
}
