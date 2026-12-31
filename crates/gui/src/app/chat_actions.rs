//! What a chat row's menu does: pin, mute, archive, mark unread, clear and
//! delete.
//!
//! Each is an app-state change WhatsApp carries to the phone and every linked
//! device. The library does not echo our own change back until the next
//! app-state sync, so a confirmed change is applied to the window's copy at
//! once — a pin that waits for the round trip reads as a click that did
//! nothing. Clearing and deleting are irreversible and wait for a confirmation
//! naming the chat.

use super::*;
use crate::components::parts;
use gpui::SharedString;
use gpui_component::ActiveTheme as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};
use velo_core::ParticipantChange;
use velo_ipc::ChatAction;

/// Velo Labs: pin a chat in Velo only, beyond WhatsApp's three.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct LocalPinChat {
    pub jid: SharedString,
}

/// Velo Labs: let a chat notify during Focus mode and quiet hours.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct FocusException {
    pub jid: SharedString,
}

/// Velo Labs: keep a chat out of the list until shown again.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct HideChat {
    pub jid: SharedString,
}

/// Pin or unpin a chat to the top of the list.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct PinChat {
    pub jid: SharedString,
    pub pin: bool,
}

/// Mute a chat's notifications for `seconds`; `None` mutes until unmuted
/// and `Some(0)` unmutes.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct MuteChat {
    pub jid: SharedString,
    pub seconds: Option<u64>,
}

/// Move a chat into, or out of, Archived.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct ArchiveChat {
    pub jid: SharedString,
    pub archive: bool,
}

/// Mark a chat unread, or read again.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct MarkChatUnread {
    pub jid: SharedString,
    pub unread: bool,
}

/// Leave the open chat, as Escape does. Named in the menu because a chat left
/// open goes on marking what arrives as read.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct CloseChat {
    pub jid: SharedString,
}

/// Ask to clear a chat's messages. Confirmed before anything is sent.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct ClearChat {
    pub jid: SharedString,
}

/// Ask to delete a chat. Confirmed before anything is sent.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = chat, no_json)]
pub struct DeleteChat {
    pub jid: SharedString,
}

/// Eight hours and a week: the two finite mutes WhatsApp offers.
pub const MUTE_EIGHT_HOURS: u64 = 8 * 60 * 60;
pub const MUTE_ONE_WEEK: u64 = 7 * 24 * 60 * 60;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Irreversible {
    Clear,
    Delete,
    Block,
    Group {
        actor: String,
        command: velo_core::GroupCommand,
        subject: String,
    },
    Member {
        actor: String,
        participant: String,
        label: String,
        change: ParticipantChange,
    },
}

/// A chat or membership change awaiting confirmation.
pub(super) struct ChatConfirmation {
    pub jid: String,
    pub name: String,
    pub is_group: bool,
    pub kind: Irreversible,
}

impl WhatsAppApp {
    pub(super) fn register_chat_action_handlers(
        root: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        root.on_action(cx.listener(|app, action: &LocalPinChat, _window, cx| {
            let jid = action.jid.to_string();
            app.change_labs(
                move |labs| {
                    if let Some(at) = labs.local_pins.iter().position(|pinned| *pinned == jid) {
                        labs.local_pins.remove(at);
                    } else {
                        labs.local_pins.insert(0, jid);
                    }
                },
                cx,
            );
        }))
        .on_action(cx.listener(|app, action: &FocusException, _window, cx| {
            let jid = action.jid.to_string();
            app.change_labs(
                move |labs| {
                    if let Some(at) = labs.focus_exceptions.iter().position(|j| *j == jid) {
                        labs.focus_exceptions.remove(at);
                    } else {
                        labs.focus_exceptions.push(jid);
                    }
                },
                cx,
            );
        }))
        .on_action(cx.listener(|app, action: &HideChat, window, cx| {
            let jid = action.jid.to_string();
            app.change_labs(
                move |labs| {
                    if !labs.hidden_chats.contains(&jid) {
                        labs.hidden_chats.push(jid);
                    }
                },
                cx,
            );
            if !crate::labs::current().is_hidden(&action.jid) {
                return;
            }
            if app.selected_chat.as_deref() == Some(action.jid.as_ref()) {
                app.close_chat(window, cx);
            }
            app.notify_user(crate::tr!(ChatHidden), notices::Tone::Info, cx);
        }))
        .on_action(cx.listener(|app, action: &PinChat, _window, cx| {
            app.run_chat_action(action.jid.to_string(), ChatAction::Pin(action.pin), cx);
        }))
        .on_action(cx.listener(|app, action: &MuteChat, _window, cx| {
            app.run_chat_action(action.jid.to_string(), ChatAction::Mute(action.seconds), cx);
        }))
        .on_action(cx.listener(|app, action: &ArchiveChat, _window, cx| {
            app.run_chat_action(
                action.jid.to_string(),
                ChatAction::Archive(action.archive),
                cx,
            );
        }))
        .on_action(cx.listener(|app, action: &MarkChatUnread, _window, cx| {
            if action.unread {
                app.run_chat_action(action.jid.to_string(), ChatAction::MarkUnread, cx);
            } else if let Some(chat) = app.find_chat(&action.jid) {
                let through = super::newest_shown_message(chat);
                let jid = action.jid.to_string();
                app.mark_chat_read_from_menu(jid, through, cx);
            }
        }))
        .on_action(cx.listener(|app, action: &CloseChat, window, cx| {
            // Named, so a menu left up while the selection moved cannot close
            // the chat that took its place.
            if app.selected_chat.as_deref() == Some(action.jid.as_ref()) {
                app.close_chat(window, cx);
            }
        }))
        .on_action(cx.listener(|app, action: &ClearChat, _window, cx| {
            app.begin_chat_confirmation(&action.jid, Irreversible::Clear, cx);
        }))
        .on_action(cx.listener(|app, action: &DeleteChat, _window, cx| {
            app.begin_chat_confirmation(&action.jid, Irreversible::Delete, cx);
        }))
    }

    /// Block after asking, or unblock at once.
    pub(crate) fn toggle_blocked(&mut self, jid: &str, cx: &mut Context<Self>) {
        match self.blocked.get(jid) {
            Some(true) => self.run_chat_action(jid.to_owned(), ChatAction::Block(false), cx),
            Some(false) => self.begin_chat_confirmation(jid, Irreversible::Block, cx),
            None => {}
        }
    }

    fn mark_chat_read_from_menu(
        &mut self,
        jid: String,
        through: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(client) = self.client.as_ref() {
            client.mark_chat_read(&jid, through);
        }
        if let Some(chat) = self.find_chat_mut(&jid) {
            chat.manually_unread = false;
            chat.unread_count = 0;
            chat.unread_for_me = false;
        }
        self.invalidate_chat_cache();
        cx.notify();
    }

    pub(super) fn begin_chat_confirmation(
        &mut self,
        jid: &str,
        kind: Irreversible,
        cx: &mut Context<Self>,
    ) {
        if self.chat_confirmation.is_some() || self.delete_confirmation.is_some() {
            return;
        }
        let Some(chat) = self.find_chat(jid) else {
            return;
        };
        let name = if chat.name.trim().is_empty() {
            jid.to_owned()
        } else {
            chat.name.clone()
        };
        self.chat_confirmation = Some(ChatConfirmation {
            jid: jid.to_owned(),
            name,
            is_group: chat.is_group,
            kind,
        });
        cx.notify();
    }

    pub(crate) fn begin_member_change(
        &mut self,
        group: &str,
        participant: &str,
        label: &str,
        change: ParticipantChange,
        cx: &mut Context<Self>,
    ) {
        let Some(actor) = self.group_members(group).and_then(|r| r.admin_actor()) else {
            return;
        };
        if !self.can_change_member(group, actor, participant, change) {
            return;
        }
        self.begin_chat_confirmation(
            group,
            Irreversible::Member {
                actor: actor.to_owned(),
                participant: participant.to_owned(),
                label: label.to_owned(),
                change,
            },
            cx,
        );
    }

    fn can_change_member(
        &self,
        group: &str,
        actor: &str,
        participant: &str,
        change: ParticipantChange,
    ) -> bool {
        self.is_connected()
            && self.selected_chat.as_deref() == Some(group)
            && self.member_search.is_some()
            && self.contact_info_open
            && !self.loading_members(group)
            && self
                .group_members(group)
                .is_some_and(|r| r.permits_change(actor, participant, change))
    }

    pub(super) fn cancel_chat_confirmation(&mut self, cx: &mut Context<Self>) -> bool {
        if self.chat_confirmation.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(super) fn confirm_chat_action(&mut self, cx: &mut Context<Self>) {
        let Some(confirmation) = self.chat_confirmation.take() else {
            return;
        };
        let action = match confirmation.kind {
            Irreversible::Clear => ChatAction::Clear,
            Irreversible::Delete => ChatAction::Delete,
            Irreversible::Block => ChatAction::Block(true),
            Irreversible::Group { actor, command, .. } => {
                self.dispatch_group_command(confirmation.jid, actor, command, cx);
                cx.notify();
                return;
            }
            Irreversible::Member {
                actor,
                participant,
                change,
                ..
            } => {
                if !self.can_change_member(&confirmation.jid, &actor, &participant, change) {
                    self.notify_user(
                        crate::tr!(MembershipUnconfirmed),
                        notices::Tone::Problem,
                        cx,
                    );
                    cx.notify();
                    return;
                }
                ChatAction::ManageMember {
                    actor,
                    participant,
                    change,
                }
            }
        };
        self.run_chat_action(confirmation.jid, action, cx);
        cx.notify();
    }

    pub(crate) fn run_chat_action(
        &mut self,
        jid: String,
        action: ChatAction,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client.as_ref() else {
            self.notify_user(crate::tr!(NotConnectedYet), notices::Tone::Problem, cx);
            return;
        };
        let write = matches!(action, ChatAction::ManageMember { .. }).then(|| {
            let token = Arc::new(());
            self.member_writes.insert(jid.clone(), token.clone());
            token
        });
        let answer = client.chat_action(jid.clone(), action.clone());
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = answer.await;
            let _ = entity.update(cx, |app, cx| {
                if let Some(token) = write {
                    if !app
                        .member_writes
                        .get(&jid)
                        .is_some_and(|current| Arc::ptr_eq(current, &token))
                    {
                        return;
                    }
                    app.member_writes.remove(&jid);
                    // A lost reply may still have applied remotely. Never replay.
                    // Strip cached authority until fresh metadata comes back.
                    if let Some(roster) = app.group_rosters.get_mut(&jid) {
                        roster.details = None;
                    }
                    app.request_group_members(&jid);
                    if matches!(result, Ok(Ok(()))) {
                        app.notify_user(crate::tr!(MembershipSuccess), notices::Tone::Info, cx);
                    } else {
                        app.notify_user(
                            crate::tr!(MembershipUnconfirmed),
                            notices::Tone::Problem,
                            cx,
                        );
                    }
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Ok(())) => app.apply_chat_action(&jid, &action, cx),
                    Ok(Err(failure)) => app.notify_user(
                        format!("{} {failure}", chat_action_failed(&action)),
                        notices::Tone::Problem,
                        cx,
                    ),
                    Err(_) => {
                        app.notify_user(crate::tr!(LostBeforeAnswer), notices::Tone::Problem, cx)
                    }
                }
            });
        })
        .detach();
    }

    /// Bring the window's copy in line with a change WhatsApp accepted.
    fn apply_chat_action(&mut self, jid: &str, action: &ChatAction, cx: &mut Context<Self>) {
        let now = velo_core::clock::now_utc();
        match action {
            ChatAction::Delete => {
                if self.selected_chat.as_deref() == Some(jid) {
                    self.selected_chat = None;
                    self.member_search = None;
                    self.group_panel = None;
                    self.contact_info_open = false;
                    self.shared_files_open = false;
                }
                self.departed_chats.insert(jid.to_owned());
                self.message_list_cache.borrow_mut().remove(jid);
                self.notify_user(crate::tr!(ChatDeleted), notices::Tone::Info, cx);
            }
            ChatAction::Block(block) => {
                self.blocked.insert(jid.to_owned(), *block);
                self.notify_user(
                    if *block {
                        crate::tr!(ContactBlocked)
                    } else {
                        crate::tr!(ContactUnblocked)
                    },
                    notices::Tone::Info,
                    cx,
                );
            }
            other => {
                if let Some(chat) = self.find_chat_mut(jid) {
                    match other {
                        ChatAction::Pin(pin) => chat.pinned_at = pin.then_some(now),
                        ChatAction::Mute(None) => {
                            chat.muted_until = Some(chrono::DateTime::<chrono::Utc>::MAX_UTC)
                        }
                        ChatAction::Mute(Some(0)) => chat.muted_until = None,
                        ChatAction::Mute(Some(seconds)) => {
                            chat.muted_until =
                                Some(now + chrono::Duration::seconds(*seconds as i64))
                        }
                        ChatAction::Archive(archive) => chat.archived = *archive,
                        ChatAction::MarkUnread => chat.manually_unread = true,
                        ChatAction::UnmuteStatus => {}
                        ChatAction::Clear => {
                            chat.messages.clear();
                            chat.last_message = None;
                        }
                        ChatAction::Delete
                        | ChatAction::Block(_)
                        | ChatAction::ManageMember { .. }
                        | ChatAction::Group { .. } => {}
                    }
                }
                if matches!(other, ChatAction::Clear) {
                    self.message_list_cache.borrow_mut().remove(jid);
                    self.notify_user(crate::tr!(ChatCleared), notices::Tone::Info, cx);
                }
                if let ChatAction::Archive(archive) = other {
                    if *archive && self.selected_chat.as_deref() == Some(jid) {
                        self.selected_chat = None;
                    }
                    self.notify_user(
                        if *archive {
                            crate::tr!(ChatArchived)
                        } else {
                            crate::tr!(ChatUnarchived)
                        },
                        notices::Tone::Info,
                        cx,
                    );
                }
                if matches!(other, ChatAction::Pin(_))
                    && let Some(index) = self.chats.iter().position(|chat| chat.jid == jid)
                {
                    self.reposition_chat(index);
                }
            }
        }
        self.invalidate_chat_cache();
        cx.notify();
    }
}

fn chat_action_failed(action: &ChatAction) -> &'static str {
    match action {
        ChatAction::Pin(true) => crate::tr!(CouldNotPinChat),
        ChatAction::Pin(false) => crate::tr!(CouldNotUnpinChat),
        ChatAction::Mute(Some(0)) => crate::tr!(CouldNotUnmuteChat),
        ChatAction::Mute(_) => crate::tr!(CouldNotMuteChat),
        ChatAction::Archive(true) => crate::tr!(CouldNotArchiveChat),
        ChatAction::Archive(false) => crate::tr!(CouldNotUnarchiveChat),
        ChatAction::MarkUnread => crate::tr!(CouldNotMarkUnread),
        ChatAction::Clear => crate::tr!(CouldNotClearChat),
        ChatAction::Delete => crate::tr!(CouldNotDeleteChat),
        ChatAction::Block(true) => crate::tr!(BlockFailed),
        ChatAction::Block(false) => crate::tr!(UnblockFailed),
        ChatAction::ManageMember { .. } => crate::tr!(MembershipUnconfirmed),
        ChatAction::Group { .. } => crate::tr!(GroupOperationFailed),
        ChatAction::UnmuteStatus => crate::tr!(CouldNotUnmuteStatus),
    }
}

pub(super) fn render_chat_confirmation(
    confirmation: &ChatConfirmation,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let (title, body, confirm) = match &confirmation.kind {
        Irreversible::Group {
            command, subject, ..
        } => super::group_actions::confirmation(command, &confirmation.name, subject),
        Irreversible::Member { label, change, .. } => {
            let action = crate::views::contact_info::change_label(*change);
            (
                match change {
                    ParticipantChange::Add => {
                        crate::tr!(confirm_add_member, label, confirmation.name)
                    }
                    ParticipantChange::Remove => {
                        crate::tr!(confirm_remove_member, label, confirmation.name)
                    }
                    ParticipantChange::Promote => {
                        crate::tr!(confirm_promote_member, label, confirmation.name)
                    }
                    ParticipantChange::Demote => {
                        crate::tr!(confirm_demote_member, label, confirmation.name)
                    }
                },
                crate::tr!(MembershipConfirm),
                action,
            )
        }
        Irreversible::Block => (
            crate::tr!(confirm_block, confirmation.name),
            crate::tr!(BlockExplained),
            crate::tr!(Block),
        ),
        Irreversible::Delete => (
            crate::tr!(confirm_delete_chat, confirmation.name),
            if confirmation.is_group {
                crate::tr!(DeleteGroupChatHint)
            } else {
                crate::tr!(DeleteChatHint)
            },
            crate::tr!(DeleteChat),
        ),
        Irreversible::Clear => (
            crate::tr!(confirm_clear_chat, confirmation.name),
            crate::tr!(ClearChatHint),
            crate::tr!(ClearChat),
        ),
    };
    let cancel = app.clone();
    render_confirmation(
        title,
        body,
        confirm,
        focus,
        move |_, _, cx| {
            cancel.update(cx, |app, cx| {
                app.cancel_chat_confirmation(cx);
            });
        },
        move |_, _, cx| app.update(cx, |app, cx| app.confirm_chat_action(cx)),
        cx,
    )
}

/// The one shape of "are you sure": what happens, and a button that says it.
pub(super) fn render_confirmation(
    title: String,
    body: impl IntoElement,
    confirm: &'static str,
    focus: &FocusHandle,
    on_cancel: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    on_accept: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> gpui::AnyElement {
    let body = body.into_any_element();
    let metrics = cx.product().metrics;
    parts::dialog_cover("chat-confirm-modal", focus, cx)
        .debug_selector(|| "chat-confirm-modal".into())
        .child(crate::motion::pop_in(
            parts::dialog_card(cx)
                .child(parts::dialog_title(title, cx))
                .child(
                    div()
                        .text_size(metrics.text_body())
                        .text_color(cx.theme().muted_foreground)
                        .child(body),
                )
                .child(
                    parts::dialog_actions(cx)
                        .child(
                            Button::new("chat-confirm-cancel")
                                .label(crate::tr!(Cancel))
                                .on_click(on_cancel),
                        )
                        .child(
                            Button::new("chat-confirm-accept")
                                .label(confirm)
                                .danger()
                                .on_click(on_accept),
                        ),
                ),
            "chat-confirm-card",
        ))
        .focus_trap("chat-confirm-trap", focus)
        .into_any_element()
}

impl WhatsAppApp {
    /// Set, change or check the hidden-chats PIN from the Labs field.
    pub(crate) fn submit_hidden_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.pin_input.clone() else {
            return;
        };
        let pin = input.read(cx).value().trim().to_string();
        if pin.len() < 4 || !pin.chars().all(|c| c.is_ascii_digit()) {
            self.notify_user(crate::tr!(PinTooShort), notices::Tone::Problem, cx);
            return;
        }
        let labs = crate::labs::current();
        let locked = labs.hidden_pin.is_some() && !self.hidden_unlocked;
        if locked {
            if labs.pin_matches(&pin) {
                self.hidden_unlocked = true;
            } else {
                self.notify_user(crate::tr!(PinWrong), notices::Tone::Problem, cx);
            }
        } else {
            let hash = crate::labs::hash_pin(&pin);
            self.change_labs(move |l| l.hidden_pin = Some(hash), cx);
            self.hidden_unlocked = true;
            self.notify_user(crate::tr!(PinSaved), notices::Tone::Info, cx);
        }
        input.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// Save the quick reply typed into the Labs form.
    pub(crate) fn add_quick_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((shortcut, text)) = self.quick_reply_form.clone() else {
            return;
        };
        let name = shortcut
            .read(cx)
            .value()
            .trim()
            .trim_start_matches('/')
            .to_string();
        let body = text.read(cx).value().trim().to_string();
        if name.is_empty() || body.is_empty() || name.contains(char::is_whitespace) {
            self.notify_user(crate::tr!(QuickReplyNeedsBoth), notices::Tone::Problem, cx);
            return;
        }
        self.change_labs(
            move |labs| {
                labs.quick_replies.retain(|(existing, _)| {
                    !existing.trim_start_matches('/').eq_ignore_ascii_case(&name)
                });
                labs.quick_replies.push((name, body));
            },
            cx,
        );
        shortcut.update(cx, |input, cx| input.set_value("", window, cx));
        text.update(cx, |input, cx| input.set_value("", window, cx));
    }

    /// Change Velo Labs and redraw what depends on it.
    pub(crate) fn change_labs(
        &mut self,
        change: impl FnOnce(&mut crate::labs::Labs),
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = crate::labs::update(change) {
            self.notify_user(
                crate::tr!(labs_not_saved, error),
                notices::Tone::Problem,
                cx,
            );
        }
        // A presence switch takes effect now, not at the next focus change.
        if let Some(client) = self.client.as_ref() {
            client.set_online(self.window_focused);
        }
        self.invalidate_chat_cache();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(cx: &mut gpui::TestAppContext) -> (gpui::VisualTestContext, Entity<WhatsAppApp>) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::theme::init(cx);
            init_app_bindings(cx);
        });
        let mut app_entity = None;
        let window = cx.open_window(gpui::size(gpui::px(1000.), gpui::px(800.)), |window, cx| {
            let app = cx.new(|cx| {
                let mut app = WhatsAppApp::new(cx);
                app.app_state = AppState::Connected;
                app.destination = Destination::Chats;
                let mut chat = Chat::new("peer@example.invalid".into());
                chat.name = "Test chat".into();
                app.chats.push(Arc::new(chat));
                app
            });
            app_entity = Some(app.clone());
            gpui_component::Root::new(app, window, cx)
        });
        let app = app_entity.unwrap();
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        (cx, app)
    }

    #[gpui::test]
    fn member_changes_wait_for_confirmation_and_recheck_roles(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = fixture(cx);
        let jid = "123@g.us";
        let target = "2@lid";
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                let mut chat = Chat::new(jid.into());
                chat.is_group = true;
                chat.name = "Test group".into();
                app.chats.push(Arc::new(chat));
                app.invalidate_chat_cache();
                app.selected_chat = Some(jid.into());
                app.contact_info_open = true;
                app.group_rosters.insert(
                    jid.into(),
                    velo_core::GroupRoster {
                        jid: jid.into(),
                        members: vec![
                            velo_core::GroupMember {
                                jid: "1@lid".into(),
                                name: None,
                                phone: None,
                                is_admin: true,
                                is_self: true,
                            },
                            velo_core::GroupMember {
                                jid: target.into(),
                                name: Some("Sample".into()),
                                phone: None,
                                is_admin: false,
                                is_self: false,
                            },
                        ],
                        posting_blocked: None,
                        details: Some(Box::new(velo_core::GroupSummary {
                            description: None,
                            locked: false,
                            announce_only: false,
                            protected_members: Vec::new(),
                        })),
                        posting_known: true,
                    },
                );
                app.show_members(window, cx);
                app.begin_member_change(jid, target, "Sample", ParticipantChange::Remove, cx);
                assert!(app.cancel_chat_confirmation(cx));
                assert_eq!(app.group_members(jid).unwrap().members.len(), 2);
                app.begin_member_change(jid, target, "Sample", ParticipantChange::Promote, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("chat-confirm-modal").is_some());
        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.group_rosters.get_mut(jid).unwrap().members[0].is_admin = false;
                assert!(!app.can_change_member(jid, "1@lid", target, ParticipantChange::Promote));
                app.confirm_chat_action(cx);
                assert!(app.chat_confirmation.is_none());
                assert!(app.member_writes.is_empty());
                assert!(!app.group_members(jid).unwrap().members[1].is_admin);
            })
        });
    }

    /// Blocking asks, and is only offered once WhatsApp has said how it is.
    #[gpui::test]
    fn blocking_asks_first_and_shows_the_other_way_round(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = fixture(cx);
        let jid = "peer@example.invalid";
        cx.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.toggle_blocked(jid, cx);
                assert!(app.chat_confirmation.is_none());
                app.blocked.insert(jid.into(), false);
                app.toggle_blocked(jid, cx);
                let pending = app.chat_confirmation.as_ref().unwrap();
                assert_eq!(pending.kind, Irreversible::Block);
                assert!(app.cancel_chat_confirmation(cx));
                assert_eq!(app.blocked.get(jid), Some(&false));
                app.apply_chat_action(jid, &ChatAction::Block(true), cx);
                assert_eq!(app.blocked.get(jid), Some(&true));
                app.toggle_blocked(jid, cx);
                assert!(app.chat_confirmation.is_none(), "unblocking does not ask");
            });
        });
    }

    #[gpui::test]
    fn deleting_a_chat_asks_first_and_cancel_keeps_it(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = fixture(cx);
        cx.update(|window, cx| {
            window.dispatch_action(
                Box::new(DeleteChat {
                    jid: "peer@example.invalid".into(),
                }),
                cx,
            );
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("chat-confirm-modal").is_some());
        cx.update(|_window, cx| {
            app.update(cx, |app, cx| {
                let pending = app.chat_confirmation.as_ref().unwrap();
                assert_eq!(pending.kind, Irreversible::Delete);
                assert_eq!(pending.name, "Test chat");
                assert!(app.cancel_chat_confirmation(cx));
                assert!(app.find_chat("peer@example.invalid").is_some());
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("chat-confirm-modal").is_none());
    }

    #[gpui::test]
    fn close_chat_leaves_the_named_chat_and_no_other(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = fixture(cx);
        let jid = "peer@example.invalid";
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.select_chat(jid.into(), ChatOpen::ToCompose, window, cx);
            });
        });
        for (named, left_open) in [("other@example.invalid", Some(jid)), (jid, None)] {
            cx.update(|window, cx| {
                window.dispatch_action(Box::new(CloseChat { jid: named.into() }), cx);
            });
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert_eq!(app.read(cx).selected_chat_jid().as_deref(), left_open);
            });
        }
    }

    #[gpui::test]
    fn an_accepted_pin_and_archive_show_at_once(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = fixture(cx);
        cx.update(|_window, cx| {
            app.update(cx, |app, cx| {
                let jid = "peer@example.invalid";
                app.apply_chat_action(jid, &ChatAction::Pin(true), cx);
                assert!(app.find_chat(jid).unwrap().pinned_at.is_some());
                app.apply_chat_action(jid, &ChatAction::Mute(Some(MUTE_EIGHT_HOURS)), cx);
                assert!(app.find_chat(jid).unwrap().muted_until.is_some());
                app.apply_chat_action(jid, &ChatAction::Mute(Some(0)), cx);
                assert!(app.find_chat(jid).unwrap().muted_until.is_none());
                app.apply_chat_action(jid, &ChatAction::Archive(true), cx);
                assert!(app.find_chat(jid).unwrap().archived);
            });
        });
    }
}
