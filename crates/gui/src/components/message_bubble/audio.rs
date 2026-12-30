//! The voice message player.
//!
//! A voice note is the one attachment you cannot skim, so the bars carry the
//! only summary there is: where the loud parts are, and how far in you have
//! got. That makes the waveform a control rather than decoration — it is the
//! scrub bar, and clicking it seeks.
//!
//! It is one line: who recorded it, play, the sound, how long it is. The time
//! and the ticks are the bubble's own, placed by the code that places them
//! beside a text.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Role, SharedString, StatefulInteractiveElement as _, Styled, canvas,
    div, prelude::FluentBuilder as _,
};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::tooltip::Tooltip;
use gpui_component::{Disableable as _, Icon, IconName, Sizable as _};

use super::voice::VoiceNote;
use crate::app::WhatsAppApp;
use crate::components::parts;
use crate::components::{Avatar, ProductIcon};
use crate::theme::{ActiveProductTheme as _, Metrics};
use velo_core::MediaContent;

/// Playback speeds, in the order the chip cycles through them.
pub const SPEEDS: [f32; 6] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AudioLoadState {
    Ready,
    Downloadable,
    Downloading,
    Preparing,
    Unavailable,
}

impl AudioLoadState {
    fn from_presence(
        has_data: bool,
        can_download: bool,
        is_downloading: bool,
        is_preparing: bool,
    ) -> Self {
        if is_preparing {
            Self::Preparing
        } else if is_downloading {
            Self::Downloading
        } else if has_data {
            Self::Ready
        } else if can_download {
            Self::Downloadable
        } else {
            Self::Unavailable
        }
    }

    fn can_activate(self) -> bool {
        matches!(self, Self::Ready | Self::Downloadable | Self::Preparing)
    }
}

/// What one line of audio needs, read out before the row is built.
pub(super) struct AudioRow {
    pub media: MediaContent,
    pub message_id: String,
    /// `None` for a sound file, which nobody is pictured on.
    pub voice: Option<VoiceNote>,
    pub is_playing: bool,
    // Progress only means anything for the clip that is actually loaded; a
    // second voice note in the same conversation must not borrow its
    // position, so the list hands this row `None` unless it is the one
    // playing. Read out there rather than here: the app is already leased to
    // build this row, and reading it again panics.
    pub progress: Option<super::AudioProgress>,
    pub speed: f32,
    pub is_downloading: bool,
    pub is_preparing: bool,
    /// The widest the whole line may get, the time and the ticks included.
    pub room: Pixels,
}

/// A line of audio, and what follows the time and the ticks: the picture,
/// where [`super::voice::picture_at_end`] puts it there.
pub(super) struct AudioLine {
    pub line: AnyElement,
    pub after_time: Option<AnyElement>,
}

pub(super) fn render_audio(row: AudioRow, entity: Entity<WhatsAppApp>, cx: &App) -> AudioLine {
    let metrics = cx.product().metrics;
    let AudioRow {
        media,
        message_id,
        voice,
        is_playing,
        progress: audio,
        speed,
        is_downloading,
        is_preparing,
        room,
    } = row;
    let has_data = media.has_data();
    let state =
        AudioLoadState::from_presence(has_data, media.can_download(), is_downloading, is_preparing);

    let progress = shown_progress(audio.map_or(0.0, |audio| audio.fraction), is_playing);
    let duration = media.duration_secs.or_else(|| {
        audio
            .map(|audio| audio.total_secs as u32)
            .filter(|seconds| *seconds > 0)
    });
    let bars = resample(
        media.waveform.as_ref().map(|w| w.as_slice()),
        super::voice::bar_count(duration).min(bars_that_fit(room, voice.is_some(), metrics)),
    );

    let at_end = voice
        .as_ref()
        .is_some_and(|note| super::voice::picture_at_end(note.state));
    let picture = voice.map(|note| render_sender(note, at_end, &message_id, metrics, cx));
    let (before, after_time) = if at_end {
        (None, picture)
    } else {
        (picture, None)
    };

    let line = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(metrics.space_lg())
        .children(before)
        .child(render_play_button(
            &media,
            message_id.clone(),
            is_playing,
            state,
            entity.clone(),
            metrics,
        ))
        .child(gpui::left_to_right(render_waveform(
            bars,
            progress,
            message_id.clone(),
            has_data && state == AudioLoadState::Ready,
            entity.clone(),
            metrics,
            cx,
        )))
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(metrics.space_sm())
                .child(
                    div()
                        .font_features(parts::tabular())
                        .text_size(metrics.text_meta())
                        .text_color(cx.theme().muted_foreground)
                        .child(format_clock(duration.map(|secs| secs_left(secs, progress)))),
                )
                .when(is_playing, |el| {
                    el.child(render_speed(&message_id, speed, entity, metrics, cx))
                }),
        )
        .into_any_element();
    AudioLine { line, after_time }
}

/// Who recorded it, with the microphone that says how far it got.
fn render_sender(
    note: VoiceNote,
    at_end: bool,
    message_id: &str,
    metrics: Metrics,
    cx: &App,
) -> AnyElement {
    let product = cx.product();
    let state = note.state;
    let sender = note.sender.unwrap_or_default();
    let label = state.mic_label();
    let ground = product.hsla(if state.is_mine() {
        product.palette.message_sent
    } else {
        product.palette.message_received
    });
    // As far from the bubble's side as from its top and bottom. A line of
    // text needs more there, and that is what the bubble's padding is for.
    let inset = metrics.bubble_padding_y() - metrics.bubble_padding_x();
    let overhang = -metrics.space_xs();
    let id: SharedString = format!("voice-mic-{message_id}").into();
    let selector = id.clone();
    div()
        .id(id)
        .debug_selector(move || selector.to_string())
        .relative()
        .flex_shrink_0()
        .map(|el| if at_end { el.mr(inset) } else { el.ml(inset) })
        .role(Role::Image)
        .aria_label(label)
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .child(
            Avatar::new(sender.jid, &sender.name, metrics.voice_picture())
                .picture(sender.picture, None),
        )
        .child(
            div()
                .absolute()
                .bottom(overhang)
                .map(|el| {
                    if at_end {
                        el.left(overhang)
                    } else {
                        el.right(overhang)
                    }
                })
                .size(metrics.voice_mic())
                .rounded_full()
                .bg(ground)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::from(ProductIcon::NoteMic)
                        .size(metrics.voice_mic_icon())
                        .text_color(state.mic_colour(cx)),
                ),
        )
        .into_any_element()
}

fn render_play_button(
    media: &MediaContent,
    message_id: String,
    is_playing: bool,
    state: AudioLoadState,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
) -> impl IntoElement + use<> {
    let data = media.data.clone();
    let downloadable = media.downloadable.clone();
    let id: SharedString = format!("play-{message_id}").into();
    let icon = match state {
        AudioLoadState::Downloadable => Icon::new(IconName::ArrowDown),
        AudioLoadState::Downloading => Icon::new(IconName::LoaderCircle),
        // The preparation is still cancellable as a playback intent: a
        // second tap must be able to pause it before the stream exists.
        AudioLoadState::Ready | AudioLoadState::Preparing if is_playing => {
            ProductIcon::NotePause.into()
        }
        _ => ProductIcon::NotePlay.into(),
    };
    let label: SharedString = match state {
        AudioLoadState::Ready if is_playing => crate::tr!(Pause).into(),
        AudioLoadState::Ready => crate::tr!(Play).into(),
        AudioLoadState::Downloadable => {
            match super::voice::size_to_fetch(media).and_then(super::media::format_bytes) {
                Some(size) => format!("{} · {size}", crate::tr!(DownloadAudio)).into(),
                None => crate::tr!(DownloadAudio).into(),
            }
        }
        AudioLoadState::Downloading => crate::tr!(DownloadingAudio).into(),
        AudioLoadState::Preparing if is_playing => crate::tr!(PauseWhenAudioIsReady).into(),
        AudioLoadState::Preparing => crate::tr!(PlayWhenAudioIsReady).into(),
        AudioLoadState::Unavailable => crate::tr!(AudioUnavailable).into(),
    };
    // Easier to hit than the icon is large, without pushing its neighbours.
    let frame = metrics.icon_button();
    let spare = (metrics.voice_icon() - frame) / 2.0;

    Button::new(id)
        // A child, because a button gives its own icon a size of its own.
        .child(icon.size(metrics.voice_icon()))
        .text()
        .w(frame)
        .h(frame)
        .mx(spare)
        .rounded_full()
        .disabled(!state.can_activate())
        .accessibility_label(label.clone())
        .tooltip(label)
        .when(state.can_activate(), |button| button.cursor_pointer())
        .on_click(move |_, _window, cx| {
            cx.stop_propagation();
            let message_id = message_id.clone();
            entity.update(cx, |app, cx| {
                if !data.is_empty() {
                    app.toggle_audio(message_id, (*data).clone(), cx);
                } else if let Some(dl) = downloadable.clone() {
                    app.toggle_audio_lazy(message_id, dl, cx);
                }
            });
        })
}

/// The bars, and the scrub they double as.
///
/// The click is handled on the strip rather than per bar: a bar is 2px wide,
/// and a target that narrow would make seeking a game of precision.
fn render_waveform(
    bars: Vec<u8>,
    progress: f32,
    message_id: String,
    can_seek: bool,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    let id: SharedString = format!("waveform-{message_id}").into();
    let seek_id = message_id.to_string();
    let height = metrics.waveform_height();
    let played = cx.theme().primary;
    let remaining = parts::faint(cx);
    let knob = metrics.waveform_knob();
    let tallest = metrics.waveform_bars();
    let count = bars.len().max(1);
    // As wide as its bars: a click and the playhead are fractions of it.
    let width = metrics.waveform_bar_width() * count as f32
        + metrics.waveform_bar_gap() * (count - 1) as f32;

    // A pointer position is in window coordinates; turning it into a fraction
    // needs the strip's own resolved bounds, which only exist after layout.
    // The canvas captures them in prepaint for the handler to read.
    let strip: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
    let measured = strip.clone();

    div()
        .id(id)
        .relative()
        .w(width)
        .min_w_0()
        .h(height)
        .flex()
        .items_center()
        .gap(metrics.waveform_bar_gap())
        .child(
            canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .when(can_seek, move |el| {
            el.cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _w, cx| {
                    let fraction = seek_fraction(event.position.x, strip.get());
                    entity.update(cx, |app, cx| app.seek_audio(&seek_id, fraction, cx));
                })
                .on_click(|event, _, cx| {
                    if event.click_count() >= 2 {
                        cx.stop_propagation();
                    }
                })
        })
        .children(bars.into_iter().enumerate().map(move |(ix, level)| {
            let position = (ix as f32 + 0.5) / count as f32;
            div()
                .w(metrics.waveform_bar_width())
                // A floor so silence still reads as part of the clip rather
                // than a gap in it.
                .h((tallest * (level as f32 / 100.0)).max(metrics.bar_thin()))
                .rounded_full()
                .bg(if position <= progress {
                    played
                } else {
                    remaining
                })
        }))
        // Only while there is something to point at: a playhead parked at zero
        // on an unplayed note is noise.
        .when(progress > 0.0, |el| {
            el.child(
                div()
                    .absolute()
                    .top((height - knob) / 2.0)
                    .left(gpui::relative(progress))
                    .ml(-knob / 2.0)
                    .size(knob)
                    .rounded_full()
                    .bg(played),
            )
        })
}

/// 1× / 1.5× / 2×, cycled by clicking. Only there while the note plays.
///
/// A `Button`, because changing playback speed is a command: a styled `div`
/// carries no focus handle and no keyboard activation, so the control was
/// reachable with a pointer and by nothing else.
fn render_speed(
    message_id: &str,
    speed: f32,
    entity: Entity<WhatsAppApp>,
    metrics: Metrics,
    cx: &App,
) -> impl IntoElement + use<> {
    Button::new(
        // Per message: a GPUI id is scoped to its first identified ancestor,
        // and every voice note in a conversation is a sibling of the rest, so
        // one constant made them all the same element.
        SharedString::from(format!("playback-speed-{message_id}")),
    )
    .label(format_speed(speed))
    .text()
    .xsmall()
    .flex_shrink_0()
    .font_features(parts::tabular())
    .font_weight(gpui::FontWeight::SEMIBOLD)
    .text_size(metrics.text_meta())
    .text_color(cx.theme().foreground)
    .tooltip(crate::tr!(PlaybackSpeed))
    .cursor_pointer()
    .on_click(move |_, _window, cx| {
        cx.stop_propagation();
        entity.update(cx, |app, cx| app.cycle_playback_speed(cx));
    })
}

/// How far to draw it. A note that has played to its end is a note at rest.
fn shown_progress(fraction: f32, is_playing: bool) -> f32 {
    if !is_playing && fraction >= 0.999 {
        0.0
    } else {
        fraction.clamp(0.0, 1.0)
    }
}

/// Where a click at `x` falls along `bounds`, as `0.0..=1.0`.
pub fn seek_fraction(x: Pixels, bounds: Bounds<Pixels>) -> f32 {
    let width = f32::from(bounds.size.width);
    if width <= 0.0 {
        return 0.0;
    }
    ((f32::from(x) - f32::from(bounds.origin.x)) / width).clamp(0.0, 1.0)
}

/// Fit an envelope of any length onto `target` bars.
///
/// Both producers emit 64 buckets, so the common path is a plain resample;
/// the general form exists because the field is `bytes` on the wire and a
/// sender is free to send any length. No envelope at all yields a flat row
/// rather than an invented shape.
pub fn resample(source: Option<&[u8]>, target: usize) -> Vec<u8> {
    const FLAT: u8 = 30;

    let Some(source) = source.filter(|s| !s.is_empty()) else {
        return vec![FLAT; target];
    };
    (0..target)
        .map(|ix| {
            // Every output bar averages the input range it covers, so
            // downsampling cannot drop a peak between two sampled points.
            let start = ix * source.len() / target;
            let end = ((ix + 1) * source.len())
                .div_ceil(target)
                .clamp(start + 1, source.len());
            let slice = &source[start..end];
            let sum: u32 = slice.iter().map(|&v| u32::from(v)).sum();
            (sum / slice.len() as u32).min(100) as u8
        })
        .collect()
}

/// `m:ss`, or a placeholder when the length is unknown.
fn format_clock(secs: Option<u32>) -> String {
    match secs {
        Some(secs) => velo_core::format_duration(secs),
        None => "--:--".to_string(),
    }
}

fn format_speed(speed: f32) -> String {
    // No trailing `.0`: `1×` reads as a speed, `1.0×` reads as a measurement.
    if (speed.fract()).abs() < f32::EPSILON {
        format!("{speed:.0}×")
    } else if ((speed * 10.0).fract()).abs() < 0.01 {
        format!("{speed:.1}×")
    } else {
        format!("{speed:.2}×")
    }
}
/// The length of a note at rest, and what is left of one that is playing.
fn secs_left(duration: u32, progress: f32) -> u32 {
    (duration as f32 * (1.0 - progress)).ceil() as u32
}

/// How many bars leave space for everything else on the line, so a note in a
/// narrow window is a shorter one and not a second line.
fn bars_that_fit(room: Pixels, pictured: bool, metrics: Metrics) -> usize {
    const FEWEST: usize = 10;
    // The picture, the icon, the length, the speed, the time and the ticks.
    let rest = metrics.scaled(if pictured { 260.0 } else { 210.0 });
    let step = metrics.waveform_bar_width() + metrics.waveform_bar_gap();
    (((room - rest) / step).max(0.0) as usize).max(FEWEST)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    #[test]
    fn audio_control_shows_fetch_and_preparation_as_distinct_states() {
        use AudioLoadState as State;

        assert_eq!(
            State::from_presence(false, true, false, false),
            State::Downloadable
        );
        assert_eq!(
            State::from_presence(false, true, true, false),
            State::Downloading
        );
        assert_eq!(
            State::from_presence(true, true, false, true),
            State::Preparing
        );
        assert_eq!(State::from_presence(true, true, false, false), State::Ready);
        assert_eq!(
            State::from_presence(false, false, false, false),
            State::Unavailable
        );
        assert!(State::Downloadable.can_activate());
        assert!(State::Ready.can_activate());
        assert!(!State::Downloading.can_activate());
        assert!(State::Preparing.can_activate());
        assert!(!State::Unavailable.can_activate());
    }

    #[test]
    fn audio_released_from_memory_is_fetchable_again() {
        // A retained chat may release bytes after its reader leaves; the
        // daemon can still have them, but this row does not promise that.
        let state = AudioLoadState::from_presence(false, true, false, false);
        assert_eq!(state, AudioLoadState::Downloadable);
    }

    #[test]
    fn an_absent_envelope_draws_flat_rather_than_inventing_a_shape() {
        let bars = resample(None, 8);
        assert_eq!(bars.len(), 8);
        assert!(bars.iter().all(|&b| b == bars[0]));
    }

    #[test]
    fn an_empty_envelope_is_treated_as_absent() {
        assert_eq!(resample(Some(&[]), 4), resample(None, 4));
    }

    #[test]
    fn the_common_case_is_a_straight_resample() {
        let source: Vec<u8> = (0..64).map(|i| (i * 100 / 63) as u8).collect();
        let bars = resample(Some(&source), 48);
        assert_eq!(bars.len(), 48);
        // Monotonic in, monotonic out.
        assert!(bars.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn downsampling_averages_rather_than_dropping_peaks() {
        // A peak sitting between two sampled points would vanish under naive
        // nearest-neighbour picking.
        let source = [0, 100, 0, 0, 0, 100, 0, 0];
        let bars = resample(Some(&source), 4);
        assert_eq!(bars.len(), 4);
        assert!(bars.iter().any(|&b| b > 0), "the peaks survived");
    }

    #[test]
    fn upsampling_a_short_envelope_fills_every_bar() {
        let bars = resample(Some(&[10, 90]), 8);
        assert_eq!(bars.len(), 8);
        assert!(bars.iter().all(|&b| b > 0));
    }

    #[test]
    fn levels_stay_inside_the_drawable_range() {
        let bars = resample(Some(&[255, 255, 255]), 4);
        assert!(bars.iter().all(|&b| b <= 100));
    }

    #[test]
    fn the_length_counts_down_while_it_plays_and_comes_back() {
        assert_eq!(secs_left(14, shown_progress(0.0, false)), 14);
        assert_eq!(secs_left(20, shown_progress(0.25, true)), 15);
        assert_eq!(secs_left(20, shown_progress(0.25, false)), 15, "paused");
        assert_eq!(secs_left(20, shown_progress(1.0, true)), 0);
        assert_eq!(secs_left(20, shown_progress(1.0, false)), 20);
    }

    #[test]
    fn a_narrow_bubble_gets_fewer_bars() {
        let metrics = Metrics::default();
        assert!(bars_that_fit(px(500.0), true, metrics) >= 46);
        assert!(bars_that_fit(px(330.0), true, metrics) < 20);
        assert_eq!(bars_that_fit(px(100.0), true, metrics), 10);
    }

    fn strip() -> Bounds<Pixels> {
        Bounds {
            origin: point(px(100.0), px(0.0)),
            size: size(px(200.0), px(28.0)),
        }
    }

    #[test]
    fn a_click_maps_to_its_position_along_the_strip() {
        assert!((seek_fraction(px(100.0), strip()) - 0.0).abs() < f32::EPSILON);
        assert!((seek_fraction(px(200.0), strip()) - 0.5).abs() < f32::EPSILON);
        assert!((seek_fraction(px(300.0), strip()) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_drag_past_either_edge_clamps() {
        assert_eq!(seek_fraction(px(-50.0), strip()), 0.0);
        assert_eq!(seek_fraction(px(9_999.0), strip()), 1.0);
    }

    #[test]
    fn a_zero_width_strip_cannot_divide_by_zero() {
        let collapsed = Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(0.0), px(28.0)),
        };
        assert_eq!(seek_fraction(px(10.0), collapsed), 0.0);
    }

    #[test]
    fn speeds_read_as_speeds() {
        assert_eq!(format_speed(1.0), "1×");
        assert_eq!(format_speed(1.5), "1.5×");
        assert_eq!(format_speed(1.25), "1.25×");
        assert_eq!(format_speed(2.5), "2.5×");
        assert_eq!(format_speed(2.0), "2×");
    }

    #[test]
    fn an_unknown_length_shows_a_placeholder_not_zero() {
        assert_eq!(format_clock(None), "--:--");
        assert_eq!(format_clock(Some(14)), "0:14");
    }
}
