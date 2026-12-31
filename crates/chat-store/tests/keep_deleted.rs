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

/// The words of a kept deletion may still be read, but a reply to it does not
/// show its picture.
#[tokio::test]
async fn a_reply_to_a_kept_deletion_has_no_picture() {
    velo_chat_store::set_keep_deleted_probe(|| true);
    let (store, chat_store) = test_store().await;
    own_identities(&store).await;
    let mut photo = wa::message::ImageMessage::default();
    photo.caption = Some("look".into());
    photo.jpeg_thumbnail = Some(vec![0xff, 0xd8, 0xff, 1]);
    let mut target = wa::Message::default();
    target.image_message = MessageField::some(photo);

    let mut context = wa::ContextInfo::default();
    context.stanza_id = Some("TARGET".into());
    context.participant = Some(PEER.into());
    context.quoted_message = MessageField::some(target.clone());
    let mut text = wa::message::ExtendedTextMessage::default();
    text.text = Some("nice".into());
    text.context_info = MessageField::some(context);
    let mut reply = wa::Message::default();
    reply.extended_text_message = MessageField::some(text);

    feed(
        &chat_store,
        [
            message_event(target, incoming_info(PEER, PEER, "TARGET", 1_700_000_000)),
            message_event(reply, incoming_info(PEER, PEER, "REPLY", 1_700_000_010)),
        ],
    )
    .await;
    for deleted in [false, true] {
        if deleted {
            feed(&chat_store, [relay(PEER, false, true, None)]).await;
        }
        let page = chat_store.messages(&jid(PEER), None, 10).await.unwrap();
        let reply = page.iter().find(|row| row.id == "REPLY").unwrap();
        let quoted = reply
            .message
            .as_deref()
            .and_then(|message| message.extended_text_message.as_option())
            .and_then(|text| text.context_info.as_option())
            .and_then(|context| context.quoted_message.as_option())
            .and_then(|quoted| quoted.image_message.as_option())
            .expect("the quoted photo");
        assert_eq!(quoted.caption.as_deref(), Some("look"));
        assert_eq!(quoted.jpeg_thumbnail.is_none(), deleted);
    }
}
