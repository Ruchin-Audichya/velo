//! Acting on a message: replying, retrying, reacting, jumping to a quote.

use super::*;
use crate::components::PickerMedia;
use crate::components::message_bubble::POLL_FACES;
use crate::session::StickerSource;

/// The stickers the reaction picker offers.
#[derive(Clone)]
pub struct StickerPage {
    /// Those in this account's chats, gathered as the page opened.
    pub from_chats: std::rc::Rc<[PickerMedia]>,
    /// The pack showing, or none for the ones in the chats.
    pub shelf: Option<gpui::SharedString>,
}

/// [`Resend`] with the message let go of.
///
/// The answer borrows the chat and sending needs `self` mutably, so this is
/// the same two cases holding what they name.
enum Retry {
    Text(String),
    /// Boxed: a `MediaContent` is ten times the size of a `String`, and this
    /// value exists for one statement.
    VoiceNote(Box<MediaContent>),
}

/// The people whose pictures these messages' polls draw, each once. We are
/// one of them wherever there is a poll: a tap puts our own face on it.
pub(super) fn drawn_poll_voters(messages: &[ChatMessage], own: Vec<String>) -> Vec<String> {
    let mut voters: Vec<String> = Vec::new();
    let mut any = false;
    for poll in messages.iter().filter_map(|message| message.poll.as_ref()) {
        any = true;
        for option in 0..poll.options.len() as u32 {
            for vote in poll.voters(option).take(POLL_FACES) {
                if !vote.from_me && !voters.contains(&vote.voter) {
                    voters.push(vote.voter.clone());
                }
            }
        }
    }
    if any {
        voters.extend(own);
    }
    voters
}

impl WhatsAppApp {
    /// Focus target for the call card, so its actions are reachable from the
    /// keyboard while it floats.
    pub fn call_focus(&self) -> &FocusHandle {
        &self.call_focus
    }

    /// Scroll the timeline so that a row is the first below the bar with the
    /// name.
    ///
    /// The place is given as one above the row, since the rows up there may not
    /// have been measured yet; the timeline settles it once they are.
    pub(super) fn put_timeline_row_first(&self, item_ix: usize) {
        // The first row brings the room for the bar itself.
        let offset_in_item = if item_ix == 0 {
            gpui::Pixels::ZERO
        } else {
            -self.timeline_cover
        };
        self.message_list.scroll_to(gpui::ListOffset {
            item_ix,
            offset_in_item,
        });
    }

    /// Scroll the timeline as little as it takes to have a row in full view,
    /// clear of both bars.
    pub(super) fn reveal_timeline_row(&self, item_ix: usize) {
        let list = &self.message_list;
        let line = list.viewport_bounds().top() + self.timeline_cover;
        let above = item_ix <= list.logical_scroll_top().item_ix
            || list
                .bounds_for_item(item_ix)
                .is_some_and(|bounds| bounds.top() < line);
        if above {
            self.put_timeline_row_first(item_ix);
        } else {
            list.scroll_to_reveal_item(item_ix);
        }
    }

    /// Scroll the timeline to a message, for the jump out of a quote.
    ///
    /// A quote is a snapshot, so the original may not be loaded — it can be
    /// older than the window, or deleted. Saying nothing is the honest
    /// outcome there; the quote still shows what was said.
    pub fn jump_to_message(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.selected_chat_data() else {
            return;
        };
        let Some(position) = chat.messages.iter().position(|m| m.id == message_id) else {
            debug!("quoted message {message_id} is outside the loaded window");
            return;
        };
        // Timeline coordinates, not message coordinates: dividers and the
        // typing row are items too, so the two indices diverge.
        let cache = self.message_list_cache.borrow();
        let found = cache.get(&chat.jid).and_then(|cache| {
            let row = cache.items.iter().position(|item| item.shows(position))?;
            Some((row, cache.file_line(row, position)))
        });
        drop(cache);

        if let Some((item_ix, line)) = found {
            self.reveal_timeline_row(item_ix);
            // A long block of files may be taller than the view, and then its
            // edge is not where this file is.
            if line > 1 {
                let metrics = cx.product().metrics;
                let height = metrics.file_page_height() + metrics.space_xl() * 2.;
                self.message_list.scroll_to(gpui::ListOffset {
                    item_ix,
                    offset_in_item: height * (line - 1) as f32 - self.timeline_cover,
                });
            }
            cx.notify();
        }
    }

    /// Whether the last layout of `jid`'s timeline said something new about its
    /// newest message.
    pub(crate) fn latest_changed(&self, jid: &str, away: bool) -> bool {
        self.away_from_latest != away
            // On its way to the unread divider, which is not yet laid out.
            || (!away && !self.pending_unread_scroll && !self.has_seen_newest(jid))
    }

    /// Keep what that layout said: whether the newest message is out of view,
    /// which is when the button back to it shows, and otherwise that the
    /// reader has seen it.
    pub(crate) fn note_away_from_latest(&mut self, jid: &str, away: bool, cx: &mut Context<Self>) {
        // The reader may have opened another chat since that layout.
        if self.selected_chat.as_deref() != Some(jid) || !self.latest_changed(jid, away) {
            return;
        }
        if !away {
            self.note_newest_seen(jid);
        }
        if self.away_from_latest != away {
            self.away_from_latest = away;
            if !away {
                self.for_me_waiting.clear();
            }
            cx.notify();
        }
    }

    /// [`Self::jump_to_message`], and mark the message for a moment.
    ///
    /// For a jump the reader asked for. Typing in the search field moves the
    /// view with every letter, and marking each stop would only flicker.
    pub(crate) fn point_out_message(&mut self, message_id: &str, cx: &mut Context<Self>) {
        self.jump_to_message(message_id, cx);
        let Some(jid) = self.selected_chat_data().map(|chat| chat.jid.clone()) else {
            return;
        };
        let at = wacore::time::Instant::now();
        self.pointed_out = Some((jid, message_id.to_owned(), at));
        cx.notify();
        cx.spawn(async move |entity: WeakEntity<Self>, cx| {
            cx.background_executor()
                .timer(crate::motion::POINT_OUT)
                .await;
            let _ = entity.update(cx, |app, cx| {
                // A later jump has its own mark and its own end.
                if app
                    .pointed_out
                    .as_ref()
                    .is_some_and(|(_, _, marked)| *marked == at)
                {
                    app.pointed_out = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Start composing a reply to `message_id`.
    pub fn begin_reply(&mut self, message_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit_is_pending() {
            return;
        }
        self.cancel_message_edit(window, cx);
        let Some(reply) = self.reply_draft(message_id, cx) else {
            return;
        };
        self.set_reply(reply, window, cx);
    }

    /// Answer a group's message in the chat with whoever wrote it.
    pub fn begin_private_reply(
        &mut self,
        message_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.edit_is_pending() {
            return;
        }
        let Some((mut draft, target)) = self.reply_draft(message_id, cx) else {
            return;
        };
        if draft.sender_is_self || draft.sender.is_empty() {
            return;
        }
        draft.from_chat = self.selected_chat.clone();
        let person = draft.sender.clone();
        let name = Some(draft.sender_name.clone());
        self.message_person_about(person, name, Some((draft, target)), window, cx);
    }

    /// The reply bar for a message of the open chat.
    fn reply_draft(&self, message_id: &str, cx: &gpui::App) -> Option<(ReplyDraft, ReplyTarget)> {
        let chat = self.selected_chat_data()?;
        let message = chat.messages.iter().find(|m| m.id == message_id)?;

        let sender_name = if message.is_from_me {
            self.account_name.clone().unwrap_or_default()
        } else {
            chat.author_name(message)
                .map(str::to_owned)
                .unwrap_or_else(|| chat.name.clone())
        };
        let (preview, kind) = message.quoted_body();

        // `sender` is sent as the quote's participant, so it has to be a JID.
        // A message this window composed carries the literal `"Me"` — that is
        // what `ChatMessage::new_outgoing` writes, and the optimistic row
        // survives the rename its id gets — so replying to something you had
        // only just sent quoted an author no group has.
        let sender = if message.is_from_me {
            self.account_jid
                .clone()
                .or_else(|| self.account_lid.clone())
                .unwrap_or_else(|| message.sender.clone())
        } else {
            message.sender.clone()
        };

        let draft = ReplyDraft {
            message_id: message_id.to_string(),
            sender,
            sender_name,
            sender_is_self: message.is_from_me,
            preview,
            kind,
            from_chat: None,
        };
        let target = self.reply_target(chat, message, cx);
        Some((draft, target))
    }

    pub(super) fn set_reply(
        &mut self,
        (draft, target): (ReplyDraft, ReplyTarget),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reply_to = Some(draft.clone());
        if let Some(input) = &self.input_area {
            input.update(cx, |view, cx| view.set_reply(Some((draft, target)), cx));
        }
        // Replying is a composing gesture: put the caret where the user is
        // about to type rather than making them click into the field.
        self.focus_composer(window, cx);
        cx.notify();
    }

    /// Drop the reply being composed.
    pub fn cancel_reply(&mut self, cx: &mut Context<Self>) {
        self.reply_to = None;
        if let Some(input) = &self.input_area {
            input.update(cx, |view, cx| view.set_reply(None, cx));
        }
        cx.notify();
    }

    /// Send a failed message again.
    ///
    /// A retry is a fresh send, not a resurrection: the original keeps its
    /// failed state and its place in the timeline, because that is what
    /// happened. Re-sending the text is the recovery the user asked for.
    pub fn retry_send(&mut self, message_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Same rule as the composer: in the offline state the history is
        // readable and nothing else. The timeline is still drawn there, so
        // the retry under a failed bubble was a live send out of a window
        // that says it is not connected.
        if !self.can_send() {
            warn!("Cannot send again: this window is offline");
            return;
        }
        let Some(chat) = self.selected_chat_data() else {
            return;
        };
        let Some(message) = chat.messages.iter().find(|m| m.id == message_id) else {
            return;
        };
        // What the bubble asked before drawing the button, asked again here
        // so the two cannot disagree about what a retry can do.
        let Some(again) = message.resend() else {
            return;
        };
        // A reply that failed is retried as a reply. The draft that produced
        // it was consumed by the first send, so the quote has to come from
        // the message itself.
        let quoted = message.quoted.clone();
        let preview = message.link_preview.clone();
        let tags = message.mentions.clone();
        // Lifted off the chat before sending, which needs `self` mutably.
        let again = match again {
            Resend::Text(text) => Retry::Text(text.to_owned()),
            Resend::VoiceNote(media) => Retry::VoiceNote(Box::new(media.clone())),
        };
        let jid = chat.jid.clone();
        let _ = window;

        match again {
            Retry::Text(content) => {
                let shown = velo_core::MentionedText {
                    text: content,
                    mentions: tags,
                };
                let (wire, mentions) = self.retry_mention_payload(&jid, message_id, &shown);
                self.send_quoted(&wire, quoted, mentions, &shown, preview, cx);
            }
            Retry::VoiceNote(media) => {
                self.send_voice_note(
                    cx,
                    &jid,
                    (*media.data).clone(),
                    media.waveform.as_deref().cloned().unwrap_or_default(),
                    media.duration_secs.unwrap_or(0),
                    quoted,
                );
                cx.notify();
            }
        }
    }

    /// Open the quick-react strip under one message, or close it when it is
    /// already that message's.
    pub fn toggle_reaction_picker(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let open = self.reaction_picker_for.as_deref() == Some(message_id);
        self.reaction_picker_for = (!open).then(|| message_id.to_string());
        self.reaction_picker_full = false;
        self.reaction_picker_stickers = None;
        // On a phone the strip moves every row below it, so the cached
        // measurements the list laid out against are of a timeline without it.
        if let Some(jid) = self.selected_chat_jid() {
            self.invalidate_message_cache(&jid, cx);
        }
        cx.notify();
    }

    /// Put the reaction picker away, whether it is the quick strip or the
    /// full grid.
    ///
    /// Returns whether anything was open, so Escape can spend the press on it
    /// and leave the surface underneath alone.
    pub fn close_reaction_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.reaction_picker_for.is_none() {
            return false;
        }
        // The full grid's search box holds the keyboard while it is up;
        // leaving it focused on a card that is going away would strand the
        // caret on an element no frame draws any more.
        let search_focused = self
            .reaction_picker_search
            .as_ref()
            .is_some_and(|search| search.read(cx).focus_handle(cx).is_focused(window));
        self.reaction_picker_for = None;
        self.reaction_picker_full = false;
        self.reaction_picker_stickers = None;
        self.reaction_picker_query.clear();
        // Closing takes every row below back to the height it was measured
        // at, the mirror of what opening did.
        if let Some(jid) = self.selected_chat_jid() {
            self.invalidate_message_cache(&jid, cx);
        }
        if search_focused {
            self.focus_composer(window, cx);
        }
        cx.notify();
        true
    }

    /// Send `emoji` as our reaction to `message_id`, or take ours back when
    /// it names the reaction already drawn as ours.
    ///
    /// Drawn before the daemon answers, and taken back if it does not go out.
    /// See [`super::own_reactions`].
    pub fn toggle_reaction(
        &mut self,
        message_id: &str,
        emoji: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A sticker's chip: the same sticker, from whoever gave it.
        let sticker =
            velo_core::is_sticker_reaction(emoji).then(|| StickerSource::Given(emoji.to_owned()));
        self.give_reaction(message_id, emoji, sticker, window, cx);
    }

    /// React with a sticker from the picker, or take it back when it is the
    /// one already given.
    pub(crate) fn react_with_sticker(
        &mut self,
        message_id: &str,
        picked: &PickerMedia,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use sha2::Digest as _;
        let of_file = |bytes: Vec<u8>| {
            let key = velo_core::sticker_reaction(&sha2::Sha256::digest(&bytes));
            let picture = MediaContent::sticker(
                Arc::new(bytes.clone()),
                "image/webp".to_owned(),
                false,
                false,
            );
            (key, picture, StickerSource::Bytes(bytes))
        };
        let found = match &picked.builtin {
            Some(name) => crate::components::sticker_packs::bytes(name).map(of_file),
            None => self
                .find_chat(&picked.chat_jid)
                .and_then(|chat| chat.messages.iter().find(|m| m.id == picked.message_id))
                .and_then(|message| message.media.clone())
                .and_then(|mut picture| match &picture.downloadable {
                    Some(file) if !file.file_sha256.is_empty() => {
                        let key = velo_core::sticker_reaction(&file.file_sha256);
                        if picture.data_is_preview {
                            picture.data = Arc::default();
                            picture.data_is_preview = false;
                        }
                        let source = StickerSource::Message {
                            chat_jid: picked.chat_jid.clone(),
                            message_id: picked.message_id.clone(),
                        };
                        Some((key, picture, source))
                    }
                    // Just sent from here: the file is all there is of it.
                    _ => (!picture.data_is_preview && !picture.data.is_empty())
                        .then(|| of_file(picture.data.to_vec())),
                }),
        };
        let Some((key, picture, source)) = found else {
            self.notify_user(crate::tr!(ReactionNotSent), notices::Tone::Problem, cx);
            return;
        };
        self.reaction_stickers.remember(&key, &picture);
        self.give_reaction(message_id, &key, Some(source), window, cx);
    }

    fn give_reaction(
        &mut self,
        message_id: &str,
        emoji: &str,
        sticker: Option<StickerSource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Same rule as the composer: in the offline state the history is
        // readable and nothing else, and a tap that silently went nowhere
        // would leave the optimistic row as a lie.
        if !self.can_send() {
            warn!("Cannot react: this window is offline");
            return;
        }
        if self.own_addresses().is_empty() {
            warn!("Cannot react: the account identity is not known yet");
            return;
        }
        let Some(chat) = self.selected_chat_data() else {
            return;
        };
        let Some(message) = chat.messages.iter().find(|m| m.id == message_id) else {
            return;
        };
        // Lifted before sending, which needs `self` mutably.
        let chat_jid = chat.jid.clone();
        let send = super::own_reactions::after_tap(&self.own_reaction(message), emoji);
        let already_ours = send.is_empty();
        let by_emoji = sticker.is_none();
        self.send_own_reaction(
            chat_jid,
            message_id.to_owned(),
            send.to_owned(),
            sticker.filter(|_| !already_ours),
            cx,
        );
        if !already_ours && by_emoji {
            crate::components::emoji_grid::record(emoji);
        }
        // Picking from the full grid takes the grid away under the search
        // box that had the keyboard; hand the caret back to the composer
        // rather than leaving it on a handle no frame draws.
        let search_focused = self.reaction_picker_full
            && self
                .reaction_picker_search
                .as_ref()
                .is_some_and(|search| search.read(cx).focus_handle(cx).is_focused(window));
        self.reaction_picker_for = None;
        self.reaction_picker_full = false;
        self.reaction_picker_stickers = None;
        if search_focused {
            self.focus_composer(window, cx);
        }
        cx.notify();
    }

    /// Open the full emoji grid under one message: the "+" at the end of the
    /// quick strip and of the context menu's reaction pill. The menu is
    /// dismissed by the pill itself, so the grid opens where the inline strip
    /// always has.
    pub fn open_full_reaction_picker(
        &mut self,
        message_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::components::emoji_grid::reset_cursor();
        if self.reaction_picker_search.is_none() {
            let search = cx.new(|cx| {
                gpui_component::input::InputState::new(window, cx)
                    .placeholder(crate::components::emoji_grid::placeholder())
            });
            self.reaction_picker_subscription =
                Some(cx.subscribe(&search, |app, input, event, cx| {
                    if matches!(event, gpui_component::input::InputEvent::Change) {
                        app.reaction_picker_query = input.read(cx).value().to_string();
                        cx.notify();
                    }
                }));
            self.reaction_picker_search = Some(search);
        }
        if let Some(search) = &self.reaction_picker_search {
            search.update(cx, |state, cx| state.set_value("", window, cx));
            // Typing is the point of the grid's search box, so it takes the
            // keyboard as soon as the grid opens.
            window.focus(&search.read(cx).focus_handle(cx), cx);
        }
        self.reaction_picker_query.clear();
        self.reaction_picker_for = Some(message_id.to_string());
        self.reaction_picker_full = true;
        self.reaction_picker_stickers = None;
        // The grid moves every row below it, for the same reason the strip
        // does: the cached measurements were laid out without it.
        if let Some(jid) = self.selected_chat_jid() {
            self.invalidate_message_cache(&jid, cx);
        }
        cx.notify();
    }

    /// Turn the full picker to its stickers, or back to its emoji.
    pub(crate) fn show_reaction_stickers(
        &mut self,
        stickers: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if stickers == self.reaction_picker_stickers.is_some() {
            return;
        }
        self.reaction_picker_stickers = stickers.then(|| StickerPage {
            from_chats: self
                .picker_media()
                .into_iter()
                .filter(|item| item.sticker)
                .collect(),
            shelf: Some(crate::components::sticker_packs::PACKS[0].0.into()),
        });
        if let Some(search) = &self.reaction_picker_search {
            search.update(cx, |state, cx| state.set_value("", window, cx));
            window.focus(&search.read(cx).focus_handle(cx), cx);
        }
        self.reaction_picker_query.clear();
        // The two pages are not of one height.
        if let Some(jid) = self.selected_chat_jid() {
            self.invalidate_message_cache(&jid, cx);
        }
        cx.notify();
    }

    /// Which stickers the page shows: a pack, or the ones in the chats.
    pub(crate) fn show_reaction_sticker_shelf(
        &mut self,
        shelf: Option<gpui::SharedString>,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = &mut self.reaction_picker_stickers {
            page.shelf = shelf;
            cx.notify();
        }
    }

    /// Entry point reserved for the emoji and sticker picker.
    #[expect(dead_code, reason = "the picker UI is not built yet")]
    pub fn open_emoji_picker(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        debug!("emoji and sticker picker is not implemented yet");
    }
}

#[cfg(test)]
mod jump_button_tests {
    use super::*;

    const JID: &str = "peer@example.invalid";

    /// A window on a chat of `count` messages, the last `unread` of them
    /// unread. Every message of ours has a reaction.
    fn open_chat(
        cx: &mut gpui::TestAppContext,
        count: usize,
        unread: usize,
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
                let mut chat = Chat::new(JID.into());
                chat.name = "Test chat".into();
                let now = velo_core::clock::now_utc();
                for i in 0..count {
                    let id = format!("message-{i}");
                    let body = format!("Message number {i}");
                    let mut message = if i >= count - unread {
                        ChatMessage::new_incoming(id, JID.into(), body)
                    } else {
                        let mut own = ChatMessage::new_outgoing(id, body);
                        own.reactions.insert("👍".into(), vec![JID.into()]);
                        own.is_read = true;
                        own
                    };
                    message.timestamp = now - chrono::TimeDelta::seconds((count - i) as i64);
                    chat.messages.push(message);
                }
                chat.unread_count = unread as u32;
                app.chats.push(Arc::new(chat));
                app
            });
            app_entity = Some(app.clone());
            gpui_component::Root::new(app, window, cx)
        });
        let app = app_entity.unwrap();
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        settle(&mut cx);
        cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.select_chat(JID.into(), ChatOpen::ToCompose, window, cx);
            });
        });
        settle(&mut cx);
        (cx, app)
    }

    /// Draw until what a layout noted has been drawn as well.
    fn settle(cx: &mut gpui::VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        cx.run_until_parked();
    }

    fn scroll_to_row(cx: &mut gpui::VisualTestContext, app: &Entity<WhatsAppApp>, item_ix: usize) {
        app.update(cx, |app, cx| {
            app.message_list.scroll_to(gpui::ListOffset {
                item_ix,
                offset_in_item: gpui::px(0.),
            });
            cx.notify();
        });
        settle(cx);
    }

    #[gpui::test]
    fn both_bars_have_the_same_shape(cx: &mut gpui::TestAppContext) {
        let (mut cx, _app) = open_chat(cx, 60, 0);
        let name = cx.debug_bounds("name-bar").expect("the bar with the name");
        let message = cx.debug_bounds("message-bar").expect("the message box");
        assert_eq!(name.size, message.size);
        assert_eq!(name.left(), message.left());
    }

    /// The clip under the face, the words under the name, and the last tool
    /// under the last button.
    #[gpui::test]
    fn the_message_box_lines_up_with_the_name(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 0);
        #[track_caller]
        fn near(one: gpui::Pixels, other: gpui::Pixels) {
            let apart = (f32::from(one) - f32::from(other)).abs();
            assert!(apart <= 1., "{one:?} is not {other:?}");
        }
        let metrics = cx.update(|_, cx| {
            cx.set_reduce_motion(true);
            cx.product().metrics
        });
        cx.update(|window, cx| {
            app.update(cx, |app, cx| app.begin_reply("message-59", window, cx));
        });
        settle(&mut cx);
        let bounds = |cx: &mut gpui::VisualTestContext, name| {
            cx.debug_bounds(name)
                .unwrap_or_else(|| panic!("{name} is not drawn"))
        };
        let face = bounds(&mut cx, "header-identity").left() + metrics.avatar_header() * 0.5;
        near(bounds(&mut cx, "attach-trigger").center().x, face);
        near(bounds(&mut cx, "reply-part-front").center().x, face);
        let name = bounds(&mut cx, "header-name").left();
        let words = bounds(&mut cx, "composer-words").left();
        near(words + metrics.composer_words_start(), name);
        near(bounds(&mut cx, "reply-part-words").left(), name);
        let menu = bounds(&mut cx, "header-menu").center().x;
        near(bounds(&mut cx, "composer-main").center().x, menu);
        near(bounds(&mut cx, "reply-part-close").center().x, menu);
    }

    #[gpui::test]
    fn what_floats_over_the_timeline_keeps_clear_of_both_bars(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 0);
        scroll_to_row(&mut cx, &app, 20);
        let name = cx.debug_bounds("name-bar").unwrap();
        let message = cx.debug_bounds("message-bar").unwrap();
        let scrollbar = cx.debug_bounds("timeline-scrollbar").unwrap();
        assert!(scrollbar.top() >= name.bottom() && scrollbar.bottom() <= message.top());
        let button = cx.debug_bounds("jump-to-latest").unwrap();
        assert!(button.top() >= name.bottom() && button.bottom() <= message.top());
        // Not drawn while motion is reduced.
        if let Some(date) = cx.debug_bounds("floating-date") {
            assert!(date.top() > name.bottom());
        }
    }

    #[gpui::test]
    fn the_unread_mark_lands_below_the_name(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 40);
        let name = cx.debug_bounds("name-bar").unwrap();
        let mark = cx.debug_bounds("unread-divider").expect("the unread mark");
        assert!(mark.top() >= name.bottom(), "{mark:?} is behind {name:?}");
        assert!(mark.top() < name.bottom() + gpui::px(20.));
        // The place was settled, so the rows above it are drawn as well.
        let top = cx.read(|cx| app.read(cx).message_list.logical_scroll_top());
        assert!(top.offset_in_item >= gpui::px(0.));
    }

    #[gpui::test]
    fn a_jump_lands_below_the_name(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 0);
        scroll_to_row(&mut cx, &app, 30);
        for (id, chip) in [
            ("message-10", "reaction-chip-message-10-0"),
            ("message-0", "reaction-chip-message-0-0"),
        ] {
            app.update(&mut cx, |app, cx| app.jump_to_message(id, cx));
            settle(&mut cx);
            let name = cx.debug_bounds("name-bar").unwrap();
            let chip = cx.debug_bounds(chip).expect("the message jumped to");
            assert!(chip.top() > name.bottom(), "{chip:?} is behind {name:?}");
        }
    }

    #[gpui::test]
    fn the_button_stands_clear_of_reactions_and_ticks(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 0);
        assert!(cx.debug_bounds("jump-to-latest").is_none());

        assert!(cx.debug_bounds("floating-date").is_none());
        scroll_to_row(&mut cx, &app, 20);
        let button = cx
            .debug_bounds("jump-to-latest")
            .expect("the newest message is out of view");
        assert_eq!(button.size.width, button.size.height);
        // The ticks are inside the bubble, further from the edge than this.
        let reaction = cx
            .debug_bounds("reaction-chip-message-22-0")
            .expect("a message near the top of the view");
        assert!(
            reaction.right() <= button.left(),
            "{reaction:?} is under {button:?}"
        );
    }

    #[gpui::test]
    fn opening_at_the_unread_mark_shows_no_button_when_everything_fits(
        cx: &mut gpui::TestAppContext,
    ) {
        let (mut cx, app) = open_chat(cx, 4, 2);
        assert!(cx.debug_bounds("jump-to-latest").is_none());
        assert!(!cx.read(|cx| app.read(cx).away_from_latest));
    }

    /// The label stands where the date floats when a chat opens at it.
    #[gpui::test]
    fn the_floating_date_never_covers_the_unread_label(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 40);
        let label = cx.read(|cx| {
            let app = app.read(cx);
            let cache = app.message_list_cache.borrow();
            cache[JID].unread_divider_row().expect("unread messages")
        });
        assert!(cx.debug_bounds("floating-date").is_none());
        scroll_to_row(&mut cx, &app, label + 3);
        assert!(cx.debug_bounds("floating-date").is_some());
        // Below the bar with the name, as a chat opens at it.
        app.update(&mut cx, |app, cx| {
            app.reveal_timeline_row(label);
            cx.notify();
        });
        settle(&mut cx);
        assert!(cx.debug_bounds("floating-date").is_none());
        scroll_to_row(&mut cx, &app, label - 3);
        assert!(cx.debug_bounds("floating-date").is_some());
    }

    #[gpui::test]
    fn opening_at_the_unread_mark_counts_what_is_below(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 40);
        assert!(cx.debug_bounds("jump-to-latest").is_some());
        assert!(cx.debug_bounds("jump-to-latest-count").is_some());
        assert_eq!(cx.read(|cx| app.read(cx).jump_badge_count()), 40);

        app.update(&mut cx, |app, cx| app.jump_to_latest(cx));
        settle(&mut cx);
        assert!(cx.debug_bounds("jump-to-latest").is_none());
    }

    #[gpui::test]
    fn the_button_goes_once_the_newest_message_shows(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 0);
        for (row, shown) in [(20, true), (59, false), (30, true)] {
            scroll_to_row(&mut cx, &app, row);
            assert_eq!(cx.debug_bounds("jump-to-latest").is_some(), shown);
        }
    }

    fn count(cx: &mut gpui::VisualTestContext, app: &Entity<WhatsAppApp>) -> u32 {
        cx.read(|cx| app.read(cx).jump_badge_count())
    }

    fn receive(cx: &mut gpui::VisualTestContext, app: &Entity<WhatsAppApp>, message: ChatMessage) {
        app.update(cx, |app, cx| {
            assert!(app.add_message_to_chat(JID, message, cx));
            cx.notify();
        });
        settle(cx);
    }

    #[gpui::test]
    fn older_messages_are_not_counted_as_new(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 0);
        scroll_to_row(&mut cx, &app, 20);
        app.update(&mut cx, |app, cx| {
            let chat = Arc::make_mut(&mut app.chats[0]);
            for i in 0..92 {
                let mut older =
                    ChatMessage::new_incoming(format!("older-{i}"), JID.into(), "Older".into());
                older.is_read = true;
                older.timestamp =
                    chat.messages[0].timestamp - chrono::TimeDelta::seconds(1 + i as i64);
                chat.messages.insert(0, older);
            }
            app.invalidate_message_cache(JID, cx);
            cx.notify();
        });
        settle(&mut cx);
        assert!(cx.debug_bounds("jump-to-latest").is_some());
        assert!(cx.debug_bounds("jump-to-latest-count").is_none());

        // Of what arrives now, only what others wrote is new.
        let new = |id: &str| ChatMessage::new_incoming(id.into(), JID.into(), "New".into());
        receive(&mut cx, &app, new("new-1"));
        let own = ChatMessage::new_outgoing("own".into(), "From the phone".into());
        receive(&mut cx, &app, own);
        receive(&mut cx, &app, new("new-2"));
        assert_eq!(count(&mut cx, &app), 2);
    }

    #[gpui::test]
    fn what_was_read_at_the_foot_is_not_counted_again(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 60, 40);
        let new = |id: &str| ChatMessage::new_incoming(id.into(), JID.into(), "New".into());
        receive(&mut cx, &app, new("while-above"));
        assert_eq!(count(&mut cx, &app), 41);

        app.update(&mut cx, |app, cx| app.jump_to_latest(cx));
        settle(&mut cx);
        receive(&mut cx, &app, new("while-at-the-foot"));
        assert!(cx.debug_bounds("jump-to-latest").is_none());

        scroll_to_row(&mut cx, &app, 20);
        assert!(cx.debug_bounds("jump-to-latest").is_some());
        assert_eq!(count(&mut cx, &app), 0);
    }

    /// Most of the rows on the way have never been measured.
    #[gpui::test]
    fn the_button_reaches_the_newest_message_of_a_long_chat(cx: &mut gpui::TestAppContext) {
        let (mut cx, app) = open_chat(cx, 400, 0);
        scroll_to_row(&mut cx, &app, 20);
        app.update(&mut cx, |app, cx| app.jump_to_latest(cx));
        settle(&mut cx);
        assert!(cx.debug_bounds("jump-to-latest").is_none());
        let newest = cx
            .debug_bounds("reaction-chip-message-399-0")
            .expect("the newest message");
        assert!(newest.bottom() <= cx.debug_bounds("message-bar").unwrap().top());
    }

    #[gpui::test]
    fn a_day_is_never_named_twice(cx: &mut gpui::TestAppContext) {
        // Resting at the newest message, with the divider perhaps in view.
        let (mut cx, app) = open_chat(cx, 12, 0);
        assert!(cx.debug_bounds("floating-date").is_none());
        // With the divider right below the bar.
        app.update(&mut cx, |app, cx| {
            let divider = app
                .message_list_cache
                .borrow()
                .get(JID)
                .and_then(|cache| {
                    cache
                        .items
                        .iter()
                        .position(|item| matches!(item, TimelineItem::DateDivider(_)))
                })
                .expect("the day's divider");
            app.put_timeline_row_first(divider);
            cx.notify();
        });
        settle(&mut cx);
        assert!(cx.debug_bounds("floating-date").is_none());
    }
}

#[cfg(test)]
mod point_out_tests {
    use super::*;

    const CHAT: &str = "fixture@example.invalid";

    fn app_with_two_messages(cx: &mut gpui::TestAppContext) -> Entity<WhatsAppApp> {
        let app = cx.update(|cx| cx.new(WhatsAppApp::new));
        app.update(cx, |app, _| {
            let mut chat = Chat::new(CHAT.into());
            for id in ["first", "second"] {
                chat.messages.push(ChatMessage::new_incoming(
                    id.into(),
                    CHAT.into(),
                    "Hello".into(),
                ));
            }
            app.chats.push(Arc::new(chat));
            app.selected_chat = Some(CHAT.into());
        });
        app
    }

    fn marked(app: &Entity<WhatsAppApp>, cx: &gpui::TestAppContext) -> Option<String> {
        cx.read(|cx| {
            let (chat, id, _) = app.read(cx).pointed_out.clone()?;
            assert_eq!(chat, CHAT);
            Some(id)
        })
    }

    #[gpui::test]
    fn the_quoted_message_is_marked_for_a_moment(cx: &mut gpui::TestAppContext) {
        let app = app_with_two_messages(cx);
        app.update(cx, |app, cx| app.reveal_quoted_message("first", cx));
        assert_eq!(marked(&app, cx).as_deref(), Some("first"));

        cx.executor().advance_clock(crate::motion::POINT_OUT * 2);
        cx.run_until_parked();
        assert_eq!(marked(&app, cx), None);
    }

    #[gpui::test]
    fn the_first_mark_does_not_end_the_second(cx: &mut gpui::TestAppContext) {
        let app = app_with_two_messages(cx);
        app.update(cx, |app, cx| app.point_out_message("first", cx));
        cx.executor().advance_clock(crate::motion::POINT_OUT / 2);
        app.update(cx, |app, cx| app.point_out_message("second", cx));
        cx.executor()
            .advance_clock(crate::motion::POINT_OUT * 3 / 4);
        cx.run_until_parked();
        assert_eq!(marked(&app, cx).as_deref(), Some("second"));
    }

    #[gpui::test]
    fn a_quoted_message_that_is_not_here_marks_nothing(cx: &mut gpui::TestAppContext) {
        let app = app_with_two_messages(cx);
        app.update(cx, |app, cx| app.reveal_quoted_message("older", cx));
        assert_eq!(marked(&app, cx), None);
    }
}
