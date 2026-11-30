//! Velo Labs: experimental features, off until switched on.
//!
//! Every feature here works through controls Velo already has, never by
//! bending the protocol: not sending read receipts is a choice WhatsApp's own
//! apps offer, not showing that you are typing is a message not sent, and
//! silencing notifications is this computer's business alone. What the
//! protocol does not allow (reading a deleted message, keeping a view-once
//! photo) is not here at all.
//!
//! One small file in the data folder, read once and kept in memory; a
//! change writes it back. Each feature is in force only while the master
//! switch is on as well as its own.

use std::sync::{LazyLock, RwLock};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Labs {
    /// The master switch.
    pub enabled: bool,
    /// Ghost mode: read chats without sending blue ticks.
    pub hide_read_receipts: bool,
    /// Ghost mode: never show "typing…" or "recording…" to others.
    pub hide_typing: bool,
    /// Focus mode: no sounds or pop-ups until it is switched off.
    pub focus: bool,
    /// Quiet hours: no sounds or pop-ups between `quiet_start` and
    /// `quiet_end` (hours, 0–23, wrapping past midnight).
    pub quiet_hours: bool,
    pub quiet_start: u8,
    pub quiet_end: u8,
    /// Chats pinned in Velo only, beyond WhatsApp's three, newest first.
    pub local_pins: Vec<String>,
    /// Chats kept out of the chat list until shown again.
    pub hidden_chats: Vec<String>,
    /// Ghost mode for a while: until this moment (Unix ms), both Ghost
    /// switches are in force; after it, the saved switches apply again.
    pub ghost_until_ms: Option<i64>,
    /// The voice-note speed last chosen. Not an experiment: kept here
    /// because this is the window's own small settings file.
    pub voice_speed: f32,
    /// Quick replies: `/shortcut` → text, expanded in the composer.
    pub quick_replies: Vec<(String, String)>,
    /// Messages to come back to.
    pub reminders: Vec<crate::app::reminders::Reminder>,
    /// The voice effect chosen in the recording strip; Original by default.
    pub voice_effect: crate::components::voice_effects::VoiceEffect,
}

impl Labs {
    fn on(&self, flag: bool) -> bool {
        self.enabled && flag
    }

    /// Whether a temporary Ghost mode is running now.
    pub fn ghost_for_now(&self) -> bool {
        self.enabled
            && self
                .ghost_until_ms
                .is_some_and(|until| until > wacore::time::now_millis())
    }

    pub fn hides_read_receipts(&self) -> bool {
        self.on(self.hide_read_receipts) || self.ghost_for_now()
    }

    pub fn hides_typing(&self) -> bool {
        self.on(self.hide_typing) || self.ghost_for_now()
    }

    /// The voice-note speed to start at.
    pub fn playback_speed(&self) -> f32 {
        if crate::components::message_bubble::SPEEDS
            .iter()
            .any(|s| (s - self.voice_speed).abs() < f32::EPSILON)
        {
            self.voice_speed
        } else {
            1.0
        }
    }

    /// The quick reply a typed `/shortcut` names, if any.
    pub fn quick_reply(&self, shortcut: &str) -> Option<&str> {
        let shortcut = shortcut.trim().trim_start_matches('/');
        self.quick_replies
            .iter()
            .find(|(name, _)| name.trim_start_matches('/').eq_ignore_ascii_case(shortcut))
            .map(|(_, text)| text.as_str())
    }

    /// Whether a notification at `hour` (0–23, local) stays silent.
    pub fn silences_at(&self, hour: u8) -> bool {
        if !self.enabled {
            return false;
        }
        if self.focus {
            return true;
        }
        if !self.quiet_hours || self.quiet_start == self.quiet_end {
            return false;
        }
        if self.quiet_start < self.quiet_end {
            (self.quiet_start..self.quiet_end).contains(&hour)
        } else {
            hour >= self.quiet_start || hour < self.quiet_end
        }
    }

    /// Whether a notification now stays silent.
    pub fn silences_now(&self) -> bool {
        use chrono::Timelike as _;
        let hour = wacore::time::now_utc().with_timezone(&chrono::Local).hour();
        self.silences_at(hour as u8)
    }

    pub fn is_local_pin(&self, jid: &str) -> bool {
        self.enabled && self.local_pins.iter().any(|pinned| pinned == jid)
    }

    pub fn is_hidden(&self, jid: &str) -> bool {
        self.enabled && self.hidden_chats.iter().any(|hidden| hidden == jid)
    }
}

static CURRENT: LazyLock<RwLock<Labs>> = LazyLock::new(|| RwLock::new(load()));

fn file() -> Option<std::path::PathBuf> {
    velo_ipc::data_dir().map(|dir| dir.join("labs.json"))
}

fn load() -> Labs {
    let mut labs: Labs = file()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    if labs.quiet_start == 0 && labs.quiet_end == 0 {
        labs.quiet_start = 22;
        labs.quiet_end = 7;
    }
    labs
}

/// The settings in force.
pub fn current() -> Labs {
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Change the settings and keep the change.
///
/// # Errors
///
/// The file could not be written; the change still holds for this run.
pub fn update(change: impl FnOnce(&mut Labs)) -> Result<(), String> {
    let labs = {
        let mut guard = CURRENT.write().unwrap_or_else(|e| e.into_inner());
        change(&mut guard);
        guard.clone()
    };
    let path = file().ok_or("Velo's data folder could not be found.")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let json = serde_json::to_vec_pretty(&labs).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, json).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, &path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_on_until_the_master_switch_is() {
        let labs = Labs {
            hide_read_receipts: true,
            hide_typing: true,
            focus: true,
            local_pins: vec!["a@s.whatsapp.net".into()],
            ..Labs::default()
        };
        assert!(!labs.hides_read_receipts());
        assert!(!labs.hides_typing());
        assert!(!labs.silences_at(12));
        assert!(!labs.is_local_pin("a@s.whatsapp.net"));
        let on = Labs {
            enabled: true,
            ..labs
        };
        assert!(on.hides_read_receipts() && on.hides_typing() && on.silences_at(12));
        assert!(on.is_local_pin("a@s.whatsapp.net"));
    }

    #[test]
    fn temporary_ghost_mode_ends_on_its_own() {
        let now = wacore::time::now_millis();
        let ghost = Labs {
            enabled: true,
            ghost_until_ms: Some(now + 60_000),
            ..Labs::default()
        };
        assert!(ghost.hides_read_receipts() && ghost.hides_typing());
        let over = Labs {
            ghost_until_ms: Some(now - 1),
            ..ghost.clone()
        };
        assert!(!over.hides_read_receipts() && !over.hides_typing());
    }

    #[test]
    fn quick_replies_match_with_or_without_the_slash() {
        let labs = Labs {
            quick_replies: vec![("/busy".into(), "In a meeting, call you later".into())],
            ..Labs::default()
        };
        assert_eq!(
            labs.quick_reply("/BUSY"),
            Some("In a meeting, call you later")
        );
        assert_eq!(
            labs.quick_reply("busy"),
            Some("In a meeting, call you later")
        );
        assert_eq!(labs.quick_reply("/free"), None);
    }

    #[test]
    fn an_unknown_saved_speed_starts_at_one() {
        assert_eq!(
            Labs {
                voice_speed: 1.75,
                ..Labs::default()
            }
            .playback_speed(),
            1.75
        );
        assert_eq!(
            Labs {
                voice_speed: 3.0,
                ..Labs::default()
            }
            .playback_speed(),
            1.0
        );
    }

    #[test]
    fn quiet_hours_wrap_past_midnight() {
        let labs = Labs {
            enabled: true,
            quiet_hours: true,
            quiet_start: 22,
            quiet_end: 7,
            ..Labs::default()
        };
        assert!(labs.silences_at(23) && labs.silences_at(0) && labs.silences_at(6));
        assert!(!labs.silences_at(7) && !labs.silences_at(12) && !labs.silences_at(21));
        let daytime = Labs {
            quiet_start: 9,
            quiet_end: 17,
            ..labs
        };
        assert!(daytime.silences_at(9) && daytime.silences_at(16));
        assert!(!daytime.silences_at(17) && !daytime.silences_at(8));
    }
}
