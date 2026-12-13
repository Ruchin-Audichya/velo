//! Background banners for a Linux desktop. A window owns notifications
//! while attached. Headless runs never start this worker.

use std::sync::{OnceLock, Weak};
use std::time::Duration;

use chrono::Timelike as _;
use notify_rust::{Hint, Notification, NotificationResponse};
use serde::Deserialize;
use tokio::sync::{Semaphore, mpsc};

use crate::state::StateHub;

const APP_ID: &str = "io.github.RuchinAudichya.Velo";
static NOTICES: OnceLock<mpsc::Sender<Notice>> = OnceLock::new();
// Each live action handle keeps a bus connection. Continue delivering
// banners without actions if a desktop never reports closed notifications.
static ACTIONS: Semaphore = Semaphore::const_new(16);

struct Notice {
    hub: Weak<StateHub>,
    generation: usize,
    queued_at: wacore::time::Instant,
    jid: String,
    title: String,
    body: String,
}

impl Notice {
    fn current(&self) -> bool {
        self.hub
            .upgrade()
            .is_some_and(|hub| !hub.is_logged_out() && hub.account_generation() == self.generation)
    }
}

pub(crate) fn deliver(hub: Weak<StateHub>, jid: &str, title: String, body: String) {
    let Some(sender) = NOTICES.get() else { return };
    let Some(account) = hub.upgrade() else { return };
    let notice = Notice {
        hub,
        generation: account.account_generation(),
        queued_at: wacore::time::Instant::now(),
        jid: jid.to_owned(),
        title: plain(&title, 128),
        body: escaped_body(&body),
    };
    if sender.try_send(notice).is_err() {
        log::warn!("could not queue a background notification");
    }
}

fn plain(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|ch| !ch.is_control())
        .take(limit)
        .collect()
}

fn escaped_body(text: &str) -> String {
    // Freedesktop notification bodies may be parsed as markup.
    plain(text, 240)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// Only the notification fields of the window's labs.json are needed here.
// Ignore unrelated fields so the daemon never needs GUI-specific types.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Policy {
    enabled: bool,
    focus: bool,
    focus_exceptions: Vec<String>,
    quiet_hours: bool,
    quiet_start: u8,
    quiet_end: u8,
    hidden_chats: Vec<String>,
}

impl Policy {
    fn allows(&self, jid: &str, hour: u8) -> bool {
        if !self.enabled {
            return true;
        }
        if self.hidden_chats.iter().any(|hidden| hidden == jid) {
            return false;
        }
        let (start, end) = match (self.quiet_start, self.quiet_end) {
            (0, 0) => (22, 7),
            hours => hours,
        };
        let quiet = if start > end {
            hour >= start || hour < end
        } else {
            (start..end).contains(&hour)
        };
        !(self.focus || self.quiet_hours && quiet)
            || self.focus_exceptions.iter().any(|allowed| allowed == jid)
    }
}

async fn settings<T: serde::de::DeserializeOwned + Default>(name: &str) -> Option<T> {
    let path = velo_ipc::data_dir()?.join(name);
    match tokio::fs::read(path).await {
        Ok(bytes) => serde_json::from_slice(&bytes).ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(T::default()),
        Err(_) => None,
    }
}

pub(super) fn start() {
    let (tx, mut rx) = mpsc::channel(64);
    if NOTICES.set(tx).is_err() {
        return;
    }
    tokio::spawn(async move {
        while let Some(notice) = rx.recv().await {
            // A suspended machine or a stalled bus must not release a
            // burst of old alerts when the service comes back.
            if notice.queued_at.elapsed() > Duration::from_secs(10) {
                continue;
            }
            // Read after enqueue, off the session task. Fail closed during
            // a partial settings write rather than bypassing Focus.
            let Some(policy) = settings::<Policy>("labs.json").await else {
                continue;
            };
            let hour = wacore::time::now_utc().with_timezone(&chrono::Local).hour();
            if !policy.allows(&notice.jid, hour as u8) {
                continue;
            }
            let sound = settings::<serde_json::Value>("notification-sound.json").await;
            let silent = sound.is_none_or(|s| s["enabled"] == false || s["volume"] == 0);
            if notice.current() {
                show(notice, silent).await;
            }
        }
    });
}

async fn show(notice: Notice, silent: bool) {
    let mut banner = Notification::new();
    banner
        .appname("Velo")
        .icon(APP_ID)
        .summary(&notice.title)
        .body(&notice.body)
        .hint(Hint::DesktopEntry(APP_ID.into()))
        .hint(Hint::Category("im.received".into()))
        .hint(Hint::SuppressSound(silent));
    let slot = ACTIONS.try_acquire().ok();
    if slot.is_some() {
        banner.action("default", "Open");
    }
    let Ok(Ok(handle)) = tokio::time::timeout(Duration::from_secs(4), banner.show_async()).await
    else {
        log::warn!("desktop notification service unavailable");
        return;
    };
    if let Some(slot) = slot {
        tokio::spawn(async move {
            let _slot = slot;
            let activation = handle.wait_for_action_async(|response| {
                if matches!(response, NotificationResponse::Default)
                    && notice.current()
                    && let Some(hub) = notice.hub.upgrade()
                {
                    hub.open_chat(notice.jid.clone());
                    crate::window::show(&hub);
                }
            });
            if tokio::time::timeout(Duration::from_secs(120), activation)
                .await
                .is_err()
            {
                // Avoid leaving a clickable banner after dropping its handler.
                let _ = tokio::time::timeout(Duration::from_secs(4), handle.close_async()).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_text_stays_literal_and_bounded() {
        assert_eq!(escaped_body("<b>A & B</b>"), "&lt;b&gt;A &amp; B&lt;/b&gt;");
        assert_eq!(plain("a\0b🙂c", 3), "ab🙂");
        assert_eq!(escaped_body(&"界".repeat(241)).chars().count(), 240);
    }

    #[test]
    fn background_banners_respect_focus_quiet_hours_and_hidden_chats() {
        let mut policy: Policy = serde_json::from_str(
            r#"{
            "enabled": true, "quiet_hours": true,
            "focus_exceptions": ["allowed", "hidden"], "hidden_chats": ["hidden"]
        }"#,
        )
        .unwrap();
        assert!(policy.allows("ordinary", 7));
        assert!(!policy.allows("ordinary", 22));
        assert!(!policy.allows("ordinary", 1));
        policy.focus = true;
        assert!(!policy.allows("ordinary", 12));
        assert!(policy.allows("allowed", 12));
        assert!(!policy.allows("hidden", 12));
        policy.enabled = false;
        assert!(policy.allows("ordinary", 23));
    }
}
