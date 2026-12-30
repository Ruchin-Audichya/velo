//! Writing a poll: a question, two to twelve options, and whether a voter may
//! pick more than one — WhatsApp's own limits and wording.
//!
//! On the confirmation surface beside Message info, so Escape and the focus
//! trap behave as they do there.

use super::*;
use crate::components::parts;
use crate::theme::Metrics;
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::InputState;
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
        let question =
            cx.new(|cx| InputState::new(window, cx).placeholder(crate::tr!(AskQuestion)));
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
        let input = cx
            .new(|cx| InputState::new(window, cx).placeholder(crate::tr!(poll_option, index + 1)));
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
        self.poll_composer = None;
        self.send_new_poll(&jid, new_poll(question, options, multiple), cx);
    }

    /// Send a poll, drawn in the chat at once like any message. One that
    /// cannot leave is drawn too, and says that it was not sent.
    pub(super) fn send_new_poll(
        &mut self,
        jid: &str,
        poll: velo_core::PollContent,
        cx: &mut Context<Self>,
    ) {
        let local_id = Self::next_local_id("local");
        let mut message = ChatMessage::new_outgoing(local_id.clone(), String::new());
        message.is_text = false;
        message.poll = Some(poll.clone());
        let multiple = poll.selectable_count != 1;
        match self.client.as_ref().filter(|_| self.is_connected()) {
            Some(client) => {
                client.send_poll(jid, poll.question, poll.options, multiple, local_id);
            }
            None => {
                warn!("Cannot send a poll: not connected");
                message.status = MessageStatus::Failed;
            }
        }
        if self.add_message_to_chat(jid, message, cx) && self.selected_chat.as_deref() == Some(jid)
        {
            self.scroll_to_last_message();
        }
        cx.notify();
    }

    /// Send a poll that failed once more, in place of the one that says so:
    /// it was never anywhere but here, and beside a sent one it would ask to
    /// be sent a second time.
    pub(super) fn resend_poll(
        &mut self,
        jid: &str,
        message_id: &str,
        poll: velo_core::PollContent,
        cx: &mut Context<Self>,
    ) {
        if is_local_id(message_id)
            && let Some(chat) = self.find_chat_mut(jid)
        {
            chat.remove_message_for_me(message_id);
        }
        self.send_new_poll(jid, poll, cx);
    }
}

/// A poll as it is before anybody has voted.
fn new_poll(question: String, options: Vec<String>, multiple: bool) -> velo_core::PollContent {
    velo_core::PollContent {
        question,
        selectable_count: if multiple { options.len() as u32 } else { 1 },
        options,
        votes: Vec::new(),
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
    parts::dialog_cover("poll-composer-modal", focus, cx)
        .debug_selector(|| "poll-composer".into())
        .child(crate::motion::rise_in(
            parts::dialog_card(cx)
                .id("poll-composer-card")
                .max_h_full()
                .overflow_y_scroll()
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
                        .child(parts::dialog_title(crate::tr!(CreatePoll), cx)),
                )
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(muted)
                        .child(crate::tr!(QuestionWord)),
                )
                .child(crate::components::text_field(&composer.question).w_full())
                .child(
                    div()
                        .text_size(metrics.text_small())
                        .text_color(muted)
                        .child(crate::tr!(OptionsWord)),
                )
                .children(
                    composer
                        .options
                        .iter()
                        .map(|option| crate::components::text_field(option).w_full()),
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
                                .child(crate::tr!(AllowMultipleAnswers)),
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
                    parts::dialog_actions(cx)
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

#[cfg(test)]
mod tests {
    use super::*;

    const PEER: &str = "peer@example.invalid";

    fn drawn_polls(app: &WhatsAppApp) -> Vec<(String, MessageStatus)> {
        app.chats
            .iter()
            .filter(|chat| chat.jid == PEER)
            .flat_map(|chat| &chat.messages)
            .filter(|message| message.poll.is_some())
            .map(|message| (message.id.clone(), message.status))
            .collect()
    }

    fn a_poll() -> velo_core::PollContent {
        new_poll(
            "Which day?".into(),
            vec!["Friday".into(), "Saturday".into()],
            false,
        )
    }

    /// The fault this replaces: the poll was gone and the window said that it
    /// had been sent.
    #[gpui::test]
    fn a_poll_that_cannot_leave_stays_and_can_be_sent_again(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = crate::app::body::tests::connected_app_fixture(cx);
        // The fixture has no session, so nothing can leave.
        app.update(&mut cx, |app, cx| app.send_new_poll(PEER, a_poll(), cx));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let polls = app.update(&mut cx, |app, _| drawn_polls(app));
        assert_eq!(polls.len(), 1);
        assert_eq!(polls[0].1, MessageStatus::Failed);

        let selector: &'static str = format!("poll-unsent-{}", polls[0].0).leak();
        let foot = cx.debug_bounds(selector).expect("the way to try again");
        cx.simulate_click(foot.center(), gpui::Modifiers::default());
        cx.run_until_parked();

        // Tried once more, and still a single poll.
        let again = app.update(&mut cx, |app, _| drawn_polls(app));
        assert_eq!(again.len(), 1);
        assert_ne!(again[0].0, polls[0].0);
    }

    #[gpui::test]
    fn a_poll_on_its_way_takes_the_answer_to_its_send(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = crate::app::body::tests::connected_app_fixture(cx);
        app.update(&mut cx, |app, cx| {
            for id in ["local_1", "local_2"] {
                let mut message = ChatMessage::new_outgoing(id.into(), String::new());
                message.is_text = false;
                message.poll = Some(a_poll());
                assert!(app.add_message_to_chat(PEER, message, cx));
            }
            app.handle_event(
                UiEvent::SendFailed {
                    chat_jid: PEER.into(),
                    message_id: "local_1".into(),
                    reason: "no route".into(),
                },
                cx,
            );
            app.handle_event(
                UiEvent::MessageIdAssigned {
                    chat_jid: PEER.into(),
                    local_id: "local_2".into(),
                    message_id: "3EB0A".into(),
                },
                cx,
            );
            let polls = drawn_polls(app);
            assert!(polls.contains(&("local_1".into(), MessageStatus::Failed)));
            assert!(polls.contains(&("3EB0A".into(), MessageStatus::Pending)));

            // Nobody can vote in the one that was not sent.
            app.vote_poll(PEER, "local_1", 0, cx);
            assert!(
                app.poll_shown(PEER, "local_1")
                    .is_some_and(|poll| poll.own_choices().is_empty())
            );
        });
    }
}
