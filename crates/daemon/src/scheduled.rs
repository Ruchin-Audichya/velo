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
    velo_ipc::data_dir().map(|dir| {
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
    repeat: Option<velo_ipc::Repeat>,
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
        repeat,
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

/// The next time a repeating message goes, after `now`: the same clock
/// time a day, a week or a month on. A month that has no such day (the 31st
/// of a short month) uses its last day.
#[must_use]
pub fn next_time(at_ms: i64, repeat: velo_ipc::Repeat, now: i64) -> i64 {
    use chrono::{Datelike as _, Local, TimeZone as _};
    let Some(mut at) = Local.timestamp_millis_opt(at_ms).single() else {
        return now + 86_400_000;
    };
    let original_day = at.day();
    while at.timestamp_millis() <= now {
        at = match repeat {
            velo_ipc::Repeat::Daily => at + chrono::TimeDelta::days(1),
            velo_ipc::Repeat::Weekly => at + chrono::TimeDelta::weeks(1),
            velo_ipc::Repeat::Monthly => {
                let (year, month) = if at.month() == 12 {
                    (at.year() + 1, 1)
                } else {
                    (at.year(), at.month() + 1)
                };
                let last = (28..=31)
                    .rev()
                    .find(|day| chrono::NaiveDate::from_ymd_opt(year, month, *day).is_some())
                    .unwrap_or(28);
                let day = original_day.min(last);
                chrono::NaiveDate::from_ymd_opt(year, month, day)
                    .and_then(|date| {
                        date.and_time(at.time())
                            .and_local_timezone(Local)
                            .earliest()
                    })
                    .unwrap_or(at + chrono::TimeDelta::days(30))
            }
        };
    }
    at.timestamp_millis()
}

fn reschedule(account: i32, id: &str, at_ms: i64) -> Result<(), String> {
    let mut items = load(account);
    for item in items.iter_mut().filter(|item| item.id == id) {
        item.at_ms = at_ms;
    }
    items.sort_by_key(|item| item.at_ms);
    save(account, &items)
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
                    mentions: Default::default(),
                    preview: None,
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
                        // A repeating one comes round again; the rest leave
                        // the list once sent, which is what stops a second
                        // send of the same one.
                        let next = item.repeat.map(|repeat| next_time(item.at_ms, repeat, now));
                        let result = match next {
                            Some(at_ms) => reschedule(account, &item.id, at_ms),
                            None => cancel(account, &item.id).map(|_| ()),
                        };
                        if let Err(error) = result {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeating_message_moves_past_now_by_its_period() {
        let day = 86_400_000;
        let start = 1_800_000_000_000;
        let next = next_time(start, velo_ipc::Repeat::Daily, start + 3 * day + 1);
        assert_eq!(next, start + 4 * day);
        let next = next_time(start, velo_ipc::Repeat::Weekly, start + 1);
        assert_eq!(next, start + 7 * day);
        let monthly = next_time(start, velo_ipc::Repeat::Monthly, start + 1);
        assert!(monthly > start + 27 * day && monthly < start + 32 * day);
    }
}
