//! Sent-message actions, scoped to the chat and row the menu named.

use super::*;
use gpui_component::ActiveTheme as _;
use gpui_component::FocusTrapElement as _;
use gpui_component::button::{Button, ButtonVariants as _};

/// A deletion choice captured from one message's context menu. The request is
/// not made until the user confirms this exact target and scope.
pub(super) struct DeleteConfirmation {
    pub jid: String,
    /// Every message this confirmation deletes: one from the menu, or the
    /// whole selection from select mode.
    pub message_ids: Vec<String>,
    pub for_everyone: bool,
    /// Whether "for everyone" is still on offer for this message, so the
    /// confirmation can ask instead of assuming the scope it was opened
    /// with.
    pub can_everyone: bool,
    pub chat_name: String,
    pub message_preview: String,
    pub message_time: String,
}

pub(crate) fn can_delete_sent(message: &ChatMessage, for_everyone: bool, now_ms: i64) -> bool {
    // "Delete for me" is WhatsApp's for any message, anyone's, a deleted
    // placeholder included: it only touches our own devices. Ours must have
    // left this device first, or there is no stored row to delete.
    if !for_everyone {
        return message.system.is_none()
            && (!message.is_from_me || message.status.has_left_this_device());
    }
    message.is_from_me
        && !message.revoked
        && message.system.is_none()
        && message.status.has_left_this_device()
        && (!for_everyone
            || now_ms.saturating_sub(message.timestamp.timestamp_millis())
                <= 2 * 24 * 60 * 60 * 1_000)
}

impl WhatsAppApp {
    pub(super) fn delete_sent_message(
        &mut self,
        jid: &str,
        message_id: &str,
        for_everyone: bool,
        cx: &mut Context<Self>,
    ) {
        let key = (jid.to_owned(), message_id.to_owned());
        if self.pending_message_actions.contains(&key) || self.pending_edits.contains(&key) {
            return;
        }
        let eligible = self
            .find_chat(jid)
            .filter(|_| self.selected_chat.as_deref() == Some(jid))
            .and_then(|chat| {
                chat.messages
                    .iter()
                    .find(|message| message.id == message_id)
            })
            .is_some_and(|message| {
                can_delete_sent(message, for_everyone, wacore::time::now_millis())
            });
        if !self.can_send() || !eligible {
            self.notify_user(
                crate::tr!(ThisMessageCanNoLongerBeDeleted),
                notices::Tone::Problem,
                cx,
            );
            return;
        }
        #[cfg(test)]
        self.delete_attempts
            .push((jid.to_owned(), message_id.to_owned(), for_everyone));
        self.pending_message_actions.insert(key.clone());
        let generation = self.edit_generation;
        let Some(client) = self.client.as_ref() else {
            self.pending_message_actions.remove(&key);
            self.notify_user(crate::tr!(DeleteUnavailable), notices::Tone::Problem, cx);
            return;
        };
        let answer = client.revoke_message(jid.to_owned(), message_id.to_owned(), for_everyone);
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            let result = answer.await;
            let _ = entity.update(cx, |app, cx| {
                if app.edit_generation != generation {
                    return;
                }
                app.pending_message_actions.remove(&key);
                match result {
                    Ok(Ok(())) => {
                        if let Some(chat) = app.find_chat_mut(&key.0) {
                            if for_everyone {
                                let newest = chat.messages.last().is_some_and(|m| m.id == key.1);
                                if let Some(message) =
                                    chat.messages.iter_mut().find(|m| m.id == key.1)
                                {
                                    message.mark_revoked();
                                    if newest {
                                        chat.last_message = Some("[Message deleted]".to_owned());
                                    }
                                }
                            } else {
                                chat.remove_message_for_me(&key.1);
                            }
                        }
                        app.invalidate_message_cache(&key.0, cx);
                        app.invalidate_chat_cache();
                        cx.notify();
                    }
                    Ok(Err(failure)) => app.notify_user(
                        what_went_wrong(crate::tr!(DeleteFailed), &failure),
                        notices::Tone::Problem,
                        cx,
                    ),
                    Err(_) => {
                        app.notify_user(crate::tr!(DeleteDisconnected), notices::Tone::Problem, cx)
                    }
                }
            });
        })
        .detach();
    }

    /// Put one message on the clipboard, the way WhatsApp does: a picture
    /// travels as picture bytes, a file that has been downloaded travels as
    /// that file, and a file whose bytes are here but unwritten is written
    /// into the download cache first so the clipboard has a path to offer.
    /// Text, including a caption, rides along in every case.
    pub(super) fn copy_message(&mut self, jid: &str, id: &str, cx: &mut Context<Self>) {
        let Some(message) = self
            .find_chat(jid)
            .and_then(|chat| chat.messages.iter().find(|message| message.id == id))
            .cloned()
        else {
            return;
        };
        if crate::labs::hidden_by_delete(&message) {
            return;
        }
        let text = message
            .business
            .as_ref()
            .map_or_else(|| message.content.clone(), |business| business.summary());
        if let Some(path) = self.saved_document_path(id).filter(|path| path.is_file()) {
            let mut entries = vec![gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
                vec![path].into_iter().collect(),
            ))];
            if !text.is_empty() {
                entries.push(gpui::ClipboardEntry::String(gpui::ClipboardString::new(
                    text,
                )));
            }
            cx.write_to_clipboard(gpui::ClipboardItem { entries });
            return;
        }
        let media = message
            .media
            .clone()
            .filter(|media| !media.data_is_preview && !media.data.is_empty());
        if let Some(media) = media {
            if let Some(format) = mime_to_image_format(&media.mime_type) {
                let mut entries = vec![gpui::ClipboardEntry::Image(gpui::Image {
                    format,
                    bytes: (*media.data).clone(),
                    id: 0,
                })];
                if !text.is_empty() {
                    entries.push(gpui::ClipboardEntry::String(gpui::ClipboardString::new(
                        text,
                    )));
                }
                cx.write_to_clipboard(gpui::ClipboardItem { entries });
                return;
            }
            if crate::platform::download::SUPPORTS_SAVED_FILE_ACTIONS {
                let mime = media
                    .downloadable
                    .as_ref()
                    .map_or(media.mime_type.as_str(), |media| &media.mime_type);
                let file_name = media
                    .file_name
                    .clone()
                    .unwrap_or_else(|| default_media_name(id, mime));
                let data = Arc::clone(&media.data);
                cx.spawn(async move |entity: gpui::WeakEntity<Self>, cx| {
                    let saved = if crate::platform::download::SAVES_OFF_THREAD {
                        cx.background_spawn(async move {
                            crate::platform::download::save(&file_name, &data)
                        })
                        .await
                    } else {
                        crate::platform::download::save(&file_name, &data)
                    };
                    let _ = entity.update(cx, |app, cx| match saved {
                        Ok(crate::platform::download::DownloadOutcome::NativeFile(path)) => {
                            let mut entries = vec![gpui::ClipboardEntry::ExternalPaths(
                                gpui::ExternalPaths(vec![path].into_iter().collect()),
                            )];
                            if !text.is_empty() {
                                entries.push(gpui::ClipboardEntry::String(
                                    gpui::ClipboardString::new(text),
                                ));
                            }
                            cx.write_to_clipboard(gpui::ClipboardItem { entries });
                        }
                        Ok(
                            crate::platform::download::DownloadOutcome::BrowserDownloadRequested(_),
                        ) => {}
                        Err(error) => app.notify_user(
                            crate::tr!(could_not_save_file, error),
                            notices::Tone::Problem,
                            cx,
                        ),
                    });
                })
                .detach();
                return;
            }
        }
        if !text.is_empty() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        }
    }

    /// Star or unstar one message, painted at once: the daemon's store
    /// records the change when WhatsApp echoes it, and the next history
    /// load draws whatever the store then holds.
    pub(super) fn toggle_starred(&mut self, jid: &str, message_id: &str, cx: &mut Context<Self>) {
        if !self.can_send() {
            warn!("Cannot star: this window is offline");
            return;
        }
        let Some(message) = self.find_chat_mut(jid).and_then(|chat| {
            chat.messages
                .iter_mut()
                .find(|message| message.id == message_id)
        }) else {
            return;
        };
        message.starred = !message.starred;
        let starred = message.starred;
        if let Some(client) = &self.client {
            client.star_message(jid, message_id, starred);
        }
        self.invalidate_message_cache(jid, cx);
        cx.notify();
    }

    /// Pin or unpin one message. Remembered here rather than in the
    /// store, which has no pin column of its own yet: the set is what the
    /// menu reads to know whether to offer Pin or Unpin.
    pub(super) fn toggle_pinned(&mut self, jid: &str, message_id: &str, cx: &mut Context<Self>) {
        if !self.can_send() {
            warn!("Cannot pin: this window is offline");
            return;
        }
        let key = (jid.to_owned(), message_id.to_owned());
        let pinned = if self.pinned_messages.contains(&key) {
            self.pinned_messages.remove(&key);
            false
        } else {
            self.pinned_messages.insert(key);
            true
        };
        if let Some(client) = &self.client {
            client.pin_message(jid, message_id, pinned);
        }
        // The row is cached with the pin state the menu reads, so it has to
        // be rebuilt or the next open still offers the old label.
        self.invalidate_message_cache(jid, cx);
        cx.notify();
    }

    pub(super) fn begin_message_delete(
        &mut self,
        jid: &str,
        message_id: &str,
        for_everyone: bool,
        cx: &mut Context<Self>,
    ) {
        self.begin_message_delete_inner(jid, message_id, Some(for_everyone), cx);
    }

    /// Open the confirmation without a scope: "for everyone" is offered in
    /// the dialog itself when it still applies, which is most of the time
    /// never the menu's question to settle.
    pub(super) fn begin_message_delete_choice(
        &mut self,
        jid: &str,
        message_id: &str,
        cx: &mut Context<Self>,
    ) {
        self.begin_message_delete_inner(jid, message_id, None, cx);
    }

    fn begin_message_delete_inner(
        &mut self,
        jid: &str,
        message_id: &str,
        preset: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let for_everyone = preset.unwrap_or(false);
        if self.delete_confirmation.is_some()
            || self.edit_draft.is_some()
            || self.paste_preview.is_some()
        {
            return;
        }
        let Some(chat) = self
            .find_chat(jid)
            .filter(|_| self.selected_chat.as_deref() == Some(jid))
        else {
            return;
        };
        let Some(message) = chat
            .messages
            .iter()
            .find(|message| message.id == message_id)
        else {
            return;
        };
        if !self.can_send()
            || !can_delete_sent(message, for_everyone, wacore::time::now_millis())
            || self
                .pending_message_actions
                .contains(&(jid.to_owned(), message_id.to_owned()))
            || self
                .pending_edits
                .contains(&(jid.to_owned(), message_id.to_owned()))
        {
            self.notify_user(
                crate::tr!(ThisMessageCanNoLongerBeDeleted),
                notices::Tone::Problem,
                cx,
            );
            return;
        }
        let preview = message.preview_text();
        let message_preview: String = preview.chars().take(120).collect();
        self.delete_confirmation = Some(DeleteConfirmation {
            jid: jid.to_owned(),
            message_ids: vec![message_id.to_owned()],
            for_everyone,
            can_everyone: can_delete_sent(message, true, wacore::time::now_millis()),
            chat_name: if chat.name.trim().is_empty() {
                jid.to_owned()
            } else {
                chat.name.clone()
            },
            message_preview,
            message_time: crate::utils::format_time_local(&message.timestamp),
        });
        cx.notify();
    }

    pub(super) fn cancel_message_delete(&mut self, cx: &mut Context<Self>) -> bool {
        if self.delete_confirmation.take().is_some() {
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(super) fn confirm_message_delete(&mut self, cx: &mut Context<Self>) {
        let scope = self
            .delete_confirmation
            .as_ref()
            .map(|confirmation| confirmation.for_everyone)
            .unwrap_or(false);
        self.confirm_message_delete_as(scope, cx);
    }

    /// Confirm with the scope chosen in the dialog, which may differ from
    /// the one the confirmation was opened with.
    pub(super) fn confirm_message_delete_as(&mut self, for_everyone: bool, cx: &mut Context<Self>) {
        let Some(confirmation) = self.delete_confirmation.take() else {
            return;
        };
        cx.notify();
        // A selection is spent once its deletion is confirmed, whichever
        // scope was chosen.
        self.message_selection.clear();
        let ids: Vec<String> = if confirmation.message_ids.len() > 1 {
            // Each message keeps its own eligibility: a selection can hold
            // our recent messages beside other people's, and only the
            // first kind can go for everyone.
            let now_ms = wacore::time::now_millis();
            self.find_chat(&confirmation.jid)
                .map(|chat| {
                    confirmation
                        .message_ids
                        .iter()
                        .filter(|id| {
                            chat.messages
                                .iter()
                                .find(|message| &message.id == *id)
                                .is_some_and(|message| {
                                    can_delete_sent(message, for_everyone, now_ms)
                                })
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        } else {
            confirmation.message_ids.clone()
        };
        for id in &ids {
            self.delete_sent_message(&confirmation.jid, id, for_everyone, cx);
        }
    }

    /// Enter select mode with one message chosen, or toggle one message
    /// in and out of the selection already open. A selection from another
    /// chat is replaced rather than mixed: its rows are not on screen.
    pub(crate) fn toggle_selection(&mut self, jid: &str, message_id: &str, cx: &mut Context<Self>) {
        let key = (jid.to_owned(), message_id.to_owned());
        if self
            .message_selection
            .first()
            .is_some_and(|(chat, _)| chat != jid)
        {
            self.message_selection.clear();
        }
        if let Some(position) = self.message_selection.iter().position(|pair| pair == &key) {
            self.message_selection.remove(position);
        } else {
            self.message_selection.push(key);
        }
        if let Some(jid) = self.selected_chat_jid() {
            self.invalidate_message_cache(&jid, cx);
        }
        cx.notify();
    }

    pub(super) fn begin_selection(&mut self, jid: &str, message_id: &str, cx: &mut Context<Self>) {
        if self.message_selection.is_empty() {
            self.message_selection
                .push((jid.to_owned(), message_id.to_owned()));
            if let Some(jid) = self.selected_chat_jid() {
                self.invalidate_message_cache(&jid, cx);
            }
            cx.notify();
        } else {
            self.toggle_selection(jid, message_id, cx);
        }
    }

    pub(super) fn cancel_selection(&mut self, cx: &mut Context<Self>) -> bool {
        if self.message_selection.is_empty() {
            return false;
        }
        self.message_selection.clear();
        if let Some(jid) = self.selected_chat_jid() {
            self.invalidate_message_cache(&jid, cx);
        }
        cx.notify();
        true
    }

    /// Forward everything selected: the picker takes the whole set and
    /// sends each one to the chat chosen there.
    pub(super) fn forward_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.forward_picker.is_some()
            || self.delete_confirmation.is_some()
            || self.chat_confirmation.is_some()
            || self.message_selection.is_empty()
        {
            return;
        }
        let (jid, first) = self.message_selection[0].clone();
        let Some(message) = self
            .find_chat(&jid)
            .and_then(|chat| chat.messages.iter().find(|m| m.id == first))
        else {
            return;
        };
        let preview: String = message.preview_text().chars().take(90).collect();
        let message_ids: Vec<String> = self
            .message_selection
            .iter()
            .filter(|(chat, _)| chat == &jid)
            .map(|(_, id)| id.clone())
            .collect();
        self.open_picker(
            super::forward::Purpose::Forward {
                source_jid: jid,
                message_ids,
            },
            preview,
            "Search chats",
            window,
            cx,
        );
    }

    /// Copy everything selected: a lone message keeps the media-aware
    /// rule, a set joins its texts the way a paste of them would read.
    pub(super) fn copy_selected(&mut self, cx: &mut Context<Self>) {
        if self.message_selection.is_empty() {
            return;
        }
        if self.message_selection.len() == 1 {
            let (jid, id) = self.message_selection[0].clone();
            self.copy_message(&jid, &id, cx);
            self.message_selection.clear();
            cx.notify();
            return;
        }
        let (jid, _) = self.message_selection[0].clone();
        let selected: Vec<String> = self
            .message_selection
            .iter()
            .filter(|(chat, _)| chat == &jid)
            .map(|(_, id)| id.clone())
            .collect();
        let texts: Vec<String> = self
            .find_chat(&jid)
            .map(|chat| {
                chat.messages
                    .iter()
                    .filter(|message| selected.contains(&message.id))
                    .map(|message| {
                        message
                            .business
                            .as_ref()
                            .map_or_else(|| message.content.clone(), |business| business.summary())
                    })
                    .filter(|text| !text.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if !texts.is_empty() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(texts.join("\n\n")));
        }
        self.message_selection.clear();
        if let Some(jid) = self.selected_chat_jid() {
            self.invalidate_message_cache(&jid, cx);
        }
        cx.notify();
    }

    /// Delete everything selected, behind the same confirmation the menu's
    /// Delete opens. Scope is still the dialog's question.
    pub(super) fn begin_selected_delete(&mut self, cx: &mut Context<Self>) {
        if self.delete_confirmation.is_some()
            || self.edit_draft.is_some()
            || self.paste_preview.is_some()
            || self.message_selection.is_empty()
        {
            return;
        }
        let (jid, first) = self.message_selection[0].clone();
        let Some(chat) = self
            .find_chat(&jid)
            .filter(|_| self.selected_chat.as_deref() == Some(jid.as_str()))
        else {
            return;
        };
        let Some(message) = chat.messages.iter().find(|message| message.id == first) else {
            return;
        };
        if !self.can_send() {
            self.notify_user(
                crate::tr!(ThisMessageCanNoLongerBeDeleted),
                notices::Tone::Problem,
                cx,
            );
            return;
        }
        let now_ms = wacore::time::now_millis();
        let can_everyone = self.message_selection.iter().any(|(_, id)| {
            chat.messages
                .iter()
                .find(|message| &message.id == id)
                .is_some_and(|message| can_delete_sent(message, true, now_ms))
        });
        let preview = message.preview_text();
        let message_preview: String = preview.chars().take(120).collect();
        self.delete_confirmation = Some(DeleteConfirmation {
            jid: jid.clone(),
            message_ids: self
                .message_selection
                .iter()
                .filter(|(chat, _)| chat == &jid)
                .map(|(_, id)| id.clone())
                .collect(),
            for_everyone: false,
            can_everyone,
            chat_name: if chat.name.trim().is_empty() {
                jid.to_owned()
            } else {
                chat.name.clone()
            },
            message_preview,
            message_time: crate::utils::format_time_local(&message.timestamp),
        });
        cx.notify();
    }
}

pub(super) fn render_message_delete(
    confirmation: &DeleteConfirmation,
    app: Entity<WhatsAppApp>,
    focus: &FocusHandle,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    let scope = if confirmation.can_everyone {
        crate::tr!(Delete)
    } else if confirmation.for_everyone {
        crate::tr!(DeleteForEveryone)
    } else {
        crate::tr!(DeleteForMe)
    };
    let delete_for_me = app.clone();
    let delete_for_everyone = app.clone();
    let chat_name = &confirmation.chat_name;
    let preview = &confirmation.message_preview;
    let message_time = &confirmation.message_time;
    let many = confirmation.message_ids.len() > 1;
    let count_label = crate::tr!(messages_selected, confirmation.message_ids.len());
    let title = if many {
        crate::tr!(ConfirmDeletionOfTheseMessages)
    } else {
        crate::tr!(ConfirmDeletionOfThisMessage)
    };
    let cancel = app.clone();
    div()
        .id("message-delete-modal")
        .debug_selector(|| "message-delete-modal".into())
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
        .child(
            div()
                .w_full()
                .max_w(metrics.bubble_max_width())
                .p(metrics.space_xxl())
                .rounded(metrics.radius_lg())
                .bg(cx.theme().background)
                .flex()
                .flex_col()
                .gap(metrics.space_lg())
                .child(
                    div()
                        .id("message-delete-scope")
                        .debug_selector(|| "message-delete-scope".into())
                        .child(scope),
                )
                .child(
                    div()
                        .id("message-delete-chat")
                        .debug_selector(|| "message-delete-chat".into())
                        .child(crate::tr!(conversation, chat_name)),
                )
                .when(many, |el| {
                    el.child(
                        div()
                            .id("message-delete-count")
                            .debug_selector(|| "message-delete-count".into())
                            .child(count_label),
                    )
                })
                .when(!many, |el| {
                    el.child(
                        div()
                            .id("message-delete-preview")
                            .debug_selector(|| "message-delete-preview".into())
                            .child(crate::tr!(message_preview, preview)),
                    )
                })
                .child(
                    div()
                        .id("message-delete-time")
                        .debug_selector(|| "message-delete-time".into())
                        .child(crate::tr!(message_time, message_time)),
                )
                .child(title)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(metrics.space_md())
                        .child(
                            div()
                                .id("message-delete-cancel")
                                .debug_selector(|| "message-delete-cancel".into())
                                .child(
                                    Button::new("message-delete-cancel-button")
                                        .label(crate::tr!(Cancel))
                                        .on_click(move |_, _, cx| {
                                            cancel.update(cx, |app, cx| {
                                                app.cancel_message_delete(cx);
                                            });
                                        }),
                                ),
                        )
                        .when(confirmation.can_everyone, |el| {
                            el.child(
                                div()
                                    .id("message-delete-for-me")
                                    .debug_selector(|| "message-delete-for-me".into())
                                    .child(
                                        Button::new("message-delete-for-me-button")
                                            .label(crate::tr!(DeleteForMe))
                                            .on_click(move |_, _, cx| {
                                                delete_for_me.update(cx, |app, cx| {
                                                    app.confirm_message_delete_as(false, cx)
                                                });
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("message-delete-for-everyone")
                                    .debug_selector(|| "message-delete-for-everyone".into())
                                    .child(
                                        Button::new("message-delete-for-everyone-button")
                                            .label(crate::tr!(DeleteForEveryone))
                                            .danger()
                                            .on_click(move |_, _, cx| {
                                                delete_for_everyone.update(cx, |app, cx| {
                                                    app.confirm_message_delete_as(true, cx)
                                                });
                                            }),
                                    ),
                            )
                        })
                        .when(!confirmation.can_everyone, |el| {
                            el.child(
                                div()
                                    .id("message-delete-confirm")
                                    .debug_selector(|| "message-delete-confirm".into())
                                    .child(
                                        Button::new("message-delete-confirm-button")
                                            .label(scope)
                                            .danger()
                                            .on_click(move |_, _, cx| {
                                                app.update(cx, |app, cx| {
                                                    app.confirm_message_delete(cx)
                                                });
                                            }),
                                    ),
                            )
                        }),
                ),
        )
        .focus_trap("message-delete-trap", focus)
}

/// The bar select mode puts over the conversation: how many are chosen,
/// and what can be done with all of them at once.
pub(super) fn render_selection_bar(
    app: Entity<WhatsAppApp>,
    count: usize,
    cx: &App,
) -> impl IntoElement + use<> {
    let metrics = cx.product().metrics;
    let forward = app.clone();
    let copy = app.clone();
    let delete = app.clone();
    let cancel = app.clone();
    div()
        .flex()
        .items_center()
        .gap(metrics.space_md())
        .px(metrics.space_lg())
        .py(metrics.space_sm())
        .rounded_full()
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .shadow_md()
        .child(div().child(crate::tr!(messages_selected, count)))
        .child(
            Button::new("selection-forward")
                .label(crate::tr!(Forward))
                .ghost()
                .on_click(move |_, window, cx| {
                    forward.update(cx, |app, cx| app.forward_selected(window, cx));
                }),
        )
        .child(
            Button::new("selection-copy")
                .label(crate::tr!(Copy))
                .ghost()
                .on_click(move |_, _, cx| {
                    copy.update(cx, |app, cx| app.copy_selected(cx));
                }),
        )
        .child(
            Button::new("selection-delete")
                .label(crate::tr!(Delete))
                .ghost()
                .danger()
                .on_click(move |_, _, cx| {
                    delete.update(cx, |app, cx| app.begin_selected_delete(cx));
                }),
        )
        .child(
            Button::new("selection-cancel")
                .label(crate::tr!(Cancel))
                .ghost()
                .on_click(move |_, _, cx| {
                    cancel.update(cx, |app, cx| {
                        app.cancel_selection(cx);
                    });
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;

    fn delete_fixture(
        cx: &mut gpui::TestAppContext,
    ) -> (gpui::VisualTestContext, Entity<WhatsAppApp>) {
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
                chat.add_message(sent(wacore::time::now_millis()));
                let mut second = sent(wacore::time::now_millis());
                second.id = "SENT-2".into();
                second.content = "second message".into();
                chat.add_message(second);
                app.chats.push(Arc::new(chat));
                let mut other = Chat::new("other@example.invalid".into());
                other.add_message(sent(wacore::time::now_millis()));
                app.chats.push(Arc::new(other));
                app
            });
            app_entity = Some(app.clone());
            gpui_component::Root::new(app, window, cx)
        });
        let app = app_entity.unwrap();
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            app.update(cx, |app, cx| {
                app.select_chat(
                    "peer@example.invalid".into(),
                    ChatOpen::ToCompose,
                    window,
                    cx,
                );
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        (cx, app)
    }

    fn sent(now_ms: i64) -> ChatMessage {
        let mut message = ChatMessage::new_outgoing("SENT-1".into(), "hello".into());
        message.timestamp = chrono::Utc.timestamp_millis_opt(now_ms).unwrap();
        message.status = MessageStatus::Sent;
        message
    }

    #[gpui::test]
    fn delete_confirmation_identifies_target_and_cancel_never_attempts_revoke(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut cx, app) = delete_fixture(cx);
        cx.update(|_window, cx| {
            app.update(cx, |app, cx| {
                app.begin_message_delete("peer@example.invalid", "SENT-2", true, cx);
                assert_eq!(app.delete_attempts.len(), 0);
                assert_eq!(
                    app.find_chat("peer@example.invalid")
                        .unwrap()
                        .messages
                        .len(),
                    2
                );
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("message-delete-modal").is_some());
        assert!(cx.debug_bounds("message-delete-scope").is_some());
        assert!(cx.debug_bounds("message-delete-chat").is_some());
        assert!(cx.debug_bounds("message-delete-preview").is_some());
        assert!(cx.debug_bounds("message-delete-time").is_some());
        cx.read(|cx| {
            let app = app.read(cx);
            let confirmation = app.delete_confirmation.as_ref().unwrap();
            assert_eq!(confirmation.jid, "peer@example.invalid");
            assert_eq!(confirmation.message_ids, vec!["SENT-2".to_string()]);
            assert!(confirmation.for_everyone);
            assert_eq!(confirmation.chat_name, "Test chat");
            assert_eq!(confirmation.message_preview, "second message");
            assert_eq!(
                confirmation.message_time,
                crate::utils::format_time_local(
                    &app.find_chat("peer@example.invalid").unwrap().messages[1].timestamp
                )
            );
            assert_eq!(app.keyboard_owner, Some(KeyboardOwner::MessageDelete));
        });
        let cancel = cx.debug_bounds("message-delete-cancel").unwrap();
        cx.simulate_click(cancel.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.read(|cx| {
            let app = app.read(cx);
            assert!(app.delete_confirmation.is_none());
            assert!(app.delete_attempts.is_empty());
            assert_eq!(
                app.find_chat("peer@example.invalid").unwrap().messages[1].content,
                "second message"
            );
        });
    }

    #[gpui::test]
    fn delete_confirmation_escape_and_chat_switch_send_nothing(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = delete_fixture(cx);
        cx.update(|_window, cx| {
            app.update(cx, |app, cx| {
                app.begin_message_delete("peer@example.invalid", "SENT-1", false, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.read(|cx| {
            let app = app.read(cx);
            assert!(app.delete_confirmation.is_none());
            assert!(app.delete_attempts.is_empty());
            assert_eq!(app.keyboard_owner, Some(KeyboardOwner::Composer));
        });
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.begin_message_delete("peer@example.invalid", "SENT-1", false, cx);
                app.select_chat(
                    "other@example.invalid".into(),
                    ChatOpen::ToCompose,
                    window,
                    cx,
                );
                app.confirm_message_delete(cx);
                assert!(app.delete_confirmation.is_none());
                assert!(app.delete_attempts.is_empty());
            });
        });
    }

    #[gpui::test]
    fn delete_confirmation_submits_each_scope_once_to_exact_message(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = delete_fixture(cx);
        for (id, for_everyone) in [("SENT-1", false), ("SENT-2", true)] {
            cx.update(|_window, cx| {
                app.update(cx, |app, cx| {
                    app.begin_message_delete("peer@example.invalid", id, for_everyone, cx);
                    assert!(app.delete_attempts.len() <= 1);
                });
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            // These fixture messages are all ours and recent, so the dialog
            // offers both scopes and the button names the scope it picks.
            let selector = if for_everyone {
                "message-delete-for-everyone"
            } else {
                "message-delete-for-me"
            };
            let confirm = cx.debug_bounds(selector).unwrap();
            cx.simulate_click(confirm.center(), gpui::Modifiers::default());
            cx.run_until_parked();
            cx.simulate_click(confirm.center(), gpui::Modifiers::default());
            cx.run_until_parked();
        }
        cx.read(|cx| {
            let app = app.read(cx);
            assert_eq!(
                app.delete_attempts,
                vec![
                    ("peer@example.invalid".into(), "SENT-1".into(), false),
                    ("peer@example.invalid".into(), "SENT-2".into(), true),
                ]
            );
            assert_eq!(
                app.find_chat("peer@example.invalid")
                    .unwrap()
                    .messages
                    .len(),
                2
            );
            assert!(app.notices().read(cx).has_problem("daemon is unavailable"));
        });
    }

    #[gpui::test]
    fn stale_or_busy_delete_confirmation_cannot_attempt_revoke(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = delete_fixture(cx);
        cx.update(|_window, cx| {
            app.update(cx, |app, cx| {
                app.begin_message_delete("peer@example.invalid", "SENT-1", true, cx);
                // A second action cannot replace the first modal's target.
                app.begin_message_delete("peer@example.invalid", "SENT-2", false, cx);
                assert_eq!(
                    app.delete_confirmation.as_ref().unwrap().message_ids,
                    vec!["SENT-1".to_string()]
                );
                app.pending_message_actions
                    .insert(("peer@example.invalid".into(), "SENT-1".into()));
                app.confirm_message_delete(cx);
                app.confirm_message_delete(cx);
                assert!(app.delete_attempts.is_empty());
                assert!(app.delete_confirmation.is_none());
            });
        });
    }

    #[gpui::test]
    fn deleted_or_expired_target_is_rechecked_after_confirmation_opens(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut cx, app) = delete_fixture(cx);
        cx.update(|_window, cx| {
            app.update(cx, |app, cx| {
                app.begin_message_delete("peer@example.invalid", "SENT-1", true, cx);
                app.find_chat_mut("peer@example.invalid")
                    .unwrap()
                    .messages
                    .retain(|message| message.id != "SENT-1");
                app.confirm_message_delete(cx);
                assert!(app.delete_attempts.is_empty());
                assert!(app.delete_confirmation.is_none());

                app.begin_message_delete("peer@example.invalid", "SENT-2", true, cx);
                app.find_chat_mut("peer@example.invalid")
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|message| message.id == "SENT-2")
                    .unwrap()
                    .timestamp = chrono::Utc
                    .timestamp_millis_opt(wacore::time::now_millis() - 3 * 24 * 60 * 60 * 1_000)
                    .unwrap();
                app.confirm_message_delete(cx);
                assert!(app.delete_attempts.is_empty());
                assert_eq!(
                    app.find_chat("peer@example.invalid").unwrap().messages[0].content,
                    "second message"
                );
            });
        });
    }
}
