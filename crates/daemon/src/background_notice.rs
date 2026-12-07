//! Freedesktop notifications when the account has no attached GUI.
use std::sync::Weak;
use std::time::Duration;

use chrono::Timelike;
use notify_rust::{Hint, Notification, NotificationResponse};
use serde::Deserialize;

use crate::state::StateHub;

const DESKTOP_ID: &str = "io.github.RuchinAudichya.Velo";
static ACTIVE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(32);

#[derive(Default, Deserialize)]
#[serde(default)]
struct Preferences {
    enabled: bool,
    focus: bool,
    quiet_hours: bool,
    quiet_start: u8,
    quiet_end: u8,
    focus_exceptions: Vec<String>,
}

impl Preferences {
    fn allows(&self, chat: &str, hour: u8) -> bool {
        let (start, end) = if self.quiet_start == 0 && self.quiet_end == 0 {
            (22, 7)
        } else {
            (self.quiet_start, self.quiet_end)
        };
        let quiet = if start > end {
            hour >= start || hour < end
        } else {
            (start..end).contains(&hour)
        };
        !self.enabled
            || self.focus_exceptions.iter().any(|jid| jid == chat)
            || !(self.focus || self.quiet_hours && quiet)
    }
}

async fn allowed(chat: &str) -> bool {
    let Some(directory) = velo_ipc::data_dir() else {
        return false;
    };
    let prefs: Preferences = match tokio::fs::read(directory.join("labs.json")).await {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(prefs) => prefs,
            Err(_) => return false,
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Preferences::default(),
        Err(_) => return false,
    };
    prefs.allows(
        chat,
        wacore::time::now_utc().with_timezone(&chrono::Local).hour() as u8,
    )
}

pub(super) fn deliver(hub: Weak<StateHub>, chat: &str) {
    let Ok(slot) = ACTIVE.try_acquire() else {
        return;
    };
    let chat = chat.to_owned();
    tokio::spawn(async move {
        let _slot = slot;
        if !allowed(&chat).await {
            return;
        }
        let mut notice = Notification::new();
        notice
            .appname("Velo")
            .icon(DESKTOP_ID)
            .hint(Hint::DesktopEntry(DESKTOP_ID.to_owned()))
            .summary("Velo")
            .body("New WhatsApp message")
            .action("default", "Open");
        let handle = match notice.show_async().await {
            Ok(handle) => handle,
            Err(_) => {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if hub.upgrade().is_none_or(|hub| hub.is_logged_out()) || !allowed(&chat).await {
                    return;
                }
                let Ok(handle) = notice.show_async().await else {
                    log::debug!("desktop notification service unavailable after retry");
                    return;
                };
                handle
            }
        };
        let _ = tokio::time::timeout(
            Duration::from_secs(300),
            handle.wait_for_action_async(|response| {
                if matches!(response, NotificationResponse::Default)
                    && let Some(hub) = hub.upgrade()
                    && !hub.is_logged_out()
                {
                    hub.open_chat(chat);
                    crate::window::show(&hub);
                }
            }),
        )
        .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_cross_midnight_and_allow_exceptions() {
        let prefs = Preferences {
            enabled: true,
            quiet_hours: true,
            focus_exceptions: vec!["chosen".into()],
            ..Default::default()
        };
        assert!(!prefs.allows("other", 23));
        assert!(!prefs.allows("other", 6));
        assert!(prefs.allows("other", 7));
        assert!(prefs.allows("chosen", 23));
    }
}
