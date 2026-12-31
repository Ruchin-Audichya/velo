//! Keep a requested change out of the live settings until it is accepted.

use super::*;
use crate::components::parts;
use crate::labs::{Labs, Trial};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::{ActiveTheme as _, FocusTrapElement as _, Icon, IconName};

#[derive(Clone, Copy)]
pub(crate) enum LabsAction {
    Master(bool),
    Deleted(bool),
    Accounts(bool),
    Reset,
}

impl LabsAction {
    fn prompt(self, labs: &Labs) -> Option<Prompt> {
        match self {
            Self::Master(true) => Some(Prompt::Enable),
            Self::Master(false) if !labs.hidden_chats.is_empty() => Some(Prompt::Disable),
            Self::Deleted(true) => Some(Prompt::Deleted),
            Self::Accounts(true) => Some(Prompt::Accounts),
            Self::Reset => Some(Prompt::Reset),
            Self::Master(false) | Self::Deleted(false) | Self::Accounts(false) => None,
        }
    }

    fn apply(self, labs: &mut Labs) {
        match self {
            Self::Master(on) => {
                labs.enabled = on;
                if !on {
                    labs.hidden_chats.clear();
                }
            }
            Self::Accounts(on) => labs.set_trial(Trial::Accounts, on),
            Self::Deleted(on) => labs.show_deleted = on,
            Self::Reset => {
                *labs = Labs {
                    quiet_start: 22,
                    quiet_end: 7,
                    quick_replies: std::mem::take(&mut labs.quick_replies),
                    reminders: std::mem::take(&mut labs.reminders),
                    voice_speed: labs.voice_speed,
                    auto_download: labs.auto_download,
                    no_link_previews: labs.no_link_previews,
                    no_update_checks: labs.no_update_checks,
                    no_snow: labs.no_snow,
                    no_taskbar_snow: labs.no_taskbar_snow,
                    download_updates: labs.download_updates,
                    dictation_language: labs.dictation_language.take(),
                    ..Labs::default()
                };
            }
        }
    }
}

pub(super) enum Prompt {
    Enable,
    Disable,
    Deleted,
    Accounts,
    Reset,
    Schedule { when: String, repeating: bool },
    Plugin { name: String, permissions: String },
}

impl Prompt {
    fn text(&self) -> (String, String, &'static str) {
        match self {
            Self::Enable => (
                crate::tr!(LabsEnableTitle).into(),
                crate::tr!(LabsEnableBody).into(),
                crate::tr!(LabsEnableAction),
            ),
            Self::Disable => (
                crate::tr!(LabsDisableTitle).into(),
                crate::tr!(LabsDisableBody).into(),
                crate::tr!(LabsDisableAction),
            ),
            Self::Accounts => (
                crate::tr!(LabsAccountsTitle).into(),
                crate::tr!(LabsAccountsBody).into(),
                crate::tr!(LabsKeepAction),
            ),
            Self::Deleted => (
                crate::tr!(LabsKeepTitle).into(),
                crate::tr!(LabsKeepBody).into(),
                crate::tr!(LabsKeepAction),
            ),
            Self::Reset => (
                crate::tr!(LabsResetTitle).into(),
                crate::tr!(LabsResetBody).into(),
                crate::tr!(LabsResetAction),
            ),
            Self::Schedule { when, repeating } => {
                let (title, body, label) = if *repeating {
                    (
                        crate::tr!(LabsRepeatTitle),
                        crate::tr!(LabsRepeatBody),
                        crate::tr!(LabsRepeatAction),
                    )
                } else {
                    (
                        crate::tr!(LabsScheduleTitle),
                        crate::tr!(LabsScheduleBody),
                        crate::tr!(LabsScheduleAction),
                    )
                };
                (title.into(), format!("{when}\n{body}"), label)
            }
            Self::Plugin { name, permissions } => (
                crate::tr!(labs_plugin_title, name),
                crate::tr!(labs_plugin_body, permissions),
                crate::tr!(LabsPluginAction),
            ),
        }
    }
}

type Accept = Box<dyn FnOnce(&mut WhatsAppApp, &mut Window, &mut Context<WhatsAppApp>)>;

pub(super) struct Confirmation {
    prompt: Prompt,
    pub(super) cancel: FocusHandle,
    accept: Accept,
}

impl WhatsAppApp {
    pub(crate) fn request_labs_action(&mut self, action: LabsAction, cx: &mut Context<Self>) {
        if let Some(prompt) = action.prompt(&crate::labs::current()) {
            self.ask_labs(
                prompt,
                move |app, _, cx| {
                    app.change_labs(|labs| action.apply(labs), cx);
                },
                cx,
            );
        } else {
            self.change_labs(|labs| action.apply(labs), cx);
        }
    }

    pub(super) fn ask_labs(
        &mut self,
        prompt: Prompt,
        accept: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.labs_confirmation.is_some() {
            return;
        }
        self.labs_confirmation = Some(Confirmation {
            prompt,
            cancel: cx.focus_handle(),
            accept: Box::new(accept),
        });
        // Moving between the picker and this dialog keeps the same modal
        // keyboard owner, but the newly drawn Cancel button needs focus.
        self.keyboard_owner = None;
        cx.notify();
    }

    fn take_labs_confirmation(&mut self, cx: &mut Context<Self>) -> Option<Confirmation> {
        let pending = self.labs_confirmation.take()?;
        self.keyboard_owner = None;
        cx.notify();
        Some(pending)
    }

    pub(super) fn cancel_labs_confirmation(&mut self, cx: &mut Context<Self>) -> bool {
        self.take_labs_confirmation(cx).is_some()
    }

    pub(super) fn render_labs_confirmation(&self, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let pending = self.labs_confirmation.as_ref()?;
        let (title, body, label) = pending.prompt.text();
        let metrics = cx.product().metrics;
        let cancel = Button::new("labs-confirm-cancel")
            .track_focus(&pending.cancel)
            .label(crate::tr!(Cancel))
            .on_click(cx.listener(|app, _, _, cx| {
                app.cancel_labs_confirmation(cx);
            }));
        let button = Button::new("labs-confirm-accept").label(label);
        let button = if matches!(pending.prompt, Prompt::Reset) {
            button.danger()
        } else {
            button.primary()
        };
        let accept = button.on_click(cx.listener(|app, _, window, cx| {
            if let Some(pending) = app.take_labs_confirmation(cx) {
                (pending.accept)(app, window, cx);
            }
        }));
        let card = parts::dialog_card(cx)
            .id("labs-confirm-card")
            .max_h_full()
            .overflow_y_scroll()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(metrics.space_sm())
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .size(metrics.icon_small())
                            .flex_shrink_0()
                            .text_color(cx.theme().warning),
                    )
                    .child(parts::dialog_title(title, cx)),
            )
            .child(
                div()
                    .text_size(metrics.text_body())
                    .text_color(cx.theme().muted_foreground)
                    .child(body),
            )
            .child(
                parts::dialog_actions(cx)
                    .child(
                        div()
                            .id("labs-cancel-target")
                            .debug_selector(|| "labs-cancel".into())
                            .child(cancel),
                    )
                    .child(
                        div()
                            .id("labs-accept-target")
                            .debug_selector(|| "labs-accept".into())
                            .child(accept),
                    ),
            );
        let focus = &self.message_delete_focus;
        Some(
            parts::dialog_cover("labs-confirm-modal", focus, cx)
                .debug_selector(|| "labs-confirm-modal".into())
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|app, _, _, cx| {
                        cx.stop_propagation();
                        app.cancel_labs_confirmation(cx);
                    }),
                )
                .child(crate::motion::pop_in(card, "labs-confirm-pop"))
                .focus_trap("labs-confirm-trap", focus)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabling_only_warns_when_it_would_reveal_chats() {
        let mut labs = Labs::default();
        assert!(LabsAction::Master(true).prompt(&labs).is_some());
        assert!(LabsAction::Master(false).prompt(&labs).is_none());
        assert!(LabsAction::Deleted(true).prompt(&labs).is_some());
        assert!(LabsAction::Deleted(false).prompt(&labs).is_none());
        labs.hidden_chats.push("private".into());
        assert!(LabsAction::Master(false).prompt(&labs).is_some());
        assert!(LabsAction::Reset.prompt(&labs).is_some());
    }

    #[test]
    fn disabling_forgets_the_hidden_list_but_keeps_the_pin() {
        let mut labs = Labs {
            enabled: true,
            hidden_chats: vec!["private".into()],
            hidden_pin: Some("hash".into()),
            ..Labs::default()
        };
        assert!(labs.is_hidden("private"));
        LabsAction::Master(false).apply(&mut labs);
        assert!(labs.hidden_chats.is_empty());
        LabsAction::Master(true).apply(&mut labs);
        assert!(!labs.is_hidden("private"));
        assert_eq!(labs.hidden_pin.as_deref(), Some("hash"));
    }

    #[test]
    fn accounts_require_confirmation_each_time_the_switch_is_enabled() {
        let mut labs = Labs {
            enabled: true,
            ..Labs::default()
        };
        for _ in 0..2 {
            let enable = LabsAction::Accounts(true);
            assert!(matches!(enable.prompt(&labs), Some(Prompt::Accounts)));
            assert!(!labs.tries(Trial::Accounts));
            enable.apply(&mut labs);
            assert!(labs.tries(Trial::Accounts));
            let disable = LabsAction::Accounts(false);
            assert!(disable.prompt(&labs).is_none());
            disable.apply(&mut labs);
        }
    }

    #[test]
    fn schedule_choices_survive_restart_independently_until_reset() {
        for repeating in [false, true] {
            let mut labs: Labs = serde_json::from_str("{}").unwrap();
            assert!(!labs.scheduling_confirmed(repeating));
            labs.confirm_scheduling(repeating);
            let saved = serde_json::to_string(&labs).unwrap();
            let mut restored: Labs = serde_json::from_str(&saved).unwrap();
            assert!(restored.scheduling_confirmed(repeating));
            assert!(!restored.scheduling_confirmed(!repeating));
            restored.confirm_scheduling(!repeating);
            LabsAction::Reset.apply(&mut restored);
            assert!(!restored.scheduling_confirmed(false));
            assert!(!restored.scheduling_confirmed(true));
        }
    }

    #[test]
    fn reset_preserves_quick_replies_but_clears_the_vault() {
        let mut labs = Labs {
            enabled: true,
            hidden_chats: vec!["private".into()],
            hidden_pin: Some("hash".into()),
            local_pins: vec!["chat".into()],
            quick_replies: vec![("hello".into(), "Hi".into())],
            ..Labs::default()
        };
        LabsAction::Reset.apply(&mut labs);
        assert!(!labs.enabled);
        assert!(labs.hidden_chats.is_empty());
        assert!(labs.hidden_pin.is_none());
        assert!(labs.local_pins.is_empty());
        assert_eq!(labs.quick_replies.len(), 1);
    }

    #[gpui::test]
    fn only_accept_runs_the_pending_change(clock: &mut gpui::TestAppContext) {
        let (mut cx, app) = super::super::body::tests::connected_app_fixture(clock);
        for action in ["escape", "enter", "outside", "labs-cancel", "labs-accept"] {
            cx.update(|_, cx| {
                app.update(cx, |app, cx| {
                    app.ask_labs(Prompt::Enable, |app, _, _| app.hidden_unlocked = true, cx);
                });
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                let pending = app.read(cx).labs_confirmation.as_ref().unwrap();
                assert!(pending.cancel.is_focused(window));
            });
            match action {
                "escape" => cx.simulate_keystrokes(action),
                "enter" => {
                    // Button activation needs the release as well as the press.
                    let keystroke = gpui::Keystroke::parse("enter").unwrap();
                    cx.simulate_event(gpui::KeyDownEvent {
                        keystroke: keystroke.clone(),
                        is_held: false,
                        prefer_character_input: false,
                    });
                    cx.simulate_event(gpui::KeyUpEvent { keystroke });
                }
                "outside" => {
                    let corner = gpui::point(gpui::px(4.), gpui::px(4.));
                    cx.simulate_click(corner, gpui::Modifiers::default());
                }
                button => {
                    let bounds = cx.debug_bounds(button).unwrap();
                    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
                }
            }
            cx.run_until_parked();
            cx.read(|cx| {
                let app = app.read(cx);
                assert!(app.labs_confirmation.is_none(), "{action}");
                assert_eq!(app.hidden_unlocked, action == "labs-accept");
            });
        }
    }
}
