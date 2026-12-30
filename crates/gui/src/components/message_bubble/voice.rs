//! What a voice note says about itself, apart from how it is drawn: how far
//! it got, who recorded it, what it costs to fetch and how many bars its
//! length earns.

use gpui::{App, Hsla};
use gpui_component::ActiveTheme as _;
use velo_core::{ChatMessage, MediaContent, MessageStatus};

use crate::theme::ActiveProductTheme as _;

/// How far one voice note got.
///
/// Seen and listened to are two different answers, and so are "I have not
/// played this" and "they have not played mine".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceState {
    /// Mine, and it never left.
    Failed,
    /// Mine, on its way to the server.
    Sending,
    /// Mine: one tick.
    Sent,
    /// Mine: two grey ticks. In a group, everybody has it.
    Delivered,
    /// Mine: two blue ticks, and not everybody has listened to it.
    Seen,
    /// Mine: listened to, in a group by everybody.
    Listened,
    /// Theirs, and this account has not played it on any device.
    New,
    /// Theirs, played here or on the phone.
    Played,
}

/// The three things a microphone beside a voice note can say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mic {
    /// Mine, waiting to be listened to.
    Waiting,
    /// Theirs, waiting for me.
    New,
    /// Listened to, by whoever it was for.
    Heard,
}

impl VoiceState {
    /// `None` for everything that is not a voice note: an audio file never
    /// says whether it was played.
    ///
    /// `is_own_number` is whether the chat is with this account's own number.
    pub fn of(message: &ChatMessage, is_own_number: bool) -> Option<Self> {
        message.media.as_ref().filter(|media| media.is_voice_note)?;
        // The chat with your own number makes every note seen, which must not
        // hide that one was listened to.
        if message.status == MessageStatus::Played {
            return Some(if message.is_from_me {
                Self::Listened
            } else {
                Self::Played
            });
        }
        Some(match message.delivery_in(is_own_number) {
            None => Self::New,
            Some(MessageStatus::Failed) => Self::Failed,
            Some(MessageStatus::Pending) => Self::Sending,
            Some(MessageStatus::Sent) => Self::Sent,
            Some(MessageStatus::Delivered) => Self::Delivered,
            Some(MessageStatus::Read) => Self::Seen,
            Some(MessageStatus::Played) => Self::Listened,
        })
    }

    pub fn mic(self) -> Mic {
        match self {
            Self::Failed | Self::Sending | Self::Sent | Self::Delivered | Self::Seen => {
                Mic::Waiting
            }
            Self::New => Mic::New,
            Self::Listened | Self::Played => Mic::Heard,
        }
    }

    pub fn is_mine(self) -> bool {
        !matches!(self, Self::New | Self::Played)
    }

    /// The microphone's colour on the bubble this note sits in: the ticks'
    /// own grey and blue, and the accent for what is still to be heard.
    pub fn mic_colour(self, cx: &App) -> Hsla {
        let product = cx.product();
        let inks = if self.is_mine() {
            product.ticks.sent
        } else {
            product.ticks.received
        };
        match self.mic() {
            Mic::Waiting => product.hsla(inks.delivered),
            Mic::New => cx.theme().primary,
            Mic::Heard => product.hsla(inks.read),
        }
    }

    /// The microphone in words, so it is never told by colour alone.
    pub fn mic_label(self) -> &'static str {
        match self.mic() {
            Mic::Waiting => crate::tr!(VoiceNotListened),
            Mic::New => crate::tr!(VoiceNew),
            Mic::Heard if self.is_mine() => crate::tr!(VoiceListened),
            Mic::Heard => crate::tr!(VoicePlayedByYou),
        }
    }
}

/// Whether your own picture closes your own notes, after the time and the
/// ticks. Off, it comes first, as it does on everybody else's.
const OWN_PICTURE_AT_END: bool = false;

/// Whether the picture comes after the time and the ticks: the one place that
/// decides the side it is on.
pub fn picture_at_end(state: VoiceState) -> bool {
    // Both sides from one build, for the review window.
    #[cfg(test)]
    if std::env::var_os("VELO_REVIEW_VOICE_RIGHT").is_some() {
        return state.is_mine();
    }
    OWN_PICTURE_AT_END && state.is_mine()
}

/// Who recorded a voice note, as its bubble draws them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VoiceSender {
    pub jid: String,
    pub name: String,
    /// The avatar cache key, or `None` to draw what stands in for a picture.
    pub picture: Option<String>,
}

/// What a voice note's row carries beyond its audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceNote {
    pub state: VoiceState,
    /// `None` until this account knows who it is itself.
    pub sender: Option<VoiceSender>,
}

/// The bytes a download would cost, when the audio is not here and the
/// message says how large it is.
pub fn size_to_fetch(media: &MediaContent) -> Option<u64> {
    if media.has_data() {
        return None;
    }
    media
        .downloadable
        .as_ref()
        .map(|file| file.file_length)
        .filter(|bytes| *bytes > 0)
}

const FEWEST_BARS: usize = 16;
const MOST_BARS: usize = 46;
/// The lengths, in seconds, that earn the fewest and the most bars.
const SHORT_SECS: f32 = 3.0;
const LONG_SECS: f32 = 60.0;

/// How many bars a note this long is drawn with.
///
/// By the logarithm: the difference between three and ten seconds is worth
/// seeing, the one between five and six minutes is not. A length nobody gave
/// gets all of them.
pub fn bar_count(duration_secs: Option<u32>) -> usize {
    let Some(secs) = duration_secs.filter(|secs| *secs > 0) else {
        return MOST_BARS;
    };
    let secs = (secs as f32).clamp(SHORT_SECS, LONG_SECS);
    let share = (secs / SHORT_SECS).ln() / (LONG_SECS / SHORT_SECS).ln();
    FEWEST_BARS + ((MOST_BARS - FEWEST_BARS) as f32 * share).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn note(from_me: bool, status: MessageStatus) -> ChatMessage {
        let mut message = if from_me {
            ChatMessage::new_outgoing("NOTE".into(), String::new())
        } else {
            ChatMessage::new_incoming("NOTE".into(), "a@example.invalid".into(), String::new())
        };
        message.status = status;
        message.media = Some(
            MediaContent::audio(Arc::default(), "audio/ogg".into(), Some(5), None)
                .with_voice_note(true),
        );
        message
    }

    #[test]
    fn each_state_of_mine_has_its_own_answer() {
        for (status, state, mic) in [
            (MessageStatus::Failed, VoiceState::Failed, Mic::Waiting),
            (MessageStatus::Pending, VoiceState::Sending, Mic::Waiting),
            (MessageStatus::Sent, VoiceState::Sent, Mic::Waiting),
            (
                MessageStatus::Delivered,
                VoiceState::Delivered,
                Mic::Waiting,
            ),
            (MessageStatus::Read, VoiceState::Seen, Mic::Waiting),
            (MessageStatus::Played, VoiceState::Listened, Mic::Heard),
        ] {
            let found = VoiceState::of(&note(true, status), false).unwrap();
            assert_eq!(found, state);
            assert_eq!(found.mic(), mic);
            assert!(found.is_mine());
        }
    }

    #[test]
    fn theirs_is_new_until_this_account_plays_it() {
        // Opening the chat reads the message; it does not play the note.
        for status in [MessageStatus::Pending, MessageStatus::Read] {
            let found = VoiceState::of(&note(false, status), false).unwrap();
            assert_eq!(found, VoiceState::New);
            assert_eq!(found.mic(), Mic::New);
        }
        let found = VoiceState::of(&note(false, MessageStatus::Played), false).unwrap();
        assert_eq!(found, VoiceState::Played);
        assert_eq!(found.mic(), Mic::Heard);
        assert!(!found.is_mine());
    }

    #[test]
    fn a_note_to_yourself_is_seen_and_not_listened_to() {
        let of = |status| VoiceState::of(&note(true, status), true).unwrap();
        assert_eq!(of(MessageStatus::Sent), VoiceState::Seen);
        assert_eq!(of(MessageStatus::Pending), VoiceState::Sending);
        assert_eq!(of(MessageStatus::Played), VoiceState::Listened);
    }

    #[test]
    fn an_audio_file_and_a_text_have_no_microphone() {
        let mut file = note(false, MessageStatus::Played);
        file.media.as_mut().unwrap().is_voice_note = false;
        assert_eq!(VoiceState::of(&file, false), None);
        file.media = None;
        assert_eq!(VoiceState::of(&file, false), None);
    }

    #[test]
    fn a_size_is_offered_only_for_what_is_still_to_be_fetched() {
        let mut media = note(false, MessageStatus::Pending).media.unwrap();
        assert_eq!(size_to_fetch(&media), None);
        let file = |file_length| velo_core::DownloadableMedia {
            direct_path: "/synthetic".into(),
            media_key: vec![],
            file_enc_sha256: vec![],
            file_sha256: vec![],
            static_url: None,
            is_thumbnail: false,
            file_length,
            mime_type: "audio/ogg".into(),
            duration_secs: None,
            download_type: wacore::download::MediaType::Audio,
        };
        media.downloadable = Some(file(0));
        assert_eq!(size_to_fetch(&media), None, "the sender did not say");
        media.downloadable = Some(file(18_432));
        assert_eq!(size_to_fetch(&media), Some(18_432));
        media.data = Arc::new(vec![1]);
        assert_eq!(size_to_fetch(&media), None);
    }

    #[test]
    fn longer_notes_get_more_bars_up_to_a_limit() {
        assert_eq!(bar_count(Some(1)), 16);
        assert_eq!(bar_count(Some(3)), 16);
        assert_eq!(bar_count(Some(60)), 46);
        assert_eq!(bar_count(Some(3_600)), 46);
        assert_eq!(bar_count(None), 46);
        assert_eq!(bar_count(Some(0)), 46);
        let counts: Vec<_> = (3..=60).map(|secs| bar_count(Some(secs))).collect();
        assert!(counts.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(bar_count(Some(14)) > bar_count(Some(5)) + 5);
    }
}
