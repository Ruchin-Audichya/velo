//! The message box while a voice note is recorded.
//!
//! One row in the message box's own shape: delete, pause, the sound, the
//! time, send. Paused, the same places hold play and the microphone to carry
//! on with, so a control never moves under the pointer that is about to press
//! it.
//!
//! What is being recorded belongs to the app; this draws what it is told and
//! asks for the rest through [`InputAreaEvent`].

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Bounds, FocusHandle, MouseButton, MouseDownEvent, Pixels, Role, canvas, fill, point};

use super::*;

/// The key context of the bar. Its keys are its own: Escape does not leave
/// the chat and Space does not write one.
const CONTEXT: &str = "VoiceRecording";

/// A recording this long is asked about before Escape throws it away.
const ASK_FROM: Duration = Duration::from_secs(3);

/// How much of the live sound is kept to draw: more than any window shows, at
/// ten levels a second.
const HISTORY: usize = 300;

gpui::actions!(velo, [LeaveRecording, SendRecording, PauseOrPlayRecording]);

pub(super) fn init_bindings(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        gpui::KeyBinding::new("escape", LeaveRecording, context),
        gpui::KeyBinding::new("enter", SendRecording, context),
        gpui::KeyBinding::new("space", PauseOrPlayRecording, context),
    ]);
}

/// What the bar shows of a recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RecordingView {
    /// There is none: the message box is a message box.
    #[default]
    Off,
    /// The microphone is open, after `before` was already recorded.
    Live { before: Duration },
    /// The microphone is closed and the recording kept.
    Paused {
        length: Duration,
        /// The whole of it, 0..=100 each, once it has been measured.
        bars: Option<Arc<[u8]>>,
        can_play: bool,
        /// Play was pressed and there is nothing to play yet.
        waiting: bool,
    },
}

/// Listening to a recording before it is sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rehearsal {
    pub fraction: f32,
    pub playing: bool,
}

impl Rehearsal {
    /// Whether it is somewhere on the way, playing or stopped there. One that
    /// has played to its end is a recording at rest again.
    fn on_the_way(self) -> bool {
        self.playing || (self.fraction > 0.0 && self.fraction < 0.999)
    }
}

pub(super) struct Bar {
    pub(super) view: RecordingView,
    /// When the microphone was opened last.
    since: Option<Instant>,
    /// The levels since the recording started, newest last.
    history: Vec<f32>,
    rehearsal: Option<Rehearsal>,
    /// Voice-effect chips stay behind their control until asked for.
    pub(super) effects_open: bool,
    /// Whether to throw it away is being asked, in the row itself.
    asking: bool,
    pub(super) focus: FocusHandle,
}

impl Bar {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            view: RecordingView::Off,
            since: None,
            history: Vec::new(),
            rehearsal: None,
            effects_open: false,
            asking: false,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.view != RecordingView::Off
    }

    fn is_live(&self) -> bool {
        matches!(self.view, RecordingView::Live { .. })
    }

    fn show(&mut self, view: RecordingView) {
        let was_live = self.is_live();
        if !self.is_open() {
            self.history.clear();
        }
        self.view = view;
        match self.view {
            RecordingView::Live { .. } => {
                if !was_live {
                    self.since = Some(Instant::now());
                }
                self.asking = false;
                self.rehearsal = None;
            }
            RecordingView::Paused { .. } => {
                self.since = None;
                self.effects_open = false;
            }
            RecordingView::Off => {
                self.since = None;
                self.history.clear();
                self.rehearsal = None;
                self.effects_open = false;
                self.asking = false;
            }
        }
    }

    pub(super) fn hear(&mut self, level: f32) {
        if !self.is_live() {
            return;
        }
        if self.history.len() == HISTORY {
            self.history.remove(0);
        }
        self.history.push(level.clamp(0.0, 1.0));
    }

    /// How long the recording is by now. A pause is not part of it.
    fn length(&self) -> Duration {
        match &self.view {
            RecordingView::Off => Duration::ZERO,
            RecordingView::Live { before } => {
                *before + self.since.map(|since| since.elapsed()).unwrap_or_default()
            }
            RecordingView::Paused { length, .. } => *length,
        }
    }

    fn listening(&self) -> Option<Rehearsal> {
        self.rehearsal
            .filter(|rehearsal| !self.is_live() && rehearsal.on_the_way())
    }

    /// `m:ss`: how long it is, or how far it has been listened to.
    fn clock(&self) -> String {
        let shown = match self.listening() {
            Some(rehearsal) => self.length().mul_f32(rehearsal.fraction.clamp(0.0, 1.0)),
            None => self.length(),
        };
        let secs = shown.as_secs();
        format!("{}:{:02}", secs / 60, secs % 60)
    }

    /// The bars for a strip with room for `count`, 0..=1 each.
    fn bars(&self, count: usize) -> Vec<f32> {
        if let RecordingView::Paused {
            bars: Some(bars), ..
        } = &self.view
        {
            return fit(bars, count);
        }
        // Growing from the right, where the newest is. As the root, which is
        // nearer to how loud it sounds than the level itself.
        let from = self.history.len().saturating_sub(count);
        let mut shown = vec![0.0; count.saturating_sub(self.history.len())];
        shown.extend(self.history[from..].iter().map(|level| level.sqrt()));
        shown
    }
}

/// `bars` in `count` steps, the loudest of each.
fn fit(bars: &[u8], count: usize) -> Vec<f32> {
    if bars.is_empty() {
        return vec![0.0; count];
    }
    (0..count)
        .map(|ix| {
            let from = ix * bars.len() / count;
            let to = ((ix + 1) * bars.len() / count).clamp(from + 1, bars.len());
            let loudest = bars[from..to].iter().copied().max().unwrap_or(0);
            f32::from(loudest.min(100)) / 100.0
        })
        .collect()
}

/// A place in the row, as wide whatever stands in it.
fn slot(name: &'static str, el: impl IntoElement) -> gpui::Div {
    div()
        .debug_selector(move || name.into())
        .flex_shrink_0()
        .child(el)
}

/// Every button of the row: the same size, and the same size of icon.
fn row_button(
    id: &'static str,
    icon: Icon,
    label: &'static str,
    control: Pixels,
    metrics: Metrics,
) -> Button {
    Button::new(id)
        .ghost()
        .accessibility_label(label)
        .tooltip(label)
        .size(control)
        .p_0()
        .rounded_full()
        .flex_shrink_0()
        .cursor_pointer()
        // A child, because a button gives its own icon a size of its own.
        .child(icon.size(metrics.voice_icon()))
}

impl InputAreaView {
    /// Show this of the recording, or none.
    pub fn set_recording(&mut self, view: RecordingView, cx: &mut Context<Self>) {
        if self.recording.view != view {
            self.recording.show(view);
            cx.notify();
        }
    }

    /// How far a paused recording has been listened to. Asked on every frame
    /// of the chat, so only a change is one.
    pub fn set_rehearsal(&mut self, rehearsal: Option<Rehearsal>, cx: &mut Context<Self>) {
        if self.recording.rehearsal != rehearsal {
            self.recording.rehearsal = rehearsal;
            cx.notify();
        }
    }

    fn delete_recording(&mut self, cx: &mut Context<Self>) {
        self.recording.asking = false;
        cx.emit(InputAreaEvent::CancelRecording);
        cx.notify();
    }

    fn keep_recording(&mut self, cx: &mut Context<Self>) {
        self.recording.asking = false;
        cx.notify();
    }

    fn leave_recording(&mut self, _: &LeaveRecording, _: &mut Window, cx: &mut Context<Self>) {
        if self.recording.asking {
            self.keep_recording(cx);
        } else if self.recording.length() < ASK_FROM {
            self.delete_recording(cx);
        } else {
            // Nobody wants the question itself in the note.
            if self.recording.is_live() {
                cx.emit(InputAreaEvent::PauseRecording);
            }
            self.recording.asking = true;
            cx.notify();
        }
    }

    fn send_recording(&mut self, _: &SendRecording, window: &mut Window, cx: &mut Context<Self>) {
        // A button the keyboard is on is pressed by the same key.
        if !self.recording.focus.is_focused(window) {
            cx.propagate();
        } else if self.recording.asking {
            self.delete_recording(cx);
        } else {
            cx.emit(InputAreaEvent::StopRecording);
        }
    }

    fn pause_or_play(
        &mut self,
        _: &PauseOrPlayRecording,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.recording.focus.is_focused(window) {
            cx.propagate();
        } else if !self.recording.asking {
            self.press_pause_or_play(cx);
        }
    }

    fn press_pause_or_play(&mut self, cx: &mut Context<Self>) {
        cx.emit(if self.recording.is_live() {
            InputAreaEvent::PauseRecording
        } else {
            InputAreaEvent::ToggleRehearsal
        });
    }

    pub(super) fn render_recording(
        &self,
        control: Pixels,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("recording-bar")
            .key_context(CONTEXT)
            .track_focus(&self.recording.focus)
            .role(Role::Group)
            .aria_label(crate::tr!(Recording))
            .on_action(cx.listener(Self::leave_recording))
            .on_action(cx.listener(Self::send_recording))
            .on_action(cx.listener(Self::pause_or_play))
            .flex()
            .flex_col()
            .gap(metrics.space_sm())
            .when(self.recording.effects_open, |el| {
                el.child(self.render_effects(metrics, cx))
            })
            .child(if self.recording.asking {
                self.render_question(control, metrics, cx)
            } else {
                self.render_controls(control, metrics, cx)
            })
    }

    fn render_effects(&self, metrics: Metrics, cx: &mut Context<Self>) -> gpui::Div {
        use crate::components::voice_effects::VoiceEffect;
        let chosen = crate::labs::current().voice_effect;
        div().flex().flex_wrap().gap(metrics.space_xs()).children(
            VoiceEffect::ALL
                .into_iter()
                .enumerate()
                .map(|(index, effect)| {
                    Button::new(("voice-effect", index))
                        .ghost()
                        .small()
                        .label(effect.label())
                        .accessibility_label(effect.label())
                        .toggled(effect == chosen)
                        .rounded(metrics.radius_md())
                        .cursor_pointer()
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if crate::labs::update(move |labs| labs.voice_effect = effect).is_err()
                            {
                                log::warn!("Voice effect changed for this session only");
                            }
                            cx.notify();
                        }))
                }),
        )
    }

    /// Whether to throw it away, in the place of the controls.
    fn render_question(
        &self,
        control: Pixels,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .debug_selector(|| "recording-question".into())
            .h(control)
            .flex()
            .items_center()
            .gap(metrics.space_md())
            .pl(metrics.space_md())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(crate::tr!(DeleteThisRecording)),
            )
            .child(
                Button::new("keep-recording")
                    .ghost()
                    .rounded_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .label(crate::tr!(KeepRecording))
                    .on_click(cx.listener(|view, _, _, cx| view.keep_recording(cx))),
            )
            .child(
                Button::new("delete-recording")
                    .danger()
                    .rounded_full()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .label(crate::tr!(Delete))
                    .on_click(cx.listener(|view, _, _, cx| view.delete_recording(cx))),
            )
    }

    fn render_controls(
        &self,
        control: Pixels,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        use crate::components::voice_effects::VoiceEffect;

        let bar = &self.recording;
        let live = bar.is_live();
        let playing = bar.rehearsal.is_some_and(|rehearsal| rehearsal.playing);
        let (can_play, waiting) = match bar.view {
            RecordingView::Paused {
                can_play, waiting, ..
            } => (can_play, waiting),
            _ => (false, false),
        };
        let (icon, label) = if live {
            (
                Icon::from(ProductIcon::NotePause),
                crate::tr!(PauseRecording),
            )
        } else if waiting {
            (
                Icon::new(IconName::LoaderCircle),
                crate::tr!(PauseWhenAudioIsReady),
            )
        } else if playing {
            (Icon::from(ProductIcon::NotePause), crate::tr!(Pause))
        } else {
            (
                Icon::from(ProductIcon::NotePlay),
                crate::tr!(ListenBeforeSending),
            )
        };
        let usable = live || can_play;
        let pause_or_play = row_button("pause-recording", icon, label, control, metrics)
            .disabled(!usable)
            .when(!usable, |button| button.cursor_default())
            .when(usable, |button| {
                button.on_click(cx.listener(|view, _, _, cx| view.press_pause_or_play(cx)))
            });

        // One place for both: the voice is chosen while it is recorded, and
        // carrying on is only a question once it is not.
        let last = if live {
            let changed = crate::labs::current().voice_effect != VoiceEffect::Original;
            let icon = Icon::from(ProductIcon::NoteEffect)
                .when(changed, |icon| icon.text_color(cx.theme().primary));
            row_button(
                "voice-changer",
                icon,
                crate::tr!(VoiceChanger),
                control,
                metrics,
            )
            .on_click(cx.listener(|view, _, _, cx| {
                view.recording.effects_open = !view.recording.effects_open;
                cx.notify();
            }))
        } else {
            row_button(
                "continue-recording",
                Icon::from(ProductIcon::NoteMic),
                crate::tr!(ContinueRecording),
                control,
                metrics,
            )
            .on_click(cx.listener(|_, _, _, cx| cx.emit(InputAreaEvent::ResumeRecording)))
        };

        div()
            .h(control)
            .flex()
            .items_center()
            .gap(metrics.space_md())
            .child(slot(
                "recording-delete",
                row_button(
                    "cancel-recording",
                    Icon::from(ProductIcon::NoteTrash),
                    crate::tr!(DiscardRecording),
                    control,
                    metrics,
                )
                .on_click(cx.listener(|view, _, _, cx| view.delete_recording(cx))),
            ))
            .child(slot("recording-pause", pause_or_play))
            .child(self.render_strip(metrics, cx))
            .child(
                div()
                    .debug_selector(|| "recording-time".into())
                    .flex_shrink_0()
                    // The widest it gets, light included, so the bars beside
                    // it keep their width.
                    .w(metrics.scaled(58.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(metrics.space_sm())
                    .when(live, |el| {
                        el.child(
                            div()
                                .size(metrics.space_md())
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(cx.theme().danger),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_features(parts::tabular())
                            .text_color(cx.theme().foreground)
                            .child(bar.clock()),
                    ),
            )
            .child(slot("recording-last", last))
            .child(slot(
                "recording-send",
                crate::theme::liquid_glass::command(
                    row_button(
                        "send-recording",
                        Icon::new(IconName::ArrowUp),
                        crate::tr!(SendVoiceMessage),
                        control,
                        metrics,
                    )
                    .primary(),
                    true,
                    cx,
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(InputAreaEvent::StopRecording))),
            ))
    }

    /// The sound: as it comes in, the whole of it, and how far it has been
    /// listened to, all in the same bars.
    fn render_strip(&self, metrics: Metrics, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = &self.recording;
        let listening = bar.listening();
        let played = cx.theme().primary;
        let rest = if bar.is_live() {
            cx.theme().danger
        } else if listening.is_some() {
            parts::faint(cx)
        } else {
            cx.theme().muted_foreground
        };
        let progress = listening.map(|rehearsal| rehearsal.fraction.clamp(0.0, 1.0));
        let can_seek = !bar.is_live() && bar.rehearsal.is_some();
        let (width, gap) = (metrics.waveform_bar_width(), metrics.waveform_bar_gap());
        let (tallest, least) = (metrics.waveform_bars(), metrics.bar_thin());
        let knob = metrics.waveform_knob();
        // How many there is room for is only known once it is laid out.
        let entity = cx.entity();
        let strip: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = strip.clone();

        let sound = div()
            .id("recording-sound")
            .debug_selector(|| "recording-sound".into())
            .flex_1()
            .min_w_0()
            .h(metrics.waveform_height())
            .child(
                canvas(
                    move |bounds, _, cx| {
                        measured.set(bounds);
                        let count = ((bounds.size.width + gap) / (width + gap)).max(0.0) as usize;
                        entity.read(cx).recording.bars(count)
                    },
                    move |bounds, bars, window, _| {
                        let middle = bounds.center().y;
                        let count = bars.len().max(1) as f32;
                        for (ix, level) in bars.into_iter().enumerate() {
                            let height = (tallest * level).max(least);
                            let at = point(
                                bounds.left() + (width + gap) * ix as f32,
                                middle - height / 2.0,
                            );
                            let heard =
                                progress.is_some_and(|heard| (ix as f32 + 0.5) / count <= heard);
                            window.paint_quad(
                                fill(
                                    Bounds::new(at, gpui::size(width, height)),
                                    if heard { played } else { rest },
                                )
                                .corner_radii(width / 2.0),
                            );
                        }
                        if let Some(progress) = progress {
                            let at = point(
                                bounds.left() + bounds.size.width * progress - knob / 2.0,
                                middle - knob / 2.0,
                            );
                            window.paint_quad(
                                fill(Bounds::new(at, gpui::size(knob, knob)), played)
                                    .corner_radii(knob / 2.0),
                            );
                        }
                    },
                )
                .size_full(),
            )
            .when(can_seek, |el| {
                el.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                        let bounds = strip.get();
                        if bounds.size.width > gpui::px(0.0) {
                            let at = (event.position.x - bounds.left()) / bounds.size.width;
                            cx.emit(InputAreaEvent::SeekRehearsal(at.clamp(0.0, 1.0)));
                        }
                    }),
                )
            });
        // Time runs from the left in every language.
        gpui::left_to_right(sound)
    }

    /// One of its states, for the review window. How far it has been listened
    /// to is the player's, and comes from the app.
    #[cfg(test)]
    pub(crate) fn review_recording(&mut self, state: &str, cx: &mut Context<Self>) {
        let level = |ix: usize| ((ix as f32 * 0.62).sin() * (ix as f32 * 0.17).cos()).abs();
        let secs = Duration::from_secs;
        self.set_recording(RecordingView::Live { before: secs(7) }, cx);
        for ix in 0..HISTORY {
            self.set_level(level(ix) * 0.8, cx);
        }
        if state == "live" {
            return;
        }
        let bars: Vec<u8> = (0..240).map(|ix| (level(ix) * 100.0) as u8).collect();
        self.set_recording(
            RecordingView::Paused {
                length: secs(12),
                bars: Some(bars.into()),
                can_play: true,
                waiting: false,
            },
            cx,
        );
        self.recording.asking = state == "asking";
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::super::tests::{VisualComposerFixture, visual_setup};
    use super::*;

    fn paused(secs: u64) -> RecordingView {
        RecordingView::Paused {
            length: Duration::from_secs(secs),
            bars: Some(Arc::from([10u8, 100, 40])),
            can_play: true,
            waiting: false,
        }
    }

    fn live(secs: u64) -> RecordingView {
        RecordingView::Live {
            before: Duration::from_secs(secs),
        }
    }

    #[test]
    fn a_strip_shows_the_whole_of_a_paused_recording() {
        assert_eq!(fit(&[0, 100, 50, 20], 2), [1.0, 0.5]);
        assert_eq!(fit(&[0, 100], 4), [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(fit(&[], 3), [0.0; 3]);
        assert!(fit(&[1, 2], 0).is_empty());
    }

    #[gpui::test]
    fn a_pause_does_not_count_and_does_not_forget(cx: &mut gpui::TestAppContext) {
        let mut bar = cx.update(Bar::new);
        bar.show(live(0));
        bar.hear(0.25);
        assert_eq!(bar.bars(3), [0.0, 0.0, 0.5]);
        assert!(bar.length() < ASK_FROM);

        bar.show(paused(65));
        bar.hear(1.0);
        assert_eq!(bar.history.len(), 1, "the microphone is closed");
        assert_eq!(bar.clock(), "1:05");
        assert_eq!(bar.bars(3), [0.1, 1.0, 0.4]);

        let at = |fraction, playing| Some(Rehearsal { fraction, playing });
        bar.rehearsal = at(0.2, true);
        assert_eq!(bar.clock(), "0:13", "how far, while listening");
        bar.rehearsal = at(0.2, false);
        assert_eq!(bar.clock(), "0:13", "stopped on the way");
        bar.rehearsal = at(1.0, false);
        assert_eq!(bar.clock(), "1:05", "played to the end");

        bar.show(live(65));
        assert_eq!(bar.clock(), "1:05", "on from where it was");
        assert_eq!(bar.history.len(), 1);
        bar.show(RecordingView::Off);
        assert!(bar.history.is_empty() && bar.rehearsal.is_none());
    }

    /// The box keeps its size and every control its place, whatever the
    /// recording is doing.
    #[gpui::test]
    fn nothing_moves_between_the_states(cx: &mut gpui::TestAppContext) {
        let VisualComposerFixture { input, mut cx, .. } = visual_setup(cx);
        let mut measure = |view: RecordingView, rehearsal| {
            cx.update(|_, cx| {
                input.update(cx, |bar, cx| {
                    bar.set_recording(view, cx);
                    bar.set_rehearsal(rehearsal, cx);
                })
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let mut at = |name: &'static str| cx.debug_bounds(name);
            (
                at("message-box").expect("the box"),
                [
                    at("recording-delete"),
                    at("recording-pause"),
                    at("recording-sound"),
                    at("recording-time"),
                    at("recording-last"),
                    at("recording-send"),
                ],
            )
        };
        let (typing, _) = measure(RecordingView::Off, None);
        let (recording, places) = measure(live(9), None);
        assert_eq!(recording, typing);
        assert!(places.iter().all(Option::is_some));
        assert_eq!(measure(paused(599), None), (typing, places));
        let rehearsal = Rehearsal {
            fraction: 0.4,
            playing: true,
        };
        assert_eq!(measure(paused(12), Some(rehearsal)), (typing, places));
    }

    #[gpui::test]
    fn the_keyboard_pauses_sends_and_asks_before_it_deletes(cx: &mut gpui::TestAppContext) {
        let VisualComposerFixture { input, mut cx, .. } = visual_setup(cx);
        let asked = Rc::new(RefCell::new(Vec::new()));
        let heard = asked.clone();
        let _events = cx.update(|_, cx| {
            InputAreaView::init_bindings(cx);
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                heard.borrow_mut().push(match event {
                    InputAreaEvent::PauseRecording => "pause",
                    InputAreaEvent::ToggleRehearsal => "listen",
                    InputAreaEvent::StopRecording => "send",
                    InputAreaEvent::CancelRecording => "delete",
                    _ => "something else",
                });
            })
        });
        let show = |cx: &mut gpui::VisualTestContext, view: RecordingView| {
            cx.update(|window, cx| {
                input.update(cx, |bar, cx| bar.set_recording(view, cx));
                let focus = input.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let press = |cx: &mut gpui::VisualTestContext, keys: &str| {
            cx.simulate_keystrokes(keys);
            cx.run_until_parked();
            std::mem::take(&mut *asked.borrow_mut())
        };

        show(&mut cx, live(10));
        assert_eq!(press(&mut cx, "space"), ["pause"]);
        assert_eq!(press(&mut cx, "enter"), ["send"]);
        assert_eq!(press(&mut cx, "escape"), ["pause"], "and asks");
        show(&mut cx, paused(10));
        assert!(cx.debug_bounds("recording-question").is_some());
        assert!(press(&mut cx, "space").is_empty());
        assert!(press(&mut cx, "escape").is_empty(), "keeps it");
        assert_eq!(press(&mut cx, "space"), ["listen"]);
        assert!(press(&mut cx, "escape").is_empty());
        assert_eq!(press(&mut cx, "enter"), ["delete"]);

        show(&mut cx, RecordingView::Off);
        show(&mut cx, live(0));
        assert_eq!(
            press(&mut cx, "escape"),
            ["delete"],
            "a slip is not asked about"
        );
    }
}
