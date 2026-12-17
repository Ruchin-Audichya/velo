//! Who the account muted on the status screen is a setting, not a read state.
//!
//! It arrives only as an app-state mutation, so the store has to keep it: the
//! status screen is rebuilt from messages that say nothing about muting.
#![allow(clippy::disallowed_methods)]
mod common;
use common::*;

#[tokio::test]
async fn a_status_mute_persists_and_names_both_identities_of_one_person() {
    let (db, store) = test_store().await;

    feed(&store, [status_mute_event(jid(PEER), true)]).await;
    assert_eq!(
        store.status_muted_authors().await.unwrap(),
        vec![PEER.to_string()]
    );

    // A setting, so it survives the process: nothing in the message rows says
    // who was muted, and a restart that forgot it put the contact straight
    // back in the list.
    let reopened = ChatStore::new(&db).await.unwrap();
    assert_eq!(
        reopened.status_muted_authors().await.unwrap(),
        vec![PEER.to_string()]
    );

    // The phone number and the LID are one person. Once that is known, an
    // update filed under either identity has to match the mute, including a
    // mute written before the pair was.
    add_lid_mapping(&db).await;
    let authors = store.status_muted_authors().await.unwrap();
    assert!(authors.contains(&PEER.to_string()), "{authors:?}");
    assert!(authors.contains(&PEER_LID.to_string()), "{authors:?}");

    // The same pair, for a caller that has one address and needs every wire
    // spelling a server-side write may be indexed under.
    let identities = store.chat_identities(PEER).await.unwrap();
    assert!(identities.contains(&PEER.to_string()), "{identities:?}");
    assert!(identities.contains(&PEER_LID.to_string()), "{identities:?}");

    // The same rule on the way out: unmuting under the other identity clears
    // the setting rather than leaving a row nothing reads.
    feed(&store, [status_mute_event(jid(PEER_LID), false)]).await;
    assert!(store.status_muted_authors().await.unwrap().is_empty());

    // And one person is one row, not one per identity.
    feed(&store, [status_mute_event(jid(PEER_LID), true)]).await;
    feed(&store, [status_mute_event(jid(PEER), true)]).await;
    let stored: i64 = db
        .shared()
        .read(|conn| {
            diesel::sql_query("SELECT count(*) AS n FROM status_mutes")
                .get_result::<Count>(conn)
                .map(|row| row.n)
                .map_err(db_err)
        })
        .await
        .unwrap();
    assert_eq!(stored, 1);

    // A resync replays mutations the store already holds, which is not news
    // and must not make the status screen reload.
    let mut changes = store.subscribe();
    feed(&store, [status_mute_event(jid(PEER), true)]).await;
    store.flush().await.unwrap();
    assert!(changes.try_recv().is_err());
}

/// The marker recording that a snapshot replay completed at least once:
/// unset on a fresh store, set once, and durable.
#[tokio::test]
async fn the_snapshot_marker_starts_unset_and_sticks() {
    let (db, store) = test_store().await;
    assert!(!store.status_mute_seeded().await.unwrap());

    store.mark_status_mute_seeded().await.unwrap();
    assert!(store.status_mute_seeded().await.unwrap());

    let reopened = ChatStore::new(&db).await.unwrap();
    assert!(reopened.status_mute_seeded().await.unwrap());
}

/// A replay that no longer sends a mute prunes it. This is the unmute path
/// for the common case: the phone unmuted while Velo was closed, or sent the
/// unmute as a bare removal that dispatched no event this store ever sees,
/// so absence from the snapshot is the only signal there is.
#[tokio::test]
async fn a_snapshot_replay_prunes_mutes_the_server_no_longer_sends() {
    let (_db, store) = test_store().await;
    feed(&store, [status_mute_event(jid(PEER), true)]).await;
    assert_eq!(
        store.status_muted_authors().await.unwrap(),
        vec![PEER.to_string()]
    );

    // Still sent by the replay: kept.
    store.begin_status_mute_snapshot().unwrap();
    feed(&store, [status_mute_event(jid(PEER), true)]).await;
    store.end_status_mute_snapshot().unwrap();
    store.flush().await.unwrap();
    assert_eq!(
        store.status_muted_authors().await.unwrap(),
        vec![PEER.to_string()]
    );

    // No longer sent: pruned, and the status chat is named for a reload.
    let mut changes = store.subscribe();
    store.begin_status_mute_snapshot().unwrap();
    store.end_status_mute_snapshot().unwrap();
    store.flush().await.unwrap();
    assert!(store.status_muted_authors().await.unwrap().is_empty());
    match tokio::time::timeout(Duration::from_secs(5), changes.recv()).await {
        Ok(Ok(StoreChange::Messages { chat })) => assert_eq!(chat, jid("status@broadcast")),
        other => panic!("expected the status chat reload, got {other:?}"),
    }

    // A mute that lands inside the window marked itself seen and survives
    // the prune that follows it. Dated after the prune that turned the prior
    // row into a tombstone, because the newest decision wins.
    store.begin_status_mute_snapshot().unwrap();
    feed(
        &store,
        [status_mute_event_at(
            jid(PEER_LID),
            true,
            wacore::time::now_utc() + chrono::Duration::minutes(1),
        )],
    )
    .await;
    store.end_status_mute_snapshot().unwrap();
    store.flush().await.unwrap();
    assert_eq!(
        store.status_muted_authors().await.unwrap(),
        vec![PEER_LID.to_string()]
    );
}

/// Replaying app-state can deliver an older mute under one identity after a
/// newer unmute under the other. The decision order is what counts, not
/// arrival order, and the unmute has to leave a tombstone so the older mute
/// cannot put the contact back.
#[tokio::test]
async fn an_older_mute_cannot_overwrite_a_newer_unmute() {
    let (db, store) = test_store().await;
    add_lid_mapping(&db).await;

    feed(
        &store,
        [
            status_mute_event_at(jid(PEER_LID), false, ts(1_700_000_200)),
            status_mute_event_at(jid(PEER), true, ts(1_700_000_100)),
        ],
    )
    .await;
    assert!(store.status_muted_authors().await.unwrap().is_empty());

    // The tombstone survives a restart: a later replay of the old mute,
    // before or after another sync, never resurrects it.
    let reopened = ChatStore::new(&db).await.unwrap();
    feed(
        &reopened,
        [status_mute_event_at(jid(PEER), true, ts(1_700_000_150))],
    )
    .await;
    assert!(reopened.status_muted_authors().await.unwrap().is_empty());
}

/// The opposite ordering: a newer mute wins over an older unmute.
#[tokio::test]
async fn a_newer_mute_overwrites_an_older_unmute() {
    let (db, store) = test_store().await;
    add_lid_mapping(&db).await;

    feed(
        &store,
        [
            status_mute_event_at(jid(PEER), false, ts(1_700_000_100)),
            status_mute_event_at(jid(PEER_LID), true, ts(1_700_000_200)),
        ],
    )
    .await;
    let authors = store.status_muted_authors().await.unwrap();
    assert_eq!(authors.len(), 2, "{authors:?}");
    assert!(authors.contains(&PEER.to_string()), "{authors:?}");
    assert!(authors.contains(&PEER_LID.to_string()), "{authors:?}");
}

/// A carried action timestamp is the decision time; the event's fallback
/// timestamp is not. A replay whose fallback looks newer must not beat a
/// live mutation whose action timestamp is newer still.
#[tokio::test]
async fn the_action_timestamp_decides_which_mute_record_wins() {
    let (db, store) = test_store().await;
    add_lid_mapping(&db).await;

    feed(
        &store,
        [
            // Fallback timestamp looks newest, but the action itself is older.
            status_mute_decision(jid(PEER), true, ts(1_700_000_900), ts(1_700_000_100)),
            status_mute_decision(jid(PEER_LID), false, ts(1_700_000_150), ts(1_700_000_200)),
        ],
    )
    .await;
    assert!(store.status_muted_authors().await.unwrap().is_empty());
}

/// Snapshot pruning converts an unseen mute into an unmute tombstone rather
/// than deleting the row. The tombstone is durable and keeps a replay of the
/// old mute from resurrecting the contact.
#[tokio::test]
async fn a_pruned_mute_leaves_a_tombstone_that_rejects_the_old_mute() {
    let (db, store) = test_store().await;
    add_lid_mapping(&db).await;
    feed(
        &store,
        [status_mute_event_at(jid(PEER), true, ts(1_700_000_100))],
    )
    .await;

    store.begin_status_mute_snapshot().unwrap();
    store.end_status_mute_snapshot().unwrap();
    store.flush().await.unwrap();
    assert!(store.status_muted_authors().await.unwrap().is_empty());

    // The old mute is replayed after the prune and must stay ignored, even
    // after a restart.
    let reopened = ChatStore::new(&db).await.unwrap();
    feed(
        &reopened,
        [status_mute_event_at(jid(PEER_LID), true, ts(1_700_000_100))],
    )
    .await;
    assert!(reopened.status_muted_authors().await.unwrap().is_empty());

    // A fresh mute with a newer decision still works.
    feed(
        &reopened,
        [status_mute_event_at(
            jid(PEER),
            true,
            wacore::time::now_utc() + chrono::Duration::minutes(1),
        )],
    )
    .await;
    let authors = reopened.status_muted_authors().await.unwrap();
    assert_eq!(authors.len(), 2, "{authors:?}");
    assert!(authors.contains(&PEER.to_string()), "{authors:?}");
    assert!(authors.contains(&PEER_LID.to_string()), "{authors:?}");
}

/// An open window is not a delete. A replay that dies between its halves
/// leaves every row unseen, and the store has to keep them: the retry opens
/// the window again over the same rows, so a dropped connection costs one
/// attempt and never the list.
#[tokio::test]
async fn an_unclosed_snapshot_window_deletes_nothing() {
    let (_db, store) = test_store().await;
    feed(&store, [status_mute_event(jid(PEER), true)]).await;

    store.begin_status_mute_snapshot().unwrap();
    store.flush().await.unwrap();
    assert_eq!(
        store.status_muted_authors().await.unwrap(),
        vec![PEER.to_string()],
        "opening the window marks the rows unseen; it drops nothing"
    );

    // The retry re-opens the window over those rows and sends the mute
    // again, which is exactly what the first attempt was trying to do.
    store.begin_status_mute_snapshot().unwrap();
    feed(&store, [status_mute_event(jid(PEER), true)]).await;
    store.end_status_mute_snapshot().unwrap();
    store.flush().await.unwrap();
    assert_eq!(
        store.status_muted_authors().await.unwrap(),
        vec![PEER.to_string()]
    );
}

/// The device store wraps each sync key in a small proto; the material the
/// session expands for MAC matching is its first field.
#[tokio::test]
async fn sync_key_materials_come_out_of_their_proto_wrapper() {
    let (db, store) = test_store().await;
    let mut blob = vec![0x0A, 32];
    blob.extend_from_slice(&[7u8; 32]);
    blob.extend_from_slice(&[0x12, 0x02, 1, 2]);
    let device = store.device_id();
    db.shared()
        .run(move |conn| {
            diesel::sql_query(
                "INSERT INTO app_state_keys (key_id, key_data, device_id) VALUES (?, ?, ?)",
            )
            .bind::<diesel::sql_types::Binary, _>(vec![9u8; 4])
            .bind::<diesel::sql_types::Binary, _>(blob)
            .bind::<diesel::sql_types::Integer, _>(device)
            .execute(conn)
            .map(|_| ())
            .map_err(db_err)
        })
        .await
        .unwrap();
    assert_eq!(
        store.app_state_sync_key_materials().await.unwrap(),
        vec![vec![7u8; 32]]
    );
}

#[derive(diesel::QueryableByName)]
struct Count {
    #[diesel(sql_type = diesel::sql_types::BigInt)]
    n: i64,
}
