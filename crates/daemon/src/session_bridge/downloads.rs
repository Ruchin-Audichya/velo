//! One download per account content key and cache epoch, with bounded waiters.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::oneshot;
use velo_ipc::{DaemonMessage, ProtocolError, RequestId};

struct Waiter {
    result: oneshot::Sender<Answer>,
    report: Option<(RequestId, tokio::sync::mpsc::WeakSender<String>)>,
}

#[derive(Default)]
struct Subscribers {
    generation: Arc<()>,
    readers: Vec<Waiter>,
}

type Answer = Result<String, ProtocolError>;
type Key = (String, usize);

#[derive(Default)]
struct Pending {
    entries: HashMap<Key, Subscribers>,
    waiting: usize,
}

#[derive(Clone, Default)]
pub(super) struct Downloads(Arc<Mutex<Pending>>);

pub(super) struct Flight {
    pending: Downloads,
    key: Key,
    generation: Arc<()>,
    finished: bool,
}

impl Downloads {
    #[cfg(test)]
    fn subscribe(
        &self,
        key: String,
        epoch: usize,
    ) -> Option<(oneshot::Receiver<Answer>, Option<Flight>)> {
        self.subscribe_reporting(key, epoch, None)
    }

    pub(super) fn subscribe_reporting(
        &self,
        key: String,
        epoch: usize,
        report: Option<(RequestId, &super::Outbox)>,
    ) -> Option<(oneshot::Receiver<Answer>, Option<Flight>)> {
        let mut pending = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if pending.waiting >= super::MAX_IN_FLIGHT {
            return None;
        }
        let key = (key, epoch);
        let (send, receive) = oneshot::channel();
        let subscribers = pending.entries.entry(key.clone()).or_default();
        let owner = subscribers.readers.is_empty().then(|| Flight {
            pending: self.clone(),
            key,
            generation: subscribers.generation.clone(),
            finished: false,
        });
        subscribers.readers.push(Waiter {
            result: send,
            report: report.map(|(id, outbox)| (id, outbox.downgrade())),
        });
        pending.waiting += 1;
        Some((receive, owner))
    }
}

impl Flight {
    /// Never block the downloader or queue a task for a slow observer.
    /// Replies remain private to the requesting connection and request id.
    pub(super) fn reporter(&self) -> Box<dyn Fn(u32, u64) + Send> {
        let pending = self.pending.clone();
        let key = self.key.clone();
        let generation = self.generation.clone();
        Box::new(move |attempt, bytes| {
            let pending = pending.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(subscribers) = pending.entries.get(&key)
                && Arc::ptr_eq(&subscribers.generation, &generation)
            {
                for waiter in &subscribers.readers {
                    if let Some((id, outbox)) = &waiter.report
                        && let Some(outbox) = outbox.upgrade()
                        && outbox.capacity() > 1
                        && let Ok(frame) = serde_json::to_string(&DaemonMessage::DownloadProgress {
                            id: *id,
                            attempt,
                            bytes,
                        })
                    {
                        let _ = outbox.try_send(frame);
                    }
                }
            }
        })
    }

    pub(super) fn finish(mut self, answer: Answer) {
        self.finished = true;
        self.publish(answer);
    }

    fn publish(&self, answer: Answer) {
        let waiters = {
            let mut pending = self.pending.0.lock().unwrap_or_else(|e| e.into_inner());
            let Some(subscribers) = pending.entries.remove(&self.key) else {
                return;
            };
            let waiters = subscribers.readers;
            pending.waiting = pending.waiting.saturating_sub(waiters.len());
            waiters
        };
        for waiter in waiters {
            let _ = waiter.result.send(answer.clone());
        }
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        if !self.finished {
            self.publish(Err(ProtocolError::NoSession {
                detail: "the shared download stopped before completion".into(),
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shared_counts_are_private_lossy_and_do_not_consume_the_answer() {
        let downloads = Downloads::default();
        let (a, mut ar) = tokio::sync::mpsc::channel(2);
        let (b, mut br) = tokio::sync::mpsc::channel(2);
        let (first, owner) = downloads
            .subscribe_reporting("same".into(), 1, Some((1, &a)))
            .unwrap();
        let (other, _) = downloads
            .subscribe_reporting("same".into(), 1, Some((2, &b)))
            .unwrap();
        let owner = owner.unwrap();
        let report = owner.reporter();
        report(0, 2);
        report(0, 3);
        assert_eq!(ar.len(), 1);
        for (id, frame) in [(1, ar.try_recv().unwrap()), (2, br.try_recv().unwrap())] {
            assert_eq!(
                serde_json::from_str::<DaemonMessage>(&frame).unwrap(),
                DaemonMessage::DownloadProgress {
                    id,
                    attempt: 0,
                    bytes: 2
                }
            );
        }
        owner.finish(Ok("key".into()));
        assert_eq!(first.await.unwrap().unwrap(), "key");
        assert_eq!(other.await.unwrap().unwrap(), "key");
        let (_next, new_owner) = downloads
            .subscribe_reporting("same".into(), 1, Some((3, &a)))
            .unwrap();
        report(1, 0);
        assert!(ar.is_empty() && br.is_empty());
        drop(new_owner);
    }
    #[tokio::test]
    async fn same_account_hash_coalesces_and_other_accounts_and_epochs_do_not() {
        let downloads = Downloads::default();
        let (first, owner) = downloads.subscribe("a1-d-hash".into(), 0).unwrap();
        let (alias, duplicate) = downloads.subscribe("a1-d-hash".into(), 0).unwrap();
        assert!(duplicate.is_none());
        let (other, other_owner) = downloads.subscribe("a2-d-hash".into(), 0).unwrap();
        let (cleared, next_owner) = downloads.subscribe("a1-d-hash".into(), 1).unwrap();
        assert!(other_owner.is_some());
        assert!(next_owner.is_some());
        owner.unwrap().finish(Ok("a1-d-hash".into()));
        assert_eq!(first.await.unwrap().unwrap(), "a1-d-hash");
        assert_eq!(alias.await.unwrap().unwrap(), "a1-d-hash");
        drop(other_owner);
        drop(next_owner);
        assert!(matches!(
            other.await.unwrap(),
            Err(ProtocolError::NoSession { .. })
        ));
        assert!(matches!(
            cleared.await.unwrap(),
            Err(ProtocolError::NoSession { .. })
        ));
        assert_eq!(downloads.0.lock().unwrap().waiting, 0);
    }

    #[tokio::test]
    async fn waiters_are_bounded_and_cancellation_releases_the_content_key() {
        let downloads = Downloads::default();
        let (_, owner) = downloads.subscribe("a1-d-hash".into(), 0).unwrap();
        for _ in 1..super::super::MAX_IN_FLIGHT {
            assert!(
                downloads
                    .subscribe("a1-d-hash".into(), 0)
                    .unwrap()
                    .1
                    .is_none()
            );
        }
        assert!(downloads.subscribe("a1-d-hash".into(), 0).is_none());
        drop(owner);
        assert!(
            downloads
                .subscribe("a1-d-hash".into(), 0)
                .unwrap()
                .1
                .is_some()
        );
    }
}
