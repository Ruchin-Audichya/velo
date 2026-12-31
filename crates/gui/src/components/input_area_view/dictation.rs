//! Voice typing in the composer: the button, the words as they are said, and
//! the one download it needs the first time.
//!
//! Everything about it lives here. The rest of the composer only asks whether
//! it is on, because while it is the field is the engine's to write in.

use super::*;
use gpui::Window;
use velo_speech::{DOWNLOAD_BYTES, Download, Event, Voice};

/// How often the level moves, and the quiet is measured.
const TICK: Duration = Duration::from_millis(100);

/// Nobody has said a word for this long: the microphone is not left open on
/// somebody who walked away.
const QUIET: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Dictation {
    state: State,
    /// Something to say above the field, until it is dismissed or outdated.
    notice: Option<Notice>,
    /// Whether the languages are listed while it listens.
    languages_open: bool,
}

#[derive(Default)]
enum State {
    #[default]
    Off,
    /// The voice model is not here, and the offer to fetch it is.
    Offered,
    Fetching {
        download: Download,
        _watch: Task<()>,
    },
    Listening(Box<Listening>),
}

struct Listening {
    /// Absent in a test, which says the words itself.
    engine: Option<velo_speech::Dictation>,
    /// Where in the field the dictation begins, in bytes.
    at: usize,
    /// What of the field is the dictation's, separating spaces included.
    written: String,
    began: Instant,
    /// The last time there was something new to write.
    heard: Instant,
    /// The engine has its model and is keeping up.
    ready: bool,
    /// The microphone has closed and the last words are being settled.
    finishing: bool,
    _watch: Vec<Task<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Notice {
    Ready,
    DownloadFailed,
    NoMicrophone,
    /// It finished without a word: a muted microphone, or the wrong one.
    NothingHeard,
    /// The engine ended before it had listened to anything.
    NotStarted,
    Stopped,
}

impl Notice {
    fn text(self) -> &'static str {
        match self {
            Self::Ready => crate::tr!(VoiceTypingReady),
            Self::DownloadFailed => crate::tr!(VoiceTypingDownloadFailed),
            Self::NoMicrophone => crate::tr!(VoiceTypingNoMicrophone),
            Self::NothingHeard => crate::tr!(VoiceTypingNothingHeard),
            Self::NotStarted => crate::tr!(VoiceTypingNotStarted),
            Self::Stopped => crate::tr!(VoiceTypingStopped),
        }
    }
}

/// Where the voice model is kept, or would be.
pub(crate) fn voice() -> Option<Voice> {
    velo_ipc::data_dir().map(|dir| Voice::at(dir.join("voice")))
}

/// Whole megabytes, the unit a download is advertised in.
pub(crate) const fn megabytes(bytes: u64) -> u64 {
    (bytes + 500_000) / 1_000_000
}

/// One button for each language, and one for having it detected.
pub(crate) fn language_choices(
    metrics: Metrics,
    pick: impl Fn(Option<&'static str>, &mut Window, &mut App) + Clone + 'static,
) -> gpui::Div {
    let chosen = crate::labs::current()
        .dictation_language()
        .map(|(code, _)| code);
    div().flex().flex_wrap().gap(metrics.space_xs()).children(
        std::iter::once((None, crate::tr!(DetectLanguage)))
            .chain(
                velo_speech::LANGUAGES
                    .into_iter()
                    .map(|(code, name)| (Some(code), name)),
            )
            .enumerate()
            .map(move |(index, (code, name))| {
                let pick = pick.clone();
                Button::new(("dictation-language", index))
                    .map(|button| {
                        if code == chosen {
                            button.primary()
                        } else {
                            button.outline()
                        }
                    })
                    .small()
                    .label(name)
                    .accessibility_label(name)
                    .toggled(code == chosen)
                    .rounded(metrics.radius_md())
                    .cursor_pointer()
                    .on_click(move |_, window, cx| pick(code, window, cx))
            }),
    )
}

pub(crate) fn save_language(code: Option<&'static str>) {
    if crate::labs::update(|labs| labs.dictation_language = code.map(str::to_owned)).is_err() {
        log::warn!("Voice typing language changed for this session only");
    }
}

impl InputAreaView {
    /// Whether the field is being written by voice, and so not by hand.
    pub(super) const fn dictating(&self) -> bool {
        matches!(self.dictation.state, State::Listening(_))
    }

    /// The button: start, or offer what starting needs.
    fn press_dictation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dictation.notice = None;
        match self.dictation.state {
            State::Off if voice().is_some_and(|voice| voice.installed()) => {
                self.start_dictation(window, cx);
            }
            State::Off => self.dictation.state = State::Offered,
            State::Offered => self.dictation.state = State::Off,
            State::Fetching { .. } | State::Listening(_) => {}
        }
        cx.notify();
    }

    fn fetch_voice(&mut self, cx: &mut Context<Self>) {
        let Some(voice) = voice() else {
            self.dictation.notice = Some(Notice::DownloadFailed);
            return;
        };
        let download = voice.download();
        let finished = download.finished();
        let watch = cx.spawn(async move |view: WeakEntity<Self>, cx| {
            let result = loop {
                if let Ok(result) = finished.try_recv() {
                    break result;
                }
                crate::platform::sleep(TICK * 2).await;
                if view.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            };
            let _ = view.update(cx, |view, cx| {
                // Not straight into listening: minutes may have passed, and
                // a microphone opens when somebody asks for it.
                (view.dictation.state, view.dictation.notice) = match result {
                    Ok(()) => (State::Off, Some(Notice::Ready)),
                    Err(_) => (State::Offered, Some(Notice::DownloadFailed)),
                };
                cx.notify();
            });
        });
        self.dictation.notice = None;
        self.dictation.state = State::Fetching {
            download,
            _watch: watch,
        };
        cx.notify();
    }

    fn start_dictation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(voice) = voice() else { return };
        let language = crate::labs::current()
            .dictation_language()
            .map(|(code, _)| code);
        match velo_speech::Dictation::start(voice.path(), language) {
            Ok(engine) => self.listen(Some(engine), window, cx),
            Err(error) => {
                log::warn!("Voice typing could not start: {error}");
                self.dictation.notice = Some(Notice::NoMicrophone);
                cx.notify();
            }
        }
    }

    fn listen(
        &mut self,
        engine: Option<velo_speech::Dictation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut watch = Vec::new();
        if let Some(engine) = &engine {
            let events = engine.events();
            watch.push(cx.spawn_in(window, async move |view, cx| {
                while let Ok(event) = events.recv().await {
                    if view
                        .update_in(cx, |view, window, cx| view.hear(event, window, cx))
                        .is_err()
                    {
                        return;
                    }
                }
            }));
            watch.push(cx.spawn(async move |view: WeakEntity<Self>, cx| {
                loop {
                    crate::platform::sleep(TICK).await;
                    if view.update(cx, |view, cx| view.tick_dictation(cx)).is_err() {
                        return;
                    }
                }
            }));
        }
        self.emoji_open = false;
        self.dismiss_mentions(cx);
        self.levels.fill(0.);
        let now = Instant::now();
        self.dictation.notice = None;
        self.dictation.state = State::Listening(Box::new(Listening {
            engine,
            at: self.input.read(cx).selected_range().end,
            written: String::new(),
            began: now,
            heard: now,
            ready: false,
            finishing: false,
            _watch: watch,
        }));
        self.input.update(cx, |field, cx| {
            field.set_placeholder(crate::tr!(VoiceTypingListening), window, cx);
        });
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    fn tick_dictation(&mut self, cx: &mut Context<Self>) {
        let State::Listening(listening) = &self.dictation.state else {
            return;
        };
        let level = listening
            .engine
            .as_ref()
            .map_or(0., velo_speech::Dictation::level);
        let quiet = !listening.finishing && listening.heard.elapsed() >= QUIET;
        self.set_level(level, cx);
        if quiet {
            self.finish_dictation(cx);
        }
    }

    /// What the engine says, into the field.
    fn hear(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // Loading was the engine's time, not the speaker's.
            Event::Ready => {
                if let State::Listening(listening) = &mut self.dictation.state {
                    listening.heard = Instant::now();
                    listening.ready = true;
                }
            }
            Event::Text(text) => self.write_dictation(&text, window, cx),
            Event::Done(text) => {
                self.write_dictation(&text, window, cx);
                self.end_dictation(window, cx);
                if text.is_empty() {
                    self.dictation.notice = Some(Notice::NothingHeard);
                }
            }
            Event::Failed(error) => {
                log::warn!("Voice typing stopped: {error}");
                let ready = matches!(&self.dictation.state, State::Listening(it) if it.ready);
                self.end_dictation(window, cx);
                self.dictation.notice = Some(if ready {
                    Notice::Stopped
                } else {
                    Notice::NotStarted
                });
            }
        }
    }

    /// Replace what the dictation has written so far with `text`. Only its
    /// own words are touched, so a draft around them keeps its mentions.
    fn write_dictation(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let State::Listening(listening) = &mut self.dictation.state else {
            return;
        };
        let whole = self.input.read(cx).text().to_string();
        let end = listening.at + listening.written.len();
        // The field is read-only meanwhile, so this only fails for a change
        // nobody foresaw, and then the words there are not ours to replace.
        let (Some(before), Some(after)) = (whole.get(..listening.at), whole.get(end..)) else {
            return;
        };
        let mut written = String::new();
        if !text.is_empty() {
            if before
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_whitespace())
            {
                written.push(' ');
            }
            written.push_str(text);
            if after.chars().next().is_some_and(|c| !c.is_whitespace()) {
                written.push(' ');
            }
        }
        if written == listening.written {
            return;
        }
        let from = before.encode_utf16().count();
        let range = from..from + listening.written.encode_utf16().count();
        self.input.update(cx, |field, cx| {
            field.set_readonly(false, cx);
            field.replace_text_in_range(Some(range), &written, window, cx);
            field.set_readonly(true, cx);
        });
        listening.written = written;
        listening.heard = Instant::now();
        cx.notify();
    }

    /// Close the microphone. The words settle and [`Event::Done`] ends it.
    pub fn finish_dictation(&mut self, cx: &mut Context<Self>) {
        if let State::Listening(listening) = &mut self.dictation.state
            && !listening.finishing
        {
            listening.finishing = true;
            if let Some(engine) = &mut listening.engine {
                engine.finish();
            }
            cx.notify();
        }
    }

    /// Take back everything it wrote and stop. Whether there was anything to
    /// stop, which is what the window asks when Escape is pressed.
    pub fn discard_dictation(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.dictating() {
            return false;
        }
        self.write_dictation("", window, cx);
        self.end_dictation(window, cx);
        true
    }

    /// Stop now. The words so far are ordinary text in the field from here.
    pub(super) fn end_dictation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dictating() {
            return;
        }
        self.dictation.state = State::Off;
        self.dictation.languages_open = false;
        self.levels.fill(0.);
        self.input.update(cx, |field, cx| {
            field.set_readonly(false, cx);
            field.set_placeholder(crate::tr!(TypeAMessage), window, cx);
        });
        cx.notify();
    }

    fn pick_language(
        &mut self,
        code: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        save_language(code);
        self.dictation.languages_open = false;
        // The engine is told once, when it starts. What was said stays.
        if self.dictating() {
            self.end_dictation(window, cx);
            self.start_dictation(window, cx);
        }
        cx.notify();
    }

    /// The button beside the emoji one, or nothing on a computer that cannot
    /// run the engine.
    pub(super) fn render_dictation_button(
        &self,
        control: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        velo_speech::supported().then(|| {
            let enabled = !self.edit_pending;
            tool(
                "dictate",
                Icon::new(ProductIcon::VoiceTyping),
                crate::tr!(VoiceTyping),
                control,
            )
            .debug_selector(|| "dictate".into())
            .disabled(!enabled)
            .when(enabled, |button| button.cursor_pointer())
            .on_click(cx.listener(|view, _, window, cx| view.press_dictation(window, cx)))
        })
    }

    /// In place of the buttons on the right while it listens: the two ways
    /// out, the way the recording strip has them.
    pub(super) fn render_dictation_controls(
        &self,
        control: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let finishing =
            matches!(&self.dictation.state, State::Listening(listening) if listening.finishing);
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .child(
                tool(
                    "dictation-discard",
                    Icon::new(IconName::Close),
                    crate::tr!(VoiceTypingDiscard),
                    control,
                )
                .debug_selector(|| "dictation-discard".into())
                .cursor_pointer()
                .on_click(cx.listener(|view, _, window, cx| {
                    view.discard_dictation(window, cx);
                })),
            )
            .child(
                Button::new("dictation-done")
                    .icon(IconName::Check)
                    // Its glyph is three quarters of this: half the cell, as
                    // in the tools, and so is the wheel that takes its place.
                    .with_size(control * (2. / 3.))
                    .primary()
                    .accessibility_label(crate::tr!(VoiceTypingFinish))
                    .tooltip(crate::tr!(VoiceTypingFinish))
                    .debug_selector(|| "dictation-done".into())
                    .w(control)
                    .h(control)
                    .rounded_full()
                    .loading(finishing)
                    .disabled(finishing)
                    .when(!finishing, |button| button.cursor_pointer())
                    .on_click(cx.listener(|view, _, _, cx| view.finish_dictation(cx))),
            )
    }

    /// What it has to say above the field.
    pub(super) fn render_dictation(
        &self,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let body = match &self.dictation.state {
            State::Off => None,
            State::Offered => Some(self.render_voice_offer(metrics, cx).into_any_element()),
            State::Fetching { download, .. } => Some(
                render_fetching(download.fetched(), metrics, cx)
                    .child(
                        div().flex().child(
                            Button::new("voice-stop")
                                .outline()
                                .small()
                                .label(crate::tr!(Cancel))
                                .cursor_pointer()
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.dictation.state = State::Off;
                                    cx.notify();
                                })),
                        ),
                    )
                    .into_any_element(),
            ),
            State::Listening(listening) => Some(
                self.render_listening(listening, metrics, cx)
                    .into_any_element(),
            ),
        };
        let notice = self.dictation.notice.map(|notice| {
            div()
                .flex()
                .items_center()
                .gap(metrics.space_md())
                .text_size(metrics.text_small())
                .text_color(if notice == Notice::Ready {
                    cx.theme().foreground
                } else {
                    cx.theme().danger
                })
                .child(div().flex_1().min_w_0().child(notice.text()))
                .child(
                    Button::new("dictation-notice-close")
                        .icon(IconName::Close)
                        .ghost()
                        .small()
                        .accessibility_label(crate::tr!(Close))
                        .cursor_pointer()
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.dictation.notice = None;
                            cx.notify();
                        })),
                )
        });
        (body.is_some() || notice.is_some()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(metrics.space_sm())
                .px(metrics.space_sm())
                .pb(metrics.space_sm())
                .children(notice)
                .children(body)
        })
    }

    fn render_voice_offer(
        &self,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity();
        let muted = cx.theme().muted_foreground;
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_md())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics.space_md())
                    .child(
                        Icon::new(ProductIcon::VoiceTyping)
                            .size(metrics.icon_small())
                            .text_color(cx.theme().primary),
                    )
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(crate::tr!(VoiceTyping)),
                    ),
            )
            .child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(muted)
                    .child(crate::tr!(VoiceTypingIntro)),
            )
            .child(
                div()
                    .text_size(metrics.text_small())
                    .text_color(muted)
                    .child(crate::tr!(voice_typing_download, megabytes(DOWNLOAD_BYTES))),
            )
            .child(
                div()
                    .text_size(metrics.text_small())
                    .child(crate::tr!(VoiceTypingLanguageHint)),
            )
            .child(language_choices(metrics, move |code, window, cx| {
                view.update(cx, |view, cx| view.pick_language(code, window, cx));
            }))
            .child(
                div()
                    .flex()
                    .gap(metrics.space_md())
                    .child(
                        Button::new("voice-download")
                            .primary()
                            .small()
                            .label(crate::tr!(Download))
                            .debug_selector(|| "voice-download".into())
                            .cursor_pointer()
                            .on_click(cx.listener(|view, _, _, cx| view.fetch_voice(cx))),
                    )
                    .child(
                        Button::new("voice-later")
                            .ghost()
                            .small()
                            .label(crate::tr!(Cancel))
                            .cursor_pointer()
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.dictation.state = State::Off;
                                view.dictation.notice = None;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_listening(
        &self,
        listening: &Listening,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity();
        let secs = listening.began.elapsed().as_secs();
        let language = crate::labs::current()
            .dictation_language()
            .map_or(crate::tr!(DetectLanguage), |(_, name)| name);
        div()
            .flex()
            .flex_col()
            .gap(metrics.space_sm())
            .when(self.dictation.languages_open, |el| {
                el.child(language_choices(metrics, move |code, window, cx| {
                    view.update(cx, |view, cx| view.pick_language(code, window, cx));
                }))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics.space_md())
                    .child(
                        Icon::new(ProductIcon::VoiceTyping)
                            .size(metrics.icon_small())
                            .text_color(cx.theme().primary),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_features(parts::tabular())
                            .text_size(metrics.text_small())
                            .child(format!("{}:{:02}", secs / 60, secs % 60)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(render_level(self.levels, metrics, cx)),
                    )
                    .child(
                        Button::new("dictation-languages")
                            .ghost()
                            .small()
                            .label(language)
                            .tooltip(crate::tr!(Language))
                            .toggled(self.dictation.languages_open)
                            .cursor_pointer()
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.dictation.languages_open = !view.dictation.languages_open;
                                cx.notify();
                            })),
                    ),
            )
    }

    /// The states a review window cannot reach by itself: it has no
    /// microphone and fetches nothing.
    #[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
    pub(crate) fn review_dictation(
        &mut self,
        mode: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if mode == "offer" {
            self.dictation.state = State::Offered;
        } else if mode != "button" {
            self.listen(None, window, cx);
            for i in 0..32 {
                self.set_level(((i as f32 * 0.62).sin() * 0.8).abs(), cx);
            }
            self.hear(Event::Text(mode.to_owned()), window, cx);
        }
        cx.notify();
    }
}

fn render_fetching(fetched: u64, metrics: Metrics, cx: &App) -> gpui::Div {
    let share = (fetched as f64 / DOWNLOAD_BYTES.max(1) as f64).clamp(0., 1.) as f32;
    div()
        .flex()
        .flex_col()
        .gap(metrics.space_md())
        .child(
            div()
                .text_size(metrics.text_small())
                .font_features(parts::tabular())
                .child(crate::tr!(
                    voice_typing_progress,
                    megabytes(fetched),
                    megabytes(DOWNLOAD_BYTES)
                )),
        )
        .child(
            div()
                .w_full()
                .h(metrics.space_xs())
                .rounded_full()
                .overflow_hidden()
                .bg(cx.theme().secondary)
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(share))
                        .rounded_full()
                        .bg(cx.theme().primary),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ComposerFixture, setup};
    use super::*;
    use gpui::Keystroke;

    struct Fixture(ComposerFixture);

    impl Fixture {
        /// A composer already holding `draft`, listening from its end.
        fn listening(draft: &str) -> Self {
            let mut fixture = Self(setup());
            fixture.with(|view, window, cx| {
                view.swap_text(draft, window, cx);
                view.listen(None, window, cx);
            });
            fixture
        }

        fn with<R>(
            &mut self,
            act: impl FnOnce(&mut InputAreaView, &mut Window, &mut Context<InputAreaView>) -> R,
        ) -> R {
            let input = self.0.input.clone();
            let result = self
                .0
                .cx
                .update_window(*self.0.window, |_, window, cx| {
                    input.update(cx, |view, cx| act(view, window, cx))
                })
                .unwrap();
            self.0.cx.run_until_parked();
            result
        }

        fn hear(&mut self, event: Event) {
            self.with(|view, window, cx| view.hear(event, window, cx));
        }

        fn key(&mut self, key: &'static str) {
            self.0
                .cx
                .update_window(*self.0.window, |_, window, cx| {
                    window.draw(cx).clear(cx);
                    window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                })
                .unwrap();
            self.0.cx.run_until_parked();
        }

        fn text(&mut self) -> String {
            self.with(|view, _, cx| view.input.read(cx).text().to_string())
        }
    }

    /// Each answer replaces the last one and nothing else, wherever the caret
    /// was, and in scripts whose bytes, UTF-16 units and letters all differ.
    #[test]
    fn words_replace_only_the_words_before_them() {
        let mut field = Fixture::listening("नमस्ते 👋 end");
        field.with(|view, window, cx| {
            view.end_dictation(window, cx);
            let at = "नमस्ते 👋".len();
            let caret = position_at("नमस्ते 👋 end", at);
            view.input
                .update(cx, |field, cx| field.set_cursor_position(caret, window, cx));
            view.listen(None, window, cx);
        });
        field.hear(Event::Text("कुछ".into()));
        assert_eq!(field.text(), "नमस्ते 👋 कुछ end");
        field.hear(Event::Text("कुछ अणुओं में 😀".into()));
        assert_eq!(field.text(), "नमस्ते 👋 कुछ अणुओं में 😀 end");
        field.hear(Event::Done("Changed.".into()));
        assert_eq!(field.text(), "नमस्ते 👋 Changed. end");
        assert!(!field.with(|view, _, _| view.dictating()));
    }

    #[test]
    fn enter_finishes_and_only_then_sends() {
        let mut field = Fixture::listening("");
        let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = sent.clone();
        let input = field.0.input.clone();
        let _events = field.0.cx.update(|cx| {
            cx.subscribe(&input, move |_, event: &InputAreaEvent, _| {
                if let InputAreaEvent::SendMessage(text, ..) = event {
                    seen.borrow_mut().push(text.clone());
                }
            })
        });
        field.hear(Event::Text("see you".into()));
        field.key("enter");
        assert!(field.with(|view, _, _| matches!(
            &view.dictation.state,
            State::Listening(listening) if listening.finishing
        )));
        field.key("enter");
        assert!(sent.borrow().is_empty(), "the last words are still coming");
        assert_eq!(field.text(), "see you");
        field.hear(Event::Done("See you at six.".into()));
        assert!(sent.borrow().is_empty(), "read it, then send it");
        field.key("enter");
        assert_eq!(&*sent.borrow(), &["See you at six."]);
    }

    #[test]
    fn discarding_takes_the_words_back_and_leaves_the_draft() {
        let mut field = Fixture::listening("Hello");
        field.hear(Event::Text("not this".into()));
        assert_eq!(field.text(), "Hello not this");
        field.key("x");
        assert_eq!(field.text(), "Hello not this", "not typed into meanwhile");
        assert!(field.with(|view, window, cx| view.discard_dictation(window, cx)));
        assert!(!field.with(|view, window, cx| view.discard_dictation(window, cx)));
        assert_eq!(field.text(), "Hello");
        field.key("x");
        assert_eq!(field.text(), "Hellox", "and it is a field again");
    }

    /// The words belong to the chat they were said in.
    #[test]
    fn another_chat_ends_it_and_the_words_stay_behind() {
        let mut field = Fixture::listening("");
        field.hear(Event::Text("for Ana".into()));
        let left = field.with(|view, window, cx| view.swap_text("for Bob", window, cx));
        assert_eq!(left, "for Ana");
        field.hear(Event::Done("for Ana, late".into()));
        assert_eq!(field.text(), "for Bob");
    }

    #[test]
    fn a_failure_keeps_the_words_and_says_so() {
        let mut field = Fixture::listening("");
        field.hear(Event::Ready);
        field.hear(Event::Text("so far".into()));
        field.hear(Event::Failed("gone".into()));
        assert_eq!(field.text(), "so far");
        assert_eq!(
            field.with(|view, _, _| view.dictation.notice),
            Some(Notice::Stopped)
        );
    }

    #[test]
    fn hearing_nothing_is_said_rather_than_left_blank() {
        let mut field = Fixture::listening("draft");
        field.hear(Event::Ready);
        field.hear(Event::Done(String::new()));
        assert_eq!(field.text(), "draft");
        assert_eq!(
            field.with(|view, _, _| view.dictation.notice),
            Some(Notice::NothingHeard)
        );
    }

    /// A model that will not load is something its owner can put right.
    #[test]
    fn an_engine_that_never_started_says_what_to_do() {
        let mut field = Fixture::listening("draft");
        field.hear(Event::Failed("model".into()));
        assert_eq!(field.text(), "draft");
        assert_eq!(
            field.with(|view, _, _| view.dictation.notice),
            Some(Notice::NotStarted)
        );
    }
}
