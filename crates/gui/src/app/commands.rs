//! Window-level commands: search, settings, and dismissing overlays.
//!
//! Each is one method so the keyboard binding, the toolbar button and the
//! empty-state action all dispatch the same thing and cannot disagree about
//! what it does.

use super::*;

impl WhatsAppApp {
    /// Move the open conversation by one viewport and let normal paging fetch
    /// older rows when the movement reaches the loaded history's start.
    pub fn page_chat_history(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(selected_chat) = self.selected_chat.as_deref() else {
            return;
        };
        if self.visible_chat.as_deref() != Some(selected_chat)
            || self.message_list.item_count() == 0
        {
            return;
        }
        let distance = crate::platform::keyboard::page_scroll_distance(window);
        let distance = if forward { distance } else { -distance };
        let drawn_by = self
            .body
            .as_ref()
            .map_or(cx.entity_id(), |body| body.entity_id());
        crate::glide::page(&self.message_list, distance, drawn_by, window, cx);
    }

    /// Move focus to the conversation search field.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Only where there is a list to search. Every case below reaches the
        // field by *navigating* to it — out of Settings, off Status, back to
        // the list on a phone — and there is nowhere to navigate to from the
        // screens on the way to a conversation: the field does not exist
        // there, and focusing it anyway handed the keyboard to something
        // outside the frame, which is a window that has stopped listening.
        // Unreachable before the shortcut worked without a click.
        if !matches!(
            self.app_state,
            AppState::Connected | AppState::Offline | AppState::OfflineLoggedOut { .. }
        ) {
            return;
        }
        // Searching from inside Settings means leaving Settings: the field
        // being focused is behind it.
        self.close_settings(cx);
        // And so does searching from Status: the field belongs to the chat
        // list, and that list is not on screen while the status list is in its
        // slot. Focusing it there handed the keyboard to an input nothing was
        // drawing — the shortcut looked like it had done nothing, and every
        // keystroke after it edited a query no one could see.
        if !self.destination.has_conversations() {
            self.set_destination(Destination::Chats, window, cx);
        }
        // Mobile shows one pane at a time, and the field lives on the list.
        if self.mobile_panel.is_chat() {
            self.mobile_panel = MobilePanel::ChatList;
        }
        self.ensure_chat_search_input(window, cx);
        self.search
            .update(cx, |search, cx| search.focus_list_input(window, cx));
        cx.notify();
    }

    pub fn media_viewer<'a>(&self, cx: &'a App) -> Option<&'a MediaViewer> {
        self.viewer.read(cx).showing()
    }

    pub fn viewer_focus<'a>(&self, cx: &'a App) -> &'a FocusHandle {
        self.viewer.read(cx).focus()
    }

    /// The message the viewer is showing, resolved against the live chat so
    /// a download that finished behind it is what gets drawn.
    pub fn media_viewer_message<'a>(&'a self, cx: &App) -> Option<&'a ChatMessage> {
        let viewer = self.viewer.read(cx);
        let jid = viewer.jid()?;
        let id = viewer.current_id()?;
        self.find_chat(jid)?
            .messages
            .iter()
            .find(|message| message.id == id)
    }

    /// Open a picture full screen.
    ///
    /// A video plays there at once. Silently does nothing for anything else:
    /// the bubble decides what is tappable, and this is the backstop for a
    /// row that changed under the click.
    pub fn open_media_viewer(
        &mut self,
        message_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(jid) = self.selected_chat.clone() else {
            return;
        };
        let Some(chat) = self.find_chat(&jid) else {
            return;
        };
        let Some(viewer) = MediaViewer::open(jid, message_id, &chat.messages) else {
            return;
        };
        self.viewer.update(cx, |state, cx| state.open(viewer, cx));
        // A photo and a voice note both want the speakers; opening one stops
        // the other rather than talking over it. A video opens by playing,
        // which does the same, and pressed again while it plays it plays on.
        self.sync_viewer_video(cx);
        if self.viewer_video_props().is_none() {
            self.stop_user_media();
        }
        self.fetch_viewer_picture(cx);
        // The arrow keys follow in `sync_overlay_focus`, on this same frame —
        // and, unlike focusing here, they are handed back when the viewer
        // goes away, however it goes away.
        let _ = window;
        cx.notify();
    }

    pub fn close_media_viewer(&mut self, cx: &mut Context<Self>) -> bool {
        let closed = self.viewer.update(cx, |state, cx| state.close(cx));
        if closed {
            self.sync_viewer_video(cx);
            cx.notify();
        }
        closed
    }

    /// Walk to the next picture in the conversation.
    pub fn step_media_viewer(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(jid) = self.viewer.read(cx).jid().map(str::to_string) else {
            return;
        };
        // The messages are read where they lie: the viewer is somewhere else
        // now, so re-resolving it no longer needs `self` mutably while a chat
        // is borrowed out of it.
        let messages = self.find_chat(&jid).map(|chat| chat.messages.as_slice());
        self.viewer
            .update(cx, |state, cx| state.step(forward, messages, cx));
        self.sync_viewer_video(cx);
        self.fetch_viewer_picture(cx);
        cx.notify();
    }

    /// Fetch the full picture behind the thumbnail the viewer is showing.
    ///
    /// Into memory only: the viewer is the preview, and nothing reaches the
    /// disk until the reader presses Save.
    pub(crate) fn fetch_viewer_picture(&mut self, cx: &mut Context<Self>) {
        let Some(jid) = self.viewer.read(cx).jid().map(str::to_string) else {
            return;
        };
        let Some(message) = self.media_viewer_message(cx) else {
            return;
        };
        if crate::labs::hidden_by_delete(message)
            || !super::viewer::needs_full_fetch(message)
            || self.is_downloading(&message.id)
            || (self.selected_chat.as_deref() == Some(jid.as_str())
                && self.is_document_downloading(&message.id))
        {
            return;
        }
        let Some(downloadable) = message
            .media
            .as_ref()
            .and_then(|media| media.downloadable.clone())
        else {
            return;
        };
        let id = message.id.clone();
        self.download_image(jid, id, downloadable, cx);
    }

    pub fn conversation_search<'a>(&self, cx: &'a App) -> Option<&'a ConversationSearch> {
        self.search.read(cx).conversation()
    }

    pub fn conversation_search_input<'a>(&self, cx: &'a App) -> Option<&'a Entity<InputState>> {
        self.search.read(cx).conversation_input()
    }

    /// Open — or close — the search over the conversation on screen.
    ///
    /// A toggle, because the header's magnifier is the only way in and the
    /// only way out other than Escape, and a control that can only open is
    /// half a control.
    pub fn toggle_conversation_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected_chat) = self.selected_chat.as_deref() else {
            return;
        };
        if self.visible_chat.as_deref() != Some(selected_chat) {
            return;
        }
        if self.search.read(cx).conversation().is_some() {
            self.close_conversation_search(cx);
            return;
        }
        let Some(jid) = self.selected_chat.clone() else {
            // Nothing open to search. The list's own field is the right
            // answer there, and is what the empty state points at.
            self.focus_search(window, cx);
            return;
        };
        // Built and subscribed here for the reason
        // [`Self::ensure_chat_search_input`] gives: a handler registered on
        // the search would be handed the search leased, and every answer it
        // has goes back through a method that updates it.
        let input = self
            .search
            .read(cx)
            .conversation_input()
            .is_none()
            .then(|| {
                use gpui_component::input::InputEvent;

                let input = cx.new(|cx| {
                    InputState::new(window, cx).placeholder(crate::tr!(SearchInThisConversation))
                });
                cx.subscribe(&input, |this, input, event: &InputEvent, cx| match event {
                    InputEvent::Change => {
                        let query = input.read(cx).value().to_string();
                        this.set_conversation_search(query, cx);
                    }
                    // Enter walks to the next match rather than submitting
                    // anything: there is nothing to submit, and stepping is
                    // what the reader wants after typing.
                    InputEvent::PressEnter { shift, .. } => {
                        this.step_conversation_search(!shift, cx);
                    }
                    _ => {}
                })
                .detach();
                input
            });
        self.search.update(cx, |search, cx| {
            search.open_conversation(jid, input, window, cx);
        });
        cx.notify();
    }

    pub fn close_conversation_search(&mut self, cx: &mut Context<Self>) -> bool {
        let closed = self
            .search
            .update(cx, |search, cx| search.close_conversation(cx));
        if closed {
            self.keyboard_owner = None;
            cx.notify();
        }
        closed
    }

    /// Re-run the query, and follow it to its match.
    ///
    /// The messages are read where they lie: the search is somewhere else
    /// now, so refreshing it no longer needs a mutable borrow of one field
    /// while another is read — which is what used to force a clone of the
    /// entire message vector, on every keystroke, in the longest conversation
    /// the reader has.
    pub fn set_conversation_search(&mut self, query: String, cx: &mut Context<Self>) {
        let Some(jid) = self.search.read(cx).conversation_jid().map(str::to_string) else {
            return;
        };
        let target = match self.find_chat(&jid) {
            Some(chat) => self.search.update(cx, |search, cx| {
                search.refresh_conversation(&query, &chat.messages, cx)
            }),
            None => None,
        };
        if let Some(target) = target {
            self.jump_to_message(&target, cx);
        }
        cx.notify();
    }

    /// Walk the matches. `forward` is down the timeline, the way reading goes.
    pub fn step_conversation_search(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(target) = self
            .search
            .update(cx, |search, cx| search.step_conversation(forward, cx))
        else {
            return;
        };
        self.point_out_message(&target, cx);
        cx.notify();
    }

    /// Empty the search field and restore the full list.
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.clear_list_query(window, cx));
        self.invalidate_chat_cache();
        self.refresh_global_search(cx);
        cx.notify();
    }

    /// Open Settings over the conversation view.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Only over a window that has one. Settings is drawn in place of the
        // conversation view and nowhere else, so opening it from the pairing
        // or error screen used to set a state nothing drew — invisible until
        // the connection finished and then already open. Harmless while the
        // only route was a click on a screen that has no such control, and
        // not once the shortcut works before the first click.
        if !matches!(
            self.app_state,
            AppState::Connected | AppState::Offline | AppState::OfflineLoggedOut { .. }
        ) {
            return;
        }
        // Settings replaces the conversation surface. A media fetch may keep
        // running, but its autoplay intent belongs to the conversation that
        // was just hidden and must not start behind Settings.
        self.cancel_hidden_media_autoplay();
        if self.showing_settings(cx) {
            return;
        }
        // Settings replaces the body, so a viewer left open is a surface
        // that is not drawn and still owns things: `sync_overlay_focus`
        // keeps handing it the keyboard, and `close_overlay` spends the
        // first Escape closing it — so Settings appears to ignore Escape
        // once. A picture and a screen over the same slot is one too many.
        self.close_media_viewer(cx);
        // The message menu is drawn over the conversation too, so it goes
        // the same way rather than floating over Settings.
        self.dismiss_message_menu(window, cx);
        self.clear_settings_search(window, cx);
        let state = SettingsState::new(cx.product().settings());
        self.settings
            .update(cx, |settings, cx| settings.show(state, cx));
        // Asked on open rather than on reaching the pane: it is two
        // directory reads in another process, and a pane that starts on
        // "measuring…" every time is worse than one that is already right.
        self.refresh_storage_usage(cx);
        // And the plugin folder, for the same reason and on the same
        // terms: it is a request to the process that holds it, answered
        // whenever that process gets to it.
        self.refresh_installed_plugins(cx);
        cx.notify();
    }

    /// Move to another pane, re-measuring what that pane is about.
    pub fn set_settings_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        crate::views::settings_find::forget(cx);
        let Some(section) = self
            .settings
            .update(cx, |settings, cx| settings.set_section(section, cx))
        else {
            return;
        };
        self.cancel_camera_preview(cx);
        self.quick_reaction_editor = None;
        self.settings
            .update(cx, |settings, _| settings.devices.cancel_prepared_call());
        if section == SettingsSection::AudioVideo {
            self.refresh_call_devices(cx);
        }
        if section == SettingsSection::Storage {
            // Re-measured on arrival: a download since the pane was last
            // open has changed the number it is about to show.
            self.refresh_storage_usage(cx);
        }
        if section == SettingsSection::Plugins {
            self.refresh_installed_plugins(cx);
        }
        if section == SettingsSection::Chats {
            self.refresh_scheduled(cx);
        }
        cx.notify();
    }

    /// Open the page a search found, at the setting it found there.
    pub(crate) fn open_found_setting(
        &mut self,
        found: crate::views::settings_find::Found,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_settings_section(found.section, cx);
        self.clear_settings_search(window, cx);
        if let Some(title) = found.title
            && let Some(scroll) = self.settings(cx).map(|settings| settings.scroll.clone())
        {
            crate::views::settings_find::point_at(title, scroll, cx);
        }
        cx.notify();
    }

    /// Empty the search. True when there was something in it.
    pub(super) fn clear_settings_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(search) = &self.settings_search else {
            return false;
        };
        let filled = !search.read(cx).value().is_empty();
        if filled {
            search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        filled
    }

    /// The fields of Settings: built once, in a render pass, where the window
    /// is at hand. Asking for the window from inside a click handler fails
    /// while that same window is being updated, and the fields never appeared.
    pub(crate) fn ensure_settings_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_search.is_none() {
            let search = cx.new(|cx| {
                gpui_component::input::InputState::new(window, cx)
                    .placeholder(crate::tr!(SettingsSearch))
            });
            cx.observe(&search, |_, _, cx| cx.notify()).detach();
            cx.subscribe_in(&search, window, |app, search, event, window, cx| {
                use gpui_component::input::InputEvent;
                if matches!(event, InputEvent::PressEnter { .. })
                    && let Some(&found) =
                        crate::views::settings_find::search(&search.read(cx).value()).first()
                {
                    app.open_found_setting(found, window, cx);
                }
            })
            .detach();
            self.settings_search = Some(search);
            self.pin_input = Some(cx.new(|cx| {
                gpui_component::input::InputState::new(window, cx)
                    .placeholder("PIN")
                    .masked(true)
            }));
        }
        if self.quick_reply_form.is_none() {
            self.quick_reply_form = Some((
                cx.new(|cx| {
                    gpui_component::input::InputState::new(window, cx)
                        .placeholder(crate::tr!(LabsShortcut))
                }),
                cx.new(|cx| {
                    gpui_component::input::InputState::new(window, cx)
                        .placeholder(crate::tr!(LabsText))
                }),
            ));
        }
    }

    /// Close Settings, keeping whatever theme is currently installed.
    ///
    /// The draft was applied live as it was edited, so closing is not a
    /// discard — `revert_theme` is the way back.
    pub fn close_settings(&mut self, cx: &mut Context<Self>) -> bool {
        self.cancel_camera_preview(cx);
        self.quick_reaction_editor = None;
        crate::views::settings_find::forget(cx);
        let closed = self.settings.update(cx, |settings, cx| settings.close(cx));
        if closed {
            cx.notify();
        }
        closed
    }

    /// Escape: dismiss the topmost surface, one layer per press.
    ///
    /// Ordered from the top down. A call card is above Settings, and a reply
    /// being composed is below both because it lives inside the composer. The
    /// details panes are above the composer but inside the conversation, and
    /// the conversation itself is the last layer: one more press leaves the
    /// chat rather than the application.
    pub fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The waiting strip is the topmost thing on screen when it is up, so
        // Escape refuses that caller and leaves the call underneath alone.
        if self.call_state(cx).waiting().is_some() {
            self.decline_waiting_call(cx);
            return;
        }
        if self.close_message_menu(window, cx)
            || self.close_reaction_picker(window, cx)
            || self.close_quick_reaction_editor(cx)
            || self.cancel_message_delete(cx)
            || self.cancel_forward_picker(cx)
            || self.cancel_selection(cx)
            || self.close_message_info(cx)
            || self.close_reactors(cx)
            || self.close_poll_votes(cx)
            || self.close_thread_replies(cx)
            || self.close_command_palette(cx)
            || self.close_poll_composer(cx)
            || self.close_camera_capture(cx)
            || self.close_sticker_maker(cx)
            || self.close_sticker_hub(cx)
            || self.close_schedule_picker(cx)
            || self.close_scheduled_list(cx)
            || self.cancel_chat_confirmation(cx)
            || self.cancel_account_confirmation(cx)
            || self.cancel_account_rename(cx)
            || self.cancel_invite_prompt(cx)
            || self.close_wrapped(cx)
        {
            return;
        }
        if !self.showing_settings(cx) && self.close_picture(cx) {
            return;
        }
        if self.close_media_viewer(cx) {
            return;
        }
        if self.showing_settings(cx) {
            if !self.clear_settings_search(window, cx) {
                self.close_settings(cx);
            }
            return;
        }
        if let Some(input) = self.input_area.clone()
            && input.update(cx, |view, cx| view.close_picker(window, cx))
        {
            return;
        }
        if self.contact_info_open
            && self.group_panel.is_some()
            && self.responsive_layout(window, cx).show_chat_area()
        {
            self.close_group_panel(window, cx);
            return;
        }
        if self.contact_info_open
            && self.member_search.is_some()
            && self.responsive_layout(window, cx).show_chat_area()
        {
            self.hide_members(window, cx);
            return;
        }
        if self.close_conversation_search(cx) {
            return;
        }
        if self.is_searching(cx) {
            self.clear_search(window, cx);
            return;
        }
        // An open microphone goes before anything that is merely on screen.
        if let Some(input) = self.input_area.clone()
            && input.update(cx, |view, cx| view.discard_dictation(window, cx))
        {
            return;
        }
        if self.cancel_message_edit(window, cx) {
            return;
        }
        // The details panes are drawn beside the conversation but above the
        // composer, and opening one does not move the keyboard off the text
        // box. Checked before the composer for that reason: the reader who
        // opens contact info and presses Escape is closing the panel, and a
        // press that only moved focus back looked like nothing happened.
        // They are mutually exclusive, so one press closes whichever is up.
        // Only counts while the conversation is on screen: a flag left over
        // from a wider window would otherwise spend a press on nothing.
        if self.responsive_layout(window, cx).show_chat_area()
            && (self.contact_info_open || self.shared_files_open)
        {
            self.group_panel = None;
            self.contact_info_open = false;
            self.shared_files_open = false;
            cx.notify();
            return;
        }
        let composer_focused = self
            .input_area
            .as_ref()
            .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window));
        if self.keyboard_owner == Some(KeyboardOwner::Composer) || composer_focused {
            self.keyboard_intent = ChatOpen::ToPreview;
            self.keyboard_owner = Some(KeyboardOwner::Root);
            window.focus(&self.root_focus, cx);
            cx.notify();
            return;
        }
        // Nothing above the conversation was open. On mobile the way "out" of
        // the panel is also the way out of a status reader, which is the same
        // gesture; and on every layout the conversation is the last layer, so
        // Escape leaves it rather than the application.
        if !self.close_chat(window, cx) && self.mobile_panel.is_chat() {
            self.navigate_back(cx);
        }
    }

    /// Leave the conversation the window is showing.
    ///
    /// The counterpart of [`Self::select_chat`], and the last layer of Escape:
    /// once every surface above the conversation has been dismissed, the
    /// reader pressed it to leave the chat, not to quit the application. On a
    /// phone this is the same move Back makes; on a desktop the conversation
    /// pane is left showing its empty state.
    ///
    /// Whatever belonged to the conversation goes with it. Its draft goes back
    /// in the map first, because the composer is one shared field and the text
    /// in it belongs to the chat being left; then the typing indicator is
    /// released and the surfaces opened over the chat are closed. The chat
    /// list keeps its place, so the next conversation can be picked up where
    /// the reader left the list.
    ///
    /// Returns whether there was a conversation to close, which is what tells
    /// Escape whether it has run out of layers.
    pub fn close_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // The drawn conversation, not merely a remembered one: a selection is
        // kept while the window shows Status or Settings, and Escape there is
        // closing something else. This is also the same filter the pane draws
        // by, so Escape can never close a chat that is not on screen.
        let Some(jid) = self.selected_destination_jid() else {
            return false;
        };
        // Before the composer is touched: leaving an edit restores the text
        // the edit replaced, and that text is this chat's draft.
        self.leave_message_edit(window, cx);
        self.cancel_message_delete(cx);
        // Files waiting here stay, with the message they answer.
        self.stash_waiting_reply();
        self.cancel_reply(cx);
        self.close_media_viewer(cx);
        self.close_conversation_search(cx);
        self.member_search = None;
        self.group_panel = None;
        self.contact_info_open = false;
        self.shared_files_open = false;
        // The composer is shared by every conversation, so closing without
        // stashing its text would silently discard a half-written message that
        // reopening the chat could no longer find.
        if let Some(input) = self.input_area.clone() {
            let text = input.update(cx, |view, cx| view.swap_content("".into(), window, cx));
            if text.text().trim().is_empty() {
                if self.drafts.remove(&jid).is_some() {
                    self.invalidate_chat_cache();
                }
            } else {
                self.drafts.insert(jid.clone(), text);
                // The list draws a "Draft" preview off this map.
                self.invalidate_chat_cache();
            }
            input.update(cx, |view, _| view.reset_typing());
        }
        // Presence is about this conversation too: leaving silently would let
        // the other side read "typing…" until the session timed it out.
        if self.composing_chat.as_deref() == Some(jid.as_str()) {
            self.composing_chat = None;
            if let Some(client) = &self.client {
                client.send_paused(&jid);
            }
        }
        // A placeholder chat — "New chat" to someone, nothing written yet — was
        // somewhere to type, not a conversation, and leaving it through Escape
        // is the same leaving as clicking another chat. One holding a draft
        // stays, because the draft has to live in the list it appears in.
        if self.unwritten_chat.as_deref() == Some(jid.as_str()) {
            self.unwritten_chat = None;
            if !self.drafts.contains_key(&jid)
                && !self.waiting_files.contains_key(&jid)
                && self
                    .find_chat(&jid)
                    .is_some_and(|chat| chat.messages.is_empty())
            {
                self.chats.retain(|chat| chat.jid != jid);
                self.invalidate_chat_cache();
            }
        }
        // A selection made with the mouse belongs to this conversation too.
        clear_window_message_selection(window, cx);
        // A hidden conversation is not one still waiting to play: an answer to
        // a download can arrive after the pane is gone.
        self.stop_user_media();
        self.selected_chat = None;
        self.restore_waiting_files(cx);
        // A destination switch restores the remembered selection, so a chat
        // closed here must not come back by way of another tab and back.
        if self.destination.has_conversations() {
            self.destination_selections
                .insert(self.destination.id(), None);
        }
        self.mobile_panel = MobilePanel::ChatList;
        // The composer this chat owned is no longer drawn, so the keyboard
        // goes back to the window. The next frame's sync hands it to the chat
        // list, which is the resting owner of a window with no chat open.
        self.keyboard_owner = None;
        window.focus(&self.root_focus, cx);
        cx.notify();
        true
    }

    /// Switch preset, taking its palette wholesale.
    pub fn set_theme_preset(
        &mut self,
        preset: crate::theme::Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings
            .update(cx, |settings, cx| settings.set_preset(preset, window, cx));
    }

    pub fn toggle_theme_favourite(
        &mut self,
        preset: crate::theme::Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.toggle_favourite(preset, window, cx)
        });
    }

    pub fn set_language(
        &mut self,
        language: Option<crate::i18n::Language>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.set_language(language, window, cx)
        });
        // Their hints are in the language they were made in. The next draw
        // makes them again.
        self.settings_search = None;
        self.quick_reply_form = None;
        cx.notify();
    }

    pub fn set_theme_density(
        &mut self,
        density: crate::theme::metrics::Density,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings
            .update(cx, |settings, cx| settings.set_density(density, window, cx));
    }

    /// Choose the accent colour.
    pub fn set_accent(
        &mut self,
        accent: crate::theme::accent::Accent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings
            .update(cx, |settings, cx| settings.set_accent(accent, window, cx));
    }

    /// Follow the system's light/dark appearance, or stop following it.
    pub fn set_follow_system(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.set_follow_system(on, window, cx)
        });
    }

    /// The preset drawn while the system is light.
    pub fn set_light_theme(
        &mut self,
        preset: crate::theme::Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.set_light_theme(preset, window, cx)
        });
    }

    /// The preset drawn while the system is dark.
    pub fn set_dark_theme(
        &mut self,
        preset: crate::theme::Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.set_dark_theme(preset, window, cx)
        });
    }

    /// Preview an opaque interface without changing the saved wallpaper.
    pub fn set_reduce_transparency(
        &mut self,
        reduce: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.set_reduce_transparency(reduce, window, cx)
        });
    }

    /// Choose what an ordinary theme's window is made of.
    pub fn set_window_material(
        &mut self,
        material: crate::theme::window_material::WindowMaterial,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.set_window_material(material, window, cx)
        });
    }

    /// Choose how much of the window that material shows in.
    pub fn set_see_through(
        &mut self,
        reach: crate::theme::window_material::SeeThrough,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.set_see_through(reach, window, cx)
        });
    }

    /// Choose which drawings the icons use, from the next start on.
    pub fn set_icon_style(
        &mut self,
        style: crate::theme::icon_style::IconStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.set_icon_style(style, window, cx)
        });
    }

    pub fn set_theme_motion(
        &mut self,
        motion: crate::motion::MotionLevel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings
            .update(cx, |settings, cx| settings.set_motion(motion, window, cx));
    }

    /// Show or hide the labels in the side rail, and remember the choice.
    pub fn toggle_rail(&mut self, cx: &mut Context<Self>) {
        self.rail_expanded = !self.rail_expanded;
        let mut saved = crate::theme::config::load();
        saved.rail_expanded = self.rail_expanded;
        if let Err(error) = crate::theme::config::save(&saved) {
            log::warn!("the side rail's width was not remembered: {error}");
        }
        cx.notify();
    }

    /// Choose the chat wallpaper.
    pub fn set_wallpaper(
        &mut self,
        wallpaper: crate::theme::wallpaper::Wallpaper,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.set_wallpaper(wallpaper, window, cx)
        });
    }

    /// How large the drawings of a doodle wallpaper are.
    pub fn set_doodle_size(
        &mut self,
        size: crate::theme::doodle::DoodleSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |settings, cx| {
            settings.set_doodle_size(size, window, cx)
        });
    }

    pub fn set_message_scale(&mut self, scale: u16, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.set_message_scale(scale, window, cx)
        });
    }

    /// Nudge the base font, which scales the whole interface.
    pub fn step_font_size(&mut self, delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| {
            settings.step_font_size(delta, window, cx)
        });
    }

    /// Put back the theme that was in force when Settings opened.
    pub fn revert_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.revert(window, cx));
    }

    /// Write the draft to `theme.json`.
    pub fn save_theme(&mut self, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, cx| settings.save(cx));
    }

    /// Re-read `theme.json` from disk, discarding the draft.
    pub fn reload_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.reload(window, cx));
    }
}
