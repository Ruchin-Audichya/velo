//! What the line under the name says: the time, or the one thing that is
//! wrong.

use super::*;
use crate::components::ProductIcon;
use gpui_component::Icon;
use velo_core::{ActiveCall, CallAudioStatus, CallTrouble, VideoStream};

/// What is worth more than the time, the most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Matter {
    /// Our microphone picks nothing up, so they cannot hear us at all.
    Unheard,
    NothingArrives,
    TheyBreakUp,
    WeBreakUp,
    /// Their picture does not move any more.
    VideoStopped,
    /// They would like to see us.
    AskedForVideo,
}

pub(super) struct Said {
    pub matter: Option<Matter>,
    pub text: String,
    /// A small sign on their face.
    pub sign: Option<ProductIcon>,
    /// Why, for whoever points at it.
    pub hint: Option<&'static str>,
}

fn matter(
    muted: bool,
    audio: Option<&CallAudioStatus>,
    video_stopped: bool,
    asked_for_video: bool,
) -> Option<Matter> {
    let unheard = audio
        .is_some_and(|audio| !muted && audio.unheard_ms >= crate::app::UNHEARD_AFTER_MS)
        .then_some(Matter::Unheard);
    let trouble = audio
        .and_then(|audio| audio.trouble)
        .map(|trouble| match trouble {
            CallTrouble::NothingArrives => Matter::NothingArrives,
            CallTrouble::TheyBreakUp => Matter::TheyBreakUp,
            CallTrouble::WeBreakUp => Matter::WeBreakUp,
        });
    unheard
        .or(trouble)
        .or(video_stopped.then_some(Matter::VideoStopped))
        .or(asked_for_video.then_some(Matter::AskedForVideo))
}

pub(super) fn of(call: &ActiveCall, app: &WhatsAppApp, cx: &App) -> Said {
    let matter = matter(
        call.muted,
        app.call_audio(cx),
        call.video.is_on(VideoStream::Remote) && app.call_picture_is_still(cx),
        app.call_video_requested(cx) && !app.call_video_showing(cx),
    );
    let (text, sign, hint) = match matter {
        None => return time(call),
        Some(Matter::Unheard) => (
            crate::tr!(YourMicrophoneIsSilent),
            Some(ProductIcon::MicOff),
            Some(crate::tr!(YourMicrophoneIsSilentHint)),
        ),
        Some(Matter::NothingArrives) => (
            crate::tr!(CallNothingArrives),
            Some(ProductIcon::VolumeOff),
            Some(crate::tr!(CallNothingArrivesHint)),
        ),
        Some(Matter::TheyBreakUp) => (
            crate::tr!(CallTheyBreakUp),
            Some(ProductIcon::SignalLow),
            Some(crate::tr!(CallTheyBreakUpHint)),
        ),
        Some(Matter::WeBreakUp) => (
            crate::tr!(CallWeBreakUp),
            Some(ProductIcon::Ear),
            Some(crate::tr!(CallWeBreakUpHint)),
        ),
        Some(Matter::VideoStopped) => (
            crate::tr!(TheirVideoStopped),
            Some(ProductIcon::Pause),
            None,
        ),
        Some(Matter::AskedForVideo) => (crate::tr!(TheyWantVideo), None, None),
    };
    Said {
        matter,
        text: text.to_owned(),
        sign,
        hint,
    }
}

fn time(call: &ActiveCall) -> Said {
    Said {
        matter: None,
        text: call.elapsed_label(),
        sign: None,
        hint: None,
    }
}

impl Said {
    /// Something the connection or a device does wrong, not a wish of theirs.
    pub fn is_trouble(&self) -> bool {
        self.matter
            .is_some_and(|matter| matter != Matter::AskedForVideo)
    }
}

/// Why it is so, on a piece of its own.
pub(super) fn hint(text: &'static str, setting: Setting, ink: &Ink) -> AnyElement {
    setting
        .piece(setting.u(18.), ink)
        .debug_selector(|| "call-hint".into())
        .w(setting.u(WIDTH))
        .px(setting.u(14.))
        .py(setting.u(11.))
        .text_size(setting.u(14.))
        .line_height(setting.u(19.5))
        .text_color(ink.strong)
        .child(text)
        .into_any_element()
}

/// The sign on a face, in the colour of what it says.
pub(super) fn sign(icon: ProductIcon, colour: Hsla, setting: Setting, ink: &Ink) -> Div {
    div()
        .absolute()
        .right(-setting.u(4.))
        .bottom(-setting.u(3.))
        .size(setting.u(22.))
        .rounded_full()
        .border_2()
        .border_color(ink.ground)
        .bg(colour)
        .flex()
        .items_center()
        .justify_center()
        .text_color(gpui::black().opacity(0.85))
        .child(Icon::new(icon).size(setting.u(12.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn being_unheard_is_said_before_a_weak_line_and_that_before_a_wish() {
        let audio = |unheard_ms, trouble| CallAudioStatus {
            unheard_ms,
            trouble,
            ..review_audio()
        };
        let silent = crate::app::UNHEARD_AFTER_MS;
        let weak = Some(CallTrouble::WeBreakUp);
        let of = |muted, audio: &CallAudioStatus| matter(muted, Some(audio), true, true);
        assert_eq!(of(false, &audio(silent, weak)), Some(Matter::Unheard));
        // Muted by hand is not a microphone that fails.
        assert_eq!(of(true, &audio(silent, weak)), Some(Matter::WeBreakUp));
        assert_eq!(of(true, &audio(silent, None)), Some(Matter::VideoStopped));
        assert_eq!(
            matter(false, None, false, true),
            Some(Matter::AskedForVideo)
        );
        assert_eq!(matter(false, Some(&audio(0, None)), false, false), None);
    }

    fn review_audio() -> CallAudioStatus {
        CallAudioStatus {
            microphone: String::new(),
            speaker: String::new(),
            microphone_level: 0,
            speaker_level: 0,
            unheard_ms: 0,
            trouble: None,
        }
    }
}
