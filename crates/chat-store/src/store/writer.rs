//! The writer task: the one place this crate writes from.
//!
//! Every write funnels through the queue drained here — one transaction per
//! drained batch — so event order is preserved and a fan-in burst does not pay
//! a commit per event. The per-event work lives in the sibling modules; this
//! one owns the loop, its batching and barrier rules, and the post-commit
//! invalidation fan-out.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use diesel::prelude::*;
use log::warn;
use tokio::sync::{broadcast, mpsc};
use wacore::time::Instant;
use wacore_binary::{Jid, JidExt as _};
use waproto::whatsapp as wa;
use whatsapp_rust_sqlite_storage::{CommitBarrierError, SharedSqlite};

use crate::error::db_err;
use crate::schema;
use crate::store::ack::{
    AckApplied, DeferredAcks, apply_server_ack_with_operations, lock_deferred_acks,
};
use crate::store::chat_rows::{ChatBump, bump_chat};
use crate::store::edit::apply_edit;
use crate::store::event::apply_event;
use crate::store::message_identity::authors_match;
use crate::store::message_rows::{NewMessage, StoredRow, insert_message, message_row};
use crate::store::reaction::{Sticker, apply_reaction, apply_sticker_reaction};
use crate::store::revoke::apply_revoke;
use crate::store::{BarrierOutcome, QueuedWrite, WriterMsg};
use crate::types::StoreChange;

/// Max events applied per transaction. Bounds transaction size during
/// offline-drain bursts; the writer loops immediately for the remainder.
const BATCH_MAX: usize = 128;

/// Chats/contacts touched by a batch, accumulated for post-commit invalidation.
#[derive(Clone, Default)]
pub(crate) struct ChangeSet {
    pub(crate) removed_chats: BTreeSet<String>,
    pub(crate) chats: bool,
    pub(crate) contacts: bool,
    pub(crate) message_chats: BTreeSet<String>,
    pub(crate) retained_offline_receipts: bool,
    pub(crate) pending_receipt_chats: BTreeSet<String>,
    pub(crate) pending_audio_chats: BTreeSet<String>,
    /// Our group messages somebody's receipt was filed for, by chat.
    pub(crate) group_receipts: BTreeMap<String, BTreeSet<String>>,
    /// Groups whose member list or recorded joins and leaves changed.
    pub(crate) group_members: BTreeSet<String>,
}

impl ChangeSet {
    pub(crate) fn group_receipt(&mut self, chat: &str, msg_id: &str) {
        self.group_receipts
            .entry(chat.to_string())
            .or_default()
            .insert(msg_id.to_string());
    }
}

pub(super) async fn writer_loop(
    db: SharedSqlite,
    device_id: i32,
    mut rx: mpsc::UnboundedReceiver<QueuedWrite>,
    changes: broadcast::Sender<StoreChange>,
) {
    let deferred = Arc::new(std::sync::Mutex::new(DeferredAcks::default()));
    let mut pending = VecDeque::new();
    let mut paused = false;
    let mut pending_error = None;
    let unreceived = Arc::new(std::sync::Mutex::new(None));
    let mut next = None;
    let mut recovery = Recovery::default();
    // Once for as long as Velo runs: it reads every message there is.
    let mut repaired = false;
    loop {
        let queued = match next.take() {
            Some(queued) => queued,
            // Paused with writes held: wait for traffic, but not forever. A
            // lock or transient storage error that has cleared would
            // otherwise leave incoming messages uncommitted until something
            // happened to flush, so the writer retries on its own, backing
            // off. The time to try is fixed when the wait begins: counting
            // it again after every arrival would let a busy account keep the
            // writer paused for good.
            None if paused && !pending.is_empty() => {
                match velo_platform::with_timeout(rx.recv(), recovery.left(pending.len())).await {
                    Some(Some(queued)) => queued,
                    Some(None) => break,
                    None => {
                        recovery.tried();
                        if recovery.damaged && !repaired {
                            repaired = true;
                            repair(&db).await;
                        }
                        let result = if recovery.salvages(pending.len()) {
                            salvage(
                                &db,
                                device_id,
                                &mut pending,
                                &changes,
                                &deferred,
                                &mut pending_error,
                            )
                            .await
                        } else {
                            drain_pending(&db, device_id, &mut pending, &changes, &deferred).await
                        };
                        match result {
                            Ok(()) => {
                                log::info!(
                                    "chat-store: writer recovered after {} retries",
                                    recovery.attempts
                                );
                                paused = false;
                                recovery = Recovery::default();
                            }
                            Err(error) => {
                                recovery.saw(&error);
                                if recovery.attempts == Recovery::REPORT {
                                    log::error!(
                                        "chat-store: writes still failing after {} automatic \
                                         retries; the store needs attention: {error}",
                                        recovery.attempts
                                    );
                                }
                            }
                        }
                        continue;
                    }
                }
            }
            None => match rx.recv().await {
                Some(queued) => queued,
                None => break,
            },
        };
        let stopping = matches!(&queued.message, WriterMsg::Stop(_));
        let write_loss = queued.write_loss;
        match queued.message {
            WriterMsg::Flush(done) | WriterMsg::Stop(done) => {
                // Stop and flush use the same result, but stop also releases
                // every retained payload and the database before answering.
                let result = drain_pending(&db, device_id, &mut pending, &changes, &deferred).await;
                paused = result.is_err();
                if !paused {
                    recovery = Recovery::default();
                }
                if let Err(error) = result {
                    recovery.saw(&error);
                    pending_error.get_or_insert(error);
                }
                if !paused && let Err(error) = db.run(|_| Ok(())).await {
                    pending_error
                        .get_or_insert_with(|| format!("backend durability barrier: {error:?}"));
                }
                if write_loss {
                    pending_error.get_or_insert_with(|| {
                        "writer admission overflow: one or more writes were not accepted".into()
                    });
                }
                let ack_loss = lock_deferred_acks(&deferred).take_admission_failure();
                if ack_loss {
                    let loss = "unmatched ACK capacity exceeded: one or more incoming acknowledgements could not be retained";
                    pending_error = Some(match pending_error.take() {
                        Some(error) => format!("{error}; {loss}"),
                        None => loss.to_owned(),
                    });
                }
                let outcome = BarrierOutcome::publish(
                    pending_error.take(),
                    write_loss,
                    ack_loss,
                    &unreceived,
                );
                if stopping {
                    rx.close();
                    drop(pending);
                    drop(rx);
                    drop(db);
                    let _ = done.send(outcome);
                    return;
                }
                let _ = done.send(outcome);
            }
            WriterMsg::InboundDurability { event, done } => {
                // The hook is isolated on both sides: a poison inbound cannot
                // roll back earlier local writes, and failure to persist those
                // writes cannot be hidden by a successful inbound callback.
                let result = if paused && !pending.is_empty() {
                    Err(format!(
                        "writer suspended with {} retained writes; flush to retry",
                        pending.len()
                    ))
                } else {
                    drain_pending(&db, device_id, &mut pending, &changes, &deferred).await
                };
                paused = result.is_err();
                if let Err(error) = &result {
                    recovery.saw(error);
                }
                let result = match result {
                    Ok(()) => {
                        let batch = Arc::new(vec![QueuedWrite {
                            message: WriterMsg::Event(event),
                            write_loss: false,
                            _permit: queued._permit,
                        }]);
                        attempt_batch(&db, device_id, &batch, &changes, &deferred)
                            .await
                            .map_err(|(error, _committed)| error)
                    }
                    Err(error) => Err(error),
                };
                if let Err(error) = &result {
                    pending_error.get_or_insert_with(|| error.clone());
                }
                let _ = done.send(result);
            }
            message => {
                pending.push_back(QueuedWrite {
                    message,
                    write_loss: false,
                    _permit: queued._permit,
                });
                while pending.len() < BATCH_MAX {
                    match rx.try_recv() {
                        Ok(queued)
                            if !matches!(
                                queued.message,
                                WriterMsg::Flush(_)
                                    | WriterMsg::Stop(_)
                                    | WriterMsg::InboundDurability { .. }
                            ) =>
                        {
                            pending.push_back(queued);
                        }
                        Ok(queued) => {
                            next = Some(queued);
                            break;
                        }
                        Err(_) => break,
                    }
                }
                // Once attempts are exhausted, new traffic does not keep
                // retrying a poison write. Only an explicit barrier retries.
                if !paused
                    && let Err(error) =
                        drain_pending(&db, device_id, &mut pending, &changes, &deferred).await
                {
                    paused = true;
                    recovery.saw(&error);
                    pending_error.get_or_insert(error);
                }
            }
        }
    }
    if !pending.is_empty() {
        log::error!(
            "chat-store: writer dropped with {} uncommitted writes",
            pending.len()
        );
    }
}

/// The writer's own retries while it is paused on held writes.
#[derive(Default)]
struct Recovery {
    attempts: u32,
    due: Option<Instant>,
    /// What went wrong looks like damage in the file.
    damaged: bool,
}

impl Recovery {
    /// About eight minutes in, the log says that the store needs attention.
    const REPORT: u32 = 12;

    /// Whole retries before the held writes are taken one by one.
    const WHOLE: u32 = 3;

    /// Held writes that no longer wait their turn. Past this many, the queue
    /// is on its way to refusing what the person writes.
    const CROWDED: usize = super::WRITE_QUEUE_CAPACITY / 4;

    /// 1 s, doubling, capped at a minute.
    fn delay(&self) -> Duration {
        Duration::from_secs((1u64 << self.attempts.min(6)).min(60))
    }

    /// What is left of the wait before the next retry.
    fn left(&mut self, held: usize) -> Duration {
        let now = Instant::now();
        let due = *self.due.get_or_insert(now + self.delay());
        if held >= Self::CROWDED && self.attempts < Self::WHOLE {
            return Duration::ZERO;
        }
        due.saturating_duration_since(now)
    }

    fn saw(&mut self, error: &str) {
        self.damaged |= is_damage(error);
    }

    fn tried(&mut self) {
        self.attempts += 1;
        self.due = None;
    }

    /// Whether to stop waiting for all of it to work at once.
    fn salvages(&self, held: usize) -> bool {
        self.attempts > Self::WHOLE || held >= Self::CROWDED
    }
}

/// Whether the error is about the write itself and not about the file it goes
/// to. A lock, a full disk or a damaged file fails every write, and none of
/// them may be given up for it.
fn is_about_the_write(error: &str) -> bool {
    const ABOUT_THE_FILE: &[&str] = &[
        "locked",
        "busy",
        "disk i/o",
        "disk is full",
        "readonly",
        "malformed",
        "corrupt",
        "not a database",
        "unable to open",
        "out of memory",
        "interrupted",
        "no such",
        NO_ONE_WRITE,
    ];
    let error = error.to_ascii_lowercase();
    !ABOUT_THE_FILE.iter().any(|words| error.contains(words))
}

/// What an error calls a failure outside of any one write.
const NO_ONE_WRITE: &str = "transaction or database task";

/// Whether something in the file cannot be right. The search index is mostly
/// written at the end of the transaction, so its damage is no write's fault,
/// and it is not always called damage: "constraint failed" is another name.
fn is_damage(error: &str) -> bool {
    crate::error::is_damage(error)
        || (error.contains(NO_ONE_WRITE) && error.contains("constraint failed"))
}

/// Build again what the messages themselves can give back: the search index,
/// and the indexes of the tables.
///
/// The search index is in the same file, and every new message goes through
/// it. Damage to it alone refused every write for good, also after a restart
/// or a new installation (#143). No message is touched here.
async fn repair(db: &SharedSqlite) {
    warn!("chat-store: the store is damaged; building its indexes again");
    #[cfg(feature = "search")]
    if let Err(error) = db
        .run(|conn| crate::fts::rebuild_fts(conn).map_err(db_err))
        .await
    {
        warn!("chat-store: the search index could not be built again: {error:?}");
    }
    if let Err(error) = db
        .run(|conn| {
            diesel::sql_query("REINDEX")
                .execute(conn)
                .map(|_| ())
                .map_err(db_err)
        })
        .await
    {
        warn!("chat-store: the table indexes could not be built again: {error:?}");
    }
}

/// Save every held write that can be saved, and give up those that cannot.
///
/// One write the database refuses used to hold back everything behind it: new
/// messages stopped being saved, the queue filled, and from then on nothing
/// could be sent either (#143, and probably #38). Losing that one write is
/// the smaller harm. It is still reported by the next barrier and in the log.
async fn salvage(
    db: &SharedSqlite,
    device_id: i32,
    pending: &mut VecDeque<QueuedWrite>,
    changes: &broadcast::Sender<StoreChange>,
    deferred: &Arc<std::sync::Mutex<DeferredAcks>>,
    pending_error: &mut Option<String>,
) -> std::result::Result<(), String> {
    /// Refusals in a row, with nothing saved, that mean the trouble is wider.
    const NOTHING_WORKS: usize = 4;
    let mut saved = false;
    let mut refused: Vec<(QueuedWrite, String)> = Vec::new();
    // Halves of a failing batch, first half on top, so order is kept.
    let mut parts: Vec<Vec<QueuedWrite>> = Vec::new();
    let outcome = loop {
        let part = match parts.pop() {
            Some(part) => part,
            None if pending.is_empty() => break Ok(()),
            None => pending.drain(..pending.len().min(BATCH_MAX)).collect(),
        };
        let batch = Arc::new(part);
        let Err((error, committed)) = attempt_batch(db, device_id, &batch, changes, deferred).await
        else {
            saved = true;
            continue;
        };
        if committed {
            break Err(error);
        }
        let mut part =
            Arc::try_unwrap(batch).unwrap_or_else(|_| unreachable!("completed writer batch"));
        if !is_about_the_write(&error) {
            parts.push(part);
            break Err(error);
        }
        if part.len() > 1 {
            let second = part.split_off(part.len() / 2);
            parts.push(second);
            parts.push(part);
            continue;
        }
        refused.extend(part.pop().map(|write| (write, error.clone())));
        if !saved && refused.len() >= NOTHING_WORKS {
            break Err(error);
        }
    };
    for part in parts {
        for queued in part.into_iter().rev() {
            pending.push_front(queued);
        }
    }
    if outcome.is_err() && !saved {
        for (queued, _) in refused.into_iter().rev() {
            pending.push_front(queued);
        }
        return outcome;
    }
    for (_, error) in refused {
        log::error!("chat-store: gave up one write so the rest could be saved: {error}");
        pending_error.get_or_insert(error);
    }
    outcome
}

async fn drain_pending(
    db: &SharedSqlite,
    device_id: i32,
    pending: &mut VecDeque<QueuedWrite>,
    changes: &broadcast::Sender<StoreChange>,
    deferred: &Arc<std::sync::Mutex<DeferredAcks>>,
) -> std::result::Result<(), String> {
    while !pending.is_empty() {
        let batch = Arc::new(
            pending
                .drain(..pending.len().min(BATCH_MAX))
                .collect::<Vec<_>>(),
        );
        if let Err((error, committed)) =
            attempt_batch(db, device_id, &batch, changes, deferred).await
        {
            if !committed {
                // The blocking closure has completed, so this is the sole owner.
                let batch = Arc::try_unwrap(batch)
                    .unwrap_or_else(|_| unreachable!("completed writer batch"));
                for queued in batch.into_iter().rev() {
                    pending.push_front(queued);
                }
            }
            return Err(error);
        }
    }
    Ok(())
}

/// Bounded retries of rolled-back transactions. A post-commit failure never
/// replays the SQL. The queue holds each payload and its admission permit until
/// commit, so retention cannot grow beyond the write admission budget.
async fn attempt_batch(
    db: &SharedSqlite,
    device_id: i32,
    batch: &Arc<Vec<QueuedWrite>>,
    changes: &broadcast::Sender<StoreChange>,
    deferred: &Arc<std::sync::Mutex<DeferredAcks>>,
) -> std::result::Result<(), (String, bool)> {
    const ATTEMPTS: usize = 3;
    for attempt in 0..ATTEMPTS {
        let pre_batch = {
            let mut acks = lock_deferred_acks(deferred);
            acks.begin_batch();
            acks.clone()
        };
        let shared = Arc::clone(deferred);
        let input = Arc::clone(batch);
        let committed_changes = Arc::new(std::sync::Mutex::new((None, None)));
        let committed_changes_for_db = Arc::clone(&committed_changes);
        let result = db
            .run(move |conn| {
                let mut acks = lock_deferred_acks(&shared);
                let result = conn.transaction(|conn| {
                    let mut cs = ChangeSet::default();
                    for queued in input.iter() {
                        if let Err(error) =
                            apply_writer_msg(conn, device_id, &queued.message, &mut cs, &mut acks)
                        {
                            committed_changes_for_db
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .1 = Some(write_description(&queued.message));
                            return Err(error);
                        }
                    }
                    if (!cs.pending_receipt_chats.is_empty() || !cs.message_chats.is_empty())
                        && super::offline_receipts::has_pending(conn, device_id)?
                    {
                        let chats: Vec<_> = cs
                            .message_chats
                            .union(&cs.pending_receipt_chats)
                            .cloned()
                            .collect();
                        for chat in chats {
                            aside(conn, "receipts", |conn| {
                                super::offline_receipts::apply(conn, device_id, &chat, &mut cs)
                            })?;
                        }
                    }
                    if cs.retained_offline_receipts {
                        super::offline_receipts::prune(conn, device_id)?;
                    }
                    for chat in std::mem::take(&mut cs.group_members) {
                        aside(conn, "group ticks", |conn| {
                            super::group_ticks::settle(conn, device_id, &chat, None, &mut cs)
                        })?;
                    }
                    for (chat, ids) in std::mem::take(&mut cs.group_receipts) {
                        aside(conn, "group ticks", |conn| {
                            super::group_ticks::settle(conn, device_id, &chat, Some(&ids), &mut cs)
                        })?;
                    }
                    if !cs.pending_audio_chats.is_empty()
                        || (!cs.message_chats.is_empty()
                            && super::audio_played::has_pending(conn, device_id)?)
                    {
                        let played_chats: Vec<_> = cs
                            .message_chats
                            .union(&cs.pending_audio_chats)
                            .cloned()
                            .collect();
                        for chat in played_chats {
                            aside(conn, "played marks", |conn| {
                                super::audio_played::apply(conn, device_id, &chat, &mut cs)
                            })?;
                        }
                    }
                    Ok(cs)
                });
                result
                    .map(|cs| {
                        committed_changes_for_db
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .0 = Some(cs);
                    })
                    .map_err(db_err)
            })
            .await;
        let (cs, failed_write) = std::mem::take(
            &mut *committed_changes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        let committed = cs.is_some();
        if let Some(cs) = cs {
            emit_changes(changes, cs);
        }
        match result {
            Ok(()) => {
                lock_deferred_acks(deferred).committed();
                return Ok(());
            }
            Err(error) if committed || is_commit_barrier_error(&error) => {
                lock_deferred_acks(deferred).committed();
                warn!("chat-store: post-commit durability barrier failed: {error}");
                return Err((error.to_string(), true));
            }
            Err(error) => {
                // All input is retained, including ACK/operation registrations.
                // Restore exactly, then replay input once. Folding additions
                // back as well would duplicate them on every failed attempt.
                *lock_deferred_acks(deferred) = pre_batch;
                if attempt + 1 == ATTEMPTS {
                    let error = format!(
                        "retained {} writes after {ATTEMPTS} attempts; failed {}: {error:?}",
                        batch.len(),
                        failed_write.as_deref().unwrap_or(NO_ONE_WRITE)
                    );
                    warn!("chat-store: {error}");
                    return Err((error, false));
                }
                velo_platform::sleep(Duration::from_millis(25 << attempt)).await;
            }
        }
    }
    unreachable!("bounded attempts return an outcome")
}

/// Do what follows from the writes of a batch, without holding them to it.
///
/// Ticks and played marks are worked out from what waits in the store. One
/// that cannot be saved would fail again with every new message of its chat,
/// and with it the message.
fn aside(
    conn: &mut SqliteConnection,
    what: &str,
    work: impl FnOnce(&mut SqliteConnection) -> QueryResult<()>,
) -> QueryResult<()> {
    match conn.transaction(work) {
        Err(error) if is_about_the_write(&format!("{error:?}")) => {
            log::error!("chat-store: could not bring {what} up to date: {error:?}");
            Ok(())
        }
        result => result,
    }
}

/// For the log and for errors: never whose chat it was.
fn write_description(message: &WriterMsg) -> String {
    match message {
        WriterMsg::Outgoing { msg_id, .. } => format!("outgoing {msg_id:?}"),
        WriterMsg::Edit { target_id, .. } => format!("edit {target_id:?}"),
        WriterMsg::Revoke { target_id, .. } => format!("revoke {target_id:?}"),
        WriterMsg::Reaction { target_id, .. } => format!("reaction {target_id:?}"),
        WriterMsg::SendFailed { msg_id, .. } => format!("send failure {msg_id:?}"),
        WriterMsg::Event(event) | WriterMsg::InboundDurability { event, .. } => {
            if let Some(batch) = event.as_messages() {
                format!(
                    "message event {:?}",
                    batch.messages.first().map(|message| &message.info.id)
                )
            } else {
                "non-message event".into()
            }
        }
        _ => "metadata write".into(),
    }
}

fn is_commit_barrier_error(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut source = Some(error);
    while let Some(current) = source {
        if current.downcast_ref::<CommitBarrierError>().is_some() {
            return true;
        }
        source = current.source();
    }
    false
}

fn emit_changes(changes: &broadcast::Sender<StoreChange>, cs: ChangeSet) {
    for jid in cs.removed_chats {
        let _ = changes.send(StoreChange::ChatRemoved { jid });
    }
    if cs.chats {
        let _ = changes.send(StoreChange::Chats);
    }
    if cs.contacts {
        let _ = changes.send(StoreChange::Contacts);
    }
    for chat in cs.message_chats {
        if let Ok(jid) = Jid::from_str(&chat) {
            let _ = changes.send(StoreChange::Messages { chat: jid });
        }
    }
}

fn apply_writer_msg(
    conn: &mut SqliteConnection,
    device_id: i32,
    msg: &WriterMsg,
    cs: &mut ChangeSet,
    deferred: &mut DeferredAcks,
) -> QueryResult<()> {
    match msg {
        WriterMsg::Event(event) => apply_event(conn, device_id, event, cs, deferred),
        WriterMsg::Operation { chat, operation_id } => deferred.record_operation(
            conn,
            device_id,
            &chat.to_string(),
            operation_id,
            velo_core::clock::now_utc().timestamp_millis(),
        ),
        WriterMsg::InboundDurability { event, .. } => {
            apply_event(conn, device_id, event, cs, deferred)
        }
        WriterMsg::Reconcile(chat) => {
            let wire = chat.to_string();
            let aliases = crate::lid::chat_key_candidates(conn, device_id, &wire)?;
            let Some(mut survivor) = aliases.first().cloned() else {
                return Ok(());
            };
            // Reconcile populated keys even when every other alias is empty:
            // merge_split_chat is intentionally a no-op for an empty source,
            // and must not be the only path that cleans one-key legacy rows.
            for alias in &aliases {
                crate::store::message_identity::reconcile_chat(conn, device_id, alias, cs)?;
            }
            for alias in aliases.iter().skip(1) {
                survivor = crate::lid::merge_split_chat(conn, device_id, &survivor, alias, cs)?;
            }
            Ok(())
        }
        WriterMsg::SharedHistoryAttempt(bundle) => {
            super::shared_history::attempted(conn, device_id, bundle)
        }
        WriterMsg::SharedHistory { bundle, history } => {
            super::shared_history::apply(conn, device_id, bundle, history.as_ref(), cs)
        }
        WriterMsg::ReconcileAll => {
            crate::store::message_identity::reconcile_all(conn, device_id, cs)?;
            crate::lid::reconcile_known_chats(conn, device_id, cs)?;
            crate::store::message_identity::mark_mapping_repair_current(conn, device_id)
        }
        WriterMsg::ReconcileMappings(mappings) => {
            crate::store::message_identity::reconcile_mappings(conn, device_id, mappings, cs)?;
            // Learning an alias can make evidence answerable even when there
            // is only one chat and no message row needed identity repair.
            for (lid, pn) in mappings {
                cs.pending_receipt_chats
                    .insert(Jid::new(lid.clone(), wacore_binary::Server::Lid).to_string());
                cs.pending_receipt_chats
                    .insert(Jid::new(pn.clone(), wacore_binary::Server::Pn).to_string());
            }
            Ok(())
        }
        WriterMsg::Outgoing {
            chat,
            msg_id,
            proto,
            kind,
            text,
            timestamp_ms,
        } => {
            let chat_str = route_chat(conn, device_id, chat.to_string(), cs)?;
            // Same compaction as inbound (a reply sent from here embeds the
            // parent the same way); undecodable input is kept as-is.
            let (proto_bytes, proto_codec) =
                crate::storage_proto::compact_encoded_proto(conn, device_id, &chat_str, proto)?;
            let stored = insert_message(
                conn,
                device_id,
                NewMessage {
                    chat_jid: &chat_str,
                    msg_id,
                    sender_jid: "",
                    from_me: true,
                    timestamp_ms: *timestamp_ms,
                    kind,
                    text: text.as_deref(),
                    proto: Some(&proto_bytes),
                    proto_codec,
                    status: wa::web_message_info::Status::PENDING as i32,
                    history_status: None,
                    starred: false,
                    overwrite: true,
                },
                cs,
            )?;
            if stored != StoredRow::Skipped {
                bump_chat(
                    conn,
                    device_id,
                    &chat_str,
                    ChatBump {
                        msg_id,
                        ts_ms: *timestamp_ms,
                        preview: text.as_deref(),
                        kind: Some(kind),
                        unread_delta: 0,
                    },
                )?;
                // The affected chat is published below, including new chats.
                // A send does not require rehydrating the entire list.
                // The row this send's ack was waiting for now exists. Applying
                // it here also corrects the optimistic timestamp we just wrote
                // to the server's, before anything renders the row.
                while let Some(ack) = deferred.take_matching(
                    msg_id,
                    &chat_str,
                    velo_core::clock::now_utc().timestamp_millis(),
                ) {
                    if let AckApplied::Deferrable(_) =
                        apply_server_ack_with_operations(conn, device_id, &ack, cs, deferred)?
                    {
                        // The row exists, so this should not happen; say so rather
                        // than let the ack vanish the way it used to.
                        warn!(
                            target: "ChatStore/Ack",
                            "Held ack for {msg_id} matched no row even after its insert"
                        );
                    }
                }
            }
            cs.message_chats.insert(chat_str);
            Ok(())
        }
        WriterMsg::Edit {
            chat,
            target_id,
            proto,
            kind,
            text,
            timestamp_ms,
        } => {
            let chat_str = route_chat(conn, device_id, chat.to_string(), cs)?;
            if apply_edit(
                conn,
                device_id,
                &chat_str,
                target_id,
                "",
                true,
                text.as_deref(),
                kind,
                proto,
                *timestamp_ms,
                false,
                cs,
            )? {
                cs.chats = true;
            }
            cs.message_chats.insert(chat_str);
            Ok(())
        }
        WriterMsg::Revoke {
            chat,
            target_id,
            target_from_me,
            target_participant,
            timestamp_ms,
        } => {
            let chat_str = route_chat(conn, device_id, chat.to_string(), cs)?;
            if apply_revoke(
                conn,
                device_id,
                &chat_str,
                target_id,
                target_participant,
                *target_from_me,
                *timestamp_ms,
                true,
                false,
                cs,
            )? {
                cs.chats = true;
            }
            cs.message_chats.insert(chat_str);
            Ok(())
        }
        WriterMsg::Reaction {
            chat,
            target_id,
            target_from_me,
            target_participant,
            emoji,
            sticker,
            timestamp_ms,
        } => {
            let chat_str = route_chat(conn, device_id, chat.to_string(), cs)?;
            if !local_reaction_target_matches(
                conn,
                device_id,
                &chat_str,
                target_id,
                *target_from_me,
                target_participant.as_deref(),
            )? {
                return Ok(());
            }
            // Own reactors are stored as the empty JID, the same sentinel
            // used by history sync for key.from_me reactions.
            let own = "";
            let changed = match sticker {
                Some((id, proto)) => apply_sticker_reaction(
                    conn,
                    device_id,
                    &chat_str,
                    target_id,
                    own,
                    Sticker { id, proto },
                    *timestamp_ms,
                )?,
                None => apply_reaction(
                    conn,
                    device_id,
                    &chat_str,
                    target_id,
                    own,
                    emoji,
                    *timestamp_ms,
                )?,
            };
            if changed {
                cs.message_chats.insert(chat_str);
            }
            Ok(())
        }
        WriterMsg::MessagePin {
            chat,
            message,
            sender,
        } => {
            let chat = route_chat(conn, device_id, chat.to_string(), cs)?;
            if super::pins::apply(conn, device_id, &chat, message, sender, true, 0)? {
                cs.message_chats.insert(chat);
            }
            Ok(())
        }
        WriterMsg::ThreadReply {
            chat,
            msg_id,
            parent_id,
            body,
            timestamp_ms,
        } => {
            let chat = route_chat(conn, device_id, chat.to_string(), cs)?;
            super::thread_replies::apply(
                conn,
                device_id,
                &chat,
                &super::thread_replies::Reply {
                    id: msg_id,
                    parent_id,
                    sender: "",
                    from_me: true,
                    timestamp_ms: *timestamp_ms,
                    body,
                },
                cs,
            )?;
            Ok(())
        }
        WriterMsg::PollVote { chat, message } => {
            use crate::materialize::{MessageOp, classify};
            let MessageOp::PollVote {
                poll_id,
                payload,
                iv,
                sender_timestamp_ms,
            } = classify(message)
            else {
                return Ok(());
            };
            let chat = route_chat(conn, device_id, chat.to_string(), cs)?;
            if super::poll_vote::apply_sealed(
                conn,
                device_id,
                &chat,
                super::poll_vote::SealedVote {
                    poll_id: &poll_id,
                    payload: &payload,
                    iv: &iv,
                },
                "",
                true,
                sender_timestamp_ms.unwrap_or_else(wacore::time::now_millis),
            )? {
                cs.message_chats.insert(chat);
            }
            Ok(())
        }
        WriterMsg::Avatar {
            jid,
            picture_id,
            cache_key,
            seq,
        } => crate::store::avatar::upsert(conn, device_id, jid, picture_id, cache_key, *seq),
        WriterMsg::AvatarCleared { jid, seq } => {
            crate::store::avatar::delete(conn, device_id, jid, *seq)
        }
        WriterMsg::ChannelMutes { writes, expected } => {
            use diesel::prelude::*;
            use schema::chats::dsl;
            for (jid, muted) in writes {
                if !jid.ends_with("@newsletter") {
                    continue;
                }
                let current: Option<(Option<i64>, bool, i64)> = dsl::chats
                    .filter(dsl::device_id.eq(device_id).and(dsl::jid.eq(jid)))
                    .select((
                        dsl::muted_until,
                        dsl::mute_appstate_seen,
                        dsl::mute_revision,
                    ))
                    .first(conn)
                    .optional()?;
                let (stored, seen, revision) = current.unwrap_or((None, false, 0));
                if let Some(expected) = expected {
                    let before = expected.get(jid).copied();
                    // A row known at lookup time and deleted since then is
                    // different from a genuinely unseen subscribed channel.
                    if before.is_some() && current.is_none() {
                        continue;
                    }
                    if revision != before.unwrap_or(0) {
                        continue;
                    }
                }
                let next_revision = revision.checked_add(1).ok_or_else(|| {
                    diesel::result::Error::SerializationError("mute revision exhausted".into())
                })?;
                // A preference exists independently of message history. Persist
                // it now so the first inbound message observes the same policy.
                crate::store::chat_rows::ensure_preference_chat(conn, device_id, jid)?;
                let until = muted.then_some(i64::MAX);
                diesel::update(
                    dsl::chats.filter(dsl::device_id.eq(device_id).and(dsl::jid.eq(jid))),
                )
                .set((
                    dsl::muted_until.eq(until),
                    dsl::mute_appstate_seen.eq(true),
                    dsl::mute_revision.eq(next_revision),
                ))
                .execute(conn)?;
                if current.is_none() || stored != until || !seen {
                    cs.message_chats.insert(jid.clone());
                }
            }
            Ok(())
        }
        WriterMsg::StatusMuteSnapshot(begin) => {
            use schema::status_mutes::dsl;
            if *begin {
                // A snapshot replay is about to re-send every mute the
                // server still holds. Everything stored starts unseen; the
                // events it sends mark their rows again, and the closing
                // half turns what it did not send back into an unmute
                // tombstone — which is how an unmute that produced no event
                // at all lands.
                diesel::update(dsl::status_mutes.filter(dsl::device_id.eq(device_id)))
                    .set(dsl::in_snapshot.eq(0))
                    .execute(conn)?;
            } else {
                let removed = diesel::update(
                    dsl::status_mutes
                        .filter(dsl::device_id.eq(device_id))
                        .filter(dsl::in_snapshot.eq(0))
                        .filter(dsl::muted.ne(0)),
                )
                .set((
                    dsl::muted.eq(0),
                    dsl::decided_at_ms.eq(velo_core::clock::now_utc().timestamp_millis()),
                    dsl::in_snapshot.eq(1),
                ))
                .execute(conn)?;
                // Unmute tombstones are decisions too: they are kept, and
                // older mutes replaying over them stay ignored.
                diesel::update(
                    dsl::status_mutes
                        .filter(dsl::device_id.eq(device_id))
                        .filter(dsl::in_snapshot.eq(0)),
                )
                .set(dsl::in_snapshot.eq(1))
                .execute(conn)?;
                if removed > 0 {
                    cs.message_chats.insert("status@broadcast".to_string());
                }
            }
            Ok(())
        }
        WriterMsg::ChatNames(names) => {
            crate::store::chat_names::apply_chat_names(conn, device_id, names, cs)
        }
        WriterMsg::GroupJoined(group, at_ms) => {
            use schema::chats::dsl;
            let jid = group.to_string();
            cs.removed_chats.remove(&jid);
            crate::store::chat_rows::ensure_preference_chat(conn, device_id, &jid)?;
            let row = crate::store::chat_rows::chat_row(device_id, &jid);
            let joined = diesel::update(row.filter(dsl::last_message_ts.le(*at_ms)))
                .set(dsl::last_message_ts.eq(*at_ms))
                .execute(conn)?;
            if joined > 0 {
                crate::store::archive::decide(conn, device_id, &jid, false, *at_ms, cs)?;
            }
            cs.message_chats.insert(jid);
            Ok(())
        }
        WriterMsg::GroupMembersKnown(group) => {
            cs.group_members.insert(group.to_non_ad_string());
            Ok(())
        }
        WriterMsg::EnsureChat(chat) | WriterMsg::RestoreChannel(chat) => {
            if matches!(msg, WriterMsg::RestoreChannel(_)) && chat.is_newsletter() {
                cs.removed_chats.remove(&chat.to_string());
                use schema::pruned_channels::dsl;
                let key = dsl::device_id
                    .eq(device_id)
                    .and(dsl::jid.eq(chat.to_string()));
                diesel::delete(dsl::pruned_channels.filter(key)).execute(conn)?;
            }
            let chat = route_chat(conn, device_id, chat.to_string(), cs)?;
            if crate::store::chat_rows::ensure_preference_chat(conn, device_id, &chat)? {
                if matches!(msg, WriterMsg::RestoreChannel(_)) {
                    cs.chats = true;
                }
                cs.message_chats.insert(chat);
            }
            Ok(())
        }
        WriterMsg::PruneNewsletterChats(jids) => {
            use schema::chats::dsl;
            for jid in jids {
                if !jid.ends_with("@newsletter") {
                    continue;
                }
                use schema::pruned_channels::dsl as pruned;
                diesel::insert_into(pruned::pruned_channels)
                    .values((
                        pruned::device_id.eq(device_id),
                        pruned::jid.eq(jid.as_str()),
                    ))
                    .on_conflict_do_nothing()
                    .execute(conn)?;
                crate::store::chat_rows::delete_chat_rows(conn, device_id, jid, true, None)?;
                cs.removed_chats.insert(jid.clone());
                diesel::delete(
                    dsl::chats.filter(dsl::device_id.eq(device_id).and(dsl::jid.eq(jid.as_str()))),
                )
                .execute(conn)?;
                cs.chats = true;
                cs.message_chats.insert(jid.clone());
            }
            Ok(())
        }
        WriterMsg::GroupHierarchies(writes) => {
            crate::store::group_hierarchy::apply_group_hierarchies(conn, device_id, writes, cs)
        }
        WriterMsg::AudioPlayed {
            chat,
            message_id,
            sender,
            receipt_sent,
        } => {
            use schema::messages::dsl;
            let chat = route_chat(conn, device_id, chat.clone(), cs)?;
            let rows = super::message_identity::matching_rows(
                conn, device_id, &chat, message_id, false, sender,
            )?;
            for row in rows {
                let changed =
                    diesel::update(dsl::messages.filter(dsl::id.eq(row.id).and(dsl::status.lt(5))))
                        .set(dsl::status.eq(5))
                        .execute(conn)?;
                if *receipt_sent {
                    diesel::sql_query("INSERT OR IGNORE INTO audio_played_receipts (device_id, message_row_id) VALUES (?, ?)")
                        .bind::<diesel::sql_types::Integer,_>(device_id)
                        .bind::<diesel::sql_types::BigInt,_>(row.id).execute(conn)?;
                }
                if changed > 0 {
                    cs.message_chats.insert(chat.clone());
                }
            }
            Ok(())
        }
        WriterMsg::StatusWatched { chat, msg_ids } => {
            // Routed like every other write that targets a row. The broadcast
            // this is called with today routes to itself, but the method is
            // public and its doc names no restriction: a user chat given here
            // unrouted would write under the key half the reads do not look
            // at.
            let chat_str = route_chat(conn, device_id, chat.to_string(), cs)?;
            // Ours carry the peer's read tick in this column, so a local view
            // must not set it; and `< READ` is what keeps a second viewing —
            // or a played voice status — from moving anything backwards.
            let updated = diesel::update(
                schema::messages::table.filter(
                    schema::messages::device_id
                        .eq(device_id)
                        .and(schema::messages::chat_jid.eq(&chat_str))
                        .and(schema::messages::msg_id.eq_any(msg_ids.as_slice()))
                        .and(schema::messages::from_me.eq(false))
                        .and(
                            schema::messages::status.lt(wa::web_message_info::Status::READ as i32),
                        ),
                ),
            )
            .set(schema::messages::status.eq(wa::web_message_info::Status::READ as i32))
            .execute(conn)?;
            // A watched update is the row's own ack, and the chat's badge is
            // derived from rows: recount it here so the number moves in the
            // same breath as the ring. Unconditional because a receipt
            // replayed at launch can name rows that are already Read, and that
            // replay is the only thing that heals a counter stranded by a
            // build that wrote the ack without recounting.
            crate::store::read_state::recount_unread(conn, device_id, &chat_str, cs)?;
            // A view can name an update this store has not inserted yet: the
            // phone's receipt is replayed at launch, before history, and a
            // page can bring rows after the window already drew them. Kept as
            // pending evidence so the row is marked watched when it lands;
            // the batch consumes or prunes it.
            let now = velo_core::clock::now_utc().timestamp_millis();
            for id in msg_ids.as_slice() {
                let stored =
                    diesel::select(diesel::dsl::exists(message_row(device_id, &chat_str, id)))
                        .get_result::<bool>(conn)?;
                if stored {
                    continue;
                }
                super::offline_receipts::retain(
                    conn,
                    device_id,
                    &chat_str,
                    id,
                    "",
                    wa::web_message_info::Status::READ as i32,
                    now,
                )?;
                cs.retained_offline_receipts = true;
                cs.pending_receipt_chats.insert(chat_str.clone());
            }
            // Same rule as every other write here: an invalidation is a claim
            // that something changed, and re-watching an update changes
            // nothing.
            if updated > 0 {
                cs.message_chats.insert(chat_str);
            }
            Ok(())
        }
        WriterMsg::SendFailed { chat, msg_id } => {
            // The routing every other write that targets a row goes through.
            // The caller names the chat the send named, so a row written
            // under a peer's LID was looked for under their phone number:
            // nothing matched, nothing was invalidated, and the message sat
            // PENDING for the rest of the session — a spinner with no error
            // state and no retry.
            //
            // Routed by hand rather than through `route_chat`, which claims
            // the wire key up front: here the claim is owed only if a row
            // actually moved, and the common case is a failure that lost the
            // race to a positive ack and writes nothing at all.
            let wire = chat.to_string();
            let chat_str = crate::lid::route_chat_key(conn, device_id, &wire, cs)?;
            // Same guard as the nack path: a row past PENDING already got its
            // positive answer, so a late local failure must not regress it.
            let updated =
                diesel::update(message_row(device_id, &chat_str, msg_id).filter(
                    schema::messages::from_me.eq(true).and(
                        schema::messages::status.eq(wa::web_message_info::Status::PENDING as i32),
                    ),
                ))
                .set(schema::messages::status.eq(wa::web_message_info::Status::ERROR as i32))
                .execute(conn)?;
            // A no-op update (row already acked, or unknown id) must not
            // broadcast an invalidation and re-hydrate the UI for nothing.
            if updated > 0 {
                if chat_str != wire {
                    cs.message_chats.insert(wire);
                }
                cs.message_chats.insert(chat_str);
            }
            Ok(())
        }
        // Barriers, both: neither ever reaches a batch.
        WriterMsg::Flush(_) | WriterMsg::Stop(_) => Ok(()),
    }
}

/// Route a wire chat key to the key the thread's rows actually live under, and
/// claim the wire key as well when the two differ.
///
/// The claim is the half that is easy to forget: a window watching the peer
/// under the identity that addressed the traffic answers a `Messages`
/// invalidation for THAT key, so writing under the routed key and naming only
/// it leaves that window showing the thread as it was.
///
/// The claim is unconditional, which is the right trade for a path that
/// materializes a row — it has something to say by the time it gets here. A
/// path whose common case writes nothing wants the claim held back until it
/// does, and routes by hand instead; `SendFailed` is that case and says so.
pub(super) fn route_chat(
    conn: &mut SqliteConnection,
    device_id: i32,
    wire: String,
    cs: &mut ChangeSet,
) -> QueryResult<String> {
    let routed = crate::lid::route_chat_key(conn, device_id, &wire, cs)?;
    if routed != wire {
        cs.message_chats.insert(wire);
    }
    Ok(routed)
}

/// Match the full target identity, not just its sender-chosen id. Device
/// suffixes and known PN/LID aliases normalize before participant comparison.
fn local_reaction_target_matches(
    conn: &mut SqliteConnection,
    device_id: i32,
    chat: &str,
    target_id: &str,
    target_from_me: bool,
    target_participant: Option<&str>,
) -> QueryResult<bool> {
    let target: Option<(bool, String)> = message_row(device_id, chat, target_id)
        .select((schema::messages::from_me, schema::messages::sender_jid))
        .first(conn)
        .optional()?;
    let Some((stored_from_me, stored_sender)) = target else {
        return Ok(false);
    };
    let Some(participant) = target_participant else {
        if target_from_me {
            return Ok(stored_from_me);
        }
        let needs_participant = Jid::from_str(chat).is_ok_and(|jid| {
            jid.is_group() || jid.is_status_broadcast() || jid.is_broadcast_list()
        });
        return Ok(stored_from_me == target_from_me && !needs_participant);
    };
    authors_match(
        conn,
        device_id,
        stored_from_me,
        &stored_sender,
        target_from_me,
        participant,
    )
}
