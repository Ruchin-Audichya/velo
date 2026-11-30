//! "Remind me": come back to a message later.
//!
//! A reminder is kept with this computer's settings and fires from the
//! window: a desktop notification and a line in the app, with the way back
//! to the message in Velo Labs → Reminders. Nothing is sent to anyone.

use super::*;
use chrono::{Local, TimeZone as _};
use serde::{Deserialize, Serialize};

/// A message to come back to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub chat_jid: String,
    pub message_id: String,
    /// What the message said, for the notification.
    pub preview: String,
    pub chat_name: String,
    /// When, Unix milliseconds.
    pub at_ms: i64,
    /// Already shown, kept until dismissed so it can still be opened.
    #[serde(default)]
    pub fired: bool,
}

/// When to be reminded, from the message's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemindWhen {
    InFifteenMinutes,
    InAnHour,
    TomorrowMorning,
    TomorrowEvening,
}

impl RemindWhen {
    pub fn label(self) -> &'static str {
        match self {
            Self::InFifteenMinutes => "In 15 minutes",
            Self::InAnHour => "In 1 hour",
            Self::TomorrowMorning => "Tomorrow morning (9 AM)",
            Self::TomorrowEvening => "Tomorrow evening (6 PM)",
        }
    }

    /// The moment this names, from `now`.
    pub fn at(self, now: chrono::DateTime<Local>) -> chrono::DateTime<Local> {
        let tomorrow_at = |hour: u32| {
            now.date_naive()
                .succ_opt()
                .and_then(|day| day.and_hms_opt(hour, 0, 0))
                .and_then(|time| Local.from_local_datetime(&time).earliest())
                .unwrap_or(now + chrono::TimeDelta::days(1))
        };
        match self {
            Self::InFifteenMinutes => now + chrono::TimeDelta::minutes(15),
            Self::InAnHour => now + chrono::TimeDelta::hours(1),
            Self::TomorrowMorning => tomorrow_at(9),
            Self::TomorrowEvening => tomorrow_at(18),
        }
    }
}

/// Set a reminder on one message.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = message, no_json)]
pub struct RemindMe {
    pub jid: gpui::SharedString,
    pub id: gpui::SharedString,
    pub when: RemindWhen,
}

fn now_local() -> chrono::DateTime<Local> {
    wacore::time::now_utc().with_timezone(&Local)
}

impl WhatsAppApp {
    pub(super) fn remind_me(&mut self, action: &RemindMe, cx: &mut Context<Self>) {
        let jid = action.jid.to_string();
        let id = action.id.to_string();
        let Some(chat) = self.find_chat(&jid) else {
            return;
        };
        let preview: String = chat
            .messages
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.preview_text().chars().take(120).collect())
            .unwrap_or_default();
        let at = action.when.at(now_local());
        let reminder = Reminder {
            chat_jid: jid,
            message_id: id,
            preview,
            chat_name: chat.name.clone(),
            at_ms: at.timestamp_millis(),
            fired: false,
        };
        let _ = crate::labs::update(move |labs| labs.reminders.push(reminder));
        self.notify_user(
            format!("I'll remind you {}.", at.format("on %a at %-I:%M %p")),
            notices::Tone::Info,
            cx,
        );
        self.ensure_reminder_clock(cx);
        cx.notify();
    }

    /// Look for due reminders every 20 seconds, while any are waiting.
    pub(super) fn ensure_reminder_clock(&mut self, cx: &mut Context<Self>) {
        if self.reminder_clock {
            return;
        }
        if !crate::labs::current().reminders.iter().any(|r| !r.fired) {
            return;
        }
        self.reminder_clock = true;
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            loop {
                crate::platform::sleep(std::time::Duration::from_secs(20)).await;
                let keep_going = entity
                    .update(cx, |app, cx| app.fire_due_reminders(cx))
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    /// Show what is due; answers whether any are still waiting.
    fn fire_due_reminders(&mut self, cx: &mut Context<Self>) -> bool {
        let now = wacore::time::now_millis();
        let due: Vec<Reminder> = crate::labs::current()
            .reminders
            .into_iter()
            .filter(|r| !r.fired && r.at_ms <= now)
            .collect();
        if !due.is_empty() {
            let _ = crate::labs::update(|labs| {
                for reminder in labs.reminders.iter_mut() {
                    if reminder.at_ms <= now {
                        reminder.fired = true;
                    }
                }
            });
            for reminder in &due {
                let title = format!("Reminder · {}", reminder.chat_name);
                let body = if reminder.preview.is_empty() {
                    "A message you asked to come back to".to_string()
                } else {
                    reminder.preview.clone()
                };
                crate::platform::notifications::play_message_chime(false);
                let tag = format!("velo-reminder-{}", reminder.message_id);
                let _ =
                    crate::platform::show_notification_with_avatar(&tag, &title, &body, || None);
                self.notify_user(
                    format!("Reminder: {} — {}", reminder.chat_name, body),
                    notices::Tone::Info,
                    cx,
                );
            }
            cx.notify();
        }
        let waiting = crate::labs::current().reminders.iter().any(|r| !r.fired);
        if !waiting {
            self.reminder_clock = false;
        }
        waiting
    }

    /// Open the message a reminder is about.
    pub(crate) fn open_reminder(
        &mut self,
        reminder: &Reminder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_search_hit(
            reminder.chat_jid.clone(),
            reminder.message_id.clone(),
            window,
            cx,
        );
    }

    pub(crate) fn dismiss_reminder(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let id = message_id.to_string();
        let _ = crate::labs::update(move |labs| labs.reminders.retain(|r| r.message_id != id));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminder_times_are_in_the_future_and_where_named() {
        use chrono::Timelike as _;
        let now = now_local();
        for when in [
            RemindWhen::InFifteenMinutes,
            RemindWhen::InAnHour,
            RemindWhen::TomorrowMorning,
            RemindWhen::TomorrowEvening,
        ] {
            assert!(when.at(now) > now, "{when:?}");
        }
        assert_eq!(RemindWhen::TomorrowMorning.at(now).hour(), 9);
        assert_eq!(RemindWhen::TomorrowEvening.at(now).hour(), 18);
    }
}
