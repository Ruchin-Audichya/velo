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

use std::collections::BTreeMap;
use std::sync::{LazyLock, RwLock};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoDownload {
    pub photos: bool,
    pub audio: bool,
    pub videos: bool,
    pub documents: bool,
    pub save_to_downloads: bool,
}

impl AutoDownload {
    /// Whether any media category is enabled for automatic download.
    pub fn any_media(self) -> bool {
        self.photos || self.audio || self.videos || self.documents
    }

    /// Whether media of `media_type` is opted into automatic download.
    pub fn includes(self, media_type: &velo_core::MediaType) -> bool {
        match media_type {
            velo_core::MediaType::Image | velo_core::MediaType::Sticker => self.photos,
            velo_core::MediaType::Audio => self.audio,
            velo_core::MediaType::Video => self.videos,
            velo_core::MediaType::Document => self.documents,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Labs {
    /// Favourites among the stickers of packs, by name. Those in chats are
    /// starred messages, which the phone knows as well.
    pub favourite_stickers: Vec<String>,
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
    /// Ghost mode: send the blue ticks for a chat once you reply in it.
    pub receipts_on_reply: bool,
    /// Keep the voice and video call buttons out of the chat header.
    pub hide_call_buttons: bool,
    /// Chats that still notify during Focus mode and quiet hours.
    pub focus_exceptions: Vec<String>,
    /// SHA-256 of a salted PIN guarding the hidden-chats list; `None` for
    /// no PIN. Not encryption: the chats are hidden, not encrypted.
    pub hidden_pin: Option<String>,
    /// Never show this account online from Velo.
    pub hide_online: bool,
    /// Keep last seen where it is: Velo never comes online, so it never
    /// goes offline either, which is the moment last seen is taken.
    pub freeze_last_seen: bool,
    /// Keep what others delete: their message's text and media stay on
    /// this computer, marked as deleted.
    pub show_deleted: bool,
    /// The language spoken into voice typing, as one of
    /// [`velo_speech::LANGUAGES`]; `None` to have it detected.
    pub dictation_language: Option<String>,
    /// Storage preference: auto-download incoming/viewed media by type.
    /// Kept here like `voice_speed` rather than gated on `Labs::enabled`.
    pub auto_download: AutoDownload,
    /// Privacy preference: never ask a site about a link being written.
    /// Not an experiment either. Off is the default, as in WhatsApp.
    pub no_link_previews: bool,
    /// The conversation last open in each account, opened again at start.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub last_chats: BTreeMap<i32, String>,
    /// Never look for a newer Velo by itself.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_update_checks: bool,
    /// Leave a newer Velo alone until somebody asks for it. Off, it is brought
    /// in the background and, where that takes no password, installed once the
    /// window is closed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub manual_updates: bool,
    /// No snow from December to January. See [`crate::winter`].
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_snow: bool,
    /// Snow in the window only, and none on the Windows taskbar.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_taskbar_snow: bool,
    /// Show what each message was sent from, beside its time.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub show_sender_device: bool,
    /// The year whose Wrapped banner was closed. The next year's is shown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrapped_dismissed: Option<i32>,
    /// Features still being tried on real accounts, by [`Trial`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trials: Vec<Trial>,
}

/// A feature that works in tests and has not been used on enough real
/// accounts. Off, Velo does what it did before the feature came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trial {
    /// Adding another account. Accounts already added stay in reach.
    Accounts,
    /// Asking the phone for votes cast before Velo followed a poll.
    EarlierVotes,
    /// Reacting with a sticker. Those of others are always drawn.
    StickerReactions,
    /// Writing under an announcement. Replies are always readable.
    AnnouncementReplies,
    /// Replying to a status and liking it.
    StatusReplies,
    /// Blocking somebody. Unblocking is always offered.
    Block,
    /// Velo's own notifications on Windows, answered in place.
    OwnNotifications,
    /// Messages for other chats as cards in the window while it is in front.
    MessageCards,
}

impl Trial {
    pub const ALL: [Self; 8] = [
        Self::Accounts,
        Self::EarlierVotes,
        Self::StickerReactions,
        Self::AnnouncementReplies,
        Self::StatusReplies,
        Self::Block,
        Self::OwnNotifications,
        Self::MessageCards,
    ];

    /// Whether this build has the feature at all.
    pub fn offered(self) -> bool {
        match self {
            Self::Accounts => !cfg!(target_family = "wasm"),
            Self::OwnNotifications => cfg!(windows),
            _ => true,
        }
    }
}

impl Labs {
    /// Whether a feature on trial is in force.
    pub fn tries(&self, trial: Trial) -> bool {
        self.on(self.trials.contains(&trial))
    }

    pub fn set_trial(&mut self, trial: Trial, on: bool) {
        self.trials.retain(|chosen| *chosen != trial);
        if on {
            self.trials.push(trial);
        }
    }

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

    /// Whether Velo may show you online while its window is in use.
    pub fn announces_online(&self) -> bool {
        !(self.on(self.hide_online) || self.on(self.freeze_last_seen) || self.ghost_for_now())
    }

    /// Whether messages others deleted are kept and shown.
    pub fn shows_deleted(&self) -> bool {
        self.on(self.show_deleted)
    }

    /// Whether the Wrapped banner for `year` was closed.
    pub fn wrapped_dismissed(&self, year: i32) -> bool {
        self.wrapped_dismissed == Some(year)
    }

    /// Whether messages show what they were sent from.
    pub fn shows_sender_device(&self) -> bool {
        self.on(self.show_sender_device)
    }

    /// The language to listen for: its code, and its name to show. `None` to
    /// have it detected, which is also the answer for one no longer offered.
    pub fn dictation_language(&self) -> Option<(&'static str, &'static str)> {
        let chosen = self.dictation_language.as_deref()?;
        velo_speech::LANGUAGES
            .into_iter()
            .find(|(code, _)| *code == chosen)
    }

    /// The conversation last open in `account`.
    pub fn last_chat(&self, account: i32) -> Option<&str> {
        self.last_chats.get(&account).map(String::as_str)
    }

    pub fn set_last_chat(&mut self, account: i32, jid: Option<String>) {
        match jid {
            Some(jid) => self.last_chats.insert(account, jid),
            None => self.last_chats.remove(&account),
        };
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
        let hour = velo_core::clock::now_utc()
            .with_timezone(&chrono::Local)
            .hour();
        self.silences_at(hour as u8)
    }

    pub fn is_local_pin(&self, jid: &str) -> bool {
        self.enabled && self.local_pins.iter().any(|pinned| pinned == jid)
    }

    /// Whether a notification from `jid` stays silent now.
    pub fn silences_chat_now(&self, jid: &str) -> bool {
        self.silences_now() && !self.focus_exceptions.iter().any(|allowed| allowed == jid)
    }

    pub fn receipts_after_reply(&self) -> bool {
        self.hides_read_receipts() && self.on(self.receipts_on_reply)
    }

    pub fn hides_call_buttons(&self) -> bool {
        self.on(self.hide_call_buttons)
    }

    /// Whether `pin` is the hidden-chats PIN.
    pub fn pin_matches(&self, pin: &str) -> bool {
        self.hidden_pin.as_deref() == Some(hash_pin(pin).as_str())
    }

    pub fn is_hidden(&self, jid: &str) -> bool {
        self.enabled && self.hidden_chats.iter().any(|hidden| hidden == jid)
    }
}

/// The stored form of a PIN: salted, hashed, never the digits themselves.
pub fn hash_pin(pin: &str) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(format!("velo-labs-hidden-chats:{}", pin.trim()))
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
/// Whether deleted messages with kept content are shown, without cloning
/// the settings: asked once per message drawn.
pub fn shows_deleted_now() -> bool {
    CURRENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .shows_deleted()
}

/// What `message` was sent from, if that is to be shown: asked once per
/// message drawn, like [`shows_deleted_now`].
pub fn sender_device_shown(message: &velo_core::ChatMessage) -> Option<velo_core::SenderDevice> {
    CURRENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .shows_sender_device()
        .then(|| velo_core::SenderDevice::of(message))
        .flatten()
}

/// Whether a message's content is gone from view: deleted by its sender,
/// and either not kept or not to be shown.
pub fn hidden_by_delete(message: &velo_core::ChatMessage) -> bool {
    message.revoked && !(message.kept_after_delete() && shows_deleted_now())
}

/// Whether a feature on trial is in force, without cloning the settings.
pub fn tries(trial: Trial) -> bool {
    CURRENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .tries(trial)
}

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
    let path = file().ok_or(crate::tr!(DataFolderMissing))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let json = serde_json::to_vec_pretty(&labs).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, json).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, &path).map_err(|error| error.to_string())
}

/// Change the settings for the synthetic review window only: the file is the
/// reader's own and stays as it is.
#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
pub(crate) fn review(change: impl FnOnce(&mut Labs)) {
    change(&mut CURRENT.write().unwrap_or_else(|e| e.into_inner()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_wrapped_banner_stays_closed_for_its_year() {
        let mut labs: Labs = serde_json::from_str("{}").unwrap();
        assert!(!labs.wrapped_dismissed(2026));
        assert!(
            !serde_json::to_string(&labs)
                .unwrap()
                .contains("wrapped_dismissed")
        );

        labs.wrapped_dismissed = Some(2026);
        let saved = serde_json::to_string(&labs).unwrap();
        let labs: Labs = serde_json::from_str(&saved).unwrap();
        assert!(labs.wrapped_dismissed(2026));
        assert!(!labs.wrapped_dismissed(2027));
    }

    #[test]
    fn the_sender_device_needs_labs_and_is_saved_only_when_on() {
        let mut labs: Labs = serde_json::from_str("{}").unwrap();
        assert!(!labs.show_sender_device);
        let saved = serde_json::to_string(&labs).unwrap();
        assert!(!saved.contains("show_sender_device"));

        labs.show_sender_device = true;
        assert!(!labs.shows_sender_device());
        labs.enabled = true;
        assert!(labs.shows_sender_device());
        let saved = serde_json::to_string(&labs).unwrap();
        assert_eq!(serde_json::from_str::<Labs>(&saved).unwrap(), labs);
    }

    #[test]
    fn each_account_keeps_its_own_last_chat() {
        let mut labs: Labs = serde_json::from_str("{}").unwrap();
        assert!(!serde_json::to_string(&labs).unwrap().contains("last_chats"));
        labs.set_last_chat(1, Some("a@lid".into()));
        labs.set_last_chat(2, Some("b@lid".into()));
        labs.set_last_chat(2, None);

        let saved = serde_json::to_string(&labs).unwrap();
        let labs: Labs = serde_json::from_str(&saved).unwrap();
        assert_eq!(labs.last_chat(1), Some("a@lid"));
        assert_eq!(labs.last_chat(2), None);
    }

    #[test]
    fn every_trial_is_off_until_it_and_labs_are_on() {
        let mut labs: Labs = serde_json::from_str("{}").unwrap();
        assert!(Trial::ALL.iter().all(|trial| !labs.tries(*trial)));
        labs.enabled = true;
        assert!(Trial::ALL.iter().all(|trial| !labs.tries(*trial)));

        labs.set_trial(Trial::Block, true);
        labs.set_trial(Trial::Block, true);
        assert_eq!(labs.trials, [Trial::Block]);
        assert!(labs.tries(Trial::Block) && !labs.tries(Trial::Accounts));
        let saved = serde_json::to_string(&labs).unwrap();
        assert_eq!(serde_json::from_str::<Labs>(&saved).unwrap(), labs);

        labs.enabled = false;
        assert!(!labs.tries(Trial::Block));
        labs.enabled = true;
        labs.set_trial(Trial::Block, false);
        assert!(!labs.tries(Trial::Block));
    }

    #[test]
    fn presence_and_deleted_switches_need_labs_on() {
        let mut labs = Labs {
            hide_online: true,
            show_deleted: true,
            ..Labs::default()
        };
        assert!(labs.announces_online() && !labs.shows_deleted());
        labs.enabled = true;
        assert!(!labs.announces_online() && labs.shows_deleted());
        labs.hide_online = false;
        assert!(labs.announces_online());
        labs.freeze_last_seen = true;
        assert!(!labs.announces_online());
    }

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
    fn a_focus_exception_still_notifies_and_a_pin_is_never_stored_plain() {
        let labs = Labs {
            enabled: true,
            focus: true,
            focus_exceptions: vec!["mum@s.whatsapp.net".into()],
            hidden_pin: Some(hash_pin("2468")),
            ..Labs::default()
        };
        assert!(!labs.silences_chat_now("mum@s.whatsapp.net"));
        assert!(labs.silences_chat_now("work@g.us"));
        assert!(labs.pin_matches("2468") && !labs.pin_matches("1357"));
        assert!(!labs.hidden_pin.clone().unwrap().contains("2468"));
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

    #[test]
    fn auto_download_defaults_off_and_ignores_labs_master_switch() {
        let legacy: Labs = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.auto_download, AutoDownload::default());
        assert!(!legacy.auto_download.any_media());
        assert!(!legacy.auto_download.includes(&velo_core::MediaType::Image));

        let configured = Labs {
            enabled: false,
            auto_download: AutoDownload {
                photos: true,
                audio: true,
                videos: false,
                documents: true,
                save_to_downloads: true,
            },
            ..Labs::default()
        };
        assert!(configured.auto_download.any_media());
        assert!(
            configured
                .auto_download
                .includes(&velo_core::MediaType::Image)
        );
        assert!(
            configured
                .auto_download
                .includes(&velo_core::MediaType::Sticker)
        );
        assert!(
            configured
                .auto_download
                .includes(&velo_core::MediaType::Audio)
        );
        assert!(
            !configured
                .auto_download
                .includes(&velo_core::MediaType::Video)
        );
        assert!(
            configured
                .auto_download
                .includes(&velo_core::MediaType::Document)
        );
    }
}
