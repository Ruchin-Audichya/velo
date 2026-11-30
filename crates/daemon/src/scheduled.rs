//! Scheduled messages: written now, sent by the daemon when their time comes.
//!
//! Kept here and not in a window because a window may be closed at the time:
//! the daemon is what stays running, so it is what sends. One small JSON
//! file per account under the state folder holds what is waiting; a message
//! leaves it once the session has accepted the send.
//!
//! A message whose time passed while the PC was off goes out on the first
//! check after the account connects again, as WhatsApp Business does.

use std::path::PathBuf;
use std::sync::Arc;

use velo_ipc::ScheduledMessage;

use crate::session_bridge::{Action, CommandOutcome, Commands, SessionCommand};
use crate::state::StateHub;

/// How often the waiting list is looked at.
const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(15);
/// More than anyone schedules by hand: a bound on the file, not a feature.
const MAX_WAITING: usize = 500;

fn file(account: i32) -> Option<PathBuf> {
    velo_ipc::state_dir().map(|dir| {
        dir.join("scheduled")
            .join(format!("account-{account}.json"))
    })
}

/// What is waiting for `account`, soonest first.
#[must_use]
pub fn load(account: i32) -> Vec<ScheduledMessage> {
    let Some(path) = file(account) else {
        return Vec::new();
    };
    let mut items: Vec<ScheduledMessage> = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    items.sort_by_key(|item| item.at_ms);
    items
}

fn save(account: i32, items: &[ScheduledMessage]) -> Result<(), String> {
    let path = file(account).ok_or("Velo's data folder could not be found.")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let json = serde_json::to_vec_pretty(items).map_err(|error| error.to_string())?;
    // Written beside and renamed over, so a crash mid-write leaves the old
    // list rather than half of a new one.
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, json).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, &path).map_err(|error| error.to_string())
}

/// Add a message to send at `at_ms` (Unix milliseconds).
///
/// # Errors
///
/// It is empty, too many are waiting, or the list could not be written.
pub fn add(
    account: i32,
    jid: String,
    text: String,
    at_ms: i64,
) -> Result<Vec<ScheduledMessage>, String> {
    if text.trim().is_empty() {
        return Err("There's nothing to send.".into());
    }
    let mut items = load(account);
    if items.len() >= MAX_WAITING {
        return Err("Too many messages are already scheduled.".into());
    }
    let id = format!(
        "s{:x}{:04x}",
        wacore::time::now_millis(),
        items.len() as u16 ^ (at_ms as u16)
    );
    items.push(ScheduledMessage {
        id,
        jid,
        text,
        at_ms,
    });
    items.sort_by_key(|item| item.at_ms);
    save(account, &items)?;
    Ok(items)
}

/// Take a message off the list.
///
/// # Errors
///
/// The list could not be written.
pub fn cancel(account: i32, id: &str) -> Result<Vec<ScheduledMessage>, String> {
    let mut items = load(account);
    items.retain(|item| item.id != id);
    save(account, &items)?;
    Ok(items)
}

/// Send what is due for this account, every [`CHECK_EVERY`], until the
/// daemon shuts down.
pub fn start(hub: Arc<StateHub>, commands: Commands) {
    let account = hub.account_id().get();
    velo_session::spawn(async move {
        loop {
            tokio::select! {
                biased;
                () = crate::shutdown::requested() => break,
                () = velo_session::sleep(CHECK_EVERY) => {}
            }
            if !hub.connection().is_connected() {
                continue;
            }
            let now = wacore::time::now_millis();
            let due: Vec<ScheduledMessage> = load(account)
                .into_iter()
                .filter(|item| item.at_ms <= now)
                .collect();
            let mut sent_any = false;
            for item in due {
                let (reply, answer) = tokio::sync::oneshot::channel();
                let action = Action::SendText(velo_ipc::SendText {
                    jid: item.jid.clone(),
                    text: item.text.clone(),
                    local_id: None,
                    quoted: None,
                });
                if commands
                    .send(SessionCommand { action, reply })
                    .await
                    .is_err()
                {
                    return;
                }
                match answer.await {
                    Ok(CommandOutcome::Accepted) => {
                        sent_any = true;
                        if let Err(error) = cancel(account, &item.id) {
                            log::warn!("a sent scheduled message stayed listed: {error}");
                        }
                    }
                    Ok(CommandOutcome::Refused(reason)) => {
                        // Never going to work as written: dropped, not
                        // retried forever.
                        log::warn!("a scheduled message was refused: {reason}");
                        let _ = cancel(account, &item.id);
                    }
                    // No session, or busy: tried again on the next check.
                    _ => {}
                }
            }
            if sent_any {
                // The windows did not send these themselves, so they learn
                // of them the way they learn of anything written meanwhile.
                let (reply, _) = tokio::sync::oneshot::channel();
                let _ = commands
                    .send(SessionCommand {
                        action: Action::ReloadHistory,
                        reply,
                    })
                    .await;
            }
        }
    });
}
