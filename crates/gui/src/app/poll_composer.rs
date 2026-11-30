//! Writing a poll: a question, two to twelve options, and whether a voter may
//! pick more than one — WhatsApp's own limits and wording.
//!
//! On the confirmation surface beside Message info, so Escape and the focus
//! trap behave as they do there.

use super::*;
use crate::theme::Metrics;
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::switch::Switch;

/// WhatsApp allows twelve options.
const MAX_OPTIONS: usize = 12;

pub(super) struct PollComposer {
    jid: String,
    question: Entity<InputState>,
    options: Vec<Entity<InputState>>,
    multiple: bool,
}

impl PollComposer {
    fn filled_options(&self, cx: &App) -> Vec<String> {
        self.options
            .iter()
            .map(|option| option.read(cx).value().trim().to_string())
            .filter(|option| !option.is_empty())
            .collect()
    }

    fn question(&self, cx: &App) -> String {
        self.question.read(cx).value().trim().to_string()
    }

    fn ready(&self, cx: &App) -> bool {
        !self.question(cx).is_empty() && self.filled_options(cx).len() >= 2
    }
}

impl WhatsAppApp {
    /// Open the composer for the chat on screen.
    pub(super) fn open_poll_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(jid) = self.selected_chat.clone() else {
            return;
        };
        if !self.can_send() {
            return;
        }
        let question = cx.new(|cx| InputState::new(window, cx).placeholder("Ask a question"));
        let options = (0..2)
            .map(|index| self.poll_option_input(index, window, cx))
            .collect();
        question.update(cx, |input, cx| input.focus(window, cx));
        self.poll_composer = Some(PollComposer {
            jid,
            question,
            options,
            multiple: true,
        });
        cx.notify();
    }

    fn poll_option_input(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(format!("Option {}", index + 1)));
        // A new empty row appears as soon as the last one is written in, the
        // way the phone app grows the list.
        cx.subscribe_in(
            &input,
            window,
            |app, _, event: &gpui_component::input::InputEvent, window, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    app.grow_poll_options(window, cx);
                    cx.notify();
                }
            },
        )
        .detach();
        input
    }

    fn grow_poll_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(composer) = self.poll_composer.as_ref() else {
            return;
        };
        let count = composer.options.len();
        let last_filled = composer
            .options
            .last()
            .is_some_and(|last| !last.read(cx).value().trim().is_empty());
        if last_filled && count < MAX_OPTIONS {
            let input = self.poll_option_input(count, window, cx);
            if let Some(composer) = self.poll_composer.as_mut() {
                composer.options.push(input);
            }
        }
    }

    pub(super) fn poll_question_input(&self) -> Option<Entity<InputState>> {
        self.poll_composer
            .as_ref()
            .map(|composer| composer.question.clone())
    }

    /// Close the composer, if it is up. For Escape and Cancel.
    pub(super) fn close_poll_composer(&mut self, cx: &mut Context<Self>) -> bool {
        if self.poll_composer.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    fn send_poll(&mut self, cx: &mut Context<Self>) {
        let Some(composer) = self.poll_composer.as_ref() else {
            return;
        };
        if !composer.ready(cx) {
            return;
        }
        let question = composer.question(cx);
        let options = composer.filled_options(cx);
        let multiple = composer.multiple;
        let jid = composer.jid.clone();
        let Some(client) = self.client.as_ref() else {
            return;
        };
        client.send_poll(&jid, question, options, multiple);
        self.poll_composer = None;
        self.notify_user("Poll sent.", notices::Tone::Info, cx);
        cx.notify();
    }
}

pub(super) fn render_poll_composer(
    composer: &PollComposer,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics: Metrics = cx.product().metrics;
    let muted = cx.theme().muted_foreground;
    let ready = composer.ready(cx);
    let multiple = composer.multiple;
    let cancel = app.clone();
    let send = app.clone();
    let toggle = app.clone();
    div()
        .id("poll-composer-modal")
        .debug_selector(|| "poll-composer".into())
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(metrics.space_xxl())
        .bg(crate::components::parts::scrim(cx).opacity(0.92))
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(crate::motion::rise_in(
            div()
                .id("poll-composer-card")
                .w_full()
                .max_w(metrics.bubble_max_width())
                .max_h_full()
                .overflow_y_scroll()
                .p(metrics.space_xxl())
                .rounded(metrics.radius_xl())
                .bg(cx.theme().background)
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(metrics.space_md())
                        .child(
                            gpui_component::Icon::new(crate::components::ProductIcon::AttachPoll)
                                .size(metrics.scaled(22.))
                                .text_color(cx.theme().yellow),
                        )
                        .child(
                            div()
                                .text_size(metrics.text_title())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("Create poll"),
                        ),
                )
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(muted)
                        .child("Question"),
                )
                .child(Input::new(&composer.question).w_full())
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(muted)
                        .child("Options"),
                )
                .children(
                    composer
                        .options
                        .iter()
                        .map(|option| Input::new(option).w_full()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(metrics.space_lg())
                        .child(
                            div()
                                .text_size(metrics.text_body())
                                .child("Allow multiple answers"),
                        )
                        .child(
                            Switch::new("poll-multiple")
                                .checked(multiple)
                                .cursor_pointer()
                                .on_click(move |checked, _, cx| {
                                    let checked = *checked;
                                    toggle.update(cx, |app, cx| {
                                        if let Some(composer) = app.poll_composer.as_mut() {
                                            composer.multiple = checked;
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(metrics.space_lg())
                        .child(
                            Button::new("poll-cancel")
                                .label(crate::tr!(Cancel))
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    cancel.update(cx, |app, cx| {
                                        app.close_poll_composer(cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("poll-send")
                                .label(crate::tr!(Send))
                                .primary()
                                .disabled(!ready)
                                .when(ready, |button| button.cursor_pointer())
                                .on_click(move |_, _, cx| {
                                    send.update(cx, |app, cx| app.send_poll(cx));
                                }),
                        ),
                ),
            "poll-composer-rise",
            metrics.scaled(12.),
        ))
        .focus_trap("poll-composer-trap", focus)
}
