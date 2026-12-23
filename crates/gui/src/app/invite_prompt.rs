//! The channel and group invite prompt: preview, then follow or join.
//!
//! One prompt serves every entry point: a link clicked inside a chat, a
//! command-line argument, and a link relayed by the daemon from an OS
//! launch. The preview is read-only; confirming is the only step that
//! joins anything.

use super::*;
use gpui_component::ActiveTheme as _;
use gpui_component::Disableable as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::Button;
use velo_core::WhatsAppInvite;

/// A WhatsApp invite waiting on the user's word.
pub(super) struct InvitePrompt {
    pub invite: WhatsAppInvite,
    /// Filled in when the preview answers.
    pub name: String,
    pub description: Option<String>,
    pub count: Option<u64>,
    pub jid: Option<String>,
    /// Whether the preview says this account already follows the channel or
    /// belongs to the group.
    pub already_joined: bool,
    pub joining: bool,
    pub error: Option<String>,
}

impl InvitePrompt {
    fn new(invite: WhatsAppInvite) -> Self {
        Self {
            invite,
            name: String::new(),
            description: None,
            count: None,
            jid: None,
            already_joined: false,
            joining: false,
            error: None,
        }
    }

    pub(super) fn loaded(&self) -> bool {
        self.jid.is_some()
    }
}

impl WhatsAppApp {
    /// Open `url` in Velo when it is a WhatsApp invite link.
    ///
    /// Returns whether the link was taken, so the caller can fall back to
    /// the browser for everything else.
    pub(crate) fn open_link_url(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(invite) = velo_core::parse_whatsapp_invite(url) else {
            return false;
        };
        self.begin_invite_prompt(invite, window, cx);
        true
    }

    /// A link that arrived before a window could show it (a cold launch):
    /// held until the app is connected, then opened like any other.
    #[allow(dead_code)]
    pub(crate) fn queue_invite_link(&mut self, url: String, cx: &mut Context<Self>) {
        self.pending_invite_link = Some(url);
        cx.notify();
    }

    /// Open a held link now that the session can answer a preview.
    pub(crate) fn open_queued_invite_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.pending_invite_link.take() else {
            return;
        };
        self.open_link_url(&url, window, cx);
    }

    pub(super) fn begin_invite_prompt(
        &mut self,
        invite: WhatsAppInvite,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chat_confirmation.is_some() || self.delete_confirmation.is_some() {
            return;
        }
        if self.client.is_none() {
            // No session yet: hold the link and open it when connected.
            self.pending_invite_link = Some(match &invite {
                WhatsAppInvite::Channel(code) => {
                    format!("https://www.whatsapp.com/channel/{code}")
                }
                WhatsAppInvite::Group(code) => format!("https://chat.whatsapp.com/{code}"),
            });
            return;
        }
        let code = invite.code().to_string();
        let generation = self.next_invite_generation();
        self.invite_prompt = Some(InvitePrompt::new(invite.clone()));
        let Some(client) = self.client.as_ref() else {
            return;
        };
        if invite.is_channel() {
            let answer = client.preview_channel_invite(code);
            cx.spawn(async move |entity, cx| {
                let result = answer.await;
                let _ = entity.update(cx, |app, cx| {
                    if app.invite_generation != generation {
                        return;
                    }
                    match result {
                        Ok(Ok(preview)) => {
                            if let Some(prompt) = app.invite_prompt.as_mut() {
                                prompt.jid = Some(preview.jid);
                                prompt.name = preview.name;
                                prompt.description = preview.description;
                                prompt.count = Some(preview.subscriber_count);
                                prompt.already_joined = preview.is_subscribed;
                            }
                        }
                        Ok(Err(error)) => {
                            if let Some(prompt) = app.invite_prompt.as_mut() {
                                prompt.error = Some(error);
                            }
                        }
                        Err(_) => {
                            if let Some(prompt) = app.invite_prompt.as_mut() {
                                prompt.error = Some("Failed to load invite preview".to_string());
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            let answer = client.preview_group_invite(code);
            cx.spawn(async move |entity, cx| {
                let result = answer.await;
                let _ = entity.update(cx, |app, cx| {
                    if app.invite_generation != generation {
                        return;
                    }
                    match result {
                        Ok(Ok(preview)) => {
                            if let Some(prompt) = app.invite_prompt.as_mut() {
                                prompt.jid = Some(preview.jid);
                                prompt.name = preview.name;
                                prompt.description = preview.description;
                                prompt.count = Some(preview.participant_count as u64);
                                prompt.already_joined = preview.is_member;
                            }
                        }
                        Ok(Err(error)) => {
                            if let Some(prompt) = app.invite_prompt.as_mut() {
                                prompt.error = Some(error);
                            }
                        }
                        Err(_) => {
                            if let Some(prompt) = app.invite_prompt.as_mut() {
                                prompt.error = Some("Failed to load invite preview".to_string());
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Links the operating system handed to the running app (macOS
    /// Apple Events): drain the queue into the same prompt a click
    /// opens. Away from macOS the queue never fills.
    pub(super) fn pump_queued_links(&mut self, cx: &mut Context<Self>) {
        let entity = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                crate::platform::sleep(std::time::Duration::from_millis(700)).await;
                let urls = crate::platform::take_queued_links();
                if urls.is_empty() {
                    continue;
                }
                let alive = cx.update(|cx| {
                    let window = entity
                        .update(cx, |app, _| app.notification_window)
                        .unwrap_or(None);
                    let Some(window) = window else {
                        return false;
                    };
                    let _ = window.update(cx, |_, window, cx| {
                        window.activate_window();
                        for url in &urls {
                            let _ = entity.update(cx, |app, cx| {
                                app.open_link_url(url, window, cx);
                            });
                        }
                    });
                    true
                });
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn next_invite_generation(&mut self) -> u64 {
        self.invite_generation = self.invite_generation.wrapping_add(1);
        self.invite_generation
    }

    pub(super) fn cancel_invite_prompt(&mut self, cx: &mut Context<Self>) -> bool {
        if self.invite_prompt.take().is_some() {
            self.next_invite_generation();
            cx.notify();
            true
        } else {
            false
        }
    }

    /// Follow the channel or join the group the prompt shows, or open it
    /// when this account is already in it.
    pub(super) fn confirm_invite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.invite_prompt.as_ref() else {
            return;
        };
        let Some(jid) = prompt.jid.clone() else {
            return;
        };
        let is_channel = prompt.invite.is_channel();
        let code = prompt.invite.code().to_string();
        if prompt.joining {
            return;
        }
        // A retained conversation can belong to a group we have left.
        let generation = self.invite_generation;
        let name = prompt.name.clone();
        if prompt.already_joined && (!is_channel || self.find_chat(&jid).is_some()) {
            self.invite_prompt = None;
            if is_channel {
                self.set_destination(Destination::Channels, window, cx);
            } else {
                self.ensure_invited_group(&jid, name);
            }
            self.select_chat(jid, ChatOpen::ToPreview, window, cx);
            cx.notify();
            return;
        }
        if self.client.is_none() {
            return;
        }
        if let Some(prompt) = self.invite_prompt.as_mut() {
            prompt.joining = true;
            prompt.error = None;
        }
        let Some(client) = self.client.as_ref() else {
            return;
        };
        let answer = if is_channel {
            client.join_channel_invite(jid)
        } else {
            client.join_group_invite(code)
        };
        let handle = window.window_handle();
        cx.spawn(async move |entity, cx| {
            let result = if is_channel {
                Some(answer.await)
            } else {
                crate::platform::with_timeout(answer, std::time::Duration::from_secs(30)).await
            };
            let _ = handle.update(cx, |_, window, cx| {
                let _ = entity.update(cx, |app, cx| {
                    if app.invite_generation != generation {
                        return;
                    }
                    let joined = match result {
                        Some(Ok(Ok(joined))) => joined,
                        failure => {
                            if let Some(prompt) = app.invite_prompt.as_mut() {
                                prompt.joining = false;
                                prompt.error = Some(match failure {
                                    Some(Ok(Err(reason))) if !is_channel => {
                                        format!("Could not join: {reason}")
                                    }
                                    None => {
                                        "Join not confirmed. Reopen the invite to check membership."
                                            .to_string()
                                    }
                                    Some(Err(_)) => {
                                        "Connection lost. Please try again.".to_string()
                                    }
                                    _ => "This invite link is invalid or has expired.".to_string(),
                                });
                            }
                            cx.notify();
                            return;
                        }
                    };
                    app.invite_prompt = None;
                    if joined.pending_approval {
                        app.notify_user(
                            "Request sent. You will join when an admin approves it.",
                            notices::Tone::Info,
                            cx,
                        );
                    } else {
                        if let Some(client) = app.client.as_ref() {
                            client.load_chats(None, false);
                        }
                        if is_channel {
                            app.set_destination(Destination::Channels, window, cx);
                        } else {
                            app.ensure_invited_group(&joined.jid, name);
                        }
                        if app.find_chat(&joined.jid).is_some() {
                            app.select_chat(joined.jid, ChatOpen::ToPreview, window, cx);
                        } else {
                            app.pending_invite_chat = Some(joined.jid);
                            app.retry_pending_invite_chat(cx);
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
        cx.notify();
    }

    // Open immediately even when the new group sorts beyond the first page.
    // The store's scoped update will merge the durable row and any history.
    pub(super) fn ensure_invited_group(&mut self, jid: &str, name: String) {
        if !name.trim().is_empty() {
            if let Some(chat) = self.find_chat_mut(jid) {
                chat.set_name_if_better(name.clone(), 2);
            }
            self.name_cache.insert(jid.to_owned(), name);
        }
        self.departed_chats.remove(jid);
        self.ensure_chat(jid);
        self.invalidate_chat_cache();
    }

    /// Open the chat an accepted invite asked for once its row is in the list.
    ///
    /// A join or an already-followed invite materializes its row in the store,
    /// and the reload that brings it here lands after the request returns. The
    /// retry is deferred until the current entity update unwinds, for the same
    /// reason [`retry_pending_notification`](WhatsAppApp::retry_pending_notification)
    /// is.
    pub(super) fn retry_pending_invite_chat(&mut self, cx: &mut Context<Self>) {
        let Some(jid) = self.pending_invite_chat.clone() else {
            return;
        };
        if self.find_chat(&jid).is_none() {
            return;
        }
        let Some(window) = self.notification_window.or(self.modal_window) else {
            return;
        };
        let entity = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = entity.update(cx, |app, cx| {
                    if app.pending_invite_chat.as_deref() != Some(jid.as_str()) {
                        return;
                    }
                    if app.find_chat(&jid).is_none() {
                        return;
                    }
                    app.pending_invite_chat = None;
                    app.select_chat(jid, ChatOpen::ToPreview, window, cx);
                });
            });
        });
    }
}

pub(super) fn render_invite_prompt(
    prompt: &InvitePrompt,
    already_joined: bool,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    let is_channel = prompt.invite.is_channel();
    let title = if prompt.loaded() {
        if prompt.name.is_empty() {
            prompt.jid.clone().unwrap_or_default()
        } else {
            prompt.name.clone()
        }
    } else if prompt.error.is_some() {
        "This link did not work".to_string()
    } else {
        "Loading...".to_string()
    };
    let count_line = prompt.count.map(|count| {
        if is_channel {
            format!("{count} followers")
        } else {
            format!("{count} members")
        }
    });
    let body = prompt
        .error
        .clone()
        .or_else(|| prompt.description.clone())
        .or_else(|| count_line.clone())
        .unwrap_or_else(|| {
            if is_channel {
                "Channel".to_string()
            } else {
                "Group".to_string()
            }
        });
    let confirm_label = if already_joined {
        "Open"
    } else if prompt.joining {
        if is_channel {
            "Following..."
        } else {
            "Joining..."
        }
    } else if is_channel {
        "Follow channel"
    } else {
        "Join group"
    };
    let can_confirm = prompt.loaded() && !prompt.joining;
    let cancel = app.clone();
    let confirm_app = app.clone();
    div()
        .id("invite-prompt-modal")
        .debug_selector(|| "invite-prompt-modal".into())
        .track_focus(focus)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(metrics.space_xxl())
        .bg(crate::components::parts::scrim(cx).opacity(0.6))
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(crate::motion::pop_in(
            div()
                .w_full()
                .max_w(metrics.bubble_max_width())
                .p(metrics.space_xxl())
                .rounded(metrics.radius_xl())
                .bg(cx.theme().popover)
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .child(
                    div()
                        .text_size(metrics.text_heading())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(metrics.text_body())
                        .text_color(cx.theme().muted_foreground)
                        .child(body),
                )
                .child(
                    div()
                        .pt(metrics.space_md())
                        .flex()
                        .justify_end()
                        .gap(metrics.space_md())
                        .child(
                            Button::new("invite-prompt-cancel")
                                .label(crate::tr!(Cancel))
                                .on_click(move |_, _, cx| {
                                    cancel.update(cx, |app, cx| {
                                        app.cancel_invite_prompt(cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("invite-prompt-confirm")
                                .label(confirm_label)
                                .disabled(!can_confirm)
                                .on_click(move |_, window, cx| {
                                    confirm_app.update(cx, |app, cx| {
                                        app.confirm_invite(window, cx);
                                    });
                                }),
                        ),
                ),
            "invite-prompt-card",
        ))
        .focus_trap("invite-prompt-trap", focus)
}
